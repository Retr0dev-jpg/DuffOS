//! What a program asks for: the words in its note, and what they allow.
//!
//! ```text
//! asks = network, documents
//! ```
//!
//! A program names what it needs, and the user says yes or no to it. What it
//! has not named, it cannot be given.

use core::fmt;

use duffos_gfx::icons::Icon;
use duffos_lang::t;

/// One thing a program has to be allowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    /// Everything in the home folder and on other volumes, to read and to
    /// change.
    Files,
    /// The same, to read only.
    FilesRead,
    /// The folder Documents of the home folder, to read and to change.
    Documents,
    /// The folder Pictures in the same way.
    Pictures,
    /// Names of computers, connections to them, pings.
    Network,
    /// Connections from other computers.
    NetworkListen,
    /// Starting other programs.
    Programs,
    /// A printer that is plugged in, without the system between it and the
    /// program. Handing a document to the system to print it takes no
    /// permission.
    Printer,
    Camera,
    /// Any other device on the USB that the system has no driver for.
    Usb,
    /// Hearing what is said in the room. To play something takes no permission.
    Microphone,
}

/// Every word, in the order in which they are written and shown.
pub const WORDS: [Word; 11] = [
    Word::Files,
    Word::FilesRead,
    Word::Documents,
    Word::Pictures,
    Word::Network,
    Word::NetworkListen,
    Word::Programs,
    Word::Printer,
    Word::Camera,
    Word::Usb,
    Word::Microphone,
];

/// Words that will mean something one day. Until then they are like any other
/// word that nobody knows, except that whoever builds a program is told so.
const RESERVED: [&str; 2] = ["location", "background"];

/// What stands for no words at all: the first in the note of a program, the
/// second where an answer of the user is kept. Each is read as the other.
const NO_WORDS: [&str; 2] = ["nothing", "none"];

impl Word {
    /// The word as it is written in a note.
    pub fn name(self) -> &'static str {
        match self {
            Word::Files => "files",
            Word::FilesRead => "files-read",
            Word::Documents => "documents",
            Word::Pictures => "pictures",
            Word::Network => "network",
            Word::NetworkListen => "network-listen",
            Word::Programs => "programs",
            Word::Printer => "printer",
            Word::Camera => "camera",
            Word::Usb => "usb",
            Word::Microphone => "microphone",
        }
    }

    /// What it allows, as it follows "... wants to". To be translated where
    /// it is shown.
    pub fn shown(self) -> &'static str {
        match self {
            Word::Files => t!("read and change all your files"),
            Word::FilesRead => t!("read all your files"),
            Word::Documents => t!("read and change your documents"),
            Word::Pictures => t!("read and change your pictures"),
            Word::Network => t!("use the network"),
            Word::NetworkListen => t!("accept connections from the network"),
            Word::Programs => t!("start other programs"),
            Word::Printer => t!("print"),
            Word::Camera => t!("use the camera"),
            Word::Usb => t!("use other USB devices"),
            Word::Microphone => t!("use the microphone"),
        }
    }

    /// The picture that stands beside those words.
    pub fn icon(self) -> Icon {
        match self {
            Word::Files => Icon::FolderOutline,
            Word::FilesRead => Icon::Eye,
            Word::Documents => Icon::Documents,
            Word::Pictures => Icon::Pictures,
            Word::Network => Icon::Network,
            Word::NetworkListen => Icon::Incoming,
            Word::Programs => Icon::Launch,
            Word::Printer => Icon::Printer,
            Word::Camera => Icon::Camera,
            Word::Usb => Icon::Usb,
            Word::Microphone => Icon::Microphone,
        }
    }

    /// What a program is told that does something without this permission: it
    /// stands behind the error the program shows. To be translated there.
    pub fn refusal(self) -> &'static str {
        match self {
            Word::Files => t!("it has no permission to change this file"),
            Word::FilesRead | Word::Documents | Word::Pictures => t!("it has no permission to read this file"),
            Word::Network => t!("it has no permission to use the network"),
            Word::NetworkListen => t!("it has no permission to accept connections"),
            Word::Programs => t!("it has no permission to start other programs"),
            Word::Printer => t!("it has no permission to print"),
            Word::Camera => t!("it has no permission to use the camera"),
            Word::Usb => t!("it has no permission to use this device"),
            Word::Microphone => t!("it has no permission to use the microphone"),
        }
    }

    /// The word whose refusal this is, for the log. The words about reading have
    /// one refusal, and it is the one for all files that they come to.
    pub fn refused_with(refusal: &str) -> Option<Word> {
        WORDS.into_iter().find(|word| word.refusal() == refusal)
    }

    const fn bit(self) -> u16 {
        1 << self as u16
    }

    /// This word, and the ones it says as well.
    const fn bits(self) -> u16 {
        match self {
            Word::Files => {
                Word::Files.bit() | Word::FilesRead.bit() | Word::Documents.bit() | Word::Pictures.bit()
            }
            _ => self.bit(),
        }
    }
}

