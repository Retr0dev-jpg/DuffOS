//! The order in which locks are taken, and how to notice that it is not one.
//!
//! Somebody who holds the lock A and wants B, while somebody else holds B and
//! wants A, waits for ever, and so does the other. It cannot happen as long as
//! everybody takes the locks in the same order. That it does not happen in a
//! test says little: it takes two at the same moment, and one processor never
//! has two at the same moment. What can be seen even there is that A was taken
//! with B held once, and B with A held another time. So what is kept here is
//! which lock was ever taken while which other was held, and the first time
//! somebody comes from the other side, it is a mistake, whether or not anybody
//! waits for anybody.
//!
//! Locks are told apart by their names. All that have one name, those on the
//! memory of every program for instance, are one place in the order. So two
//! of the same name must never be held at once: nothing would say which of
//! them comes first.

use core::array;
use core::fmt;
use core::ops::{BitAnd, BitOr, BitOrAssign, Not};

/// Most names of locks that can be told apart. One too many is a mistake as well, and it shows only where so
/// many of them are taken in one start: so a test below counts those of the kernel.
pub const MAX_NAMES: usize = 256;

/// So many words has a set of names.
pub const WORDS: usize = MAX_NAMES / 64;

/// A set of names, each the bit with its number. The first 64 are in the first word.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Set(pub [u64; WORDS]);

impl Set {
    pub const EMPTY: Self = Self([0; WORDS]);

    /// The set of the one name with this number.
    pub fn of(number: usize) -> Self {
        let mut set = Self::EMPTY;
        set.0[number / 64] = 1 << (number % 64);
        set
    }

    pub fn is_empty(self) -> bool {
        self == Self::EMPTY
    }

    /// The numbers in it, the smallest first.
    fn members(self) -> impl Iterator<Item = usize> {
        self.0.into_iter().enumerate().flat_map(|(index, mut word)| {
            core::iter::from_fn(move || {
                let number = (word != 0).then(|| index * 64 + word.trailing_zeros() as usize);
                word &= word.wrapping_sub(1);
                number
            })
        })
    }

    fn count(self) -> u32 {
        self.0.iter().map(|word| word.count_ones()).sum()
    }
}

impl BitAnd for Set {
    type Output = Self;

    fn bitand(self, other: Self) -> Self {
        Self(array::from_fn(|index| self.0[index] & other.0[index]))
    }
}

impl BitOr for Set {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(array::from_fn(|index| self.0[index] | other.0[index]))
    }
}

impl BitOrAssign for Set {
    fn bitor_assign(&mut self, other: Self) {
        *self = *self | other;
    }
}

impl Not for Set {
    type Output = Self;

    fn not(self) -> Self {
        Self(self.0.map(|word| !word))
    }
}

/// What is wrong with a lock being taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mistake {
    /// It is wanted by somebody who holds another one of the same name.
    SameName { name: &'static str },
    /// `wanted` is wanted while `held` is held, but it was the other way round
    /// before: `held` was taken by somebody who held `wanted`. If `between`
    /// names a third lock, nobody did just that, but `held` comes after that
    /// one, and that one after `wanted`.
    TurnedRound {
        held: &'static str,
        wanted: &'static str,
        between: Option<&'static str>,
    },
    /// There are more names than [`MAX_NAMES`].
    TooManyNames { name: &'static str },
}

impl fmt::Display for Mistake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Mistake::SameName { name } => {
                write!(f, "lock order: a lock '{name}' is acquired while another one of that name is held")
            }
            Mistake::TurnedRound { held, wanted, between } => {
                write!(f, "lock order: '{wanted}' is acquired while '{held}' is held, but '{held}' comes after '{wanted}'")?;
                match between {
                    Some(between) => write!(f, " (with '{between}' in between)"),
                    None => Ok(()),
                }
            }
            Mistake::TooManyNames { name } => {
                write!(f, "lock order: '{name}' is one name too many, there is room for {MAX_NAMES}")
            }
        }
    }
}

