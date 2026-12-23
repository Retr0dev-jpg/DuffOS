//! PWG raster: what practically every printer on a network reads, and what a program
//! leaves behind for the one that sends it to the printer.
//!
//! The standard is PWG 5102.4 ("PWG Raster Format", 2012). A document is the word
//! `RaS2` and then the pages, each with a head of 1796 bytes. Behind it come the
//! lines from the top: a byte says how often a line is repeated, and then the dots of
//! the line follow in runs. Numbers begin with their highest byte.
//!
//! The head has some 40 fields. What is 0 in it is for the printer to choose, and
//! most of it is said in the request that brings the document ([`crate::ipp`]). So
//! only what the picture is made of is filled in, and what the back of a sheet needs.

use alloc::vec;
use alloc::vec::Vec;
use core::ops::{Range, RangeInclusive};

use duffos_lang::t;

use crate::page::{Back, Colours, Document, Paper, Shape};
use crate::{PrintError, Source, Writer};

/// What a document begins with.
const SYNC: [u8; 4] = *b"RaS2";
const HEAD_BYTES: usize = 1796;
/// The text at the front of every head.
const MARK: &[u8] = b"PwgRaster\0";

/// Where the fields of a head are.
mod field {
    use super::Range;

    pub const DUPLEX: usize = 272;
    pub const DPI_ACROSS: usize = 276;
    pub const DPI_DOWN: usize = 280;
    /// In points.
    pub const PAGE_WIDTH: usize = 352;
    pub const PAGE_HEIGHT: usize = 356;
    pub const WIDTH: usize = 372;
    pub const HEIGHT: usize = 376;
    pub const BITS_PER_COLOUR: usize = 384;
    pub const BITS_PER_DOT: usize = 388;
    pub const LINE_BYTES: usize = 392;
    pub const COLOUR_ORDER: usize = 396;
    pub const COLOUR_SPACE: usize = 400;
    pub const COLOURS: usize = 420;
    pub const PAGES: usize = 452;
    /// The direction of the dots in a line and that of the lines, 1 or -1.
    pub const ACROSS: usize = 456;
    pub const DOWN: usize = 460;
    pub const PAPER: Range<usize> = 1732..1796;
}

/// How many dots to the inch are read.
const DPI: RangeInclusive<u32> = 75..=2400;

/// The number the standard has for a kind of colours: grey or colours as the screen
/// has them.
fn space(colours: Colours) -> u32 {
    match colours {
        Colours::Grey => 18,
        Colours::Rgb => 19,
    }
}

/// Writes a document.
pub struct Pwg {
    pages: u32,
    both_sides: Option<Back>,
    begun: u32,
    lines: Lines,
}

impl Pwg {
    pub fn new(document: &Document<'_>, out: &mut Vec<u8>) -> Self {
        out.extend(SYNC);
        Self { pages: document.pages, both_sides: document.both_sides, begun: 0, lines: Lines::default() }
    }
}

