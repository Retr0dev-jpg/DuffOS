//! Pictures made larger and smaller, or a part of such a picture.
//!
//! * [`nearest`]: every pixel is the one of the source that lies there. For twice as
//!   large, four times and so on, where each pixel becomes a square with sharp edges.
//! * [`bilinear`]: every pixel is mixed from the four of the source around it. For
//!   larger: soft where [`nearest`] has steps.
//! * [`shrunk`]: every pixel is the mean of all that it takes the place of. For
//!   smaller: nothing of the source is passed over, so a thin line gets faint and does
//!   not break up.
//!
//! Each of them works for any size, from one pixel on, and the width and the height
//! need not change alike. Sizes are numbers of 32 bits, and nothing overflows up to the
//! largest of them.
//!
//! What is asked for is a part of the result ([`Part`]), which is the same to the last
//! bit as that part of the whole. So nobody has to have more of a large photograph in
//! memory, shown sixteen times as large, than what is seen of it; and what comes into
//! sight when it is moved fits what is there already.
//!
//! The four bytes of a pixel are mixed each by itself, whatever they mean. For pixels
//! of the screen that is all there is to it. A picture that something shines through
//! has to have its colours multiplied by how much each pixel covers; otherwise the
//! colours of pixels that are not seen show at the edges of the others.

use alloc::vec;
use alloc::vec::Vec;
use core::ops::Range;

/// A picture that is read: rows of pixels, one below the other.
#[derive(Clone, Copy)]
pub struct Source<'a> {
    pixels: &'a [u32],
    width: u32,
    height: u32,
}

impl<'a> Source<'a> {
    /// The picture whose rows have `width` pixels. It has as many rows as there are
    /// whole ones.
    pub fn new(pixels: &'a [u32], width: u32) -> Self {
        let height = pixels.len().checked_div(width as usize).unwrap_or(0);
        Self { pixels, width, height: u32::try_from(height).unwrap_or(u32::MAX) }
    }

    fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }

    fn row(&self, y: usize) -> &'a [u32] {
        let width = self.width as usize;
        &self.pixels[y * width..][..width]
    }
}

/// Where a part of the result goes, and which part it is.
pub struct Part<'a> {
    /// Its rows of `width` pixels, one below the other. What of them lies beyond the
    /// right or the lower edge of the result is left as it is.
    pub pixels: &'a mut [u32],
    pub width: u32,
    /// Where in the result its top left corner is.
    pub left: u32,
    pub top: u32,
}

impl Part<'_> {
    /// Which columns of a result of that width are in it.
    fn columns(&self, width: u32) -> Range<u32> {
        self.left..self.left.saturating_add(self.width).min(width)
    }

    /// Its rows, as far as the result goes, each with its number there.
    fn rows(&mut self, width: u32, height: u32) -> impl Iterator<Item = (u32, &mut [u32])> {
        let columns = self.columns(width).len();
        (self.top..height).zip(self.pixels.chunks_exact_mut(self.width.max(1) as usize)).map(move |(y, row)| (y, &mut row[..columns]))
    }
}

/// Makes `source` as large as `width` by `height`: every pixel is the one of the source
/// in which its middle lies.
pub fn nearest(source: Source<'_>, width: u32, height: u32, mut part: Part<'_>) {
    if source.is_empty() {
        return;
    }
    let columns: Vec<usize> = part.columns(width).map(|x| middle(x, source.width, width)).collect();
    for (y, row) in part.rows(width, height) {
        let from = source.row(middle(y, source.height, height));
        for (pixel, &x) in row.iter_mut().zip(&columns) {
            *pixel = from[x];
        }
    }
}

/// Makes `source` as large as `width` by `height`: every pixel is mixed from the four
/// of the source whose middles are around its own. Beyond the outermost middles the
/// picture goes on as it is there.
pub fn bilinear(source: Source<'_>, width: u32, height: u32, mut part: Part<'_>) {
    if source.is_empty() {
        return;
    }
    let columns: Vec<Between> = part.columns(width).map(|x| Between::of(x, source.width, width)).collect();
    for (y, row) in part.rows(width, height) {
        let rows = Between::of(y, source.height, height);
        let (above, below) = (source.row(rows.first), source.row(rows.second));
        for (pixel, column) in row.iter_mut().zip(&columns) {
            // Every byte comes to 255 times 256 at the most, which 16 bits hold.
            let across = |row: &[u32]| spread(row[column.first]) * (256 - column.way) + spread(row[column.second]) * column.way;
            *pixel = down(across(above), across(below), rows.way);
        }
    }
}

