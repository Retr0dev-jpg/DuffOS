//! Where the items of a menu are, one below the other, and which of them show.
//!
//! As long as there is room every item shows. The items of a menu that is too long
//! for the screen are closer together, and if that is not enough either, they
//! move below the pointer: a menu then has an arrow above them and one below. What stands
//! at the end of a menu can be kept out of that, its foot: in the list of programs that is what
//! somebody does who goes away, and it is there whatever was installed.
//!
//! All of this is worked out from the items each time it is asked for. A menu has to open where there is no
//! memory for a list of places.

use crate::menu::MenuItem;

/// Blank space above the first and below the last item.
pub const EDGE: i32 = 5;
const ITEM_HEIGHT: i32 = 28;
/// The least height of an item, for a menu that is too long for the screen otherwise: that of
/// its icon, and a little more.
const LEAST_ITEM_HEIGHT: i32 = 18;
pub const SEPARATOR_HEIGHT: i32 = 9;
/// Height of an arrow above or below items that can be moved.
pub const ARROW_HEIGHT: i32 = 14;
/// How many items one notch of the wheel moves the others by.
const ITEMS_A_NOTCH: i32 = 3;

/// Where an item is, counted from the upper edge of its menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub index: usize,
    pub top: i32,
    pub height: i32,
}

impl Row {
    fn bottom(&self) -> i32 {
        self.top + self.height
    }
}

/// What the mark of a menu does when a key is pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    /// To the next item, and from the last one to the first.
    Next,
    Previous,
    First,
    Last,
    /// As far as one sees at once. A page ends where the items end that can be moved, so
    /// that none of them is passed over unseen.
    PageDown,
    PageUp,
    /// To the next item that begins with this letter, and round.
    Letter(char),
}

/// The places of the items of a menu. What is said of its items holds for those that it was made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rows {
    height: i32,
    item_height: i32,
    /// The items before this one can be moved, if there is no room for all of them; from
    /// this one on they always show.
    foot: usize,
    /// Where the part of the menu begins in which the items before the foot are seen, and how high it is.
    top: i32,
    view: i32,
    /// Height of these items together, and how far they are moved up.
    length: i32,
    offset: i32,
}

impl Rows {
    /// The places of these items in a menu that is `room` high at the most. The last `foot` of them
    /// always show, if there is room for anything else beside them.
    pub fn new(items: &[MenuItem], foot: usize, room: i32) -> Self {
        let separators = items.iter().filter(|item| item.separator).count() as i32;
        let others = (items.len() as i32 - separators).max(1);
        let item_height = (room - 2 * EDGE - separators * SEPARATOR_HEIGHT) / others;
        let item_height = item_height.clamp(LEAST_ITEM_HEIGHT, ITEM_HEIGHT);
        let length_of = |items: &[MenuItem]| items.iter().map(|item| height_of(item, item_height)).sum::<i32>();
        let (length, count) = (length_of(items), items.len());
        if 2 * EDGE + length <= room {
            return Self { height: 2 * EDGE + length, item_height, foot: count, top: EDGE, view: length, length, offset: 0 };
        }
        let beside = |foot: usize| room - 2 * (EDGE + ARROW_HEIGHT) - length_of(&items[foot..]);
        let foot = Some(count.saturating_sub(foot)).filter(|&foot| beside(foot) >= item_height).unwrap_or(count);
        let view = beside(foot).max(item_height);
        let below = length_of(&items[foot..]);
        Self {
            height: 2 * (EDGE + ARROW_HEIGHT) + view + below,
            item_height,
            foot,
            top: EDGE + ARROW_HEIGHT,
            view,
            length: length - below,
            offset: 0,
        }
    }

    /// Height of the menu.
    pub fn height(&self) -> i32 {
        self.height
    }

    /// Whether there is room for a part of the items only: then they can be moved, and there are arrows.
    pub fn is_cut(&self) -> bool {
        self.length > self.view
    }

    /// Whether items are hidden above those that are seen, and below them.
    pub fn hidden(&self) -> (bool, bool) {
        (self.offset > 0, self.offset < self.length - self.view)
    }

    /// The part of the menu in which the items are seen that can be moved: where it begins, and its height. The
    /// arrows are right above it and right below.
    pub fn view(&self) -> (i32, i32) {
        (self.top, self.view)
    }

