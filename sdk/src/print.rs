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
//! For a printer the pages go into a file for a while, from which the program `print.app` sends
//! them. That one has a window of its own, in which it shows how far the printer is and what is
//! wrong with it, and goes on when the program that has printed has long ended.
//!
//! A printer behind a USB cable is one of them as long as it is plugged in. Nobody watches the
//! ports all the time: whoever shows the printers has a [`Lookout`], which has `print.app` ask a
//! new one who it is.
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
use duffos_lang::{tf, tr};
use duffos_print::address::Plug;
use duffos_print::page::{Document, Shape};
use duffos_print::raster::Band;
use duffos_print::{Writer, cable};
use duffos_registry::printers;

pub use duffos_print::address::Address;
pub use duffos_print::page::{Colours, DPI, Page, Paper};
pub use duffos_print::picture::Place;
pub use duffos_print::plain::Plain;
pub use duffos_print::Language;
pub use duffos_print::text::{CELL_H, CELL_W, Text};

use crate::Error;
use crate::files::{self as fs, FsError, WriteMode, path};
use crate::gui::window::{Poster, Window};
use crate::sync::{Condvar, Mutex};
use crate::process::{self, Child};
use crate::{env, lang, registry, test_line, time, usb, users};

/// What is written is handed to the disk in pieces of about this size.
const PIECE_BYTES: usize = 256 * 1024;

/// The program that speaks to the printers.
pub const SENDER: &str = "/System/Apps/print.app";
/// What it is told to have a look at the printers that are plugged in.
pub const LOOK_AT_PLUGGED: &str = "--plugged";
/// What that program notes about a printer, for whoever prints next. Everybody can read it.
pub const NOTES: &str = "/tmp/print";

/// The folder with the data of the programs, and the folder in that of one of them where its pages for
/// a printer are.
const DATA: &str = "/Home/AppData";
const PAGES: &str = "print";
/// Where those of the programs of the system are on a computer with accounts.
const OF_THE_SYSTEM: &str = "/Home/AppData/print";

/// Where the pages for a printer are until that program has sent them, for a program of the system.
/// Everybody can read what is in `/tmp`, so with accounts it is a folder of the user's own.
pub fn jobs() -> &'static str {
    if users::has_accounts() { OF_THE_SYSTEM } else { NOTES }
}

/// Whether the pages for a printer may be in this folder: in [`jobs`], in `/tmp`, or among the data of the
/// program that prints.
pub fn is_for_jobs(folder: &str) -> bool {
    // One with `..` in it is another one than it looks.
    let of_a_program = || {
        path::normalize(path::ROOT, folder) == folder
            && path::file_name(folder) == Some(PAGES)
            && path::parent(path::parent(folder)) == DATA
    };
    folder == OF_THE_SYSTEM || folder == NOTES || of_a_program()
}

/// Somewhere pages can go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Printer {
    /// [`AS_PDF`], or that of a printer.
    pub number: u32,
    /// What the user reads.
    pub name: String,
    /// It prints in colour.
    pub colour: bool,
    /// It prints on both sides of a sheet.
    pub both_sides: bool,
    /// It prints a PDF document as it is.
    pub pdf: bool,
}

/// The number of the printer that is always there and is none: it writes a file.
pub const AS_PDF: u32 = 0;

/// The printers there are, and what the user has chosen for all of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Printers {
    /// The one that writes a file first.
    pub printers: Vec<Printer>,
    /// The number of the one that is meant unless the user says another.
    pub default: u32,
    pub paper: Paper,
}

/// Whether an interface is one of a printer that a program can have. In safe mode the system keeps
/// all of them.
pub fn is_printer(device: &usb::Device) -> bool {
    cable::is_printer(&device.class) && !matches!(device.holder, usb::Holder::System(_))
}

/// The printers that are plugged in now.
fn plugged() -> Vec<usb::Device> {
    let mut devices = usb::list().unwrap_or_default();
    devices.retain(is_printer);
    devices
}

