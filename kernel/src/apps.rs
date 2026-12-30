//! The program manager: starts the programs that have a window, keeps track
//! of them while they run, and cleans up after them.
//!
//! Anything can ask for a program to be started: the list of programs on
//! the taskbar, the `notepad` command, the File Explorer when a file is
//! opened. A program is a file that runs outside the kernel
//! ([`crate::user`]); it says in its note that it wants a window, and the
//! window is made here before the program runs, so that what the user does
//! to it in the meantime waits for the program. When the program has ended,
//! however it came to that, the kernel's own task takes its window off the
//! screen ([`reap`]). Every start and every end is written to the log.
//!
//! A program can open more windows while it runs, and one without a window its first
//! ([`crate::user`]). Here a program stands once, with its main window; the others
//! are asked of the program itself. They are closed with it, before its main window.
//!
//! What a program is called, which picture stands for it and whether it
//! has one window at most is nothing the kernel knows: the note of the
//! program's file says so ([`Identity`]). Which programs the Menu lists is
//! in the registry ([`duffos_registry::programs`]): those of the system,
//! and every program a key under `system/programs` names. The list is read
//! at the start and again whenever that branch has changed ([`refresh`]).
//!
//! A program can also be ended from outside, which is what the Task Manager
//! does ([`end_program`]): it is told to end, and if it has not after a few
//! seconds, it is ended whatever it is doing ([`end_overdue`]). A program
//! that has stopped taking what happens to its window is not asked first.
//!
//! One program has the background of the screen in place of a window: the
//! Desktop, which draws the icons there ([`start_backdrop`],
//! [`open_backdrop`]). The system starts it with the desktop, and starts it
//! again when it ends before the system does, a few times ([`reap`]).

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use duffos_abi::EXIT_PANIC;
use duffos_desk::notices::Kind;
use duffos_fs::{FsError, Timestamp};
use duffos_lang::{Plain, Say, Speaker, say, shown, tf, tr, tr_name};
use duffos_registry::programs;

use crate::boot;
use crate::gui::desktop::{self, Command, Notification};
use crate::gui::icons::Icon;
use crate::gui::theme;
use crate::drivers::framebuffer;
use crate::gui::window::{BACKDROP_ID, CloseAnswer, Window, WindowEvent};
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::mm::swap;
use crate::mm::user::UserMapError;
use crate::proof::Waits;
use crate::room::{self, Joined, NoMemory};
use crate::{first_start, fs, registry, settings, users};
use crate::sync::Mutex;
use crate::task::{self, TaskId};
use crate::time::{self, Deadline};
use crate::user::loader;
use crate::user::telling::{self, About};
use crate::user::{self, Ended, Fault, Process, StartError, shortage};
use crate::volumes::{self, At};

/// Windows that can be open at the same time.
pub const MAX_WINDOWS: usize = 12;
/// How long a program may take to end after it was told to.
const STOP_TIMEOUT_MS: u64 = 10_000;
/// How long a program may take to react to the request to close its window.
const ANSWER_TIMEOUT_MS: u64 = 10_000;
/// A program that has not reacted to it for this long and waits for another of its windows
/// meanwhile does so because the user has something to answer there.
const ELSEWHERE_MS: u64 = 1000;
/// How long a program that the user wants ended has for ending by itself.
pub const END_TIMEOUT_MS: u64 = 3000;
/// How often the kernel looks at the programs that are to end.
pub const END_POLL_MS: u64 = 100;
/// A program that has left what happened to its window waiting for this
/// long is taken to have stopped working: it is not asked to end, but
/// ended.
pub const NOT_ANSWERING_MS: u64 = 3000;
/// Size of the command prompt's text grid in a new window.
pub const PROMPT_COLUMNS: usize = 80;
pub const PROMPT_ROWS: usize = 25;
/// What the log calls the program that has the background of the screen.
/// (Its own name, in small letters, is what the log calls the desktop as a
/// whole.)
const BACKDROP_NAME: &str = "desktop icons";
/// A Desktop that has ended before the system did is started again this
/// many times within [`RESTART_SPAN_MS`], and then no more.
pub const MAX_RESTARTS: usize = 3;
const RESTART_SPAN_MS: u64 = 60_000;
/// How soon the programs of the Menu are listed again after there was no memory for that.
const LIST_AGAIN_MS: u64 = 2_000;

/// What the system knows of a program: what the note of its file says
/// about it. Two of them are the same program if they are the same file.
#[derive(Clone, Debug)]
pub struct Identity {
    /// The path of the program's file, as it is shown.
    file: String,
    /// What the program is called, by its file: in English, for a program of
    /// the system.
    title: String,
    /// What the log calls the program.
    name: String,
    /// The picture that stands for the program.
    icon: Icon,
    /// That picture as the file names or describes it.
    icon_text: String,
    /// The program has one window at most: starting it again brings that
    /// window to the front.
    single: bool,
    /// Its note asks for a window. One that does not can open some all the same.
    asks_for_window: bool,
    /// Its note says that it belongs into a Command Prompt, and asks for no window.
    is_for_the_prompt: bool,
}

impl PartialEq for Identity {
    fn eq(&self, other: &Self) -> bool {
        self.file.eq_ignore_ascii_case(&other.file)
    }
}

impl Eq for Identity {}

impl Identity {
    /// The program in the file at `file`, a normalized absolute path, as
    /// the note of that file describes it.
    pub fn new(file: &str, about: &loader::About) -> Self {
        // A program that asks for no picture, or for one that cannot be
        // shown, has the one of every program.
        let asked = match about.icon.as_str() {
            "" => None,
            text => match Icon::from_description(text) {
                Ok(icon) => Some((icon, text)),
                Err(error) => {
                    telling::caller_tells(About::Programs, || {
                        log_warn!("{} — the picture the program asks for cannot be shown: {error}", users::in_log(file));
                    });
                    None
                }
            },
        };
        let (icon, icon_text) = asked.unwrap_or((Icon::Program, "program"));
        Self {
            file: String::from(file),
            title: about.name.clone(),
            name: about.name.to_lowercase(),
            icon,
            icon_text: String::from(icon_text),
            single: about.single,
            asks_for_window: true,
            is_for_the_prompt: about.is_for_the_prompt,
        }
    }

