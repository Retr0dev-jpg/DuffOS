//! What has to be painted again: a few rectangles that do not overlap.
//!
//! Whoever changes something says where ([`Damage::add`]). Two places that lie close
//! together become one rectangle, because each has its price besides the pixels in it. Two
//! that do not are kept apart: a letter that was typed and the line at the bottom of the
//! window that counts the letters are not everything between them. No pixel is in two of
//! the rectangles, so none is painted twice.

use duffos_kcore::rect::Rect;

/// Two rectangles become one if that takes in no more pixels than this that neither had: so
/// much is painted in the time that a rectangle more takes.
const SMALL_LOSS: u64 = 1024;

/// Up to `PARTS` rectangles that do not overlap. If there would be more, some of them become
/// one, and what lies between them is painted with them.
#[derive(Clone, Copy, Debug)]
pub struct Damage<const PARTS: usize> {
    parts: [Rect; PARTS],
    count: usize,
}

impl<const PARTS: usize> Default for Damage<PARTS> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const PARTS: usize> Damage<PARTS> {
    pub const fn new() -> Self {
        const { assert!(PARTS > 0) };
        Self { parts: [Rect::new(0, 0, 0, 0); PARTS], count: 0 }
    }

    /// The rectangles, in no order.
    pub fn parts(&self) -> &[Rect] {
        &self.parts[..self.count]
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// How many pixels lie in them.
    pub fn pixels(&self) -> u64 {
        self.parts().iter().map(Rect::pixels).sum()
    }

    /// Whether a rectangle has something in common with one of them.
    pub fn meets(&self, rect: &Rect) -> bool {
        self.parts().iter().any(|part| !part.intersect(rect).is_empty())
    }

    /// Takes note of one more. Every pixel of it is in one of the rectangles from then on, and
    /// every pixel that was in one still is.
    pub fn add(&mut self, rect: Rect) {
        if rect.is_empty() {
            return;
        }
        let mut rect = rect;
        while let Some(index) = self.parts().iter().position(|part| are_better_as_one(part, &rect)) {
            rect = rect.union(&self.remove(index));
        }
        // It may overlap some all the same. Those keep what they have, and it gets the rest.
        let mut rest = Self::new();
        if self.rest_of(rect, 0, &mut rest) && rest.count <= PARTS - self.count {
            rest.parts().iter().for_each(|&part| self.push(part));
        } else {
            self.make_one(rect);
        }
    }

    /// Finds what of `rect` lies in none of the rectangles from number `from` on, and puts it
    /// into `rest`. `false` if there is no room for it.
    fn rest_of(&self, rect: Rect, from: usize, rest: &mut Self) -> bool {
        let later = &self.parts()[from..];
        let Some(index) = later.iter().position(|part| !part.intersect(&rect).is_empty()) else {
            let fits = rest.count < PARTS;
            if fits {
                rest.push(rect);
            }
            return fits;
        };
        rect.around(&later[index]).into_iter().filter(|part| !part.is_empty()).all(|part| self.rest_of(part, from + index + 1, rest))
    }

    /// Puts a rectangle in for which there is no room any more beside the others: it becomes
    /// one with all that it overlaps, and with the one where that costs least.
    fn make_one(&mut self, rect: Rect) {
        let mut rect = rect;
        loop {
            while let Some(index) = self.parts().iter().position(|part| !part.intersect(&rect).is_empty()) {
                rect = rect.union(&self.remove(index));
            }
            if self.count < PARTS {
                self.push(rect);
                return;
            }
            let nearest = (0..self.count).min_by_key(|&index| loss(&self.parts[index], &rect)).unwrap_or(0);
            rect = rect.union(&self.remove(nearest));
        }
    }

    fn push(&mut self, rect: Rect) {
        self.parts[self.count] = rect;
        self.count += 1;
    }

    fn remove(&mut self, index: usize) -> Rect {
        let rect = self.parts[index];
        self.count -= 1;
        self.parts[index] = self.parts[self.count];
        rect
    }
}

/// Hands what can be seen of `part` to `add`, in rectangles that do not overlap: what none of
/// `covers` lies on.
pub fn seen(part: Rect, covers: impl Iterator<Item = Rect> + Clone, add: &mut impl FnMut(Rect)) {
    if part.is_empty() {
        return;
    }
    let mut others = covers;
    match others.find(|cover| !cover.intersect(&part).is_empty()) {
        Some(cover) => part.around(&cover).into_iter().for_each(|rest| seen(rest, others.clone(), add)),
        None => add(part),
    }
}

/// How many pixels one rectangle for both has that neither of them has.
fn loss(one: &Rect, other: &Rect) -> u64 {
    one.union(other).pixels() - in_either(one, other)
}

fn in_either(one: &Rect, other: &Rect) -> u64 {
    one.pixels() + other.pixels() - one.intersect(other).pixels()
}

/// Whether one rectangle is better than two: it is hardly larger, or less than a third larger
/// than what they have together.
fn are_better_as_one(one: &Rect, other: &Rect) -> bool {
    let loss = loss(one, other);
    loss <= SMALL_LOSS || 3 * loss < in_either(one, other)
}

/// Finds out what is different in a picture that comes row by row in the place of another
/// one.
///
/// Many programs draw all of their window again when a letter was typed, and the same comes
/// out in nearly all of it. That need not be painted again.
pub struct Changes<'a, const PARTS: usize> {
    damage: &'a mut Damage<PARTS>,
    /// The rows with something new that came last, as far to both sides as something was.
    band: Rect,
}

/// So many rows with nothing new between two others do not make two rectangles of them:
/// the lines of a text are not further apart.
const NEAR_ROWS: i32 = 8;

impl<'a, const PARTS: usize> Changes<'a, PARTS> {
    /// What is found is added to `damage`, all of it when this is dropped.
    pub fn new(damage: &'a mut Damage<PARTS>) -> Self {
        Self { damage, band: Rect::default() }
    }

    /// Puts `new` in the place of `old`: a part of the row `y` that begins at `x`. Rows come from
    /// the top to the bottom, and the parts of a row in any order.
    pub fn put(&mut self, x: i32, y: i32, old: &mut [u32], new: &[u32]) {
        // Most rows are the same, and all at once they are compared several pixels at a time.
        if old == new {
            return;
        }
        let differs = |(old, new): (&u32, &u32)| old != new;
        let Some(first) = old.iter().zip(new).position(differs) else {
            return;
        };
        let last = old.iter().zip(new).rposition(differs).unwrap_or(first);
        old[first..=last].copy_from_slice(&new[first..=last]);
        let here = Rect::new(x + first as i32, y, (last - first) as i32 + 1, 1);
        if !self.band.is_empty() && y > self.band.bottom() + NEAR_ROWS {
            self.damage.add(core::mem::take(&mut self.band));
        }
        self.band = self.band.union(&here);
    }
}

impl<const PARTS: usize> Drop for Changes<'_, PARTS> {
    fn drop(&mut self) {
        self.damage.add(self.band);
    }
}

#[cfg(test)]
mod tests;
