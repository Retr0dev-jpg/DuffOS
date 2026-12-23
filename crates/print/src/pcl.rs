//! PCL 5: what laser printers read that are connected by a cable, or by port 9100.
//!
//! The document is a row of commands that begin with an escape character: the paper,
//! how close the dots are, and then each line with its bits in PackBits. There is
//! only black: a printer that knows the colours of PCL 5c does not say so, and one
//! that does not would print them as rubbish. So a page is made of black dots here,
//! which takes the colours as grey.
//!
//! The commands are those of Hewlett-Packard's "PCL 5 Printer Language Technical
//! Reference Manual".

use alloc::vec::Vec;

use crate::page::{Colours, Document, Paper, Shape};
use crate::raster::{Dots, Fit};
use crate::{Append, Writer, packbits};

/// The number PCL has for a kind of paper, and how far from the left edge of the
/// sheet its lines begin, in dots of 300 to the inch. Nothing can be placed further
/// to the left, nor closer to the right edge.
fn sheet(paper: Paper) -> (u32, u32) {
    match paper {
        Paper::A4 => (26, 71),
        Paper::A5 => (25, 71),
        Paper::Letter => (2, 75),
        Paper::Legal => (3, 75),
    }
}

/// Writes a document.
pub struct Pcl {
    both_sides: bool,
    begun: bool,
    page: Option<Open>,
}

/// A page that is being written.
struct Open {
    shape: Shape,
    /// Takes the colours out.
    fit: Fit,
    dots: Dots,
    /// The dots at each side that no line reaches.
    side: usize,
    /// White lines that nothing black has followed yet.
    white: u32,
}

impl Pcl {
    pub fn new(document: &Document<'_>, out: &mut Vec<u8>) -> Self {
        // Forget what others have left behind.
        out.extend(b"\x1BE");
        Self { both_sides: document.both_sides.is_some(), begun: false, page: None }
    }

    /// What holds for all pages. The paper must be known for it.
    fn begin(&mut self, shape: &Shape, out: &mut Vec<u8>) {
        let (paper, _) = sheet(shape.paper);
        // One side or both, the paper, upright, no new page where one is full, and no
        // white at the top that is added by the printer. That comes last: each of the
        // three before it brings the half inch back which printers leave white there.
        let sides = u32::from(self.both_sides);
        out.put(format_args!("\x1B&l{sides}S\x1B&l{paper}A\x1B&l0O\x1B&l0L\x1B&l0E"));
        out.put(format_args!("\x1B*t{}R", shape.dpi));
    }
}

impl Writer for Pcl {
    fn begin_page(&mut self, shape: &Shape, out: &mut Vec<u8>) {
        if !self.begun {
            self.begin(shape, out);
            self.begun = true;
        }
        let side = (sheet(shape.paper).1 * shape.dpi / 300) as usize;
        let width = (shape.width as usize).saturating_sub(2 * side);
        // The upper left corner, so many dots across and down, begin there, PackBits.
        out.put(format_args!("\x1B*p0x0Y\x1B*r{width}s{}T\x1B*r1A\x1B*b2M", shape.height));
        let grey = Shape { colours: Colours::Grey, ..*shape };
        self.page = Some(Open { shape: *shape, fit: Fit::new(*shape, grey), dots: Dots::new(width), side, white: 0 });
    }

    fn lines(&mut self, lines: &[u8], out: &mut Vec<u8>) {
        let Some(page) = &mut self.page else { return };
        let (mut grey, mut bits, mut packed) = (Vec::new(), Vec::new(), Vec::new());
        for line in lines.chunks_exact(page.shape.line_bytes().max(1)) {
            grey.clear();
            page.fit.line(line, &mut grey);
            bits.clear();
            let printed = page.side..grey.len().saturating_sub(page.side);
            page.dots.line(grey.get(printed).unwrap_or_default(), &mut bits);
            if bits.iter().all(|&byte| byte == 0) {
                page.white += 1;
                continue;
            }
            if page.white > 0 {
                out.put(format_args!("\x1B*b{}Y", page.white));
                page.white = 0;
            }
            // What is white at the end of a line need not be said.
            let used = bits.iter().rposition(|&byte| byte != 0).map_or(0, |last| last + 1);
            packed.clear();
            packbits::pack(&bits[..used], &mut packed);
            out.put(format_args!("\x1B*b{}W", packed.len()));
            out.extend(&packed);
        }
    }

    fn end_page(&mut self, out: &mut Vec<u8>) {
        // The end of the picture, and the sheet comes out.
        out.extend(b"\x1B*rB\x0C");
        self.page = None;
    }

    fn finish(&mut self, out: &mut Vec<u8>) {
        out.extend(b"\x1BE");
    }
}