impl Writer for Pwg {
    fn begin_page(&mut self, shape: &Shape, out: &mut Vec<u8>) {
        let mut head = [0; HEAD_BYTES];
        let mut put = |at: usize, number: u32| head[at..at + 4].copy_from_slice(&number.to_be_bytes());
        put(field::DPI_ACROSS, shape.dpi);
        put(field::DPI_DOWN, shape.dpi);
        let (width, height) = shape.paper.size_in(72);
        put(field::PAGE_WIDTH, width);
        put(field::PAGE_HEIGHT, height);
        put(field::WIDTH, shape.width);
        put(field::HEIGHT, shape.height);
        put(field::BITS_PER_COLOUR, 8);
        put(field::BITS_PER_DOT, 8 * shape.colours.bytes() as u32);
        put(field::LINE_BYTES, shape.line_bytes() as u32);
        put(field::COLOUR_SPACE, space(shape.colours));
        put(field::COLOURS, shape.colours.bytes() as u32);
        put(field::PAGES, self.pages);
        put(field::DUPLEX, u32::from(self.both_sides.is_some()));
        let back = self.both_sides.filter(|_| self.begun % 2 == 1).unwrap_or_default();
        put(field::ACROSS, if back == Back::Rotated { -1i32 as u32 } else { 1 });
        put(field::DOWN, if back == Back::Same { 1 } else { -1i32 as u32 });
        head[..MARK.len()].copy_from_slice(MARK);
        let name = shape.paper.standard_name().as_bytes();
        head[field::PAPER][..name.len()].copy_from_slice(name);
        out.extend(head);
        self.begun += 1;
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

/// The lines of a page as PWG raster and URF have them.
#[derive(Default)]
pub(crate) struct Lines {
    line_bytes: usize,
    dot_bytes: usize,
    /// The last line, which may come again, and how often it was there.
    line: Vec<u8>,
    times: u16,
}

impl Lines {
    pub(crate) fn new(shape: &Shape) -> Self {
        Self { line_bytes: shape.line_bytes(), dot_bytes: shape.colours.bytes(), line: Vec::new(), times: 0 }
    }

    pub(crate) fn add(&mut self, lines: &[u8], out: &mut Vec<u8>) {
        for line in lines.chunks_exact(self.line_bytes.max(1)) {
            if self.times > 0 && self.times <= u16::from(u8::MAX) && line == self.line {
                self.times += 1;
                continue;
            }
            self.finish(out);
            self.line.clear();
            self.line.extend(line);
            self.times = 1;
        }
    }

    pub(crate) fn finish(&mut self, out: &mut Vec<u8>) {
        if self.times > 0 {
            out.push((self.times - 1) as u8);
            match self.dot_bytes {
                3 => pack(self.line.as_chunks::<3>().0, 2, out),
                _ => pack(self.line.as_chunks::<1>().0, 3, out),
            }
            self.times = 0;
        }
    }
}

/// Adds a line in runs to `out`: a byte below 128 says that the next dot is meant once
/// and so many times more, one above it that 257 less so many dots follow as they are.
/// That is PackBits the other way round, and with dots in the place of bytes.
///
/// Dots that are left as they are go on until `worth` are equal: fewer would not take
/// less room as a run.
fn pack<const N: usize>(line: &[[u8; N]], worth: usize, out: &mut Vec<u8>) {
    let mut rest = line;
    while let Some(first) = rest.first() {
        let most = &rest[..rest.len().min(128)];
        let run = most.iter().take_while(|&dot| dot == first).count();
        let plain = most.windows(worth).position(|dots| dots.iter().all(|dot| *dot == dots[0])).unwrap_or(most.len());
        let used = if run > 1 || plain < 2 {
            out.push((run - 1) as u8);
            out.extend(first);
            run
        } else {
            out.push((257 - plain) as u8);
            out.extend(rest[..plain].as_flattened());
            plain
        };
        rest = &rest[used..];
    }
}

/// Reads a document, line by line.
///
/// The program that sends a document to the printer may more than the one that has
/// left it behind. So nothing in it is taken for granted: what contradicts itself is an
/// error, and only one line is in memory, which cannot be longer than 61,200 bytes.
///
/// A page has to be as large as the paper it is on, which all the writers count on. One
/// of a single line would also become thousands of lines at once if a printer wants it
/// with finer dots ([`Fit`](crate::raster::Fit)).
pub struct Reader<S> {
    source: S,
    /// What has been fetched, and how much of it was used.
    fetched: Vec<u8>,
    used: usize,
    shape: Option<Shape>,
    pages: u32,
    /// The lines of the page that have not been handed out.
    left: u32,
    /// How often the line below comes again.
    again: u32,
    line: Vec<u8>,
}

impl<S: Source> Reader<S> {
    pub fn new(source: S) -> Result<Self, PrintError> {
        let mut reader =
            Self { source, fetched: Vec::new(), used: 0, shape: None, pages: 0, left: 0, again: 0, line: Vec::new() };
        let mut sync = [0; SYNC.len()];
        if !reader.fill(&mut sync)? || sync != SYNC {
            return Err(PrintError::Damaged(t!("it does not begin as such a document does")));
        }
        Ok(reader)
    }

    /// Goes on to the next page, whatever is left of this one, and says how it is
    /// written. `None` behind the last one.
    pub fn next_page(&mut self) -> Result<Option<Shape>, PrintError> {
        while self.line()?.is_some() {}
        let mut head = [0; HEAD_BYTES];
        if !self.fill(&mut head)? {
            return Ok(None);
        }
        let shape = shape_of(&head)?;
        self.pages = number(&head, field::PAGES);
        self.shape = Some(shape);
        self.left = shape.height;
        self.line = vec![0; shape.line_bytes()];
        Ok(Some(shape))
    }

    /// How many pages the document has, as the page says that was begun last. 0 if
    /// whoever wrote it did not know.
    pub fn pages(&self) -> u32 {
        self.pages
    }

    /// The next line of the page. `None` below the last one.
    pub fn line(&mut self) -> Result<Option<&[u8]>, PrintError> {
        let Some(shape) = self.shape.filter(|_| self.left > 0) else {
            return Ok(None);
        };
        if self.again == 0 {
            // Nothing can be found any more behind an error.
            let left = core::mem::take(&mut self.left);
            self.again = u32::from(self.byte()?) + 1;
            if self.again > left {
                return Err(PrintError::CONTRADICTS);
            }
            match shape.colours {
                Colours::Grey => self.unpack::<1>()?,
                Colours::Rgb => self.unpack::<3>()?,
            }
            self.left = left;
        }
        self.again -= 1;
        self.left -= 1;
        Ok(Some(&self.line))
    }

    /// The other way of [`pack`].
    fn unpack<const N: usize>(&mut self) -> Result<(), PrintError> {
        let mut line = core::mem::take(&mut self.line);
        let mut rest = line.as_chunks_mut::<N>().0;
        while !rest.is_empty() {
            let kind = self.byte()?;
            let dots = match kind {
                0..=127 => usize::from(kind) + 1,
                // The standard has no meaning for it.
                128 => return Err(PrintError::CONTRADICTS),
                _ => 257 - usize::from(kind),
            };
            let (now, later) = rest.split_at_mut_checked(dots).ok_or(PrintError::CONTRADICTS)?;
            if kind < 128 {
                self.exactly(&mut now[0])?;
                let dot = now[0];
                now.fill(dot);
            } else {
                self.exactly(now.as_flattened_mut())?;
            }
            rest = later;
        }
        self.line = line;
        Ok(())
    }

    fn byte(&mut self) -> Result<u8, PrintError> {
        let mut byte = [0];
        self.exactly(&mut byte)?;
        Ok(byte[0])
    }

    /// Fetches as many bytes as there is room for.
    fn exactly(&mut self, room: &mut [u8]) -> Result<(), PrintError> {
        if self.fill(room)? { Ok(()) } else { Err(PrintError::ENDS) }
    }

    /// The same where the document may end: `false` if there is nothing more.
    fn fill(&mut self, room: &mut [u8]) -> Result<bool, PrintError> {
        const FETCH_BYTES: usize = 32 * 1024;
        let mut done = 0;
        while done < room.len() {
            if self.used == self.fetched.len() {
                self.fetched.resize(FETCH_BYTES, 0);
                self.used = 0;
                let count = self.source.read(&mut self.fetched);
                self.fetched.truncate(count.unwrap_or(0));
                if count? == 0 {
                    return if done == 0 { Ok(false) } else { Err(PrintError::ENDS) };
                }
            }
            let rest = &self.fetched[self.used..];
            let count = rest.len().min(room.len() - done);
            room[done..done + count].copy_from_slice(&rest[..count]);
            self.used += count;
            done += count;
        }
        Ok(true)
    }
}

fn number(head: &[u8; HEAD_BYTES], at: usize) -> u32 {
    u32::from_be_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]])
}

