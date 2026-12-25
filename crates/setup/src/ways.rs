//! What a person can do with a disk: the choices, why some of them cannot be made,
//! and which is made already when the disk is looked at.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_lang::{Say, Speaker, say};

use crate::device::{MIB, Run};
use crate::look::{Closed, DiskView, Kind};
use crate::picture::Room;
use crate::plan::{Obstacle, Plan, Way, Wish, least_beside, plan};
use crate::source::{Load, NoLoad};
use crate::volumes::Volumes;

/// Why something cannot be done with a disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    Obstacle(Obstacle),
    /// The system that runs cannot be copied.
    NoLoad(NoLoad),
    /// There is nothing to repair.
    NoDuffOs,
    /// There is nothing that a system could go beside.
    Empty,
}

impl Say for Reason {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Reason::Obstacle(why) => why.say(to),
            Reason::NoLoad(why) => say!(to, "This system cannot be copied. {why}.", why = why),
            Reason::NoDuffOs => say!(to, "There is no DuffOS on this disk."),
            Reason::Empty => say!(to, "There is nothing on this disk."),
        }
    }
}

/// What a person can choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    Erase,
    Beside,
    /// The DuffOS on the partition with this number.
    Repair(u32),
    /// The same, and the newer version of the system that runs is brought to it.
    Bring(u32),
    /// A repair on a disk that has no DuffOS.
    RepairNothing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub what: What,
    /// Why it cannot be made. `None` if it can.
    pub refused: Option<Reason>,
    /// The version of DuffOS that is on the disk afterwards, or that the next start tries.
    pub version: Option<String>,
}

/// The choices there are for one disk, and what is chosen among them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ways {
    choices: Vec<Choice>,
    chosen: Option<usize>,
    /// The pieces of free room that are large enough, the largest first.
    rooms: Vec<Room>,
    /// The one that is taken for a system beside others.
    room: usize,
}

/// The plan for a wish, with what there is to copy, or why there is none.
pub fn planned(
    view: &DiskView,
    wish: &Wish<'_>,
    load: Result<&Load, &NoLoad>,
    volumes: &dyn Volumes,
) -> Result<Plan, Reason> {
    let load = match (load, wish.way) {
        (Ok(load), _) => Some(load),
        // A repair can do without, if the disk has all it takes.
        (Err(_), Way::Repair(_) | Way::Bring(_)) => None,
        (Err(why), _) => return Err(Reason::NoLoad(why.clone())),
    };
    plan(view, wish, load, volumes).map_err(Reason::Obstacle)
}

impl Ways {
    /// What can be done with a disk. Which way `wish` names does not matter; `load` is
    /// what is copied in any case, without anybody's files.
    ///
    /// What takes nothing from anybody is chosen already. Whoever wants a disk erased
    /// with something on it says so.
    pub fn of(view: &DiskView, wish: &Wish<'_>, load: Result<&Load, &NoLoad>, volumes: &dyn Volumes) -> Self {
        let choice = |what, way| match planned(view, &Wish { way, ..*wish }, load, volumes) {
            Ok(plan) => Choice { what, refused: None, version: Some(plan.brings().unwrap_or(plan.version()).into()) },
            // That it has to be erased for this sounds as if there were something on it.
            Err(Reason::Obstacle(Obstacle::Closed(Closed::Undivided))) if view.losses().is_none() => {
                Choice { what, refused: Some(Reason::Empty), version: None }
            }
            Err(why) => Choice { what, refused: Some(why), version: None },
        };
        let mut rooms = Vec::new();
        if let Ok(load) = load {
            let least = least_beside(view, wish, load);
            rooms.extend(view.free.iter().filter_map(|free| Room::new(*free, least)));
        }
        rooms.sort_by_key(|room| core::cmp::Reverse(room.piece().sectors));
        // Where there is no such piece, the plan for any other says why.
        let beside = rooms.first().map_or(Run { first: MIB, sectors: 0 }, |room| room.run());

        let (erase, beside) = (choice(What::Erase, Way::Erase), choice(What::Beside, Way::Beside(beside)));
        let chosen = if beside.refused.is_none() {
            Some(1)
        } else if erase.refused.is_none() && view.losses().is_none() {
            Some(0)
        } else {
            None
        };
        let mut choices = Vec::from([erase, beside]);
        for part in view.parts.iter().filter(|part| matches!(part.kind, Kind::DuffOs(_))) {
            choices.push(choice(What::Repair(part.number), Way::Repair(part.number)));
            // Where there is nothing newer, or it cannot be brought, nobody has to read why.
            choices.extend(Some(choice(What::Bring(part.number), Way::Bring(part.number))).filter(|bring| bring.refused.is_none()));
        }
        if choices.len() == 2 {
            choices.push(Choice { what: What::RepairNothing, refused: Some(Reason::NoDuffOs), version: None });
        }
        Self { choices, chosen, rooms, room: 0 }
    }