/// Makes `source` as large as `width` by `height`: every pixel is the mean of what it
/// covers of the source, where a pixel that is covered in part counts for that part.
pub fn shrunk(source: Source<'_>, width: u32, height: u32, mut part: Part<'_>) {
    if source.is_empty() {
        return;
    }
    let columns: Vec<Span> = part.columns(width).map(|x| Span::of(x, source.width, width)).collect();
    // All weights of a pixel together are the number of pixels of the source. They are
    // all in memory, so 255 times as much is far from what 64 bits hold.
    let mean = Mean::of(u64::from(source.width) * u64::from(source.height));
    let mut sums = vec![[0; 4]; columns.len()];
    for (y, row) in part.rows(width, height) {
        sums.fill([0; 4]);
        let rows = Span::of(y, source.height, height);
        for y in rows.first..=rows.last {
            let from = source.row(y);
            let weight = rows.weight(y, height);
            for (sums, column) in sums.iter_mut().zip(&columns) {
                for (sum, more) in sums.iter_mut().zip(column.sum(from, width)) {
                    *sum += more * weight;
                }
            }
        }
        for (pixel, sums) in row.iter_mut().zip(&sums) {
            *pixel = u32::from_le_bytes(sums.map(|sum| mean.of_sum(sum)));
        }
    }
}

/// In which pixel of a row the middle of pixel `at` lies, when a row of `from` pixels
/// is made `to` pixels long.
fn middle(at: u32, from: u32, to: u32) -> usize {
    ((2 * u128::from(at) + 1) * u128::from(from) / (2 * u128::from(to))) as usize
}

/// A place between the middles of two pixels.
struct Between {
    first: usize,
    second: usize,
    /// How far it is from the first to the second, in parts of 256.
    way: u64,
}

impl Between {
    /// Where the middle of pixel `at` lies, when a row of `from` pixels is made `to`
    /// pixels long.
    fn of(at: u32, from: u32, to: u32) -> Self {
        let [at, from, to] = [at, from, to].map(u128::from);
        // Counted from the middle of the first pixel, in such parts of a pixel that
        // every number is whole.
        let pixel = 2 * to;
        let place = ((2 * at + 1) * from).saturating_sub(to);
        let first = (place / pixel).min(from - 1);
        Self {
            first: first as usize,
            second: (first + 1).min(from - 1) as usize,
            way: ((256 * (place % pixel) + to) / pixel) as u64,
        }
    }
}

/// What a pixel of the result covers of a row of the source. Lengths are counted in
/// such parts of a pixel that all are whole: a pixel of the source is as long as the
/// result has pixels, and so one of the result is as long as the source has.
struct Span {
    first: usize,
    last: usize,
    /// How much of the first and of the last pixel is covered. If they are the same,
    /// the first says all.
    of_first: u64,
    of_last: u64,
}

impl Span {
    /// What pixel `at` covers, when a row of `from` pixels is made `to` pixels long.
    fn of(at: u32, from: u32, to: u32) -> Self {
        let [at, from, to] = [at, from, to].map(u64::from);
        let (start, end) = (at * from, (at + 1) * from);
        let (first, last) = (start / to, (end - 1) / to);
        let (of_first, of_last) = if first == last { (from, 0) } else { ((first + 1) * to - start, end - last * to) };
        Self { first: first as usize, last: last as usize, of_first, of_last }
    }

    /// How much of the pixel with that number is covered; `whole` is all of it.
    fn weight(&self, pixel: usize, whole: u32) -> u64 {
        if pixel == self.first {
            self.of_first
        } else if pixel == self.last {
            self.of_last
        } else {
            whole.into()
        }
    }

    /// The bytes of the pixels of `row` that are covered, each multiplied by how much
    /// of it is.
    fn sum(&self, row: &[u32], whole: u32) -> [u64; 4] {
        let mut sums = row[self.first].to_le_bytes().map(|byte| u64::from(byte) * self.of_first);
        let mut add = |bytes: [u64; 4], weight: u64| {
            for (sum, byte) in sums.iter_mut().zip(bytes) {
                *sum += byte * weight;
            }
        };
        if self.last > self.first {
            add(row[self.last].to_le_bytes().map(u64::from), self.of_last);
            // Those between them are all covered alike, so they are added first and
            // multiplied then. Of 256 the sums still go into 16 bits.
            for pixels in row[self.first + 1..self.last].chunks(256) {
                let lanes: u64 = pixels.iter().map(|&pixel| spread(pixel)).sum();
                add([0, 32, 16, 48].map(|shift| lanes >> shift & 0xFFFF), whole.into());
            }
        }
        sums
    }
}