/// Whether a printer is one on the network, or is plugged in where it was seen last.
fn is_there(printer: &printers::Printer, plugged: &[usb::Device]) -> bool {
    let Ok(Address::Usb(Plug { vendor, product, .. })) = Address::parse(&printer.address) else { return !printer.is_usb() };
    let is_it = |device: &usb::Device| {
        (device.vendor, device.product) == (vendor, product) && Some(&device.place) == printer.usb_port.as_ref()
    };
    plugged.iter().any(is_it)
}

/// The printers there are now: those of the registry, without the ones that are not plugged
/// in. While the standard printer is one of these, a file is.
pub fn printers() -> Printers {
    let mut stored = printers::read(&registry::list(printers::FOLDER).unwrap_or_default());
    let plugged = plugged();
    stored.printers.retain(|printer| is_there(printer, &plugged));
    let default = stored.default.filter(|number| stored.get(*number).is_some());
    let as_pdf = Printer { number: AS_PDF, name: String::from(tr("Save as PDF")), colour: true, both_sides: false, pdf: false };
    let of_the_registry = stored.printers.into_iter().map(|printer| Printer {
        number: printer.number,
        name: printer.name,
        colour: printer.colour,
        both_sides: printer.both_sides,
        pdf: printer.pdf,
    });
    Printers {
        printers: core::iter::once(as_pdf).chain(of_the_registry).collect(),
        default: default.unwrap_or(AS_PDF),
        paper: stored.paper.and_then(|name| Paper::from_name(&name)).unwrap_or_default(),
    }
}

/// Notices printers that are plugged in or pulled out while somebody looks at the list of
/// them.
///
/// What a new one is has to be asked, and only a program of the system may: `print.app` does it,
/// and writes the answer into the registry.
#[derive(Default)]
pub struct Lookout {
    /// The numbers of the devices that were printers when it looked last.
    seen: Vec<u32>,
}

/// The program that asks, for every lookout of this program. It may still be at it when the panel
/// is closed that has started it, and the system keeps what is left of a program until somebody has
/// heard how it ended: the next lookout does.
static ASKED: Mutex<Option<Child>> = Mutex::new(None);

impl Lookout {
    /// How often to look.
    pub const EVERY_MS: u64 = 500;

    pub fn new() -> Self {
        Self::default()
    }

    /// Looks. Whether the printers may be others than the last time.
    pub fn look(&mut self) -> bool {
        let mut asked = ASKED.lock();
        let is_answered = match &*asked {
            Some(child) => !matches!(child.wait_timeout(0), Ok(None)),
            None => false,
        };
        if is_answered {
            *asked = None;
        }
        let plugged: Vec<u32> = plugged().iter().map(|device| device.device).collect();
        if plugged == self.seen {
            return is_answered;
        }
        if plugged.iter().any(|device| !self.seen.contains(device)) {
            if asked.is_some() {
                // That one began before the new one came. It is asked when this is over.
                return false;
            }
            // Without the program the new one stays unknown, and trying again would not help. It says
            // nothing, but only a program whose output is read has no window, and one would take
            // the keyboard away from whoever is choosing a printer.
            *asked = process::spawn(SENDER, &[LOOK_AT_PLUGGED], true).ok();
        }
        self.seen = plugged;
        true
    }
}

/// What the user wants to have printed, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    pub printer: Printer,
    /// What the user calls the document: the name of its file.
    pub document: String,
    /// The file that is written, for [`AS_PDF`].
    pub file: String,
    pub paper: Paper,
    /// The pages of the document that are wanted, counted from 1.
    pub pages: RangeInclusive<u32>,
    pub copies: u8,
    pub both_sides: bool,
    /// Whether what has a colour is printed in colour.
    pub colour: bool,
}