    /// One of the programs of the system, as the system knows it without
    /// its file: for when the file cannot be read.
    fn of_the_system(own: &programs::OfTheSystem) -> Self {
        Self {
            file: String::from(own.file),
            title: String::from(own.name),
            name: own.name.to_lowercase(),
            icon: Icon::from_description(own.icon).unwrap_or(Icon::Program),
            icon_text: String::from(own.icon),
            single: own.single,
            asks_for_window: true,
            is_for_the_prompt: false,
        }
    }

    /// A program without a window, as the running program knows itself: its
    /// picture is the one of every program, unless it is one of the system,
    /// which knows the pictures of its own.
    fn without_window(process: &Process) -> Self {
        let own = programs::SYSTEM.iter().find(|own| own.file.eq_ignore_ascii_case(process.file()));
        let icon = own.map_or("program", |own| own.icon);
        Self {
            file: String::from(process.file()),
            title: String::from(process.name()),
            name: process.name().to_lowercase(),
            icon: Icon::from_description(icon).unwrap_or(Icon::Program),
            icon_text: String::from(icon),
            single: false,
            asks_for_window: false,
            is_for_the_prompt: false,
        }
    }

    /// A running program that has no window, or is about to open its first one, as the
    /// note of its file describes it.
    pub fn of(process: &Process) -> Self {
        // What the note says of a window does not travel with a program that asks for none.
        match Self::read(process.file()) {
            Ok(program) => Self { asks_for_window: false, ..program },
            Err(_) => Self::without_window(process),
        }
    }

    /// What the file at `path` says about its program, read without
    /// loading the program.
    fn read(path: &str) -> Result<Self, StartError> {
        loader::about_file(path).map(|about| Self::new(path, &about))
    }

    /// What the program is called, for the log and the tests.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// What the user sees the program called: its name in the language in use,
    /// if it has one there.
    pub fn shown_title(&self) -> &str {
        tr_name(&self.title)
    }

    /// The path of the program's file.
    pub fn file(&self) -> &str {
        &self.file
    }

    /// The picture that stands for the program.
    pub fn icon(&self) -> Icon {
        self.icon
    }

    /// Whether the program has one window at most.
    pub fn single(&self) -> bool {
        self.single
    }

    /// Whether starting the program brings up a window. One that has opened its first
    /// window while it ran may do so only if it is told to when it is started.
    pub fn asks_for_window(&self) -> bool {
        self.asks_for_window
    }
}

/// Why a program could not be given a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowError {
    /// [`MAX_WINDOWS`] windows are open.
    TooMany,
    /// No memory for the window.
    NoMemory,
    /// The program has one window at most, and that window is open: it was
    /// brought to the front.
    AlreadyOpen(u32),
    /// The system is shutting down.
    ShuttingDown,
    /// Its note asks for the background of the screen, and it is not the
    /// program of the system that gets it.
    NotTheDesktop,
}

impl Say for WindowError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            WindowError::TooMany => say!(to, "{most} windows are open already; close one first", most = Plain(MAX_WINDOWS)),
            WindowError::NoMemory => say!(to, "there is not enough memory for another window"),
            WindowError::AlreadyOpen(id) => {
                say!(to, "it is open already; its window (window {id}) was brought to the front", id = Plain(id))
            }
            WindowError::ShuttingDown => say!(to, "the system is shutting down"),
            WindowError::NotTheDesktop => say!(
                to,
                "its note asks for the desktop in place of a window, which only the Desktop of the system is given"
            ),
        }
    }
}

impl fmt::Display for WindowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// Why a program could not be started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchError {
    /// Its file could not be started.
    Program(StartError),
    /// Its file is a program that asks for no window.
    NoWindow,
    /// It was asked for as one of the programs of the system, and is none.
    NotOfTheSystem,
}

impl Say for LaunchError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            LaunchError::Program(error) => error.say(to),
            LaunchError::NoWindow => say!(to, "its file is a program that asks for no window"),
            LaunchError::NotOfTheSystem => say!(to, "the system has no program of that name"),
        }
    }
}

impl fmt::Display for LaunchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// What runs behind a window.
enum Runner {
    /// Nothing yet: the window is there, and the program is being started.
    Starting,
    /// The program, in its own address space.
    Process(Arc<Process>),
}

/// A running program.
struct Program {
    /// What its file says about it.
    identity: Arc<Identity>,
    runner: Runner,
    /// Its main window.
    window: Arc<Window>,
    /// Where the frame of the window is to be put, if somebody said.
    at: Option<(i32, i32)>,
    /// The tick at which the program was told to end because the user
    /// wanted it ended, if it was.
    ending: Option<u64>,
}

impl Program {
    fn has_ended(&self) -> bool {
        match &self.runner {
            Runner::Starting => false,
            Runner::Process(process) => process.ended().is_some(),
        }
    }

    /// The number of the program; zero while it is being started.
    fn number(&self) -> u32 {
        match &self.runner {
            Runner::Starting => 0,
            Runner::Process(process) => process.id(),
        }
    }

    /// Whether the program has the background of the screen in place of a
    /// window.
    fn is_backdrop(&self) -> bool {
        self.window.id() == BACKDROP_ID
    }

    /// All windows it has open, the main window last.
    fn windows(&self) -> impl Iterator<Item = Arc<Window>> + use<> {
        let others = match &self.runner {
            Runner::Starting => None,
            Runner::Process(process) => Some(process.other_windows()),
        };
        others.into_iter().flatten().chain([self.window.clone()])
    }

