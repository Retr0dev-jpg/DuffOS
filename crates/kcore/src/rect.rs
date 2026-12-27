//! A part of the screen, or of a window: a rectangle of pixels.
//!
//! Everything that draws works with it (`duffos-gfx` hands it on), and so
//! does what decides where something goes on the screen, which is in this
//! crate ([`crate::places`]).

/// An axis-aligned rectangle in pixel coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    /// Creates a rectangle from its top-left corner and size.
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    /// X coordinate one past the right edge.
    pub const fn right(&self) -> i32 {
        self.x.saturating_add(self.w)
    }

    /// Y coordinate one past the bottom edge.
    pub const fn bottom(&self) -> i32 {
        self.y.saturating_add(self.h)
    }

    /// Returns whether the rectangle covers no pixels.
    pub const fn is_empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }

    /// Returns whether the point lies inside the rectangle.
    pub const fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }

    /// The overlapping area of two rectangles (empty if they do not overlap).
    pub fn intersect(&self, other: &Rect) -> Rect {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        Rect::new(x, y, (right - x).max(0), (bottom - y).max(0))
    }

    /// How many pixels it covers.
    pub fn pixels(&self) -> u64 {
        self.w.max(0) as u64 * self.h.max(0) as u64
    }

    /// What of it lies outside of `hole`: above it, below it, at its left and at its right. The
    /// four do not overlap, and those that would have no pixel are empty.
    pub fn around(&self, hole: &Rect) -> [Rect; 4] {
        let hole = self.intersect(hole);
        if hole.is_empty() {
            return [*self, Rect::default(), Rect::default(), Rect::default()];
        }
        [
            Rect::new(self.x, self.y, self.w, hole.y - self.y),
            Rect::new(self.x, hole.bottom(), self.w, self.bottom() - hole.bottom()),
            Rect::new(self.x, hole.y, hole.x - self.x, hole.h),
            Rect::new(hole.right(), hole.y, self.right() - hole.right(), hole.h),
        ]
    }

    /// The smallest rectangle containing both rectangles.
    pub fn union(&self, other: &Rect) -> Rect {
        if self.is_empty() {
            return *other;
        }
        if other.is_empty() {
            return *self;
        }
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let right = self.right().max(other.right());
        let bottom = self.bottom().max(other.bottom());
        Rect::new(x, y, right - x, bottom - y)
    }

    /// The rectangle moved by `(dx, dy)`.
    pub const fn translate(&self, dx: i32, dy: i32) -> Rect {
        Rect::new(
            self.x.saturating_add(dx),
            self.y.saturating_add(dy),
            self.w,
            self.h,
        )
    }

    /// The rectangle made smaller by `by` pixels on every side (larger, if
    /// `by` is negative).
    pub const fn inset(&self, by: i32) -> Rect {
        Rect::new(self.x + by, self.y + by, self.w - 2 * by, self.h - 2 * by)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_lies_on_the_edge_belongs_to_one_of_two_neighbours() {
        let (left, right) = (Rect::new(0, 0, 10, 5), Rect::new(10, 0, 10, 5));
        assert_eq!((left.right(), left.bottom()), (10, 5));
        assert!(left.contains(0, 0) && left.contains(9, 4));
        assert!(!left.contains(10, 0) && right.contains(10, 0) && !left.contains(0, 5) && !left.contains(-1, 0));
        assert!(left.intersect(&right).is_empty());
        assert_eq!(left.union(&right), Rect::new(0, 0, 20, 5));
    }

    #[test]
    fn nothing_adds_nothing() {
        let some = Rect::new(3, 4, 5, 6);
        assert!(Rect::default().is_empty() && !some.is_empty());
        assert_eq!(some.union(&Rect::default()), some);
        assert_eq!(Rect::default().union(&some), some);
        assert_eq!(some.intersect(&Rect::new(4, 0, 100, 5)), Rect::new(4, 4, 4, 1));
    }

    #[test]
    fn what_lies_around_a_hole_is_all_but_the_hole() {
        let all = Rect::new(2, 1, 12, 9);
        for (y, x) in (-2..12).flat_map(|y| (-2..16).map(move |x| (y, x))) {
            for (w, h) in [(0, 3), (1, 1), (5, 2), (30, 4), (30, 30)] {
                let hole = Rect::new(x, y, w, h);
                let parts = all.around(&hole);
                for (py, px) in (0..12).flat_map(|py| (0..16).map(move |px| (py, px))) {
                    let times = parts.iter().filter(|part| part.contains(px, py)).count();
                    assert_eq!(times, usize::from(all.contains(px, py) && !hole.contains(px, py)), "{px} {py} {hole:?}");
                }
                let pixels: u64 = parts.iter().map(Rect::pixels).sum();
                assert_eq!(pixels, all.pixels() - all.intersect(&hole).pixels());
            }
        }
    }

    #[test]
    fn it_is_moved_and_made_smaller_and_larger() {
        let some = Rect::new(3, 4, 15, 16);
        assert_eq!(some.translate(-3, 1), Rect::new(0, 5, 15, 16));
        assert_eq!(some.inset(2), Rect::new(5, 6, 11, 12));
        assert_eq!(some.inset(2).inset(-2), some);
        // At the end of what an i32 holds nothing goes round to the other
        // side.
        assert_eq!(Rect::new(i32::MAX - 1, 0, 10, 1).right(), i32::MAX);
        assert_eq!(some.translate(i32::MAX, 0).x, i32::MAX);
    }
}
