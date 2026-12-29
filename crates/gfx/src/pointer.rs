//! The pointer of the mouse: its shapes, and the picture below it.
//!
//! The pointer lies on the copy of the screen like everything else, but it moves more often
//! than anything else, and what is below it does not change for that. So that picture is
//! kept when the pointer is laid down ([`Laid::lay`]) and is put back when it moves on
//! ([`Laid::lift`]), and nothing has to be painted.

use duffos_kcore::places::Edges;
use duffos_kcore::rect::Rect;

use crate::canvas::Canvas;
use crate::color::Color;

/// The shapes. `X` is outline, `.` is fill.
const ARROW: [&[u8]; 19] = [
    b"X           ",
    b"XX          ",
    b"X.X         ",
    b"X..X        ",
    b"X...X       ",
    b"X....X      ",
    b"X.....X     ",
    b"X......X    ",
    b"X.......X   ",
    b"X........X  ",
    b"X.........X ",
    b"X......XXXXX",
    b"X...X..X    ",
    b"X..X X..X   ",
    b"X.X  X..X   ",
    b"XX    X..X  ",
    b"X     X..X  ",
    b"       XX   ",
    b"            ",
];
const TEXT_BAR: [&[u8]; 18] = [
    b"XXXX XXXX",
    b"X...X...X",
    b"XXX...XXX",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"XXX...XXX",
    b"X...X...X",
    b"XXXX XXXX",
];
const SIDEWAYS: [&[u8]; 9] = [
    b"    XX       XX    ",
    b"   X.X       X.X   ",
    b"  X..X       X..X  ",
    b" X...XXXXXXXXX...X ",
    b"X.................X",
    b" X...XXXXXXXXX...X ",
    b"  X..X       X..X  ",
    b"   X.X       X.X   ",
    b"    XX       XX    ",
];
const SLANTED: [&[u8]; 13] = [
    b"XXXXXXX      ",
    b"X.....X      ",
    b"X....X       ",
    b"X.....X      ",
    b"X..X...X     ",
    b"X.X X...X XXX",
    b"XX   X...X..X",
    b"XXX X X...X.X",
    b"     X...X..X",
    b"      X.....X",
    b"       X....X",
    b"      X.....X",
    b"      XXXXXXX",
];
const NOTHING: [&[u8]; 1] = [b""];
const LIGHT: Color = Color::hex(0xFFFFFF);
const DARK: Color = Color::hex(0x1B2733);

/// Which shape the pointer has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointer {
    Arrow,
    Text,
    /// For the left and right edges of a window.
    Sideways,
    /// For the top and bottom edges.
    Upright,
    /// For the top-left and bottom-right corners.
    Slanted,
    /// For the other two.
    SlantedBack,
    /// There is one, and nobody sees it.
    Hidden,
}

/// How a bitmap becomes a shape.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Turn {
    None,
    /// Rows become columns.
    Across,
    /// Left and right are the other way round.
    Mirrored,
}

impl Pointer {
    pub const ALL: [Pointer; 7] = [
        Pointer::Arrow,
        Pointer::Text,
        Pointer::Sideways,
        Pointer::Upright,
        Pointer::Slanted,
        Pointer::SlantedBack,
        Pointer::Hidden,
    ];

    /// The one for changing the size of a window at these edges.
    pub fn for_edges(edges: Edges) -> Self {
        match (edges.left || edges.right, edges.top || edges.bottom) {
            (true, true) if edges.left == edges.top => Pointer::Slanted,
            (true, true) => Pointer::SlantedBack,
            (true, false) => Pointer::Sideways,
            (false, true) => Pointer::Upright,
            (false, false) => Pointer::Arrow,
        }
    }

    /// The bitmap, how it is turned, and where in what comes of that the pointer's position is: the
    /// tip of the arrow, and the middle of the others.
    fn drawing(self) -> (&'static [&'static [u8]], Turn, (i32, i32)) {
        match self {
            Pointer::Arrow => (&ARROW, Turn::None, (0, 0)),
            Pointer::Text => (&TEXT_BAR, Turn::None, (4, 9)),
            Pointer::Sideways => (&SIDEWAYS, Turn::None, (9, 4)),
            Pointer::Upright => (&SIDEWAYS, Turn::Across, (4, 9)),
            Pointer::Slanted => (&SLANTED, Turn::None, (6, 6)),
            Pointer::SlantedBack => (&SLANTED, Turn::Mirrored, (6, 6)),
            Pointer::Hidden => (&NOTHING, Turn::None, (0, 0)),
        }
    }

    /// What it takes of the screen when its position is `(x, y)`.
    pub fn area(self, (x, y): (i32, i32)) -> Rect {
        let (rows, turn, (left, top)) = self.drawing();
        let (width, height) = (rows[0].len() as i32, rows.len() as i32);
        let (width, height) = if turn == Turn::Across { (height, width) } else { (width, height) };
        Rect::new(x - left, y - top, width, height)
    }

    /// Draws it with its position at `(x, y)`.
    pub fn draw(self, canvas: &mut Canvas<'_>, at: (i32, i32)) {
        let (rows, turn, _) = self.drawing();
        let area = self.area(at);
        // The arrow is drawn the other way round: dark outline.
        let (outline, fill) = if self == Pointer::Arrow { (DARK, LIGHT) } else { (LIGHT, DARK) };
        let (outline, fill) = (outline.to_native(), fill.to_native());
        for (row, dots) in rows.iter().enumerate() {
            for (column, dot) in dots.iter().enumerate() {
                let color = match dot {
                    b'X' => outline,
                    b'.' => fill,
                    _ => continue,
                };
                let (row, column) = (row as i32, column as i32);
                let (x, y) = match turn {
                    Turn::None => (column, row),
                    Turn::Across => (row, column),
                    Turn::Mirrored => (area.w - 1 - column, row),
                };
                canvas.put_pixel(area.x + x, area.y + y, color);
            }
        }
    }
}

