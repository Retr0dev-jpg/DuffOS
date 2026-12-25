//! Where the cards of a list stand that shows things as cards, like the disks
//! of the computer: side by side, as many as there is room for, and the
//! others below. They come in groups, each with a heading above it.
//!
//! All places are in pixels from the upper left corner of the list as it is
//! before anything is scrolled.

use alloc::vec::Vec;
use core::ops::Range;

/// How large everything is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Measures {
    /// How wide the whole list is.
    pub room: i32,
    /// How large a card is. A list that is narrower than one makes it narrower.
    pub width: i32,
    pub height: i32,
    /// Room between two cards, and at both sides of the list.
    pub gap: i32,
    pub margin: i32,
    /// Room from the top of a heading to the cards below it.
    pub heading: i32,
    /// Room above a heading.
    pub above: i32,
}

/// Which way an arrow key leads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Left,
    Right,
    Up,
    Down,
}

/// Where a group stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heading {
    /// The number of the group among those that were asked for.
    pub group: usize,
    pub top: i32,
}

/// The upper left corner of a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub x: i32,
    pub y: i32,
}

/// Cards that have their places.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cards {
    measures: Measures,
    headings: Vec<Heading>,
    places: Vec<Place>,
    /// The cards of each row.
    rows: Vec<Range<usize>>,
    bottom: i32,
}

impl Cards {
    /// Gives so many cards of each group their places. A group without any has
    /// no heading.
    pub fn new(groups: &[usize], measures: Measures) -> Self {
        let mut measures = measures;
        let room = (measures.room - 2 * measures.margin).max(0);
        measures.width = measures.width.min(room);
        let across = ((room + measures.gap) / (measures.width + measures.gap).max(1)).max(1) as usize;
        let mut cards = Self {
            measures,
            headings: Vec::new(),
            places: Vec::new(),
            rows: Vec::new(),
            bottom: 0,
        };
        for (group, &count) in groups.iter().enumerate().filter(|&(_, &count)| count > 0) {
            let top = cards.bottom + measures.above;
            cards.headings.push(Heading { group, top });
            let mut y = top + measures.heading;
            let mut left = count;
            while left > 0 {
                let here = left.min(across);
                let first = cards.places.len();
                cards.rows.push(first..first + here);
                cards.places.extend((0..here as i32).map(|column| Place {
                    x: measures.margin + column * (measures.width + measures.gap),
                    y,
                }));
                left -= here;
                y += measures.height + measures.gap;
            }
            cards.bottom = y - measures.gap;
        }
        cards
    }

    pub fn headings(&self) -> &[Heading] {
        &self.headings
    }

    /// Where each card is.
    pub fn places(&self) -> &[Place] {
        &self.places
    }

    /// How wide a card is.
    pub fn width(&self) -> i32 {
        self.measures.width
    }

    /// How high everything is together.
    pub fn height(&self) -> i32 {
        if self.places.is_empty() { 0 } else { self.bottom + self.measures.margin }
    }

    /// The card at this point.
    pub fn at(&self, x: i32, y: i32) -> Option<usize> {
        let is_there = |place: &Place| {
            (place.x..place.x + self.measures.width).contains(&x) && (place.y..place.y + self.measures.height).contains(&y)
        };
        self.places.iter().position(is_there)
    }

    /// The card that an arrow key leads to from this one: the next one or the
    /// one before, or the one below or above. It is the same one where there is
    /// no other. A shorter row is reached at its end.
    pub fn step(&self, from: usize, way: Way) -> usize {
        let Some(row) = self.rows.iter().position(|row| row.contains(&from)) else {
            return from;
        };
        let column = from - self.rows[row].start;
        let to = match way {
            Way::Left => return from.saturating_sub(1),
            Way::Right => return (from + 1).min(self.places.len() - 1),
            Way::Up => row.checked_sub(1),
            Way::Down => Some(row + 1),
        };
        match to.and_then(|row| self.rows.get(row)) {
            Some(row) => (row.start + column).min(row.end - 1),
            None => from,
        }
    }

    /// How far down the list can be scrolled that has so much room for its
    /// height.
    pub fn last_top(&self, view: i32) -> i32 {
        (self.height() - view).max(0)
    }

