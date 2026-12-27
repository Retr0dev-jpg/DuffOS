//! Starting a program: from its file, or from the copy that the kernel carries,
//! to the moment its own code runs.

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use duffos_abi::Error;
use duffos_abi::handle::{INPUT, OUTPUT};
use duffos_abi::layout::STACK_BYTES;
use duffos_exe::ExeError;
use duffos_fs::FsError;
use duffos_fs::opened::Program;
use duffos_guard::rules::Need;
use duffos_kcore::futex::Waiters;
use duffos_kcore::threads::Threads;
use duffos_lang::{Plain, Say, Speaker, say};

use super::access::Named;
use super::files::{Given, Handles};
use super::picking::Picking;
use super::process::{Children, Memory, OUTPUT_BYTES, Pipe};
use super::telling::{About, Account, caller_tells};
use super::thread::{self, FIRST};
use super::windows::{self, Windows};
use super::{Child, LIMIT_PAGES, MAX_PROGRAMS, OPEN, PROCESSES, Process, STOPPING, current_thread, level, loader, rescue, shared, syscall};
use crate::apps::{self, Place, WindowError};
use crate::drivers::disk;
use crate::gui::window::Window;
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::user::{UserMapError, set_aside_anyhow};
use crate::rights;
use crate::sync::{Mutex, SpinLock, WaitList};
use crate::task::{Level, TaskError};
use crate::users::{self, Sitting};

/// The folder of the programs that belong to the system.
const SYSTEM_PROGRAMS: [&str; 2] = ["System", "Apps"];

/// Why a program could not be started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartError {
    /// The file cannot be read.
    File(FsError),
    /// The path names a folder.
    Folder,
    /// The file is empty.
    Empty,
    /// The file is larger than an executable can be.
    TooLarge,
    /// The file is not an executable for DuffOS, or not for this version.
    NotAProgram(ExeError),
    /// There is no memory for it.
    Memory(UserMapError),
    /// There is no task for it.
    Task(TaskError),
    /// [`MAX_PROGRAMS`] programs run already.
    TooManyPrograms,
    /// What is passed to the program is too long.
    ArgumentsTooLong,
    /// The system is shutting down.
    ShuttingDown,
    /// Nobody is signed in whose program it would be.
    NobodySignedIn,
    /// User space did not start on this machine.
    Unavailable,
    /// Its note asks for a window of a size that is none.
    BadWindow,
    /// It could not be given the window its note asks for.
    Window(WindowError),
    /// It is started by a program that another one has started, and so on, and too many of them would
    /// hold it.
    TooManyStarters,
}

impl Say for StartError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            StartError::File(error) => error.say(to),
            StartError::Folder => say!(to, "it is a folder"),
            StartError::Empty => say!(to, "it is not a DuffOS program: the file is empty"),
            StartError::TooLarge => say!(
                to,
                "it is not a DuffOS program: the file is larger than {most} MiB",
                most = Plain(loader::MAX_FILE_BYTES >> 20)
            ),
            // It is a DuffOS program, and one for another DuffOS than this.
            StartError::NotAProgram(error @ ExeError::WrongContract { .. }) => error.say(to),
            StartError::NotAProgram(error) => say!(to, "it is not a DuffOS program: {error}", error = error),
            StartError::Memory(error) => error.say(to),
            StartError::Task(error) => error.say(to),
            StartError::TooManyPrograms => {
                say!(to, "{most} programs are running already; end one first", most = Plain(MAX_PROGRAMS))
            }
            StartError::ArgumentsTooLong => say!(to, "what is passed to it is too long"),
            StartError::ShuttingDown => say!(to, "the system is shutting down"),
            StartError::NobodySignedIn => say!(to, "nobody is signed in"),
            StartError::Unavailable => say!(to, "this system cannot run programs (see the log of its start)"),
            StartError::BadWindow => say!(to, "it is not a DuffOS program: its note asks for a window of no size"),
            StartError::Window(error) => error.say(to),
            StartError::TooManyStarters => say!(to, "too many programs have started one another"),
        }
    }
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

impl StartError {
    /// The error as a system call reports it.
    pub fn to_abi(self) -> Error {
        match self {
            StartError::File(error) => syscall::file_error(error).0,
            StartError::Folder
            | StartError::Empty
            | StartError::TooLarge
            | StartError::NotAProgram(_)
            | StartError::BadWindow => Error::NotAProgram,
            StartError::Window(WindowError::NoMemory) => Error::NoMemory,
            StartError::Window(WindowError::ShuttingDown | WindowError::NotTheDesktop) => Error::NotAllowed,
            StartError::Window(_) => Error::TooManyWindows,
            StartError::Memory(_) | StartError::Task(TaskError::Registers) => Error::NoMemory,
            StartError::Task(_) | StartError::TooManyPrograms => Error::TooManyPrograms,
            StartError::ArgumentsTooLong => Error::BadArgument,
            StartError::ShuttingDown
            | StartError::NobodySignedIn
            | StartError::Unavailable
            | StartError::TooManyStarters => Error::NotAllowed,
        }
    }