    /// Whether this item is one of those that can be moved.
    pub fn is_moved(&self, index: usize) -> bool {
        index < self.foot
    }

    /// Where each item is, also those that do not show.
    pub fn rows<'a>(&self, items: &'a [MenuItem]) -> impl Iterator<Item = Row> + use<'a> {
        let Self { item_height, foot, .. } = *self;
        let below = if self.is_cut() { self.top + self.view + ARROW_HEIGHT } else { self.top + self.length };
        let mut top = self.top - self.offset;
        items.iter().enumerate().map(move |(index, item)| {
            if index == foot {
                top = below;
            }
            let row = Row { index, top, height: height_of(item, item_height) };
            top = row.bottom();
            row
        })
    }

    /// Whether an item shows, all of it or a part.
    pub fn shows(&self, row: &Row) -> bool {
        !self.is_moved(row.index) || (row.bottom() > self.top && row.top < self.top + self.view)
    }

    /// Whether all of an item shows.
    pub fn is_whole(&self, row: &Row) -> bool {
        !self.is_moved(row.index) || (row.top >= self.top && row.bottom() <= self.top + self.view)
    }

    /// The item so far below the upper edge of the menu that can be chosen.
    pub fn item_at(&self, items: &[MenuItem], y: i32) -> Option<usize> {
        let is_seen = |row: &Row| !self.is_moved(row.index) || (self.top..self.top + self.view).contains(&y);
        let row = self.rows(items).find(|row| (row.top..row.bottom()).contains(&y) && is_seen(row))?;
        items[row.index].selectable().then_some(row.index)
    }

    /// The arrow so far below the upper edge of the menu: `true` for the one that says that
    /// there is more below.
    pub fn arrow_at(&self, y: i32) -> Option<bool> {
        let bottom = self.top + self.view;
        if !self.is_cut() {
            None
        } else if (self.top - ARROW_HEIGHT..self.top).contains(&y) {
            Some(false)
        } else {
            (bottom..bottom + ARROW_HEIGHT).contains(&y).then_some(true)
        }
    }

    /// Moves the items so that they are `offset` up, as far as there are any. Returns whether anything has moved.
    fn move_to(&mut self, offset: i32) -> bool {
        let before = self.offset;
        self.offset = offset.min(self.length - self.view).max(0);
        self.offset != before
    }

    /// Moves the items by so many notches of the wheel; more than none shows what is below.
    pub fn turn(&mut self, notches: i32) -> bool {
        self.move_to(self.offset + notches * ITEMS_A_NOTCH * self.item_height)
    }

    /// Moves the items as far as one sees at once, but for one of them.
    pub fn turn_page(&mut self, down: bool) -> bool {
        let page = (self.view - self.item_height).max(self.item_height);
        self.move_to(if down { self.offset + page } else { self.offset - page })
    }

    /// Moves the items as little as it takes for all of this one to show.
    pub fn bring(&mut self, items: &[MenuItem], index: usize) -> bool {
        match self.rows(items).nth(index).filter(|row| !self.is_whole(row)) {
            Some(row) if row.top < self.top => self.move_to(self.offset + row.top - self.top),
            Some(row) => self.move_to(self.offset + row.bottom() - self.top - self.view),
            None => false,
        }
    }

    /// The item that the mark is on after a key, if it was on `marked` before. `None` if it stays.
    pub fn after(&self, items: &[MenuItem], marked: Option<usize>, wish: Move) -> Option<usize> {
        let count = items.len();
        let can_be = |index: &usize| items[*index].selectable();
        let first = || (0..count).find(can_be);
        let last = || (0..count).rev().find(can_be);
        // Without a mark a key begins with what is seen, not with what is hidden above it.
        let seen_or_below = || self.rows(items).skip_while(|row| !self.is_whole(row)).map(|row| row.index);
        let first_seen = || seen_or_below().find(can_be).or_else(first);
        // Whether two items and all that lies between them can be seen at once.
        let is_a_page = |upper: usize, lower: usize| {
            let ends = self.rows(items).nth(upper).zip(self.rows(items).nth(lower));
            ends.is_some_and(|(upper, lower)| lower.bottom() - upper.top <= self.view)
        };
        match (wish, marked) {
            (Move::Next | Move::PageDown, None) => first_seen(),
            (Move::Previous | Move::PageUp, None) => last(),
            (Move::First, _) => first(),
            (Move::Last, _) => last(),
            (Move::Next, Some(at)) => (at + 1..count).chain(0..count).find(can_be),
            (Move::Previous, Some(at)) => (0..at).rev().chain((0..count).rev()).find(can_be),
            // At least to the next one, however much lies between.
            (Move::PageDown, Some(at)) => {
                let below = || (at + 1..self.foot).filter(can_be);
                below().take_while(|&index| is_a_page(at, index)).last().or_else(|| below().next()).or_else(last)
            }
            // From the foot a page goes to the last of the others.
            (Move::PageUp, Some(at)) => {
                let above = || (0..at.min(self.foot)).rev().filter(can_be);
                let is_a_page = |index: &usize| self.is_moved(at) && is_a_page(*index, at);
                above().take_while(is_a_page).last().or_else(|| above().next()).or_else(first)
            }
            (Move::Letter(letter), _) => {
                let begins = |index: &usize| {
                    let first = items[*index].label.chars().next();
                    first.is_some_and(|first| first.to_lowercase().eq(letter.to_lowercase()))
                };
                let from = marked.map_or(0, |at| at + 1);
                (from..count).chain(0..from.min(count)).filter(can_be).find(begins)
            }
        }
    }
}