    /// How long it has left its events waiting.
    fn unanswered_ms(&self) -> u64 {
        self.windows().map(|window| window.unanswered_ms()).max().unwrap_or(0)
    }

    /// Tells it to end, whichever of its windows it looks after.
    fn tell_to_end(&self) {
        for window in self.windows() {
            window.send(WindowEvent::Close);
        }
    }

    /// Whether the window with this number is one of them.
    fn has(&self, id: u32) -> bool {
        self.windows().any(|window| window.id() == id)
    }
}

/// What the Task Manager is told of a program with a window.
pub struct ProgramInfo {
    /// The picture that stands for the program.
    pub icon: Icon,
    /// The number of the program; zero while it is being started.
    pub program: u32,
    /// The memory the program has, in bytes.
    pub memory_bytes: u64,
    /// The number of the program's main window.
    pub window: u32,
    /// What the title bar of that window says.
    pub title: String,
    /// The program holds work that is not saved, in any of its windows.
    pub unsaved: bool,
    /// How long the program has left its events waiting, those of the window that has
    /// waited for the longest time; see [`Window::unanswered_ms`].
    pub unanswered_ms: u64,
    /// The program was told to end and has not ended yet.
    pub ending: bool,
}

static PROGRAMS: Mutex<Vec<Program>> = Mutex::new("programs", Vec::new());
/// No more programs are started: the system is shutting down.
static CLOSED: AtomicBool = AtomicBool::new(false);
/// Counts the programs that were started since boot.
static STARTED: AtomicUsize = AtomicUsize::new(0);
/// The ticks at which the Desktop was started again after it had ended.
static RESTARTS: Mutex<Vec<u64>> = Mutex::new("desktop-restarts", Vec::new());

/// A program the Menu lists.
pub struct Listed {
    /// The name the registry knows the program by.
    pub id: String,
    pub program: Arc<Identity>,
}

/// The length of a file and when it was last written: what tells that a
/// file is another one than before though its path is the same.
type Stamp = Option<(u64, Option<Timestamp>)>;

/// The programs the Menu lists, and what they were made of.
struct Listing {
    /// What the registry named when the list was made, each with the
    /// stamp of its file; nothing before it was made for the first time, or if there was no memory
    /// for all of it then.
    named: Option<Vec<(programs::Known, Stamp)>>,
    /// Whoever reads the list has it as it is: it is made anew only when it changes.
    programs: Option<Arc<Vec<Listed>>>,
    /// What the log was last told about values that name no program, so
    /// that it is told once and not after every change.
    told: String,
}

static LISTING: Mutex<Listing> = Mutex::new(
    "listed-programs",
    Listing {
        named: None,
        programs: None,
        told: String::new(),
    },
);
/// The registry may name other programs than the list has.
static LIST_STALE: AtomicBool = AtomicBool::new(true);

/// Tells the program manager that the registry's branch of the system has
/// changed: the kernel's own task reads the list of programs again.
pub fn registry_changed() {
    LIST_STALE.store(true, Ordering::Release);
    task::wake_soon(TaskId::KERNEL);
}

/// Whether the kernel's own task may read a file. On another volume than the root it may
/// not: the disk of that one may take its time for an answer, or not give any, and that
/// task has more to do than to wait for it. For [`refresh`] that is the end of it: such a
/// program would not stay in the Menu anyway, for the next start opens no other volume.
fn is_at_hand(file: &str) -> Result<(), StartError> {
    if let At::Volume(..) = volumes::find(file) { Err(StartError::File(FsError::OtherVolume)) } else { Ok(()) }
}

/// Makes the list of the programs again if the registry may name other
/// programs than it has: those of the system, and those a key names, each
/// as the note of its file describes it. For the kernel's own task, which
/// reads the files.
///
/// The more programs there are, the more memory that takes. If there is none, the list stays what it is; only
/// the first one is made of what there is. Returns after how many milliseconds this is to be tried again then.
pub fn refresh() -> Option<u64> {
    if !LIST_STALE.swap(false, Ordering::AcqRel) || make_list().is_ok() {
        return None;
    }
    LIST_STALE.store(true, Ordering::Release);
    Some(LIST_AGAIN_MS)
}

fn make_list() -> Result<(), NoMemory> {
    let stored = registry::list(programs::BRANCH).ok_or(NoMemory)?;
    let (named, unusable) = programs::list(stored.into_iter().map(|entry| (entry.key, entry.value)))?;
    // A program of the system that is only there to open files of one kind
    // is not in the Menu, and in safe mode only those of the system are. The
    // others are held with the stamp of their files: a newer version that was
    // installed over an older one has the same path.
    let named = named
        .into_iter()
        .filter(|known| programs::of_the_system(&known.id).map_or(!boot::safe_mode(), |own| own.menu))
        .map(|known| {
            let found = is_at_hand(&known.file).ok().and_then(|()| users::on_disk(&known.file, fs::metadata).ok());
            let stamp = found.map(|found| (found.size, found.modified));
            (known, stamp)
        });
    let named: Vec<(programs::Known, Stamp)> = room::gather(named)?;
    let unusable = room::text(|text| write!(text, "{}", Joined("; ", || unusable.iter())))?;
    let first = {
        let mut listing = LISTING.lock();
        if listing.told != unusable {
            if !unusable.is_empty() {
                log_warn!("Programs — {unusable}; what it names is not in the Menu");
            }
            listing.told = unusable;
        }
        if listing.named.as_ref() == Some(&named) {
            return Ok(());
        }
        listing.programs.is_none()
    };
    // The files are read with the list let go of: the Menu opens meanwhile.
    let (mut listed, mut left_out) = (room::list(named.len())?, Vec::new());
    let mut is_whole = true;
    for (known, _) in &named {
        let identity = is_at_hand(&known.file).and_then(|()| Identity::read(&known.file));
        // Without memory for what its file says nobody knows whether a program belongs into the Menu. It must not be
        // missing there until the registry changes the next time.
        if let Err(StartError::Memory(_) | StartError::File(FsError::NoMemory)) = identity {
            if !first {
                return Err(NoMemory);
            }
            is_whole = false;
        }
        let program = match (identity, programs::of_the_system(&known.id)) {
            (Ok(identity), _) => identity,
            // A program of the system is listed whatever became of its
            // file; starting it says what is wrong with the file.
            (Err(_), Some(own)) => Identity::of_the_system(own),
            (Err(error), None) => {
                room::push(&mut left_out, (known, error))?;
                continue;
            }
        };
        listed.push(Listed {
            id: known.id.clone(),
            program: Arc::new(program),
        });
    }
    // Not before the list is made, or the log would have it at each try.
    for (known, error) in left_out {
        log_warn!("Program {} ({}) — {error}; it is not in the Menu", known.id, known.file);
    }
    let listed = Arc::new(listed);
    {
        let mut listing = LISTING.lock();
        listing.named = is_whole.then_some(named);
        listing.programs = Some(listed.clone());
    }
    if first && boot::safe_mode() {
        log_info!("Programs that do not come with the system are not in the Menu (safe mode)");
    }
    // Said when it is so, and not before: whoever reads it finds the new
    // programs in the Menu.
    if !first {
        log_ok!("Changed the programs of the Menu ({})", Joined(", ", || listed.iter().map(|listed| listed.program.title())));
    }
    desktop::programs_changed();
    if is_whole { Ok(()) } else { Err(NoMemory) }
}

