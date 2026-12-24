//! Power cuts at every place where there can be one.
//!
//! A test takes a volume, a row of steps ([`story`]) and what the file system
//! promises about a power cut. [`Session::record`] takes the steps on a disk
//! that writes down what it is told ([`disk::CutDisk`]). [`Session::each_cut`]
//! then makes the power go after each thing the disk was told, builds what may
//! be on the medium at that moment, and lets the test look at it, together
//! with what the volume held before and after the step that was cut short.
//! [`restart`] is what the test does with it first: the start of the system
//! from that medium, which may be cut short itself.
//!
//! What may be on the medium: everything from before the last flush. What was
//! written since may all be there, or nothing of it, or all but one write, or
//! any choice of its sectors, by the throw of dice that fall the same way in
//! every run.
//!
//! None of this knows which file system it is about. The promises of FAT32
//! stand beside this file. Those of DuffFS are in `src/duff/tests.rs`, inside
//! the crate, where the rules of its journal can be switched off.
//!
//! A test that finds nothing wrong shows little as long as nobody knows that
//! it would find something. So the same is done with sessions that were made
//! wrong on purpose: [`Session::without_flush`], as if the driver had forgotten
//! one, and [`Session::with_delayed`], as if it had written something too late.

pub mod disk;
pub mod model;
mod rng;
pub mod story;

use duffos_fs::FileSystem;
use duffos_fs::block::SECTOR_SIZE;

pub use rng::Rng;

use disk::{Contents, Cut, CutDisk, Event, Order};
use model::{Tree, difference, driver_tree};
use story::Step;

/// Starts a file system from a disk the way the system does, with everything
/// that is done after a power cut. The error says what is wrong.
pub type Start = fn(CutDisk) -> Result<Box<dyn FileSystem>, String>;

/// Some steps, what the disk was told for them, and what the volume held
/// after each.
#[derive(Clone)]
pub struct Session {
    before: Contents,
    events: Vec<Event>,
    pub steps: Vec<Step>,
    /// What the volume held before the first step, and after each of them.
    trees: Vec<Tree>,
    /// How many events there had been before the first step, and after each.
    ends: Vec<usize>,
}

/// A moment at which the power went.
pub struct Moment<'a> {
    session: &'a Session,
    pub cut: Cut,
    /// How many steps were over.
    pub done: usize,
}

impl Session {
    /// Takes the steps on a volume, and holds what comes of them against what
    /// has to.
    pub fn record(image: Vec<u8>, start: Start, steps: Vec<Step>) -> Self {
        let before = Contents::new(image);
        let disk = CutDisk::new(before.clone());
        let mut volume = start(disk.clone()).unwrap();
        let mut trees = vec![driver_tree(&mut *volume)];
        let mut ends = vec![disk.event_count()];
        assert_eq!(ends[0], 0, "the volume of a story needs nothing done to it at the start");
        for step in &steps {
            step.take(&mut *volume).unwrap_or_else(|error| panic!("{step}: {error}"));
            let expected = step.after(&trees[trees.len() - 1]);
            let found = driver_tree(&mut *volume);
            assert!(found == expected, "{step}: {}", difference(&expected, &found));
            trees.push(expected);
            ends.push(disk.event_count());
        }
        Self {
            before,
            events: disk.events(),
            steps,
            trees,
            ends,
        }
    }

