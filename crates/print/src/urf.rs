//! URF, the raster of AirPrint: a near relative of PWG raster for the printers that do
//! not take that.
//!
//! Apple has published nothing about it, so this follows what open programs write,
//! CUPS first of all. A document is the word `UNIRAST` with a zero behind it, how many
//! pages it has, and the pages, each with a head of 32 bytes. The lines are those of
//! PWG raster.

use alloc::vec::Vec;

use crate::Writer;
use crate::page::{Colours, Document, Shape};
use crate::pwg::Lines;

const SYNC: [u8; 8] = *b"UNIRAST\0";
const HEAD_BYTES: usize = 32;

/// How the sides of a sheet are used.
const ONE_SIDE: u8 = 1;
const BOTH_LIKE_A_BOOK: u8 = 3;
/// Neither a sketch nor a photograph.
const NORMAL_QUALITY: u8 = 4;

/// Writes a document. What the pages for the back of a sheet have to be like is in no
/// field of it; the printer goes by what it has said itself.
pub struct Urf {
    both_sides: bool,
    lines: Lines,
}

impl Urf {
    pub fn new(document: &Document<'_>, out: &mut Vec<u8>) -> Self {
        out.extend(SYNC);
        out.extend(document.pages.to_be_bytes());
        Self { both_sides: document.both_sides.is_some(), lines: Lines::default() }
    }
}

impl Writer for Urf {
    fn begin_page(&mut self, shape: &Shape, out: &mut Vec<u8>) {
        let mut head = [0; HEAD_BYTES];
        head[0] = 8 * shape.colours.bytes() as u8;
        // Grey and colours as the screen has them.
        head[1] = match shape.colours {
            Colours::Grey => 0,
            Colours::Rgb => 1,
        };
        head[2] = if self.both_sides { BOTH_LIKE_A_BOOK } else { ONE_SIDE };
        head[3] = NORMAL_QUALITY;
        // Kind of paper and drawer, 0 each: the printer knows best.
        head[12..16].copy_from_slice(&shape.width.to_be_bytes());
        head[16..20].copy_from_slice(&shape.height.to_be_bytes());
        head[20..24].copy_from_slice(&shape.dpi.to_be_bytes());
        out.extend(head);
        self.lines = Lines::new(shape);
    }

    fn lines(&mut self, lines: &[u8], out: &mut Vec<u8>) {
        self.lines.add(lines, out);
    }

    fn end_page(&mut self, out: &mut Vec<u8>) {
        self.lines.finish(out);
    }

    fn finish(&mut self, _out: &mut Vec<u8>) {}
}
