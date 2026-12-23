//! The floor of a channel: a rough curve of how loud each pitch is. It is drawn as straight
//! lines between some points; the first two are its ends, and each of the others is given
//! as how far it is from the line that was there before it (floor 1 of the description).

use alloc::vec::Vec;

use super::bits::{Bits, width};
use super::book::{Book, ends};
use crate::{MediaError, make_room};

/// The most points a curve has.
const MOST_POINTS: usize = 65;

/// How the curves of a file are written.
pub struct Floor {
    /// The kind of each group of points.
    groups: Vec<u8>,
    kinds: Vec<Kind>,
    /// What the height of a point is multiplied with.
    factor: u32,
    /// How many heights there are.
    range: i32,
    /// Where the points are, in the order in which they are given.
    points: Vec<u32>,
    /// The points from the left to the right, by their numbers.
    order: Vec<u8>,
    /// For each point but the first two: its neighbours at both sides among those that are
    /// given before it.
    neighbours: Vec<(u8, u8)>,
}

/// A group of points: how many, and which books their heights are in.
struct Kind {
    count: usize,
    /// So many bits of a number say which book is the one for a point.
    bits: u32,
    /// The book that number is in.
    master: Option<u8>,
    books: [Option<u8>; 8],
}

/// The curve of one channel in one packet.
#[derive(Clone)]
pub struct Curve {
    heights: [i32; MOST_POINTS],
    /// Which points are on the curve. The others were left out, and have the height the
    /// line has there.
    is_used: [bool; MOST_POINTS],
}

impl Curve {
    pub const NEW: Self = Self { heights: [0; MOST_POINTS], is_used: [false; MOST_POINTS] };
}

impl Floor {
    pub fn read(bits: &mut Bits<'_>, books: &[Book]) -> Result<Self, MediaError> {
        match ends(bits.read(16))? {
            1 => {}
            // Files from before 2001, which no program could write any more when the
            // description was finished.
            0 => return Err(MediaError::OLD_FLOOR),
            _ => return Err(MediaError::CONTRADICTS),
        }
        let is_book = |book: u32| (book as usize) < books.len();
        let count = ends(bits.read(5))? as usize;
        let mut groups = Vec::new();
        make_room(&mut groups, count)?;
        for _ in 0..count {
            groups.push(ends(bits.read(4))? as u8);
        }
        let count = groups.iter().max().map_or(0, |&kind| kind + 1);
        let mut kinds = Vec::new();
        make_room(&mut kinds, count.into())?;
        for _ in 0..count {
            let count = ends(bits.read(3))? as usize + 1;
            let choice = ends(bits.read(2))?;
            let master = if choice > 0 { Some(ends(bits.read(8))?) } else { None };
            let mut own = [None; 8];
            for own in &mut own[..1 << choice] {
                *own = ends(bits.read(8))?.checked_sub(1);
            }
            if !master.iter().chain(own.iter().flatten()).all(|&book| is_book(book)) {
                return Err(MediaError::CONTRADICTS);
            }
            kinds.push(Kind { count, bits: choice, master: master.map(|book| book as u8), books: own.map(|book| book.map(|book| book as u8)) });
        }
        let factor = ends(bits.read(2))? + 1;
        let range = [256, 128, 86, 64][factor as usize - 1];
        let width = ends(bits.read(4))?;
        let mut points = Vec::new();
        make_room(&mut points, 2 + 8 * groups.len())?;
        points.extend([0, 1 << width]);
        for &group in &groups {
            for _ in 0..kinds[usize::from(group)].count {
                points.push(ends(bits.read(width))?);
            }
        }
        if points.len() > MOST_POINTS {
            return Err(MediaError::CONTRADICTS);
        }

        let mut order = Vec::new();
        make_room(&mut order, points.len())?;
        order.extend(0..points.len() as u8);
        order.sort_unstable_by_key(|&point| points[usize::from(point)]);
        // Two at the same place would have no line between them.
        if order.windows(2).any(|two| points[usize::from(two[0])] == points[usize::from(two[1])]) {
            return Err(MediaError::CONTRADICTS);
        }
        let mut neighbours = Vec::new();
        make_room(&mut neighbours, points.len())?;
        neighbours.extend((2..points.len()).map(|point| {
            let before = (0..point as u8).filter(|&other| points[usize::from(other)] < points[point]);
            let behind = (0..point as u8).filter(|&other| points[usize::from(other)] > points[point]);
            // The first one is the lowest there is, and none is above the second.
            let left = before.max_by_key(|&other| points[usize::from(other)]).unwrap_or(0);
            let right = behind.min_by_key(|&other| points[usize::from(other)]).unwrap_or(1);
            (left, right)
        }));
        Ok(Self { groups, kinds, factor, range, points, order, neighbours })
    }