/// A word in a note that means nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadWord<'a> {
    Unknown(&'a str),
    /// It will be a permission one day, and is none yet.
    Reserved(&'a str),
}

impl fmt::Display for BadWord<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BadWord::Unknown(word) => write!(f, "\"{word}\" is no permission; there are")?,
            BadWord::Reserved(word) => write!(f, "\"{word}\" cannot be asked for yet; there are")?,
        }
        for (index, word) in WORDS.iter().enumerate() {
            write!(f, "{} {}", if index == 0 { "" } else { "," }, word.name())?;
        }
        Ok(())
    }
}

/// Some of the words. `files` contains the other three about files, so a
/// program that has it has them too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Asks(u16);

impl Asks {
    pub const NONE: Asks = Asks(0);

    /// What a program asks for that was built before there were permissions:
    /// everything a program could do then. One question, and it goes on
    /// working.
    pub const BEFORE_PERMISSIONS: Asks =
        Asks::of(&[Word::Files, Word::Network, Word::NetworkListen, Word::Programs]);

    /// Everything there is a word for.
    pub const ALL: Asks = Asks::of(&WORDS);

    pub const fn of(words: &[Word]) -> Asks {
        let (mut bits, mut index) = (0, 0);
        while index < words.len() {
            bits |= words[index].bits();
            index += 1;
        }
        Asks(bits)
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Whether this word is among them, or in one of them.
    pub fn has(self, word: Word) -> bool {
        self.0 & word.bit() != 0
    }

    /// What both allow: the most that a program may do that was started by
    /// another one.
    pub fn both(self, other: Asks) -> Asks {
        Asks(self.0 & other.0)
    }

    /// The words that `had` does not cover: what is new in the next version of
    /// a program.
    pub fn beyond(self, had: Asks) -> Asks {
        Asks(self.words().filter(|word| !had.has(*word)).fold(0, |bits, word| bits | word.bits()))
    }

    /// All of both.
    pub fn with(self, other: Asks) -> Asks {
        Asks(self.0 | other.0)
    }

    /// These without that word, and without those that say it as well: whoever may no more change the documents
    /// may not change all files either.
    pub fn without(self, word: Word) -> Asks {
        let gone = WORDS.into_iter().filter(|other| other.bits() & word.bits() == word.bits());
        Asks(self.0 & !gone.fold(word.bits(), |bits, word| bits | word.bit()))
    }

    /// The words, without those that another one of them contains.
    pub fn words(self) -> impl Iterator<Item = Word> {
        let contained = if self.has(Word::Files) { Word::Files.bits() & !Word::Files.bit() } else { 0 };
        WORDS.into_iter().filter(move |word| (self.0 & !contained) & word.bit() != 0)
    }

    /// Reads the line of a note. For the tool that builds a program: a word
    /// nobody knows is a mistake there.
    pub fn parse(text: &str) -> Result<Asks, BadWord<'_>> {
        let mut asks = Asks::NONE;
        for word in split(text) {
            asks.0 |= known(word)
                .ok_or(if RESERVED.contains(&word) { BadWord::Reserved(word) } else { BadWord::Unknown(word) })?
                .bits();
        }
        Ok(asks)
    }

    /// What a program asks for whose note has this line, or none: then it is from
    /// before there were permissions.
    pub fn of_note(line: Option<&str>) -> Asks {
        line.map_or(Asks::BEFORE_PERMISSIONS, Asks::read)
    }

    /// Reads the line of a note, or a text that was kept, in a system that
    /// runs: a word nobody knows gives nothing.
    pub fn read(text: &str) -> Asks {
        Asks(split(text).filter_map(known).fold(0, |bits, word| bits | word.bits()))
    }
}

fn known(word: &str) -> Option<Word> {
    WORDS.into_iter().find(|known| known.name() == word)
}