/// The order of the locks as far as it is known.
pub struct LockOrder {
    /// The names, by their numbers.
    names: [&'static str; MAX_NAMES],
    /// How many there are.
    count: usize,
    /// For each name: the ones that were taken while a lock of that name was
    /// held.
    after: [Set; MAX_NAMES],
}

impl LockOrder {
    /// Nothing is known.
    pub const fn new() -> Self {
        Self {
            names: [""; MAX_NAMES],
            count: 0,
            after: [Set::EMPTY; MAX_NAMES],
        }
    }

    /// The number of a name, which is a new one if the name is.
    pub fn number(&mut self, name: &'static str) -> Result<usize, Mistake> {
        if let Some(number) = self.names[..self.count].iter().position(|&known| known == name) {
            return Ok(number);
        }
        if self.count == MAX_NAMES {
            return Err(Mistake::TooManyNames { name });
        }
        self.names[self.count] = name;
        self.count += 1;
        Ok(self.count - 1)
    }

    /// Lays down that locks of these names are taken in this order. Whoever
    /// comes from the other side is noticed even if nobody has been seen to
    /// keep to the rule before.
    pub fn rule(&mut self, names: &[&'static str]) -> Result<(), Mistake> {
        for pair in names.windows(2) {
            let (before, after) = (self.number(pair[0])?, self.number(pair[1])?);
            self.take(Set::of(before), after)?;
        }
        Ok(())
    }

    /// A lock with the number `wanted` is taken by somebody who holds those
    /// in `held`. Remembers that, unless it is a mistake.
    pub fn take(&mut self, held: Set, wanted: usize) -> Result<(), Mistake> {
        let own = Set::of(wanted);
        if !(held & own).is_empty() {
            return Err(Mistake::SameName { name: self.names[wanted] });
        }
        let turned = self.reached_from(own) & held;
        if let Some(first) = turned.members().next() {
            return Err(self.turned_round(first, wanted));
        }
        for number in held.members() {
            self.after[number] |= own;
        }
        Ok(())
    }

    /// Everything that comes after one of `start`, however many steps later.
    fn reached_from(&self, start: Set) -> Set {
        let mut reached = Set::EMPTY;
        let mut new = start;
        while !new.is_empty() {
            let next = new.members().fold(Set::EMPTY, |next, number| next | self.after[number]);
            new = next & !reached;
            reached |= next;
        }
        reached
    }

    fn turned_round(&self, held: usize, wanted: usize) -> Mistake {
        let has_held = |set: Set| !(set & Set::of(held)).is_empty();
        let between = if has_held(self.after[wanted]) {
            None
        } else {
            // One of those right after `wanted` leads to `held`.
            self.after[wanted].members().find(|&next| has_held(self.reached_from(Set::of(next))))
        };
        Mistake::TurnedRound {
            held: self.names[held],
            wanted: self.names[wanted],
            between: between.map(|between| self.names[between]),
        }
    }

    /// The names in a set.
    pub fn names_in(&self, set: Set) -> impl Iterator<Item = &'static str> {
        set.members().map(|number| self.names[number])
    }

    /// How many names are known, and for how many pairs of them the order is.
    pub fn known(&self) -> (usize, u32) {
        (self.count, self.after.iter().map(|after| after.count()).sum())
    }
}

impl Default for LockOrder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::Path;

    use super::*;

