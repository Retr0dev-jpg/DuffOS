//! PDF 1.4: what "Save as PDF" writes.
//!
//! Every page of the file is one picture, in runs (`RunLengthDecode`). That is no small
//! file, but one that every program and many a printer can read. There is no text in it
//! that could be searched or copied.
//!
//! A file is only ever added to at its end, so what is not known before the end of a
//! page or of the document stands behind it: how long a picture is, what pages there
//! are, and where in the file every part begins.

mod read;

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt::{self, Write as _};

use crate::page::{Colours, Document, Shape};
use crate::{Append, Writer, packbits};

pub use read::{Picture, pages};

/// The numbers of the parts there are one of in a file.
const CATALOGUE: usize = 1;
const PAGES: usize = 2;
const ABOUT: usize = 3;
/// The first part of the first page. Every page has four: itself, what is done on
/// it, its picture, and how long that is.
const FIRST: usize = 4;
const PARTS_OF_A_PAGE: usize = 4;

/// Writes a file.
pub struct Pdf {
    /// The title, as the file has it.
    title: String,
    /// How long the file is by now.
    length: u64,
    /// Where each part begins, in the order of the numbers from 1 on.
    places: Vec<u64>,
    /// The bytes of the picture that is being written.
    picture: u64,
}

impl Pdf {
    pub fn new(document: &Document<'_>, out: &mut Vec<u8>) -> Self {
        let mut pdf = Self { title: text(document.title), length: 0, places: vec![0; FIRST - 1], picture: 0 };
        // Four bytes that are no letters say that this is no text file.
        pdf.add(out, |out| out.extend(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n"));
        pdf
    }

    /// Adds to the file and counts the bytes.
    fn add(&mut self, out: &mut Vec<u8>, write: impl FnOnce(&mut Vec<u8>)) {
        let before = out.len();
        write(out);
        self.length += (out.len() - before) as u64;
    }

    /// Begins the part with the number that follows, and says it.
    fn begin(&mut self) -> usize {
        self.places.push(self.length);
        self.places.len()
    }
}

impl Writer for Pdf {
    fn begin_page(&mut self, shape: &Shape, out: &mut Vec<u8>) {
        let (width, height) = shape.paper.size_in(7200);
        let (width, height) = (Points(width), Points(height));
        let page = self.begin();
        let (work, picture, length) = (page + 1, page + 2, page + 3);
        self.add(out, |out| {
            out.put(format_args!(
                "{page} 0 obj\n<< /Type /Page /Parent {PAGES} 0 R /MediaBox [0 0 {width} {height}] /Contents {work} 0 R\n\
                 /Resources << /ProcSet [/PDF /ImageB /ImageC] /XObject << /Page {picture} 0 R >> >> >>\nendobj\n"
            ));
        });
        // A picture is one step wide and high until somebody makes it larger.
        let mut what = String::new();
        let _ = write!(what, "q {width} 0 0 {height} 0 0 cm /Page Do Q");
        self.begin();
        self.add(out, |out| out.put(format_args!("{work} 0 obj\n<< /Length {} >>\nstream\n{what}\nendstream\nendobj\n", what.len())));
        let space = match shape.colours {
            Colours::Grey => "DeviceGray",
            Colours::Rgb => "DeviceRGB",
        };
        self.begin();
        self.add(out, |out| {
            out.put(format_args!(
                "{picture} 0 obj\n<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /{space} /BitsPerComponent 8\n\
                 /Filter /RunLengthDecode /Length {length} 0 R >>\nstream\n",
                shape.width, shape.height
            ));
        });
        self.picture = self.length;
    }

    fn lines(&mut self, lines: &[u8], out: &mut Vec<u8>) {
        self.add(out, |out| packbits::pack(lines, out));
    }

    fn end_page(&mut self, out: &mut Vec<u8>) {
        self.add(out, |out| out.push(packbits::END));
        let bytes = self.length - self.picture;
        self.add(out, |out| out.extend(b"\nendstream\nendobj\n"));
        let length = self.begin();
        self.add(out, |out| out.put(format_args!("{length} 0 obj\n{bytes}\nendobj\n")));
    }

    fn finish(&mut self, out: &mut Vec<u8>) {
        let count = (self.places.len() + 1 - FIRST) / PARTS_OF_A_PAGE;
        self.places[CATALOGUE - 1] = self.length;
        self.add(out, |out| out.put(format_args!("{CATALOGUE} 0 obj\n<< /Type /Catalog /Pages {PAGES} 0 R >>\nendobj\n")));
        self.places[PAGES - 1] = self.length;
        self.add(out, |out| {
            out.put(format_args!("{PAGES} 0 obj\n<< /Type /Pages /Count {count} /Kids ["));
            for page in 0..count {
                // No line is longer than 255 characters.
                let between = if page % 10 == 0 { '\n' } else { ' ' };
                out.put(format_args!("{between}{} 0 R", FIRST + page * PARTS_OF_A_PAGE));
            }
            out.extend(b"\n] >>\nendobj\n");
        });
        self.places[ABOUT - 1] = self.length;
        let title = core::mem::take(&mut self.title);
        self.add(out, |out| out.put(format_args!("{ABOUT} 0 obj\n<< /Title {title} /Producer (DuffOS) >>\nendobj\n")));

        // Every line has 20 bytes, so that a reader finds the place of a part without
        // reading the others.
        let table = self.length;
        out.put(format_args!("xref\n0 {}\n0000000000 65535 f \n", self.places.len() + 1));
        for place in &self.places {
            out.put(format_args!("{place:010} 00000 n \n"));
        }
        out.put(format_args!(
            "trailer\n<< /Size {} /Root {CATALOGUE} 0 R /Info {ABOUT} 0 R >>\nstartxref\n{table}\n%%EOF\n",
            self.places.len() + 1
        ));
    }
}

/// Points, of which an inch has 72, given in hundredths of them.
struct Points(u32);

impl fmt::Display for Points {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{:02}", self.0 / 100, self.0 % 100)
    }
}

/// A text as PDF has it: UTF-16, the higher byte first, in digits. That way no letter
/// means something else to a reader.
fn text(text: &str) -> String {
    let mut digits = String::from("<FEFF");
    for (at, unit) in text.encode_utf16().enumerate() {
        // No line is longer than 255 characters.
        let between = if at % 50 == 49 { "\n" } else { "" };
        let _ = write!(digits, "{between}{unit:04X}");
    }
    digits.push('>');
    digits
}

#[cfg(test)]
mod tests {
    use duffos_lang::t;

