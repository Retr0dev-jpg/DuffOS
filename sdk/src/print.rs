//! Printing.
//!
//! A program draws its pages with the canvas it has for its window, larger: a page has
//! 300 dots to the inch ([`Page`]). It says how it draws them, and [`run`] makes of
//! them what goes to the printer that the user has chosen.
//!
//! ```ignore
//! let Some(order) = PrintPanel::new(&name, &|_| 3, "/Home/Documents").run(&window, &mut behind) else { return };
//! let progress = Progress::new(&window, &order);
//! let (theirs, what) = (progress.clone(), order.clone());
//! thread::spawn("printing", move || {
//!     run(&name, &what, &theirs, &mut |job, number| job.page(Colours::Grey, &mut |canvas, top| draw(number, canvas, top)));
//! })?;
//! let printed = show_progress(&window, &mut behind, &progress);
//! ```
//!
//! The panels are `gui::widgets::PrintPanel`, which asks what is to be printed, and
//! `gui::widgets::show_progress`. Pages are drawn by another thread than the one that has
//! the window, so that the window goes on meanwhile and Cancel is heard.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ops::RangeInclusive;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use duffos_gfx::canvas::Canvas;
use duffos_lang::tr;
use duffos_print::page::{Document, Shape};
use duffos_print::raster::Band;
use duffos_print::{Language, Writer};

pub use duffos_print::page::{Colours, DPI, Page, Paper};
pub use duffos_print::plain::Plain;
pub use duffos_print::text::Text;

use crate::Error;
use crate::files::{self as fs, FsError, WriteMode, path};
use crate::gui::window::{Poster, Window};
use crate::sync::Mutex;
use crate::{test_line, time};

/// What is written is handed to the disk in pieces of about this size.
const PIECE_BYTES: usize = 256 * 1024;

/// Somewhere pages can go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Printer {
    /// [`AS_PDF`], or that of a printer.
    pub number: u32,
    /// What the user reads.
    pub name: String,
}

/// The number of the printer that is always there and is none: it writes a file.
pub const AS_PDF: u32 = 0;

/// The printers there are, the one that writes a file first.
pub fn printers() -> Vec<Printer> {
    alloc::vec![Printer { number: AS_PDF, name: String::from(tr("Save as PDF")) }]
}

/// What the user wants to have printed, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    /// The number of the printer.
    pub printer: u32,
    /// The file that is written, for [`AS_PDF`].
    pub file: String,
    pub paper: Paper,
    /// The pages of the document that are wanted, counted from 1.
    pub pages: RangeInclusive<u32>,
}

impl Order {
    /// How many pages that are.
    pub fn count(&self) -> u32 {
        (self.pages.end() + 1).saturating_sub(*self.pages.start())
    }
}

/// Why something was not printed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unfinished {
    /// The user thought better of it.
    Cancelled,
    /// The file could not be written.
    Failed(FsError),
}

impl From<FsError> for Unfinished {
    fn from(error: FsError) -> Self {
        Self::Failed(error)
    }
}

/// How far it is.
enum Stage {
    /// Nothing is written yet.
    Waiting,
    /// What there is of the document is in the file with this path.
    Writing(String),
    Over(Result<(), Unfinished>),
}

/// What the thread that prints and the window that shows it know together.
#[derive(Clone)]
pub struct Progress(Arc<Shared>);

struct Shared {
    /// The name of what is written, for the user.
    name: String,
    pages: u32,
    finished: AtomicU32,
    /// Whoever writes to the disk holds this meanwhile. So nothing is written any more
    /// once somebody has cancelled, and what there was of the file is gone for good.
    stage: Mutex<Stage>,
    /// The thread that prints has ended in the middle of it.
    is_abandoned: AtomicBool,
    window: Poster,
}

impl Progress {
    /// For an order of the user of this window.
    pub fn new(window: &Window, order: &Order) -> Self {
        Self(Arc::new(Shared {
            name: String::from(path::file_name(&order.file).unwrap_or_default()),
            pages: order.count(),
            finished: AtomicU32::new(0),
            stage: Mutex::new(Stage::Waiting),
            is_abandoned: AtomicBool::new(false),
            window: window.poster(),
        }))
    }

