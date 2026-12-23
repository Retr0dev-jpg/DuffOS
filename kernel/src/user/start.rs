//! Starting a program: from its file, or from the copy that the kernel carries,
//! to the moment its own code runs.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use duffos_abi::Error;
use duffos_abi::layout::STACK_BYTES;
use duffos_exe::ExeError;
use duffos_fs::FsError;
use duffos_lang::{Plain, Say, Speaker, say};

use super::level::{self, ProgramLevel};
use super::process::{Memory, OUTPUT_BYTES, Pipe};
use super::{BY_TASK, Child, LIMIT_PAGES, MAX_PROGRAMS, OPEN, PROCESSES, Process, STOPPING, loader, rescue, syscall};
use crate::apps::{self, Place, WindowError};
use crate::gui::window::Window;
use crate::klog::{log_fail, log_ok, log_warn};
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::user::UserMapError;
use crate::sync::{Mutex, SpinLock};
use crate::task::{self, TaskError};
use crate::util::FixedString;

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
    /// User space did not start on this machine.
    Unavailable,
    /// Its note asks for a window of a size that is none.
    BadWindow,
    /// It could not be given the window its note asks for.
    Window(WindowError),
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
            StartError::Unavailable => say!(to, "this system cannot run programs (see the log of its start)"),
            StartError::BadWindow => say!(to, "it is not a DuffOS program: its note asks for a window of no size"),
            StartError::Window(error) => error.say(to),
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
            StartError::ShuttingDown | StartError::Unavailable => Error::NotAllowed,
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
/// normalized absolute path as well, is the folder the program starts in.
pub fn start(path: &str, arguments: &[u8], capture: bool, folder: &str) -> Result<Child, StartError> {
    let options = Options {
        capture,
        quiet: false,
        place: Place::default(),
    };
    let result = start_file(path, arguments, folder, options);
    match &result {
        Ok(_) => {}
        // The window of a program that has one at most was brought to the
        // front: nothing failed.
        Err(StartError::Window(WindowError::AlreadyOpen(_))) => {}
        // A file that is no program is no failure of the system.
        Err(error) if error.is_about_the_file() => log_warn!("Starting {path} — {error}"),
        Err(error) => log_fail!("Starting {path} — {error}"),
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
    };
    let child = start_file(path, arguments, duffos_fs::path::ROOT, options)?;
    Ok(child.process.window.as_ref().map(|window| window.id()))
}

/// Starts the program in the file at `path`. If the file is the trouble
/// (it cannot be read, or what is in it is no program) and the kernel
/// carries a copy of that program, the copy is started in its place.
fn start_file(path: &str, arguments: &[u8], folder: &str, options: Options) -> Result<Child, StartError> {
    let from_file = loader::read(path).and_then(|file| start_image(&file, path, arguments, folder, options));
    match (from_file, rescue::copy_of(path)) {
        (Err(error), Some(copy)) if error.is_about_the_file() => {
            log_warn!("Starting {path} — {error}; the copy of it that the kernel carries is started in its place");
            start_image(copy, path, arguments, folder, options)
        }
        (result, _) => result,
    }
}

/// How a program is started.
#[derive(Clone, Copy)]
pub(super) struct Options {
    /// Keep what the program writes.
    pub(super) capture: bool,
    /// Do not write its start and its end to the log.
    pub(super) quiet: bool,
    /// Where its window is to be, if it has one.
    pub(super) place: Place,
}

/// The first of the arguments a program is started with, if it has any.
fn first_argument(arguments: &[u8]) -> Option<&str> {
    let first = arguments.split(|&byte| byte == 0).next()?;
    core::str::from_utf8(first).ok().filter(|first| !first.is_empty())
}