    /// Whether the file is the trouble, and not the state of the system.
    fn is_about_the_file(self) -> bool {
        matches!(
            self,
            StartError::File(_)
                | StartError::Folder
                | StartError::Empty
                | StartError::TooLarge
                | StartError::NotAProgram(_)
                | StartError::BadWindow
        )
    }
}

/// The number of the next program.
static NEXT_ID: AtomicU32 = AtomicU32::new(1);
/// Counts the programs that were started since boot, the ones of the
/// self-test not included.
static STARTED: AtomicUsize = AtomicUsize::new(0);

/// Whether a normalized absolute path lies in the folder of the programs
/// that belong to the system.
fn is_system_path(path: &str) -> bool {
    let mut components = duffos_fs::path::components(path);
    SYSTEM_PROGRAMS
        .iter()
        .all(|folder| components.next().is_some_and(|name| name.eq_ignore_ascii_case(folder)))
        && components.next().is_some()
}

/// Starts the program in the file at `path`, a normalized absolute path.
/// `arguments` are texts, each ended by a zero byte. With `capture`, what
/// the program writes is kept for the caller to read. `folder`, a
/// normalized absolute path as well, is the folder the program starts in. It gets what `given` says.
pub(super) fn start(path: &str, arguments: &[u8], capture: bool, folder: &str, given: &Given) -> Result<Child, StartError> {
    let options = Options {
        capture,
        quiet: false,
        place: Place::default(),
        sitting: Sitting::now(),
        picks_for: None,
        given: Some(given),
    };
    let result = start_file(path, arguments, folder, options);
    match &result {
        Ok(_) => {}
        // The window of a program that has one at most was brought to the
        // front: nothing failed.
        Err(StartError::Window(WindowError::AlreadyOpen(_))) => {}
        // A file that is no program is no failure of the system.
        Err(error) if error.is_about_the_file() => {
            caller_tells(About::Programs, || log_warn!("Starting {} — {error}", users::in_log(path)));
        }
        Err(error) => caller_tells(About::Programs, || log_fail!("Starting {} — {error}", users::in_log(path))),
    }
    result
}

/// Starts the program in the file at `path` for the program manager, which
/// says where its window is to be and writes to the log itself if the
/// program does not start. Nobody holds the program: it runs until it ends
/// by itself or is ended. Returns the number of its window, if it has one.
pub fn start_placed(path: &str, arguments: &[u8], place: Place) -> Result<Option<u32>, StartError> {
    let options = Options {
        capture: false,
        quiet: false,
        place,
        sitting: Sitting::now(),
        picks_for: None,
        given: None,
    };
    let child = start_file(path, arguments, duffos_fs::path::ROOT, options)?;
    Ok(child.process.window_id())
}

/// Starts the program of the system in which the user chooses a file for another program, as `picking` says.
/// Its window has a client area of `size`, and is in front of the one with the number `over`, if that is
/// one.
pub(super) fn start_chooser(
    path: &str,
    arguments: &[u8],
    folder: &str,
    picking: &Picking,
    size: (usize, usize),
    over: Option<u32>,
) -> Result<Child, StartError> {
    let options = Options {
        capture: true,
        quiet: false,
        place: Place { size: Some(size), over, ..Place::default() },
        sitting: Sitting::now(),
        picks_for: Some(picking),
        given: None,
    };
    start_file(path, arguments, folder, options)
}

/// Starts the program in the file at `path`. If the file is the trouble
/// (it cannot be read, or what is in it is no program) and the kernel
/// carries a copy of that program, the copy is started in its place.
fn start_file(path: &str, arguments: &[u8], folder: &str, options: Options<'_>) -> Result<Child, StartError> {
    // Asked for while somebody was on his way out it is nobody's program, also when the next one
    // is there by the time it was read.
    if !options.sitting.goes_on() {
        return Err(StartError::NobodySignedIn);
    }
    let start = |mut file: Vec<u8>| start_image(&mut file, path, arguments, folder, options);
    let from_file = loader::read(path).and_then(start);
    match (from_file, rescue::copy_of(path)) {
        (Err(error), Some(copy)) if error.is_about_the_file() => {
            caller_tells(About::Programs, || {
                log_warn!("Starting {path} — {error}; the copy of it that the kernel carries is started in its place");
            });
            loader::copy(copy).and_then(start)
        }
        (result, _) => result,
    }
}