    use super::*;
    use crate::PrintError;
    use crate::page::Paper;

    fn sample() -> Vec<u8> {
        let mut out = Vec::new();
        let mut writer = Pdf::new(&Document { title: "è", pages: 2, both_sides: None }, &mut out);
        for colours in [Colours::Grey, Colours::Rgb] {
            let shape = Shape { width: 2, height: 2, dpi: 300, colours, paper: Paper::Letter };
            writer.begin_page(&shape, &mut out);
            let dots: Vec<u8> = (0..2 * shape.line_bytes()).map(|at| (at / 2) as u8).collect();
            writer.lines(&dots, &mut out);
            writer.end_page(&mut out);
        }
        writer.finish(&mut out);
        out
    }

    #[test]
    fn a_small_file_is_read_again() {
        let file = sample();
        let grey = Picture { page: (61200, 79200), width: 2, height: 2, colours: Colours::Grey, dots: vec![0, 0, 1, 1] };
        let rgb = Picture { colours: Colours::Rgb, dots: vec![0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5], ..grey.clone() };
        assert_eq!(pages(&file), Ok(vec![grey, rgb]));
        assert!(file.split(|&byte| byte == b'\n').all(|line| line.len() < 256));
        // Every place in the table is that of the part with its number.
        let first = b"\n0000000000 65535 f \n";
        let table = file.windows(first.len()).position(|words| words == first).unwrap() + first.len();
        let table = core::str::from_utf8(&file[table..]).unwrap().lines();
        for (number, line) in table.take_while(|line| line.ends_with(" 00000 n ")).enumerate() {
            let at: usize = line[..10].parse().unwrap();
            assert!(file[at..].starts_with(alloc::format!("{} 0 obj\n", number + 1).as_bytes()), "{line}");
        }
    }

    #[test]
    fn a_title_is_written_in_digits() {
        assert_eq!(text(""), "<FEFF>");
        assert_eq!(text("(è)"), "<FEFF002800E80029>");
        assert_eq!(text("\u{1F5A8}"), "<FEFFD83DDDA8>");
        assert!(text(&"x".repeat(255)).lines().all(|line| line.len() < 256));
    }

    /// Whatever is wrong with a file, it is read or refused.
    #[test]
    fn any_file_is_read_or_refused() {
        let file = sample();
        for end in 0..file.len() - 8 {
            assert!(pages(&file[..end]).is_err(), "{end}");
        }
        for at in 0..file.len() {
            for value in [0, b' ', b'0', b'9', b'/', b'<', b'>', b'[', b'(', 0x7F, 0x80, 0xFF] {
                let mut changed = file.clone();
                changed[at] = value;
                let _ = pages(&changed);
            }
        }
        assert_eq!(pages(b"BM"), Err(PrintError::Damaged(t!("it does not begin as such a document does"))));
        let deep = [&b"%PDF-1.4\nxref\n0 0\ntrailer\n"[..], &b"[".repeat(100_000), b"\nstartxref\n9\n%%EOF\n"].concat();
        assert_eq!(pages(&deep), Err(PrintError::CONTRADICTS));
    }
}
