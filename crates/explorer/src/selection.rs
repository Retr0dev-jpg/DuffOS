//! What is chosen among the things a view shows.
//!
//! A view shows things in an order: a list its rows from the top, a grid
//! its icons in the order it counts its cells. The things are named here by
//! their numbers in that order. A [`Selection`] is three things:
//!
//! * the set of the things that are chosen: what Cut, Copy, Delete and the
//!   others act on;
//! * the mark: the thing the keys move from. Mostly it is the thing that
//!   was chosen last, but Ctrl and the arrow keys move it without choosing
//!   anything;
//! * the thing a Shift starts from: Shift and a click, or Shift and an
//!   arrow key, choose everything from there to the mark.
//!
//! The view says what the mouse and the keys did, in its own numbers, and
//! reads back what is chosen. When the view was read again and its things
//! have other numbers, [`Selection::carried`] takes what was chosen along.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// The names of chosen things that [`Selection::describe`] spells out; of
/// more than that it says how many there are.
const NAMED: usize = 12;

/// What is chosen in a view, by the numbers the things have in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    /// The chosen things, the lowest number first.
    chosen: Vec<usize>,
    /// The thing the keys move from.
    mark: Option<usize>,
    /// The thing a Shift starts from.
    anchor: Option<usize>,
}

impl Selection {
    /// Nothing chosen, and no mark.
    pub const fn new() -> Self {
        Self {
            chosen: Vec::new(),
            mark: None,
            anchor: None,
        }
    }

    /// The chosen things, the lowest number first.
    pub fn chosen(&self) -> &[usize] {
        &self.chosen
    }

    pub fn is_chosen(&self, index: usize) -> bool {
        self.chosen.binary_search(&index).is_ok()
    }

    /// How many things are chosen.
    pub fn count(&self) -> usize {
        self.chosen.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chosen.is_empty()
    }

    /// The thing the keys move from.
    pub fn mark(&self) -> Option<usize> {
        self.mark
    }

    /// The chosen thing, if exactly one is chosen: what an action for one
    /// thing, such as giving it another name, acts on.
    pub fn single(&self) -> Option<usize> {
        match self.chosen.as_slice() {
            [one] => Some(*one),
            _ => None,
        }
    }

    /// Chooses nothing, and forgets the mark: Escape, or a click where
    /// nothing is.
    pub fn clear(&mut self) {
        *self = Self::new();
    }

    /// Chooses one thing alone: a click on it, or an arrow key that came to
    /// it.
    pub fn only(&mut self, index: usize) {
        self.chosen.clear();
        self.chosen.push(index);
        self.mark = Some(index);
        self.anchor = Some(index);
    }

    /// Takes one thing in, or out if it is chosen, and leaves the others:
    /// Ctrl and a click. The mark goes there, and a Shift starts from
    /// there afterwards.
    pub fn toggle(&mut self, index: usize) {
        match self.chosen.binary_search(&index) {
            Ok(at) => {
                self.chosen.remove(at);
            }
            Err(at) => self.chosen.insert(at, index),
        }
        self.mark = Some(index);
        self.anchor = Some(index);
    }

    /// Chooses everything from where the Shift starts to `index`, and
    /// nothing else: Shift and a click, or Shift and an arrow key that came
    /// to `index`. The Shift starts from the thing that was chosen or
    /// marked last; with neither, from `index` itself.
    pub fn extend(&mut self, index: usize) {
        let anchor = self.anchor.or(self.mark).unwrap_or(index);
        self.anchor = Some(anchor);
        self.chosen = (anchor.min(index)..=anchor.max(index)).collect();
        self.mark = Some(index);
    }

    /// Moves the mark and leaves what is chosen: Ctrl and an arrow key.
    pub fn mark_at(&mut self, index: usize) {
        self.mark = Some(index);
    }

    /// Takes the marked thing in, or out: the space bar. Returns `false`
    /// if nothing is marked.
    pub fn toggle_mark(&mut self) -> bool {
        match self.mark {
            Some(mark) => {
                self.toggle(mark);
                true
            }
            None => false,
        }
    }

    /// Chooses all `count` things of the view: Ctrl+A. The mark stays
    /// where it is.
    pub fn all(&mut self, count: usize) {
        self.chosen = (0..count).collect();
        self.anchor = self.chosen.first().copied();
        if self.chosen.is_empty() {
            self.mark = None;
        }
    }

    /// Chooses exactly these things: what a frame drawn with the mouse
    /// touches, or what was just put into the view. The mark goes to the
    /// last of them, and a Shift starts from the first.
    pub fn set(&mut self, indices: &[usize]) {
        self.chosen = indices.to_vec();
        self.chosen.sort_unstable();
        self.chosen.dedup();
        self.mark = self.chosen.last().copied();
        self.anchor = self.chosen.first().copied();
    }

