//! The parts the windows of the programs are built from: buttons, scroll
//! bars, text fields, and the panels that ask the user something in the
//! middle of a window.
//!
//! Nothing here keeps the program waiting on its own: a button or a scroll
//! bar is drawn and asked where it is, and the program decides what a click
//! means. The exception are the panels ([`Dialog`], [`Chooser`],
//! [`PrintPanel`] and [`pick_file`]), which take over the window until the
//! user has answered.
//!
//! The controls themselves are in `duffos-gfx`, because the kernel draws
//! panels with them too; what is here needs a window or the files.

mod chooser;
mod dialog;
mod picker;
mod print;

pub use chooser::{Choice, Chooser};
pub use dialog::Dialog;
pub use duffos_gfx::controls::{
    Edited, Look, MENU_COPY, MENU_CUT, MENU_PASTE, MENU_REDO, MENU_SELECT_ALL, MENU_UNDO, SWITCH_SIZE, Scrollbar, Slider,
    TICK_BOX, TICK_LINE, TextField, Touch, button, button_rects, button_width, cells_of, edit_key, edit_menu, edit_menu_items,
    icon_button, icon_text_button, option_ring, shortened, stepped, switch, tick_box, wrap,
};
pub use picker::{ChooserPanel, looks_like_text, pick_file, pick_folder, way_to};
pub use print::{PrintPanel, show_progress};

use alloc::vec::Vec;

use duffos_abi::user;
use duffos_fs::FsError;
use duffos_fs::block::BlockError;
use duffos_fs::words::PROTECTED;
use duffos_gfx::controls::panel_over;
use duffos_lang::{english, t, tr};

use super::canvas::{Canvas, Rect};
use super::font::CELL_W;
use super::painter::Painter;
use super::theme;
use super::window::{Cursor, Window, WindowEvent};
use crate::time;

/// Width of a character in pixels.
const CELL: i32 = CELL_W as i32;
/// The first of the items that stand for the buttons of a panel, in the
/// menu the right button opens beside its text field.
const MENU_ANSWER: u16 = 0xFE00;

// --- Plain words ---------------------------------------------------------------

/// Says in plain words why something could not be done with a file or a
/// folder: a sentence in the language in use, for the screen.
pub fn explain(error: FsError) -> &'static str {
    tr(plain_words(error))
}

/// The same sentence in English, which the log is written in whatever the
/// language in use is, and so are the lines for the tests.
pub fn explain_in_english(error: FsError) -> &'static str {
    english(plain_words(error))
}

fn plain_words(error: FsError) -> &'static str {
    match error {
        FsError::NotFound => t!("It is not there any more."),
        FsError::NotAFolder => t!("That is a file, not a folder."),
        FsError::IsAFolder => t!("That is a folder, not a file."),
        FsError::AlreadyExists => t!("There is already something with this name."),
        FsError::FolderNotEmpty => t!("The folder is not empty."),
        FsError::InvalidName => t!("A name cannot be empty and cannot contain any of  \\ / : * ? \" < > |"),
        FsError::NameTooLong => t!("The name is too long."),
        FsError::RootFolder => t!("That cannot be done with the disk as a whole."),
        FsError::IntoItself => t!("A folder cannot be put into itself."),
        FsError::NoSpace => t!("There is no room left on the disk."),
        FsError::TooManyFiles => t!("The disk has as many files as it can have. Delete some that are not needed any more."),
        FsError::FileTooLarge => t!("The file would be larger than this disk can store."),
        FsError::BeyondEnd => t!("The file is shorter than that."),
        FsError::NotAllowed(user::NEEDS_ADMINISTRATOR) => t!("Only an administrator may do this."),
        FsError::NotAllowed(PROTECTED) => t!("It is protected, or its folder is. The rights can be changed in Properties."),
        // Who is refused may be a program of the system as well: some files
        // are for nobody.
        FsError::NotAllowed(_) => t!("The system protects this and does not allow it."),
        FsError::NoMemory => t!("There is not enough memory."),
        FsError::Corrupt(_) => t!("The disk holds something that makes no sense. It may be damaged."),
        FsError::Unsupported(_) => t!("The disk is of a kind that cannot be used."),
        FsError::Disk(BlockError::DeviceError) => t!("The disk reports an error where this is. It may be wearing out."),
        FsError::ReadOnly(_) | FsError::Disk(BlockError::WriteProtected) => {
            t!("The disk is write-protected: nothing can be saved on it or changed.")
        }
        FsError::Disk(_) => t!("The disk did not answer. It may have been taken out."),
        FsError::NotMounted => t!("There is no disk to keep files on."),
        FsError::OtherVolume => t!("That cannot be done from one disk to another."),
        FsError::InUse => t!("It is in use at the moment."),
        FsError::Locked => t!("It is encrypted, and nobody has typed its password."),
    }
}

