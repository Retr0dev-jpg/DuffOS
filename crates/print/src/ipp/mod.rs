//! IPP: how a printer on the network is spoken to.
//!
//! A message goes to the printer as the body of an HTTP request of the kind
//! `application/ipp`, and one comes back as the body of the answer. Whoever prints
//!
//! 1. asks the printer who it is and what it can read ([`Asker::about`],
//!    [`Printer::read`]);
//! 2. sends the document behind [`Asker::print`], in the way the printer takes it
//!    ([`Printer::way`]), and learns the number of the job ([`Job::read`]);
//! 3. asks with [`Asker::job`] how far it is until it has ended ([`JobState::is_over`]).
//!    If it has stopped, the printer knows why ([`Printer::trouble`]).
//!
//! The standards are RFC 8010 for the bytes ([`Message`]) and RFC 8011 for what they
//! mean; what is about rasters is in PWG 5102.4, and what is about AirPrint in no
//! standard.

mod message;

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use duffos_lang::{Plain, Say, Speaker, say};

use crate::id::clean;
use crate::page::{Back, Colours, DPI, Paper};
use crate::trouble::Trouble;
use crate::{Language, PrintError};

pub use message::{Attribute, Group, Message, Value, group, kind};

/// What the body of such a request is, for HTTP.
pub const CONTENT_TYPE: &str = "application/ipp";
/// The port of an address that names none.
pub const PORT: u16 = 631;

/// What a printer can be asked, with the numbers of the standard.
mod operation {
    pub const PRINT_JOB: u16 = 0x0002;
    pub const CANCEL_JOB: u16 = 0x0008;
    pub const JOB_ATTRIBUTES: u16 = 0x0009;
    pub const PRINTER_ATTRIBUTES: u16 = 0x000B;
}

/// What is asked about a printer.
const ABOUT: [&str; 16] = [
    "printer-info",
    "printer-name",
    "printer-make-and-model",
    "printer-state",
    "printer-state-reasons",
    "printer-is-accepting-jobs",
    "document-format-supported",
    "color-supported",
    "copies-supported",
    "media-supported",
    "print-color-mode-supported",
    "sides-supported",
    "pwg-raster-document-resolution-supported",
    "pwg-raster-document-sheet-back",
    "pwg-raster-document-type-supported",
    "urf-supported",
];

/// What is asked about a job.
const ABOUT_A_JOB: [&str; 4] = ["job-id", "job-state", "job-state-reasons", "job-impressions-completed"];

/// The longest name of a document and of a user, in bytes.
const LONGEST_NAME: usize = 255;

/// Asks a printer. Each request has a number of its own.
pub struct Asker {
    /// The address of the printer, as `ipp://192.168.1.20/ipp/print`.
    printer: String,
    /// Who asks. The printer may show it, and let nobody else stop the job.
    user: String,
    version: (u8, u8),
    asked: u32,
}

impl Asker {
    pub fn new(printer: &str, user: &str) -> Self {
        Self { printer: printer.into(), user: cut(user), version: (2, 0), asked: 0 }
    }

    /// Asks in the older way from now on. The way out if a printer refuses with
    /// [`Refusal::Version`].
    pub fn speak_older(&mut self) {
        self.version = (1, 1);
    }

    /// Who the printer is, what it can do, and how it is.
    pub fn about(&mut self) -> Message {
        let mut message = self.request(operation::PRINTER_ATTRIBUTES, None);
        add(&mut message, "requested-attributes", ABOUT.map(Value::keyword).into());
        message
    }

    /// Prints a document, whose bytes follow behind the message.
    ///
    /// What a printer has not said it knows is not asked of it: some refuse a document
    /// because of one word.
    pub fn print(&mut self, printer: &Printer, ticket: &Ticket<'_>) -> Message {
        let mut message = self.request(operation::PRINT_JOB, None);
        add(&mut message, "job-name", vec![Value::Text(kind::NAME, cut(ticket.title))]);
        add(&mut message, "document-format", vec![Value::Text(kind::FORMAT, ticket.way.format.clone())]);

        message.groups.push(Group { kind: group::JOB, attributes: Vec::new() });
        if printer.most_copies > 1 {
            let copies = u32::from(ticket.copies).clamp(1, printer.most_copies);
            add(&mut message, "copies", vec![Value::Integer(copies as i32)]);
        }
        if printer.papers.contains(&ticket.paper) {
            add(&mut message, "media", vec![Value::keyword(ticket.paper.standard_name())]);
        }
        if printer.both_sides {
            let sides = if ticket.both_sides { "two-sided-long-edge" } else { "one-sided" };
            add(&mut message, "sides", vec![Value::keyword(sides)]);
        }
        let colours = match ticket.way.colours {
            Colours::Grey => "monochrome",
            Colours::Rgb => "color",
        };
        if printer.colour_modes.iter().any(|mode| mode == colours) {
            add(&mut message, "print-color-mode", vec![Value::keyword(colours)]);
        }
        message
    }

