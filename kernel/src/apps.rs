//! The program manager: starts the programs, keeps track of them while they
//! run, and cleans up after them.
//!
//! A program is a task with a window. Anything can ask for one to be
//! started: the list of programs on the taskbar, the `notepad` command, the
//! File Explorer when a text file is opened. A program ends by returning
//! from its function; the kernel's own task then frees what it used and
//! takes its window off the screen ([`reap`]). Every start and every end is
//! written to the log.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::drivers::framebuffer::Color;
use crate::gui::desktop::{self, Command};
use crate::gui::icons::Icon;
use crate::gui::terminal::{self, Terminal};
use crate::gui::theme;
use crate::gui::window::{CloseAnswer, Window, WindowEvent};
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::sync::Mutex;
use crate::task::{self, TaskError, TaskId};
use crate::time::Deadline;
use crate::{explorer, notepad, shell};

/// Windows that can be open at the same time.
pub const MAX_WINDOWS: usize = 12;
/// How long a program may take to end after it was told to.
const STOP_TIMEOUT_MS: u64 = 10_000;
/// How long a program may take to react to the request to close its window.
const ANSWER_TIMEOUT_MS: u64 = 10_000;
/// Size of the command prompt's text grid in a new window.
pub const PROMPT_COLUMNS: usize = 80;
pub const PROMPT_ROWS: usize = 25;

/// The programs there are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    CommandPrompt,
    FileExplorer,
    Notepad,
}

/// All programs, in the order of the list on the taskbar.
pub const KINDS: [Kind; 3] = [Kind::Notepad, Kind::FileExplorer, Kind::CommandPrompt];

impl Kind {
    /// What the log calls the program.
    pub fn name(self) -> &'static str {
        match self {
            Kind::CommandPrompt => shell::NAME,
            Kind::FileExplorer => explorer::NAME,
            Kind::Notepad => notepad::NAME,
        }
    }

    /// What the user sees the program called.
    pub fn title(self) -> &'static str {
        match self {
            Kind::CommandPrompt => shell::TITLE,
            Kind::FileExplorer => explorer::TITLE,
            Kind::Notepad => notepad::TITLE,
        }
    }

    fn icon(self) -> Icon {
        match self {
            Kind::CommandPrompt => Icon::Terminal,
            Kind::FileExplorer => Icon::Folder,
            Kind::Notepad => Icon::Notepad,
        }
    }

    /// The size of a new window's client area, the smallest size it can be
    /// given, and its background.
    fn window(self) -> ((usize, usize), (usize, usize), Color) {
        match self {
            Kind::CommandPrompt => (
                Terminal::client_size(PROMPT_COLUMNS, PROMPT_ROWS),
                Terminal::client_size(24, 4),
                terminal::BACKGROUND,
            ),
            Kind::FileExplorer => (explorer::SIZE, explorer::MIN_SIZE, theme::SURFACE),
            Kind::Notepad => (notepad::SIZE, notepad::MIN_SIZE, theme::SURFACE),
        }
    }

    fn run(self, window: Arc<Window>, argument: Option<String>) {
        match self {
            Kind::CommandPrompt => shell::run(window),
            Kind::FileExplorer => explorer::run(window, argument),
            Kind::Notepad => notepad::run(window, argument),
        }
    }
}

/// Why a program could not be started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchError {
    /// [`MAX_WINDOWS`] windows are open.
    TooManyWindows,
    /// No memory for the window.
    NoMemory,
    /// No task for the program.
    Task(TaskError),
    /// The system is shutting down.
    ShuttingDown,
}

impl fmt::Display for LaunchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LaunchError::TooManyWindows => {
                write!(f, "{MAX_WINDOWS} windows are open already; close one first")
            }
            LaunchError::NoMemory => f.write_str("there is not enough memory for another window"),
            LaunchError::Task(error) => write!(f, "{error}"),
            LaunchError::ShuttingDown => f.write_str("the system is shutting down"),
        }
    }
}

/// A running program.
struct Program {
    kind: Kind,
    task: TaskId,
    window: Arc<Window>,
    /// Set by the program's task as the last thing it does.
    ended: Arc<AtomicBool>,
}

static PROGRAMS: Mutex<Vec<Program>> = Mutex::new("programs", Vec::new());
/// No more programs are started: the system is shutting down.
static CLOSED: AtomicBool = AtomicBool::new(false);
/// Counts the programs that were started since boot.
static STARTED: AtomicUsize = AtomicUsize::new(0);

/// Starts a program in a new window, which the desktop puts where there is
/// room. `argument` is what the program is to open: a file for Notepad, a
/// folder for the File Explorer. Returns the number of the window.
pub fn launch(kind: Kind, argument: Option<String>) -> Result<u32, LaunchError> {
    launch_at(kind, argument, None, None)
}