/// The four bytes of a pixel with room for 16 bits each: the lowest one, the third, the
/// second and the highest one.
fn spread(pixel: u32) -> u64 {
    let pixel = u64::from(pixel);
    (pixel | pixel << 24) & 0x00FF_00FF_00FF_00FF
}

/// The pixel that is `way` parts of 256 from the one above to the one below. The two
/// are spread, and each of their bytes is 256 times what it stands for.
fn down(above: u64, below: u64, way: u64) -> u32 {
    /// Every second place of 16 bits, so that a number there has 32.
    const EVERY_SECOND: u64 = 0x0000_FFFF_0000_FFFF;
    const HALF: u64 = 0x0000_8000_0000_8000;
    let mix = |above: u64, below: u64| {
        ((above & EVERY_SECOND) * (256 - way) + (below & EVERY_SECOND) * way + HALF) >> 16 & 0x0000_00FF_0000_00FF
    };
    let lanes = mix(above, below) | mix(above >> 16, below >> 16) << 16;
    (lanes | lanes >> 24) as u32
}

/// Divides sums of so many bytes by their number, and rounds to the nearest. It does so
/// by a multiplication where it can, which takes a small part of the time.
struct Mean {
    count: u64,
    /// The number of all numbers of 64 bits, divided by the count and rounded up; zero
    /// if the count is not one that can be divided by this way.
    factor: u64,
}

impl Mean {
    fn of(count: u64) -> Self {
        // What is lost by rounding the factor is less than the count for each unit of
        // the sum, which is less than 256 times the count. Up to this count both
        // together stay below what would change the result.
        let factor = if (2..=1 << 28).contains(&count) { u64::MAX / count + 1 } else { 0 };
        Self { count, factor }
    }

    fn of_sum(&self, sum: u64) -> u8 {
        let sum = sum + self.count / 2;
        if self.factor == 0 { (sum / self.count) as u8 } else { ((u128::from(sum) * u128::from(self.factor)) >> 64) as u8 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, Debug)]
    enum Way {
        Nearest,
        Bilinear,
        Shrunk,
    }

    const ALL: [Way; 3] = [Way::Nearest, Way::Bilinear, Way::Shrunk];

    fn resize(way: Way, source: Source<'_>, width: u32, height: u32, part: Part<'_>) {
        match way {
            Way::Nearest => nearest(source, width, height, part),
            Way::Bilinear => bilinear(source, width, height, part),
            Way::Shrunk => shrunk(source, width, height, part),
        }
    }

    /// Numbers that have nothing to do with each other, the same in every run.
    struct Numbers(u64);

    impl Numbers {
        fn next(&mut self) -> u32 {
            self.0 = self.0.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(0x1405_7B7E_F767_814F);
            (self.0 >> 32) as u32
        }

        /// One from 1 to `most`.
        fn up_to(&mut self, most: u32) -> u32 {
            self.next() % most + 1
        }

        fn picture(&mut self, width: u32, height: u32) -> Vec<u32> {
            (0..width * height).map(|_| self.next()).collect()
        }
    }

    fn whole(way: Way, pixels: &[u32], from_width: u32, width: u32, height: u32) -> Vec<u32> {
        let mut result = vec![0; width as usize * height as usize];
        resize(way, Source::new(pixels, from_width), width, height, Part { pixels: &mut result, width, left: 0, top: 0 });
        result
    }

    /// The bytes of a pixel of the source, which is lengthened at its edges.
    fn bytes_at(pixels: &[u32], width: u32, x: i128, y: i128) -> [i128; 4] {
        let height = pixels.len() as i128 / i128::from(width);
        let (x, y) = (x.clamp(0, i128::from(width) - 1), y.clamp(0, height - 1));
        pixels[(y * i128::from(width) + x) as usize].to_le_bytes().map(i128::from)
    }