/// The height of an item, or of the line between two groups, in a menu whose items are
/// `item_height` high.
fn height_of(item: &MenuItem, item_height: i32) -> i32 {
    if item.separator { SEPARATOR_HEIGHT } else { item_height }
}

#[cfg(test)]
mod tests {
    use alloc::format;
    use alloc::vec::Vec;

    use super::*;

    /// The Menu of a computer with so many programs besides the tools of the system, and the size of its foot.
    fn programs(count: usize, users: bool) -> (Vec<MenuItem>, usize) {
        let mut items: Vec<MenuItem> = (0..count).map(|number| MenuItem::new(number as u16, &format!("P{number}"))).collect();
        items.push(MenuItem::separator());
        items.extend((0..7).map(|number| MenuItem::new(number, &format!("Tool {number}"))));
        let foot = items.len();
        items.push(MenuItem::separator());
        if users {
            items.extend([MenuItem::new(0, "Lock"), MenuItem::new(0, "Sign out")]);
        }
        items.extend([MenuItem::new(0, "Restart"), MenuItem::new(0, "Shut down")]);
        let foot = items.len() - foot;
        (items, foot)
    }

    /// Goes through the menu in every place it can be moved to, and holds each against what a menu promises.
    fn walk(items: &[MenuItem], foot: usize, room: i32) -> Rows {
        let first = Rows::new(items, foot, room);
        let mut rows = first;
        let mut seen = Vec::new();
        for offset in 0..=(rows.length - rows.view).max(0) {
            rows.move_to(offset);
            assert_eq!(rows.offset, offset);
            let shown: Vec<Row> = rows.rows(items).filter(|row| rows.is_whole(row)).collect();
            // One below the other, none over another or over an arrow, and all of them in the menu.
            assert!(shown.windows(2).all(|two| two[0].bottom() <= two[1].top), "{shown:?}");
            assert!(shown.iter().all(|row| row.top >= EDGE && row.bottom() <= rows.height() - EDGE));
            for row in &shown {
                for y in row.top..row.bottom() {
                    assert_eq!(rows.arrow_at(y), None);
                    assert_eq!(rows.item_at(items, y), items[row.index].selectable().then_some(row.index));
                }
                seen.push(row.index);
            }
            // What stands in the foot shows wherever the others are.
            assert!((rows.foot..items.len()).all(|index| shown.iter().any(|row| row.index == index)));
            assert_eq!(rows.hidden(), (offset > 0, offset < rows.length - rows.view));
            // A point is on an arrow, on an item or on nothing, and never on what is hidden.
            for y in 0..rows.height() {
                if let Some(index) = rows.item_at(items, y) {
                    let row = rows.rows(items).nth(index).unwrap();
                    assert!(rows.shows(&row) && (row.top..row.bottom()).contains(&y) && rows.arrow_at(y).is_none());
                }
            }
        }
        assert!(!rows.move_to(rows.offset + 1000) && rows.move_to(0) == rows.is_cut());
        assert_eq!(rows, first);
        // Every item can be brought into sight.
        assert!((0..items.len()).all(|index| seen.contains(&index)));
        rows
    }

