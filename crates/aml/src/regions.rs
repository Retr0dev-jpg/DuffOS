//! The parts of the computer that a table reads and writes: where a region
//! lies, the accesses that a field in it takes, and the locks that keep others
//! out meanwhile.
//!
//! Every access goes through the [`Host`](crate::Host), which can refuse it.
//! Which accesses there are, how wide they are and in which order they come is
//! what the reference interpreter does, since a register can do something when
//! it is only looked at.

use alloc::string::String;
use alloc::vec::Vec;

use crate::code::HEADER;
use crate::error::Why;
use crate::field::{Beside, Field, Within, bits_of, ones};
use crate::host::Space;
use crate::machine::ids_in;
use crate::name::Seg;
use crate::namespace::{Kind, NodeId, Object};
use crate::run::{Operand, Run};
use crate::value::{Place, Style, Value, little_endian, read_bits, room};

/// The numbers of the spaces, as an `OperationRegion` has them.
pub(crate) mod space {
    pub const MEMORY: u8 = 0;
    pub const IO: u8 = 1;
    pub const PCI_CONFIG: u8 = 2;
    pub const EMBEDDED_CONTROL: u8 = 3;
    pub const CMOS: u8 = 5;
}

/// What one access counts for. It takes about as long as some hundred steps of
/// a method, but the clock is looked at each time anyway.
const ACCESS_STEPS: usize = 4;

/// How many fields can be behind each other: a field that is reached through a
/// register, which is itself reached through another. Real tables have one, or
/// two. Each level needs the one below twice for every access.
pub(crate) const MOST_BEHIND: u8 = 4;

/// The memory that a mutex takes for as long as somebody has it.
const HELD_BYTES: usize = 2 * size_of::<(NodeId, u32)>();

/// A part of memory, of the ports or of another space.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Region {
    /// The number of its space; none if it is one of the computer's tables.
    pub space: Option<u8>,
    pub area: Area,
}

/// Where a region is.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Area {
    /// Something in its description could not be worked out when a table was
    /// loaded, because it names what came later. It stands here in the table.
    Later { table: u16, at: u32, end: u32, scope: NodeId },
    /// In the space that the host knows; none as long as nobody asked which
    /// device on the PCI bus it is.
    At { address: u64, length: u64, space: Option<Space> },
    /// One of the computer's tables with its header. It can only be read.
    Table(&'static [u8]),
}

/// How many bytes one access can have, of `left` that are wanted from this
/// address on. Memory and the configuration of a device are read only at
/// multiples of the width; ports take what they are given.
fn width_at(space: Space, address: u64, left: u8) -> u8 {
    let widest = match space {
        Space::Memory => 1 << address.trailing_zeros().min(3),
        Space::PciConfig { .. } => 1 << address.trailing_zeros().min(2),
        Space::Io => 4,
        Space::EmbeddedControl | Space::Cmos => 1,
    };
    (1 << left.max(1).ilog2()).min(widest)
}

