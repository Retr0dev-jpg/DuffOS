//! Reading a catalogue.

use alloc::borrow::ToOwned;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::fmt;

use duffos_lang::{Plain, Say, Speaker, Word, say, t};
use duffos_net::time::Date;
use duffos_pack::needs::{Need, SYSTEM};
use duffos_pack::{MAX_ABOUT_BYTES, SUM_BYTES, Sum, check_program_name, compare_versions, is_id, is_version};

use crate::signed::Signed;

/// The version of the format that is read here.
pub const FORMAT: u32 = 1;
/// The longest catalogue, in bytes: room for some three thousand programs.
/// Whoever fetches one can stop there.
pub const MAX_BYTES: usize = 1024 * 1024;
/// The most programs in a catalogue.
pub const MAX_PROGRAMS: usize = 4096;
/// The longest path of a file that can be fetched.
pub const MAX_PATH_BYTES: usize = 200;
/// The longest line about what a program asks for: more than all the servers that one can name.
const MAX_ASKS_BYTES: usize = 8 * 1024;
/// The longest file that can be fetched: 1 TiB. So the files of a whole
/// catalogue can be added up without a thought.
pub const MAX_DOWNLOAD_BYTES: u64 = 1 << 40;

/// What the first line begins with; the number of the format follows.
const FIRST_LINE: &str = "DuffOS catalogue ";
/// How the file of an update of the system ends.
const SYSTEM_ENDING: &str = ".dsu";
/// How a package ends.
const PACKAGE_ENDING: &str = ".duff";

/// A file that can be fetched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Download {
    /// Where it is, seen from the folder the catalogue is in. It can be put
    /// behind the address of that folder as it is: it does not lead out of the
    /// folder, and has nothing in it that means something else in an address.
    pub path: String,
    pub bytes: u64,
    /// The sum the file must have.
    pub sum: Sum,
}

/// The newest DuffOS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemVersion {
    pub version: String,
    pub file: Download,
}

/// A program that can be had, or a package with data for others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub id: String,
    pub name: String,
    pub version: String,
    /// A line about it; may be empty.
    pub about: String,
    pub file: Download,
    pub needs: Vec<Need>,
    /// What it may do beyond its own window, and which servers it uses, as its note says that. What the words mean is
    /// for whoever gives the permissions. `None`: the catalogue does not say it.
    pub asks: Option<String>,
    pub reaches: Option<String>,
}

/// A catalogue: from whoever may make one, not older than the last one, and in
/// order from the first line to the last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalogue {
    /// When it was made.
    pub date: Date,
    pub system: Option<SystemVersion>,
    programs: BTreeMap<String, Program>,
}

/// Why a catalogue is not used, as a sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// It is longer than [`MAX_BYTES`].
    TooLarge,
    /// It has no signature that counts.
    NotSigned,
    /// One that is newer was here already.
    Older { date: Date, seen: Date },
    /// It is in a later version of the format.
    Format(u32),
    /// Something in it cannot be used. The first line has the number 1.
    Line { line: usize, why: &'static str },
}

impl Say for Refused {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Refused::TooLarge => say!(to, "The catalogue is too large and is not used."),
            Refused::NotSigned => say!(to, "The catalogue is not from the maker of DuffOS and is not used."),
            Refused::Older { date, seen } => say!(
                to,
                "The catalogue is of {date}, and there was one of {seen} already. It is not used.",
                date = Plain(date_text(date)),
                seen = Plain(date_text(seen))
            ),
            Refused::Format(_) => say!(to, "The catalogue is made for a later version of DuffOS."),
            Refused::Line { line, why } => {
                say!(to, "The catalogue cannot be used. Line {line}: {why}.", line = Plain(line), why = Word(why))
            }
        }
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// Reads a date as a catalogue has it: `2027-01-15`, which is the beginning of
/// that day, or `2027-01-15 14:30`.
pub fn read_date(text: &str) -> Option<Date> {
    /// A number of so many digits, and nothing else.
    fn number(text: &str, digits: usize) -> Option<u16> {
        (text.len() == digits && text.bytes().all(|byte| byte.is_ascii_digit())).then(|| text.parse().ok())?
    }
    let (day, (hour, minute)) = match text.split_once(' ') {
        Some((day, time)) => (day, time.split_once(':')?),
        None => (text, ("00", "00")),
    };
    let (year, day) = day.split_once('-')?;
    let (month, day) = day.split_once('-')?;
    let date = Date {
        year: number(year, 4)?,
        month: number(month, 2)? as u8,
        day: number(day, 2)? as u8,
        hour: number(hour, 2)? as u8,
        minute: number(minute, 2)? as u8,
        second: 0,
    };
    date.is_valid().then_some(date)
}

/// Writes a date so that [`read_date`] reads it: for the key of the registry that
/// keeps the date of the last catalogue.
pub fn date_text(date: &Date) -> String {
    let day = format!("{:04}-{:02}-{:02}", date.year, date.month, date.day);
    match (date.hour, date.minute) {
        (0, 0) => day,
        (hour, minute) => format!("{day} {hour:02}:{minute:02}"),
    }
}

