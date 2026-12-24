//! How the windows of a program stand when they are shown small above its button on the
//! taskbar: each on a card, the cards beside each other, and in several rows if there are
//! more of them than fit into one.
//!
//! All of them are on the screen, however many there are. So the cards get narrower first,
//! then there are more rows, and what is left to give way then is their height.

use crate::rect::Rect;

/// Width of a card when there is room for it.
const WIDTH: i32 = 208;
/// The narrowest a card gets when many windows share the width of the screen.
const MIN_WIDTH: i32 = 88;
/// Height of a card when there is room for it.
const HEIGHT: i32 = 162;
/// The lowest a card gets when many rows share the height of the screen: a title, and some
/// of a picture.
const MIN_HEIGHT: i32 = 54;
/// Space between two cards.
const GAP: i32 = 4;

/// The places of cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cards {
    columns: i32,
    rows: i32,
    /// Width and height of a card.
    pub card: (i32, i32),
}

impl Cards {
    /// The places of `count` cards that have `room` together: a width and a height.
    pub fn new(count: usize, room: (i32, i32)) -> Self {
        let count = i32::try_from(count).unwrap_or(i32::MAX).max(1);
        let columns = ((room.0 + GAP) / (MIN_WIDTH + GAP)).clamp(1, count);
        let rows = (count - 1) / columns + 1;
        let shared = |room: i32, by: i32| (room + GAP) / by - GAP;
        let card = (shared(room.0, columns).clamp(MIN_WIDTH, WIDTH), shared(room.1, rows).clamp(MIN_HEIGHT, HEIGHT));
        Self { columns, rows, card }
    }

    /// Width and height of all of them together.
    pub fn size(&self) -> (i32, i32) {
        (self.columns * (self.card.0 + GAP) - GAP, self.rows * (self.card.1 + GAP) - GAP)
    }

    /// The place of the card number `index`, seen from the corner of the first one.
    pub fn place(&self, index: usize) -> Rect {
        let index = index as i32;
        let (row, column) = (index / self.columns, index % self.columns);
        Rect::new(column * (self.card.0 + GAP), row * (self.card.1 + GAP), self.card.0, self.card.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As many windows as there can be: 12 main windows and 24 besides.
    const MOST: usize = 36;

    /// The room on a screen of this size: what is above the taskbar, without a border around
    /// the panel and one in it.
    fn on(width: i32, height: i32) -> (i32, i32) {
        (width - 32, height - 44 - 32)
    }

    #[test]
    fn few_cards_stand_beside_each_other_as_large_as_they_can_be() {
        let two = Cards::new(2, on(1280, 800));
        assert_eq!((two.card, two.size()), ((WIDTH, HEIGHT), (2 * WIDTH + GAP, HEIGHT)));
        assert_eq!(two.place(1), Rect::new(WIDTH + GAP, 0, WIDTH, HEIGHT));
        // The narrower they are the more there are, up to where they begin another row.
        let six = Cards::new(6, on(640, 480));
        assert_eq!((six.card, six.size().1), ((98, HEIGHT), HEIGHT));
        let seven = Cards::new(7, on(640, 480));
        assert_eq!((seven.card, seven.size().1), ((98, HEIGHT), 2 * HEIGHT + GAP));
        assert_eq!(seven.place(6), Rect::new(0, HEIGHT + GAP, 98, HEIGHT));
    }

    #[test]
    fn all_cards_are_on_the_screen_and_none_lies_on_another() {
        for room in [on(640, 480), on(800, 600), on(1024, 768), on(1280, 800), on(1920, 1080)] {
            for count in 1..=MOST {
                let cards = Cards::new(count, room);
                let (width, height) = cards.size();
                assert!(width <= room.0 && height <= room.1, "{count} in {room:?}: {width}x{height}");
                let all = Rect::new(0, 0, width, height);
                for index in 0..count {
                    let place = cards.place(index);
                    assert_eq!(place.intersect(&all), place, "{index} of {count} in {room:?}");
                    assert!((0..index).all(|other| cards.place(other).intersect(&place).is_empty()));
                }
            }
        }
    }

    #[test]
    fn no_cards_and_no_room_are_no_trouble() {
        for room in [(0, 0), (-50, -50), (1, 5000)] {
            for count in [0, 1, 5] {
                let cards = Cards::new(count, room);
                assert!(cards.card.0 >= MIN_WIDTH && cards.card.1 >= MIN_HEIGHT);
                assert!(cards.size().0 > 0 && cards.size().1 > 0);
            }
        }
    }
}
