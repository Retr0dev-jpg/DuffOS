//! Pages for paper: from what a program draws to what a printer reads.
//!
//! Every page is a picture. A program draws it with the canvas it has for its window,
//! and here the picture becomes what the printer understands. So no font has to be in
//! the printer, no program has to learn a language, and "Save as PDF" is a printer like
//! the others.
//!
//! * [`page`]: paper, and how many dots it has.
//! * [`raster`]: from what was drawn to lines of dots, and those as a printer wants
//!   them: finer, coarser, grey, or only black and white.
//! * [`text`]: letters that are large enough for paper; [`plain`]: a text of many lines
//!   on as many pages as it takes; [`picture`]: a picture on a page of its own.
//! * [`pwg`]: PWG raster, which nearly every printer on a network reads. It is also what
//!   a program leaves behind for the one that sends it, so it is read here as well.
//! * [`urf`], [`pcl`], [`ps`], [`pdf`]: the other languages. Of a PDF the pages can be
//!   read again, for the tests of the system.
//! * [`address`]: where a printer is; [`ipp`]: how one on the network is spoken to; [`send`]:
//!   what is said, from the first question to the last page.
//! * [`id`]: who a printer behind a cable is, and which language it reads; [`cable`]: what it can
//!   be asked, and which ways lead to it.
//! * [`trouble`]: what is wrong with a printer, in words.
//!
//! ```
//! use duffos_print::page::{Colours, Document, Page, Paper, Shape};
//! use duffos_print::raster::{Band, Fit};
//! use duffos_print::{Language, pwg, text::Text};
//!
//! // A program prints a page, band by band, so that no page is ever in memory.
//! let page = Page::new(Paper::A5);
//! let shape = Shape::new(page.paper, 300, Colours::Grey);
//! let document = Document { title: "hello.txt", pages: 1, both_sides: None };
//! let (mut band, mut lines) = (Band::new(&page), Vec::new());
//! let mut job = Vec::new();
//! let mut writer = Language::Pwg.writer(&document, &mut job);
//! writer.begin_page(&shape, &mut job);
//! for (top, count) in page.bands() {
//!     Text::BLACK.draw(&mut band.canvas(count), page.margin, page.margin - top, "Hello, paper!");
//!     lines.clear();
//!     band.lines(count, shape.colours, &mut lines);
//!     writer.lines(&lines, &mut job);
//! }
//! writer.end_page(&mut job);
//! writer.finish(&mut job);
//!
//! // Another one sends it to a printer, which wants 600 dots to the inch.
//! let mut reader = pwg::Reader::new(&job[..])?;
//! let mut sent = Vec::new();
//! let mut writer = Language::Urf.writer(&document, &mut sent);
//! while let Some(shape) = reader.next_page()? {
//!     let wanted = Shape::new(shape.paper, 600, shape.colours);
//!     let mut fit = Fit::new(shape, wanted);
//!     writer.begin_page(&wanted, &mut sent);
//!     while let Some(line) = reader.line()? {
//!         lines.clear();
//!         fit.line(line, &mut lines);
//!         writer.lines(&lines, &mut sent);
//!         // Here `sent` goes to the printer, and is emptied.
//!     }
//!     writer.end_page(&mut sent);
//! }
//! writer.finish(&mut sent);
//! assert!(sent.starts_with(b"UNIRAST\0"));
//! # Ok::<(), duffos_print::PrintError>(())
//! ```
//!
//! Whole numbers only: most programs are built without the registers for others.

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod address;
pub mod cable;
pub mod id;
pub mod ipp;
mod packbits;
pub mod page;
pub mod pcl;
pub mod pdf;
pub mod picture;
pub mod plain;
pub mod ps;
pub mod pwg;
pub mod raster;
pub mod send;
pub mod text;
pub mod trouble;
pub mod urf;

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::fmt::{self, Write as _};

use duffos_lang::{Say, Speaker, Word, say, t};

use crate::page::{Document, Shape};

/// What a document can be written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Pwg,
    Urf,
    PostScript,
    Pcl,
    Pdf,
}

impl Language {
    /// All of them. A printer that reads several gets the first.
    pub const ALL: [Language; 5] = [Language::Pwg, Language::Urf, Language::PostScript, Language::Pcl, Language::Pdf];

    /// The word for it in the registry.
    pub fn word(self) -> &'static str {
        match self {
            Language::Pwg => "pwg",
            Language::Urf => "urf",
            Language::PostScript => "postscript",
            Language::Pcl => "pcl",
            Language::Pdf => "pdf",
        }
    }

    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|language| language.word() == word)
    }

    /// What people call it.
    pub fn name(self) -> &'static str {
        match self {
            Language::Pwg => "PWG raster",
            Language::Urf => "URF",
            Language::PostScript => "PostScript",
            Language::Pcl => "PCL",
            Language::Pdf => "PDF",
        }
    }

    /// The name of such a file on the network. Capitals and small letters are the same
    /// in it.
    pub fn mime(self) -> &'static str {
        match self {
            Language::Pwg => "image/pwg-raster",
            Language::Urf => "image/urf",
            Language::PostScript => "application/postscript",
            Language::Pcl => "application/vnd.hp-PCL",
            Language::Pdf => "application/pdf",
        }
    }

    /// Begins a document.
    pub fn writer(self, document: &Document<'_>, out: &mut Vec<u8>) -> Box<dyn Writer> {
        match self {
            Language::Pwg => Box::new(pwg::Pwg::new(document, out)),
            Language::Urf => Box::new(urf::Urf::new(document, out)),
            Language::PostScript => Box::new(ps::PostScript::new(document, out)),
            Language::Pcl => Box::new(pcl::Pcl::new(document, out)),
            Language::Pdf => Box::new(pdf::Pdf::new(document, out)),
        }
    }
}

