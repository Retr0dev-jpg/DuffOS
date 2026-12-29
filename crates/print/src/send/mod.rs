//! Brings a document to a printer, and stays with it until it is printed.
//!
//! A program has written its pages into a file ([`pwg`](crate::pwg)), or has a PDF document.
//! [`send`] asks the printer what it reads, turns the pages into that, sends them, and asks
//! every second how far the printer is. A printer behind a port to which one only sends
//! ([`Address::Raw`]) can be asked nothing: there it is over when it has taken everything. One
//! behind a USB cable ([`by_cable`], [`by_ipp_cable`]) is between the two.
//!
//! What is wrong with a printer is no error as long as somebody can do something about it: it
//! is told ([`News::Trouble`]) and waited for, for hours if need be. Whoever waits decides when
//! that has been long enough, and the wires tell it here
//! ([`WireError::Stopped`](duffos_fetch::WireError::Stopped)).
//!
//! Nothing a printer says is trusted. An answer has [`MOST_ANSWER`] bytes at the most and a
//! time in which it has to come, and one that is no answer of a printer is an error.

mod cable;
mod exchange;
mod translate;

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use duffos_fetch::{Wire, WireError};
use duffos_lang::{Plain, Said, Say, Speaker, Word, say};
use duffos_net::http::{self, Url};

pub use self::cable::{ask_by_cable, by_cable, by_ipp_cable};
use self::exchange::question;
use self::translate::{Out, as_it_is, translate};
use crate::address::Address;
use crate::ipp::{self, Asker, Job, JobState, Message, Printer, Refusal, Ticket, Way};
use crate::page::{Back, Colours, DPI, Paper};
use crate::trouble::Trouble;
use crate::{Language, PrintError, Stop};

/// The longest answer of a printer. One that says all there is about itself has some 20 KiB,
/// and in memory it takes many times that.
pub const MOST_ANSWER: usize = 256 * 1024;
/// What is sent goes out in pieces of so many bytes at the most. An encrypted connection
/// takes no more at a time.
const PIECE_BYTES: usize = 16 * 1024;
/// How long a printer may take to accept a connection.
const CONNECT_MS: u64 = 10_000;
/// How long it may take to answer a question.
const ANSWER_MS: u64 = 15_000;
/// The same for the questions that are asked while something else is waited for.
const LOOK_MS: u64 = 4000;
/// How often it is asked whether a printer that cannot say anything has taken everything.
const TAKEN_MS: u64 = 5000;
/// How often a job is asked about.
const EVERY_MS: u64 = 1000;
/// After how many of these questions the printer itself is asked how it is, if nothing seems
/// to be wrong.
const LOOK_EVERY: u32 = 5;
/// So many of them go unanswered before the printer is given up.
const MOST_UNANSWERED: u32 = 10;
/// How long a printer that has everything may take to say so, if it says nothing else either.
const TAKES_AT_MOST_MS: u64 = 5 * 60 * 1000;
/// How long to wait before a printer that is busy is asked again.
const BUSY_MS: u64 = 5000;

/// The bytes of a document, which are read more than once: for another copy, or for a
/// printer that was busy.
pub trait Original {
    /// How many there are.
    fn len(&mut self) -> Result<u64, Stop>;

    /// Fills the front of `buffer` with the bytes from `offset` on, and says how many it has
    /// fetched: none behind the end.
    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> Result<usize, Stop>;

    fn is_empty(&mut self) -> Result<bool, Stop> {
        Ok(self.len()? == 0)
    }
}

/// A document in memory.
impl Original for &[u8] {
    fn len(&mut self) -> Result<u64, Stop> {
        Ok((**self).len() as u64)
    }

    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> Result<usize, Stop> {
        let rest = usize::try_from(offset).ok().and_then(|offset| self.get(offset..)).unwrap_or_default();
        let count = rest.len().min(buffer.len());
        buffer[..count].copy_from_slice(&rest[..count]);
        Ok(count)
    }
}

