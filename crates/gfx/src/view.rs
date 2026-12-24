//! How a picture lies in a part of a window: how large it is shown, which part of it is
//! seen, and which side of it is up.
//!
//! A [`View`] knows the size of the picture and that of its room, and does all the
//! numbers. [`View::draw`] makes the pixels that are seen, and no others: a photograph
//! that is shown sixteen times as large takes no more memory than its room.
//!
//! What is behind a picture shows where it has holes. For that its colours are
//! multiplied once with [`multiply`], and what [`View::draw`] has made is laid onto a
//! ground with [`lay`].

use alloc::vec;

use crate::canvas::Rect;
use crate::color::{self, Color, PixelLayout};
use crate::resize::{self, Part, Source};

/// So many percent of its size a picture is shown in, one step after the other.
const STEPS: [u32; 18] = [5, 10, 15, 20, 25, 33, 50, 67, 75, 100, 125, 150, 200, 300, 400, 600, 800, 1600];
/// From here on each pixel is shown as a square. Below that it is soft between them.
const SQUARES_FROM: u32 = 300;

/// The side of a square of the ground that shows where a picture has holes.
const GROUND_SQUARE: usize = 8;

/// How large a picture is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zoom {
    /// As large as there is room, and never larger than it is.
    Fit,
    /// In so many percent of its size.
    Percent(u32),
}

/// A picture in its room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    /// The size of the picture as it is in memory.
    picture: (u32, u32),
    /// Quarters of a turn to the right, less than four.
    turns: u8,
    room: (u32, u32),
    zoom: Zoom,
    /// Where the picture begins in the room. It begins outside of it if a part of it
    /// is not seen.
    left: i64,
    top: i64,
}

/// `value * times / over`, rounded, for numbers whose product needs more bits.
fn part_of(value: u64, times: u64, over: u64) -> u64 {
    let over = u128::from(over.max(1));
    u64::try_from((u128::from(value) * u128::from(times) + over / 2) / over).unwrap_or(u64::MAX)
}

/// A side of a picture in so many percent of its size: a pixel at least.
fn scaled(side: u32, percent: u32) -> u32 {
    u32::try_from(part_of(side.into(), percent.into(), 100)).unwrap_or(u32::MAX).max(1)
}

/// Where something of the length `shown` begins in its room, if it is to begin at
/// `from`: in the middle if there is room to spare, and otherwise so that none is
/// spared.
fn held(from: i64, shown: u32, room: u32) -> i64 {
    let spare = i64::from(room) - i64::from(shown);
    if spare >= 0 { spare / 2 } else { from.clamp(spare, 0) }
}

/// Which part of the room something is seen in that begins at `from`.
fn seen(from: i64, shown: u32, room: u32) -> (u32, u32) {
    let (begin, end) = (from.clamp(0, room.into()), (from + i64::from(shown)).clamp(0, room.into()));
    (begin as u32, (end - begin) as u32)
}

impl View {
    /// A picture of that size in a room of that size, as large as it fits.
    pub fn new(picture: (u32, u32), room: (u32, u32)) -> Self {
        let mut view = Self { picture, turns: 0, room, zoom: Zoom::Fit, left: 0, top: 0 };
        view.hold();
        view
    }

    /// The size of the picture, as it is turned.
    pub fn picture(&self) -> (u32, u32) {
        let (width, height) = self.picture;
        if self.turns.is_multiple_of(2) { (width, height) } else { (height, width) }
    }

    pub fn zoom(&self) -> Zoom {
        self.zoom
    }

    /// Quarters of a turn to the right, less than four.
    pub fn turns(&self) -> u8 {
        self.turns
    }

    /// The size it is shown in.
    pub fn shown(&self) -> (u32, u32) {
        self.size_at(self.zoom)
    }