    /// Adds these things to what is chosen: a frame drawn while Ctrl is
    /// held. The mark goes to the last of them.
    pub fn add(&mut self, indices: &[usize]) {
        if indices.is_empty() {
            return;
        }
        self.chosen.extend_from_slice(indices);
        self.chosen.sort_unstable();
        self.chosen.dedup();
        self.mark = indices.iter().copied().max();
        self.anchor = indices.iter().copied().min();
    }

    /// Where a step of `delta` things from the mark leads in a view of
    /// `count` things that stand in one line, such as the rows of a list:
    /// not past either end. With no mark, the first step down goes to the
    /// first thing and the first step up to the last one. `None` in an
    /// empty view.
    pub fn step(&self, delta: isize, count: usize) -> Option<usize> {
        let last = count.checked_sub(1)?;
        Some(match self.mark {
            Some(mark) => mark.saturating_add_signed(delta).min(last),
            None if delta < 0 => last,
            None => 0,
        })
    }

    /// The same selection in a view whose things have other numbers:
    /// `now` says which number a thing has now, or that it is gone. What
    /// is gone is not chosen any more; a mark that is gone is no mark.
    pub fn carried(&self, now: impl Fn(usize) -> Option<usize>) -> Selection {
        let mut chosen: Vec<usize> = self.chosen.iter().filter_map(|&index| now(index)).collect();
        chosen.sort_unstable();
        chosen.dedup();
        Selection {
            chosen,
            mark: self.mark.and_then(&now),
            anchor: self.anchor.and_then(&now),
        }
    }

