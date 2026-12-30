//! The font: one face of fixed width, in two weights, regular for text and
//! bold for titles and headings. Every character occupies one cell, which
//! is half as wide as it is high, so text layout is plain grid arithmetic.
//!
//! A character is found in the first of these places that has it:
//!
//! * The glyphs that are built in: ASCII and the letters and signs of
//!   Western Europe (Latin-1), 16 pixels high. They come from the
//!   `noto-sans-mono-bitmap` crate as 8-bit coverage values.
//! * The drawings in [`crate::extra`], for what the font lacks: the euro
//!   sign, dashes, quotation marks and a few more.
//! * A **font file**, one for each height, with all the font has, which is
//!   the letters of Central Europe, Turkish and the Baltic languages
//!   besides (Latin Extended-A). It is asked for when a character is drawn
//!   that needs it ([`on_missing`]), and handed over with [`give`]: a text
//!   that has no such character never costs reading it.
//!
//! What is in none of them is drawn as `?`. At a height whose file is not
//! at hand, a character is that of 16 pixels, enlarged.
//!
//! A letter and an accent that is a character of its own, as in the names of
//! files from a Mac, are one sign and stand in one cell: that of the letter
//! with the accent. Whoever draws text goes through its [`signs()`].

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use noto_sans_mono_bitmap::{FontWeight, RasterHeight, RasterizedChar, get_raster, get_raster_width};

pub use duffos_text::signs;

use crate::color::Color;
use crate::extra;
use crate::once::InitCell;

const HEIGHT: RasterHeight = RasterHeight::Size16;

/// Width of a rasterized glyph in pixels.
pub const GLYPH_W: usize = get_raster_width(FontWeight::Regular, HEIGHT);
/// Width of a character cell: the glyph plus one pixel of spacing.
pub const CELL_W: usize = GLYPH_W + 1;
/// Height of a character cell in pixels.
pub const CELL_H: usize = HEIGHT.val();

/// The heights the font comes in, in pixels: 100, 125, 150 and 200 percent
/// of the one that is built in, exactly.
pub const HEIGHTS: [usize; 4] = [CELL_H, 20, 24, 32];

// Both weights share one grid, and a cell is half as wide as it is high.
const _: () = assert!(get_raster_width(FontWeight::Bold, HEIGHT) == GLYPH_W);
const _: () = assert!(CELL_W * 2 == CELL_H);

/// How heavy the strokes of the text are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Bold,
}

/// Coverage bitmap of one character cell, row-major, `CELL_W * CELL_H` bytes.
pub type CellBitmap = [u8; CELL_W * CELL_H];

/// Rasterizes `ch` into a cell bitmap, in the regular weight.
///
/// Characters that are nowhere to be found are drawn as `?`.
pub fn rasterize(ch: char) -> CellBitmap {
    rasterize_weight(ch, Weight::Regular)
}

/// Rasterizes `ch` into a cell bitmap in the given weight; see [`rasterize`].
pub fn rasterize_weight(ch: char, weight: Weight) -> CellBitmap {
    let mut cell = [0u8; CELL_W * CELL_H];
    rasterize_at(ch, weight, CELL_H, &mut cell);
    cell
}

/// Rasterizes `ch` for a cell of `height` rows, which is one of
/// [`HEIGHTS`], and `height / 2` columns: `cell` has a byte for each pixel.
pub fn rasterize_at(ch: char, weight: Weight, height: usize, cell: &mut [u8]) {
    if !rasterize_found(ch, weight, height, cell) {
        draw('?', weight, height, cell);
    }
}

/// Rasterizes `ch` into a cell bitmap as [`rasterize_weight`] does, if there is a picture of it.
/// `false` if not: one may come with a font file.
pub(crate) fn rasterize_known(ch: char, weight: Weight, cell: &mut CellBitmap) -> bool {
    rasterize_found(ch, weight, CELL_H, cell)
}

fn rasterize_found(ch: char, weight: Weight, height: usize, cell: &mut [u8]) -> bool {
    // The two characters of Latin-1 that the font leaves out look like
    // others: they only say where a line may be broken, and where not. A
    // control character has no picture in any font, so no file is asked for
    // one.
    let ch = match ch {
        '\u{A0}' => ' ',
        '\u{AD}' => '-',
        other if other.is_control() => '?',
        other => other,
    };
    cell.fill(0);
    draw(ch, weight, height, cell)
}