impl Run<'_> {
    // Fields.

    pub fn region_field(&self, id: NodeId) -> Result<Field, Why> {
        match self.machine.tree.object(id) {
            Some(&Object::Field(field)) => Ok(field),
            _ => Err(Why::Gone),
        }
    }

    /// The bits of a field, the lowest first.
    pub fn read_bits_of(&mut self, field: Field) -> Result<Vec<u8>, Why> {
        self.find_regions(field)?;
        self.with_lock(field.manner.locked, |run| run.read_pieces(field))
    }

    /// Puts bits into a field. What `source` is too short for becomes 0, and
    /// what is too much is left out.
    pub fn write_bits_of(&mut self, field: Field, source: &[u8]) -> Result<(), Why> {
        self.find_regions(field)?;
        self.with_lock(field.manner.locked, |run| run.write_pieces(field, source))
    }

    /// Finds out where all the regions are that a field leads to. That can run
    /// a method, which takes a good part of the stack, and so it is done before
    /// the first access and not below registers that are behind each other.
    fn find_regions(&mut self, field: Field) -> Result<(), Why> {
        if let Within::Region(region) = field.within {
            return self.area(region).map(|_| ());
        }
        let mut left = alloc::vec![field.within];
        while let Some(within) = left.pop() {
            match within {
                Within::Region(region) => drop(self.area(region)?),
                Within::Index { index, data } => left.extend([self.region_field(data)?.within, self.region_field(index)?.within]),
                Within::Bank { region, bank, .. } => {
                    left.push(self.region_field(bank)?.within);
                    self.area(region)?;
                }
            }
        }
        Ok(())
    }

    fn read_pieces(&mut self, field: Field) -> Result<Vec<u8>, Why> {
        let access = usize::from(field.manner.access);
        let bytes = field.bits.div_ceil(8) as usize + 2 * access;
        self.machine.rules().fits(bytes)?;
        self.has_room(2 * bytes)?;
        let mut whole = room(bytes)?;
        for piece in field.pieces() {
            let value = self.read_access(field, piece.at)?;
            whole.extend_from_slice(&value.to_le_bytes()[..access]);
        }
        let first = field.pieces().next().map_or(0, |piece| piece.shift);
        read_bits(&whole, first, field.bits).ok_or(Why::OutOfMemory)
    }

    fn write_pieces(&mut self, field: Field, source: &[u8]) -> Result<(), Why> {
        let whole = 8 * u32::from(field.manner.access);
        for piece in field.pieces() {
            let own = ones(piece.bits) << piece.shift;
            let beside = match field.manner.beside {
                // Both of these can be more than the access has: the register
                // that an index field goes through can be wider.
                Beside::Stay if piece.bits < whole => self.read_access(field, piece.at)?,
                Beside::Ones => u64::MAX,
                Beside::Stay | Beside::Zeros => 0,
            };
            let value = bits_of(source, piece.from, piece.bits) << piece.shift | beside & !own;
            self.write_access(field, piece.at, value)?;
        }
        Ok(())
    }

    fn read_access(&mut self, field: Field, at: u64) -> Result<u64, Why> {
        match field.within {
            Within::Region(region) => self.access(region, at, field.manner.access, None),
            Within::Bank { region, bank, value } => {
                self.select(bank, value)?;
                self.access(region, at, field.manner.access, None)
            }
            Within::Index { index, data } => {
                self.select(index, at)?;
                let data = self.region_field(data)?;
                if data.bits > 64 {
                    return Err(Why::BadValue("the register for the data of others has more than 64 bits"));
                }
                Ok(little_endian(&self.read_pieces(data)?))
            }
        }
    }

    fn write_access(&mut self, field: Field, at: u64, value: u64) -> Result<(), Why> {
        let own = ones(8 * u32::from(field.manner.access));
        match field.within {
            Within::Region(region) => self.access(region, at, field.manner.access, Some(value & own)).map(|_| ()),
            Within::Bank { region, bank, value: number } => {
                self.select(bank, number)?;
                self.access(region, at, field.manner.access, Some(value & own)).map(|_| ())
            }
            Within::Index { index, data } => {
                self.select(index, at)?;
                let data = self.region_field(data)?;
                self.write_pieces(data, &value.to_le_bytes())
            }
        }
    }

    /// Says in a register which of others is meant.
    fn select(&mut self, register: NodeId, number: u64) -> Result<(), Why> {
        let field = self.region_field(register)?;
        // Cut off, it would be the number of another one.
        if number & !ones(field.bits) != 0 {
            return Err(Why::BadValue("the number of a register is too large for the field it goes into"));
        }
        self.write_pieces(field, &number.to_le_bytes())
    }

    // Regions.

    /// Reads or writes up to eight bytes of a region.
    pub fn access(&mut self, region: NodeId, at: u64, bytes: u8, write: Option<u64>) -> Result<u64, Why> {
        let area = self.area(region)?;
        let length = match area {
            Area::At { length, .. } => length,
            Area::Table(table) => table.len() as u64,
            Area::Later { .. } => return Err(Why::Gone),
        };
        let end = at.saturating_add(u64::from(bytes));
        if end > length {
            let beyond = Why::BeyondEnd { index: end - 1, length: usize::try_from(length).unwrap_or(usize::MAX) };
            // The last access of a region may be wider than what is left of
            // it: other systems overlook that, and so tables have it.
            if length.checked_next_multiple_of(u64::from(bytes)).is_none_or(|length| end > length) {
                return Err(beyond);
            }
            self.remark(format_args!("an access of {bytes} bytes goes over the end of a region with {length}"));
        }
        let (address, space) = match area {
            Area::At { address, space, .. } => (address, space.ok_or(Why::Gone)?),
            Area::Table(table) => {
                self.step(ACCESS_STEPS)?;
                if write.is_some() {
                    return Err(Why::BadValue("a table of the computer can only be read"));
                }
                let from = usize::try_from(at).unwrap_or(usize::MAX).min(table.len());
                let end = (from + usize::from(bytes)).min(table.len());
                return Ok(little_endian(&table[from..end]));
            }
            Area::Later { .. } => return Err(Why::Gone),
        };
        let mut value = 0;
        let mut done = 0;
        while done < bytes {
            let here = address.checked_add(at + u64::from(done)).ok_or(Why::BadValue("a region that goes over the last address"))?;
            let width = width_at(space, here, bytes - done);
            let (shift, mask) = (8 * u32::from(done), ones(8 * u32::from(width)));
            // Each one can take long where a device has to answer.
            self.step(ACCESS_STEPS)?;
            self.time_left()?;
            match write {
                Some(value) => self.host.write(space, here, width, value >> shift & mask),
                None => self.host.read(space, here, width).map(|read| value |= (read & mask) << shift),
            }
            .map_err(|fault| Why::Access { space, address: here, fault })?;
            done += width;
        }
        Ok(value)
    }

    /// Where a region is, worked out if nobody has asked so far.
    fn area(&mut self, id: NodeId) -> Result<Area, Why> {
        let region = self.region(id)?;
        let area = match region.area {
            Area::Later { .. } => self.settle_region(id)?,
            area => area,
        };
        let Area::At { address, length, space: None } = area else { return Ok(area) };
        let space = match region.space {
            Some(space::MEMORY) => Space::Memory,
            Some(space::IO) => Space::Io,
            Some(space::PCI_CONFIG) => self.pci_function(id)?,
            Some(space::EMBEDDED_CONTROL) => Space::EmbeddedControl,
            Some(space::CMOS) => Space::Cmos,
            Some(other) => return Err(Why::Unsupported(space_name(other))),
            None => return Err(Why::Gone),
        };
        self.set_area(id, Area::At { address, length, space: Some(space) })
    }

    fn region(&self, id: NodeId) -> Result<Region, Why> {
        match self.machine.tree.object(id) {
            Some(&Object::Region(region)) => Ok(region),
            _ => Err(Why::Gone),
        }
    }

    fn set_area(&mut self, id: NodeId, area: Area) -> Result<Area, Why> {
        match self.machine.tree.object_mut(id) {
            Some(Object::Region(region)) => region.area = area,
            _ => return Err(Why::Gone),
        }
        Ok(area)
    }

    /// Works out the address and the length of a region, if that has not been
    /// done.
    pub fn settle_region(&mut self, id: NodeId) -> Result<Area, Why> {
        let region = self.region(id)?;
        let Area::Later { table, at, end, scope } = region.area else { return Ok(region.area) };
        let is_table = region.space.is_none();
        let area = self.aside(
            |run| {
                run.enter_terms(table, at, end, scope)?;
                run.ask_for(if is_table { 3 } else { 2 })
            },
            |run| run.area_given(is_table),
        )?;
        self.set_area(id, area)
    }

    /// The place of a region from what its description takes: an address and a
    /// length, or what one of the computer's tables says in its header.
    pub fn area_given(&mut self, is_table: bool) -> Result<Area, Why> {
        if is_table {
            return self.table_asked_for()?.map(Area::Table).ok_or(Why::BadValue("this computer has no such table"));
        }
        let length = self.pop_integer()?;
        let address = self.pop_integer()?;
        Ok(Area::At { address, length, space: None })
    }

    /// The table of the computer with the signature, the maker and the name
    /// that have been given. An empty text fits everything.
    pub fn table_asked_for(&mut self) -> Result<Option<&'static [u8]>, Why> {
        let mut texts = [const { Vec::new() }; 3];
        for text in texts.iter_mut().rev() {
            *text = self.pop_text()?;
        }
        let [signature, maker, name] = texts;
        // In the header they stand one after the other, filled up with zeros.
        let fits = |table: &[u8], from: usize, length: usize, text: &[u8]| {
            let there = table.get(from..from + length).unwrap_or_default();
            text.len() <= length && there.iter().enumerate().all(|(at, &byte)| byte == text.get(at).copied().unwrap_or(0))
        };
        for number in 0.. {
            self.step(1)?;
            let Some(table) = self.host.table(number) else { break };
            let good = table.len() >= HEADER as usize
                && fits(table, 0, 4, &signature)
                && (maker.is_empty() || fits(table, 10, 6, &maker))
                && (name.is_empty() || fits(table, 16, 8, &name));
            if good {
                return Ok(Some(table));
            }
        }
        Ok(None)
    }

    pub fn pop_text(&mut self) -> Result<Vec<u8>, Why> {
        let operand = self.pop();
        let operand = self.data(operand)?;
        self.machine.rules().text(self.see(&operand)?, Style::Plain)
    }

    // The PCI bus.

    /// Which function of the PCI bus a region belongs to: that of the device
    /// it is in. A table says only where on its bus a device is, so the number
    /// of the bus is asked for bridge by bridge.
    fn pci_function(&mut self, region: NodeId) -> Result<Space, Why> {
        // The device, then those it is in, up to the bridge between processor
        // and bus.
        let mut way = Vec::new();
        let mut root = None;
        let mut next = self.machine.tree.parent(region);
        while let Some(id) = next {
            self.step(1)?;
            if self.machine.tree.kind(id) == Some(Kind::Device) {
                if self.is_root_bridge(id)? {
                    root = Some(id);
                    break;
                }
                way.push(id);
            }
            next = self.machine.tree.parent(id);
        }
        let mut bus = 0;
        if let Some(root) = root {
            if self.number_of(root, *b"_SEG")?.unwrap_or(0) != 0 {
                return Err(Why::Unsupported("a PCI segment other than the first"));
            }
            bus = self.number_of(root, *b"_BBN")?.unwrap_or(0) as u8;
        }
        if way.is_empty() {
            let (device, function) = self.pci_address(root)?.unwrap_or_default();
            return Ok(Space::PciConfig { bus, device, function });
        }
        let mut place = Space::PciConfig { bus, device: 0, function: 0 };
        while let Some(id) = way.pop() {
            // One without an address is no function of its own.
            let Some((device, function)) = self.pci_address(Some(id))? else { continue };
            place = Space::PciConfig { bus, device, function };
            if way.is_empty() {
                break;
            }
            // What it says it is: 1 is a bridge to another bus, 2 one to a
            // card of the kind that laptops had.
            match self.pci_byte(place, 0x0e)? {
                0xff => return Err(Why::BadValue("a device behind a bridge that is not there")),
                kind if matches!(kind & 0x7f, 1 | 2) => {
                    bus = self.pci_byte(place, 0x19)?;
                    if bus == 0 {
                        return Err(Why::BadValue("a device behind a bridge without a bus"));
                    }
                }
                _ => {}
            }
        }
        Ok(place)
    }

    fn pci_byte(&mut self, space: Space, address: u64) -> Result<u8, Why> {
        self.step(ACCESS_STEPS)?;
        self.time_left()?;
        self.host.read(space, address, 1).map(|byte| byte as u8).map_err(|fault| Why::Access { space, address, fault })
    }

    /// The device and the function that `_ADR` names.
    fn pci_address(&mut self, id: Option<NodeId>) -> Result<Option<(u8, u8)>, Why> {
        let Some(id) = id else { return Ok(None) };
        let Some(address) = self.number_of(id, *b"_ADR")? else { return Ok(None) };
        let (device, function) = (address >> 16, address & 0xffff);
        if device > 31 || function > 7 {
            return Err(Why::BadValue("an _ADR that is no place on a PCI bus"));
        }
        Ok(Some((device as u8, function as u8)))
    }

    fn is_root_bridge(&mut self, id: NodeId) -> Result<bool, Why> {
        for name in [*b"_HID", *b"_CID"] {
            let ids: Vec<String> = match self.value_of(id, name) {
                Ok(ids) => ids.as_ref().map(ids_in).unwrap_or_default(),
                // Not knowing it is not the same as knowing that it is none.
                Err(why) if why.ends_everything() || why == Why::TooDeep => return Err(why),
                Err(_) => continue,
            };
            if ids.iter().any(|id| id == "PNP0A03" || id == "PNP0A08") {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn number_of(&mut self, id: NodeId, name: [u8; 4]) -> Result<Option<u64>, Why> {
        let Some(value) = self.value_of(id, name)? else { return Ok(None) };
        self.integer(Operand::Here(value)).map(Some)
    }

    /// The value of something directly below an object, in the middle of
    /// something else.
    fn value_of(&mut self, id: NodeId, name: [u8; 4]) -> Result<Option<Value>, Why> {
        let Some(id) = self.machine.tree.child(id, Seg(name)) else { return Ok(None) };
        let begin = |run: &mut Self| match run.machine.tree.object(id) {
            Some(&Object::Method { body, .. }) => run.start(id, body, Default::default()),
            _ => run.push(Operand::At(Place::node(id))),
        };
        self.aside(begin, |run| run.pop_value()).map(Some)
    }

    // Locks.

    /// Does something while the firmware is kept out, if that is wanted.
    fn with_lock<T>(&mut self, wanted: bool, inside: impl FnOnce(&mut Self) -> Result<T, Why>) -> Result<T, Why> {
        if !wanted {
            return inside(self);
        }
        let lock = self.machine.global_lock;
        if !self.take_mutex(lock)? {
            return Err(Why::LockedOut);
        }
        let done = inside(self);
        self.release_mutex(lock);
        done
    }

    /// Takes a mutex, and says whether it could be had. Nothing else runs in
    /// the meantime, so each but one is always free: that one the firmware may
    /// have.
    pub fn take_mutex(&mut self, id: NodeId) -> Result<bool, Why> {
        if let Some(count) = self.held.get_mut(&id) {
            *count = count.saturating_add(1);
            return Ok(true);
        }
        self.spend(HELD_BYTES)?;
        if id == self.machine.global_lock && !self.host.global_lock(true) {
            self.give_back(HELD_BYTES);
            // Whoever waits for it in a loop does so for a limited time.
            return self.time_left().map(|_| false);
        }
        self.held.insert(id, 1);
        Ok(true)
    }

    /// Gives a mutex back that was taken as often as this is called. `false`
    /// if it was not taken.
    pub fn release_mutex(&mut self, id: NodeId) -> bool {
        match self.held.get_mut(&id) {
            None => return false,
            Some(count @ 2..) => {
                *count -= 1;
                return true;
            }
            Some(_) => {}
        }
        self.held.remove(&id);
        self.give_back(HELD_BYTES);
        if id == self.machine.global_lock {
            self.host.global_lock(false);
        }
        true
    }

    /// At the end nothing stays locked, whatever a method has forgotten.
    pub fn release_all(&mut self) {
        while let Some((&id, count)) = self.held.iter_mut().next() {
            *count = 1;
            self.release_mutex(id);
        }
    }
}

/// The spaces that the specification knows and nobody here has a way to.
fn space_name(space: u8) -> &'static str {
    match space {
        4 => "a region on the SMBus",
        6 => "a region behind the address of a PCI device",
        7 => "a region of the IPMI",
        8 => "a region of single lines (GPIO)",
        9 => "a region on a serial bus",
        10 => "a region of a communication channel (PCC)",
        11 => "a region of a runtime service (PRM)",
        0x7f => "a region of fixed hardware",
        _ => "a region of a kind that only the maker knows",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_access_is_as_wide_as_its_space_and_its_address_allow() {
        let pci = Space::PciConfig { bus: 0, device: 0, function: 0 };
        for (space, address, left, width) in [
            (Space::Memory, 0x1000, 8, 8),
            (Space::Memory, 0, 8, 8),
            (Space::Memory, 0x1004, 8, 4),
            (Space::Memory, 0x1002, 3, 2),
            (Space::Memory, 0x1001, 8, 1),
            (pci, 0x40, 8, 4),
            (pci, 0x42, 4, 2),
            (Space::Io, 0x71, 8, 4),
            (Space::Io, 0x71, 2, 2),
            (Space::EmbeddedControl, 0, 8, 1),
            (Space::Cmos, 0x10, 4, 1),
        ] {
            assert_eq!(width_at(space, address, left), width, "{space:?} {address:#x} {left}");
        }
    }
}