    /// How far a job is.
    pub fn job(&mut self, number: i32) -> Message {
        let mut message = self.request(operation::JOB_ATTRIBUTES, Some(number));
        add(&mut message, "requested-attributes", ABOUT_A_JOB.map(Value::keyword).into());
        message
    }

    /// Stops a job the printer has already: it would print it otherwise as soon as
    /// somebody puts paper in, long after the user has given it up.
    pub fn cancel(&mut self, number: i32) -> Message {
        self.request(operation::CANCEL_JOB, Some(number))
    }

    /// What every request begins with. The order of the first ones is prescribed.
    fn request(&mut self, code: u16, job: Option<i32>) -> Message {
        self.asked += 1;
        let first = Group { kind: group::OPERATION, attributes: Vec::new() };
        let mut message = Message { version: self.version, code, number: self.asked, groups: vec![first] };
        add(&mut message, "attributes-charset", vec![Value::Text(kind::CHARSET, "utf-8".into())]);
        add(&mut message, "attributes-natural-language", vec![Value::Text(kind::LANGUAGE, "en".into())]);
        add(&mut message, "printer-uri", vec![Value::Text(kind::URI, self.printer.clone())]);
        if let Some(job) = job {
            add(&mut message, "job-id", vec![Value::Integer(job)]);
        }
        add(&mut message, "requesting-user-name", vec![Value::Text(kind::NAME, self.user.clone())]);
        message
    }
}

/// Adds an attribute to the last group.
fn add(message: &mut Message, name: &str, values: Vec<Value>) {
    if let Some(group) = message.groups.last_mut() {
        group.attributes.push(Attribute { name: name.into(), values });
    }
}

/// A name that is not longer than one may be.
fn cut(name: &str) -> String {
    name[..name.floor_char_boundary(LONGEST_NAME)].into()
}

/// What the user wants of a document, and how it is sent.
pub struct Ticket<'a> {
    pub title: &'a str,
    pub way: &'a Way,
    pub paper: Paper,
    pub copies: u8,
    pub both_sides: bool,
}

/// The way in which a printer takes a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Way {
    pub language: Language,
    /// The name of the language, as the printer writes it.
    pub format: String,
    pub dpi: u32,
    pub colours: Colours,
    /// How it wants the pages for the back of its sheets.
    pub back: Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrinterState {
    Idle,
    Printing,
    Stopped,
}

/// What a printer has said about itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Printer {
    /// The name somebody has given it, or else its maker and model.
    pub name: String,
    pub model: String,
    pub state: PrinterState,
    /// The words of the standard for what is the matter with it: for the log.
    pub reasons: Vec<String>,
    pub accepts_jobs: bool,
    pub colour: bool,
    /// The papers it knows, of those there are here.
    pub papers: Vec<Paper>,
    /// More than so many copies it does not make by itself, and at least one: whoever
    /// wants more sends the document again.
    pub most_copies: u32,
    /// Whether it can print on both sides.
    pub both_sides: bool,
    colour_modes: Vec<String>,
    /// The names of the languages it reads.
    formats: Vec<String>,
    /// What it takes as PWG raster: dots to the inch, and kinds of colours.
    raster_dpi: Vec<u32>,
    raster_types: Vec<String>,
    raster_back: Back,
    /// What it takes as URF: the parts of a text such as `W8,SRGB24,RS300-600,DM1`.
    urf: Vec<String>,
}

