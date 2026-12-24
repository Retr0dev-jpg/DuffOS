//! A document over a USB cable.
//!
//! A printer that speaks IPP over it is one as on the network, with a line ([`Line`]) where that
//! has connections. To any other goes the document in a language that it reads, and nothing ever
//! says that it is printed. But such a printer can be asked how it is, and many talk while they
//! work.
//!
//! A cable does not end with a document as a connection does. So a printer that has got half of
//! one takes the next for the other half, unless it is told to forget what it has.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use duffos_fetch::{PatientWire, PlainWire, WireError};

use super::translate::{Out, as_it_is, translate};
use super::{Errand, Found, News, Original, Sent, Unsent, Watch, ask, is_pdf, send};
use crate::Language;
use crate::address::Address;
use crate::cable::{Cable, Line, Lines, trouble};
use crate::id::Identity;
use crate::ipp::{Refusal, Way};
use crate::page::{Back, Colours, DPI};
use crate::trouble::Trouble;

/// What is sent goes out in pieces of so many bytes at the most, and the printer has so long for
/// one. The slowest kind of cable takes a fifth of that.
const PIECE_BYTES: usize = 16 * 1024;
const STEP_MS: u64 = 500;
/// After so long without a byte that the printer has taken it is said that it takes none.
const STALL_MS: u64 = 2000;
/// How often a printer is asked how it is that has said what it lacks.
const EVERY_MS: u64 = 1000;
/// After so long it is tried whether it takes something nevertheless.
const TROUBLE_MS: u64 = 10_000;
/// How often it is listened to while it gets a document, and for how long.
const LISTEN_EVERY_MS: u64 = 1000;
const LISTEN_MS: u64 = 10;
/// How long it is listened to when it has everything. It takes a sheet of paper then, or finds
/// that there is none.
const AFTER_MS: u64 = 3000;
/// The most of what it says that is written down.
const MOST_LINES: usize = 20;
const MOST_SIGNS: usize = 120;

/// What wakes a printer that knows PJL, whatever it is doing, and ends a document.
const UNIVERSAL_EXIT: &str = "\x1b%-12345X";
/// Ends a document of PostScript.
const END_OF_FILE: &str = "\x04";
/// How PostScript begins to say what is wrong with a document. It does not read on after that. (With
/// a sheet of paper that is missing it says `PrinterError`, and waits.)
const POSTSCRIPT_ERROR: &str = "%%[ Error:";