impl Order {
    /// How many pages that are.
    pub fn count(&self) -> u32 {
        (self.pages.end() + 1).saturating_sub(*self.pages.start())
    }

    /// Whether a file is written, and no printer is there.
    pub fn is_file(&self) -> bool {
        self.printer.number == AS_PDF
    }
}

/// Why something was not printed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unfinished {
    /// The user thought better of it.
    Cancelled,
    /// The file could not be written, or the one with the pages for a printer.
    Failed(FsError),
    /// The program that speaks to the printers could not be started. What is wrong with a printer
    /// itself that program says, in its own window.
    NotSent(Error),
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
    /// The name of what is written, for the user: that of the file, or that of the document.
    name: String,
    /// The name of the printer it is for, if it is for one.
    printer: Option<String>,
    pages: u32,
    finished: AtomicU32,
    /// Whoever writes to the disk holds this meanwhile. So nothing is written any more
    /// once somebody has cancelled, and what there was of the file is gone for good.
    stage: Mutex<Stage>,
    /// All pages are drawn, and on so many of them something is missing: nothing goes on until
    /// the user has said whether they are printed all the same.
    doubt: Mutex<Option<u32>>,
    /// He has.
    answered: Condvar,
    /// The thread that prints has ended in the middle of it.
    is_abandoned: AtomicBool,
    window: Poster,
}

impl Progress {
    /// For an order of the user of this window.
    pub fn new(window: &Window, order: &Order) -> Self {
        let (name, printer) = if order.is_file() {
            (String::from(path::file_name(&order.file).unwrap_or_default()), None)
        } else {
            (order.document.clone(), Some(order.printer.name.clone()))
        };
        Self(Arc::new(Shared {
            name,
            printer,
            pages: order.count(),
            finished: AtomicU32::new(0),
            stage: Mutex::new(Stage::Waiting),
            doubt: Mutex::new(None),
            answered: Condvar::new(),
            is_abandoned: AtomicBool::new(false),
            window: window.poster(),
        }))
    }

    /// The name of the file that is written, or of the document that is printed.
    pub fn name(&self) -> &str {
        &self.0.name
    }

    /// What the user is told when it went well.
    pub fn done(&self) -> String {
        match &self.0.printer {
            None => tf!("Saved as {name}.", name = self.0.name),
            Some(printer) => tf!("Sent to {printer}.", printer = printer),
        }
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
        self.go_on();
    }

    /// Has the window ask whether the pages are printed although something is missing on so many
    /// of them, and waits for the answer.
    fn ask_about(&self, pages: u32) -> Result<(), Unfinished> {
        {
            let mut doubt = self.0.doubt.lock();
            // Whoever gives it up looks here behind that: nobody would answer any more.
            if self.is_over() {
                return Err(Unfinished::Cancelled);
            }
            *doubt = Some(pages);
        }
        self.tell_for_sure();
        drop(self.0.answered.wait_while(self.0.doubt.lock(), |doubt| doubt.is_some()));
        if self.is_over() { Err(Unfinished::Cancelled) } else { Ok(()) }
    }

    /// On how many pages something is missing, as long as the user has not said whether they are
    /// printed all the same.
    pub(crate) fn doubt(&self) -> Option<u32> {
        *self.0.doubt.lock()
    }

