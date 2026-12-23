//! Sheets of paper, and what is drawn on them.

use duffos_gfx::canvas::Rect;

/// The dots in an inch of what programs draw for paper.
pub const DPI: u32 = 300;

/// So many lines of a page are drawn at a time: a page of A4 would take 33 MiB
/// as a whole, and a band of it takes 2.4.
pub const BAND_LINES: i32 = 256;

/// The white edge around a page, in hundredths of a millimetre.
const MARGIN: u32 = 2000;

/// The kinds of paper there are to choose from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Paper {
    #[default]
    A4,
    A5,
    Letter,
    Legal,
}

impl Paper {
    pub const ALL: [Paper; 4] = [Paper::A4, Paper::A5, Paper::Letter, Paper::Legal];

    /// What people and the registry call it. It is the same in every language.
    pub fn name(self) -> &'static str {
        match self {
            Paper::A4 => "A4",
            Paper::A5 => "A5",
            Paper::Letter => "Letter",
            Paper::Legal => "Legal",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|paper| paper.name().eq_ignore_ascii_case(name))
    }

    /// What printers call it: its name in the standard for names of paper, PWG
    /// 5101.1, which IPP and PWG raster use.
    pub fn standard_name(self) -> &'static str {
        match self {
            Paper::A4 => "iso_a4_210x297mm",
            Paper::A5 => "iso_a5_148x210mm",
            Paper::Letter => "na_letter_8.5x11in",
            Paper::Legal => "na_legal_8.5x14in",
        }
    }

    pub fn from_standard_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|paper| paper.standard_name() == name)
    }

    /// Width and height in hundredths of a millimetre, as it lies in the printer:
    /// upright.
    pub fn size(self) -> (u32, u32) {
        match self {
            Paper::A4 => (21000, 29700),
            Paper::A5 => (14800, 21000),
            Paper::Letter => (21590, 27940),
            Paper::Legal => (21590, 35560),
        }
    }

    /// Width and height in steps of which an inch has `inch`, each to the nearest:
    /// the dots of a printer, or the 72 points of a typesetter.
    pub fn size_in(self, inch: u32) -> (u32, u32) {
        let (width, height) = self.size();
        (steps(width, inch), steps(height, inch))
    }
}

/// Hundredths of a millimetre in steps of which an inch has `inch`.
fn steps(hundredths: u32, inch: u32) -> u32 {
    (hundredths * inch + 1270) / 2540
}

/// A page as a program draws it, with [`DPI`] dots in an inch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page {
    pub width: i32,
    pub height: i32,
    /// So many dots should stay white at each edge: no printer reaches the very
    /// end of its paper, and nobody likes to read there.
    pub margin: i32,
    pub paper: Paper,
}

impl Page {
    pub fn new(paper: Paper) -> Self {
        let (width, height) = paper.size_in(DPI);
        Self { width: width as i32, height: height as i32, margin: steps(MARGIN, DPI) as i32, paper }
    }

    /// What is inside of the margins.
    pub fn inside(&self) -> Rect {
        Rect::new(self.margin, self.margin, self.width - 2 * self.margin, self.height - 2 * self.margin)
    }

    /// The bands the page is drawn in, from the top: where each begins, and how
    /// many lines it has.
    pub fn bands(&self) -> impl Iterator<Item = (i32, i32)> {
        let height = self.height;
        (0..height).step_by(BAND_LINES as usize).map(move |top| (top, BAND_LINES.min(height - top)))
    }
}

/// How a page is written down: how many dots it has, how close they are, and what
/// each of them can be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub width: u32,
    pub height: u32,
    /// The dots in an inch, across and down.
    pub dpi: u32,
    pub colours: Colours,
    pub paper: Paper,
}

impl Shape {
    /// A page of that paper from edge to edge.
    pub fn new(paper: Paper, dpi: u32, colours: Colours) -> Self {
        let (width, height) = paper.size_in(dpi);
        Self { width, height, dpi, colours, paper }
    }