// --- Panels ------------------------------------------------------------------

/// Blank space between a panel and the edge of the window, at least.
const PANEL_MARGIN: i32 = 12;
/// Blank space between the edge of a panel and what is on it.
const PANEL_INSET: i32 = 18;
/// What an event did to a panel.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Handled {
    /// Nothing that shows.
    Ignored,
    /// It looks different now.
    Changed,
    /// The user has answered.
    Done,
}

/// Something that takes over a window until the user has answered.
trait Panel {
    /// Finds its place in a client area.
    fn place(&mut self, client: Rect);
    fn rect(&self) -> Rect;
    /// Whether it has the window for itself: nothing shows behind it.
    fn fills(&self) -> bool {
        false
    }
    fn paint(&self, painter: &mut Painter<'_, '_>);
    fn handle(&mut self, window: &Window, event: WindowEvent) -> Handled;
    /// Whether a thread posts this value for the panel and not for the program.
    fn waits_for(&self, _value: u64) -> bool {
        false
    }
    /// Makes the answer the one that changes nothing.
    fn cancel(&mut self);
    /// How many milliseconds pass before [`Self::look`] is asked the next time, for a panel
    /// that waits for more than the user.
    fn looks_every(&self) -> Option<u64> {
        None
    }
    /// Looks how far that is.
    fn look(&mut self) -> Handled {
        Handled::Ignored
    }
}

/// Gives the program back what came while a panel was shown and is for the program.
fn hand_back(window: &Window, for_later: Vec<WindowEvent>) {
    // The first one is put back last, so that it is the next one. What has ended the panel
    // comes behind them all.
    for event in for_later.into_iter().rev() {
        window.unread(event);
    }
}

/// Shows a panel in the middle of a window and lets the user deal with it.
/// `behind` draws what the window shows otherwise. With `stays`, a request
/// to close the window leaves the panel where it is: for the panel that
/// asks what to do about exactly that. What comes meanwhile and is not for the
/// panel is there for the program when it asks for its next event.
fn run_panel(window: &Window, behind: &mut dyn FnMut(&mut Canvas<'_>), panel: &mut dyn Panel, stays: bool) {
    window.set_cursor(Cursor::Arrow);
    let mut redraw = true;
    let mut for_later = Vec::new();
    let mut looked_at = time::uptime_ms();
    loop {
        if redraw {
            let (width, height) = window.size();
            panel.place(Rect::new(0, 0, width as i32, height as i32));
            // In one go, so that the screen never shows the window without
            // the panel in between.
            window.draw(|canvas| {
                let bounds = canvas.bounds();
                let mut painter = if panel.fills() {
                    let mut painter = Painter::new(canvas);
                    painter.fill(bounds, theme::SURFACE);
                    painter
                } else {
                    behind(canvas);
                    let mut painter = Painter::new(canvas);
                    panel_over(&mut painter, bounds, panel.rect());
                    painter
                };
                panel.paint(&mut painter);
                bounds
            });
        }
        let event = match panel.looks_every() {
            None => window.next_event(),
            // However much comes from the user, it is looked in time.
            Some(every) => {
                let left = every.saturating_sub(time::uptime_ms().saturating_sub(looked_at));
                match if left > 0 { window.next_event_timeout(left) } else { None } {
                    Some(event) => event,
                    None => {
                        looked_at = time::uptime_ms();
                        match panel.look() {
                            Handled::Done => return hand_back(window, for_later),
                            handled => redraw = handled == Handled::Changed,
                        }
                        continue;
                    }
                }
            }
        };
        let handled = match event {
            WindowEvent::CloseRequest if stays => {
                window.close_prompting();
                Handled::Ignored
            }
            // These are for the program: it finds them when it asks for
            // its next event.
            event @ (WindowEvent::Close | WindowEvent::CloseRequest) => {
                window.unread(event);
                panel.cancel();
                Handled::Done
            }
            WindowEvent::Resized => Handled::Changed,
            event @ WindowEvent::Posted(value) if panel.waits_for(value) => panel.handle(window, event),
            // So are these: a thread that is done says so once, and what the
            // program was started again for is asked for once. It hears of them
            // behind the panel, since nothing can happen in front of one.
            event @ (WindowEvent::Posted(_) | WindowEvent::Again) => {
                for_later.push(event);
                Handled::Ignored
            }
            event => panel.handle(window, event),
        };
        match handled {
            Handled::Done => return hand_back(window, for_later),
            Handled::Changed => redraw = true,
            Handled::Ignored => redraw = false,
        }
    }
}