/// What is to be done with a document.
pub struct Errand<'a> {
    pub printer: &'a Address,
    /// What a printer reads that does not say it by itself, as its owner knows. PCL if
    /// nobody does.
    pub language: Option<Language>,
    /// What the document is called.
    pub title: &'a str,
    /// Who prints it.
    pub user: &'a str,
    pub copies: u8,
    pub both_sides: bool,
    pub colours: Colours,
    /// The paper of a document that does not say it: a PDF.
    pub paper: Paper,
}

/// How far it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    /// The printer is looked for, and asked what it can do.
    Asking,
    /// The pages before this one have gone to the printer.
    Sending { page: u32, pages: u32 },
    /// The document goes to the printer as it is, and nobody has counted its pages.
    Handing,
    /// The printer has everything, and works on it.
    Printing,
    /// The printer has everything, and is at this page of all with their copies.
    PrintingPage { page: u32, pages: u32 },
    /// The printer has everything, and something else to do first.
    Waiting,
    /// The printer has no room for another document now. It is asked again.
    Busy,
    /// The printer takes nothing at the moment and does not say why.
    Stalled,
    /// Somebody has to do something at the printer.
    Trouble(Trouble),
}

/// The one for whom a document is sent.
pub trait Watch {
    /// There is something new.
    fn news(&mut self, news: News);

    /// Something for the log, in English: the words of the printer for how it is.
    fn note(&mut self, note: &str);

    /// Waits so long, and says whether to go on.
    fn pause(&mut self, ms: u64) -> bool;

    /// Nobody wants the document any more, and the printer, which has all of it, is told so now. Whoever ends the
    /// questions to the printer when the user gives the document up lets this one go to its end.
    fn tells_the_printer(&mut self) {}
}

/// What has become of a document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sent {
    /// The printer has said that everything is printed. If not, it cannot be asked.
    pub is_printed: bool,
    pub language: Language,
    /// What went to the printer.
    pub bytes: u64,
    /// The pages of the document, if they were counted: those of a PDF are not.
    pub pages: Option<u32>,
}

/// Why a document was not printed. The words are whole sentences for people;
/// [`Unsent::note`] has them for the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unsent {
    Cancelled,
    /// The printer cannot be reached.
    Unreachable(WireError),
    /// The printer cannot be spoken to in secret, or does not show who it is.
    NotSecure(Said),
    /// Nobody answers there.
    Silent,
    /// The same of a printer behind a cable, which has no address to look at.
    SilentByCable,
    /// The connection has broken.
    Broken(WireError),
    /// What answers is no printer; and what is wrong with the answer.
    NoPrinter(Said),
    /// The printer has nothing for whoever comes over HTTP, but these words.
    Status { status: u16, words: String },
    Refused(Refusal),
    /// The printer reads nothing that is written here.
    NoLanguage,
    /// The same of one behind a cable: there may be another way to it.
    NoLanguageByCable,
    /// It does not say what it reads.
    NotSaid,
    /// It is not there: its cable is out, or it is switched off.
    Unplugged,
    /// It does not read PDF, or not any more.
    NoPdf,
    /// The document was cancelled at the printer.
    CancelledThere,
    /// The printer could not print the document.
    GivenUp,
    /// The printer had everything, and does not say any more what becomes of it.
    Lost,
    NoMemory,
    /// Something is wrong with the document.
    Document(PrintError),
}

impl From<PrintError> for Unsent {
    fn from(error: PrintError) -> Self {
        Unsent::Document(error)
    }
}

impl From<Stop> for Unsent {
    fn from(stop: Stop) -> Self {
        Unsent::Document(stop.into())
    }
}

impl From<Refusal> for Unsent {
    fn from(refusal: Refusal) -> Self {
        Unsent::Refused(refusal)
    }
}