    /// He has said so, or has given it up: the thread that prints waits no longer.
    pub(crate) fn go_on(&self) {
        *self.0.doubt.lock() = None;
        self.0.answered.notify_all();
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

    /// The same where the window waits for it. If it has not looked at what it was told before,
    /// there is no room; it will look.
    fn tell_for_sure(&self) {
        while self.0.window.post(PROGRESS) == Err(Error::Busy) {
            if time::sleep_ms(10).is_err() {
                return;
            }
        }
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

    /// Has the program that speaks to the printers send what was written, and then remove it.
    fn hand_on(&self, title: &str, order: &Order) -> Result<(), Unfinished> {
        let mut stage = self.0.stage.lock();
        let Stage::Writing(part) = &*stage else {
            return Err(Unfinished::Cancelled);
        };
        let (number, copies) = (alloc::format!("{}", order.printer.number), alloc::format!("{}", order.copies));
        let mut arguments = alloc::vec![part.as_str(), &number, "--title", title, "--copies", &copies, "--paper", order.paper.name()];
        arguments.extend(order.both_sides.then_some("--both-sides"));
        arguments.extend((!order.colour).then_some("--grey"));
        process::spawn_detached(SENDER, &arguments).map_err(Unfinished::NotSent)?;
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
    /// No page is in colour, whatever is on it.
    is_grey: bool,
    /// On so many pages something is missing.
    lacking: u32,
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
        let colours = if self.is_grey { Colours::Grey } else { colours };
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

    /// Says that something is missing on the page that was printed last: what could not be
    /// drawn. The user hears of it when all pages are there, and before a printer gets them
    /// or a file has its name: he may think better of it.
    pub fn is_incomplete(&mut self) {
        self.lacking += 1;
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

/// Where the pages for a printer go for a while: a path where nothing is.
fn place_for_a_job(order: &Order) -> Result<String, Unfinished> {
    // One that is not of the system may put nothing into the folder of that. It has one of its own, unless
    // another program has its id as well.
    let own = lang::program().filter(|_| !env::is_system()).map(|id| path::join(&path::join(DATA, id), PAGES));
    let folder = match own {
        Some(own) if fs::create_dirs(&own).is_ok() => own,
        _ => {
            fs::create_dirs(jobs())?;
            String::from(jobs())
        }
    };
    beside(&path::join(&folder, path::file_name(&order.document).unwrap_or("print")))
}

/// Prints what was ordered, in this thread. `each` is called for every page that is
/// wanted, with its number, and prints it with [`Job::page`]. `title` is what the document
/// is called.
///
/// The file is only there when all of it is: until then it has another name, and what
/// was there before stays. For a printer it is over when the pages are on their way to it.
pub fn run(title: &str, order: &Order, progress: &Progress, each: &mut dyn FnMut(&mut Job<'_>, u32) -> Result<(), Unfinished>) {
    // PWG raster is what most printers read, and `print.app` reads it for the others.
    let language = if order.is_file() { Language::Pdf } else { Language::Pwg };
    let mut printing = || {
        progress.begin(if order.is_file() { beside(&order.file)? } else { place_for_a_job(order)? })?;
        let page = Page::new(order.paper);
        let mut written = Vec::new();
        let document = Document { title, pages: order.count(), both_sides: None };
        let writer = language.writer(&document, &mut written);
        let mut job = Job { progress, writer, page, is_grey: !order.colour, lacking: 0, band: Band::new(&page), dots: Vec::new(), written };
        for number in order.pages.clone() {
            each(&mut job, number)?;
        }
        if job.lacking > 0 {
            progress.ask_about(job.lacking)?;
        }
        job.writer.finish(&mut job.written);
        job.hand_over()?;
        if order.is_file() { progress.finish(&order.file) } else { progress.hand_on(title, order) }
    };
    end(title, order, progress, printing());
}

/// Prints a whole document that is a PDF already, in this thread: for a printer that reads such
/// ([`Printer::pdf`]), and all of its pages. What the printer makes of it is sharper than any
/// picture of a page, and is there sooner.
pub fn run_pdf(title: &str, order: &Order, progress: &Progress, document: &[u8]) {
    let printing = || {
        progress.begin(place_for_a_job(order)?)?;
        for piece in document.chunks(PIECE_BYTES) {
            progress.write(piece)?;
        }
        progress.hand_on(title, order)
    };
    end(title, order, progress, printing());
}

/// Says what has become of it, to the window and to the tests.
fn end(title: &str, order: &Order, progress: &Progress, result: Result<(), Unfinished>) {
    progress.end(result);
    match result {
        Ok(()) if order.is_file() => test_line!("print", "\"{title}\", {} pages on {}: {}", order.count(), order.paper.name(), order.file),
        Ok(()) => test_line!("print", "\"{title}\", {} pages on {}: on their way to {}", order.count(), order.paper.name(), order.printer.name),
        Err(Unfinished::Cancelled) => test_line!("print", "\"{title}\" was cancelled"),
        Err(Unfinished::Failed(error)) => test_line!("print", "\"{title}\" was given up: {error}"),
        Err(Unfinished::NotSent(error)) => test_line!("print", "\"{title}\" was not sent: {error}"),
    }
    if result == Err(Unfinished::Cancelled) {
        // Nobody waits for that.
        return;
    }
    // This is the last thing the window hears of it.
    progress.tell_for_sure();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usb::{ClassCode, Device, Holder, Speed};

    fn device(product: u16, place: &str, holder: Holder) -> Device {
        let class = ClassCode { class: 7, subclass: 1, protocol: 2 };
        let (place, name) = (place.into(), "Laser".into());
        Device { device: 3, vendor: 0x03f0, product, interface: 0, class, speed: Speed::High, holder, place, name }
    }

    #[test]
    fn a_printer_behind_a_cable_is_there_while_it_is_plugged_in() {
        let printer = |address: &str, port: Option<&str>| printers::Printer {
            number: 1,
            name: "Laser".into(),
            address: address.into(),
            language: "pcl".into(),
            colour: false,
            both_sides: true,
            pdf: false,
            usb_port: port.map(String::from),
        };
        let plugged = [device(0x1234, "5-2", Holder::Nobody)];
        for (address, port, there) in [
            ("usb:03f0:1234:VNB3K00001", Some("5-2"), true),
            ("usb:03f0:1234@5-2", Some("5-2"), true),
            // It was seen at another port last, or another one is there now, or another model.
            ("usb:03f0:1234:VNB3K00001", Some("5"), false),
            ("usb:03f0:1234:VNB3K00001", None, false),
            ("usb:03f0:1235:VNB3K00001", Some("5-2"), false),
            ("usb:3f0", Some("5-2"), false),
            // One on the network has no cable. What is no address is shown, so that it can be removed.
            ("ipp://192.168.1.20/ipp/print", None, true),
            ("192.168.1.20", None, true),
        ] {
            assert_eq!(is_there(&printer(address, port), &plugged), there, "{address} {port:?}");
        }
        assert!(!is_there(&printer("usb:03f0:1234:VNB3K00001", Some("5-2")), &[]));
    }

    #[test]
    fn a_printer_that_the_system_keeps_is_none() {
        assert!(is_printer(&device(1, "5", Holder::Nobody)) && is_printer(&device(1, "5", Holder::Program("Print".into()))));
        assert!(!is_printer(&device(1, "5", Holder::System(String::new()))));
        let mut scanner = device(1, "5", Holder::Nobody);
        scanner.class.class = 0xFF;
        assert!(!is_printer(&scanner));
    }

    #[test]
    fn pages_for_a_printer_are_taken_from_nowhere_else() {
        for folder in ["/tmp/print", "/Home/AppData/print", "/Home/AppData/notepad/print", "/Home/AppData/a b/print"] {
            assert!(is_for_jobs(folder), "{folder}");
        }
        for folder in [
            "",
            "/",
            "print",
            "/tmp",
            "/tmp/print/a",
            "/Home/print",
            "/Home/AppData",
            "/Home/AppData/notepad",
            "/Home/AppData/notepad/print/a",
            "/Home/AppData/notepad/a/print",
            "/Home/AppData/../print",
            "/Home/AppData/./print",
            "/Home/AppData//print",
            "/Users/anna/AppData/notepad/print",
            "/Volumes/STICK/print",
        ] {
            assert!(!is_for_jobs(folder), "{folder}");
        }
    }
}
