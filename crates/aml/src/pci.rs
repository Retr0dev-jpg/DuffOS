//! The PCI bus as the tables describe it: where it begins, which object
//! belongs to a function on it, and which interrupt line a function pulls.

use alloc::vec::Vec;

use crate::error::{Error, Why};
use crate::host::Host;
use crate::machine::{Ids, Machine};
use crate::name::Path;
use crate::namespace::{Kind, NodeId};
use crate::resource::{Resource, only_interrupt, resources};
use crate::value::Value;

/// Where the computer has a PCI bus from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PciRoot {
    pub node: NodeId,
    /// Which of several sets of 256 buses; 0 on nearly every computer.
    pub segment: u16,
    /// The number of the first bus.
    pub bus: u8,
}

/// An interrupt line of the computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line {
    /// Its number, counted through all I/O APICs.
    pub gsi: u32,
    pub level: bool,
    pub active_low: bool,
}

impl Ids {
    pub(crate) fn is_pci_root(&self) -> bool {
        self.has("PNP0A03") || self.has("PNP0A08")
    }
}

/// The pin that a bridge pulls for a device behind it: cards on the slots of a
/// bridge have their four pins turned by one from slot to slot, so that not
/// all of them share a line.
fn pin_of_bridge(pin: u8, device: u8) -> u8 {
    (pin - 1 + device % 4) % 4 + 1
}

/// Which interrupt a link device takes if the firmware has left the choice.
/// The lines of the old devices are the last to be shared: those could never
/// be told apart from a PCI device. On 9 there are the events of the firmware
/// itself, nearly everywhere, and those are not to wait for a driver.
fn best_choice(possible: &[Resource]) -> Option<u32> {
    let lines = possible.iter().filter_map(|resource| match resource {
        &Resource::Irq { gsi, .. } if gsi != 0 => Some(gsi),
        _ => None,
    });
    lines.min_by_key(|gsi| match gsi {
        10 | 11 | 16.. => 0,
        9 => 1,
        3..=7 => 2,
        _ => 3,
    })
}

/// The interrupt at an index among others. A link that is switched off says
/// that it has number 0.
///
/// A PCI device pulls its line down for as long as it wants something. Some
/// tables have the short descriptor here, without the byte that says so, and
/// that would stand for a line that goes up for a moment.
fn line_in(template: &[u8], index: usize) -> Option<Line> {
    let mut lines = resources(template).into_iter().filter_map(|resource| match resource {
        Resource::Irq { gsi, level, active_low, .. } => Some(Line { gsi, level: true, active_low: active_low || !level }),
        _ => None,
    });
    lines.nth(index).filter(|line| line.gsi != 0)
}

/// Looks for a device and a pin in what `_PRT` has answered: a package of
/// packages with the device, the pin counted from 0, who has the line, and
/// which of his it is.
fn entry_for(entries: &[Value], device: u8, pin: u8) -> Option<(&Value, u32)> {
    entries.iter().filter_map(Value::elements).find_map(|entry| {
        let [Value::Integer(address), Value::Integer(its_pin), source, index, ..] = entry else { return None };
        // The lower half is for all functions, whatever stands there.
        if address >> 16 != u64::from(device) || *its_pin != u64::from(pin - 1) {
            return None;
        }
        // Some tables have these two the other way round.
        let (source, index) = if index.integer().is_none() { (index, source) } else { (source, index) };
        Some((source, u32::try_from(index.integer()?).ok()?))
    })
}

impl Machine {
    /// Where the PCI buses begin, for those that are there.
    pub fn pci_roots(&mut self, host: &mut dyn Host) -> Vec<PciRoot> {
        let devices: Vec<NodeId> = self.devices().filter(|&id| self.kind(id) == Some(Kind::Device)).collect();
        let mut roots = Vec::new();
        for node in devices {
            if !self.ids(host, node).is_pci_root() || self.status(host, node) & 1 == 0 {
                continue;
            }
            // The first of the numbers it passes on. `_BBN` is the number at
            // the start of the computer, and wrong where there are several.
            let passed_on = self.resources(host, node).unwrap_or_default().into_iter().find_map(|resource| match resource {
                Resource::Bus { first, .. } => Some(first),
                _ => None,
            });
            let bus = passed_on.map(u64::from).or_else(|| self.number(host, node, "_BBN")).unwrap_or(0);
            let segment = self.number(host, node, "_SEG").unwrap_or(0);
            if let (Ok(segment), Ok(bus)) = (segment.try_into(), bus.try_into()) {
                roots.push(PciRoot { node, segment, bus });
            }
        }
        roots
    }

    /// A number a device has; `None` for whatever else it says.
    fn number(&mut self, host: &mut dyn Host, node: NodeId, name: &str) -> Option<u64> {
        self.evaluate_at(host, node, name, &[]).ok()??.integer()
    }