impl Unsent {
    /// What is wrong with a connection that was there.
    fn broken(error: WireError) -> Self {
        match error {
            WireError::Stopped => Unsent::Cancelled,
            WireError::Quiet => Unsent::Silent,
            error => Unsent::Broken(error),
        }
    }

    /// The same for the log, which goes on behind "was given up: ".
    pub fn note(&self) -> String {
        match self {
            Unsent::Cancelled => String::from("cancelled"),
            Unsent::Unreachable(WireError::Offline(why)) => String::from(*why),
            Unsent::Unreachable(error) => alloc::format!("the printer cannot be reached: {error}"),
            Unsent::NotSecure(why) => alloc::format!("no encrypted connection to the printer: {why}"),
            Unsent::Silent | Unsent::SilentByCable => String::from("the printer does not answer"),
            Unsent::Broken(error) => alloc::format!("the connection to the printer broke: {error}"),
            Unsent::NoPrinter(why) => alloc::format!("what answers is no printer: {why}"),
            Unsent::Status { words, .. } => alloc::format!("the printer answers {words}"),
            Unsent::Refused(refusal) => alloc::format!("the printer refuses: {refusal}"),
            Unsent::NoLanguage | Unsent::NoLanguageByCable => String::from("the printer reads none of the languages there are here"),
            Unsent::NotSaid => String::from("the printer does not say what it reads"),
            Unsent::Unplugged => String::from("the printer is not connected"),
            Unsent::NoPdf => String::from("the printer does not read PDF"),
            Unsent::CancelledThere => String::from("it was cancelled at the printer"),
            Unsent::GivenUp => String::from("the printer has given it up"),
            Unsent::Lost => String::from("the printer had all of it and does not say what becomes of it"),
            Unsent::NoMemory => String::from("not enough memory"),
            Unsent::Document(error) => alloc::format!("the document cannot be printed: {error}"),
        }
    }
}

impl Say for Unsent {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Unsent::Cancelled => say!(to, "Printing was cancelled."),
            Unsent::Unreachable(WireError::Offline(why)) => say!(to, "{why}, and so the printer cannot be reached.", why = Word(why)),
            Unsent::Unreachable(error) => say!(to, "The printer cannot be reached: {why}.", why = error),
            Unsent::NotSecure(why) => say!(
                to,
                "The printer cannot be spoken to in secret: {why}. Without encryption its address begins with ipp://, and others on the network can read what is printed.",
                why = why
            ),
            Unsent::Silent => say!(to, "The printer does not answer. Is it switched on, and is this its address?"),
            Unsent::SilentByCable => say!(to, "The printer does not answer. Switch it off and on again, and then print once more."),
            Unsent::Broken(error) => say!(to, "The connection to the printer broke: {why}.", why = error),
            Unsent::NoPrinter(_) => say!(to, "What answers at this address is no printer that DuffOS can speak to."),
            Unsent::Status { words, .. } => say!(to, "There is no printer at this address: the answer is {status}.", status = Plain(words)),
            Unsent::Refused(refusal) => say!(to, "The printer refuses: {why}.", why = refusal),
            Unsent::NoLanguage => say!(to, "The printer speaks a language of its own that DuffOS does not know."),
            Unsent::NoLanguageByCable => say!(
                to,
                "The printer speaks a language of its own that DuffOS does not know. If it knows AirPrint, add it in the settings by its address on the network."
            ),
            Unsent::NotSaid => say!(to, "The printer does not say which language it reads, and so DuffOS cannot print on it."),
            Unsent::Unplugged => say!(to, "The printer is not connected. Is its cable plugged in, and is it switched on?"),
            Unsent::NoPdf => say!(to, "The printer does not read PDF documents."),
            Unsent::CancelledThere => say!(to, "The document was cancelled at the printer."),
            Unsent::GivenUp => say!(to, "The printer could not print the document, and has given it up."),
            Unsent::Lost => say!(to, "The printer does not answer any more. It had the whole document, and may still print it."),
            Unsent::NoMemory => say!(to, "There is not enough memory."),
            Unsent::Document(error) => say!(to, "The document cannot be printed: {why}.", why = error),
        }
    }
}

