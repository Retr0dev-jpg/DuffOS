//! PostScript level 2, for printers that know it.
//!
//! A document is a program that paints: here nothing but pictures, one for each band of
//! a page, in grey or in colour. How a printer makes dots of that is its own affair.
//!
//! A picture is in runs (`RunLengthDecode`), and those are written in 85 letters
//! (`ASCII85Decode`), which takes a quarter more. A printer behind a cable takes some
//! bytes for itself, the one with the number 4 above all, at which many end the
//! document; and there is no telling which printers do.
//!
//! The document has the comments of Adobe's "Document Structuring Conventions" 3.0,
//! by which programs find the pages in it.

use alloc::string::String;
use alloc::vec::Vec;

use crate::page::{BAND_LINES, Colours, Document, Shape};
use crate::{Append, Writer, packbits};

/// The longest title: with it a comment still has fewer than 255 characters, which is
/// the longest one may be.
const TITLE_CHARS: usize = 100;

/// Writes a document.
pub struct PostScript {
    both_sides: bool,
    /// Whether the front of the document says how many pages there are. If not, its end
    /// does.
    counted: bool,
    /// The pages that were begun.
    pages: u32,
    shape: Option<Shape>,
    /// The lines of the band that is not written yet: where on the page it begins, how
    /// many there are, and what they are, already as letters.
    top: u32,
    lines: u32,
    picture: Letters,
}

impl PostScript {
    pub fn new(document: &Document<'_>, out: &mut Vec<u8>) -> Self {
        out.put(format_args!("%!PS-Adobe-3.0\n%%Creator: DuffOS\n%%Title: ({})\n", title(document.title)));
        let counted = document.pages > 0;
        if counted {
            out.put(format_args!("%%Pages: {}\n", document.pages));
        } else {
            out.extend(b"%%Pages: (atend)\n");
        }
        out.extend(b"%%LanguageLevel: 2\n%%DocumentData: Clean7Bit\n%%EndComments\n");
        // `band` is called with the width, the place of its first line and the number of
        // its lines, and reads the picture behind it. An image ends when it has its last
        // dot. What is left of the letters then has to be read too, or it would be taken
        // for a part of the program.
        out.extend(concat!(
            "%%BeginProlog\n",
            "/band {\n",
            "  /lines exch def /top exch def /width exch def\n",
            "  /letters currentfile /ASCII85Decode filter def\n",
            "  << /ImageType 1 /Width width /Height lines /BitsPerComponent 8 /Decode decode\n",
            "     /ImageMatrix [1 0 0 1 0 top neg] /DataSource letters /RunLengthDecode filter >> image\n",
            "  letters flushfile\n",
            "} def\n",
            "%%EndProlog\n",
        ).as_bytes());
        let empty = Letters::default();
        Self { both_sides: document.both_sides.is_some(), counted, pages: 0, shape: None, top: 0, lines: 0, picture: empty }
    }

    /// Writes the lines there are as a picture.
    fn end_band(&mut self, shape: &Shape, out: &mut Vec<u8>) {
        if self.lines > 0 {
            self.picture.add(&[packbits::END]);
            out.put(format_args!("{} {} {} band\n", shape.width, self.top, self.lines));
            self.picture.finish(out);
            self.top += self.lines;
            self.lines = 0;
        }
    }
}

impl Writer for PostScript {
    fn begin_page(&mut self, shape: &Shape, out: &mut Vec<u8>) {
        let (width, height) = shape.paper.size_in(72);
        if self.pages == 0 {
            // A printer that does not have what is asked for goes on without it.
            out.put(format_args!("%%BeginSetup\nmark {{ << /PageSize [{width} {height}] >> setpagedevice }} stopped cleartomark\n"));
            out.put(format_args!("mark {{ << /Duplex {} /Tumble false >> setpagedevice }} stopped cleartomark\n%%EndSetup\n", self.both_sides));
        }
        self.pages += 1;
        // From here on a step is a dot, and down is down.
        out.put(format_args!("%%Page: {0} {0}\nsave\n0 {height} translate 72 {1} div dup neg scale\n", self.pages, shape.dpi));
        out.extend(match shape.colours {
            Colours::Grey => &b"/DeviceGray setcolorspace /decode [0 1] def\n"[..],
            Colours::Rgb => b"/DeviceRGB setcolorspace /decode [0 1 0 1 0 1] def\n",
        });
        self.shape = Some(*shape);
        self.top = 0;
    }

    fn lines(&mut self, lines: &[u8], out: &mut Vec<u8>) {
        let Some(shape) = self.shape else { return };
        let mut packed = Vec::new();
        for line in lines.chunks_exact(shape.line_bytes().max(1)) {
            packed.clear();
            packbits::pack(line, &mut packed);
            self.picture.add(&packed);
            self.lines += 1;
            if self.lines == BAND_LINES as u32 {
                self.end_band(&shape, out);
            }
        }
    }

    fn end_page(&mut self, out: &mut Vec<u8>) {
        if let Some(shape) = self.shape.take() {
            self.end_band(&shape, out);
            out.extend(b"restore showpage\n");
        }
    }

    fn finish(&mut self, out: &mut Vec<u8>) {
        if !self.counted {
            out.put(format_args!("%%Trailer\n%%Pages: {}\n", self.pages));
        }
        out.extend(b"%%EOF\n");
    }
}