    /// The object for a function of a PCI bus. `way` leads there from the
    /// root: device and function of each bridge that is on the way, and at
    /// last those of the function itself.
    pub fn pci_node(&mut self, host: &mut dyn Host, root: &PciRoot, way: &[(u8, u8)]) -> Option<NodeId> {
        way.iter().try_fold(root.node, |bridge, &(device, function)| {
            let below: Vec<NodeId> = self.children(bridge).filter(|&id| self.kind(id) == Some(Kind::Device)).collect();
            let wanted = u64::from(device) << 16 | u64::from(function);
            let mut same: Vec<NodeId> = below.into_iter().filter(|&id| self.number(host, id, "_ADR") == Some(wanted)).collect();
            // A table for several boards can describe the same place more than
            // once, and has only one of them there.
            if same.len() > 1 {
                let there = same.iter().position(|&id| self.status(host, id) & 1 != 0)?;
                same.swap(0, there);
            }
            same.first().copied()
        })
    }

    /// The interrupt line of a function of a PCI bus; `way` as for
    /// [`Machine::pci_node`], and `pin` is what the function says itself, 1 for
    /// `INTA#` to 4. `None` if the tables do not know. Before this the
    /// firmware has to be told by `\_PIC` that the I/O APICs are in use, since
    /// the lines are different ones without them.
    pub fn pci_line(&mut self, host: &mut dyn Host, root: &PciRoot, way: &[(u8, u8)], pin: u8) -> Result<Option<Line>, Error> {
        if !(1..=4).contains(&pin) {
            return Ok(None);
        }
        let mut pin = pin;
        // From the bus the function is on towards the root, until somebody
        // knows more.
        for (at, &(device, _)) in way.iter().enumerate().rev() {
            if let Some(bridge) = self.pci_node(host, root, &way[..at])
                && let Some(table) = self.evaluate_at(host, bridge, "_PRT", &[])?
            {
                let Value::Package(entries) = &table else {
                    return Err(Why::WrongKind { wanted: "a package", found: table.words() }.into());
                };
                if let Some((source, index)) = entry_for(entries, device, pin) {
                    return self.line_from(host, bridge, source, index);
                }
            }
            pin = pin_of_bridge(pin, device);
        }
        Ok(None)
    }

    /// The line that an entry of `_PRT` leads to.
    fn line_from(&mut self, host: &mut dyn Host, bridge: NodeId, source: &Value, index: u32) -> Result<Option<Line>, Error> {
        let link = match source {
            // No link. Lines of PCI devices go by their level, which is low.
            Value::Integer(_) => return Ok(Some(Line { gsi: index, level: true, active_low: true })),
            &Value::Name(link) => Some(link),
            Value::Text(name) => core::str::from_utf8(name).ok().and_then(Path::parse).and_then(|path| self.find_from(bridge, &path)),
            _ => None,
        };
        link.map_or(Ok(None), |link| self.line_of_link(host, link, index as usize))
    }

    /// The interrupt of a link device: a switch of the chipset between the pins
    /// of the bus and the lines of the computer. If the firmware has not set
    /// it, it is set now.
    fn line_of_link(&mut self, host: &mut dyn Host, link: NodeId, index: usize) -> Result<Option<Line>, Error> {
        // Bit 0: it is there. Bit 1: it is switched on.
        let status = self.status(host, link);
        if status & 1 == 0 {
            return Ok(None);
        }
        let on = status & 2 != 0;
        let current = self.template(host, link, "_CRS")?;
        let current = current.as_deref().and_then(|current| line_in(current, index));
        // One with several lines is left as it is: they can only be set
        // together.
        if on && current.is_some() || index > 0 {
            return Ok(current.filter(|_| on));
        }
        // It can be off and remember a number, which is then what the firmware
        // meant, if it is one of those it can have.
        let possible = self.template(host, link, "_PRS")?.unwrap_or_default();
        let remembered = current.and_then(|line| only_interrupt(&possible, line.gsi));
        let setting = remembered.or_else(|| only_interrupt(&possible, best_choice(&resources(&possible))?));
        let Some(setting) = setting else { return Ok(None) };
        // Some never say in `_CRS` what was set, but that of the time before.
        // As in Linux it counts as set if nothing went wrong.
        let set = line_in(&setting, 0);
        let done = self.evaluate_at(host, link, "_SRS", &[Value::Buffer(setting)])?;
        Ok(done.and(set))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pins_are_turned_from_slot_to_slot() {
        let turned: Vec<u8> = (0..5).map(|device| pin_of_bridge(1, device)).collect();
        assert_eq!(turned, [1, 2, 3, 4, 1]);
        assert_eq!((pin_of_bridge(4, 1), pin_of_bridge(3, 0), pin_of_bridge(4, 255)), (1, 3, 3));
    }

    #[test]
    fn the_lines_of_the_old_devices_are_taken_last() {
        let choice = |lines: &[u32]| {
            let lines: Vec<Resource> =
                lines.iter().map(|&gsi| Resource::Irq { gsi, level: true, active_low: true, shared: true, wakes: false }).collect();
            best_choice(&lines)
        };
        assert_eq!(choice(&[3, 4, 5, 7, 9, 10, 11, 12, 14, 15]), Some(10));
        assert_eq!(choice(&[3, 4, 9, 12]), Some(9));
        assert_eq!(choice(&[1, 12, 5, 3]), Some(5));
        assert_eq!(choice(&[0, 14, 15]), Some(14));
        assert_eq!(choice(&[4, 21, 22]), Some(21));
        assert_eq!((choice(&[0]), choice(&[])), (None, None));
    }
}