impl fmt::Display for Unsent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// A printer that was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub address: Address,
    /// What it says about itself, unless it is one that cannot be asked.
    pub printer: Option<Printer>,
}

/// Asks at one address after the other which printer that is ([`Address::guess`]).
pub fn ask(addresses: &[Address], user: &str, agent: &str, wire: &mut dyn Wire) -> Result<Found, Unsent> {
    // What is wrong with the first address tells most.
    let mut failure = None;
    let mut asked: Option<(&Url, bool)> = None;
    for address in addresses {
        let outcome = match address {
            // The computer behind this port does not answer, whatever is asked of it.
            Address::Ipp(url) if asked.is_some_and(|(other, is_there)| !is_there && other.port == url.port) => continue,
            Address::Ipp(url) => {
                let mut asker = Asker::new(&address.to_string(), user);
                let outcome = about(wire, url, &mut asker, agent, ANSWER_MS);
                asked = Some((url, !matches!(outcome, Err(Unsent::Unreachable(_) | Unsent::Silent))));
                outcome.map(Some)
            }
            Address::Raw { host, port } => {
                let outcome = open(wire, false, host, *port);
                wire.close();
                outcome.map(|()| None)
            }
            // Nothing of the network leads there.
            Address::Usb(_) => Err(Unsent::Unplugged),
        };
        match outcome {
            Ok(printer) => return Ok(Found { address: address.clone(), printer }),
            // There may be something else at another address of the same computer.
            Err(error @ (Unsent::Unreachable(_) | Unsent::Silent | Unsent::Status { status: 404, .. } | Unsent::Refused(Refusal::NotFound))) => {
                failure.get_or_insert(error);
            }
            Err(error) => return Err(error),
        }
    }
    Err(failure.unwrap_or(Unsent::Silent))
}

/// Connects to a printer.
fn open(wire: &mut dyn Wire, secure: bool, host: &str, port: u16) -> Result<(), Unsent> {
    let began_ms = wire.now_ms();
    wire.open(secure, host, port, CONNECT_MS).map_err(|error| {
        let is_late = wire.now_ms().saturating_sub(began_ms) >= CONNECT_MS;
        match error {
            WireError::Stopped => Unsent::Cancelled,
            WireError::Quiet => Unsent::Silent,
            WireError::Failed(_) if is_late => Unsent::Silent,
            WireError::Failed(why) if secure => Unsent::NotSecure(why),
            error => Unsent::Unreachable(error),
        }
    })
}

/// Asks a printer what it is.
fn about(wire: &mut dyn Wire, url: &Url, asker: &mut Asker, agent: &str, ms: u64) -> Result<Printer, Unsent> {
    let answer = question(wire, url, agent, &asker.about(), ms)?;
    let answer = match Refusal::read(&answer) {
        Err(Refusal::Version) => {
            asker.speak_older();
            question(wire, url, agent, &asker.about(), ms)?
        }
        _ => answer,
    };
    Refusal::read(&answer)?;
    Printer::read(&answer).map_err(|error| Unsent::NoPrinter(Said::of(&error)))
}

