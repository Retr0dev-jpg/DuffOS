//! From the pages a program has left behind to what a printer reads.

use alloc::vec::Vec;

use duffos_lang::t;

use super::{Original, Unsent};
use crate::ipp::Way;
use crate::page::{Back, Document, Paper, Shape};
use crate::raster::Fit;
use crate::{PrintError, Source, Stop, pwg};

/// What is written is handed on in pieces of about this size.
const OUT_BYTES: usize = 64 * 1024;
/// A page has to be in memory as a whole for a printer that wants the back of a sheet from the
/// other end. One that takes more than this is not: such a document is printed on one side.
/// There is room for paper of all sizes in colour with 300 dots to the inch, and for A4 in
/// grey with 600.
const MOST_PAGE_BYTES: usize = 36 * 1024 * 1024;

/// What becomes of a document, piece by piece.
pub enum Out<'a> {
    /// Page `page` of `pages` begins.
    Page { page: u32, pages: u32 },
    /// These are the next bytes.
    Bytes(&'a [u8]),
}

/// Reads a document from its beginning.
struct FromTheBeginning<'a> {
    original: &'a mut dyn Original,
    at: u64,
}

impl Source for FromTheBeginning<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> Result<usize, Stop> {
        let count = self.original.read_at(self.at, buffer)?;
        self.at += count as u64;
        Ok(count)
    }
}

type Reader<'a> = pwg::Reader<FromTheBeginning<'a>>;

/// The first page, and the reader that has come to it.
fn begin(original: &mut dyn Original) -> Result<(Reader<'_>, Shape), PrintError> {
    let mut reader = pwg::Reader::new(FromTheBeginning { original, at: 0 })?;
    let shape = reader.next_page()?.ok_or(PrintError::Damaged(t!("it has no pages")))?;
    Ok((reader, shape))
}

/// What there is to know about a document before it is printed.
pub struct First {
    pub paper: Paper,
    /// How many pages there are, or 0 if the document does not say it.
    pub pages: u32,
}

pub fn first_page(original: &mut dyn Original) -> Result<First, PrintError> {
    let (reader, shape) = begin(original)?;
    Ok(First { paper: shape.paper, pages: reader.pages() })
}

/// Writes a document in another way, page by page, and hands it to `sink`.
pub fn translate(
    original: &mut dyn Original,
    title: &str,
    way: &Way,
    both_sides: bool,
    sink: &mut dyn FnMut(Out<'_>) -> Result<(), Unsent>,
) -> Result<(), Unsent> {
    let (mut reader, first) = begin(original)?;
    let pages = reader.pages();
    let wanted = |shape: Shape| Shape::new(shape.paper, way.dpi, way.colours);
    let page_bytes = |shape: &Shape| shape.line_bytes() * shape.height as usize;
    let has_room = way.back == Back::Same || page_bytes(&wanted(first)) <= MOST_PAGE_BYTES;
    let back = (both_sides && has_room).then_some(way.back);

    let mut out = Vec::new();
    let mut writer = way.language.writer(&Document { title, pages, both_sides: back }, &mut out);
    let (mut next, mut number) = (Some(first), 0);
    let mut lines = Vec::new();
    while let Some(shape) = next {
        number += 1;
        sink(Out::Page { page: number, pages: pages.max(number) })?;
        let to = wanted(shape);
        // The second page, the fourth and so on are on the back of a sheet.
        let turned = back.filter(|&back| back != Back::Same && number % 2 == 0);
        let mut fit = Fit::new(shape, to);
        writer.begin_page(&to, &mut out);
        lines.clear();
        while let Some(line) = reader.line()? {
            fit.line(line, &mut lines);
            if turned.is_none() {
                writer.lines(&lines, &mut out);
                lines.clear();
                if out.len() >= OUT_BYTES {
                    sink(Out::Bytes(&out))?;
                    out.clear();
                }
            } else if lines.is_empty() && lines.capacity() < page_bytes(&to) {
                lines.try_reserve_exact(page_bytes(&to)).map_err(|_| Stop)?;
            }
        }
        if let Some(back) = turned {
            back.arrange(&to, &mut lines);
            writer.lines(&lines, &mut out);
        }
        writer.end_page(&mut out);
        next = reader.next_page()?;
    }
    writer.finish(&mut out);
    sink(Out::Bytes(&out))
}