/// No shape has more pixels than this, with those around it that it leaves free.
const MOST_PIXELS: usize = 12 * 19;

/// The pointer as it lies on a picture, with what is below it.
pub struct Laid {
    shape: Pointer,
    at: (i32, i32),
    /// The part of the picture that was kept, row by row in `below`.
    area: Rect,
    below: [u32; MOST_PIXELS],
}

impl Laid {
    /// Lays the pointer on a picture, and keeps what is there.
    pub fn lay(canvas: &mut Canvas<'_>, shape: Pointer, at: (i32, i32)) -> Self {
        let area = shape.area(at).intersect(&canvas.bounds());
        let mut below = [0; MOST_PIXELS];
        if !area.is_empty() {
            let (width, height) = (area.w as usize, area.h as usize);
            Canvas::from_slice(&mut below, width, height, width).copy_from(canvas, area, 0, 0);
        }
        shape.draw(canvas, at);
        Self { shape, at, area, below }
    }

    /// Takes the pointer away again: the picture is as it was before.
    pub fn lift(&self, canvas: &mut Canvas<'_>) {
        canvas.draw_image(self.area.x, self.area.y, &self.below[..self.area.pixels() as usize], self.area.w as usize);
    }

    /// Forgets what is below it.
    pub(crate) fn wipe(&mut self) {
        self.below = [0; MOST_PIXELS];
    }

    /// The part of the picture it lies on.
    pub fn area(&self) -> Rect {
        self.area
    }

    /// Whether it is this shape, in this place.
    pub fn is(&self, shape: Pointer, at: (i32, i32)) -> bool {
        (self.shape, self.at) == (shape, at)
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;

    const SIZE: (i32, i32) = (60, 40);

    fn picture() -> Vec<u32> {
        (0..SIZE.0 * SIZE.1).map(|number| 0x0100_0000 + number as u32).collect()
    }

    fn canvas(pixels: &mut [u32]) -> Canvas<'_> {
        Canvas::from_slice(pixels, SIZE.0 as usize, SIZE.1 as usize, SIZE.0 as usize)
    }

    #[test]
    fn it_leaves_no_trace_wherever_it_was() {
        let before = picture();
        for shape in Pointer::ALL {
            assert!(shape.area((0, 0)).pixels() <= MOST_PIXELS as u64);
            for y in -1..=SIZE.1 {
                for x in -1..=SIZE.0 {
                    let mut pixels = picture();
                    let laid = Laid::lay(&mut canvas(&mut pixels), shape, (x, y));
                    assert!(laid.is(shape, (x, y)) && !laid.is(shape, (x, y + 1)));
                    // It has drawn nothing outside of what it says it takes.
                    for (at, (now, was)) in pixels.iter().zip(&before).enumerate() {
                        let (x, y) = (at as i32 % SIZE.0, at as i32 / SIZE.0);
                        assert!(now == was || laid.area().contains(x, y), "{shape:?} at {x} {y}");
                    }
                    laid.lift(&mut canvas(&mut pixels));
                    assert!(pixels == before, "{shape:?} at {x} {y}");
                }
            }
        }
    }

    #[test]
    fn nothing_is_left_of_what_was_below_one_that_is_wiped() {
        let mut pixels = picture();
        let mut laid = Laid::lay(&mut canvas(&mut pixels), Pointer::Arrow, (30, 20));
        laid.wipe();
        laid.lift(&mut canvas(&mut pixels));
        let wiped = pixels.iter().enumerate().filter(|&(at, _)| laid.area().contains(at as i32 % SIZE.0, at as i32 / SIZE.0));
        assert_eq!(wiped.map(|(_, &pixel)| pixel).collect::<Vec<u32>>(), [0; MOST_PIXELS]);
    }

    #[test]
    fn its_position_is_on_it() {
        for shape in Pointer::ALL {
            let mut pixels = picture();
            let at = (30, 20);
            shape.draw(&mut canvas(&mut pixels), at);
            if shape == Pointer::Hidden {
                assert!(shape.area(at).is_empty() && pixels == picture());
                continue;
            }
            assert!(shape.area(at).contains(at.0, at.1));
            // The tip of the arrow, the bar of the others.
            assert_ne!(pixels[(at.1 * SIZE.0 + at.0) as usize], picture()[(at.1 * SIZE.0 + at.0) as usize], "{shape:?}");
        }
    }
}