    #[test]
    fn as_long_as_there_is_room_every_item_shows() {
        // What a screen of 640x480 has for a menu, and one of 800x600 and of 1280x800.
        for (room, programs_with_users) in [(432, 11), (552, 18), (748, 29)] {
            for count in 0..=programs_with_users {
                let (items, foot) = programs(count, true);
                let rows = walk(&items, foot, room);
                assert!(!rows.is_cut(), "{count} programs in {room}");
                assert!((LEAST_ITEM_HEIGHT..=ITEM_HEIGHT).contains(&rows.item_height));
                assert!(rows.height() <= room);
                assert_eq!(rows.arrow_at(EDGE), None);
                assert_eq!(rows, Rows::new(&items, 0, room), "the foot of a menu that is not cut");
            }
            let (items, foot) = programs(programs_with_users + 1, true);
            assert!(walk(&items, foot, room).is_cut(), "{room}");
        }
        // The six programs of the system, without users: as high as an item is at its best.
        let (items, foot) = programs(6, false);
        let rows = Rows::new(&items, foot, 748);
        assert_eq!((rows.item_height, rows.height()), (ITEM_HEIGHT, 10 + 15 * 28 + 2 * 9));
        // At 640x480 they are closer together.
        assert_eq!(Rows::new(&items, foot, 432).item_height, 26);
    }

    #[test]
    fn what_stands_at_the_foot_is_always_there() {
        for users in [false, true] {
            for count in [16, 40, 300] {
                let (items, foot) = programs(count, users);
                let mut rows = walk(&items, foot, 432);
                assert!(rows.is_cut());
                assert_eq!(rows.height(), 432);
                let last = items.len() - 1;
                let place = rows.rows(&items).nth(last).unwrap();
                assert_eq!(place.bottom(), 432 - EDGE);
                rows.turn(5);
                assert_eq!(rows.rows(&items).nth(last), Some(place));
                assert_eq!(rows.item_at(&items, place.top), Some(last));
            }
        }
    }

    #[test]
    fn a_menu_without_a_foot_moves_as_a_whole() {
        let items: Vec<MenuItem> = (0..64).map(|id| MenuItem::new(id, "x")).collect();
        let rows = walk(&items, 0, 432);
        assert!(rows.is_cut() && rows.height() == 432);
        // A foot that leaves no room for anything else is none; and a menu is never without an item in sight.
        assert_eq!(Rows::new(&items, 40, 432), rows);
        for room in [-20, 0, 10, 60] {
            let rows = walk(&items, 3, room);
            assert!(rows.view >= rows.item_height);
        }
        assert_eq!(Rows::new(&[], 0, 432).height(), 2 * EDGE);
    }

    #[test]
    fn the_wheel_and_the_arrows_move_the_items() {
        let (items, foot) = programs(16, true);
        let mut rows = Rows::new(&items, foot, 432);
        assert_eq!(rows.hidden(), (false, true));
        assert!(!rows.turn(-1) && !rows.turn_page(false));
        assert!(rows.turn(1));
        assert_eq!(rows.offset, 3 * LEAST_ITEM_HEIGHT);
        assert_eq!(rows.hidden(), (true, true));
        assert!(rows.turn(100) && !rows.turn(1) && !rows.turn_page(true));
        assert_eq!(rows.hidden(), (true, false));
        assert!(rows.turn(-100) && rows.offset == 0);
        // Page by page nothing is passed over: the last item that was seen is the first one now.
        let (items, foot) = programs(100, true);
        let mut rows = Rows::new(&items, foot, 432);
        loop {
            let before = rows.rows(&items).filter(|row| rows.is_moved(row.index) && rows.is_whole(row)).last().unwrap();
            if !rows.turn_page(true) {
                break;
            }
            assert!(rows.shows(&rows.rows(&items).nth(before.index).unwrap()));
        }
        assert!(!rows.hidden().1);
        // The arrows are above and below the items that move, and nowhere else.
        let (top, view) = rows.view();
        assert_eq!((rows.arrow_at(top - 1), rows.arrow_at(top), rows.arrow_at(top + view)), (Some(false), None, Some(true)));
        assert_eq!((rows.arrow_at(EDGE - 1), rows.arrow_at(top + view + ARROW_HEIGHT)), (None, None));
    }