    /// Takes the locks named in `names`, each with all those before it held.
    fn nest(order: &mut LockOrder, names: &[&'static str]) -> Result<(), Mistake> {
        let mut held = Set::EMPTY;
        for name in names {
            let number = order.number(name)?;
            order.take(held, number)?;
            held |= Set::of(number);
        }
        Ok(())
    }

    fn turned_round(held: &'static str, wanted: &'static str, between: Option<&'static str>) -> Result<(), Mistake> {
        Err(Mistake::TurnedRound { held, wanted, between })
    }

    #[test]
    fn the_same_order_is_right_as_often_as_it_is_taken() {
        let mut order = LockOrder::new();
        for _ in 0..3 {
            assert_eq!(nest(&mut order, &["volume", "disk", "scheduler"]), Ok(()));
            assert_eq!(nest(&mut order, &["volume", "scheduler"]), Ok(()));
            assert_eq!(nest(&mut order, &["scheduler"]), Ok(()));
        }
        // volume before the two others, disk before the scheduler.
        assert_eq!(order.known(), (3, 3));
    }

    #[test]
    fn two_locks_from_both_sides_are_a_mistake() {
        let mut order = LockOrder::new();
        assert_eq!(nest(&mut order, &["volume", "disk"]), Ok(()));
        assert_eq!(nest(&mut order, &["disk", "volume"]), turned_round("disk", "volume", None));
        // The mistake was not learned: the right order still is right.
        assert_eq!(nest(&mut order, &["volume", "disk"]), Ok(()));
        assert_eq!(order.known(), (2, 1));
    }

    #[test]
    fn a_circle_over_several_locks_is_a_mistake_as_well() {
        let mut order = LockOrder::new();
        assert_eq!(nest(&mut order, &["a", "b"]), Ok(()));
        assert_eq!(nest(&mut order, &["b", "c"]), Ok(()));
        assert_eq!(nest(&mut order, &["c", "d"]), Ok(()));
        assert_eq!(nest(&mut order, &["d", "a"]), turned_round("d", "a", Some("b")));
        assert_eq!(nest(&mut order, &["c", "a"]), turned_round("c", "a", Some("b")));
        // What does not close the circle is only one more pair.
        assert_eq!(nest(&mut order, &["a", "d"]), Ok(()));
    }

    #[test]
    fn any_of_those_that_are_held_can_be_the_wrong_one() {
        let mut order = LockOrder::new();
        assert_eq!(nest(&mut order, &["late", "last"]), Ok(()));
        assert_eq!(nest(&mut order, &["first", "last", "late"]), turned_round("last", "late", None));
    }

    #[test]
    fn two_of_one_name_have_no_order() {
        let mut order = LockOrder::new();
        assert_eq!(nest(&mut order, &["memory", "frames", "memory"]), Err(Mistake::SameName { name: "memory" }));
        // One after the other they are fine.
        assert_eq!(nest(&mut order, &["memory"]), Ok(()));
        assert_eq!(nest(&mut order, &["memory"]), Ok(()));
    }

    #[test]
    fn a_rule_holds_before_anybody_has_kept_to_it() {
        let mut order = LockOrder::new();
        assert_eq!(order.rule(&["programs", "memory", "disks"]), Ok(()));
        assert_eq!(nest(&mut order, &["disks", "programs"]), turned_round("disks", "programs", Some("memory")));
        assert_eq!(order.rule(&["volume", "disks"]), Ok(()));
        // Nothing has been said about these two, so either may come first.
        assert_eq!(nest(&mut order, &["volume", "memory"]), Ok(()));
        // A rule against what is known is a mistake itself.
        assert_eq!(order.rule(&["memory", "volume"]), turned_round("memory", "volume", None));
        // A rule of one name says nothing.
        assert_eq!(order.rule(&["alone"]), Ok(()));
        assert_eq!(order.rule(&[]), Ok(()));
    }

    #[test]
    fn a_name_has_one_number_and_there_is_an_end_to_them() {
        let mut order = LockOrder::new();
        let names: Vec<&'static str> = (0..=MAX_NAMES).map(|index| &*format!("lock {index}").leak()).collect();
        for (index, name) in names[..MAX_NAMES].iter().enumerate() {
            assert_eq!(order.number(name), Ok(index));
        }
        // The same text at another place is the same name.
        assert_eq!(order.number("lock 100"), Ok(100));
        assert_eq!(order.number(names[MAX_NAMES]), Err(Mistake::TooManyNames { name: names[MAX_NAMES] }));
        // Those at the edges of the words work like the others, and so does the last one.
        for (edge, name) in [(63, "lock 63"), (64, "lock 64"), (127, "lock 127"), (128, "lock 128"), (255, "lock 255")] {
            assert_eq!(nest(&mut order, &[name, "lock 0"]), Ok(()));
            assert_eq!(nest(&mut order, &["lock 0", name]), turned_round("lock 0", name, None));
            assert_eq!(order.names_in(Set::of(edge) | Set::of(3)).collect::<Vec<_>>(), ["lock 3", name]);
        }
        // A circle through several words.
        assert_eq!(nest(&mut order, &["lock 70", "lock 200"]), Ok(()));
        assert_eq!(nest(&mut order, &["lock 200", "lock 130"]), Ok(()));
        assert_eq!(nest(&mut order, &["lock 130", "lock 70"]), turned_round("lock 130", "lock 70", Some("lock 200")));
        assert_eq!(order.names_in(Set::EMPTY).next(), None);
    }

    /// Each side of a merge can stay below the limit, and what comes out of it go beyond.
    #[test]
    fn there_is_room_for_every_lock_of_the_kernel() {
        fn look_into(folder: &Path, names: &mut BTreeSet<String>) {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    look_into(&path, names);
                } else if path.extension().is_some_and(|extension| extension == "rs") {
                    let source = fs::read_to_string(&path).unwrap();
                    let made = ["Mutex::new(", "SpinLock::new("].into_iter().flat_map(|made| source.split(made).skip(1));
                    let named = made.filter_map(|after| after.trim_start().strip_prefix('"')?.split_once('"'));
                    names.extend(named.map(|(name, _)| String::from(name)));
                }
            }
        }
        let mut names = BTreeSet::new();
        look_into(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../kernel/src")), &mut names);
        assert!(names.contains("scheduler") && names.contains("frame-allocator"), "{names:?}");
        assert!(names.len() <= MAX_NAMES, "{} names", names.len());
    }