    /// The name of the file that is written.
    pub fn name(&self) -> &str {
        &self.0.name
    }

    /// How many pages are finished, and how many are wanted.
    pub fn pages(&self) -> (u32, u32) {
        (self.0.finished.load(Ordering::Relaxed).min(self.0.pages), self.0.pages)
    }

    /// What has become of it, once it is over.
    pub fn result(&self) -> Option<Result<(), Unfinished>> {
        if self.0.is_abandoned.load(Ordering::Acquire) {
            self.end(Err(Unfinished::Failed(FsError::NoMemory)));
        }
        match &*self.0.stage.lock() {
            Stage::Over(result) => Some(*result),
            _ => None,
        }
    }

    /// Whether it is over: whoever takes long over a page looks at this now and then.
    pub fn is_over(&self) -> bool {
        self.result().is_some()
    }

    /// Gives it up, unless it is over: from now on nothing is written, and there is no
    /// file.
    pub fn cancel(&self) {
        self.end(Err(Unfinished::Cancelled));
    }

    /// The last words of a thread that prints and ends alone
    /// ([`Builder::spawn_alone`](crate::thread::Builder::spawn_alone)): nothing will come any
    /// more. It is over when somebody asks for the result, as if there had been too little
    /// memory, and that is what it nearly always is.
    pub fn abandon(&self) {
        self.0.is_abandoned.store(true, Ordering::Release);
        self.tell();
    }

    /// Tells the window that something has changed.
    fn tell(&self) {
        // That one finds out by itself how far it is. If it has not looked at all that
        // it was told before, it will.
        let _ = self.0.window.post(PROGRESS);
    }

    /// What is written goes into this file from now on, which nobody else has.
    fn begin(&self, part: String) -> Result<(), Unfinished> {
        let mut stage = self.0.stage.lock();
        match &*stage {
            Stage::Waiting => {
                fs::write(&part, &[], WriteMode::Replace)?;
                *stage = Stage::Writing(part);
                Ok(())
            }
            _ => Err(Unfinished::Cancelled),
        }
    }

    fn write(&self, bytes: &[u8]) -> Result<(), Unfinished> {
        match &*self.0.stage.lock() {
            Stage::Writing(part) => Ok(fs::write(part, bytes, WriteMode::Append)?),
            _ => Err(Unfinished::Cancelled),
        }
    }

    /// Puts what was written in the place it is for.
    fn finish(&self, target: &str) -> Result<(), Unfinished> {
        // The new file is on the disk before the old one gives way to it.
        fs::sync(target)?;
        let mut stage = self.0.stage.lock();
        let Stage::Writing(part) = &*stage else {
            return Err(Unfinished::Cancelled);
        };
        fs::replace(part, target)?;
        // Nobody is told that it is saved before that is so.
        fs::sync(target)?;
        *stage = Stage::Over(Ok(()));
        Ok(())
    }

    /// Says what has become of it, if nobody has yet.
    fn end(&self, result: Result<(), Unfinished>) {
        let mut stage = self.0.stage.lock();
        match &*stage {
            Stage::Over(_) => return,
            Stage::Writing(part) if result.is_err() => {
                // What there is of it is of no use to anybody. If it cannot be removed,
                // there is nothing to do about it.
                let _ = fs::remove(part);
            }
            _ => {}
        }
        *stage = Stage::Over(result);
    }
}

/// The value a window hears when there is news about something that is printed.
pub(crate) const PROGRESS: u64 = u64::MAX;

/// A document that is being printed. [`run`] hands it out.
pub struct Job<'a> {
    progress: &'a Progress,
    writer: Box<dyn Writer>,
    page: Page,
    band: Band,
    /// What was drawn last, as dots, and what was not handed to the disk yet.
    dots: Vec<u8>,
    written: Vec<u8>,
}

