//! The lines in which tasks wait for a processor.
//!
//! There is one for each place of each level. In every line whoever has waited
//! longest stands first, so the one that has waited longest of all stands at the
//! head of a line. The links between those in a line are kept in a table by the
//! slots of the tasks, and no memory is ever asked for.

use super::Level;

/// Most slots there can be: their numbers have to fit into a link.
const MOST_SLOTS: usize = u8::MAX as usize;
/// What a link says where the line ends.
const END: u8 = u8::MAX;

/// Where a task stands among those of its level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Place {
    /// In front: something that it has waited for has happened, and it goes on with
    /// the turn it was in.
    Woken,
    /// It was in the middle of its turn when somebody else needed the processor.
    Begun,
    /// It waits for a new turn.
    New,
}

impl Place {
    /// All of them, the first in line first.
    pub const ALL: [Self; 3] = [Self::Woken, Self::Begun, Self::New];
}

/// The two ends of a line.
#[derive(Clone, Copy)]
struct Ends {
    first: u8,
    last: u8,
}

/// The place of a task in its line.
#[derive(Clone, Copy)]
struct Link {
    /// The line it stands in; `None` if it stands in none.
    line: Option<(Level, Place)>,
    /// The one in front of it, and the one behind it.
    before: u8,
    after: u8,
    /// Since when it waits.
    since: u64,
}

/// The lines for `N` slots.
pub struct Queues<const N: usize> {
    lines: [[Ends; Place::ALL.len()]; Level::ALL.len()],
    /// How many stand in the lines of each level.
    counts: [usize; Level::ALL.len()],
    links: [Link; N],
}

impl<const N: usize> Queues<N> {
    /// Nobody waits.
    pub const fn new() -> Self {
        assert!(N <= MOST_SLOTS);
        Self {
            lines: [[Ends { first: END, last: END }; Place::ALL.len()]; Level::ALL.len()],
            counts: [0; Level::ALL.len()],
            links: [Link { line: None, before: END, after: END, since: 0 }; N],
        }
    }

    fn ends(&mut self, (level, place): (Level, Place)) -> &mut Ends {
        &mut self.lines[level as usize][place as usize]
    }

    /// Puts the task in the slot `slot`, which stands in no line, into one. It waits
    /// since `since`, and stands behind everybody who has waited as long.
    pub fn push(&mut self, slot: usize, level: Level, place: Place, since: u64) {
        debug_assert!(self.links[slot].line.is_none(), "a task stands in two lines");
        let line = (level, place);
        // Nearly always it is the last one. Not if it has waited in another line
        // before.
        let mut before = self.ends(line).last;
        while before != END && self.links[before as usize].since > since {
            before = self.links[before as usize].before;
        }
        let after = match before {
            END => self.ends(line).first,
            before => self.links[before as usize].after,
        };
        self.links[slot] = Link { line: Some(line), before, after, since };
        self.join(line, before, slot as u8);
        self.join(line, slot as u8, after);
        self.counts[level as usize] += 1;
    }

    /// `after` comes right behind `before` from here on; either can be the end of the
    /// line.
    fn join(&mut self, line: (Level, Place), before: u8, after: u8) {
        match before {
            END => self.ends(line).first = after,
            before => self.links[before as usize].after = after,
        }
        match after {
            END => self.ends(line).last = before,
            after => self.links[after as usize].before = before,
        }
    }

    /// Takes the task in the slot `slot` out of its line. Returns whether it stood in
    /// one.
    pub fn remove(&mut self, slot: usize) -> bool {
        let Link { line: Some(line), before, after, .. } = self.links[slot] else {
            return false;
        };
        self.links[slot].line = None;
        self.join(line, before, after);
        self.counts[line.0 as usize] -= 1;
        true
    }

    /// The line that the task in the slot `slot` stands in, if it does.
    pub fn line_of(&self, slot: usize) -> Option<(Level, Place)> {
        self.links[slot].line
    }

    /// Since when the task in the slot `slot` waits, which stands in a line.
    pub fn since(&self, slot: usize) -> u64 {
        self.links[slot].since
    }

    /// How many stand in the lines of `level`.
    pub fn count(&self, level: Level) -> usize {
        self.counts[level as usize]
    }

    /// Whether nobody stands in any line.
    pub fn is_empty(&self) -> bool {
        self.counts.iter().all(|&count| count == 0)
    }

    /// Those who stand in a line, the first one first.
    pub fn line(&self, level: Level, place: Place) -> impl Iterator<Item = usize> {
        let mut next = self.lines[level as usize][place as usize].first;
        core::iter::from_fn(move || {
            let slot = (next != END).then_some(next as usize)?;
            next = self.links[slot].after;
            Some(slot)
        })
    }

    /// Every line in the order in which they are served.
    pub fn lines() -> impl Iterator<Item = (Level, Place)> {
        Level::ALL.into_iter().rev().flat_map(|level| Place::ALL.into_iter().map(move |place| (level, place)))
    }

    /// Everybody who stands in a line, in the order in which they are served.
    pub fn all(&self) -> impl Iterator<Item = usize> {
        Self::lines().flat_map(|(level, place)| self.line(level, place))
    }

    /// Of those for whom `fits` says yes, the one that has waited longest, whatever
    /// line it stands in.
    pub fn oldest(&self, fits: impl Fn(usize) -> bool) -> Option<usize> {
        Self::lines()
            .filter_map(|(level, place)| self.line(level, place).find(|&slot| fits(slot)))
            .min_by_key(|&slot| self.since(slot))
    }
}

impl<const N: usize> Default for Queues<N> {
    fn default() -> Self {
        Self::new()
    }
}