    /// One pixel as it is described above, worked out the long way: how much each pixel
    /// of the source counts, across and down, and the mean of that.
    fn by_formula(way: Way, pixels: &[u32], from: (u32, u32), to: (u32, u32), at: (u32, u32)) -> u32 {
        // Of a row of `from` pixels that is made `to` pixels long, pixel `pixel` for
        // pixel `at` of the result.
        let counts = |pixel: i128, at: u32, from: u32, to: u32| {
            let [at, from, to] = [at, from, to].map(i128::from);
            match way {
                // It reaches from the left of the middle to its right.
                Way::Nearest => i128::from(pixel * 2 * to <= (2 * at + 1) * from && (2 * at + 1) * from < (pixel + 1) * 2 * to),
                // The nearer its middle, the more, in parts of 256. A half goes to the
                // one on the right.
                Way::Bilinear => {
                    let apart = (2 * pixel + 1) * to - (2 * at + 1) * from;
                    let half = if apart > 0 { to - 1 } else { to };
                    (256 - (apart.abs() * 256 + half) / (2 * to)).max(0)
                }
                // As much of it as lies below the pixel of the result.
                Way::Shrunk => (((pixel + 1) * to).min((at + 1) * from) - (pixel * to).max(at * from)).max(0),
            }
        };
        let mut sums = [0; 4];
        let mut weights = 0;
        for row in -1..=i128::from(from.1) {
            for column in -1..=i128::from(from.0) {
                let weight = counts(column, at.0, from.0, to.0) * counts(row, at.1, from.1, to.1);
                weights += weight;
                sums.iter_mut().zip(bytes_at(pixels, from.0, column, row)).for_each(|(sum, byte)| *sum += byte * weight);
            }
        }
        assert_eq!(
            weights,
            match way {
                Way::Nearest => 1,
                Way::Bilinear => 256 * 256,
                Way::Shrunk => i128::from(from.0) * i128::from(from.1),
            }
        );
        u32::from_le_bytes(sums.map(|sum| ((2 * sum + weights) / (2 * weights)) as u8))
    }

    #[test]
    fn every_pixel_is_what_the_formula_says() {
        let mut numbers = Numbers(1);
        for round in 0..600 {
            // Every small size, one side of 1 included, and some that are longer.
            let most = if round < 400 { 7 } else { 25 };
            let from = (numbers.up_to(most), numbers.up_to(most));
            let to = (numbers.up_to(most), numbers.up_to(most));
            let pixels = numbers.picture(from.0, from.1);
            for way in ALL {
                let result = whole(way, &pixels, from.0, to.0, to.1);
                for (index, &pixel) in result.iter().enumerate() {
                    let at = (index as u32 % to.0, index as u32 / to.0);
                    let expected = by_formula(way, &pixels, from, to, at);
                    assert_eq!(pixel, expected, "{way:?}: {from:?} to {to:?} at {at:?}: {pixel:08X}, {expected:08X}");
                }
            }
        }
    }

    #[test]
    fn a_picture_of_the_same_size_is_the_same_picture() {
        let mut numbers = Numbers(2);
        for (width, height) in [(1, 1), (1, 9), (9, 1), (31, 17)] {
            let pixels = numbers.picture(width, height);
            for way in ALL {
                assert_eq!(whole(way, &pixels, width, width, height), pixels, "{width} x {height}");
            }
        }
    }

    #[test]
    fn one_colour_stays_one_colour() {
        for color in [0, 0xFFFF_FFFF, 0xFF01_FE80] {
            for way in ALL {
                assert_eq!(whole(way, &[color; 35], 7, 300, 2), [color; 600]);
                assert_eq!(whole(way, &[color; 35], 7, 2, 300), [color; 600]);
            }
        }
    }

    #[test]
    fn pixels_become_squares_and_squares_pixels() {
        let pixels = Numbers(3).picture(6, 5);
        let large = whole(Way::Nearest, &pixels, 6, 6 * 4, 5 * 4);
        for (index, &pixel) in large.iter().enumerate() {
            let (x, y) = (index % 24, index / 24);
            assert_eq!(pixel, pixels[y / 4 * 6 + x / 4]);
        }
        assert_eq!(whole(Way::Shrunk, &large, 24, 6, 5), pixels);
        assert_eq!(whole(Way::Nearest, &large, 24, 6, 5), pixels);
        // The mean of four, rounded: 1 and a half is 2.
        assert_eq!(whole(Way::Shrunk, &[0, 1, 2, 3], 2, 1, 1), [2]);
        // Halfway between two, and at the edges what is there.
        assert_eq!(whole(Way::Bilinear, &[0x00, 0x80], 2, 4, 1), [0x00, 0x20, 0x60, 0x80]);
    }

    #[test]
    fn a_part_is_the_same_as_in_the_whole() {
        const LEFT_ALONE: u32 = 0x1234_5678;
        let mut numbers = Numbers(4);
        for _ in 0..300 {
            let from = (numbers.up_to(20), numbers.up_to(20));
            let (width, height) = (numbers.up_to(40), numbers.up_to(40));
            let pixels = numbers.picture(from.0, from.1);
            // It can begin beyond the result, and end there.
            let (left, top) = (numbers.up_to(45) - 1, numbers.up_to(45) - 1);
            let (part_width, part_height) = (numbers.up_to(30), numbers.up_to(30));
            for way in ALL {
                let all = whole(way, &pixels, from.0, width, height);
                let mut part = vec![LEFT_ALONE; (part_width * part_height) as usize];
                resize(way, Source::new(&pixels, from.0), width, height, Part { pixels: &mut part, width: part_width, left, top });
                for (index, &pixel) in part.iter().enumerate() {
                    let (x, y) = (left + index as u32 % part_width, top + index as u32 / part_width);
                    let expected = if x < width && y < height { all[(y * width + x) as usize] } else { LEFT_ALONE };
                    assert_eq!(pixel, expected);
                }
            }
        }
    }