/// The programs the Menu lists: those of the system in their order, then
/// the others in the order of their ids. As long as they are the same ones, so is the list.
pub fn listed() -> Arc<Vec<Listed>> {
    LISTING.lock().programs.clone().unwrap_or_default()
}

/// The program of the system with this id.
fn own(id: &str) -> Option<Arc<Identity>> {
    let listed = listed().iter().find(|listed| listed.id == id).map(|listed| listed.program.clone());
    // Before the list was made, and for an id that is none of the list.
    listed.or_else(|| programs::of_the_system(id).map(|own| Arc::new(Identity::of_the_system(own))))
}

/// Where a new window is to be, if the program's own wish is not to count.
#[derive(Clone, Copy, Debug, Default)]
pub struct Place {
    /// Size of the client area.
    pub size: Option<(usize, usize)>,
    /// Top-left corner of the frame.
    pub at: Option<(i32, i32)>,
    /// The most the client area may be, where the size is the program's
    /// own wish: a wish for more is cut down to this.
    pub room: Option<(usize, usize)>,
    /// The number of a window of another program that this one is a panel of: it stays in front of
    /// it.
    pub over: Option<u32>,
}

impl Place {
    /// Size of the client area for a program that wishes for `size`, and for `min_size` at the least.
    pub fn size_for(&self, size: (usize, usize), min_size: (usize, usize)) -> (usize, usize) {
        match (self.size, self.room) {
            (Some(size), _) => size,
            (None, Some(room)) => (size.0.min(room.0).max(min_size.0), size.1.min(room.1).max(min_size.1)),
            (None, None) => size,
        }
    }
}

/// Starts a program in a new window, which the desktop puts where there is
/// room. `argument` is what the program is to open: a file for Notepad, a
/// folder for the File Explorer. Returns the number of the window.
pub fn launch(program: &Identity, argument: Option<String>) -> Result<u32, LaunchError> {
    launch_at(program, argument, Place::default())
}

/// Starts a program like [`launch`], for the desktop, and tells the user if that fails.
///
/// The desktop does not wait for the disk of another volume: a program that is on one is
/// started by the task that looks after those. That one also starts a program that may have to wait until
/// memory of others is on the disk.
pub fn launch_for_desktop(program: Arc<Identity>, argument: Option<String>) {
    let is_at_hand = is_at_hand(&program.file).is_ok() && !swap::is_tight();
    let start = move || {
        if let Err(error) = launch(&program, argument) {
            desktop::notice(&tf!(
                "{name} cannot be opened: {error}.",
                name = program.shown_title(),
                error = shown(&error)
            ));
        }
    };
    if is_at_hand { start() } else { volumes::run_aside(start) }
}

/// Starts one of the programs of the system, by its id, like [`launch`].
pub fn launch_own(id: &str, argument: Option<String>) -> Result<u32, LaunchError> {
    launch_own_at(id, argument, Place::default())
}

/// Starts one of the programs of the system, by its id, in a window whose
/// size and place are not left to the program and the desktop.
pub fn launch_own_at(id: &str, argument: Option<String>, place: Place) -> Result<u32, LaunchError> {
    match own(id) {
        Some(program) => launch_at(&program, argument, place),
        None => {
            log_fail!("Starting {id} — {}", LaunchError::NotOfTheSystem);
            Err(LaunchError::NotOfTheSystem)
        }
    }
}

/// Starts a program like [`launch`], in a window whose size and place are
/// not left to the program and the desktop. One that belongs into a Command Prompt is run by a
/// new one, which stays when it is over.
fn launch_at(program: &Identity, argument: Option<String>, place: Place) -> Result<u32, LaunchError> {
    if program.single
        && let Some(window) = open_window_of(program)
    {
        // The program is told what it was to open this time.
        if let Some(argument) = &argument {
            window.ask_again(argument);
        }
        desktop::post(Command::Raise(window.id()));
        return Ok(window.id());
    }
    #[cfg(feature = "test-mirror")]
    crate::gui::timing::starting(true);
    let result = match own(programs::PROMPT).filter(|_| program.is_for_the_prompt) {
        Some(prompt) => start_file(&prompt.file, [Some(program.file.as_str()), argument.as_deref()], place),
        None => start_file(&program.file, [argument.as_deref(), None], place),
    };
    #[cfg(feature = "test-mirror")]
    crate::gui::timing::starting(false);
    if let Err(error) = result {
        log_fail!("Starting {} — {error}", program.name);
    }
    result
}