/// Starts a program like [`launch`], in a window with a client area of
/// `size` whose frame has its top-left corner at `at`.
pub fn launch_at(
    kind: Kind,
    argument: Option<String>,
    size: Option<(usize, usize)>,
    at: Option<(i32, i32)>,
) -> Result<u32, LaunchError> {
    let result = start(kind, argument.clone(), size, at);
    let about = argument.map(|argument| alloc::format!(", opening {argument}")).unwrap_or_default();
    match result {
        Ok(id) => log_ok!("Started {} (window {id}{about})", kind.name()),
        Err(error) => log_fail!("Starting {} — {error}", kind.name()),
    }
    result
}

fn start(
    kind: Kind,
    argument: Option<String>,
    size: Option<(usize, usize)>,
    at: Option<(i32, i32)>,
) -> Result<u32, LaunchError> {
    if CLOSED.load(Ordering::Acquire) {
        return Err(LaunchError::ShuttingDown);
    }
    let mut programs = PROGRAMS.lock();
    if programs.len() >= MAX_WINDOWS {
        return Err(LaunchError::TooManyWindows);
    }
    let (default_size, min_size, background) = kind.window();
    let window = Window::new(
        kind.title(),
        kind.icon(),
        size.unwrap_or(default_size),
        min_size,
        background.to_native(),
    )
    .ok_or(LaunchError::NoMemory)?;
    let ended = Arc::new(AtomicBool::new(false));
    let task = {
        let (window, ended) = (window.clone(), ended.clone());
        task::spawn(kind.name(), move || {
            kind.run(window, argument);
            // The rest is up to the kernel's task.
            ended.store(true, Ordering::Release);
            task::wake(TaskId::KERNEL);
        })
        .map_err(LaunchError::Task)?
    };
    let id = window.id();
    programs.push(Program {
        kind,
        task,
        window: window.clone(),
        ended,
    });
    drop(programs);
    STARTED.fetch_add(1, Ordering::Relaxed);
    desktop::post(Command::Add { window, at });
    Ok(id)
}

/// Number of programs that were started since boot.
pub fn started() -> usize {
    STARTED.load(Ordering::Relaxed)
}

/// Frees what a program used and takes its window off the screen.
fn clean_up(program: Program, timeout_ms: u64) {
    let (name, id) = (program.kind.name(), program.window.id());
    if task::join(program.task, timeout_ms) {
        log_ok!("Stopped {name} (window {id})");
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
            let index = programs.iter().position(|program| program.ended.load(Ordering::Acquire));
            index.map(|index| programs.remove(index))
        };
        match ended {
            // The program has returned from its function; its task is over
            // in a moment.
            Some(program) => clean_up(program, 1000),
            None => return,
        }
    }
}

/// Whether the program of a window is still running.
fn is_running(id: u32) -> bool {
    PROGRAMS.lock().iter().any(|program| program.window.id() == id)
}

/// First part of a shutdown: every program that holds unsaved work is asked
/// to close its window, which makes it ask the user what to do with the
/// work. Returns `false` if the user chose to go on working instead: the
/// shutdown is off then.
pub fn close_unsaved() -> bool {
    let unsaved: Vec<(Kind, Arc<Window>)> = PROGRAMS
        .lock()
        .iter()
        .filter(|program| program.window.has_unsaved())
        .map(|program| (program.kind, program.window.clone()))
        .collect();
    for (kind, window) in unsaved {
        let (name, id) = (kind.name(), window.id());
        log_info!("{} (window {id}) holds unsaved work; asking the user what to do with it", kind.title());
        desktop::post(Command::Raise(id));
        window.close_reset();
        window.request_close();
        let deadline = Deadline::after_ms(ANSWER_TIMEOUT_MS);
        loop {
            reap();
            if !is_running(id) {
                break;
            }
            match window.close_answer() {
                CloseAnswer::Declined => {
                    window.close_reset();
                    log_info!("Shutdown cancelled: the user chose to go on working in {name} (window {id})");
                    return false;
                }
                // The user is deciding; that takes as long as it takes.
                CloseAnswer::Prompting => {}
                CloseAnswer::Pending if deadline.expired() => {
                    log_warn!(
                        "{} (window {id}) — it did not react within {} seconds; its unsaved work is lost",
                        kind.title(),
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

/// Second part of a shutdown: ends all programs, the one that was started
/// last first. No more programs are started afterwards.
pub fn stop_all() {
    CLOSED.store(true, Ordering::Release);
    reap();
    loop {
        let Some(program) = PROGRAMS.lock().pop() else {
            break;
        };
        program.window.send(WindowEvent::Close);
        clean_up(program, STOP_TIMEOUT_MS);
    }
}