/// How a program is started.
#[derive(Clone, Copy)]
pub(super) struct Options<'a> {
    /// Keep what the program writes.
    pub(super) capture: bool,
    /// Do not write its start and its end to the log.
    pub(super) quiet: bool,
    /// Where its window is to be, if it has one.
    pub(super) place: Place,
    /// When it was asked for: it is a program of whoever was signed in then.
    pub(super) sitting: Sitting,
    /// It is the panel in which the user chooses a file for a program, which this names.
    pub(super) picks_for: Option<&'a Picking>,
    /// What it is given by the program that starts it, if one does.
    pub(super) given: Option<&'a Given>,
}

impl Options<'_> {
    /// Whether what it writes goes to somebody, or somewhere.
    fn is_read(&self) -> bool {
        self.capture || self.is_given(OUTPUT)
    }

    /// Whether the program that starts it says what stands behind this handle.
    fn is_given(&self, handle: u32) -> bool {
        self.given.is_some_and(|given| given.handles[handle as usize].is_some())
    }
}

/// Whether a program that runs already is told what it was to open this time. What holds whoever
/// starts it here does not hold that one, as it would hold a new one: so if something does, it has to
/// be a file that he could read himself.
fn may_be_told(argument: &str) -> bool {
    let Some(starter) = current_thread().filter(|thread| !thread.process.standing().is_free()) else {
        return true;
    };
    // Such a program reads it from the root folder.
    Named::from(duffos_fs::path::ROOT, argument)
        .is_ok_and(|file| rights::with_files(&starter.process, |judge| judge.handed_on(&file, Need::Read)).is_ok())
}

/// Gives the program with the window `id`, which runs already, what it is told to open this time: the
/// user has named that as he does for one that starts.
fn give_again(id: u32, argument: &str) {
    let running = PROCESSES.lock().iter().find(|process| process.windows.has(id.into())).cloned();
    if let (Some(running), Some(starter)) = (running, current_thread()) {
        rights::files::name_at_start(&running, &starter.process, duffos_fs::path::ROOT, argument.as_bytes());
    }
}

/// Starts the program whose executable is in `file`, which is of no use for
/// another start afterwards (see [`loader::load`]).
pub(super) fn start_image(
    file: &mut [u8],
    path: &str,
    arguments: &[u8],
    folder: &str,
    options: Options<'_>,
) -> Result<Child, StartError> {
    if STOPPING.load(Ordering::Acquire) {
        return Err(StartError::ShuttingDown);
    }
    if !options.sitting.goes_on() {
        return Err(StartError::NobodySignedIn);
    }
    if !OPEN.load(Ordering::Acquire) {
        return Err(StartError::Unavailable);
    }
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let loaded = loader::load(file, path, arguments, id, is_system_path(path), LIMIT_PAGES.load(Ordering::Acquire))?;
    // A program with a window gets it before it runs, so that what the user
    // does to the window in the meantime waits for the program.
    let window = match loaded.window {
        // The background of the screen, for the one program of the system
        // that draws the icons of the desktop.
        Some(spec) if spec.desktop => {
            Some(apps::open_backdrop(apps::Identity::new(path, &loaded.about)).map_err(StartError::Window)?)
        }
        Some(spec) if spec.only_unread && options.is_read() => None,
        Some(spec) if spec.only_alone && (options.is_read() || options.is_given(INPUT)) => None,
        Some(spec) => {
            // Its pixels are some megabytes. If there is nothing that swap can make room for them with, the
            // window may still get them, unless a program would have to go for that (`room.rs`).
            let _room = set_aside_anyhow(windows::frames_for(options.place.size_for(spec.size, spec.min_size)));
            let program = apps::Identity::new(path, &loaded.about);
            let window = apps::open_window(program, spec.size, spec.min_size, options.place);
            if let (Err(WindowError::AlreadyOpen(id)), Some(argument)) = (&window, loader::first_argument(arguments))
                && may_be_told(argument)
            {
                give_again(*id, argument);
                apps::ask_again(*id, argument);
            }
            Some(window.map_err(StartError::Window)?)
        }
        None => None,
    };
    let started = start_loaded(loaded, id, path, folder, options, window.clone());
    match (&started, &window) {
        (Ok(child), Some(window)) => apps::adopt(window, child.process(), loader::first_argument(arguments)),
        (Err(_), Some(window)) => apps::forget(window),
        _ => {}
    }
    if let Ok(child) = &started {
        // A program that starts another one hands it what is named behind it.
        if let Some(starter) = current_thread() {
            rights::files::name_at_start(&child.process, &starter.process, folder, arguments);
        }
        // Whoever ends the programs of a user that signs out has looked for this one before it
        // was there, or finds it now.
        if !options.sitting.goes_on() {
            child.process.kill();
        }
        // Everything about the start has been said: the program may run. First this, then
        // the look for its task. That one does it the other way round, and says that it is
        // there behind the same lock behind which it is looked for, so at least one of them
        // notices the other.
        child.process.released.store(true, Ordering::SeqCst);
        child.process.wake();
    }
    started
}

