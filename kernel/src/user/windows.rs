//! The windows of a program: its main window, which its note has asked for, and
//! those it opens while it runs.
//!
//! A program means a window by its number, which no other window ever had. The
//! number is looked for among the windows of that program and nowhere else, so
//! that of a window of somebody else is as good as none. The main window goes by
//! zero as well: that is what the programs say that know of one window only.
//!
//! A program whose note asks for no window can open one all the same. It becomes
//! its main window, and from then on nothing tells the program from one that has
//! asked in its note.
//!
//! The main window stays for as long as the program runs. The others can be closed
//! before, and are when the program ends ([`Process::close_others`]).

use alloc::string::String;
use alloc::sync::Arc;

use duffos_abi::window::{MAX_WINDOWS, OPEN_TOOL};
use duffos_abi::{Error, WindowSpec};

use super::access::{copy_in, text_in};
use super::loader::SMALLEST_WINDOW;
use super::process::Process;
use super::start::StartError;
use super::telling::About;
use super::level;
use crate::apps::{self, Identity};
use crate::arch::cpu;
use crate::drivers::framebuffer;
use crate::gui::desktop::{self, Command};
use crate::gui::theme;
use crate::gui::window::{BACKDROP_ID, Further, Window};
use crate::klog::log_info;
use crate::mm::memmap::PAGE_SIZE;
use crate::mm::user::set_aside;
use crate::sync::SpinLock;

/// The longest title a window can be given, in characters.
const MAX_TITLE_CHARS: usize = 200;
/// The longest side a program can ask for its window, in pixels. No screen is as
/// large as that; what the screen has room for is not the program's to know.
pub(super) const MAX_ASKED_SIDE: u64 = 1 << 14;

/// The windows that a program has open.
pub(super) struct Windows {
    /// The main window has the first place.
    places: SpinLock<[Option<Arc<Window>>; MAX_WINDOWS]>,
}

impl Windows {
    /// The windows of a program that is started with this one, or with none.
    pub(super) fn new(main: Option<Arc<Window>>) -> Self {
        let mut places = [const { None }; MAX_WINDOWS];
        places[0] = main;
        Self { places: SpinLock::new("program-windows", places) }
    }

    /// The main window, if the program has a window at all.
    pub(super) fn main(&self) -> Option<Arc<Window>> {
        self.places.lock()[0].clone()
    }

    /// All of them, the main window first.
    pub(super) fn all(&self) -> impl Iterator<Item = Arc<Window>> + use<> {
        let places = self.places.lock().clone();
        places.into_iter().flatten()
    }

    /// Whether the window with this number is one of them.
    pub(super) fn has(&self, number: u64) -> bool {
        self.places.lock().iter().flatten().any(|window| u64::from(window.id()) == number)
    }

    /// The window that the program means by `number`.
    pub(super) fn named(&self, number: u64) -> Result<Arc<Window>, Error> {
        let places = self.places.lock();
        let place = match number {
            0 => 0,
            _ => places
                .iter()
                .position(|window| window.as_ref().is_some_and(|window| u64::from(window.id()) == number))
                .ok_or(Error::NoWindow)?,
        };
        // Which place that is follows from a number that the program has chosen.
        cpu::speculation_barrier();
        places[place].clone().ok_or(Error::NoWindow)
    }

    fn has_room(&self) -> bool {
        self.places.lock().iter().any(Option::is_none)
    }

    /// Enters a window. Whoever does has asked whether there is room, and has kept the
    /// other threads of the program from taking it since.
    fn add(&self, window: Arc<Window>) {
        if let Some(place) = self.places.lock().iter_mut().find(|place| place.is_none()) {
            *place = Some(window);
        }
    }

    /// Takes the windows out that `which` names. The main window stays.
    fn take(&self, which: &dyn Fn(&Window) -> bool) -> impl Iterator<Item = Arc<Window>> + use<> {
        let mut taken = [const { None }; MAX_WINDOWS];
        let mut places = self.places.lock();
        for (place, taken) in places.iter_mut().zip(&mut taken).skip(1) {
            if place.as_deref().is_some_and(which) {
                *taken = place.take();
            }
        }
        drop(places);
        taken.into_iter().flatten()
    }
}

impl Process {
    /// The windows of the program besides its main window.
    pub fn other_windows(&self) -> impl Iterator<Item = Arc<Window>> + use<> {
        let [_, others @ ..] = self.windows.places.lock().clone();
        others.into_iter().flatten()
    }

    /// The program is over, or about to be: takes all its windows off the screen but
    /// for the main window, which is the program manager's. Returns how many those
    /// were.
    pub fn close_others(&self) -> usize {
        self.windows.take(&|_| true).map(|window| take_off(&window)).count()
    }
}

/// Takes a window off the screen that is none of the windows of its program any more.
fn take_off(window: &Window) {
    window.close();
    desktop::post(Command::Remove(window.id()));
}

/// A title as a program passes it: one line, and no longer than a title bar could
/// ever show.
pub(super) fn title_in(process: &Process, title: u64, title_len: u64) -> Result<String, Error> {
    let title = text_in(process, title, title_len)?;
    Ok(title.chars().filter(|character| !character.is_control()).take(MAX_TITLE_CHARS).collect())
}