/// Starts the program whose executable is in `file`.
pub(super) fn start_image(file: &[u8], path: &str, arguments: &[u8], folder: &str, options: Options) -> Result<Child, StartError> {
    if STOPPING.load(Ordering::Acquire) {
        return Err(StartError::ShuttingDown);
    }
    if !OPEN.load(Ordering::Acquire) {
        return Err(StartError::Unavailable);
    }
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let system = is_system_path(path);
    let loaded = loader::load(file, path, arguments, id, system, LIMIT_PAGES.load(Ordering::Acquire))?;
    // A program with a window gets it before it runs, so that what the user
    // does to the window in the meantime waits for the program.
    let window = match loaded.window {
        // The background of the screen, for the one program of the system
        // that draws the icons of the desktop.
        Some(spec) if spec.desktop => {
            Some(apps::open_backdrop(apps::Identity::new(path, &loaded.about)).map_err(StartError::Window)?)
        }
        Some(spec) => Some(
            apps::open_window(apps::Identity::new(path, &loaded.about), spec.size, spec.min_size, options.place)
                .map_err(StartError::Window)?,
        ),
        None => None,
    };
    let started = start_loaded(loaded, id, path, folder, options, window.clone());
    match (&started, &window) {
        (Ok(child), Some(window)) => apps::adopt(window, child.process(), first_argument(arguments)),
        (Err(_), Some(window)) => apps::forget(window),
        _ => {}
    }
    if let Ok(child) = &started {
        // Everything about the start has been said: the program may run. First this, then
        // the look for its task. That one does it the other way round, and all in one
        // order that both see, so at least one of them notices the other.
        child.process.released.store(true, Ordering::SeqCst);
        child.process.wake();
    }
    started
}

/// Makes the record and the task of a program whose executable was loaded.
fn start_loaded(
    loaded: loader::Loaded,
    id: u32,
    path: &str,
    folder: &str,
    options: Options,
    window: Option<Arc<Window>>,
) -> Result<Child, StartError> {
    let system = is_system_path(path);
    let output = if options.capture {
        let mut data = VecDeque::new();
        data.try_reserve_exact(OUTPUT_BYTES)
            .map_err(|_| StartError::Memory(UserMapError::OutOfMemory))?;
        Some(Pipe {
            data: SpinLock::new("program-output", data),
            abandoned: AtomicBool::new(false),
        })
    } else {
        None
    };
    let space = loaded.space.id();
    let (image_pages, parts) = (loaded.space.pages(), loaded.parts);
    let process = Arc::new(Process {
        id,
        file: String::from(path),
        name: loaded.about.name,
        registry_id: loaded.about.id,
        system,
        quiet: options.quiet,
        task: AtomicUsize::new(0),
        level: ProgramLevel::for_child_of(super::current().as_deref()),
        memory: Mutex::new("program-memory", Some(Memory::new(loaded.space))),
        kill: AtomicBool::new(false),
        ended: SpinLock::new("program-end", None),
        reaped: AtomicBool::new(false),
        released: AtomicBool::new(false),
        output,
        watcher: AtomicUsize::new(0),
        owner: AtomicUsize::new(task::current().index() + 1),
        children: Mutex::new("program-children", Vec::new()),
        detail: SpinLock::new("program-error", FixedString::new()),
        folder: Mutex::new("program-folder", String::from(folder)),
        window,
    });

    {
        let mut processes = PROCESSES.lock();
        if processes.len() >= MAX_PROGRAMS {
            return Err(StartError::TooManyPrograms);
        }
        processes.push(process.clone());
    }
    let spawned = {
        let process = process.clone();
        let level = level::wanted(&process);
        task::spawn_program(&process.name.clone(), level, space, loaded.entry, move || attach(process))
    };
    if let Err(error) = spawned {
        PROCESSES.lock().retain(|other| other.id != id);
        return Err(StartError::Task(error));
    }
    if !options.quiet {
        STARTED.fetch_add(1, Ordering::Relaxed);
        log_ok!(
            "Started {} (program {id}, {path}{}; {} KiB in {parts} {} and a stack of {} KiB)",
            process.name,
            if system { ", a program of the system" } else { "" },
            (image_pages as u64 * PAGE_SIZE - STACK_BYTES) / 1024,
            if parts == 1 { "part" } else { "parts" },
            STACK_BYTES / 1024
        );
    }
    Ok(Child { process })
}

/// First thing the task of a program does, still in the kernel: it makes
/// itself known as the task of that program.
fn attach(process: Arc<Process>) {
    let slot = task::current().index();
    process.task.store(slot + 1, Ordering::SeqCst);
    let previous = BY_TASK[slot].lock().replace(process.clone());
    // Freed, if it is the last hold, with the lock released.
    drop(previous);
    // Its window may have come to the front before there was a task to tell.
    level::follow(&process);
    // Whoever started the program writes its lines to the log first, so
    // that what the program says never comes before them.
    while !process.released.load(Ordering::SeqCst) {
        task::wait();
    }
}

/// Number of programs that were started since boot.
pub fn started() -> usize {
    STARTED.load(Ordering::Relaxed)
}