/// Draws `ch` into an empty cell, from the first place that has it. `false`
/// if none has.
fn draw(ch: char, weight: Weight, height: usize, cell: &mut [u8]) -> bool {
    if height == CELL_H
        && let Some(glyph) = built_in(ch, weight)
    {
        place(glyph.rows(), height, cell);
        return true;
    }
    if extra::draw(ch, weight, height, cell) {
        return true;
    }
    match face(height) {
        Some(face) => {
            let glyph = face.glyph(ch, weight);
            if let Some(glyph) = glyph {
                place(glyph.chunks_exact(face.width), height, cell);
            }
            glyph.is_some()
        }
        None if height == CELL_H => false,
        None => {
            let mut small = [0u8; CELL_W * CELL_H];
            let found = draw(ch, weight, CELL_H, &mut small);
            enlarge(&small, height, cell);
            found
        }
    }
}

fn built_in(ch: char, weight: Weight) -> Option<RasterizedChar> {
    let weight = match weight {
        Weight::Regular => FontWeight::Regular,
        Weight::Bold => FontWeight::Bold,
    };
    get_raster(ch, weight, HEIGHT)
}

/// Copies the rows of a glyph into a cell, at its left edge: the spacing is
/// what is left on the right.
fn place<'a>(rows: impl Iterator<Item = &'a [u8]>, height: usize, cell: &mut [u8]) {
    for (row, line) in rows.zip(cell.chunks_exact_mut(height / 2)) {
        for (coverage, pixel) in row.iter().zip(line) {
            *pixel = *coverage;
        }
    }
}

/// Draws a cell of the built-in height into one of `height` rows, which are
/// more: every pixel gets the mean of what it lies over.
fn enlarge(small: &CellBitmap, height: usize, cell: &mut [u8]) {
    // The parts of the small cell that the pixel `at` of a row or a column
    // lies over: two at most, each with its share of `CELL_H`.
    let under = |at: usize| {
        let first = at * CELL_H / height;
        let share = ((first + 1) * height - at * CELL_H).min(CELL_H);
        let rest = CELL_H - share;
        [(first, share), (first + usize::from(rest > 0), rest)]
    };
    let width = height / 2;
    for (pixel, coverage) in cell.iter_mut().enumerate() {
        let mut sum = 0;
        for (y, down) in under(pixel / width) {
            for (x, across) in under(pixel % width) {
                sum += small[y * CELL_W + x] as usize * down * across;
            }
        }
        *coverage = (sum / (CELL_H * CELL_H)) as u8;
    }
}

/// Width in pixels of `text` when it is drawn: one cell per sign.
pub fn text_width(text: &str) -> i32 {
    duffos_text::width(text) as i32 * CELL_W as i32
}

// --- Font files ------------------------------------------------------------------

/// The folder of the font files.
pub const FOLDER: &str = "/System/Fonts";
/// No font file is larger. The largest there is, that of 32 pixels, has
/// 279 KiB.
pub const MAX_FILE_BYTES: usize = 1 << 20;

/// What a font file begins with.
pub const SIGNATURE: [u8; 4] = *b"DFNT";
/// The version of the layout that [`Face::parse`] reads.
pub const VERSION: u16 = 1;
/// Length of what stands before the ranges.
pub const HEADER_BYTES: usize = 16;
/// Length of a range: its first and its last character.
pub const RANGE_BYTES: usize = 8;

/// The path of the font file for a height.
pub fn file_of(height: usize) -> String {
    format!("{FOLDER}/noto-sans-mono-{height}.font")
}

/// What is in a font file: the font at one height.
///
/// A font file begins with a header of [`HEADER_BYTES`]: the
/// [`SIGNATURE`], the [`VERSION`] (two bytes), one byte each for the width
/// of a glyph, the height, the number of weights and the number of ranges,
/// and six bytes that are 0. Then come the ranges, each with its first and
/// its last character (four bytes each), in ascending order. The rest are
/// the glyphs, for one weight after the other, regular first, in the order
/// of the characters: a byte of coverage for each pixel, row by row.
/// Numbers begin with their lowest byte.
#[derive(Debug)]
pub struct Face {
    width: usize,
    height: usize,
    weights: usize,
    /// The first and the last character of each range.
    ranges: Vec<(u32, u32)>,
    /// The file, and where in it the glyphs begin.
    file: Vec<u8>,
    glyphs: usize,
}