/// A title for a comment and between brackets, in the letters every printer has.
fn title(title: &str) -> String {
    let plain = |ch: char| if matches!(ch, ' '..='~') && !matches!(ch, '(' | ')' | '\\') { ch } else { '?' };
    title.chars().take(TITLE_CHARS).map(plain).collect()
}

/// Bytes as `ASCII85Decode` reads them: four of them are five letters.
#[derive(Default)]
struct Letters {
    text: Vec<u8>,
    /// How long the last line of the text is.
    column: usize,
    /// The bytes that are fewer than four.
    rest: Vec<u8>,
}

impl Letters {
    const LINE: usize = 75;

    fn add(&mut self, bytes: &[u8]) {
        let mut bytes = bytes;
        if !self.rest.is_empty() {
            let missing = bytes.len().min(4 - self.rest.len());
            self.rest.extend(&bytes[..missing]);
            bytes = &bytes[missing..];
            let Some(&four) = self.rest.first_chunk::<4>().filter(|_| self.rest.len() == 4) else { return };
            self.rest.clear();
            self.four(four);
        }
        let (fours, rest) = bytes.as_chunks::<4>();
        fours.iter().for_each(|&four| self.four(four));
        self.rest.extend(rest);
    }

    fn four(&mut self, bytes: [u8; 4]) {
        if bytes == [0; 4] {
            self.write(b"z");
        } else {
            self.write(&letters_of(bytes));
        }
    }

    fn write(&mut self, letters: &[u8]) {
        if self.column + letters.len() > Self::LINE {
            self.text.push(b'\n');
            self.column = 0;
        }
        if self.column == 0 && letters[0] == b'%' {
            // Two of them at the front of a line would look like a comment about the
            // document. A blank means nothing among the letters.
            self.text.push(b' ');
        }
        self.text.extend(letters);
        self.column += letters.len();
    }

    /// Hands out all of the text with its end behind it, and begins again.
    fn finish(&mut self, out: &mut Vec<u8>) {
        if !self.rest.is_empty() {
            // As many letters as there are bytes, and one more.
            let count = self.rest.len();
            let mut four = [0; 4];
            four[..count].copy_from_slice(&self.rest);
            self.rest.clear();
            self.write(&letters_of(four)[..=count]);
        }
        out.append(&mut self.text);
        out.extend(b"~>\n");
        self.column = 0;
    }
}

fn letters_of(bytes: [u8; 4]) -> [u8; 5] {
    let mut number = u32::from_be_bytes(bytes);
    let mut letters = [0; 5];
    for letter in letters.iter_mut().rev() {
        *letter = b'!' + (number % 85) as u8;
        number /= 85;
    }
    letters
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::Paper;

    #[test]
    fn pages_that_nobody_counted_are_counted_at_the_end() {
        let shape = Shape { width: 1, height: 1, dpi: 300, colours: Colours::Grey, paper: Paper::A4 };
        for (known, front, end) in [(2, "%%Pages: 2\n", "restore showpage\n%%EOF\n"), (0, "%%Pages: (atend)\n", "%%Trailer\n%%Pages: 2\n%%EOF\n")] {
            let mut out = Vec::new();
            let mut writer = PostScript::new(&Document { title: "", pages: known, both_sides: None }, &mut out);
            for _ in 0..2 {
                writer.begin_page(&shape, &mut out);
                writer.lines(&[0], &mut out);
                writer.end_page(&mut out);
            }
            writer.finish(&mut out);
            let text = String::from_utf8(out).unwrap();
            assert!(text.contains(front) && text.ends_with(end), "{text}");
        }
    }

    fn letters(bytes: &[u8]) -> Vec<u8> {
        let (mut letters, mut out) = (Letters::default(), Vec::new());
        letters.add(bytes);
        letters.finish(&mut out);
        out
    }

    #[test]
    fn bytes_become_letters() {
        assert_eq!(letters(b""), b"~>\n");
        assert_eq!(letters(b"Man "), b"9jqo^~>\n");
        assert_eq!(letters(b"Man sure."), b"9jqo^F*2M7/c~>\n");
        assert_eq!(letters(&[0; 4]), b"z~>\n");
        assert_eq!(letters(&[0; 5]), b"z!!~>\n");
        assert_eq!(letters(&[255; 4]), b"s8W-!~>\n");
        // It does not matter in which pieces they come.
        let bytes: Vec<u8> = (0..=255).chain([0; 9]).collect();
        for piece in 1..12 {
            let (mut pieces, mut out) = (Letters::default(), Vec::new());
            bytes.chunks(piece).for_each(|piece| pieces.add(piece));
            pieces.finish(&mut out);
            assert_eq!(out, letters(&bytes));
        }
    }

    #[test]
    fn no_line_of_letters_looks_like_a_comment() {
        // These four bytes are five times the letter for 4.
        let percent = (0..5).fold(0u32, |number, _| number * 85 + 4).to_be_bytes();
        let text = letters(&percent.repeat(40));
        let lines: Vec<&[u8]> = text.split(|&byte| byte == b'\n').collect();
        assert_eq!(lines.len(), 4);
        assert!(lines[..2].iter().all(|line| line.starts_with(b" %%%") && line.len() == Letters::LINE + 1));
    }

    #[test]
    fn a_title_is_plain() {
        assert_eq!(title("Citt\u{E0} (2)\n\\.txt"), "Citt? ?2???.txt");
        assert_eq!(title(&"x".repeat(1000)).len(), TITLE_CHARS);
    }
}