    /// Says what is chosen, for the log of a test: "nothing", the name of
    /// the one thing, or how many things with their names; and where the
    /// mark is, if it is not on the one thing that is chosen. `name` gives
    /// the name of a thing by its number.
    pub fn describe<'a>(&self, name: impl Fn(usize) -> &'a str) -> String {
        let mut words = match self.chosen.as_slice() {
            [] => String::from("nothing"),
            [one] => String::from(name(*one)),
            many => {
                let names: Vec<&str> = many.iter().take(NAMED).map(|&index| name(index)).collect();
                let more = if many.len() > NAMED { ", ..." } else { "" };
                format!("{} things ({}{more})", many.len(), names.join(", "))
            }
        };
        if let Some(mark) = self.mark
            && self.single() != Some(mark)
        {
            words.push_str(", the mark on ");
            words.push_str(name(mark));
        }
        words
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: [&str; 6] = ["a", "b", "c", "d", "e", "f"];

    fn told(selection: &Selection) -> String {
        selection.describe(|index| NAMES[index])
    }

    #[test]
    fn a_click_chooses_one_thing_alone() {
        let mut selection = Selection::new();
        assert_eq!(told(&selection), "nothing");
        assert_eq!(selection.single(), None);
        selection.only(2);
        assert_eq!(selection.chosen(), [2]);
        assert_eq!(selection.mark(), Some(2));
        assert_eq!(selection.single(), Some(2));
        assert_eq!(told(&selection), "c");
        selection.only(4);
        assert_eq!(selection.chosen(), [4]);
        assert!(!selection.is_chosen(2));
        assert!(selection.is_chosen(4));
    }

    #[test]
    fn ctrl_and_a_click_take_one_in_or_out() {
        let mut selection = Selection::new();
        selection.only(1);
        selection.toggle(4);
        selection.toggle(2);
        assert_eq!(selection.chosen(), [1, 2, 4]);
        assert_eq!(selection.mark(), Some(2));
        assert_eq!(selection.single(), None);
        assert_eq!(told(&selection), "3 things (b, c, e), the mark on c");
        // Out again: the mark stays on it.
        selection.toggle(2);
        assert_eq!(selection.chosen(), [1, 4]);
        assert_eq!(selection.mark(), Some(2));
        assert_eq!(told(&selection), "2 things (b, e), the mark on c");
        selection.toggle(1);
        assert_eq!(told(&selection), "e, the mark on b");
        selection.toggle(4);
        assert_eq!(told(&selection), "nothing, the mark on e");
        assert!(selection.is_empty());
    }

    #[test]
    fn shift_chooses_from_the_last_one_to_this() {
        let mut selection = Selection::new();
        selection.only(1);
        selection.extend(4);
        assert_eq!(selection.chosen(), [1, 2, 3, 4]);
        assert_eq!(selection.mark(), Some(4));
        // The Shift still starts from the same thing: the run turns round.
        selection.extend(0);
        assert_eq!(selection.chosen(), [0, 1]);
        assert_eq!(selection.mark(), Some(0));
        selection.extend(1);
        assert_eq!(selection.chosen(), [1]);
        assert_eq!(told(&selection), "b");
        // After Ctrl and a click the run starts from there.
        selection.toggle(3);
        selection.extend(5);
        assert_eq!(selection.chosen(), [3, 4, 5]);
    }

    #[test]
    fn shift_with_nothing_chosen_starts_from_the_mark_or_from_the_thing() {
        let mut selection = Selection::new();
        selection.extend(3);
        assert_eq!(selection.chosen(), [3]);
        selection.extend(5);
        assert_eq!(selection.chosen(), [3, 4, 5]);

        let mut selection = Selection::new();
        selection.mark_at(2);
        assert!(selection.is_empty());
        selection.extend(4);
        assert_eq!(selection.chosen(), [2, 3, 4]);
    }

    #[test]
    fn ctrl_and_the_arrows_move_the_mark_and_space_takes_it_in() {
        let mut selection = Selection::new();
        selection.only(0);
        selection.mark_at(1);
        selection.mark_at(2);
        assert_eq!(selection.chosen(), [0]);
        assert_eq!(told(&selection), "a, the mark on c");
        assert!(selection.toggle_mark());
        assert_eq!(selection.chosen(), [0, 2]);
        selection.mark_at(4);
        assert!(selection.toggle_mark());
        assert_eq!(told(&selection), "3 things (a, c, e), the mark on e");
        assert!(selection.toggle_mark());
        assert_eq!(told(&selection), "2 things (a, c), the mark on e");
        // A Shift starts from the thing the space bar took last.
        selection.extend(5);
        assert_eq!(selection.chosen(), [4, 5]);

        let mut nothing = Selection::new();
        assert!(!nothing.toggle_mark());
        assert!(nothing.is_empty());
    }

    #[test]
    fn all_and_none() {
        let mut selection = Selection::new();
        selection.only(3);
        selection.all(6);
        assert_eq!(selection.count(), 6);
        assert_eq!(selection.mark(), Some(3));
        assert_eq!(told(&selection), "6 things (a, b, c, d, e, f), the mark on d");
        selection.clear();
        assert_eq!(selection, Selection::new());
        assert_eq!(told(&selection), "nothing");
        // All of nothing is nothing.
        selection.mark_at(2);
        selection.all(0);
        assert!(selection.is_empty());
        assert_eq!(selection.mark(), None);
    }

    #[test]
    fn a_frame_chooses_what_it_touches() {
        let mut selection = Selection::new();
        selection.only(0);
        selection.set(&[4, 2, 4, 3]);
        assert_eq!(selection.chosen(), [2, 3, 4]);
        assert_eq!(selection.mark(), Some(4));
        // A Shift starts from the first of them.
        selection.extend(5);
        assert_eq!(selection.chosen(), [2, 3, 4, 5]);
        // With Ctrl held, what was chosen stays.
        selection.set(&[0]);
        selection.add(&[5, 3]);
        assert_eq!(selection.chosen(), [0, 3, 5]);
        assert_eq!(selection.mark(), Some(5));
        selection.add(&[]);
        assert_eq!(selection.chosen(), [0, 3, 5]);
        // A frame that touches nothing chooses nothing.
        selection.set(&[]);
        assert!(selection.is_empty());
        assert_eq!(selection.mark(), None);
    }

    #[test]
    fn steps_in_a_list_stop_at_its_ends() {
        let mut selection = Selection::new();
        assert_eq!(selection.step(1, 0), None);
        assert_eq!(selection.step(1, 6), Some(0));
        assert_eq!(selection.step(-1, 6), Some(5));
        selection.only(4);
        assert_eq!(selection.step(1, 6), Some(5));
        assert_eq!(selection.step(3, 6), Some(5));
        assert_eq!(selection.step(-1, 6), Some(3));
        assert_eq!(selection.step(-9, 6), Some(0));
        assert_eq!(selection.step(isize::MAX, 6), Some(5));
        assert_eq!(selection.step(isize::MIN, 6), Some(0));
        // The view has become shorter than the mark is far.
        assert_eq!(selection.step(0, 3), Some(2));
    }

    #[test]
    fn what_is_chosen_is_carried_into_a_view_with_other_numbers() {
        let mut selection = Selection::new();
        selection.only(1);
        selection.toggle(3);
        selection.toggle(5);
        selection.mark_at(4);
        // The view is in the other order now, and its thing 3 is gone.
        let carried = selection.carried(|index| if index == 3 { None } else { Some(5 - index) });
        assert_eq!(carried.chosen(), [0, 4]);
        assert_eq!(carried.mark(), Some(1));
        // The Shift started from thing 5, which has the number 0 now.
        let mut next = carried.clone();
        next.extend(2);
        assert_eq!(next.chosen(), [0, 1, 2]);
        // Everything gone: nothing chosen, no mark.
        assert_eq!(selection.carried(|_| None), Selection::new());
    }

    #[test]
    fn many_names_are_not_all_spelled_out() {
        let names: Vec<String> = (0..20).map(|number| format!("n{number}")).collect();
        let mut selection = Selection::new();
        selection.all(20);
        assert_eq!(
            selection.describe(|index| names[index].as_str()),
            "20 things (n0, n1, n2, n3, n4, n5, n6, n7, n8, n9, n10, n11, ...)"
        );
    }
}