impl Face {
    /// Reads a font file. `None` if it is not one, or is not whole.
    pub fn parse(file: Vec<u8>) -> Option<Face> {
        let header = file.get(..HEADER_BYTES)?;
        if header[..4] != SIGNATURE || header[4..6] != VERSION.to_le_bytes() || header[10..] != [0; 6] {
            return None;
        }
        let [width, height, weights, count] = [6, 7, 8, 9].map(|at| header[at] as usize);
        // Wider glyphs would run into the next cell.
        if width == 0 || width > height / 2 || weights == 0 {
            return None;
        }
        let glyphs = HEADER_BYTES + count * RANGE_BYTES;
        let mut ranges = Vec::with_capacity(count);
        for &[a, b, c, d, e, f, g, h] in file.get(HEADER_BYTES..glyphs)?.as_chunks::<RANGE_BYTES>().0 {
            let (first, last) = (u32::from_le_bytes([a, b, c, d]), u32::from_le_bytes([e, f, g, h]));
            let after = ranges.last().is_none_or(|&(_, before)| first > before);
            if first > last || last > char::MAX as u32 || !after {
                return None;
            }
            ranges.push((first, last));
        }
        let face = Face {
            width,
            height,
            weights,
            ranges,
            file,
            glyphs,
        };
        let whole = glyphs + weights * face.characters() * width * height;
        (face.file.len() == whole).then_some(face)
    }

    /// How many characters it has.
    pub fn characters(&self) -> usize {
        self.ranges.iter().map(|&(first, last)| (last - first + 1) as usize).sum()
    }

    /// How long its file is.
    pub fn bytes(&self) -> usize {
        self.file.len()
    }

    /// The coverage values of a character, `width` for each row. A face
    /// with one weight has the same glyphs for both.
    fn glyph(&self, ch: char, weight: Weight) -> Option<&[u8]> {
        let ch = ch as u32;
        let mut place = 0;
        for &(first, last) in &self.ranges {
            if (first..=last).contains(&ch) {
                place += (ch - first) as usize;
                let weight = (weight as usize).min(self.weights - 1);
                let length = self.width * self.height;
                let at = self.glyphs + (weight * self.characters() + place) * length;
                return self.file.get(at..at + length);
            }
            place += (last - first + 1) as usize;
        }
        None
    }
}

/// The font files that were handed over, one for each of [`HEIGHTS`]:
/// `None` where there is none to be had.
static FACES: [InitCell<Option<Face>>; HEIGHTS.len()] = [const { InitCell::new() }; HEIGHTS.len()];
/// Who is told that a font file is needed.
static ASK: InitCell<fn(usize)> = InitCell::new();

fn slot(height: usize) -> Option<&'static InitCell<Option<Face>>> {
    HEIGHTS.iter().position(|&known| known == height).map(|index| &FACES[index])
}

/// Says who is to be told, with the height, that a character is being drawn
/// that needs a font file. That one answers with [`give`]: at once, and the
/// character is drawn from the file; or later, and until then it is asked
/// again for every such character, which is drawn as `?`. The first that
/// is named here stays.
pub fn on_missing(ask: fn(height: usize)) {
    let _ = ASK.set(ask);
}

/// Whether the file of a height was handed over, or given up.
pub fn is_settled(height: usize) -> bool {
    slot(height).is_some_and(|slot| slot.get().is_some())
}

/// Hands over the font file of a height, or says with `None` that there is
/// none to be had. That is settled once. Answers what is in the file:
/// `None` if it is no font file, or one of another height.
pub fn give(height: usize, file: Option<Vec<u8>>) -> Option<&'static Face> {
    let slot = slot(height)?;
    let _ = slot.set(file.and_then(Face::parse).filter(|face| face.height == height));
    slot.get()?.as_ref()
}

/// The font file of a height, if it is at hand; it is asked for if it was
/// not yet.
fn face(height: usize) -> Option<&'static Face> {
    let slot = slot(height)?;
    if slot.get().is_none()
        && let Some(ask) = ASK.get()
    {
        ask(height);
    }
    slot.get()?.as_ref()
}

// --- Colours ---------------------------------------------------------------------

/// A foreground/background colour pair, pre-blended for every coverage value
/// so that drawing a glyph is one table lookup per pixel.
#[derive(Clone)]
pub struct TextStyle {
    table: [u32; 256],
}

impl TextStyle {
    /// Builds the lookup table for `fg` text on a `bg` background.
    pub fn new(fg: Color, bg: Color) -> Self {
        Self {
            table: core::array::from_fn(|coverage| bg.blend(fg, coverage as u8).to_native()),
        }
    }