    /// Against a plain model: what was taken inside what, and whether a circle
    /// is in it, looked for step by step.
    #[test]
    fn a_long_run_agrees_with_a_simple_model() {
        const LOCKS: usize = 12;
        const NAMES: [&str; LOCKS] = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"];
        fn leads_to(pairs: &[(usize, usize)], from: usize, to: usize, seen: &mut Vec<usize>) -> bool {
            if seen.contains(&from) {
                return false;
            }
            seen.push(from);
            pairs.iter().any(|&(before, after)| before == from && (after == to || leads_to(pairs, after, to, seen)))
        }
        let mut random = 0x2545_F491u32;
        let mut next = |below: usize| {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            random as usize % below
        };
        let mut mistakes = 0;
        for _ in 0..200 {
            let mut order = LockOrder::new();
            for name in NAMES {
                order.number(name).unwrap();
            }
            let mut pairs: Vec<(usize, usize)> = Vec::new();
            for _ in 0..40 {
                let (held, wanted) = (next(LOCKS), next(LOCKS));
                let wrong = held == wanted || leads_to(&pairs, wanted, held, &mut Vec::new());
                assert_eq!(order.take(Set::of(held), wanted).is_err(), wrong);
                if wrong {
                    mistakes += 1;
                } else if !pairs.contains(&(held, wanted)) {
                    pairs.push((held, wanted));
                }
            }
            assert_eq!(order.known(), (LOCKS, pairs.len() as u32));
        }
        assert!(mistakes > 100, "{mistakes}");
    }

    #[test]
    fn a_mistake_says_which_locks_it_is_about() {
        let say = |mistake: Mistake| mistake.to_string();
        assert_eq!(
            say(Mistake::TurnedRound { held: "disks", wanted: "volume", between: None }),
            "lock order: 'volume' is acquired while 'disks' is held, but 'disks' comes after 'volume'"
        );
        assert_eq!(
            say(Mistake::TurnedRound { held: "c", wanted: "a", between: Some("b") }),
            "lock order: 'a' is acquired while 'c' is held, but 'c' comes after 'a' (with 'b' in between)"
        );
        assert_eq!(
            say(Mistake::SameName { name: "memory" }),
            "lock order: a lock 'memory' is acquired while another one of that name is held"
        );
    }
}