/// The two sides of a client area as a program asks for them.
fn size_in(width: u32, height: u32) -> Result<(usize, usize), Error> {
    if u64::from(width.max(height)) > MAX_ASKED_SIDE || (width == 0) != (height == 0) {
        return Err(Error::BadArgument);
    }
    Ok((width as usize, height as usize))
}

/// How many frames the pixels of a window of this size take.
pub(super) fn frames_for((width, height): (usize, usize)) -> usize {
    (width * height * size_of::<u32>()).div_ceil(PAGE_SIZE as usize)
}

/// The size of a client area, cut down to what the screen has room for: no window is larger.
/// `None` without a screen.
pub(super) fn in_room((width, height): (usize, usize)) -> Option<(usize, usize)> {
    let screen = framebuffer::info()?;
    let (most_width, most_height) = desktop::work_area(screen.width, screen.height);
    let (frame_width, frame_height) = desktop::frame_size(0, 0);
    Some((width.min(most_width.saturating_sub(frame_width)), height.min(most_height.saturating_sub(frame_height))))
}

/// Opens a window for a program, as a record in its memory says. Answers the number of
/// the window.
pub(super) fn open(process: &Arc<Process>, spec: u64, spec_len: u64) -> Result<u64, Error> {
    let mut bytes = [0; size_of::<WindowSpec>()];
    if spec_len != bytes.len() as u64 {
        return Err(Error::BadArgument);
    }
    copy_in(process, spec, &mut bytes)?;
    let spec: WindowSpec = duffos_abi::from_bytes(&bytes).ok_or(Error::BadArgument)?;
    let is_tool = match spec.flags {
        0 => false,
        OPEN_TOOL => true,
        _ => return Err(Error::BadArgument),
    };
    let (width, height) = size_in(spec.width, spec.height)?;
    if width == 0 {
        return Err(Error::BadArgument);
    }
    let min_size = match size_in(spec.min_width, spec.min_height)? {
        (0, 0) => SMALLEST_WINDOW,
        min_size => min_size,
    };
    let title = title_in(process, spec.title, spec.title_len.into())?;

    // That is so before there is memory for it: what a program asks for beyond that would be
    // memory for nothing.
    let min_size = in_room(min_size).ok_or(Error::NoMemory)?;
    let size = in_room((width.max(min_size.0), height.max(min_size.1))).ok_or(Error::NoMemory)?;

    // One thread after the other: each window is some megabytes, and the places are counted.
    let _turn = process.turn_at_long_data()?;
    let main = process.windows.main();
    // The background of the screen has no other window in front of which one could stay.
    if is_tool && main.as_ref().is_none_or(|main| main.id() == BACKDROP_ID) {
        return Err(Error::BadArgument);
    }
    if !process.windows.has_room() {
        return Err(Error::TooManyWindows);
    }
    // Its pixels do not count as memory of the program. They are not to come out of what is
    // kept back for everybody.
    let room = set_aside(frames_for(size)).ok_or(Error::NoMemory)?;
    let window = match &main {
        None => apps::open_window(Identity::of(process), size, min_size, Default::default())
            .map_err(|error| StartError::Window(error).to_abi())?,
        Some(main) => {
            let place = Further::take().ok_or(Error::TooManyWindows)?;
            main.another(place, process.name(), size, min_size, theme::SURFACE, is_tool).ok_or(Error::NoMemory)?
        }
    };
    drop(room);
    if !title.is_empty() {
        window.set_title(&title);
    }
    // Whoever knows this call knows that things can be to look otherwise.
    window.draws_by_theme();
    // First the program has it, then it is on the screen: when the desktop says that this
    // window is in front, it is known whose it is.
    process.windows.add(window.clone());
    process.tells(About::Windows, || {
        log_info!(
            "{} (program {}) opened {} window (window {})",
            process.name(),
            process.id(),
            if main.is_some() { "another" } else { "its" },
            window.id()
        );
    });
    if main.is_some() {
        apps::show_another(&window, process);
    } else {
        apps::show_first(&window, process.clone());
    }
    // Another thread may have guessed the number and closed it before the desktop was told that
    // it is there. Nobody would take it off the screen any more.
    if window.is_closed() {
        desktop::post(Command::Remove(window.id()));
    }
    Ok(window.id().into())
}

/// Closes a window of the program that is not its main window.
pub(super) fn close(process: &Process, number: u64) -> Result<u64, Error> {
    let window = process.windows.named(number)?;
    let Some(window) = process.windows.take(&|other| other.id() == window.id()).next() else {
        // It is the main window, or another thread has been faster.
        let is_main = process.windows.has(window.id().into());
        return Err(if is_main { Error::BadArgument } else { Error::NoWindow });
    };
    process.tells(About::Windows, || {
        log_info!("{} (program {}) closed window {}", process.name(), process.id(), window.id());
    });
    take_off(&window);
    // If it was in front, the program is not any more. The desktop says so of windows that
    // are there, and this one is not.
    level::follow(process);
    Ok(0)
}