    /// How far down the list is scrolled at least, or at most, for this card to
    /// be seen whole, if it is scrolled so far now. The first card of a group
    /// comes with its heading.
    pub fn scrolled_to(&self, card: usize, top: i32, view: i32) -> i32 {
        let Some(place) = self.places.get(card) else {
            return top.clamp(0, self.last_top(view));
        };
        let is_first = self.headings.iter().any(|heading| heading.top + self.measures.heading == place.y);
        let from = place.y - if is_first { self.measures.heading + self.measures.above } else { self.measures.gap };
        let to = place.y + self.measures.height + self.measures.gap;
        let top = top.max(to - view).min(from);
        top.clamp(0, self.last_top(view))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MEASURES: Measures = Measures {
        room: 560,
        width: 264,
        height: 70,
        gap: 10,
        margin: 8,
        heading: 30,
        above: 10,
    };

    fn places(cards: &Cards) -> Vec<(i32, i32)> {
        cards.places().iter().map(|place| (place.x, place.y)).collect()
    }

    #[test]
    fn two_groups_stand_below_each_other() {
        let cards = Cards::new(&[3, 1], MEASURES);
        assert_eq!(cards.headings(), [Heading { group: 0, top: 10 }, Heading { group: 1, top: 200 }]);
        assert_eq!(places(&cards), [(8, 40), (282, 40), (8, 120), (8, 230)]);
        assert_eq!(cards.height(), 308);
        // A group without a card has no heading, and takes no room.
        let cards = Cards::new(&[0, 2], MEASURES);
        assert_eq!(cards.headings(), [Heading { group: 1, top: 10 }]);
        assert_eq!(places(&cards), [(8, 40), (282, 40)]);
        assert_eq!(Cards::new(&[0, 0], MEASURES).height(), 0);
        assert_eq!(Cards::new(&[], MEASURES).places(), []);
    }

    #[test]
    fn a_narrow_list_has_one_column_and_narrow_cards() {
        let cards = Cards::new(&[2], Measures { room: 555, ..MEASURES });
        assert_eq!((cards.width(), places(&cards)), (264, alloc::vec![(8, 40), (282, 40)]));
        let cards = Cards::new(&[2], Measures { room: 553, ..MEASURES });
        assert_eq!((cards.width(), places(&cards)), (264, alloc::vec![(8, 40), (8, 120)]));
        let cards = Cards::new(&[2], Measures { room: 200, ..MEASURES });
        assert_eq!((cards.width(), places(&cards)), (184, alloc::vec![(8, 40), (8, 120)]));
        // Without any room nothing is divided by zero.
        for room in [-5, 0, 16] {
            assert_eq!(Cards::new(&[2], Measures { room, gap: 0, ..MEASURES }).width(), 0);
        }
    }

    #[test]
    fn a_point_is_on_a_card_or_on_none() {
        let cards = Cards::new(&[3, 1], MEASURES);
        for (point, card) in [
            ((8, 40), Some(0)),
            ((271, 109), Some(0)),
            ((272, 109), None),
            ((282, 40), Some(1)),
            ((8, 110), None),
            ((100, 125), Some(2)),
            ((300, 125), None),
            ((8, 230), Some(3)),
            ((0, 0), None),
        ] {
            assert_eq!(cards.at(point.0, point.1), card, "{point:?}");
        }
    }

    #[test]
    fn the_arrow_keys_reach_every_card() {
        // 0 1 / 2 / 3 4 / 5
        let cards = Cards::new(&[3, 3], MEASURES);
        for (from, left, right, up, down) in
            [(0, 0, 1, 0, 2), (1, 0, 2, 1, 2), (2, 1, 3, 0, 3), (3, 2, 4, 2, 5), (4, 3, 5, 2, 5), (5, 4, 5, 3, 5)]
        {
            let steps = [Way::Left, Way::Right, Way::Up, Way::Down].map(|way| cards.step(from, way));
            assert_eq!(steps, [left, right, up, down], "from {from}");
        }
        assert_eq!(cards.step(6, Way::Up), 6);
    }

    #[test]
    fn a_card_is_brought_into_view_with_its_heading() {
        let cards = Cards::new(&[3, 1], MEASURES);
        // Everything has room.
        assert_eq!((cards.last_top(400), cards.scrolled_to(3, 0, 400)), (0, 0));
        // 308 pixels in 150: the last card, back up, and one that is seen already.
        assert_eq!(cards.last_top(150), 158);
        assert_eq!(cards.scrolled_to(3, 0, 150), 158);
        assert_eq!(cards.scrolled_to(2, 158, 150), 110);
        assert_eq!(cards.scrolled_to(2, 60, 150), 60);
        assert_eq!(cards.scrolled_to(1, 158, 150), 0);
        // One that is not there any more moves nothing further than it goes.
        assert_eq!(cards.scrolled_to(9, 500, 150), 158);
    }
}