    #[test]
    fn nothing_comes_of_nothing() {
        let mut result = [7; 4];
        for way in ALL {
            // No pixels, rows without a length, less than one row, and no result.
            for (count, from_width, width, height, part_width) in
                [(0, 5, 2, 2, 2), (2, 0, 2, 2, 2), (2, 3, 2, 2, 2), (2, 2, 0, 2, 2), (2, 2, 2, 0, 2), (2, 2, 2, 2, 0)]
            {
                let part = Part { pixels: &mut result, width: part_width, left: 0, top: 0 };
                resize(way, Source::new(&[1, 2][..count], from_width), width, height, part);
                assert_eq!(result, [7; 4]);
            }
        }
    }

    #[test]
    fn the_largest_sides_do_not_overflow() {
        const MOST: u32 = u32::MAX;
        // Up: the last pixels of a result as large as can be.
        for way in ALL {
            let mut corner = [0; 9];
            let part = Part { pixels: &mut corner, width: 3, left: MOST - 2, top: MOST - 2 };
            resize(way, Source::new(&[1, 2, 3, 4], 2), MOST, MOST, part);
            assert_eq!(corner, [4, 4, 0, 4, 4, 0, 0, 0, 0]);
        }
        // Down: a row that is as long as a picture can be at all does not go into the
        // memory of a test, so these are the places in it.
        let most = MOST as usize;
        for at in [0, 1, 12_345, MOST / 2, MOST - 1] {
            assert_eq!(middle(at, MOST, MOST), at as usize);
            let place = Between::of(at, MOST, MOST);
            assert_eq!((place.first, place.second, place.way), (at as usize, (at as usize + 1).min(most - 1), 0));
            let span = Span::of(at, MOST, MOST);
            assert_eq!((span.first, span.last, span.of_first, span.of_last), (at as usize, at as usize, MOST.into(), 0));
        }
        assert_eq!((middle(0, MOST, 1), middle(1, MOST, 2)), (most / 2, 3 * (most / 4) + 2));
        let half = Between::of(0, MOST, 1);
        assert_eq!((half.first, half.second, half.way), (most / 2, most / 2 + 1, 0));
        let all = Span::of(0, MOST, 1);
        assert_eq!((all.first, all.last, all.of_first, all.of_last), (0, most - 1, 1, 1));
        let last = Span::of(MOST - 2, MOST, MOST - 1);
        assert_eq!((last.first, last.last, last.of_first, last.of_last), (most - 2, most - 1, 1, u64::from(MOST) - 1));
    }

    #[test]
    fn a_row_as_long_as_a_photograph_can_be_becomes_one_pixel() {
        // JPEG and GIF end at 65,535; a PNG can have a row as long as this.
        for width in [65_535, (1 << 24) + 3] {
            let row: Vec<u32> = (0..width).map(|x| if x % 2 == 0 { u32::MAX } else { 0 }).collect();
            assert_eq!(whole(Way::Shrunk, &row, width, 1, 1), [0x8080_8080]);
            assert_eq!(whole(Way::Shrunk, &row, 1, 1, 1), [0x8080_8080]);
            assert_eq!(whole(Way::Shrunk, &vec![u32::MAX; width as usize], width, 1, 1), [u32::MAX]);
        }
    }

    #[test]
    fn a_mean_by_multiplication_is_the_mean() {
        let mut numbers = Numbers(5);
        let edges = [1, 2, 3, 255, 256, 257, (1 << 28) - 1, 1 << 28, (1 << 28) + 1, 1 << 40, 1 << 55];
        let random: Vec<u64> = (0..2000).map(|_| u64::from(numbers.next() >> (numbers.next() % 31)).max(1)).collect();
        for count in edges.into_iter().chain(random) {
            let mean = Mean::of(count);
            for byte in 0..=255 {
                // From the least that is rounded to this byte to the most.
                let least = (byte * count).saturating_sub(count / 2);
                let most = (byte * count + (count - 1) / 2).min(255 * count);
                for sum in [least, byte * count, most] {
                    assert_eq!(u64::from(mean.of_sum(sum)), byte, "{sum} by {count}");
                }
            }
        }
    }
}