    /// Erasing, going beside what is there, and repairs, in this order. Behind the repair
    /// of a system that can get a newer version stands the one that brings it.
    pub fn choices(&self) -> &[Choice] {
        &self.choices
    }

    /// The place of the choice that was made.
    pub fn chosen(&self) -> Option<usize> {
        self.chosen
    }

    /// How many systems there are that could be repaired.
    pub fn repairs(&self) -> usize {
        self.choices.iter().filter(|choice| matches!(choice.what, What::Repair(_))).count()
    }

    /// What was chosen, for the plan.
    pub fn way(&self) -> Option<Way> {
        Some(match self.choices[self.chosen?].what {
            What::Erase => Way::Erase,
            What::Beside => Way::Beside(self.rooms.get(self.room)?.run()),
            What::Repair(number) => Way::Repair(number),
            What::Bring(number) => Way::Bring(number),
            What::RepairNothing => return None,
        })
    }

    /// Makes a choice, and says whether that is another one than before. One that is
    /// refused is not made.
    pub fn choose(&mut self, place: usize) -> bool {
        let can = self.choices.get(place).is_some_and(|choice| choice.refused.is_none());
        let is_new = can && self.chosen != Some(place);
        if is_new {
            self.chosen = Some(place);
        }
        is_new
    }

    /// Goes to the next choice that can be made, or to the one before, and says whether
    /// there is one.
    pub fn step(&mut self, forward: bool) -> bool {
        let can = |place: &usize| self.choices[*place].refused.is_none();
        let next = match (self.chosen, forward) {
            (None, true) => (0..self.choices.len()).find(can),
            (None, false) => (0..self.choices.len()).rev().find(can),
            (Some(at), true) => (at + 1..self.choices.len()).find(can),
            (Some(at), false) => (0..at).rev().find(can),
        };
        next.is_some_and(|next| self.choose(next))
    }

    /// The piece of free room, if a system beside others was chosen.
    pub fn room(&self) -> Option<&Room> {
        let is_beside = self.choices[self.chosen?].what == What::Beside;
        self.rooms.get(self.room).filter(|_| is_beside)
    }

    pub fn room_mut(&mut self) -> Option<&mut Room> {
        self.room().is_some().then(|| &mut self.rooms[self.room])
    }

    /// How many pieces of free room there are to choose from.
    pub fn rooms(&self) -> usize {
        self.rooms.len()
    }

    /// Takes another piece of free room, the next smaller one or the largest again.
    pub fn next_room(&mut self) {
        self.room = (self.room + 1) % self.rooms.len().max(1);
    }
}

/// The version of the DuffOS on a partition, if it says one.
pub fn version_on(view: &DiskView, number: u32) -> Option<String> {
    match &view.part(number)?.kind {
        Kind::DuffOs(root) => root.version.clone(),
        _ => None,
    }
}