    /// The bytes of a line.
    pub fn line_bytes(&self) -> usize {
        self.width as usize * self.colours.bytes()
    }
}

/// What a dot of a page can be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Colours {
    /// A byte: 0 is black, 255 is white.
    Grey,
    /// Three bytes: red, green, blue.
    Rgb,
}

impl Colours {
    /// The bytes of a dot.
    pub fn bytes(self) -> usize {
        match self {
            Colours::Grey => 1,
            Colours::Rgb => 3,
        }
    }
}

/// What a document is, whatever language it is written in.
#[derive(Clone, Copy, Debug)]
pub struct Document<'a> {
    pub title: &'a str,
    /// 0 if nobody knows yet. URF is the only language that cannot do without: there the
    /// number stands in front of the pages.
    pub pages: u32,
    /// Whether both sides of a sheet are printed on, which is turned like the page of
    /// a book then; and how the printer wants the pages for the back.
    pub both_sides: Option<Back>,
}

/// The way in which a printer wants a page for the back of a sheet, if it gets
/// nothing but dots. A page for the front begins at the top and at the left.
///
/// PostScript and PCL do not need it: there the printer turns the page itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Back {
    /// Like one for the front.
    #[default]
    Same,
    /// Beginning at the bottom.
    Flipped,
    /// Beginning at the bottom and at the right.
    Rotated,
}

impl Back {
    /// Puts the dots of a whole page in the order in which the printer wants them.
    pub fn arrange(self, shape: &Shape, page: &mut [u8]) {
        let bytes = shape.colours.bytes();
        if self == Back::Same {
            return;
        }
        // From the last dot to the first: that is both directions.
        page.reverse();
        page.chunks_exact_mut(bytes).for_each(<[u8]>::reverse);
        if self == Back::Flipped {
            for line in page.chunks_exact_mut(shape.line_bytes()) {
                line.reverse();
                line.chunks_exact_mut(bytes).for_each(<[u8]>::reverse);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn papers_have_the_sizes_printers_know() {
        let dots = Paper::ALL.map(|paper| paper.size_in(DPI));
        assert_eq!(dots, [(2480, 3508), (1748, 2480), (2550, 3300), (2550, 4200)]);
        assert_eq!(Paper::ALL.map(|paper| paper.size_in(72)), [(595, 842), (420, 595), (612, 792), (612, 1008)]);
        for paper in Paper::ALL {
            assert_eq!(Paper::from_name(paper.name()), Some(paper));
            assert_eq!(Paper::from_standard_name(paper.standard_name()), Some(paper));
        }
        assert_eq!((Paper::from_name("letter"), Paper::from_name("A3"), Paper::default()), (Some(Paper::Letter), None, Paper::A4));
    }

    #[test]
    fn a_page_is_drawn_from_its_top_to_its_bottom() {
        for paper in Paper::ALL {
            let page = Page::new(paper);
            assert_eq!(page.bands().map(|(_, lines)| lines).sum::<i32>(), page.height);
            assert!(page.bands().scan(0, |next, (top, lines)| Some((top, core::mem::replace(next, top + lines)))).all(|(top, next)| top == next));
            assert!(page.bands().all(|(_, lines)| (1..=BAND_LINES).contains(&lines)));
        }
        assert_eq!(Page::new(Paper::A4).inside(), Rect::new(236, 236, 2008, 3036));
    }

    #[test]
    fn the_back_of_a_sheet_begins_where_the_printer_wants() {
        let shape = Shape { width: 2, height: 2, dpi: 300, colours: Colours::Rgb, paper: Paper::A4 };
        let page = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
        let arranged = |back: Back| {
            let mut page = page;
            back.arrange(&shape, &mut page);
            page
        };
        assert_eq!(arranged(Back::Same), page);
        assert_eq!(arranged(Back::Flipped), [7, 8, 9, 10, 11, 12, 1, 2, 3, 4, 5, 6]);
        assert_eq!(arranged(Back::Rotated), [10, 11, 12, 7, 8, 9, 4, 5, 6, 1, 2, 3]);
    }
}