/// Brings a document to a printer.
///
/// The document goes over the first wire, which waits as long as it takes
/// ([`PatientWire`](duffos_fetch::PatientWire)). Over the second one the printer is asked
/// meanwhile what is the matter, and is told when the document is not wanted any more: that
/// one can be [`WireError::Stopped`] with the first, but not from
/// [`Watch::tells_the_printer`] on.
pub fn send(
    errand: &Errand<'_>,
    original: &mut dyn Original,
    agent: &str,
    (main, other): (&mut dyn Wire, &mut dyn Wire),
    watch: &mut dyn Watch,
) -> Result<Sent, Unsent> {
    let mut sender = Sender {
        errand,
        is_pdf: is_pdf(original)?,
        url: match errand.printer {
            Address::Ipp(url) => Some(url),
            Address::Raw { .. } | Address::Usb(_) => None,
        },
        agent,
        main,
        other,
        watch,
        asker: Asker::new(&errand.printer.to_string(), errand.user),
        bytes: 0,
        pages: None,
        told: Vec::new(),
        early: None,
        sending: None,
    };
    let (language, is_printed) = match errand.printer {
        Address::Ipp(url) => (sender.with_ipp(url, original)?, true),
        Address::Raw { host, port } => (sender.without_a_word(host, *port, original)?, false),
        // Nothing of the network leads there.
        Address::Usb(_) => return Err(Unsent::Unplugged),
    };
    Ok(Sent { is_printed, language, bytes: sender.bytes, pages: sender.pages })
}

/// Whether a document is a PDF, and not one of pages that are pictures.
fn is_pdf(original: &mut dyn Original) -> Result<bool, Stop> {
    let mut begin = [0; 5];
    let mut there = 0;
    while there < begin.len() {
        match original.read_at(there as u64, &mut begin[there..])? {
            0 => break,
            count => there += count,
        }
    }
    Ok(begin == *b"%PDF-")
}

struct Sender<'a> {
    errand: &'a Errand<'a>,
    /// The document is a PDF, and goes to the printer as it is.
    is_pdf: bool,
    /// Where the printer is asked, if it can be.
    url: Option<&'a Url>,
    agent: &'a str,
    main: &'a mut dyn Wire,
    other: &'a mut dyn Wire,
    watch: &'a mut dyn Watch,
    asker: Asker,
    /// What has gone to the printer of the document, with all its copies.
    bytes: u64,
    pages: Option<u32>,
    /// What the printer said of itself and was noted.
    told: Vec<String>,
    /// What it has said to a document before it had all of it.
    early: Option<Message>,
    /// What was said when the document was last on its way.
    sending: Option<News>,
}