    /// Reads the curve of a channel. `Some(false)` means that the channel is silent, and
    /// `None` that the packet has ended.
    pub fn curve(&self, bits: &mut Bits<'_>, books: &[Book], curve: &mut Curve) -> Option<bool> {
        if !bits.read_flag()? {
            return Some(false);
        }
        let mut given = [0; MOST_POINTS];
        let mut at = 2;
        for given in &mut given[..at] {
            *given = bits.read(width(self.range as u32 - 1))? as i32;
        }
        for &group in &self.groups {
            let kind = &self.kinds[usize::from(group)];
            let mut choice = match kind.master {
                Some(book) => books[usize::from(book)].number(bits)?,
                None => 0,
            };
            for given in &mut given[at..at + kind.count] {
                if let Some(book) = kind.books[(choice & ((1 << kind.bits) - 1)) as usize] {
                    *given = books[usize::from(book)].number(bits)? as i32;
                }
                choice >>= kind.bits;
            }
            at += kind.count;
        }

        curve.is_used = [false; MOST_POINTS];
        curve.is_used[..2].fill(true);
        curve.heights[..2].copy_from_slice(&given[..2]);
        for (point, &(left, right)) in self.neighbours.iter().enumerate() {
            let (point, left, right) = (point + 2, usize::from(left), usize::from(right));
            let line = Line::new((self.points[left], curve.heights[left]), (self.points[right], curve.heights[right]));
            let guess = line.height(self.points[point]);
            let given = given[point];
            let (above, below) = (self.range - guess, guess);
            curve.heights[point] = if given == 0 {
                guess
            } else {
                curve.is_used[left] = true;
                curve.is_used[right] = true;
                curve.is_used[point] = true;
                // Up and down in turns as long as there is room on both sides, and then
                // only to the side that has some left.
                if given >= 2 * above.min(below) {
                    if above > below { given - below + guess } else { guess - given + above - 1 }
                } else if given & 1 != 0 {
                    guess - (given + 1) / 2
                } else {
                    guess + given / 2
                }
            };
            // Only a damaged packet leads out of the range.
            curve.heights[point] = curve.heights[point].clamp(0, self.range - 1);
        }
        Some(true)
    }

    /// Multiplies what was read of a channel with its curve. `loudness` is what a height
    /// means.
    pub fn apply(&self, curve: &Curve, loudness: &[f32; 256], values: &mut [f32]) {
        let height = |point: u8| curve.heights[usize::from(point)] * self.factor as i32;
        let mut from = (0, height(0));
        for &point in &self.order[1..] {
            if !curve.is_used[usize::from(point)] {
                continue;
            }
            let to = (self.points[usize::from(point)], height(point));
            Line::new(from, to).draw(from.0, to.0, loudness, values);
            from = to;
        }
        // Behind the last point it stays as high as it is there.
        for value in values.get_mut(from.0 as usize..).into_iter().flatten() {
            *value *= loudness[from.1.clamp(0, 255) as usize];
        }
    }
}

/// What each height of a curve means: from nearly nothing to one, in equal steps for the
/// ear.
pub fn loudness() -> [f32; 256] {
    // 140 decibels in 256 steps.
    core::array::from_fn(|height| libm::exp10((height as f64 - 255.0) * (140.0 / 256.0) / 20.0) as f32)
}

/// A straight line in whole numbers.
struct Line {
    from: (u32, i32),
    width: i32,
    rise: i32,
}

impl Line {
    /// The second point is to the right of the first one.
    fn new(from: (u32, i32), to: (u32, i32)) -> Self {
        Self { from, width: (to.0 - from.0) as i32, rise: to.1 - from.1 }
    }

    /// How high it is at a place, rounded towards where it begins.
    fn height(&self, at: u32) -> i32 {
        self.from.1 + self.rise * (at - self.from.0) as i32 / self.width
    }

    /// Multiplies the values between two places with it. This is the same as asking for
    /// each height, without a division for each.
    fn draw(&self, from: u32, to: u32, loudness: &[f32; 256], values: &mut [f32]) {
        let (step, rest) = (self.rise / self.width, (self.rise % self.width).abs());
        let (mut height, mut missing) = (self.from.1, 0);
        for value in values.iter_mut().take(to as usize).skip(from as usize) {
            *value *= loudness[height.clamp(0, 255) as usize];
            height += step;
            missing += rest;
            if missing >= self.width {
                missing -= self.width;
                height += self.rise.signum();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_drawn_as_it_is_asked_for() {
        let loudness: [f32; 256] = core::array::from_fn(|height| height as f32);
        for (from, to) in [((0, 10), (100, 200)), ((3, 200), (90, 0)), ((5, 7), (6, 250)), ((0, 50), (128, 50)), ((10, 255), (4000, 0))] {
            let line = Line::new(from, to);
            let mut values = vec![1.0; 200];
            line.draw(from.0, to.0, &loudness, &mut values);
            for (at, &value) in values.iter().enumerate() {
                let is_on_it = (from.0..to.0).contains(&(at as u32));
                assert_eq!(value, if is_on_it { line.height(at as u32) as f32 } else { 1.0 }, "{from:?}, {to:?}, {at}");
            }
        }
    }

    /// The first ones and the last of the table in the description of Vorbis, which was
    /// calculated with short numbers. A millionth of the loudness is not heard.
    #[test]
    fn heights_mean_what_the_description_says() {
        let table = loudness();
        for (height, expected) in [(0, 1.0649863e-07f32), (1, 1.1341951e-07), (2, 1.2079015e-07), (3, 1.2863978e-07), (255, 1.0)] {
            assert!((table[height] - expected).abs() <= expected * 1e-6, "{height}: {}", table[height]);
        }
    }
}