    /// Lets the power go at every moment. The error of `look` comes back with
    /// what was being done when it did.
    pub fn each_cut(
        &self,
        order: Order,
        look: &mut dyn FnMut(&Moment<'_>, Contents) -> Result<(), String>,
    ) -> Result<(), String> {
        disk::each_cut(&self.before, &self.events, order, &mut |cut, left| {
            let moment = Moment {
                session: self,
                cut: *cut,
                done: self.ends.iter().rposition(|end| *end <= cut.told).unwrap_or(0),
            };
            let step = moment.step().map_or(String::from("the end"), Step::to_string);
            look(&moment, left).map_err(|error| format!("step {} ({step}), {cut}: {error}", moment.done))
        })
    }

    pub fn event_count(&self) -> usize {
        self.events.len()
    }

    /// Where the flushes are among the events.
    pub fn flushes(&self) -> Vec<usize> {
        (0..self.events.len()).filter(|index| matches!(self.events[*index], Event::Flush)).collect()
    }

    /// The step during which the disk was told the event with this number.
    pub fn step_of(&self, event: usize) -> &Step {
        let done = self.ends.iter().rposition(|end| *end <= event).unwrap_or(0);
        &self.steps[done]
    }

    /// The same session with a driver that had forgotten this flush.
    pub fn without_flush(&self, event: usize) -> Self {
        let mut session = self.clone();
        session.events.remove(event);
        for end in &mut session.ends {
            *end -= usize::from(*end > event);
        }
        session
    }

    /// The same session with a driver that had written this one last in its
    /// step, or before the next flush of it. `None` if that is where it is, or
    /// if it is a flush itself.
    pub fn with_delayed(&self, event: usize) -> Option<Self> {
        let end = self.ends.iter().copied().find(|end| *end > event)?;
        let behind = (event..end).take_while(|index| matches!(self.events[*index], Event::Write { .. })).count();
        if behind < 2 {
            return None;
        }
        let mut session = self.clone();
        session.events[event..event + behind].rotate_left(1);
        Some(session)
    }
}

impl<'a> Moment<'a> {
    /// The step that was being taken, if there was one.
    pub fn step(&self) -> Option<&'a Step> {
        self.session.steps.get(self.done)
    }

    /// Whether the disk had been told nothing yet for that step.
    pub fn is_between(&self) -> bool {
        self.session.ends[self.done] == self.cut.told
    }

    /// The first sector of what the disk was writing when the power went, and
    /// how many sectors it was.
    pub fn being_written(&self) -> Option<(u64, usize)> {
        match &self.session.events[self.cut.told.checked_sub(1)?] {
            Event::Write { lba, data } => Some((*lba, data.len() / SECTOR_SIZE)),
            Event::Flush => None,
        }
    }

    /// What the volume held before the step that was being taken.
    pub fn before(&self) -> &'a Tree {
        &self.session.trees[self.done]
    }

    /// What it was to hold after it.
    pub fn after(&self) -> Option<&'a Tree> {
        self.session.trees.get(self.done + 1)
    }

    /// The step that was just over when the power went, with nothing told to the disk
    /// since, and what the volume held before it.
    pub fn just_done(&self) -> Option<(&'a Step, &'a Tree)> {
        let step = self.done.checked_sub(1).filter(|_| self.is_between())?;
        Some((&self.session.steps[step], &self.session.trees[step]))
    }

    /// What it held after the last step that was one of these, or at the
    /// start, and after each step since then that was over.
    pub fn since(&self, last: fn(&Step) -> bool) -> &'a [Tree] {
        let first = self.session.steps[..self.done].iter().rposition(last).map_or(0, |step| step + 1);
        &self.session.trees[first..=self.done]
    }
}

/// Starts a file system from what a power cut has left. If it writes for
/// that, the power goes again at every moment of it, and the start after that
/// is looked at as well: `again` cuts one after the other.
///
/// `look` sees the volume after each start, and what is on its disk.
pub fn restart(
    start: Start,
    left: &Contents,
    order: Order,
    again: usize,
    look: &mut dyn FnMut(&mut dyn FileSystem, &Contents) -> Result<(), String>,
) -> Result<(), String> {
    let disk = CutDisk::new(left.clone());
    let mut volume = start(disk.clone())?;
    let events = disk.events();
    look(&mut *volume, &disk.contents())?;
    if again == 0 {
        return Ok(());
    }
    disk::each_cut(left, &events, order, &mut |cut, left| match cut.told {
        // The start that was just looked at.
        0 => Ok(()),
        _ => restart(start, &left, order, again - 1, look).map_err(|error| format!("the start, {cut}: {error}")),
    })
}