/// What the head of a page says about it, if it is one of those that are written here.
fn shape_of(head: &[u8; HEAD_BYTES]) -> Result<Shape, PrintError> {
    let number = |at| number(head, at);
    if !head.starts_with(MARK) {
        return Err(PrintError::CONTRADICTS);
    }
    let colours = [Colours::Grey, Colours::Rgb].into_iter().find(|&colours| space(colours) == number(field::COLOUR_SPACE));
    let colours = colours.ok_or(PrintError::NotSupported(t!("other colours")))?;
    let name = head[field::PAPER].split(|&byte| byte == 0).next().and_then(|name| core::str::from_utf8(name).ok());
    let paper = name.and_then(Paper::from_standard_name).ok_or(PrintError::NotSupported(t!("another size of paper")))?;
    let dpi = number(field::DPI_ACROSS);
    if !DPI.contains(&dpi) {
        return Err(PrintError::CONTRADICTS);
    }

    let shape = Shape::new(paper, dpi, colours);
    let bytes = colours.bytes() as u32;
    let fields = [
        (field::DPI_DOWN, dpi),
        (field::WIDTH, shape.width),
        (field::HEIGHT, shape.height),
        (field::BITS_PER_COLOUR, 8),
        (field::BITS_PER_DOT, 8 * bytes),
        (field::LINE_BYTES, shape.width * bytes),
        (field::COLOUR_ORDER, 0),
        (field::COLOURS, bytes),
    ];
    if fields.into_iter().all(|(at, wanted)| number(at) == wanted) { Ok(shape) } else { Err(PrintError::CONTRADICTS) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Stop;

    fn shape(width: u32, height: u32, colours: Colours) -> Shape {
        Shape { width, height, dpi: 300, colours, paper: Paper::A4 }
    }

    /// The lines of a page as they are in a document.
    fn packed(shape: Shape, page: &[u8]) -> Vec<u8> {
        let (mut lines, mut out) = (Lines::new(&shape), Vec::new());
        lines.add(page, &mut out);
        lines.finish(&mut out);
        out
    }

    /// The way back, for pages of any size, which stand in no document.
    fn unpacked(shape: Shape, packed: &[u8]) -> Result<Vec<u8>, PrintError> {
        let document = [&SYNC[..], packed].concat();
        let mut reader = Reader::new(&document[..])?;
        (reader.shape, reader.left, reader.line) = (Some(shape), shape.height, vec![0; shape.line_bytes()]);
        let mut page = Vec::new();
        while let Some(line) = reader.line()? {
            page.extend(line);
        }
        assert_eq!(reader.fill(&mut [0]), Ok(false), "more than the page has");
        Ok(page)
    }

    fn document(pages: &[(Shape, Vec<u8>)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut writer = Pwg::new(&Document { title: "", pages: pages.len() as u32, both_sides: None }, &mut out);
        for (shape, page) in pages {
            writer.begin_page(shape, &mut out);
            writer.lines(page, &mut out);
            writer.end_page(&mut out);
        }
        writer.finish(&mut out);
        out
    }

    /// Reads all of a document, and says how many lines there were.
    fn read(document: &[u8]) -> Result<usize, PrintError> {
        let mut reader = Reader::new(document)?;
        let mut lines = 0;
        while let Some(shape) = reader.next_page()? {
            while let Some(line) = reader.line()? {
                assert_eq!(line.len(), shape.line_bytes());
                lines += 1;
            }
        }
        Ok(lines)
    }

    /// The two examples of the standard, 4.4.1 and 4.4.2. The first one is black and
    /// white there, eight dots in a byte, which is packed like grey.
    #[test]
    fn the_examples_of_the_standard() {
        let grey = [
            [0x8F, 0x78, 0xF7], [0x76, 0x77, 0x67], [0x77; 3], [0x77; 3], [0x77; 3], [0x77; 3], [0x8E, 0x38, 0xE3], [0xFF; 3],
        ];
        let wanted = [
            0x00, 0xFE, 0x8F, 0x78, 0xF7, 0x00, 0xFE, 0x76, 0x77, 0x67, 0x03, 0x02, 0x77, 0x00, 0xFE, 0x8E, 0x38, 0xE3, 0x00, 0x02,
            0xFF,
        ];
        assert_eq!(packed(shape(3, 8, Colours::Grey), grey.as_flattened()), wanted);

        let (w, y, b, g, r) = ([0xFF; 3], [0xFF, 0xFF, 0], [0, 0, 0xFF], [0, 0xFF, 0], [0xFF, 0, 0]);
        let page = [
            [w, y, y, y, w, w, w, w],
            [y, b, y, w, w, w, g, w],
            [y, y, w, w, w, g, g, g],
            [y, y, y, w, w, w, g, w],
            [w, y, y, y, w, w, w, w],
            [w; 8],
            [r; 8],
            [r; 8],
        ];
        let wanted: [&[u8]; 7] = [
            &[0, 0, 0xFF, 0xFF, 0xFF, 2, 0xFF, 0xFF, 0, 3, 0xFF, 0xFF, 0xFF],
            &[
                0, 0xFE, 0xFF, 0xFF, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0, 2, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0xFF, 0, 0xFF, 0xFF, 0xFF,
            ],
            &[0, 1, 0xFF, 0xFF, 0, 2, 0xFF, 0xFF, 0xFF, 2, 0, 0xFF, 0],
            &[0, 2, 0xFF, 0xFF, 0, 2, 0xFF, 0xFF, 0xFF, 0xFF, 0, 0xFF, 0, 0xFF, 0xFF, 0xFF],
            &[0, 0, 0xFF, 0xFF, 0xFF, 2, 0xFF, 0xFF, 0, 3, 0xFF, 0xFF, 0xFF],
            &[0, 7, 0xFF, 0xFF, 0xFF],
            &[1, 7, 0xFF, 0, 0],
        ];
        let wanted = wanted.concat();
        assert_eq!(wanted.len(), 87);
        assert_eq!(packed(shape(8, 8, Colours::Rgb), page.as_flattened().as_flattened()), wanted);
    }

    #[test]
    fn a_line_comes_again_256_times_at_the_most() {
        let page = shape(1, 600, Colours::Grey);
        assert_eq!(packed(page, &[7; 600]), [255, 0, 7, 255, 0, 7, 87, 0, 7]);
        assert_eq!(unpacked(page, &[255, 0, 7, 255, 0, 7, 87, 0, 7]), Ok(vec![7; 600]));
        // Lines that belong to more pages than there are.
        assert_eq!(unpacked(page, &[255, 0, 7, 255, 0, 7, 88, 0, 7]), Err(PrintError::CONTRADICTS));
    }

    /// Longer lines than one run can have, and dots that change at every place.
    #[test]
    fn a_line_of_any_length_comes_back() {
        for colours in [Colours::Grey, Colours::Rgb] {
            for width in (1..10).chain(125..135).chain(250..260) {
                let page = shape(width, 5, colours);
                let dots = |of: usize| (0..width as usize).flat_map(move |at| vec![(at / of) as u8; colours.bytes()]);
                let bytes: Vec<u8> = [1, 2, 3, 100, 1000].into_iter().flat_map(dots).collect();
                let packed = packed(page, &bytes);
                assert!(packed.len() <= bytes.len() + 5 * (1 + width.div_ceil(128) as usize));
                assert_eq!(unpacked(page, &packed), Ok(bytes));
            }
        }
    }

    /// Runs and lines of every length, one after the other as chance has it.
    #[test]
    fn any_page_comes_back() {
        let mut state = 0x1357_9BDFu32;
        let mut below = |most: u32| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (state >> 7) % most
        };
        for at in 0..2000 {
            let page = shape(1 + below(400), 1 + below(12), if at % 2 == 0 { Colours::Grey } else { Colours::Rgb });
            let (whole, colours, longest) = (page.line_bytes() * page.height as usize, 1 + below(5), 1 + below(300));
            let mut bytes: Vec<u8> = Vec::new();
            while bytes.len() < whole {
                if bytes.len() >= page.line_bytes() && below(4) == 0 {
                    bytes.extend_from_within(bytes.len() - page.line_bytes()..);
                }
                let dot: Vec<u8> = (0..page.colours.bytes()).map(|_| below(colours) as u8).collect();
                bytes.extend(dot.repeat(1 + below(longest) as usize));
            }
            bytes.truncate(whole);
            assert!(unpacked(page, &packed(page, &bytes)) == Ok(bytes), "{page:?}, page {at}");
        }
    }

    /// Two pages of the smallest size, white but for a little of everything at the top.
    fn sample() -> Vec<u8> {
        let page = |colours: Colours, top: &[&[u8]]| {
            let shape = Shape::new(Paper::A5, *DPI.start(), colours);
            let mut page = vec![0xFF; shape.line_bytes() * shape.height as usize];
            page.chunks_exact_mut(shape.line_bytes()).zip(top).for_each(|(line, dots)| line[..dots.len()].copy_from_slice(dots));
            (shape, page)
        };
        document(&[page(Colours::Grey, &[&[9, 9, 9, 1, 2, 3], &[9, 9, 9, 1, 2, 3], &[5; 200]]), page(Colours::Rgb, &[&[1, 2, 3, 4, 5, 6]])])
    }

    /// How many lines each of the two has.
    const LINES: usize = 620;

    #[test]
    fn a_page_can_be_left_in_the_middle() {
        let document = sample();
        let mut reader = Reader::new(&document[..]).unwrap();
        assert_eq!(reader.line(), Ok(None));
        assert_eq!(reader.next_page(), Ok(Some(Shape::new(Paper::A5, 75, Colours::Grey))));
        assert_eq!(reader.pages(), 2);
        assert_eq!(reader.line().unwrap().unwrap()[..7], [9, 9, 9, 1, 2, 3, 0xFF]);
        assert_eq!(reader.next_page().unwrap().unwrap().colours, Colours::Rgb);
        assert_eq!(reader.line().unwrap().unwrap()[..7], [1, 2, 3, 4, 5, 6, 0xFF]);
        assert_eq!((reader.next_page(), reader.line()), (Ok(None), Ok(None)));
    }

    #[test]
    fn a_document_that_was_cut_off_is_damaged() {
        let document = sample();
        assert_eq!(read(&document), Ok(2 * LINES));
        let second = document.windows(MARK.len()).rposition(|words| words == MARK).unwrap();
        for end in 0..document.len() {
            // Between two pages nothing says that there is another one.
            let wanted = if end == SYNC.len() { Ok(0) } else if end == second { Ok(LINES) } else { Err(PrintError::ENDS) };
            let wanted = if end == 0 { Err(PrintError::Damaged("it does not begin as such a document does")) } else { wanted };
            assert_eq!(read(&document[..end]), wanted, "{end}");
        }
    }

    #[test]
    fn a_head_that_contradicts_itself_is_refused() {
        let with = |at: usize, value: u32| {
            let mut document = sample();
            document[SYNC.len() + at..][..4].copy_from_slice(&value.to_be_bytes());
            read(&document)
        };
        let damaged = Err(PrintError::CONTRADICTS);
        for (at, value) in [
            (0, 0),
            (field::WIDTH, 0),
            (field::WIDTH, 436),
            (field::WIDTH, u32::MAX),
            (field::HEIGHT, 0),
            (field::HEIGHT, 1),
            (field::HEIGHT, LINES as u32 + 1),
            (field::HEIGHT, u32::MAX),
            (field::DPI_ACROSS, 0),
            (field::DPI_ACROSS, 150),
            (field::DPI_ACROSS, u32::MAX),
            (field::DPI_DOWN, 600),
            (field::LINE_BYTES, 0),
            (field::LINE_BYTES, u32::MAX),
            (field::BITS_PER_COLOUR, 16),
            (field::BITS_PER_DOT, 24),
            (field::COLOUR_ORDER, 1),
            (field::COLOURS, 3),
        ] {
            assert_eq!(with(at, value), damaged, "{value} at {at}");
        }
        assert_eq!(with(field::COLOUR_SPACE, 6), Err(PrintError::NotSupported("other colours")));
        assert_eq!(with(field::PAPER.start, 0), Err(PrintError::NotSupported("another size of paper")));
        // What does not matter here is no reason.
        assert_eq!((with(field::PAGES, 0), with(field::DUPLEX, 1)), (Ok(2 * LINES), Ok(2 * LINES)));
    }

    /// A page that is right in itself, but is not all of its paper, or finer or coarser than
    /// any printer has it.
    #[test]
    fn a_page_is_as_large_as_its_paper() {
        let first = |shape: Shape| Reader::new(&document(&[(shape, vec![])])[..]).unwrap().next_page();
        let (small, large) = (*DPI.start(), *DPI.end());
        for paper in Paper::ALL {
            for dpi in [small, 300, 360, 600, large] {
                let shape = Shape::new(paper, dpi, Colours::Rgb);
                assert_eq!(first(shape), Ok(Some(shape)));
                for other in [Shape { height: 1, ..shape }, Shape { width: 1, ..shape }, Shape { width: shape.height, height: shape.width, ..shape }] {
                    assert_eq!(first(other), Err(PrintError::CONTRADICTS));
                }
            }
            for dpi in [1, small - 1, large + 1] {
                assert_eq!(first(Shape::new(paper, dpi, Colours::Grey)), Err(PrintError::CONTRADICTS));
            }
        }
    }

    /// Whatever is wrong in it: an error or other dots, and nothing after an error.
    #[test]
    fn any_document_is_read_or_refused() {
        let document = sample();
        for at in 0..document.len() {
            for value in [0, 1, 2, 0x7F, 0x80, 0x81, 0xFE, 0xFF] {
                let mut changed = document.clone();
                changed[at] = value;
                let Ok(mut reader) = Reader::new(&changed[..]) else { continue };
                while let Ok(Some(_)) = reader.next_page() {
                    while let Ok(Some(_)) = reader.line() {}
                }
                assert!(reader.line.len() <= 61_200);
            }
        }
    }

    /// A page of the largest size there may be takes no more memory than one line.
    #[test]
    fn a_page_that_is_said_to_be_huge_takes_one_line() {
        let huge = Shape::new(Paper::Legal, *DPI.end(), Colours::Rgb);
        let mut document = document(&[(huge, vec![])]);
        document.extend([0xFF, 0x7F, 1, 2, 3]);
        let mut reader = Reader::new(&document[..]).unwrap();
        assert_eq!(reader.next_page(), Ok(Some(huge)));
        assert_eq!(reader.line.len(), 61_200);
        assert_eq!(reader.line(), Err(PrintError::ENDS));
        assert_eq!(reader.line(), Ok(None));
    }

    /// Bytes that come in small pieces, from a disk that fails after so many.
    struct Slow<'a>(&'a [u8], usize);

    impl Source for Slow<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> Result<usize, Stop> {
            self.1 = self.1.checked_sub(1).ok_or(Stop)?;
            self.0.read(&mut buffer[..7])
        }
    }

    #[test]
    fn who_cannot_go_on_is_heard() {
        let document = sample();
        let read = |patience| {
            let mut reader = Reader::new(Slow(&document, patience))?;
            while reader.next_page()?.is_some() {}
            Ok::<_, PrintError>(())
        };
        let needed = document.len().div_ceil(7) + 1;
        assert_eq!(read(needed), Ok(()));
        for patience in 0..needed {
            assert_eq!(read(patience), Err(PrintError::Stopped));
        }
    }
}