/// Makes the record and the first thread of a program whose executable was loaded.
fn start_loaded(
    loaded: loader::Loaded,
    id: u32,
    path: &str,
    folder: &str,
    options: Options<'_>,
    window: Option<Arc<Window>>,
) -> Result<Child, StartError> {
    let system = loaded.system;
    let output = if options.capture {
        let mut data = VecDeque::new();
        data.try_reserve_exact(OUTPUT_BYTES)
            .map_err(|_| StartError::Memory(UserMapError::OutOfMemory))?;
        Some(Pipe {
            data: SpinLock::new("program-output", data),
            writers: WaitList::new(),
            abandoned: AtomicBool::new(false),
        })
    } else {
        None
    };
    let space = loaded.space.id();
    let (image_pages, frames, parts) = (loaded.space.pages(), loaded.space.frames_to_come_back(), loaded.parts);
    let known_pages = loaded.known_pages;
    let handles = Handles::new(Program { number: id, name: &loaded.about.name }, options.given)
        .map_err(|_| StartError::Memory(UserMapError::OutOfMemory))?;
    let process = Arc::new(Process {
        id,
        file: String::from(path),
        account: Account::of(&loaded.about.name, id, system),
        name: loaded.about.name,
        registry_id: loaded.about.id,
        system,
        standing: loaded.standing,
        allowed_by: AtomicU32::new(0),
        picks_for: options.picks_for.cloned(),
        quiet: options.quiet,
        backdrop: loaded.window.is_some_and(|window| window.desktop),
        threads: SpinLock::new("program-threads", Threads::new(Level::Normal)),
        waiters: SpinLock::new("program-waiters", Waiters::new()),
        spent: Arc::new(AtomicU64::new(0)),
        level: AtomicU8::new(level::for_child_of(current_thread().as_deref()) as u8),
        is_alone: loaded.is_alone,
        memory: Mutex::new("program-memory", Some(Memory::new(loaded.space, loaded.places, loaded.moved_to))),
        pages: AtomicUsize::new(frames),
        away: AtomicUsize::new(0),
        counted: AtomicUsize::new(image_pages),
        is_waiting_for_room: AtomicBool::new(false),
        kill: AtomicBool::new(false),
        for_memory: AtomicBool::new(false),
        ended: SpinLock::new("program-end", None),
        reaped: AtomicBool::new(false),
        released: AtomicBool::new(false),
        output,
        is_read: options.is_read(),
        environment: options.given.and_then(|given| given.environment.clone()),
        watchers: WaitList::new(),
        children: Mutex::new("program-children", Children::default()),
        handles,
        folder: Mutex::new("program-folder", String::from(folder)),
        long_data: Mutex::new("program-long-data", ()),
        windows: Windows::new(window),
        disks_known: AtomicU64::new(disk::registered()),
    });

    {
        let mut processes = PROCESSES.lock();
        // The shutdown says so before it looks into this list. So it either finds the program
        // here, or there is none: the one who starts it may be a task that nobody ends.
        if STOPPING.load(Ordering::Acquire) {
            return Err(StartError::ShuttingDown);
        }
        if processes.len() >= MAX_PROGRAMS {
            return Err(StartError::TooManyPrograms);
        }
        processes.push(process.clone());
    }
    if let Err(error) = thread::begin(&process, FIRST, &process.name, Level::Normal, space, loaded.entry, 0) {
        PROCESSES.lock().retain(|other| other.id != id);
        return Err(StartError::Task(error));
    }
    if !options.quiet {
        STARTED.fetch_add(1, Ordering::Relaxed);
        let known = match known_pages {
            0 => String::new(),
            pages => {
                shared::count(pages);
                format!("; {} KiB of it were there already", pages as u64 * PAGE_SIZE / 1024)
            }
        };
        process.tells(About::Programs, || {
            log_ok!(
                "Started {} (program {id}, {}{}; {} KiB in {parts} {} and a stack of {} KiB{known})",
                process.name,
                users::in_log(path),
                if system {
                    ", a program of the system"
                } else if is_system_path(path) {
                    ", a program of the system that is held to permissions"
                } else {
                    ""
                },
                (image_pages as u64 * PAGE_SIZE - STACK_BYTES) / 1024,
                if parts == 1 { "part" } else { "parts" },
                STACK_BYTES / 1024
            );
        });
        if !is_system_path(path) && !process.registry_id.is_empty() && !process.standing.has_own_id() {
            process.tells(About::Programs, || {
                log_info!(
                    "{} (program {id}) has no settings and no folder of its own: \"{}\" is another program, or no id",
                    process.name,
                    process.registry_id
                );
            });
        }
    }
    Ok(Child { process })
}

/// Number of programs that were started since boot.
pub fn started() -> usize {
    STARTED.load(Ordering::Relaxed)
}