/// The window of this program that was opened first, if it runs.
fn open_window_of(program: &Identity) -> Option<Arc<Window>> {
    PROGRAMS
        .lock()
        .iter()
        .find(|running| *running.identity == *program)
        .map(|running| running.window.clone())
}

/// Tells the program with the window `id`, which has one at most and was started once more
/// by another program, what it was to open this time.
pub fn ask_again(id: u32, argument: &str) {
    let window = PROGRAMS.lock().iter().map(|running| &running.window).find(|window| window.id() == id).cloned();
    if let Some(window) = window {
        window.ask_again(argument);
    }
}

/// What the program is to open is told as long as there are no accounts: it can be the name of a
/// file, or a sentence with one in it, and everybody can read the log.
fn log_started(name: &str, id: u32, argument: Option<&str>) {
    match argument.filter(|_| !users::view().has_accounts()) {
        Some(argument) => log_ok!("Started {name} (window {id}, opening {argument})"),
        None => log_ok!("Started {name} (window {id})"),
    }
}

/// Starts the program in a file with a window of its own.
fn start_file(file: &str, words: [Option<&str>; 2], place: Place) -> Result<u32, LaunchError> {
    // What the program is to open travels as its one argument, behind the program that a prompt runs.
    let mut arguments = Vec::new();
    for argument in words.into_iter().flatten() {
        arguments
            .try_reserve_exact(argument.len() + 1)
            .map_err(|_| LaunchError::Program(StartError::Memory(UserMapError::OutOfMemory)))?;
        arguments.extend_from_slice(argument.as_bytes());
        arguments.push(0);
    }
    match user::start_placed(file, &arguments, place) {
        Ok(Some(id)) => Ok(id),
        // A program that asks for no window is none of the programs this
        // is for.
        Ok(None) => Err(LaunchError::NoWindow),
        Err(error) => Err(LaunchError::Program(error)),
    }
}

/// Makes the window of a program that is about to be started: `program` is
/// what its file says about it, `size` and `min_size` are what its note
/// asks for. The program is told about with [`adopt`] once it runs, or the
/// window is given up with [`forget`].
pub fn open_window(
    program: Identity,
    size: (usize, usize),
    min_size: (usize, usize),
    place: Place,
) -> Result<Arc<Window>, WindowError> {
    if CLOSED.load(Ordering::Acquire) {
        return Err(WindowError::ShuttingDown);
    }
    let mut programs = PROGRAMS.lock();
    if program.single
        && let Some(open) = programs.iter().find(|running| *running.identity == program)
    {
        let id = open.window.id();
        drop(programs);
        desktop::post(Command::Raise(id));
        return Err(WindowError::AlreadyOpen(id));
    }
    // The background of the screen is no window that could be one too many.
    if programs.iter().filter(|running| !running.is_backdrop()).count() >= MAX_WINDOWS {
        return Err(WindowError::TooMany);
    }
    programs.try_reserve(1).map_err(|_| WindowError::NoMemory)?;
    let size = place.size_for(size, min_size);
    let window =
        Window::new(&program.title, program.icon, size, min_size, theme::SURFACE, place.over).ok_or(WindowError::NoMemory)?;
    programs.push(Program {
        identity: Arc::new(program),
        runner: Runner::Starting,
        window: window.clone(),
        at: place.at,
        ending: None,
    });
    Ok(window)
}

/// Makes the background of the screen the window of a program that is about
/// to be started: of the Desktop of the system, and of nothing else. Like
/// [`open_window`] otherwise. The window is as large as the part of the
/// screen that windows can use, has the number [`BACKDROP_ID`], and shows
/// the colour of the desktop until the program has drawn.
pub fn open_backdrop(mut program: Identity) -> Result<Arc<Window>, WindowError> {
    if CLOSED.load(Ordering::Acquire) {
        return Err(WindowError::ShuttingDown);
    }
    let is_the_desktop =
        programs::of_the_system(programs::DESKTOP).is_some_and(|own| program.file.eq_ignore_ascii_case(own.file));
    if !is_the_desktop {
        return Err(WindowError::NotTheDesktop);
    }
    let mut programs = PROGRAMS.lock();
    if programs.iter().any(Program::is_backdrop) {
        drop(programs);
        // The desktop gets the keyboard, which is what bringing it to the
        // front means for it.
        desktop::post(Command::Raise(BACKDROP_ID));
        return Err(WindowError::AlreadyOpen(BACKDROP_ID));
    }
    programs.try_reserve(1).map_err(|_| WindowError::NoMemory)?;
    // Without a screen there is no desktop to draw on.
    let fb = framebuffer::info().ok_or(WindowError::NoMemory)?;
    let size = desktop::work_area(fb.width, fb.height);
    let background = theme::backdrop(settings::get().backdrop);
    let window = Window::new_backdrop(&program.title, program.icon, size, background).ok_or(WindowError::NoMemory)?;
    program.name = String::from(BACKDROP_NAME);
    programs.push(Program {
        identity: Arc::new(program),
        runner: Runner::Starting,
        window: window.clone(),
        at: None,
        ending: None,
    });
    Ok(window)
}

/// Starts what is there before the user opens anything: the icons of the desktop, or, in a
/// start for putting things right, Recovery alone. The icons come once that is closed
/// ([`run`]): the system goes on in safe mode then.
pub fn start_first() {
    if !boot::recovery() {
        start_backdrop();
        return;
    }
    log_info!("Recovery is opened in place of the icons of the desktop");
    if launch_own(programs::RECOVERY, None).is_err() {
        // The log says why. The icons and the Menu are better than nothing.
        start_backdrop();
    }
}