    fn size_at(&self, zoom: Zoom) -> (u32, u32) {
        let (width, height) = self.picture();
        let (room_width, room_height) = self.room;
        match zoom {
            Zoom::Percent(percent) => (scaled(width, percent), scaled(height, percent)),
            Zoom::Fit if width <= room_width && height <= room_height => (width, height),
            // The side there is less room for says how large it is.
            Zoom::Fit => {
                let [width, height, across, down] = [width, height, room_width, room_height].map(u64::from);
                let fits = |value, times, over| (part_of(value, times, over) as u32).max(1);
                if width * down >= height * across {
                    (room_width.max(1), fits(height, across, width))
                } else {
                    (fits(width, down, height), room_height.max(1))
                }
            }
        }
    }

    /// The same in percent, rounded.
    pub fn percent(&self) -> u32 {
        if let Zoom::Percent(percent) = self.zoom {
            return percent;
        }
        let ((width, height), (across, down)) = (self.picture(), self.shown());
        let (side, shown) = if width >= height { (width, across) } else { (height, down) };
        (part_of(shown.into(), 100, side.into()) as u32).max(1)
    }

    /// Whether a part of the picture is not seen, so that it can be moved.
    pub fn is_cut(&self) -> bool {
        let (width, height) = self.shown();
        width > self.room.0 || height > self.room.1
    }

    /// Where in the room the picture is seen.
    pub fn visible(&self) -> Rect {
        let (width, height) = self.shown();
        let ((x, w), (y, h)) = (seen(self.left, width, self.room.0), seen(self.top, height, self.room.1));
        let number = |value| i32::try_from(value).unwrap_or(i32::MAX);
        Rect::new(number(x), number(y), number(w), number(h))
    }

    /// So much of it is not seen because it lies beyond the left and the upper edge of
    /// the room.
    pub fn hidden(&self) -> (u32, u32) {
        let beyond = |from: i64| u32::try_from(from.min(0).unsigned_abs()).unwrap_or(u32::MAX);
        (beyond(self.left), beyond(self.top))
    }

    fn hold(&mut self) {
        let (width, height) = self.shown();
        self.left = held(self.left, width, self.room.0);
        self.top = held(self.top, height, self.room.1);
    }

    /// The middle of the room.
    fn middle(&self) -> (i32, i32) {
        ((self.room.0 / 2) as i32, (self.room.1 / 2) as i32)
    }

    /// Changes something, so that the place of the picture that is at `from` is at `to`
    /// afterwards. If the picture is turned by that, so is the place.
    fn change(&mut self, from: (i32, i32), to: impl FnOnce(&Self) -> (i32, i32), change: impl FnOnce(&mut Self)) {
        let (before, turns) = (self.shown(), self.turns);
        let place = |at: i32, begin: i64, length: u32| (i64::from(at) - begin).clamp(0, length.into()) as u64;
        let (mut x, mut y) = (place(from.0, self.left, before.0), place(from.1, self.top, before.1));
        let (mut width, mut height) = before;
        change(self);
        for _ in 0..(self.turns + 4 - turns) % 4 {
            (x, y) = (u64::from(height) - y, x);
            (width, height) = (height, width);
        }
        let ((across, down), to) = (self.shown(), to(self));
        self.left = i64::from(to.0) - part_of(x, across.into(), width.into()) as i64;
        self.top = i64::from(to.1) - part_of(y, down.into(), height.into()) as i64;
        self.hold();
    }

    /// The room is of another size now. What is in the middle stays there.
    pub fn set_room(&mut self, room: (u32, u32)) {
        self.change(self.middle(), Self::middle, |view| view.room = room);
    }

    /// Shows it larger or smaller. The place of the picture that is at `at` in the room
    /// stays there; without one it is what is in the middle.
    pub fn set_zoom(&mut self, zoom: Zoom, at: Option<(i32, i32)>) {
        let at = at.unwrap_or_else(|| self.middle());
        self.change(at, |_| at, |view| view.zoom = zoom);
    }

    /// The next step at which it is larger, if there is one.
    pub fn larger(&self) -> Option<Zoom> {
        let shown = self.shown();
        STEPS.map(Zoom::Percent).into_iter().find(|&zoom| {
            let size = self.size_at(zoom);
            size.0.max(size.1) > shown.0.max(shown.1)
        })
    }