/// Whether a path can be used, and what is wrong with it if not.
fn check_path(path: &str, ending: &str) -> Result<(), &'static str> {
    if path.is_empty() || path.len() > MAX_PATH_BYTES {
        return Err(t!("the path of the file is too long, or empty"));
    }
    // No sign that means something in an address. `%` is one of them: `%2e%2e`
    // is `..` to a server.
    let is_allowed = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'+' | b'~' | b'/');
    if !path.bytes().all(is_allowed) {
        return Err(t!("the path of the file has a character that is not allowed there"));
    }
    if path.split('/').any(|part| part.is_empty() || part == "." || part == "..") {
        return Err(t!("the path of the file is not one inside the folder of the catalogue"));
    }
    // There has to be something in front of the ending.
    match path.rsplit('/').next().and_then(|name| name.strip_suffix(ending)) {
        Some(name) if !name.is_empty() => Ok(()),
        _ => Err(t!("the file does not end as it has to")),
    }
}

fn read_sum(text: &str) -> Option<Sum> {
    let (pairs, []) = text.as_bytes().as_chunks::<2>() else {
        return None;
    };
    let mut sum = [0; SUM_BYTES];
    if pairs.len() != SUM_BYTES {
        return None;
    }
    for (byte, &[high, low]) in sum.iter_mut().zip(pairs) {
        let digit = |digit: u8| (digit as char).to_digit(16);
        *byte = (digit(high)? << 4 | digit(low)?) as u8;
    }
    Some(sum)
}

impl Download {
    /// Reads `path, bytes, sum`.
    fn read(text: &str, ending: &str) -> Result<Self, &'static str> {
        let mut parts = text.split(',').map(str::trim);
        let (Some(path), Some(bytes), Some(sum), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
            return Err(t!("a file is not written as path, length, SHA-256"));
        };
        check_path(path, ending)?;
        // `parse` would take a sign in front of the number.
        let bytes = Some(bytes)
            .filter(|bytes| bytes.bytes().all(|byte| byte.is_ascii_digit()))
            .and_then(|bytes| bytes.parse().ok())
            .filter(|bytes| (1..=MAX_DOWNLOAD_BYTES).contains(bytes))
            .ok_or(t!("the length of the file is not one a file can have"))?;
        let sum = read_sum(sum).ok_or(t!("the sum of the file is not a SHA-256 of 64 digits"))?;
        Ok(Self { path: path.to_owned(), bytes, sum })
    }
}

/// A program of which only a part of the lines has been read.
struct Beginning {
    /// The line with its id.
    line: usize,
    id: String,
    name: Option<String>,
    version: Option<String>,
    about: Option<String>,
    file: Option<Download>,
    needs: Option<Vec<Need>>,
    asks: Option<String>,
    reaches: Option<String>,
}

/// Puts a value in its place, which has to be empty.
fn put<T>(place: &mut Option<T>, value: T) -> Result<(), &'static str> {
    match place.replace(value) {
        None => Ok(()),
        Some(_) => Err(t!("a key is there twice")),
    }
}

/// The version `text`, if it is one.
fn read_version(text: &str) -> Result<String, &'static str> {
    if is_version(text) {
        Ok(text.to_owned())
    } else {
        Err(t!("the version is not made of letters, digits, \".\", \"-\" and \"+\""))
    }
}

/// What a program asks for. Which words there are, a later system knows better.
fn read_asks(text: &str) -> Result<String, &'static str> {
    if text.len() > MAX_ASKS_BYTES || text.chars().any(char::is_control) {
        return Err(t!("what the program asks for is too long, or not text"));
    }
    Ok(text.to_owned())
}

impl Beginning {
    fn new(line: usize, id: &str) -> Self {
        Self {
            line,
            id: id.to_owned(),
            name: None,
            version: None,
            about: None,
            file: None,
            needs: None,
            asks: None,
            reaches: None,
        }
    }

    fn line(&mut self, key: &str, value: &str) -> Result<(), &'static str> {
        match key {
            "name" => {
                check_program_name(value)?;
                put(&mut self.name, value.to_owned())
            }
            "version" => put(&mut self.version, read_version(value)?),
            "about" => {
                if value.len() > MAX_ABOUT_BYTES || value.chars().any(char::is_control) {
                    return Err(t!("the line about the program is too long, or not text"));
                }
                put(&mut self.about, value.to_owned())
            }
            "file" => put(&mut self.file, Download::read(value, PACKAGE_ENDING)?),
            "needs" => {
                let needs = Need::list(value)?;
                if needs.iter().any(|need| need.id == self.id) {
                    return Err(t!("it needs itself"));
                }
                put(&mut self.needs, needs)
            }
            "asks" => put(&mut self.asks, read_asks(value)?),
            "reaches" => put(&mut self.reaches, read_asks(value)?),
            _ => Ok(()),
        }
    }

    fn finish(self) -> Result<Program, Refused> {
        let missing = |why| Refused::Line { line: self.line, why };
        Ok(Program {
            name: self.name.ok_or(missing(t!("the program has no name")))?,
            version: self.version.ok_or(missing(t!("the program has no version")))?,
            file: self.file.ok_or(missing(t!("the program has no file")))?,
            about: self.about.unwrap_or_default(),
            needs: self.needs.unwrap_or_default(),
            asks: self.asks,
            reaches: self.reaches,
            id: self.id,
        })
    }
}