/// Starts the Desktop: the program of the system that draws the icons on
/// the background of the screen. What goes wrong is in the log, and in a
/// notice: a desktop without icons does not explain itself.
fn start_backdrop() -> bool {
    let result = match own(programs::DESKTOP) {
        Some(program) => {
            // In the log it has the name of what it does: "desktop" alone
            // is what the kernel calls its own part, the windows and the
            // taskbar.
            let mut program = Identity::clone(&program);
            program.name = String::from(BACKDROP_NAME);
            launch_at(&program, None, Place::default()).map(|_| ())
        }
        None => {
            log_fail!("Starting {BACKDROP_NAME} — {}", LaunchError::NotOfTheSystem);
            Err(LaunchError::NotOfTheSystem)
        }
    };
    match result {
        Ok(()) => true,
        Err(error) => {
            desktop::notice(&tf!("The icons of the desktop cannot be shown: {error}.", error = shown(&error)));
            false
        }
    }
}

/// The Desktop has ended though the system goes on: starts it again, unless
/// that was done [`MAX_RESTARTS`] times within the last minute already. A
/// Desktop that falls again and again is left alone, and the user is told.
fn restart_backdrop() {
    let now = time::ticks();
    let again = {
        let mut restarts = RESTARTS.lock();
        restarts.retain(|&at| now.saturating_sub(at) * time::MS_PER_TICK < RESTART_SPAN_MS);
        let again = restarts.len() < MAX_RESTARTS;
        if again {
            restarts.push(now);
        }
        again
    };
    if again {
        log_info!("The Desktop has ended, and the system goes on: it is started again");
        start_backdrop();
    } else {
        log_fail!(
            "Desktop icons — the Desktop has ended {} times within a minute; it is not started again, and the desktop \
             has no icons until the next start",
            MAX_RESTARTS + 1
        );
        desktop::notify_as(Kind::Problem, Notification {
            title: tr("The Desktop keeps ending and is not started again"),
            text: tr("The desktop has no icons until the next start of the system; the Menu and the windows work as \
                      before."),
        });
    }
}

/// Gives up a window that [`open_window`] made: its program did not start.
pub fn forget(window: &Window) {
    PROGRAMS.lock().retain(|program| program.window.id() != window.id());
}

/// The program for which [`open_window`] made `window` runs: puts the
/// window on the screen. `argument` is what the program was started with,
/// for the log.
pub fn adopt(window: &Window, process: Arc<Process>, argument: Option<&str>) {
    let Some((program, command)) = runs(window, process.clone()) else {
        return;
    };
    STARTED.fetch_add(1, Ordering::Relaxed);
    process.tells(About::Programs, || log_started(&program.name, window.id(), argument));
    desktop::post(command);
}

/// Enters the process of a program for which [`open_window`] made `window`. Returns which
/// program that is and what the desktop is to do with the window, unless the program has
/// been taken off the list meanwhile.
fn runs(window: &Window, process: Arc<Process>) -> Option<(Arc<Identity>, Command)> {
    let mut programs = PROGRAMS.lock();
    let found = programs.iter_mut().find(|program| program.window.id() == window.id())?;
    found.runner = Runner::Process(process);
    let (window, program) = (found.window.clone(), found.identity.clone());
    let command = if found.is_backdrop() {
        Command::AddBackdrop { window, program }
    } else {
        Command::Add { window, at: found.at, program }
    };
    Some((found.identity.clone(), command))
}

/// Puts the first window of a program that ran without one on the screen. [`open_window`]
/// made it.
pub fn show_first(window: &Window, process: Arc<Process>) {
    if let Some((_, command)) = runs(window, process) {
        desktop::post(command);
    }
}

/// Puts another window of a program on the screen, which has its main window there.
pub fn show_another(window: &Arc<Window>, process: &Process) {
    desktop::post(Command::Add {
        window: window.clone(),
        at: None,
        program: identity_of(process),
    });
}

/// Number of programs that were started since boot.
pub fn started() -> usize {
    STARTED.load(Ordering::Relaxed)
}

/// Waits for a program outside the kernel to be over, `timeout_ms` at
/// most. For the kernel's own task, which is the one that cleans up after
/// such programs and does so while it waits.
fn wait_for_process(process: &Process, timeout_ms: u64) -> bool {
    let deadline = Deadline::after_ms(timeout_ms);
    loop {
        user::reap();
        if process.is_gone() {
            return true;
        }
        if deadline.expired() {
            return false;
        }
        task::sleep_ms(time::MS_PER_TICK);
    }
}

/// Frees what a program used and takes its windows off the screen.
fn clean_up(program: Program, timeout_ms: u64) {
    let (name, id) = (program.identity.name.as_str(), program.window.id());
    let over = match &program.runner {
        Runner::Starting => true,
        Runner::Process(process) => {
            // A program that does not end when it is told to is ended all
            // the same: nothing it does can keep it.
            if !wait_for_process(process, timeout_ms) {
                log_warn!("{name} (window {id}) — it did not end within {} seconds of being told to; it is ended now", timeout_ms / 1000);
                process.kill();
                wait_for_process(process, timeout_ms)
            } else {
                true
            }
        }
    };
    if let Runner::Process(process) = &program.runner {
        match process.close_others() {
            0 => {}
            1 => process.tells(About::Programs, || log_info!("Closed the other window of {name}")),
            count => process.tells(About::Programs, || log_info!("Closed the {count} other windows of {name}")),
        }
    }
    if over {
        let stopped = || log_ok!("Stopped {name} (window {id})");
        match &program.runner {
            Runner::Starting => stopped(),
            Runner::Process(process) => process.tells(About::Programs, stopped),
        }
    } else {
        log_fail!("Stopping {name} (window {id}) — it is still busy after {} seconds", timeout_ms / 1000);
    }
    desktop::post(Command::Remove(id));
}