    /// The next step at which it is smaller, if there is one. A picture that needs less
    /// than the smallest step to fit goes from there to fitting.
    pub fn smaller(&self) -> Option<Zoom> {
        let shown = self.shown();
        let steps = STEPS.map(Zoom::Percent).into_iter().rev();
        steps.chain([Zoom::Fit]).find(|&zoom| {
            let size = self.size_at(zoom);
            size.0.max(size.1) < shown.0.max(shown.1)
        })
    }

    /// Turns it by a quarter to the right.
    pub fn turn(&mut self) {
        self.change(self.middle(), Self::middle, |view| view.turns = (view.turns + 1) % 4);
    }

    /// Moves it in its room, as far as there is something to come into sight.
    pub fn move_by(&mut self, right: i32, down: i32) {
        self.left += i64::from(right);
        self.top += i64::from(down);
        self.hold();
    }

    /// Makes the pixels of the part that is seen, [`View::visible`], one row below the
    /// other. `source` is the picture, not turned.
    pub fn draw(&self, source: Source<'_>, pixels: &mut [u32]) {
        let seen = self.visible();
        if seen.is_empty() {
            return;
        }
        let (width, height) = self.shown();
        let (across, down) = (seen.w as u32, seen.h as u32);
        // Where the part begins in the picture as it is shown.
        let (x, y) = ((i64::from(seen.x) - self.left) as u32, (i64::from(seen.y) - self.top) as u32);
        // The same part of the picture before it was turned.
        let (left, top) = match self.turns {
            0 => (x, y),
            1 => (y, width - x - across),
            2 => (width - x - across, height - y - down),
            _ => (height - y - down, x),
        };
        if self.turns == 0 {
            self.scale(source, (width, height), Part { pixels, width: across, left, top });
            return;
        }
        let ((full_width, full_height), wide) = if self.turns == 2 { ((width, height), across) } else { ((height, width), down) };
        let mut upright = vec![0; across as usize * down as usize];
        self.scale(source, (full_width, full_height), Part { pixels: &mut upright, width: wide, left, top });
        let (across, wide) = (across as usize, wide as usize);
        let last = upright.len() - 1;
        for (y, row) in pixels.chunks_exact_mut(across).take(down as usize).enumerate() {
            for (x, pixel) in row.iter_mut().enumerate() {
                *pixel = upright[match self.turns {
                    1 => (across - 1 - x) * wide + y,
                    2 => last - (y * across + x),
                    _ => x * wide + wide - 1 - y,
                }];
            }
        }
    }

    fn scale(&self, source: Source<'_>, (width, height): (u32, u32), part: Part<'_>) {
        let (from, to) = (self.picture(), self.shown());
        if to.0 < from.0 || to.1 < from.1 {
            resize::shrunk(source, width, height, part);
        } else if to == from || self.percent() >= SQUARES_FROM {
            resize::nearest(source, width, height, part);
        } else {
            resize::bilinear(source, width, height, part);
        }
    }
}

/// `value * times / 255`, rounded, for two bytes.
fn share(value: u32, times: u32) -> u32 {
    (value * times + 127) / 255
}

/// Multiplies the colours of a picture (0xAARRGGBB) by how much each pixel covers, so
/// that pixels can be mixed. Whoever mixes them otherwise sees the colours of pixels that
/// are not there.
pub fn multiply(pixels: &mut [u32]) {
    for pixel in pixels.iter_mut().filter(|pixel| **pixel < 0xFF00_0000) {
        let [cover, red, green, blue] = pixel.to_be_bytes().map(u32::from);
        *pixel = cover << 24 | share(red, cover) << 16 | share(green, cover) << 8 | share(blue, cover);
    }
}