impl Printer {
    /// Reads the answer to [`Asker::about`].
    pub fn read(answer: &Message) -> Result<Self, PrintError> {
        const OF_IT: u8 = group::PRINTER;
        let texts = |name: &str| answer.texts(OF_IT, name).map(String::from).collect::<Vec<_>>();
        let state = match answer.number(OF_IT, "printer-state") {
            Some(3) => PrinterState::Idle,
            Some(4) => PrinterState::Printing,
            Some(5) => PrinterState::Stopped,
            _ => return Err(PrintError::CONTRADICTS),
        };
        let is = |name: &str| match answer.get(OF_IT, name)?.first()? {
            Value::Boolean(is) => Some(*is),
            _ => None,
        };
        let names = ["printer-info", "printer-make-and-model", "printer-name"].map(|name| clean(answer.text(OF_IT, name).unwrap_or_default()));
        let papers = texts("media-supported");
        let most_copies = match answer.get(OF_IT, "copies-supported").and_then(|values| values.first()) {
            Some(Value::Range(_, most)) => u32::try_from(*most).unwrap_or(1).max(1),
            _ => 1,
        };
        let resolutions = answer.get(OF_IT, "pwg-raster-document-resolution-supported").unwrap_or_default();
        Ok(Self {
            name: names.iter().find(|name| !name.is_empty()).cloned().unwrap_or_default(),
            model: names[1].clone(),
            state,
            reasons: reasons(answer, OF_IT, "printer-state-reasons"),
            accepts_jobs: is("printer-is-accepting-jobs").unwrap_or(true),
            colour: is("color-supported").unwrap_or(false),
            papers: Paper::ALL.into_iter().filter(|paper| papers.iter().any(|name| name == paper.standard_name())).collect(),
            most_copies,
            both_sides: answer.texts(OF_IT, "sides-supported").any(|sides| sides == "two-sided-long-edge"),
            colour_modes: texts("print-color-mode-supported"),
            formats: texts("document-format-supported"),
            raster_dpi: resolutions
                .iter()
                .filter_map(|value| match value {
                    // To the inch, and as close across as down.
                    Value::Resolution(across, down, 3) if across == down => u32::try_from(*across).ok(),
                    _ => None,
                })
                .collect(),
            raster_types: texts("pwg-raster-document-type-supported"),
            raster_back: match answer.text(OF_IT, "pwg-raster-document-sheet-back") {
                Some("flipped") => Back::Flipped,
                Some("rotated") => Back::Rotated,
                // The fourth, `manual-tumble`, is another only for sheets that are
                // turned like a calendar.
                _ => Back::Same,
            },
            urf: answer.texts(OF_IT, "urf-supported").flat_map(|text| text.split(',')).map(|part| part.trim().into()).collect(),
        })
    }

    /// The best way for a document in these colours, in the order of
    /// [`Language::ALL`]. `None` if the printer reads nothing that is written here.
    pub fn way(&self, colours: Colours) -> Option<Way> {
        let colours = if self.colour { colours } else { Colours::Grey };
        Language::ALL.into_iter().find_map(|language| {
            let format = self.formats.iter().find(|format| format.eq_ignore_ascii_case(language.mime()))?;
            let (dpi, colours, back) = match language {
                Language::Pwg => {
                    let takes = |name: &str| self.raster_types.iter().any(|kind| kind == name);
                    (closest(&self.raster_dpi)?, kind_of(colours, takes("sgray_8"), takes("srgb_8"))?, self.raster_back)
                }
                Language::Urf => self.way_by_urf(colours)?,
                Language::PostScript | Language::Pdf => (DPI, colours, Back::Same),
                Language::Pcl => (DPI, Colours::Grey, Back::Same),
            };
            Some(Way { language, format: format.clone(), dpi, colours, back })
        })
    }

    /// The way for a document that is a PDF already, and is not to become a picture. `None` if
    /// the printer does not read PDF.
    pub fn way_as_pdf(&self, colours: Colours) -> Option<Way> {
        let language = Language::Pdf;
        let format = self.formats.iter().find(|format| format.eq_ignore_ascii_case(language.mime()))?.clone();
        let colours = if self.colour { colours } else { Colours::Grey };
        Some(Way { language, format, dpi: DPI, colours, back: Back::Same })
    }

    fn way_by_urf(&self, colours: Colours) -> Option<(u32, Colours, Back)> {
        let has = |name: &str| self.urf.iter().any(|part| part == name);
        // Several resolutions stand in one part, as `RS300-600`.
        let dpi: Vec<u32> = self
            .urf
            .iter()
            .filter_map(|part| part.strip_prefix("RS"))
            .flat_map(|numbers| numbers.split('-'))
            .filter_map(|number| number.parse().ok())
            .collect();
        let back = match () {
            _ if has("DM2") => Back::Flipped,
            _ if has("DM3") => Back::Rotated,
            _ => Back::Same,
        };
        Some((closest(&dpi)?, kind_of(colours, has("W8"), has("SRGB24"))?, back))
    }

    /// What keeps the printer from printing. `None` if nothing does.
    pub fn trouble(&self) -> Option<Trouble> {
        // A word may end with how bad it is. Without that it is a mistake if the
        // printer has stopped.
        let stopped = self.state == PrinterState::Stopped;
        let errors = self.reasons.iter().filter_map(|reason| match reason.rsplit_once('-') {
            Some((word, "error")) => Some(word),
            Some((_, "warning" | "report")) => None,
            _ => stopped.then_some(&reason[..]),
        });
        // Some stop and call it a warning.
        let warnings = self.reasons.iter().filter_map(|reason| reason.strip_suffix("-warning")).filter(|_| stopped);
        errors.chain(warnings).find_map(Trouble::of).or_else(|| stopped.then_some(Trouble::Other))
    }
}