impl Catalogue {
    /// Reads a catalogue that is not older than `seen`, the date of the last one
    /// that was read on this computer.
    pub fn read(signed: &Signed<'_>, seen: Option<Date>) -> Result<Self, Refused> {
        let catalogue = Self::parse(signed.text())?;
        match seen {
            Some(seen) if catalogue.date < seen => Err(Refused::Older { date: catalogue.date, seen }),
            _ => Ok(catalogue),
        }
    }

    fn parse(text: &[u8]) -> Result<Self, Refused> {
        let text = core::str::from_utf8(text).map_err(|error| Refused::Line {
            line: 1 + text[..error.valid_up_to()].iter().filter(|&&byte| byte == b'\n').count(),
            why: t!("it is not text"),
        })?;
        let mut lines = (1..).zip(text.lines().map(str::trim));
        let format = lines
            .next()
            .and_then(|(_, first)| first.strip_prefix(FIRST_LINE))
            .and_then(|format| format.parse().ok())
            .ok_or(Refused::Line { line: 1, why: t!("it does not begin like a catalogue") })?;
        if format != FORMAT {
            return Err(Refused::Format(format));
        }

        let (mut date, mut system) = (None, None);
        let mut programs = BTreeMap::new();
        // The name of a program is that of its folder, and a volume does not tell
        // large letters from small ones.
        let mut folders = BTreeSet::new();
        let mut current: Option<Beginning> = None;
        let mut enter = |program: Option<Beginning>| {
            let Some(program) = program else {
                return Ok(());
            };
            let line = program.line;
            let program = program.finish()?;
            if !folders.insert(program.name.to_lowercase()) {
                return Err(Refused::Line { line, why: t!("two programs have the same name") });
            }
            if programs.len() == MAX_PROGRAMS {
                return Err(Refused::Line { line, why: t!("there are too many programs") });
            }
            match programs.insert(program.id.clone(), program) {
                None => Ok(()),
                Some(_) => Err(Refused::Line { line, why: t!("two programs have the same id") }),
            }
        };
        for (line, content) in lines {
            let wrong = |why| Refused::Line { line, why };
            if content.is_empty() || content.starts_with('#') {
                continue;
            }
            if let Some(id) = content.strip_prefix('[') {
                let id = id
                    .strip_suffix(']')
                    .map(str::trim)
                    .filter(|id| is_id(id) && *id != SYSTEM)
                    .ok_or(wrong(t!("this cannot be the id of a program")))?;
                enter(current.replace(Beginning::new(line, id)))?;
                continue;
            }
            let (key, value) = content.split_once('=').ok_or(wrong(t!("a line of it is not \"key = value\"")))?;
            let (key, value) = (key.trim(), value.trim());
            let read = match (&mut current, key) {
                (Some(program), _) => program.line(key, value),
                (None, "date") => read_date(value)
                    .ok_or(t!("this is not a date like 2027-01-15 or 2027-01-15 14:30"))
                    .and_then(|value| put(&mut date, value)),
                (None, "system") => value
                    .split_once(',')
                    .ok_or(t!("the system is not written as version, path, length, SHA-256"))
                    .and_then(|(version, file)| {
                        let version = read_version(version.trim())?;
                        put(&mut system, SystemVersion { version, file: Download::read(file, SYSTEM_ENDING)? })
                    }),
                (None, _) => Ok(()),
            };
            read.map_err(wrong)?;
        }
        enter(current)?;
        let date = date.ok_or(Refused::Line { line: 1, why: t!("it has no date") })?;
        Ok(Self { date, system, programs })
    }

    /// The program with this id.
    pub fn get(&self, id: &str) -> Option<&Program> {
        self.programs.get(id)
    }

    /// All programs, in the order of their ids.
    pub fn programs(&self) -> impl ExactSizeIterator<Item = &Program> {
        self.programs.values()
    }

    /// Leaves out the programs that this system has itself, as `is_own` says of an id: a
    /// catalogue is for older systems too, which may have to fetch one of them.
    pub fn leave_out(&mut self, is_own: impl Fn(&str) -> bool) {
        self.programs.retain(|id, _| !is_own(id));
    }

    /// The newest DuffOS, if it is newer than `version`, the one that runs.
    pub fn newer_system(&self, version: &str) -> Option<&SystemVersion> {
        self.system
            .as_ref()
            .filter(|system| compare_versions(&system.version, version) == Ordering::Greater)
    }
}
