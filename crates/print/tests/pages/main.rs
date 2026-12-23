//! Pages in every language, and what comes out of a printer that reads them.
//!
//! The printers are made of paper too: [`pcl`], [`ps`] and [`urf`] are small readers that
//! were written from the descriptions of the languages and know nothing of the
//! writers. That they are right, and not only right about what is written here, is
//! shown in [`programs`] with documents of other programs, as far as this computer has
//! any; and those read what is written here.

mod pcl;
mod programs;
mod ps;
mod urf;

use std::sync::Once;
use std::{env, fs};

use duffos_gfx::canvas::Rect;
use duffos_gfx::color::Color;
use duffos_gfx::font::{self, Weight};
use duffos_gfx::painter::Painter;
use duffos_print::page::{Back, Colours, DPI, Document, Page, Paper, Shape};
use duffos_print::raster::{Band, Dots, Fit};
use duffos_print::text::{CELL_H, Text};
use duffos_print::{Language, pdf, pwg};
use noto_sans_mono_bitmap::{FontWeight, RasterHeight, get_raster, get_raster_width};

/// A page and its dots.
struct Printed {
    shape: Shape,
    dots: Vec<u8>,
}

impl Printed {
    fn lines(&self) -> impl Iterator<Item = &[u8]> {
        self.dots.chunks_exact(self.shape.line_bytes())
    }

    /// The same page with other dots.
    fn fitted(&self, dpi: u32, colours: Colours) -> Printed {
        let shape = Shape::new(self.shape.paper, dpi, colours);
        let (mut fit, mut dots) = (Fit::new(self.shape, shape), Vec::new());
        self.lines().for_each(|line| fit.line(line, &mut dots));
        Printed { shape, dots }
    }
}

const TITLE: &str = "Città (2 \\ 3).txt";

/// The letters the system prints with, from a file as `xtask` writes it.
fn with_letters() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let ranges = [('\u{20}', '\u{7E}'), ('\u{A1}', '\u{AC}'), ('\u{AE}', '\u{FF}')];
        let width = get_raster_width(FontWeight::Regular, RasterHeight::Size32);
        let mut file = Vec::from(font::SIGNATURE);
        file.extend(font::VERSION.to_le_bytes());
        file.extend([width as u8, 32, 2, ranges.len() as u8, 0, 0, 0, 0, 0, 0]);
        for (first, last) in ranges {
            file.extend([(first as u32).to_le_bytes(), (last as u32).to_le_bytes()].as_flattened());
        }
        for weight in [FontWeight::Regular, FontWeight::Bold] {
            for ch in ranges.into_iter().flat_map(|(first, last)| first..=last) {
                get_raster(ch, weight, RasterHeight::Size32).unwrap().rows().for_each(|row| file.extend(row));
            }
        }
        assert!(font::give(32, Some(file)).is_some());
    });
}

/// Draws a page as a program does, in bands.
fn draw(paper: Paper, colours: Colours, draw: impl Fn(&mut Painter<'_, '_>, &Page)) -> Printed {
    with_letters();
    let page = Page::new(paper);
    let (mut band, mut dots) = (Band::new(&page), Vec::new());
    for (top, lines) in page.bands() {
        draw(&mut Painter::with_origin(&mut band.canvas(lines), 0, top), &page);
        band.lines(lines, colours, &mut dots);
    }
    Printed { shape: Shape::new(paper, DPI, colours), dots }
}

/// A page of text, with something of everything else.
fn letter(paper: Paper, colours: Colours) -> Printed {
    draw(paper, colours, |painter, page| {
        let inside = page.inside();
        let (_, top) = painter.origin();
        let title = Text { weight: Weight::Bold, color: Color::hex(0x1F4E9E) };
        title.draw(painter.canvas(), inside.x, inside.y - top, "Una pagina stampata da DuffOS");
        let (columns, rows) = Text::room(page);
        for row in 2..rows - 12 {
            let words = "Il perché è semplice: ogni pagina è un'immagine. The quick brown fox jumps over the lazy dog 0123456789 ";
            let line: String = words.chars().cycle().skip(row * 17).take(columns - row % 5).collect();
            Text::BLACK.draw(painter.canvas(), inside.x, inside.y + row as i32 * CELL_H - top, &line);
        }
        let below = Rect::new(inside.x, inside.bottom() - 10 * CELL_H, inside.w, 9 * CELL_H);
        for step in 0..16 {
            let shade = step as u32 * 17;
            for (row, color) in [shade * 0x010101, 0xFF0000 + shade * 0x0101, 0x00FF00 + shade * 0x010001, 0x0000FF + shade * 0x010100].into_iter().enumerate() {
                let part = Rect::new(below.x + step * below.w / 16, below.y + row as i32 * below.h / 5, below.w / 16, below.h / 5);
                painter.fill(part, Color::hex(color));
            }
        }
        painter.panel(Rect::new(below.x, below.bottom() - below.h / 6, below.w, below.h / 6), 40, Color::hex(0xFFF2CC), Color::hex(0xB07A00));
    })
}

