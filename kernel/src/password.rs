//! Looking at a password, and making what is kept of a new one.
//!
//! That takes memory and time on purpose (`duffos_secrets::password`), and the system goes
//! on meanwhile: the work is done in a task of its own ([`TASK`]), which is as urgent as
//! the program in front and no more, so the desktop, the drivers and the sound go before
//! it. The memory is there for that task alone and goes back with it
//! ([`crate::mm::workspace`]).
//!
//! How much memory and time a new password takes depends on the memory of the computer.
//! What an old one takes stands with what is kept of it.

use alloc::string::String;
use alloc::sync::Arc;

use duffos_guard::panel::Secret;
use duffos_lang::t;
use duffos_secrets::password::{self as model, Block, Strength};

use crate::klog::test_line;
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::phys;
use crate::mm::workspace::Workspace;
use crate::random;
use crate::sync::Mutex;
use crate::task::{self, Level};
use crate::time;

/// What the task is called that does the work.
const TASK: &str = "password";
/// How long to wait for random numbers, if there is nothing yet to make them from.
const RANDOM_WAIT_MS: u64 = 3_000;

/// Why nobody can say anything about a password.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// There is too little memory at the moment.
    NoMemory,
    /// There are no random numbers, without which no password can be kept.
    NoRandomNumbers,
}

impl Trouble {
    /// The reason, for the user. To be translated where it is shown.
    pub fn words(self) -> &'static str {
        match self {
            Trouble::NoMemory => t!("There is not enough memory to look at the password. Close a program and try again."),
            Trouble::NoRandomNumbers => t!("The computer has not collected enough random numbers yet. Try again in a moment."),
        }
    }
}

/// How much work a new password makes on this computer.
pub fn strength() -> Strength {
    model::strength_for(memory_of_the_computer())
}

/// The same for the password of a disk.
pub fn strength_for_disk() -> Strength {
    model::strength_for_disk(memory_of_the_computer())
}

fn memory_of_the_computer() -> u64 {
    let (_, tracked) = phys::frame_counts();
    tracked as u64 * PAGE_SIZE
}

/// The memory it takes to look at a password of which one of these is kept, or at a new one:
/// so much is not to be given to programs.
pub fn memory_for<'a>(kept: impl Iterator<Item = &'a str>) -> usize {
    kept.filter_map(|text| model::memory_needed(text).ok()).fold(strength().memory_bytes(), usize::max)
}

/// Whether `typed` is the password that `kept` was made of. What is no such text fits
/// nothing.
pub fn check(typed: &Secret, kept: &str) -> Result<bool, Trouble> {
    let Ok(bytes) = model::memory_needed(kept) else {
        return Ok(false);
    };
    let (typed, kept) = (typed.clone(), String::from(kept));
    let is_right = with_memory(bytes, move |memory| model::check(typed.text().as_bytes(), &kept, memory))?;
    Ok(is_right.unwrap_or(false))
}

/// The text that is kept of a new password.
pub fn make(typed: &Secret) -> Result<String, Trouble> {
    if !random::wait_until_ready(RANDOM_WAIT_MS, &|| false) {
        return Err(Trouble::NoRandomNumbers);
    }
    let mut salt = [0; 16];
    random::fill(&mut salt);
    let (typed, strength) = (typed.clone(), strength());
    let made = with_memory(strength.memory_bytes(), move |memory| {
        model::make(typed.text().as_bytes(), salt, strength, memory)
    })?;
    // The strength is one of those there are, and it has the memory it asks for.
    made.map_err(|_| Trouble::NoMemory)
}

/// Something to be done, and what came of it.
struct Job<W, T> {
    work: Mutex<Option<W>>,
    result: Mutex<Option<T>>,
}

impl<W: FnOnce() -> T, T> Job<W, T> {
    fn run(&self) {
        let work = self.work.lock().take();
        if let Some(work) = work {
            let result = work();
            *self.result.lock() = Some(result);
        }
    }
}

/// Does `work` with `bytes` of memory in a task of its own, and waits for it.
pub fn with_memory<T: Send + 'static>(
    bytes: usize,
    work: impl FnOnce(&mut [Block]) -> T + Send + 'static,
) -> Result<T, Trouble> {
    aside(move || match Workspace::new(bytes) {
        Ok(mut memory) => (Some(work(memory.blocks())), bytes),
        Err(_) => (None, 0),
    })
    .and_then(|(result, _)| result)
    .ok_or(Trouble::NoMemory)
}

/// The same for work that tries several passwords, one after the other: it says for each how much
/// memory it wants, and gives that back before it asks for more. The answer has besides how much
/// it was given in all.
pub fn with_memory_for_each<T: Send + 'static>(
    work: impl FnOnce(&mut dyn FnMut(usize) -> Option<Workspace>) -> T + Send + 'static,
) -> Result<(T, usize), Trouble> {
    aside(move || {
        let mut given = 0;
        let result = work(&mut |bytes| {
            let memory = Workspace::new(bytes).ok()?;
            given += bytes;
            Some(memory)
        });
        (result, given)
    })
    .ok_or(Trouble::NoMemory)
}

/// Does something in a task of its own, and waits for it. If there is no place for another task,
/// the calling one does it. `work` says besides with how many bytes of memory it was done.
fn aside<T: Send + 'static>(work: impl FnOnce() -> (T, usize) + Send + 'static) -> Option<(T, usize)> {
    let job = Arc::new(Job { work: Mutex::new("password-work", Some(work)), result: Mutex::new("password-result", None) });
    let theirs = job.clone();
    let since = time::uptime_ms();
    match task::spawn_at(TASK, Level::Front, move || theirs.run()) {
        Ok(task) => {
            task::join(task, u64::MAX);
        }
        Err(_) => job.run(),
    }
    let done = job.result.lock().take();
    test_line!(
        "password",
        "worked through {} KiB for {} ms; {} MiB are free again",
        done.as_ref().map_or(0, |(_, bytes)| bytes / 1024),
        time::uptime_ms() - since,
        phys::frame_counts().0 as u64 * PAGE_SIZE / (1024 * 1024)
    );
    done
}