/// Cleans up after the programs that have ended. For the kernel's own task,
/// which is woken whenever a program ends.
pub fn reap() {
    loop {
        let ended = {
            let mut programs = PROGRAMS.lock();
            let index = programs.iter().position(Program::has_ended);
            index.map(|index| programs.remove(index))
        };
        let Some(program) = ended else {
            return;
        };
        // A program that the system had to end leaves no window that could
        // say so: the desktop does.
        if let Runner::Process(process) = &program.runner {
            match process.ended() {
                Some(Ended::Killed | Ended::Faulted(Fault::LostMemory)) => {
                    shortage::tell(process, program.identity.shown_title());
                }
                Some(Ended::Faulted(fault)) => desktop::notice(&tf!(
                    "{name} was closed by the system, because it did something a program may not do: {reason}.",
                    name = program.identity.shown_title(),
                    reason = shown(&fault)
                )),
                // The code of a program that gave up: it found a mistake of
                // its own, or asked for memory and got none.
                Some(Ended::Exited(EXIT_PANIC)) => desktop::notify(Notification {
                    title: &tf!(
                        "{name} closed itself, because it could not go on",
                        name = program.identity.shown_title()
                    ),
                    text: tr("That happens when memory runs out, or when the program has a mistake."),
                }),
                _ => {}
            }
        }
        // The program has returned from its function, or left for good;
        // its task is over in a moment.
        let backdrop = program.is_backdrop();
        let was_recovery = boot::recovery() && own(programs::RECOVERY).is_some_and(|own| own.file == program.identity.file);
        let had_the_screen = first_start::has_ended(&program.identity.file);
        clean_up(program, 1000);
        // The icons of the desktop are not to go because their program did.
        if (backdrop || had_the_screen) && !CLOSED.load(Ordering::Acquire) && users::programs_may_run() {
            if had_the_screen {
                start_backdrop();
            } else {
                restart_backdrop();
            }
        }
        if was_recovery && !CLOSED.load(Ordering::Acquire) && users::programs_may_run() && !has_backdrop() {
            log_info!("Recovery was closed, and the system goes on in safe mode");
            start_backdrop();
        }
    }
}

/// Whether the icons of the desktop are there, or are about to be.
fn has_backdrop() -> bool {
    PROGRAMS.lock().iter().any(Program::is_backdrop)
}

/// The programs with a window that run, in the order they were started in,
/// and behind them the one that draws the background: it has the window
/// with the number [`BACKDROP_ID`], which is none to the user.
pub fn programs() -> Vec<ProgramInfo> {
    let mut running: Vec<(ProgramInfo, Option<Arc<Process>>)> = PROGRAMS
        .lock()
        .iter()
        .map(|program| {
            let process = match &program.runner {
                Runner::Starting => None,
                Runner::Process(process) => Some(process.clone()),
            };
            let info = ProgramInfo {
                icon: program.identity.icon,
                program: program.number(),
                memory_bytes: 0,
                window: program.window.id(),
                title: program.window.title(),
                unsaved: program.windows().any(|window| window.has_unsaved()),
                unanswered_ms: program.unanswered_ms(),
                ending: program.ending.is_some(),
            };
            (info, process)
        })
        .collect();
    // What a program has is looked up with the list let go of: a program
    // that is busy with its memory keeps nobody from starting another.
    for (info, process) in &mut running {
        if let Some(process) = process {
            info.memory_bytes = process.memory_bytes();
        }
    }
    let mut running: Vec<ProgramInfo> = running.into_iter().map(|(info, _)| info).collect();
    // A sort that keeps the order of those that are equal.
    running.sort_by_key(|info| info.window == BACKDROP_ID);
    running
}

/// The main window of the program with this number, if it has one.
pub fn window_of(program: u32) -> Option<u32> {
    PROGRAMS
        .lock()
        .iter()
        .find(|running| running.number() == program && program != 0)
        .map(|running| running.window.id())
}

/// Which program a running one is, for what it tells the user.
pub fn identity_of(process: &Process) -> Arc<Identity> {
    let known = PROGRAMS
        .lock()
        .iter()
        .find(|running| running.number() == process.id())
        .map(|running| running.identity.clone());
    known.unwrap_or_else(|| Arc::new(Identity::of(process)))
}

/// The picture of the program with this number, if it has a window: as the
/// note of its file names or describes it.
pub fn icon_of(program: u32) -> Option<String> {
    PROGRAMS
        .lock()
        .iter()
        .find(|running| running.number() == program && program != 0)
        .map(|running| running.identity.icon_text.clone())
}

/// Whether a program has the window with this number.
pub fn has_window(id: u32) -> bool {
    is_running(id)
}

/// Ends the program of a window because the user wants it ended. The
/// program is told to end at once, without asking about unsaved work; if it
/// has not ended after [`END_TIMEOUT_MS`], the kernel's task ends it. A
/// program that has stopped taking what happens to its window is not told
/// but ended at once. Returns `false` if there is no such program.
pub fn end_program(id: u32) -> bool {
    {
        let mut programs = PROGRAMS.lock();
        let Some(program) = programs.iter_mut().find(|program| program.has(id)) else {
            return false;
        };
        if program.ending.is_some() {
            return true;
        }
        program.ending = Some(time::ticks());
        match &program.runner {
            Runner::Process(process) if program.unanswered_ms() >= NOT_ANSWERING_MS => {
                log_info!(
                    "Ending {} (window {id}) at the request of the user; it does not answer, so it is not asked",
                    program.identity.name
                );
                process.kill();
            }
            _ => {
                log_info!(
                    "Ending {} (window {id}) at the request of the user; it has {} seconds to end by itself",
                    program.identity.name,
                    END_TIMEOUT_MS / 1000
                );
                program.tell_to_end();
            }
        }
    }
    // The kernel's task keeps an eye on the program from here on.
    task::wake_soon(TaskId::KERNEL);
    true
}