/// Lays pixels whose colours are multiplied onto a ground of squares in two colours, and
/// makes pixels of the screen of them. `width` is the length of a row, and `at` is where
/// the first pixel is on the ground.
pub fn lay(pixels: &mut [u32], width: usize, at: (usize, usize), ground: [Color; 2]) {
    let layout = color::layout();
    let native = |pixel: u32| if layout == PixelLayout::BGR { pixel & 0x00FF_FFFF } else { layout.encode(Color::hex(pixel)) };
    let ground = ground.map(|color| {
        let (red, green, blue) = color.rgb();
        [red, green, blue].map(u32::from)
    });
    for (y, row) in pixels.chunks_mut(width.max(1)).enumerate() {
        for (x, pixel) in row.iter_mut().enumerate() {
            let [cover, red, green, blue] = pixel.to_be_bytes().map(u32::from);
            if cover < 0xFF {
                let square = ((at.0 + x) / GROUND_SQUARE + (at.1 + y) / GROUND_SQUARE) % 2;
                let [behind_red, behind_green, behind_blue] = ground[square].map(|behind| share(behind, 0xFF - cover));
                *pixel = (red + behind_red) << 16 | (green + behind_green) << 8 | (blue + behind_blue);
            }
            *pixel = native(*pixel);
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;

    fn numbered(width: u32, height: u32) -> Vec<u32> {
        (0..width * height).map(|index| index.wrapping_mul(0x9E37_79B1)).collect()
    }

    /// What is in the room, with zeros where the picture is not.
    fn room_of(view: &View, pixels: &[u32]) -> Vec<u32> {
        let seen = view.visible();
        let mut part = vec![0; (seen.w * seen.h) as usize];
        view.draw(Source::new(pixels, view.picture.0), &mut part);
        let mut room = vec![0; (view.room.0 * view.room.1) as usize];
        for (y, row) in part.chunks_exact(seen.w as usize).enumerate() {
            let from = (seen.y as usize + y) * view.room.0 as usize + seen.x as usize;
            room[from..][..row.len()].copy_from_slice(row);
        }
        room
    }

    /// Turns a whole picture to the right.
    fn turned(pixels: &[u32], width: u32) -> Vec<u32> {
        let (width, height) = (width as usize, pixels.len() / width as usize);
        (0..width * height).map(|index| pixels[(height - 1 - index % height) * width + index / height]).collect()
    }

    #[test]
    fn a_picture_is_fitted_and_never_enlarged_for_it() {
        let shown = |picture, room| {
            let view = View::new(picture, room);
            (view.shown(), view.percent())
        };
        assert_eq!(shown((160, 120), (900, 596)), ((160, 120), 100));
        assert_eq!(shown((900, 596), (900, 596)), ((900, 596), 100));
        assert_eq!(shown((4000, 3000), (900, 600)), ((800, 600), 20));
        assert_eq!(shown((3000, 4000), (900, 600)), ((450, 600), 15));
        assert_eq!(shown((4000, 100), (400, 300)), ((400, 10), 10));
        // A line stays a line, and there is always something.
        assert_eq!(shown((60_000, 1), (300, 300)), ((300, 1), 1));
        assert_eq!(shown((1, 60_000), (300, 300)), ((1, 300), 1));
        assert_eq!(shown((u32::MAX, u32::MAX), (300, 200)), ((200, 200), 1));
        assert_eq!(shown((10, 10), (0, 0)), ((1, 1), 10));
        assert!(View::new((10, 10), (0, 0)).visible().is_empty());
    }

    #[test]
    fn what_fits_lies_in_the_middle_and_nothing_else_leaves_a_gap() {
        let mut view = View::new((100, 50), (300, 200));
        assert_eq!(view.visible(), Rect::new(100, 75, 100, 50));
        view.move_by(50, 50);
        assert_eq!((view.visible(), view.hidden()), (Rect::new(100, 75, 100, 50), (0, 0)));
        assert!(!view.is_cut());
        // Only the width is more than there is room for.
        view.set_zoom(Zoom::Percent(400), None);
        assert!(view.is_cut());
        assert_eq!((view.shown(), view.visible()), ((400, 200), Rect::new(0, 0, 300, 200)));
        assert_eq!((view.left, view.top), (-50, 0));
        view.move_by(1000, 1000);
        assert_eq!((view.left, view.top), (0, 0));
        view.move_by(-1000, -1000);
        assert_eq!((view.left, view.top), (-100, 0));
        view.move_by(30, 0);
        assert_eq!((view.left, view.top, view.hidden()), (-70, 0, (70, 0)));
    }

    #[test]
    fn the_place_under_the_pointer_stays_there() {
        let mut view = View::new((1000, 800), (500, 400));
        view.set_zoom(Zoom::Percent(100), Some((100, 300)));
        // It was the pixel 200, 600, and that is where it is now.
        assert_eq!((view.left, view.top), (-100, -300));
        for zoom in [150, 200, 400, 800, 1600, 400, 100] {
            view.set_zoom(Zoom::Percent(zoom), Some((100, 300)));
            let at = |value: i64, begin: i64| (value - begin) * 100 / i64::from(zoom);
            assert!((at(100, view.left) - 200).abs() <= 1 && (at(300, view.top) - 600).abs() <= 1, "{zoom}: {view:?}");
        }
        // Without a place it is the middle.
        let mut view = View::new((1000, 800), (500, 400));
        view.set_zoom(Zoom::Percent(100), None);
        assert_eq!((view.left, view.top), (-250, -200));
        view.set_room((300, 200));
        assert_eq!((view.left, view.top), (-350, -300));
        view.set_zoom(Zoom::Fit, None);
        assert_eq!(view.visible(), Rect::new(25, 0, 250, 200));
    }

    #[test]
    fn the_steps_go_from_the_smallest_to_the_largest_and_back() {
        let percents = |view: &mut View, step: fn(&View) -> Option<Zoom>| {
            let mut percents = Vec::new();
            while let Some(zoom) = step(view) {
                view.set_zoom(zoom, None);
                percents.push(view.percent());
            }
            percents
        };
        // Fitted it is shown at 20 %, which is a step by itself.
        let mut view = View::new((4000, 3000), (900, 600));
        assert_eq!(percents(&mut view, View::larger), [25, 33, 50, 67, 75, 100, 125, 150, 200, 300, 400, 600, 800, 1600]);
        assert_eq!(percents(&mut view, View::smaller), [800, 600, 400, 300, 200, 150, 125, 100, 75, 67, 50, 33, 25, 20, 15, 10, 5]);
        // One that needs less than that to fit.
        let mut view = View::new((60_000, 40_000), (900, 600));
        assert_eq!((view.percent(), view.smaller(), view.larger()), (2, None, Some(Zoom::Percent(5))));
        view.set_zoom(Zoom::Percent(5), None);
        assert_eq!(view.smaller(), Some(Zoom::Fit));
        // A step at which nothing changes is none.
        let mut view = View::new((1, 1), (900, 600));
        assert_eq!((view.smaller(), view.larger()), (None, Some(Zoom::Percent(150))));
        assert_eq!(percents(&mut view, View::larger), [150, 300, 400, 600, 800, 1600]);
    }

    #[test]
    fn it_can_be_turned_all_the_way_round() {
        let mut view = View::new((400, 200), (300, 300));
        view.turn();
        assert_eq!((view.turns(), view.picture(), view.shown()), (1, (200, 400), (150, 300)));
        for _ in 0..3 {
            view.turn();
        }
        assert_eq!(view, View::new((400, 200), (300, 300)));

        // What is in the middle stays there.
        view.set_zoom(Zoom::Percent(800), None);
        view.move_by(-300, 200);
        let before = view;
        view.turn();
        // To the right of the middle was `x`; now it is below it.
        let (x, y) = (150 - before.left, 150 - before.top);
        assert_eq!((150 - view.left, 150 - view.top), (200 * 8 - y, x));
        for _ in 0..3 {
            view.turn();
        }
        assert_eq!(view, before);
    }

    #[test]
    fn what_is_drawn_is_that_part_of_the_whole_turned_picture() {
        let (width, height) = (23, 17);
        let mut pixels = numbered(width, height);
        let mut size = (width, height);
        let mut view = View::new((width, height), (40, 30));
        for turns in 0..4 {
            assert_eq!((view.turns(), view.picture()), (turns, size));
            for zoom in [Zoom::Fit, Zoom::Percent(50), Zoom::Percent(150), Zoom::Percent(300), Zoom::Percent(400)] {
                let mut view = view;
                view.set_zoom(zoom, None);
                let (across, down) = view.shown();
                let mut whole = vec![0; (across * down) as usize];
                let part = Part { pixels: &mut whole, width: across, left: 0, top: 0 };
                let resize = match zoom {
                    Zoom::Percent(50) => resize::shrunk,
                    Zoom::Percent(150) => resize::bilinear,
                    _ => resize::nearest,
                };
                resize(Source::new(&pixels, size.0), across, down, part);
                for step in [(0, 0), (-1000, -1000), (7, 5), (1000, 0)] {
                    view.move_by(step.0, step.1);
                    let room = room_of(&view, &numbered(width, height));
                    for (index, &pixel) in room.iter().enumerate() {
                        let (x, y) = ((index as i64 % 40) - view.left, (index as i64 / 40) - view.top);
                        let inside = (0..i64::from(across)).contains(&x) && (0..i64::from(down)).contains(&y);
                        let expected = if inside { whole[(y * i64::from(across) + x) as usize] } else { 0 };
                        assert_eq!(pixel, expected, "{turns} turns, {zoom:?}, {step:?}: {x}, {y}");
                    }
                }
            }
            pixels = turned(&pixels, size.0);
            size = (size.1, size.0);
            view.turn();
        }
    }

    #[test]
    fn nothing_overflows_at_the_largest_sizes() {
        for picture in [(u32::MAX, u32::MAX), (u32::MAX, 1), (1, u32::MAX)] {
            for room in [(1, 1), (32_767, 32_767), (900, 0)] {
                let mut view = View::new(picture, room);
                for zoom in STEPS.map(Zoom::Percent).into_iter().chain([Zoom::Fit]) {
                    view.set_zoom(zoom, Some((i32::MAX, i32::MIN)));
                    view.move_by(i32::MIN, i32::MAX);
                    view.turn();
                    let seen = view.visible();
                    assert!(seen.w as u32 <= room.0 && seen.h as u32 <= room.1);
                    let _ = (view.larger(), view.smaller(), view.percent());
                }
            }
        }
    }

    #[test]
    fn a_picture_with_holes_is_mixed_with_what_is_behind_it() {
        let (light, dark) = (Color::hex(0xFF_FFFF), Color::hex(0x20_4060));
        // Every cover with every colour, in all three channels.
        for cover in 0..=255_u32 {
            let colors = |value: u32| cover << 24 | value << 16 | (255 - value) << 8 | value;
            let mut pixels: Vec<u32> = (0..256).map(colors).collect();
            multiply(&mut pixels);
            lay(&mut pixels, 256, (0, 0), [light, dark]);
            for (x, &pixel) in pixels.iter().enumerate() {
                let ground = if x / 8 % 2 == 0 { 0xFF_FFFF } else { 0x20_4060 };
                let expected = |shift: u32| {
                    let over = colors(x as u32) >> shift & 255;
                    f64::from(over * cover + (ground >> shift & 255) * (255 - cover)) / 255.0
                };
                for shift in [0, 8, 16] {
                    let channel = f64::from(pixel >> shift & 255);
                    assert!((channel - expected(shift)).abs() <= 1.0, "{cover}, {x}, {shift}: {channel}, not {}", expected(shift));
                }
                assert_eq!(pixel >> 24, 0);
            }
        }
        // What covers all is as it was, and the squares lie on the ground and not on
        // the picture.
        let mut pixels = vec![0xFF12_3456, 0, 0];
        multiply(&mut pixels);
        lay(&mut pixels, 1, (7, 14), [light, dark]);
        assert_eq!(pixels, [0x12_3456, 0x20_4060, 0xFF_FFFF]);
    }
}