/// Numbers that look as if they were random, always the same: nothing in them can be
/// made shorter.
fn noise(count: usize) -> Vec<u8> {
    let mut state = 0x9E37_79B9u32;
    (0..count)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (state >> 11) as u8
        })
        .collect()
}

/// Pages of every sort, and what they are.
fn all_sorts(paper: Paper, colours: Colours) -> Vec<(&'static str, Printed)> {
    let shape = Shape::new(paper, DPI, colours);
    let whole = shape.line_bytes() * shape.height as usize;
    // Runs of every length, and lines that come again and again.
    let mut runs = Vec::new();
    for line in 0..shape.height as usize {
        let of = line / 300;
        runs.extend((0..shape.line_bytes()).map(|at| ((at / colours.bytes() / (of + 1)) % 7 * 40) as u8));
    }
    vec![
        ("a letter", letter(paper, colours)),
        ("nothing", Printed { shape, dots: vec![255; whole] }),
        ("black", Printed { shape, dots: vec![0; whole] }),
        ("runs", Printed { shape, dots: runs }),
        ("noise", Printed { shape, dots: noise(whole) }),
    ]
}

/// Writes pages in a language, with so many lines at a time.
fn write(language: Language, pages: &[&Printed], both_sides: Option<Back>, at_a_time: usize) -> Vec<u8> {
    let document = Document { title: TITLE, pages: pages.len() as u32, both_sides };
    let mut out = Vec::new();
    let mut writer = language.writer(&document, &mut out);
    for page in pages {
        writer.begin_page(&page.shape, &mut out);
        for lines in page.dots.chunks(at_a_time * page.shape.line_bytes()) {
            writer.lines(lines, &mut out);
        }
        writer.end_page(&mut out);
    }
    writer.finish(&mut out);
    out
}

/// Every language is written with all lines at once, with a band, and line by line, and
/// it makes no difference.
fn written(language: Language, pages: &[&Printed], both_sides: Option<Back>) -> Vec<u8> {
    let band = write(language, pages, both_sides, 256);
    if language != Language::Pdf {
        assert!(write(language, pages, both_sides, 1) == band, "{language:?}, line by line");
        assert!(write(language, pages, both_sides, 100_000) == band, "{language:?}, all at once");
    }
    band
}

fn read_pwg(document: &[u8]) -> Vec<Printed> {
    let mut reader = pwg::Reader::new(document).unwrap();
    let mut pages = Vec::new();
    while let Some(shape) = reader.next_page().unwrap() {
        let mut dots = Vec::new();
        while let Some(line) = reader.line().unwrap() {
            dots.extend(line);
        }
        pages.push(Printed { shape, dots });
    }
    pages
}

const BOTH: [Colours; 2] = [Colours::Grey, Colours::Rgb];

#[test]
fn a_job_is_read_as_it_was_written() {
    for colours in BOTH {
        for paper in [Paper::A4, Paper::A5] {
            let pages = all_sorts(paper, colours);
            for (what, page) in &pages {
                let read = read_pwg(&written(Language::Pwg, &[page], None));
                assert_eq!(read.len(), 1);
                assert_eq!(read[0].shape, page.shape);
                assert!(read[0].dots == page.dots, "{what} {colours:?} {paper:?}");
            }
            let all: Vec<&Printed> = pages.iter().map(|(_, page)| page).collect();
            let read = read_pwg(&write(Language::Pwg, &all, None, 256));
            assert!(read.iter().map(|page| &page.dots).eq(all.iter().map(|page| &page.dots)));
        }
    }
}

#[test]
fn urf_has_the_page_that_was_written() {
    for colours in BOTH {
        for (what, page) in all_sorts(Paper::A5, colours) {
            for both_sides in [None, Some(Back::Same)] {
                let (count, pages) = urf::read(&written(Language::Urf, &[&page, &page], both_sides));
                assert_eq!((count, pages.len()), (2, 2));
                for read in pages {
                    let kind = if colours == Colours::Grey { (8, 0) } else { (24, 1) };
                    assert_eq!((read.bits, read.space), kind);
                    assert_eq!(read.sides, if both_sides.is_some() { 3 } else { 1 });
                    assert_eq!((read.width, read.height, read.dpi), (page.shape.width, page.shape.height, DPI));
                    assert!(read.dots == page.dots, "{what} {colours:?}");
                }
            }
        }
    }
}