/// The words for why something is as it is, but for the one that says that there is no
/// reason. They go into the log, and nothing a printer sends may end a line there.
fn reasons(answer: &Message, kind: u8, name: &str) -> Vec<String> {
    answer.texts(kind, name).filter(|&reason| reason != "none").map(clean).collect()
}

/// Of the resolutions a printer takes, the one a page needs least work for: its own, or
/// else the next finer one, or else the finest. What no printer has is passed over: a
/// page with a million dots to the inch would never end.
fn closest(resolutions: &[u32]) -> Option<u32> {
    let possible = || resolutions.iter().copied().filter(|dpi| (75..=2400).contains(dpi));
    possible().filter(|&dpi| dpi >= DPI).min().or_else(|| possible().max())
}

/// The colours a document is sent in to a printer that takes one of these kinds or both.
fn kind_of(wanted: Colours, takes_grey: bool, takes_rgb: bool) -> Option<Colours> {
    match (takes_grey, takes_rgb) {
        (true, true) => Some(wanted),
        (true, false) => Some(Colours::Grey),
        (false, true) => Some(Colours::Rgb),
        (false, false) => None,
    }
}

/// How far a job is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobState {
    Waiting,
    Printing,
    /// The printer has stopped in the middle of it.
    Stopped,
    Cancelled,
    /// The printer has given it up.
    Failed,
    Printed,
}

impl JobState {
    /// Whether nothing more will happen.
    pub fn is_over(self) -> bool {
        matches!(self, JobState::Cancelled | JobState::Failed | JobState::Printed)
    }
}

/// What a printer has said about a job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub number: i32,
    pub state: JobState,
    /// The words of the standard for why it is so: for the log.
    pub reasons: Vec<String>,
    /// The pages that are printed, if the printer counts them.
    pub pages: Option<u32>,
}

impl Job {
    /// Reads the answer to [`Asker::print`] or [`Asker::job`].
    pub fn read(answer: &Message) -> Result<Self, PrintError> {
        let state = match answer.number(group::JOB, "job-state") {
            Some(3 | 4) => JobState::Waiting,
            Some(5) => JobState::Printing,
            Some(6) => JobState::Stopped,
            Some(7) => JobState::Cancelled,
            Some(8) => JobState::Failed,
            Some(9) => JobState::Printed,
            _ => return Err(PrintError::CONTRADICTS),
        };
        Ok(Self {
            number: answer.number(group::JOB, "job-id").ok_or(PrintError::CONTRADICTS)?,
            state,
            reasons: reasons(answer, group::JOB, "job-state-reasons"),
            pages: answer.number(group::JOB, "job-impressions-completed").and_then(|pages| u32::try_from(pages).ok()),
        })
    }
}

/// Why a printer does not do what it was asked. The text reads on after "The printer
/// refuses: ".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// It has too much to do, now.
    Busy,
    /// It takes no documents, until somebody tells it to.
    Closed,
    /// It wants a name and a password.
    SignIn,
    /// There is no printer, or no job, with this name; or there was one, and the printer
    /// has forgotten it.
    NotFound,
    /// It does not read the document.
    Format,
    /// It does not know this version of IPP ([`Asker::speak_older`]).
    Version,
    /// Something else, with the number it has in the standard.
    Other(u16),
}

impl Refusal {
    /// Reads how a request went.
    pub fn read(answer: &Message) -> Result<(), Self> {
        Err(match answer.code {
            // It went well, perhaps with something left out.
            0..0x0100 => return Ok(()),
            0x0401..=0x0403 => Refusal::SignIn,
            0x0406 | 0x0407 => Refusal::NotFound,
            0x040A => Refusal::Format,
            0x0502 | 0x0505 | 0x0507 => Refusal::Busy,
            0x0503 => Refusal::Version,
            0x0506 => Refusal::Closed,
            other => Refusal::Other(other),
        })
    }
}

impl Say for Refusal {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Refusal::Busy => say!(to, "it is busy"),
            Refusal::Closed => say!(to, "it takes no documents at the moment"),
            Refusal::SignIn => say!(to, "it wants a name and a password, which DuffOS cannot give it"),
            Refusal::NotFound => say!(to, "it does not know what this is about"),
            Refusal::Format => say!(to, "it cannot read the document"),
            Refusal::Version => say!(to, "it speaks another version of IPP"),
            Refusal::Other(code) => say!(to, "it gives the error {code} of IPP", code = Plain(format_args!("{code:#06x}"))),
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

#[cfg(test)]
mod tests;