/// Ends the programs that were told to end by [`end_program`] and have
/// not. For the kernel's own task. Returns whether a program is still to
/// end, so that the caller looks again after [`END_POLL_MS`].
pub fn end_overdue() -> bool {
    let programs = PROGRAMS.lock();
    let now = time::ticks();
    for program in programs.iter().filter(|program| !program.has_ended()) {
        let overdue = program
            .ending
            .is_some_and(|since| now.saturating_sub(since) * time::MS_PER_TICK >= END_TIMEOUT_MS);
        if let (true, Runner::Process(process)) = (overdue, &program.runner)
            && !process.is_killed()
        {
            // It ends at its next step across the border to the kernel,
            // whatever it is doing, and `reap` takes its window away.
            log_warn!(
                "{} (window {}) — it did not end within {} seconds of being told to; it is ended now",
                program.identity.name,
                program.window.id(),
                END_TIMEOUT_MS / 1000
            );
            process.kill();
        }
    }
    programs.iter().any(|program| program.ending.is_some())
}

/// Whether a program has the window with this number, and is still running.
fn is_running(id: u32) -> bool {
    PROGRAMS.lock().iter().any(|program| program.has(id))
}

/// What all programs are to end for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Shutdown,
    SignOut,
}

impl Purpose {
    /// What the log calls it.
    fn name(self) -> &'static str {
        match self {
            Purpose::Shutdown => "Shutdown",
            Purpose::SignOut => "Signing out",
        }
    }
}

/// First part of a shutdown, and of signing out: every program that holds unsaved work is asked
/// to close the windows that have it, the main window last, which makes it ask
/// the user what to do with the work. Returns `false` if the user chose to go on working instead:
/// what the programs were to end for is off then. Once it `cannot_wait` nobody is asked
/// any more, and what was not answered by then is lost.
pub fn close_unsaved(purpose: Purpose, cannot_wait: &dyn Fn() -> bool) -> bool {
    let unsaved: Vec<(Arc<Identity>, Arc<Window>)> = PROGRAMS
        .lock()
        .iter()
        .flat_map(|program| program.windows().map(|window| (program.identity.clone(), window)))
        .filter(|(_, window)| window.has_unsaved())
        .collect();
    // Behind a lock nobody can be asked, and nobody but the one who has locked the computer is
    // to decide about the work. A battery at its end asks nobody.
    if let Some((program, window)) = unsaved.first()
        && desktop::guard::is_locked()
        && !cannot_wait()
    {
        let (title, id) = (program.title.as_str(), window.id());
        log_info!("{} cancelled: the computer is locked, and {title} (window {id}) holds unsaved work", purpose.name());
        desktop::guard::say_unsaved(program.shown_title());
        return false;
    }
    // It is the kernel's own task that asks, and there may be nobody at the computer.
    let _waits = Waits::for_somebody();
    for (program, window) in unsaved {
        if cannot_wait() {
            break;
        }
        let (name, title) = (program.name.as_str(), program.title.as_str());
        let id = window.id();
        // What the program did for one of its windows may have been for another, too.
        if !window.has_unsaved() || !is_running(id) {
            continue;
        }
        log_info!("{title} (window {id}) holds unsaved work; asking the user what to do with it");
        desktop::post(Command::Raise(id));
        window.close_reset();
        window.request_close();
        let mut deadline = Deadline::after_ms(ANSWER_TIMEOUT_MS);
        let elsewhere = Deadline::after_ms(ELSEWHERE_MS);
        // The window that was brought to the front in place of this one.
        let mut in_front = None;
        loop {
            reap();
            user::reap();
            if !is_running(id) || cannot_wait() {
                break;
            }
            match window.close_answer() {
                CloseAnswer::Declined => {
                    window.close_reset();
                    log_info!("{} cancelled: the user chose to go on working in {name} (window {id})", purpose.name());
                    return false;
                }
                // The user is deciding; that takes as long as it takes.
                CloseAnswer::Prompting => {
                    if in_front.take().is_some() {
                        desktop::post(Command::Raise(id));
                    }
                }
                // The same goes for what the program asks in another window. It comes to this one
                // when it has the answer, and has all its time for it then.
                CloseAnswer::Pending if elsewhere.expired() && let Some(other) = window.waits_for_another() => {
                    deadline = Deadline::after_ms(ANSWER_TIMEOUT_MS);
                    if in_front != Some(other) {
                        log_info!("{title} (window {id}) — the user has something to answer in window {other} first");
                        desktop::post(Command::Raise(other));
                        in_front = Some(other);
                    }
                }
                CloseAnswer::Pending if deadline.expired() => {
                    log_warn!(
                        "{title} (window {id}) — it did not react within {} seconds; its unsaved work is lost",
                        ANSWER_TIMEOUT_MS / 1000
                    );
                    break;
                }
                CloseAnswer::Pending => {}
            }
            task::sleep_ms(20);
        }
    }
    true
}

/// What a program is called, for the user, that holds work which is not saved. `None` if none
/// does.
pub fn with_unsaved_work() -> Option<String> {
    let programs = PROGRAMS.lock();
    let program = programs.iter().find(|program| program.windows().any(|window| window.has_unsaved()))?;
    Some(String::from(program.identity.shown_title()))
}

/// Second part of a shutdown: ends all programs, as [`end_session`] does. No more
/// programs are started afterwards.
pub fn stop_all() {
    CLOSED.store(true, Ordering::Release);
    end_session();
}

/// Ends all programs with a window, the one that was started last first, and the Desktop behind
/// them after all the others. Whoever calls this has made sure that no more are started.
pub fn end_session() {
    reap();
    loop {
        let next = {
            let mut programs = PROGRAMS.lock();
            let index = programs.iter().rposition(|program| !program.is_backdrop()).or(programs.len().checked_sub(1));
            index.map(|index| programs.remove(index))
        };
        let Some(program) = next else {
            break;
        };
        program.tell_to_end();
        // One that is started by hand later is not the guide that the system has opened.
        first_start::has_ended(&program.identity.file);
        clean_up(program, STOP_TIMEOUT_MS);
    }
}
