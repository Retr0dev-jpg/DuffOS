//! Gets the devices ready before anybody uses them: `_INI`, and `_REG`.
//!
//! Which methods are run, under which condition and in which order is what
//! other systems do, and what tables count on.

use alloc::collections::BTreeSet;
use alloc::string::ToString;
use alloc::vec::Vec;

use crate::error::{Error, Why};
use crate::host::Host;
use crate::machine::Machine;
use crate::name::Seg;
use crate::namespace::{Kind, NodeId, Object, ROOT};
use crate::regions::{Area, space};
use crate::run::{FAULTS, Run};
use crate::value::Value;

/// How long all of [`Machine::start`] may take. A computer that needs so long
/// to start its devices is started without the rest of them.
const START_MS: u64 = 15_000;

/// Bits of `_STA`.
const PRESENT: u32 = 1;
const WORKS: u32 = 8;

/// What came of getting devices ready.
#[derive(Debug, Default)]
pub struct Started {
    /// How many `_INI` were run.
    pub initialized: u32,
    /// How many devices were told that a space can be used now: `_REG`.
    pub told: u32,
    /// What went wrong, the first ones of it. The rest was run all the same.
    pub faults: Vec<Error>,
    /// How many more there were.
    pub more_faults: u32,
}

impl Started {
    fn failed(&mut self, error: Error) {
        if self.faults.len() < FAULTS {
            self.faults.push(error);
        } else {
            self.more_faults += 1;
        }
    }
}

/// The spaces that the devices are told of.
#[derive(Default)]
pub(crate) struct Spaces {
    /// Their numbers, as an `OperationRegion` has them.
    there: BTreeSet<u8>,
    /// The devices that know it already.
    told: BTreeSet<(NodeId, u8)>,
    /// Before the start nobody is told anything.
    started: bool,
}

impl Machine {
    /// Gets all devices ready that are there. Meant to be called once, when
    /// all tables have been loaded.
    pub fn start(&mut self, host: &mut dyn Host) -> Started {
        let mut started = Started::default();
        let began = host.now_100ns();
        let whole = self.limits.time_ms;
        // Where the regions are, before a method changes what that is worked
        // out from.
        let regions: Vec<NodeId> = self.tree.all().filter(|&id| self.is_to_be_found(id)).collect();
        for id in regions {
            if self.has_time(host, began, whole)
                && let Err(error) = Run::new(self, host).find_region(id)
            {
                started.failed(error);
            }
        }
        // The one at the root is in no specification, but Windows runs it.
        for name in ["\\_INI", "\\_SB._INI"] {
            if let Some(id) = self.find(name) {
                self.initialize(host, id, began, whole, &mut started);
            }
        }
        self.spaces.started = true;
        self.tell(host, began, whole, &mut started);
        self.start_devices(host, began, whole, &mut started);
        // One of them may have loaded a table with devices of its own.
        self.tell(host, began, whole, &mut started);
        if !self.has_time(host, began, whole) {
            started.failed(Why::TooLong.into());
        }
        self.limits.time_ms = whole;
        started
    }

    /// Says that the regions of a space can be used from now on: 2 for the
    /// configuration of PCI devices, 3 for the embedded controller, 5 for the
    /// memory of the clock. Memory and ports are always there, and nobody is
    /// told of them. Before [`Machine::start`] this is only noted, and the
    /// devices are told when it is their turn.
    pub fn connect_region(&mut self, host: &mut dyn Host, space: u8) -> Started {
        let mut started = Started::default();
        self.spaces.there.insert(space);
        if self.spaces.started {
            let (began, whole) = (host.now_100ns(), self.limits.time_ms);
            self.tell(host, began, whole, &mut started);
            self.limits.time_ms = whole;
        }
        started
    }

    /// Tables have come while the computer runs. Their devices have to know
    /// what the others know.
    pub(crate) fn tables_came(&mut self, host: &mut dyn Host) {
        if !self.spaces.started {
            return;
        }
        let mut started = Started::default();
        let (began, whole) = (host.now_100ns(), self.limits.time_ms);
        self.tell(host, began, whole, &mut started);
        self.limits.time_ms = whole;
        for error in started.faults {
            self.remarks.add(error.to_string());
        }
    }