impl Sender<'_> {
    // --- A port and nothing else ------------------------------------------

    /// Sends a document to a printer that prints what comes. A connection is a document
    /// there, and so is every copy.
    fn without_a_word(&mut self, host: &str, port: u16, original: &mut dyn Original) -> Result<Language, Unsent> {
        let language = self.errand.language.unwrap_or(Language::Pcl);
        if self.is_pdf && language != Language::Pdf {
            return Err(Unsent::NoPdf);
        }
        let colours = if language == Language::Pcl { Colours::Grey } else { self.errand.colours };
        let way = Way { language, format: String::new(), dpi: DPI, colours, back: Back::Same };
        for _ in 0..self.errand.copies.max(1) {
            self.watch.news(News::Asking);
            open(self.main, false, host, port)?;
            let outcome = self.document(original, &way, self.errand.both_sides).and_then(|()| self.until_taken());
            self.main.close();
            outcome?;
        }
        Ok(language)
    }

    /// Waits until the printer has taken everything. The last part of a document is on its way
    /// still when all of it is sent, and is lost with the connection if the printer has no paper
    /// for it.
    fn until_taken(&mut self) -> Result<(), Unsent> {
        loop {
            match self.main.flush(TAKEN_MS) {
                Err(WireError::Quiet) => self.watch.news(News::Stalled),
                outcome => return outcome.map_err(Unsent::broken),
            }
        }
    }

    // --- IPP ---------------------------------------------------------------

    fn with_ipp(&mut self, url: &Url, original: &mut dyn Original) -> Result<Language, Unsent> {
        self.watch.news(News::Asking);
        let printer = about(self.main, url, &mut self.asker, self.agent, ANSWER_MS)?;
        note(self.watch, &mut self.told, "printer", &printer.reasons);
        if !printer.accepts_jobs {
            return Err(Refusal::Closed.into());
        }
        let way = if self.is_pdf {
            printer.way_as_pdf(self.errand.colours).ok_or(Unsent::NoPdf)?
        } else {
            printer.way(self.errand.colours).ok_or(Unsent::NoLanguage)?
        };
        let mut left = u32::from(self.errand.copies.max(1));
        while left > 0 {
            let copies = left.min(printer.most_copies);
            let job = self.print(url, &printer, &way, copies as u8, original)?;
            self.stay(url, job, self.pages.map(|pages| pages.saturating_mul(copies)))?;
            left -= copies;
        }
        Ok(way.language)
    }

    /// Sends the document, as soon as the printer has room for it.
    fn print(&mut self, url: &Url, printer: &Printer, way: &Way, copies: u8, original: &mut dyn Original) -> Result<Job, Unsent> {
        loop {
            match self.print_now(url, printer, way, copies, original) {
                Err(Unsent::Refused(Refusal::Busy)) => {
                    self.watch.news(News::Busy);
                    if !self.watch.pause(BUSY_MS) {
                        return Err(Unsent::Cancelled);
                    }
                }
                other => return other,
            }
        }
    }

    fn print_now(&mut self, url: &Url, printer: &Printer, way: &Way, copies: u8, original: &mut dyn Original) -> Result<Job, Unsent> {
        let (mut paper, mut both_sides) = (self.errand.paper, self.errand.both_sides && printer.both_sides);
        if !self.is_pdf {
            let first = translate::first_page(original)?;
            paper = first.shape.paper;
            // One page has no other side.
            both_sides &= first.pages != 1;
            if both_sides && !translate::has_room(&first.shape, way) {
                both_sides = false;
                self.watch.note("the pages are too large to be turned for the back of a sheet: they go on one side");
            }
        }
        let ticket = Ticket { title: self.errand.title, way, paper, copies, both_sides };
        let mut message = Vec::new();
        self.asker.print(printer, &ticket).write(&mut message);

        self.early = None;
        open(self.main, self.errand.printer.is_secure(), &url.host, url.port)?;
        let outcome = self.bring(url, &message, original, way, both_sides);
        // Without an answer to all of it the printer may still wait for the rest.
        if outcome.is_ok() { self.main.close() } else { self.main.give_up() }
        let answer = outcome?;
        Refusal::read(&answer)?;
        Job::read(&answer).map_err(|error| Unsent::NoPrinter(Said::of(&error)))
    }

    /// Sends a message with the document behind it, and waits for the answer. The printer has
    /// all of both then.
    fn bring(&mut self, url: &Url, message: &[u8], original: &mut dyn Original, way: &Way, both_sides: bool) -> Result<Message, Unsent> {
        let sent = self
            .deliver(http::post(url, self.agent, ipp::CONTENT_TYPE, None, self.main.ends()).as_bytes())
            .and_then(|()| self.put(message))
            .and_then(|()| self.document(original, way, both_sides))
            .and_then(|()| self.put(&[]));
        match sent {
            Ok(()) => match self.early.take() {
                Some(answer) => Ok(answer),
                None => self.answer(url),
            },
            // A printer that wants no more of a document says so before the end of it, and may
            // hang up then.
            Err(Unsent::Broken(why)) => match exchange::answer(self.main, LOOK_MS, &mut || {}) {
                Ok(answer) => Err(Refusal::read(&answer).err().map_or(Unsent::Broken(why), Unsent::from)),
                Err(_) => Err(Unsent::Broken(why)),
            },
            Err(why) => Err(why),
        }
    }

    /// Waits for what the printer says about a document it has. That may be when it is
    /// printed.
    fn answer(&mut self, url: &Url) -> Result<Message, Unsent> {
        loop {
            // Whoever waits has the wire, and whoever looks at the printer the rest.
            let Self { main, other, watch, asker, agent, told, .. } = self;
            let mut is_there = false;
            let mut look = || is_there = look_at(*other, url, asker, agent, *watch, told, News::Printing);
            match exchange::answer(*main, TAKES_AT_MOST_MS, &mut look) {
                // As long as the printer answers other questions, it works on it.
                Err(Unsent::Silent) if is_there => {}
                other => return other,
            }
        }
    }

    /// Stays with a job until it is over. It has this many pages with its copies, if they were
    /// counted.
    fn stay(&mut self, url: &Url, mut job: Job, pages: Option<u32>) -> Result<(), Unsent> {
        let (mut round, mut unanswered) = (0, 0);
        // What was wrong when the printer was last asked, and is as long as it does not say
        // something else.
        let mut trouble = None;
        loop {
            note(self.watch, &mut self.told, "job", &job.reasons);
            match job.state {
                JobState::Printed => return Ok(()),
                JobState::Cancelled => return Err(Unsent::CancelledThere),
                JobState::Failed => return Err(Unsent::GivenUp),
                JobState::Waiting | JobState::Printing | JobState::Stopped => {}
            }
            // The job knows whether it goes on, and the printer why it does not. With some the
            // job knows nothing of it.
            let seems_wrong = job.state == JobState::Stopped || !job.reasons.is_empty() || trouble.is_some();
            if (seems_wrong || round % LOOK_EVERY == LOOK_EVERY - 1)
                && let Ok(printer) = about(self.other, url, &mut self.asker, self.agent, LOOK_MS)
            {
                note(self.watch, &mut self.told, "printer", &printer.reasons);
                trouble = printer.trouble();
            }
            let shown = trouble.or((job.state == JobState::Stopped).then_some(Trouble::Other));
            self.watch.news(match (shown, job.state) {
                (Some(trouble), _) => News::Trouble(trouble),
                (None, JobState::Waiting) => News::Waiting,
                (None, _) => match (job.pages, pages) {
                    (Some(printed), Some(pages)) if printed < pages => News::PrintingPage { page: printed + 1, pages },
                    _ => News::Printing,
                },
            });
            round += 1;

            if !self.watch.pause(EVERY_MS) {
                self.cancel(url, job.number);
                return Err(Unsent::Cancelled);
            }
            match self.how_is(url, job.number) {
                Ok(now) => (job, unanswered) = (now, 0),
                // It has forgotten what is printed.
                Err(Unsent::Refused(Refusal::NotFound)) => return Ok(()),
                Err(Unsent::Cancelled) => {
                    self.cancel(url, job.number);
                    return Err(Unsent::Cancelled);
                }
                // The printer has the document and prints it, whatever it says to this question:
                // that it is busy, for instance.
                Err(_) if unanswered < MOST_UNANSWERED => unanswered += 1,
                Err(_) => return Err(Unsent::Lost),
            }
        }
    }

    /// Asks how far a job is.
    fn how_is(&mut self, url: &Url, job: i32) -> Result<Job, Unsent> {
        let answer = question(self.main, url, self.agent, &self.asker.job(job), ANSWER_MS)?;
        Refusal::read(&answer)?;
        Job::read(&answer).map_err(|error| Unsent::NoPrinter(Said::of(&error)))
    }

    /// Has the printer forget a job. Otherwise it would go on with it as soon as somebody puts
    /// paper in.
    fn cancel(&mut self, url: &Url, job: i32) {
        self.watch.tells_the_printer();
        let answer = question(self.other, url, self.agent, &self.asker.cancel(job), LOOK_MS);
        self.watch.note(match answer.map(|answer| Refusal::read(&answer)) {
            Ok(Ok(())) => "the printer has cancelled the job",
            _ => "the printer was asked to cancel the job, and has not said that it did",
        });
    }

    // --- The document --------------------------------------------------------

    /// Sends the document in the way the printer wants it.
    fn document(&mut self, original: &mut dyn Original, way: &Way, both_sides: bool) -> Result<(), Unsent> {
        let (is_pdf, title) = (self.is_pdf, self.errand.title);
        let mut sink = |out: Out<'_>| match out {
            Out::Page { page, pages } => {
                self.pages = Some(pages);
                self.tell(News::Sending { page, pages });
                Ok(())
            }
            Out::AsItIs => {
                self.tell(News::Handing);
                Ok(())
            }
            Out::Bytes(bytes) => {
                self.bytes += bytes.len() as u64;
                self.put(bytes)
            }
        };
        if is_pdf { as_it_is(original, &mut sink) } else { translate(original, title, way, both_sides, &mut sink) }
    }

    /// Says how far the sending is.
    fn tell(&mut self, news: News) {
        self.sending = Some(news);
        self.watch.news(news);
    }

    /// Sends a part of what a request brings: with its length in front, for nobody knows how
    /// long all of it is before the last page is written. A printer to which one only sends
    /// gets the bytes and nothing else.
    fn put(&mut self, bytes: &[u8]) -> Result<(), Unsent> {
        if self.url.is_none() {
            return self.deliver(bytes);
        }
        let mut piece = Vec::with_capacity(bytes.len() + 16);
        http::put_piece(bytes, &mut piece);
        self.deliver(&piece)
    }

    /// Sends bytes to the printer, however long it takes. While it takes nothing it is asked
    /// why.
    fn deliver(&mut self, bytes: &[u8]) -> Result<(), Unsent> {
        for piece in bytes.chunks(PIECE_BYTES) {
            let mut outcome = self.main.send(piece);
            let was_quiet = outcome == Err(WireError::Quiet);
            while outcome == Err(WireError::Quiet) {
                match self.url {
                    Some(url) => {
                        self.hear()?;
                        look_at(self.other, url, &mut self.asker, self.agent, self.watch, &mut self.told, News::Stalled);
                    }
                    None => self.watch.news(News::Stalled),
                }
                outcome = self.main.send(&[]);
            }
            outcome.map_err(Unsent::broken)?;
            if was_quiet && let Some(news) = self.sending {
                self.watch.news(news);
            }
        }
        Ok(())
    }

    /// Listens whether a printer that takes nothing more of a document has said something to it
    /// already. One that does not want it need not hang up, and would never take the rest.
    fn hear(&mut self) -> Result<(), Unsent> {
        if self.early.is_some() {
            return Ok(());
        }
        match exchange::answer(self.main, 0, &mut || {}) {
            Ok(answer) => {
                Refusal::read(&answer)?;
                self.early = Some(answer);
                Ok(())
            }
            Err(Unsent::Silent) => Ok(()),
            Err(why) => Err(why),
        }
    }
}