/// The words of a line, between the commas.
fn split(text: &str) -> impl Iterator<Item = &str> {
    let text = text.trim();
    let text = if NO_WORDS.contains(&text) { "" } else { text };
    text.split(',').map(str::trim).filter(|word| !word.is_empty())
}

/// The text [`Asks::read`] reads.
impl fmt::Display for Asks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_empty() {
            return f.write_str(NO_WORDS[1]);
        }
        for (index, word) in self.words().enumerate() {
            write!(f, "{}{}", if index == 0 { "" } else { ", " }, word.name())?;
        }
        Ok(())
    }
}

/// What has been answered about a program: when it was installed, when it asked, or
/// later in Settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Answered {
    /// What the question was about.
    pub about: Asks,
    /// What of that it may do.
    pub may: Asks,
}

impl Answered {
    /// Whether it says no to this word, or to one that is in it: whoever may not change the documents may not
    /// change all files.
    pub fn refuses(self, word: Word) -> bool {
        self.about.0 & !self.may.0 & word.bits() != 0
    }

    /// The answer that holds where there are two: one for everybody, and that of the
    /// user. No is no, whoever has said it. What only one of them is about is as that
    /// one says.
    pub fn and(self, other: Answered) -> Answered {
        let refused = WORDS.into_iter().filter(|word| self.refuses(*word) || other.refuses(*word));
        let refused = refused.fold(0, |bits, word| bits | word.bit());
        Answered { about: self.about.with(other.about), may: Asks(self.may.with(other.may).0 & !refused) }
    }

    /// This answer with another one about this word.
    pub fn with(self, word: Word, on: bool) -> Answered {
        let word_alone = Asks::of(&[word]);
        let may = if on { self.may.with(word_alone) } else { self.may.without(word) };
        Answered { about: self.about.with(word_alone), may }
    }

    /// The no in this answer alone: about the rest nothing is said.
    pub fn only_refused(self) -> Answered {
        let refused = WORDS.into_iter().filter(|word| self.about.has(*word) && self.refuses(*word));
        Answered { about: refused.fold(Asks::NONE, |asks, word| asks.with(Asks::of(&[word]))), may: Asks::NONE }
    }

    /// This answer and then the next one, about what was not asked before.
    pub fn then(self, next: Answered) -> Answered {
        Answered { about: self.about.with(next.about), may: self.may.with(next.may) }
    }
}

/// What a program may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rights {
    /// It is a program of the system and stands under no permission.
    pub system: bool,
    /// What it was allowed, if it is not.
    pub may: Asks,
    /// What it asks for and the user has not been asked about yet.
    pub unasked: Asks,
}

impl Rights {
    /// Those of a program in the folder of the system. One that names words in
    /// its note wants to have no more than those, and is held to it: for one
    /// that reads what strangers send. A note that says "nothing" does not
    /// mean that. The kit for programs writes it by itself where nobody has
    /// thought of a permission, and a program of the system that could do
    /// nothing would be of no use. A word that nobody knows is another matter:
    /// whoever wrote it wanted a limit, and gets one.
    pub fn of_system(asks: Option<&str>) -> Rights {
        let has_limit = asks.is_some_and(|asks| split(asks).next().is_some());
        Rights { system: !has_limit, may: asks.map_or(Asks::NONE, Asks::read), unasked: Asks::NONE }
    }

    /// Those of any other program, which asks for `asks` ([`Asks::of_note`]).
    /// `answered` is what the user has said about it; without that it has
    /// nothing yet and can ask. So it can for what is new in a later version of
    /// it. Whatever the answer says, a program is never given what its note does
    /// not ask for.
    pub fn of_other(asks: Asks, answered: Option<Answered>) -> Rights {
        match answered {
            Some(Answered { about, may }) => Rights { system: false, may: asks.both(may), unasked: asks.beyond(about) },
            None => Rights { system: false, may: Asks::NONE, unasked: asks },
        }
    }

    /// These rights as far as `starter` has them as well: a program could
    /// otherwise start another one and let that do what it may not do itself.
    /// A program of the system counts as any other then, with the permissions
    /// of its starter. What the starter is given later counts from then on, so
    /// this is asked each time, and not once at the start.
    pub fn under(self, starter: Rights) -> Rights {
        if starter.system {
            self
        } else if self.system {
            Rights { system: false, may: starter.may, unasked: Asks::NONE }
        } else {
            Rights { system: false, may: self.may.both(starter.may), unasked: self.unasked.both(starter.may) }
        }
    }
}

#[cfg(test)]
mod tests;