    /// Cuts the time for the next method to what is left of all; `false` if
    /// that is nothing.
    fn has_time(&mut self, host: &mut dyn Host, began: u64, whole: u64) -> bool {
        let gone = host.now_100ns().saturating_sub(began) / 10_000;
        self.limits.time_ms = whole.min(START_MS.saturating_sub(gone));
        self.limits.time_ms > 0
    }

    fn is_to_be_found(&self, id: NodeId) -> bool {
        matches!(self.tree.object(id), Some(Object::Region(region)) if matches!(region.area, Area::Later { .. }))
    }

    fn is_method(&self, id: NodeId) -> bool {
        matches!(self.kind(id), Some(Kind::Method { .. }))
    }

    fn initialize(&mut self, host: &mut dyn Host, method: NodeId, began: u64, whole: u64, started: &mut Started) {
        if !self.is_method(method) || !self.has_time(host, began, whole) {
            return;
        }
        match Run::new(self, host).evaluate(method, &[]) {
            Ok(_) => started.initialized += 1,
            Err(error) => started.failed(error),
        }
    }

    /// Tells every device that does not know it which spaces can be used.
    fn tell(&mut self, host: &mut dyn Host, began: u64, whole: u64, started: &mut Started) {
        const REG: Seg = Seg(*b"_REG");
        let methods: Vec<NodeId> = self.tree.all().filter(|&id| self.tree.seg(id) == Some(REG) && self.is_method(id)).collect();
        for method in methods {
            let Some(device) = self.parent(method) else { continue };
            for space in self.spaces.there.clone() {
                if self.spaces.told.contains(&(device, space)) || !self.uses(host, device, space) || !self.has_time(host, began, whole) {
                    continue;
                }
                self.spaces.told.insert((device, space));
                match Run::new(self, host).evaluate(method, &[Value::Integer(u64::from(space)), Value::Integer(1)]) {
                    Ok(_) => started.told += 1,
                    Err(error) => started.failed(error),
                }
            }
        }
    }

    /// Whether a device is to be told of a space: if it has a region in it,
    /// or is the embedded controller itself, for many of those have their
    /// regions elsewhere.
    fn uses(&mut self, host: &mut dyn Host, device: NodeId, space: u8) -> bool {
        let in_space = |id| matches!(self.tree.object(id), Some(Object::Region(region)) if region.space == Some(space));
        self.tree.children(device).any(|(_, id)| in_space(id)) || space == space::EMBEDDED_CONTROL && self.ids(host, device).has("PNP0C09")
    }

    /// Runs `_INI` of every device that is there, from the root downwards.
    fn start_devices(&mut self, host: &mut dyn Host, began: u64, whole: u64, started: &mut Started) {
        const INI: Seg = Seg(*b"_INI");
        // A device is asked whether it is there only if something depends on
        // the answer.
        let mut on_the_way = BTreeSet::new();
        for id in self.tree.all().filter(|&id| self.tree.seg(id) == Some(INI) && self.is_method(id)) {
            let mut next = self.tree.parent(id);
            while let Some(id) = next.filter(|&id| on_the_way.insert(id)) {
                next = self.tree.parent(id);
            }
        }
        let zones = self.find("\\_TZ");
        // The next one is the last.
        let mut left = alloc::vec![ROOT];
        while let Some(id) = left.pop() {
            if !on_the_way.contains(&id) {
                continue;
            }
            if let Some(Kind::Device | Kind::Processor { .. } | Kind::ThermalZone) = self.kind(id) {
                let there = if self.has_time(host, began, whole) { self.evaluate_at(host, id, "_STA", &[]) } else { return };
                // If nobody knows whether it is there, it is left alone, but
                // not what is below.
                if let Ok(status) = there {
                    let status = self.status_of(status);
                    if status & (PRESENT | WORKS) == 0 {
                        continue;
                    }
                    if status & PRESENT != 0
                        && let Some(method) = self.child(id, "_INI")
                    {
                        self.initialize(host, method, began, whole, started);
                    }
                }
            } else if Some(id) == zones
                && let Some(method) = self.child(id, "_INI")
            {
                self.initialize(host, method, began, whole, started);
            }
            // In the order in which the tables describe them.
            let mut below: Vec<NodeId> = self.children(id).filter(|&child| self.parent(child) == Some(id)).collect();
            below.sort_by(|a, b| b.cmp(a));
            left.extend(below);
        }
    }
}