    /// Presses a key, and brings what is marked then into sight.
    fn press(rows: &mut Rows, items: &[MenuItem], marked: &mut Option<usize>, wish: Move) -> usize {
        if let Some(index) = rows.after(items, *marked, wish) {
            rows.bring(items, index);
            let row = rows.rows(items).nth(index).unwrap();
            assert!(rows.is_whole(&row) && items[index].selectable());
            *marked = Some(index);
        }
        marked.unwrap()
    }

    #[test]
    fn the_keys_reach_every_item_and_what_is_marked_shows() {
        for (count, users) in [(6, false), (16, true), (300, true)] {
            let (items, foot) = programs(count, users);
            let all: Vec<usize> = (0..items.len()).filter(|&index| items[index].selectable()).collect();
            let mut rows = Rows::new(&items, foot, 432);
            let mut marked = None;
            let down: Vec<usize> = all.iter().map(|_| press(&mut rows, &items, &mut marked, Move::Next)).collect();
            assert_eq!(down, all);
            // Round, in both directions.
            assert_eq!(press(&mut rows, &items, &mut marked, Move::Next), all[0]);
            let up: Vec<usize> = all.iter().map(|_| press(&mut rows, &items, &mut marked, Move::Previous)).collect();
            assert!(up.iter().eq(all.iter().rev()));
            assert_eq!(press(&mut rows, &items, &mut marked, Move::Last), items.len() - 1);
            assert_eq!(press(&mut rows, &items, &mut marked, Move::First), 0);
            // Without a mark the first and the last are where the arrows begin.
            assert_eq!(rows.after(&items, None, Move::Next), Some(0));
            assert_eq!(rows.after(&items, None, Move::Previous), Some(items.len() - 1));
        }
        // What is hidden above is not where a key begins.
        let (items, foot) = programs(16, true);
        let mut rows = Rows::new(&items, foot, 432);
        rows.turn(1);
        assert_eq!(rows.after(&items, None, Move::Next), Some(3));
        // Nothing to choose, and nothing at all.
        let lines = [MenuItem::separator(), MenuItem::new(1, "x").enabled(false)];
        for items in [&lines[..], &[]] {
            let rows = Rows::new(items, 0, 432);
            for wish in [Move::Next, Move::Previous, Move::First, Move::Last, Move::PageDown, Move::PageUp, Move::Letter('x')] {
                assert_eq!(rows.after(items, None, wish), None);
            }
        }
    }

    #[test]
    fn a_page_ends_where_the_programs_end() {
        // In a menu that is not cut that is from one end to the other.
        let (items, foot) = programs(6, false);
        let (mut rows, mut marked) = (Rows::new(&items, foot, 748), None);
        assert_eq!(press(&mut rows, &items, &mut marked, Move::PageDown), 0);
        assert_eq!(press(&mut rows, &items, &mut marked, Move::PageDown), items.len() - 1);
        assert_eq!(press(&mut rows, &items, &mut marked, Move::PageDown), items.len() - 1);
        assert_eq!(press(&mut rows, &items, &mut marked, Move::PageUp), 0);
        assert_eq!(press(&mut rows, &items, &mut marked, Move::PageUp), 0);

        let (items, foot) = programs(100, true);
        let last = items.len() - foot - 1;
        let (mut rows, mut marked) = (Rows::new(&items, foot, 432), Some(0));
        let mut before = 0;
        while before != last {
            let was_seen: Vec<usize> = rows.rows(&items).filter(|row| rows.is_whole(row)).map(|row| row.index).collect();
            let now = press(&mut rows, &items, &mut marked, Move::PageDown);
            assert!(now > before && now <= last);
            // Nothing between two pages is passed over unseen.
            let is_seen = |index: usize| rows.is_whole(&rows.rows(&items).nth(index).unwrap());
            assert!((before..=now).all(|index| was_seen.contains(&index) || is_seen(index)), "{before} to {now}");
            before = now;
        }
        assert_eq!(press(&mut rows, &items, &mut marked, Move::PageDown), items.len() - 1);
        assert_eq!(press(&mut rows, &items, &mut marked, Move::PageUp), last);
        assert!(press(&mut rows, &items, &mut marked, Move::PageUp) < last);
        let mut pages = 0;
        while press(&mut rows, &items, &mut marked, Move::PageUp) != 0 {
            pages += 1;
            assert!(pages < 20);
        }
    }