    /// Native pixel value for a glyph coverage value.
    #[inline]
    pub fn pixel(&self, coverage: u8) -> u32 {
        self.table[coverage as usize]
    }

    /// Native pixel value of the background colour.
    pub fn background(&self) -> u32 {
        self.table[0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNKNOWN: char = 'Ω';

    fn at(ch: char, weight: Weight, height: usize) -> Vec<u8> {
        let mut cell = alloc::vec![0xAA; height / 2 * height];
        rasterize_at(ch, weight, height, &mut cell);
        cell
    }

    #[test]
    fn latin_1_is_built_in() {
        for weight in [Weight::Regular, Weight::Bold] {
            let unknown = rasterize_weight(UNKNOWN, weight);
            assert_eq!(unknown, rasterize_weight('?', weight));
            for ch in ('\u{21}'..='\u{7E}').chain('\u{A1}'..='\u{FF}').filter(|&ch| ch != '?') {
                assert_ne!(rasterize_weight(ch, weight), unknown, "{ch:?}");
            }
        }
        assert_eq!(rasterize('\u{A0}'), rasterize(' '));
        assert_eq!(rasterize('\u{AD}'), rasterize('-'));
        assert_ne!(rasterize('è'), rasterize('é'));
    }

    #[test]
    fn a_letter_and_its_accent_take_one_cell() {
        assert_eq!(text_width("Perche\u{301}"), 6 * CELL_W as i32);
        // What the font has no picture of stays two.
        assert_eq!(text_width("x\u{301}"), 2 * CELL_W as i32);
    }

    #[test]
    fn what_the_font_lacks_is_drawn() {
        let drawn = ['€', '–', '—', '‘', '’', '“', '”', '…', '•', '→'];
        for (height, weight) in HEIGHTS.into_iter().flat_map(|height| [(height, Weight::Regular), (height, Weight::Bold)]) {
            let cells = drawn.map(|ch| at(ch, weight, height));
            for (index, cell) in cells.iter().enumerate() {
                assert!(cell.iter().any(|&coverage| coverage > 0x80), "{} at {height}", drawn[index]);
                assert!(!cells[..index].contains(cell), "{} at {height}", drawn[index]);
                // Nothing touches what is above or below, and only the em
                // dash the character after it.
                let (width, rows) = (height / 2, cell.len() / (height / 2));
                assert!(cell[..2 * width].iter().chain(&cell[(rows - 2) * width..]).all(|&coverage| coverage == 0));
                if drawn[index] != '—' {
                    assert!(cell.chunks_exact(width).all(|row| row[width - 1] == 0), "{} at {height}", drawn[index]);
                }
            }
        }
    }

    #[test]
    fn the_dash_of_the_log_is_the_line_it_always_was() {
        let mut line = [0u8; CELL_W * CELL_H];
        line[CELL_H / 2 * CELL_W..][..CELL_W].fill(0xFF);
        for weight in [Weight::Regular, Weight::Bold] {
            assert_eq!(rasterize_weight('—', weight), line);
        }
    }

    #[test]
    fn a_cell_is_enlarged_exactly_to_twice_its_size() {
        let small = rasterize('g');
        let mut large = [0u8; 4 * CELL_W * CELL_H];
        enlarge(&small, 2 * CELL_H, &mut large);
        for (pixel, coverage) in large.iter().enumerate() {
            let (x, y) = (pixel % (2 * CELL_W), pixel / (2 * CELL_W));
            assert_eq!(*coverage, small[y / 2 * CELL_W + x / 2]);
        }
        let mut same = [0u8; CELL_W * CELL_H];
        enlarge(&small, CELL_H, &mut same);
        assert_eq!(same, small);
        // In between, what is full stays full and what is empty empty, and
        // no edge of the cell is lost.
        for height in [20, 24] {
            let mut cell = alloc::vec![0u8; height / 2 * height];
            enlarge(&[0xFF; CELL_W * CELL_H], height, &mut cell);
            assert!(cell.iter().all(|&coverage| coverage == 0xFF));
        }
    }

    /// A font file of 20 pixels with two weights and the characters `a` to
    /// `c` and `Ω`; the glyphs are filled with 1 to 8, in the order in
    /// which they stand there.
    fn small_file() -> Vec<u8> {
        let mut file = Vec::from(*b"DFNT\x01\x00\x09\x14\x02\x02\0\0\0\0\0\0");
        for range in [['a', 'c'], ['Ω', 'Ω']] {
            for ch in range {
                file.extend((ch as u32).to_le_bytes());
            }
        }
        for glyph in 1..=8 {
            file.extend([glyph; 9 * 20]);
        }
        file
    }

    #[test]
    fn a_font_file_gives_its_glyphs() {
        let face = Face::parse(small_file()).unwrap();
        assert_eq!(face.characters(), 4);
        let first = |ch, weight| face.glyph(ch, weight).map(|glyph| (glyph.len(), glyph[0]));
        assert_eq!(first('a', Weight::Regular), Some((180, 1)));
        assert_eq!(first('c', Weight::Regular), Some((180, 3)));
        assert_eq!(first('Ω', Weight::Regular), Some((180, 4)));
        assert_eq!(first('a', Weight::Bold), Some((180, 5)));
        assert_eq!(first('Ω', Weight::Bold), Some((180, 8)));
        for ch in ['`', 'd', 'Ψ', char::MAX] {
            assert_eq!(first(ch, Weight::Regular), None);
        }
    }

    #[test]
    fn a_file_that_is_not_whole_or_not_right_is_refused() {
        let whole = small_file();
        for length in 0..whole.len() {
            assert!(Face::parse(whole[..length].to_vec()).is_none(), "{length}");
        }
        let mut longer = whole.clone();
        longer.push(0);
        assert!(Face::parse(longer).is_none());
        // One byte that is wrong: the signature, the version, a glyph too
        // wide for its cell or without a width, no height, no weight, one
        // range too many, what has to be 0; a range that is turned round,
        // and one that goes beyond the last character.
        let wrong = [
            (0, b'X'),
            (4, 2),
            (5, 1),
            (6, 11),
            (6, 0),
            (7, 0),
            (8, 0),
            (9, 3),
            (10, 1),
            (15, 1),
            (16, b'd'),
            (30, 0x20),
        ];
        for (at, value) in wrong {
            let mut file = whole.clone();
            file[at] = value;
            assert!(Face::parse(file).is_none(), "byte {at} = {value}");
        }
        // Two ranges with the same character.
        let mut file = whole.clone();
        for at in [24, 28] {
            file[at..at + 4].copy_from_slice(&('c' as u32).to_le_bytes());
        }
        assert!(Face::parse(file).is_none());
    }

    #[test]
    fn a_font_file_is_asked_for_and_used_from_then_on() {
        extern crate std;
        // Who is asked, and what was answered, holds for the whole program,
        // so this is the only test that gives files. The others draw at the
        // same time: only what this one asks for is counted.
        std::thread_local! {
            static ASKED: core::cell::RefCell<Vec<usize>> = const { core::cell::RefCell::new(Vec::new()) };
        }
        let asked = || ASKED.with_borrow_mut(core::mem::take);
        on_missing(|height| ASKED.with_borrow_mut(|asked| asked.push(height)));
        // Nothing that is built in or drawn needs a file, and neither does
        // what no font has a picture for.
        for ch in ['a', 'è', '—', '€', '\u{A0}', '\u{AD}'] {
            rasterize(ch);
        }
        for ch in ['\0', '\t', '\u{1B}', '\u{7F}', '\u{85}'] {
            assert_eq!(rasterize(ch), rasterize('?'));
        }
        assert!(asked().is_empty());

        // Without an answer the character is one of 16 pixels, enlarged,
        // and is asked for again.
        let mut enlarged = [0u8; 10 * 20];
        enlarge(&rasterize('a'), 20, &mut enlarged);
        assert_eq!(at('a', Weight::Regular, 20), enlarged);
        assert_eq!(at('a', Weight::Regular, 20), enlarged);
        assert_eq!(asked(), [20, 20]);
        assert!(!is_settled(20));

        // A file of another height is not one for this height.
        assert!(give(24, Some(small_file())).is_none());
        assert!(is_settled(24));
        assert!(give(20, Some(small_file())).is_some());
        let from_file = at('b', Weight::Bold, 20);
        assert!(from_file.as_chunks::<10>().0.iter().all(|row| row[..9] == [6; 9] && row[9] == 0));
        // What the file does not have is a question mark; it has none.
        assert!(at('z', Weight::Regular, 20).iter().all(|&coverage| coverage == 0));
        assert!(asked().is_empty());
        // No height of the font.
        assert!(give(17, Some(small_file())).is_none());
        assert!(!is_settled(17));
    }
}