impl Job<'_> {
    /// What a page is like.
    pub fn paper(&self) -> &Page {
        &self.page
    }

    /// Prints a page. `draw` is called once for each band of it, from the top to the
    /// bottom, with a white canvas and the line of the page that this begins with: so a
    /// page is never in memory as a whole. `Painter::with_origin` draws at the places of
    /// the page.
    ///
    /// The colours of the look do not belong on paper: with dark windows they are light.
    pub fn page(&mut self, colours: Colours, draw: &mut dyn FnMut(&mut Canvas<'_>, i32)) -> Result<(), Unfinished> {
        let page = self.page;
        let shape = Shape::new(page.paper, DPI, colours);
        self.writer.begin_page(&shape, &mut self.written);
        for (top, lines) in page.bands() {
            draw(&mut self.band.canvas(lines), top);
            self.dots.clear();
            self.band.lines(lines, colours, &mut self.dots);
            self.writer.lines(&self.dots, &mut self.written);
            if self.written.len() >= PIECE_BYTES {
                self.hand_over()?;
            }
        }
        self.writer.end_page(&mut self.written);
        self.hand_over()?;
        self.progress.0.finished.fetch_add(1, Ordering::Relaxed);
        self.progress.tell();
        Ok(())
    }

    fn hand_over(&mut self) -> Result<(), Unfinished> {
        self.progress.write(&self.written)?;
        self.written.clear();
        Ok(())
    }
}

/// A path beside `target` where nothing is.
fn beside(target: &str) -> Result<String, Unfinished> {
    let folder = path::parent(target);
    // No more of the name than leaves room for the rest: file systems count bytes, or units
    // of UTF-16, and there are never more of those.
    let name = path::file_name(target).unwrap_or_default();
    let name = &name[..name.floor_char_boundary(200)];
    for number in 0..100 {
        let ending = if number == 0 { String::from("part") } else { alloc::format!("{number}.part") };
        let part = path::join(folder, &alloc::format!("{name}.{ending}"));
        match fs::metadata(&part) {
            Ok(_) => {}
            Err(FsError::NotFound) => return Ok(part),
            Err(error) => return Err(error.into()),
        }
    }
    Err(FsError::AlreadyExists.into())
}

/// Prints what was ordered, in this thread. `each` is called for every page that is
/// wanted, with its number, and prints it with [`Job::page`]. `title` is what the document
/// is called.
///
/// The file is only there when all of it is: until then it has another name, and what
/// was there before stays.
pub fn run(title: &str, order: &Order, progress: &Progress, each: &mut dyn FnMut(&mut Job<'_>, u32) -> Result<(), Unfinished>) {
    let mut printing = || {
        progress.begin(beside(&order.file)?)?;
        let page = Page::new(order.paper);
        let mut written = Vec::new();
        let document = Document { title, pages: order.count(), both_sides: None };
        let writer = Language::Pdf.writer(&document, &mut written);
        let mut job = Job { progress, writer, page, band: Band::new(&page), dots: Vec::new(), written };
        for number in order.pages.clone() {
            each(&mut job, number)?;
        }
        job.writer.finish(&mut job.written);
        job.hand_over()?;
        progress.finish(&order.file)
    };
    let result = printing();
    progress.end(result);
    match result {
        Ok(()) => test_line!("print", "\"{title}\", {} pages on {}: {}", order.count(), order.paper.name(), order.file),
        Err(Unfinished::Cancelled) => test_line!("print", "\"{title}\" was cancelled"),
        Err(Unfinished::Failed(error)) => test_line!("print", "\"{title}\" was given up: {error}"),
    }
    if result == Err(Unfinished::Cancelled) {
        // Nobody waits for that.
        return;
    }
    // This is the last thing the window hears of it, and it waits for it. If it has not
    // looked at what it was told before, there is no room; it will look.
    while progress.0.window.post(PROGRESS) == Err(Error::Busy) {
        if time::sleep_ms(10).is_err() {
            return;
        }
    }
}