/// Writes a document, page by page.
///
/// Everything is added to the end of `out`. Whoever calls hands that on and empties it
/// whenever it is convenient: nothing that was written is looked at again. So a document
/// is never in memory as a whole.
///
/// All pages are on the same paper, and have the size of it.
///
/// To make several copies, the whole document is sent several times, one behind the
/// other (but for IPP, where the printer is told).
pub trait Writer {
    fn begin_page(&mut self, shape: &Shape, out: &mut Vec<u8>);

    /// The next lines of the page, whole ones, as many as there are at hand. A page has
    /// as many as its shape says, neither more nor fewer.
    fn lines(&mut self, lines: &[u8], out: &mut Vec<u8>);

    fn end_page(&mut self, out: &mut Vec<u8>);

    /// Ends the document.
    fn finish(&mut self, out: &mut Vec<u8>);
}

/// Text at the end of bytes.
trait Append {
    fn put(&mut self, text: fmt::Arguments<'_>);
}

impl Append for Vec<u8> {
    fn put(&mut self, text: fmt::Arguments<'_>) {
        struct Letters<'a>(&'a mut Vec<u8>);

        impl fmt::Write for Letters<'_> {
            fn write_str(&mut self, text: &str) -> fmt::Result {
                self.0.extend(text.as_bytes());
                Ok(())
            }
        }

        // There is nothing that could go wrong.
        let _ = Letters(self).write_fmt(text);
    }
}

/// Whoever was asked for bytes cannot go on: the disk reports an error, or somebody has
/// pressed Cancel. Why is known to the one who says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stop;

/// The bytes of a document that is read, wherever they are.
pub trait Source {
    /// Fills the front of `buffer` with the bytes that come next, and says how many it
    /// has fetched. Less than there is room for means nothing, but none means that
    /// there are no more.
    fn read(&mut self, buffer: &mut [u8]) -> Result<usize, Stop>;
}

/// A document that is in memory.
impl Source for &[u8] {
    fn read(&mut self, buffer: &mut [u8]) -> Result<usize, Stop> {
        let (now, later) = self.split_at(self.len().min(buffer.len()));
        buffer[..now.len()].copy_from_slice(now);
        *self = later;
        Ok(now.len())
    }
}

/// Why a document, or the answer of a printer, cannot be read. The text reads on after
/// "The document cannot be printed: ".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrintError {
    /// Whoever fetches the bytes could not go on ([`Stop`]).
    Stopped,
    /// It is something else, or contradicts itself; the words say what is wrong.
    Damaged(&'static str),
    /// It has something that is not read here; the words say what.
    NotSupported(&'static str),
}

impl PrintError {
    /// What nearly everything comes to that was cut off.
    const ENDS: Self = PrintError::Damaged(t!("it ends too early"));
    const CONTRADICTS: Self = PrintError::Damaged(t!("it contradicts itself"));
}

impl From<Stop> for PrintError {
    fn from(_: Stop) -> Self {
        PrintError::Stopped
    }
}

impl Say for PrintError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            PrintError::Stopped => say!(to, "it could not be read to its end"),
            PrintError::Damaged(why) => say!(to, "it is damaged ({why})", why = Word(why)),
            PrintError::NotSupported(what) => say!(to, "it has something that is not read here ({what})", what = Word(what)),
        }
    }
}

impl fmt::Display for PrintError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

#[cfg(test)]
mod tests {
    use std::string::ToString;

    use super::*;

    #[test]
    fn a_language_is_found_by_its_word() {
        for language in Language::ALL {
            assert_eq!(Language::from_word(language.word()), Some(language));
            // It is a value of the registry, and a kind of file for a printer.
            assert!(language.word().bytes().all(|byte| byte.is_ascii_lowercase()));
            assert_eq!(language.mime().split('/').count(), 2);
        }
        assert_eq!([Language::from_word("PCL"), Language::from_word("")], [None, None]);
    }

    #[test]
    fn errors_are_sentences() {
        assert_eq!(PrintError::from(Stop).to_string(), "it could not be read to its end");
        assert_eq!(PrintError::ENDS.to_string(), "it is damaged (it ends too early)");
        assert_eq!(PrintError::NotSupported(t!("other colours")).to_string(), "it has something that is not read here (other colours)");
    }

    /// A document in memory is a source as slow ones are: it ends with a zero, and not
    /// before.
    #[test]
    fn bytes_are_a_source() {
        let (mut document, mut buffer) = (&b"abcde"[..], [0; 3]);
        assert_eq!((document.read(&mut buffer), buffer), (Ok(3), *b"abc"));
        assert_eq!((document.read(&mut buffer), buffer), (Ok(2), *b"dec"));
        assert_eq!(document.read(&mut buffer), Ok(0));
    }
}