#[test]
fn postscript_paints_the_page_that_was_written() {
    for colours in BOTH {
        for (what, page) in all_sorts(Paper::A5, colours) {
            for dpi in [DPI, 600] {
                let page = page.fitted(dpi, colours);
                if dpi != DPI && what != "a letter" {
                    continue;
                }
                let document = written(Language::PostScript, &[&page, &page], None);
                assert!(document.iter().all(|byte| matches!(byte, b'\n' | b' '..=b'~')));
                assert!(document.split(|&byte| byte == b'\n').all(|line| line.len() < 256));
                let sheets = ps::print(&document, colours == Colours::Grey);
                assert_eq!(sheets.len(), 2);
                for sheet in &sheets {
                    assert_eq!((sheet.size, sheet.both_sides), ((420.0, 595.0), false));
                    // One picture below the other, from the left edge and the top.
                    let dot = 72.0 / f64::from(dpi);
                    let (mut top, mut dots) = (0, Vec::<u8>::new());
                    for picture in &sheet.pictures {
                        assert_eq!(picture.width, page.shape.width as usize);
                        let place = [0.0, 595.0 - top as f64 * dot, picture.width as f64 * dot, 595.0 - (top + picture.height) as f64 * dot];
                        assert!(place.iter().zip(picture.place).all(|(wanted, is)| (wanted - is).abs() < 1e-6), "{place:?} {:?}", picture.place);
                        top += picture.height;
                        dots.extend(&picture.dots);
                    }
                    assert_eq!(top, page.shape.height as usize);
                    assert!(dots == page.dots, "{what} {colours:?}");
                }
            }
        }
    }
    let page = letter(Paper::Letter, Colours::Grey);
    let sheets = ps::print(&write(Language::PostScript, &[&page], Some(Back::Rotated), 256), false);
    assert_eq!((sheets[0].size, sheets[0].both_sides), ((612.0, 792.0), true));
}

#[test]
fn a_pdf_has_the_page_that_was_written() {
    for colours in BOTH {
        let pages = all_sorts(Paper::A5, colours);
        let all: Vec<&Printed> = pages.iter().map(|(_, page)| page).collect();
        for at_a_time in [1, 256, 10_000] {
            let read = pdf::pages(&write(Language::Pdf, &all, None, at_a_time)).unwrap();
            assert_eq!(read.len(), all.len());
            for (read, page) in read.iter().zip(&all) {
                assert_eq!((read.width, read.height), (page.shape.width as usize, page.shape.height as usize));
                assert_eq!((read.colours, read.page), (colours, (41953, 59528)));
                assert!(read.dots == page.dots);
            }
        }
    }
    // Many pages, and none.
    let small = Printed { shape: Shape { width: 3, height: 2, dpi: 300, colours: Colours::Grey, paper: Paper::A4 }, dots: vec![1, 2, 3, 4, 5, 6] };
    for count in [0, 1, 9, 10, 11, 123] {
        let file = write(Language::Pdf, &vec![&small; count], None, 1);
        assert_eq!(pdf::pages(&file).unwrap().len(), count);
    }
}

/// The dots a printer with PCL has to print: those of the page that it can reach, black
/// or white.
fn black_dots(page: &Printed, side: usize) -> Vec<u8> {
    let page = page.fitted(page.shape.dpi, Colours::Grey);
    let width = page.shape.width as usize;
    let (mut dots, mut printed) = (Dots::new(width - 2 * side), Vec::new());
    for line in page.lines() {
        let mut bits = Vec::new();
        dots.line(&line[side..width - side], &mut bits);
        printed.extend(vec![0; side]);
        printed.extend((0..width - 2 * side).map(|dot| bits[dot / 8] >> (7 - dot % 8) & 1));
        printed.extend(vec![0; side]);
    }
    printed
}

#[test]
fn pcl_prints_the_page_that_was_written() {
    for (paper, number, side) in [(Paper::A5, 25, 71), (Paper::Letter, 2, 75), (Paper::A4, 26, 71), (Paper::Legal, 3, 75)] {
        let pages = if paper == Paper::A5 { all_sorts(paper, Colours::Rgb) } else { vec![("a letter", letter(paper, Colours::Grey))] };
        for (what, page) in pages {
            let (document, dots) = (written(Language::Pcl, &[&page, &page], None), black_dots(&page, side));
            // Set to another paper, and with the settings of somebody before.
            for default in [2, 3] {
                let before = b"\x1B&l1S\x1B*t75R\x1B*b3M";
                let sheets = pcl::print(&[&before[..], &document].concat(), default);
                assert_eq!(sheets.len(), 2);
                for sheet in sheets {
                    assert_eq!((sheet.paper, sheet.dpi, sheet.both_sides), (number, 300, false));
                    assert_eq!((sheet.width, sheet.height), (page.shape.width as usize, page.shape.height as usize));
                    assert!(sheet.dots == dots, "{what} on {paper:?}");
                }
            }
        }
    }
}