/// Asks a printer that speaks IPP over a cable what it is.
pub fn ask_by_cable(lines: &[Line<'_>], user: &str, agent: &str, goes_on: &mut dyn FnMut() -> bool) -> Result<Found, Unsent> {
    let mut wire = PatientWire::new(Lines(lines), goes_on);
    let outcome = ask(&Address::over_a_cable(), user, agent, &mut wire);
    lines.iter().for_each(Line::settle);
    outcome.map_err(|why| of_a_cable(why, lines))
}

/// Brings a document to a printer that speaks IPP over a cable ([`send`]). With two lines it can be
/// asked how it is while it takes the document.
pub fn by_ipp_cable(
    errand: &Errand<'_>,
    original: &mut dyn Original,
    agent: &str,
    lines: &[Line<'_>],
    goes_on: &mut dyn FnMut() -> bool,
    watch: &mut dyn Watch,
) -> Result<Sent, Unsent> {
    let mut outcome = Err(Unsent::Silent);
    for address in Address::over_a_cable() {
        let (mut main, mut other) = (PatientWire::new(Lines(lines), &mut *goes_on), PlainWire::new(Lines(lines)));
        let errand = Errand { printer: &address, ..*errand };
        outcome = send(&errand, original, agent, (&mut main, &mut other), watch);
        if !matches!(outcome, Err(Unsent::Status { status: 404, .. } | Unsent::Refused(Refusal::NotFound))) {
            break;
        }
    }
    lines.iter().for_each(Line::settle);
    outcome.map_err(|why| of_a_cable(why, lines))
}

/// What is wrong, for somebody who sees a cable and no address.
fn of_a_cable(why: Unsent, lines: &[Line<'_>]) -> Unsent {
    match why {
        Unsent::Cancelled => why,
        _ if !lines.iter().all(Line::is_there) => Unsent::Unplugged,
        Unsent::Silent => Unsent::SilentByCable,
        Unsent::NoLanguage => Unsent::NoLanguageByCable,
        why => why,
    }
}

/// Brings a document to a printer behind a cable, in a language that it reads.
pub fn by_cable(
    errand: &Errand<'_>,
    original: &mut dyn Original,
    identity: &Identity,
    cable: &dyn Cable,
    watch: &mut dyn Watch,
) -> Result<Sent, Unsent> {
    watch.news(News::Asking);
    let says_nothing = identity.commands.is_empty();
    let is_pdf = is_pdf(original)?;
    let language = if is_pdf {
        let reads_it = identity.reads(Language::Pdf) || says_nothing && errand.language == Some(Language::Pdf);
        reads_it.then_some(Language::Pdf).ok_or(Unsent::NoPdf)?
    } else {
        identity.language_for(errand.language).ok_or(if says_nothing { Unsent::NotSaid } else { Unsent::NoLanguageByCable })?
    };
    let mut talk = Talk {
        cable,
        watch,
        usual: trouble_of(cable),
        sending: News::Asking,
        shown: News::Asking,
        bytes: 0,
        pages: None,
        is_silent: false,
        line: String::new(),
        lines: 0,
        listened_ms: cable.now_ms(),
        buffer: vec![0; 4096],
    };
    let outcome = talk.all(errand, original, language, identity.knows_pjl());
    let (bytes, pages) = (talk.bytes, talk.pages);
    if outcome.is_err() && bytes > 0 && cable.is_there() {
        cable.reset();
    }
    outcome.map(|()| Sent { is_printed: false, language, bytes, pages })
}

fn trouble_of(cable: &dyn Cable) -> Option<Trouble> {
    cable.status().and_then(trouble)
}

/// What stands before a document and behind it. A printer that knows PJL is told what comes: it may
/// have been left waiting for something else, and some guess wrongly.
fn envelope(language: Language, knows_pjl: bool) -> (String, String) {
    let (name, end) = match language {
        Language::Pcl => ("PCL", ""),
        Language::PostScript => ("POSTSCRIPT", END_OF_FILE),
        Language::Pdf => ("PDF", ""),
        // Nothing says how they are called.
        Language::Pwg | Language::Urf => return (String::new(), String::new()),
    };
    if knows_pjl {
        (alloc::format!("{UNIVERSAL_EXIT}@PJL\r\n@PJL ENTER LANGUAGE={name}\r\n"), [end, UNIVERSAL_EXIT].concat())
    } else {
        (String::new(), end.into())
    }
}

/// A printer that gets a document.
struct Talk<'a> {
    cable: &'a dyn Cable,
    watch: &'a mut dyn Watch,
    /// What it lacked before it got anything. Some say so for ever and lack nothing.
    usual: Option<Trouble>,
    /// How far the document is.
    sending: News,
    /// What was told last.
    shown: News,
    bytes: u64,
    pages: Option<u32>,
    /// It has no way to say something, or what it has does not work.
    is_silent: bool,
    /// What it is saying, up to the end of a line.
    line: String,
    /// So many lines were written down.
    lines: usize,
    /// When it was last listened to.
    listened_ms: u64,
    buffer: Vec<u8>,
}

impl Talk<'_> {
    fn all(&mut self, errand: &Errand<'_>, original: &mut dyn Original, language: Language, knows_pjl: bool) -> Result<(), Unsent> {
        let colours = if language == Language::Pcl { Colours::Grey } else { errand.colours };
        let way = Way { language, format: String::new(), dpi: DPI, colours, back: Back::Same };
        let (front, end) = envelope(language, knows_pjl);
        for _ in 0..errand.copies.max(1) {
            self.put(front.as_bytes())?;
            let mut sink = |out: Out<'_>| match out {
                Out::Page { page, pages } => {
                    self.pages = Some(pages);
                    self.sending = News::Sending { page, pages };
                    self.show(self.sending);
                    Ok(())
                }
                Out::AsItIs => {
                    self.sending = News::Handing;
                    self.show(self.sending);
                    Ok(())
                }
                Out::Bytes(bytes) => self.put(bytes),
            };
            if language == Language::Pdf {
                as_it_is(original, &mut sink)?;
            } else {
                translate(original, errand.title, &way, errand.both_sides, &mut sink)?;
            }
            self.put(end.as_bytes())?;
        }
        self.after()
    }

    fn show(&mut self, news: News) {
        if self.shown != news {
            self.shown = news;
            self.watch.news(news);
        }
    }

    /// Why the cable does not work any more.
    fn broken(&self, error: WireError) -> Unsent {
        if self.cable.is_there() { Unsent::broken(error) } else { Unsent::Unplugged }
    }

    /// Waits so long, unless nobody wants the document any more.
    fn pause(&mut self, ms: u64) -> Result<(), Unsent> {
        if self.watch.pause(ms) { Ok(()) } else { Err(Unsent::Cancelled) }
    }

    /// What it lacks, unless it said the same before it got anything. Without paper nothing is printed,
    /// whenever it said so.
    fn trouble(&self) -> Option<Trouble> {
        trouble_of(self.cable).filter(|trouble| *trouble == Trouble::NoPaper || self.usual != Some(*trouble))
    }

    /// Sends bytes, however long the printer takes for them. One that is slow is asked why.
    fn put(&mut self, bytes: &[u8]) -> Result<(), Unsent> {
        for mut rest in bytes.chunks(PIECE_BYTES) {
            let mut since_ms = self.cable.now_ms();
            while !rest.is_empty() {
                self.pause(0)?;
                let begun_ms = self.cable.now_ms();
                let taken = match self.cable.write(rest, STEP_MS) {
                    Ok(count) => count.min(rest.len()),
                    Err(WireError::Quiet) => 0,
                    Err(error) => return Err(self.broken(error)),
                };
                rest = &rest[taken..];
                self.bytes += taken as u64;
                let now_ms = self.cable.now_ms();
                if taken > 0 {
                    since_ms = now_ms;
                }
                if rest.is_empty() && now_ms.saturating_sub(begun_ms) < STEP_MS {
                    self.show(self.sending);
                } else if self.waits_for_it()? {
                    since_ms = self.cable.now_ms();
                } else if now_ms.saturating_sub(since_ms) >= STALL_MS {
                    // What it has said from the beginning may be the reason after all.
                    self.show(trouble_of(self.cable).map_or(News::Stalled, News::Trouble));
                } else {
                    self.show(self.sending);
                }
                if self.cable.now_ms().saturating_sub(self.listened_ms) >= LISTEN_EVERY_MS {
                    self.listen(LISTEN_MS)?;
                }
            }
        }
        Ok(())
    }

    /// Asks a printer that takes its time how it is, and says whether something was wrong with it.
    /// It is not pressed meanwhile.
    fn waits_for_it(&mut self) -> Result<bool, Unsent> {
        let begun_ms = self.cable.now_ms();
        let Some(mut trouble) = self.trouble() else { return Ok(false) };
        while self.cable.now_ms().saturating_sub(begun_ms) < TROUBLE_MS {
            self.show(News::Trouble(trouble));
            self.listen(LISTEN_MS)?;
            self.pause(EVERY_MS)?;
            let Some(now) = self.trouble() else {
                self.show(self.sending);
                break;
            };
            trouble = now;
        }
        Ok(true)
    }

    /// Stays a little with a printer that has everything, and as long as it takes with one that lacks
    /// something.
    fn after(&mut self) -> Result<(), Unsent> {
        let mut end_ms = self.cable.now_ms().saturating_add(AFTER_MS);
        loop {
            self.pause(0)?;
            self.listen(STEP_MS)?;
            if !self.cable.is_there() {
                return Err(Unsent::Unplugged);
            }
            match self.trouble() {
                Some(trouble) => {
                    self.show(News::Trouble(trouble));
                    end_ms = self.cable.now_ms().saturating_add(AFTER_MS);
                }
                None => {
                    self.show(News::Printing);
                    if self.cable.now_ms() >= end_ms {
                        return self.end_line();
                    }
                }
            }
        }
    }

    /// Hears what the printer has to say.
    fn listen(&mut self, ms: u64) -> Result<(), Unsent> {
        self.listened_ms = self.cable.now_ms();
        if self.is_silent {
            return self.pause(ms);
        }
        match self.cable.read(&mut self.buffer, ms) {
            // Some printers do not wait until they have something to say, but answer at once that they
            // have nothing. Asked again at once they would keep the processor busy.
            Ok(0) => self.pause(ms),
            Ok(count) => {
                for at in 0..count {
                    match self.buffer[at] {
                        sign @ b' '..=b'~' if self.line.len() < MOST_SIGNS => self.line.push(sign as char),
                        b'\n' | b'\r' | 0x0C | 0x04 => self.end_line()?,
                        _ => {}
                    }
                }
                Ok(())
            }
            Err(WireError::Quiet) => Ok(()),
            Err(WireError::Stopped) => Err(Unsent::Cancelled),
            Err(_) if !self.cable.is_there() => Err(Unsent::Unplugged),
            // What it has to say is not worth the document.
            Err(_) => {
                self.is_silent = true;
                Ok(())
            }
        }
    }

    /// Writes down a line that the printer has said.
    fn end_line(&mut self) -> Result<(), Unsent> {
        let line = core::mem::take(&mut self.line);
        let line = line.trim();
        if !line.is_empty() && self.lines < MOST_LINES {
            self.lines += 1;
            self.watch.note(&alloc::format!("the printer says {line}"));
        }
        if line.starts_with(POSTSCRIPT_ERROR) { Err(Unsent::GivenUp) } else { Ok(()) }
    }
}