    /// Goes from one end of a menu to the other with a key for pages, and holds that all that can be chosen was seen on the way.
    fn leaf(items: &[MenuItem], mut rows: Rows, wish: Move) -> Vec<usize> {
        let ends = if wish == Move::PageDown { (Move::First, Move::Last) } else { (Move::Last, Move::First) };
        let mut marked = None;
        let mut way = alloc::vec![press(&mut rows, items, &mut marked, ends.0)];
        let whole = |rows: &Rows| -> Vec<usize> { rows.rows(items).filter(|row| rows.is_whole(row)).map(|row| row.index).collect() };
        while Some(way[way.len() - 1]) != rows.after(items, None, ends.1) {
            let (from, was_seen) = (way[way.len() - 1], whole(&rows));
            let to = press(&mut rows, items, &mut marked, wish);
            assert!(if wish == Move::PageDown { to > from } else { to < from }, "{wish:?} from {from} to {to}");
            let is_seen = whole(&rows);
            let mut between = (from.min(to)..=from.max(to)).filter(|&index| items[index].selectable());
            assert!(between.all(|index| was_seen.contains(&index) || is_seen.contains(&index)), "{wish:?} from {from} to {to}");
            way.push(to);
        }
        way
    }

    #[test]
    fn a_page_is_what_one_sees_also_between_lines_and_what_cannot_be_chosen() {
        // The menu of a program: of every five items one is a line and two are grey.
        let item = |number: u16| match number % 5 {
            1 => MenuItem::separator(),
            2 | 3 => MenuItem::new(number, "grey").enabled(false),
            _ => MenuItem::new(number, "x"),
        };
        let items: Vec<MenuItem> = (0..64).map(item).collect();
        for foot in [0, 6] {
            let rows = Rows::new(&items, foot, 432);
            assert!(rows.is_cut());
            let (down, up) = (leaf(&items, rows, Move::PageDown), leaf(&items, rows, Move::PageUp));
            assert!((3..12).contains(&down.len()) && (3..12).contains(&up.len()), "{down:?} {up:?}");
        }
        // More than a page of grey ones: a key goes to what is behind them, and is never without an answer.
        let items: Vec<MenuItem> = (0..64).map(|number| MenuItem::new(number, "x").enabled(number % 63 == 0)).collect();
        let rows = Rows::new(&items, 0, 432);
        assert_eq!((leaf(&items, rows, Move::PageDown), leaf(&items, rows, Move::PageUp)), (alloc::vec![0, 63], alloc::vec![63, 0]));
        let mut turned = rows;
        turned.turn(1);
        for wish in [Move::Next, Move::PageDown, Move::Previous, Move::PageUp] {
            assert_eq!(turned.after(&items, None, wish), Some(63));
        }
        turned.turn(100);
        let items: Vec<MenuItem> = (0..64).map(|number| MenuItem::new(number, "x").enabled(number == 0)).collect();
        assert_eq!(turned.after(&items, None, Move::Next), Some(0));
    }

    #[test]
    fn a_letter_goes_to_the_next_item_that_begins_with_it() {
        let labels = ["Notepad", "Camera", "Copies", "", "\u{c8}re", "Clock"];
        let mut items: Vec<MenuItem> = labels.iter().map(|label| MenuItem::new(0, label)).collect();
        items.insert(2, MenuItem::separator());
        items.push(MenuItem::new(0, "Closed").enabled(false));
        let rows = Rows::new(&items, 0, 432);
        let from = |marked, letter| rows.after(&items, marked, Move::Letter(letter));
        assert_eq!([None, Some(1), Some(3), Some(6)].map(|marked| from(marked, 'c')), [Some(1), Some(3), Some(6), Some(1)]);
        assert_eq!((from(Some(0), 'C'), from(Some(0), 'n'), from(Some(6), '\u{e8}')), (Some(1), Some(0), Some(5)));
        assert_eq!((from(None, 'x'), from(Some(2), 'x')), (None, None));
    }
}