/// Asks a printer that takes nothing, or says nothing, what is the matter, and tells it, or
/// `otherwise` if nothing is. Whether it has answered.
fn look_at(
    wire: &mut dyn Wire,
    url: &Url,
    asker: &mut Asker,
    agent: &str,
    watch: &mut dyn Watch,
    told: &mut Vec<String>,
    otherwise: News,
) -> bool {
    let printer = about(wire, url, asker, agent, LOOK_MS).ok();
    if let Some(printer) = &printer {
        note(watch, told, "printer", &printer.reasons);
    }
    watch.news(printer.as_ref().and_then(Printer::trouble).map_or(otherwise, News::Trouble));
    printer.is_some()
}

/// The most different things one printer has written down. It may go on finding new ones.
const MOST_NOTES: usize = 20;
/// What a job says that goes as it should.
const GOES_WELL: [&str; 4] = ["job-incoming", "job-queued", "job-printing", "job-completed-successfully"];

/// Writes down what a printer or a job says about itself, everything once.
fn note(watch: &mut dyn Watch, told: &mut Vec<String>, whose: &str, reasons: &[String]) {
    if told.len() == MOST_NOTES || reasons.iter().all(|reason| GOES_WELL.contains(&reason.as_str())) {
        return;
    }
    let note = alloc::format!("the {whose} says {}", reasons.join(", "));
    if !told.contains(&note) {
        watch.note(&note);
        told.push(note);
    }
}

#[cfg(test)]
mod tests;