#[test]
fn pcl_with_finer_dots_and_on_both_sides() {
    let page = letter(Paper::A4, Colours::Rgb).fitted(600, Colours::Grey);
    let sheets = pcl::print(&write(Language::Pcl, &[&page], Some(Back::Same), 256), 26);
    assert_eq!((sheets[0].paper, sheets[0].dpi, sheets[0].both_sides), (26, 600, true));
    // Two lines fewer than twice as many: 3508 at 300 is rounded up.
    let expected = black_dots(&page, 142);
    let (ours, printed) = (page.shape.width as usize, sheets[0].width);
    assert!(expected.chunks_exact(ours).zip(sheets[0].dots.chunks_exact(printed)).all(|(ours, printed)| printed.starts_with(&ours[..ours.len().min(printed.len())])));
}

/// What a page looks like on paper, black dots or not, is what was drawn: parts of it are
/// as dark.
#[test]
fn black_dots_look_like_the_page() {
    const PART: usize = 40;
    let page = letter(Paper::A4, Colours::Grey);
    let width = page.shape.width as usize;
    let printed = black_dots(&page, 71);
    let dark = |dots: &[u8], left: usize, top: usize, value: fn(u8) -> i64| -> i64 {
        (top..top + PART).flat_map(|line| &dots[line * width + left..][..PART]).map(|&dot| value(dot)).sum::<i64>() / (PART * PART) as i64
    };
    for top in (0..page.shape.height as usize - PART).step_by(PART) {
        for left in (80..width - 80 - PART).step_by(PART) {
            let (drawn, printed) = (dark(&page.dots, left, top, |dot| 255 - i64::from(dot)), dark(&printed, left, top, |dot| 255 * i64::from(dot)));
            assert!((drawn - printed).abs() <= 6, "{drawn} {printed} at {left}, {top}");
        }
    }
}

/// The back of a sheet: the head of a page says which way it goes.
#[test]
fn the_back_of_a_sheet_says_how_it_lies() {
    let shape = Shape { width: 2, height: 1, dpi: 300, colours: Colours::Grey, paper: Paper::A4 };
    let page = Printed { shape, dots: vec![1, 2] };
    let directions = |both_sides| {
        let document = write(Language::Pwg, &[&page; 3], both_sides, 1);
        // The head of 1796 bytes, one line of 1 and 3.
        let number = |page: &[u8; 1800], at: usize| i32::from_be_bytes(page[at..at + 4].try_into().unwrap());
        document[4..].as_chunks().0.iter().map(|page| [272, 456, 460].map(|at| number(page, at))).collect::<Vec<_>>()
    };
    assert_eq!(directions(None), [[0, 1, 1]; 3]);
    assert_eq!(directions(Some(Back::Same)), [[1, 1, 1]; 3]);
    assert_eq!(directions(Some(Back::Flipped)), [[1, 1, 1], [1, 1, -1], [1, 1, 1]]);
    assert_eq!(directions(Some(Back::Rotated)), [[1, 1, 1], [1, -1, -1], [1, 1, 1]]);
}

/// The documents in `samples/` are what was written when it was looked at. Whoever changes
/// a writer looks at them again, and has them written with
/// `KEEP=1 cargo test -p duffos-print kept`.
#[test]
fn documents_are_as_they_were_kept() {
    let hello = draw(Paper::A5, Colours::Rgb, |painter, page| {
        let (_, top) = painter.origin();
        Text { weight: Weight::Bold, color: Color::hex(0xC00000) }.draw(painter.canvas(), page.margin, page.margin - top, "Ciò!");
        painter.stroke(Rect::new(page.margin, page.margin + 60, 96, 20), 8, Color::hex(0));
    });
    // The corner with the text in it: PostScript writes the white paper too.
    let width = 360;
    let corner: Vec<u8> = hello.lines().skip(230).take(100).flat_map(|line| &line[..3 * width]).copied().collect();
    let corner = Printed { shape: Shape { width: width as u32, height: 100, ..hello.shape }, dots: corner };
    for (name, document) in
        [("hello.pcl", write(Language::Pcl, &[&hello], None, 256)), ("hello.ps", write(Language::PostScript, &[&corner], None, 256))]
    {
        let path = format!("{}/tests/samples/{name}", env!("CARGO_MANIFEST_DIR"));
        if env::var_os("KEEP").is_some() {
            fs::write(&path, &document).unwrap();
        }
        assert!(fs::read(&path).unwrap() == document, "{name}");
    }
}
