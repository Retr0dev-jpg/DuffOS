//! What a device takes up of the computer: `_CRS` and `_PRS`.
//!
//! Such an answer is a buffer full of descriptors (chapter 6.4), small ones
//! with their length in the first byte and large ones with two bytes for it. A
//! descriptor that is not known, or in which something cannot be right, is
//! passed over; one that is longer than what is left ends the list.

use alloc::vec::Vec;
use core::fmt;

use crate::error::{Error, Why};
use crate::host::Host;
use crate::machine::Machine;
use crate::name::Path;
use crate::namespace::NodeId;
use crate::value::{Value, little_endian};

/// One thing a device takes up, or passes on to those behind it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resource {
    /// An interrupt line. In `_PRS` each that can be chosen is one of these.
    Irq {
        gsi: u32,
        /// It goes on for as long as the line has its level, and is not only
        /// about the moment in which that changes.
        level: bool,
        active_low: bool,
        shared: bool,
        wakes: bool,
    },
    /// A channel for transfers. `request` is there for the lines of newer
    /// controllers, which are not tied to a channel.
    Dma { channel: u16, request: Option<u16> },
    /// Ports. The length can be 0x10000. For this and all others with a
    /// length, the end can be worked out by adding it: a range that goes over
    /// the last address is left out.
    Io { base: u16, length: u32 },
    Memory { base: u64, length: u64, writable: bool },
    /// Addresses that a bridge passes on. What the devices behind it see at
    /// `base`, the processor sees at `base + translation`; for a place further
    /// down that is a number below 0, so it takes a `wrapping_add`.
    Window { kind: WindowKind, base: u64, length: u64, translation: u64 },
    /// Numbers of PCI buses.
    Bus { first: u16, count: u16 },
    /// A device on an I2C bus. For this and the next three, `controller` is
    /// the name of whoever has the bus; [`Machine::find_from`] has the object.
    I2c { address: u16, speed_hz: u32, ten_bit: bool, controller: Path },
    /// A line of a chip that has many, for an interrupt or to be set and read.
    Gpio { pin: u16, interrupt: Option<PinInterrupt>, pull: Pull, controller: Path },
    /// `idle_high` and `second_edge` are the two bits of what is called the
    /// mode of an SPI device.
    Spi { selection: u16, speed_hz: u32, word_bits: u8, idle_high: bool, second_edge: bool, controller: Path },
    Uart { baud: u32, word_bits: u8, controller: Path },
}

/// As the log names it, behind "uses".
impl fmt::Display for Resource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let when = |level, active| match (level, active) {
            (true, Active::Low) => "level, active low",
            (true, _) => "level, active high",
            (false, Active::Low) => "edge, active low",
            (false, Active::High) => "edge, active high",
            (false, Active::Both) => "both edges",
        };
        match self {
            &Resource::Irq { gsi, level, active_low, .. } => {
                write!(f, "interrupt {gsi} ({})", when(level, if active_low { Active::Low } else { Active::High }))
            }
            Resource::Dma { channel, request: None } => write!(f, "DMA channel {channel}"),
            Resource::Dma { channel, request: Some(request) } => write!(f, "DMA channel {channel} for request {request}"),
            &Resource::Io { base, length } => write!(f, "ports {base:#x} to {:#x}", u32::from(base) + length.max(1) - 1),
            &Resource::Memory { base, length, .. } => write!(f, "memory {base:#x} to {:#x}", base + (length.max(1) - 1)),
            &Resource::Window { kind, base, length, translation } => {
                let kind = if kind == WindowKind::Io { "ports" } else { "memory" };
                let first = base.wrapping_add(translation);
                write!(f, "{kind} {first:#x} to {:#x} for what is behind it", first.wrapping_add(length.max(1) - 1))
            }
            &Resource::Bus { first, count } => write!(f, "PCI buses {first} to {}", u32::from(first) + u32::from(count.max(1)) - 1),
            Resource::I2c { address, speed_hz, controller, .. } => write!(f, "address {address:#x} on the I2C bus of {controller} ({} kHz)", speed_hz / 1000),
            Resource::Gpio { pin, interrupt: Some(interrupt), controller, .. } => {
                write!(f, "pin {pin} of {controller} as interrupt ({})", when(interrupt.level, interrupt.active))
            }
            Resource::Gpio { pin, interrupt: None, controller, .. } => write!(f, "pin {pin} of {controller}"),
            Resource::Spi { selection, speed_hz, controller, .. } => write!(f, "line {selection} on the SPI bus of {controller} ({} kHz)", speed_hz / 1000),
            Resource::Uart { baud, controller, .. } => write!(f, "the serial port of {controller} ({baud} baud)"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowKind {
    Memory,
    Io,
}

/// When a line is an interrupt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinInterrupt {
    pub level: bool,
    pub active: Active,
    pub shared: bool,
    pub wakes: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Active {
    High,
    Low,
    /// Each change counts.
    Both,
}

/// What keeps a line at its level while nobody drives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pull {
    /// As the firmware has left it.
    Default,
    Up,
    Down,
    None,
}

/// The first bytes of the descriptors that are read here. For a small one the
/// lowest three bits are its length.
mod tag {
    pub const IRQ: u8 = 0x20;
    pub const DMA: u8 = 0x28;
    pub const IO: u8 = 0x40;
    pub const FIXED_IO: u8 = 0x48;
    pub const FIXED_DMA: u8 = 0x50;
    pub const END: u8 = 0x78;
    pub const MEMORY_24: u8 = 0x81;
    pub const REGISTER: u8 = 0x82;
    pub const MEMORY_32: u8 = 0x85;
    pub const FIXED_MEMORY_32: u8 = 0x86;
    pub const DWORD_SPACE: u8 = 0x87;
    pub const WORD_SPACE: u8 = 0x88;
    pub const INTERRUPTS: u8 = 0x89;
    pub const QWORD_SPACE: u8 = 0x8a;
    pub const EXTENDED_SPACE: u8 = 0x8b;
    pub const GPIO: u8 = 0x8c;
    pub const SERIAL_BUS: u8 = 0x8e;
}

/// A descriptor. The places in it count from its first byte, as in the tables
/// of the specification.
#[derive(Clone, Copy)]
struct Descriptor<'a> {
    tag: u8,
    bytes: &'a [u8],
}

impl<'a> Descriptor<'a> {
    /// A number of so many bytes.
    fn number(self, at: usize, bytes: usize) -> Option<u64> {
        Some(little_endian(self.bytes.get(at..at.checked_add(bytes)?)?))
    }

    fn byte(self, at: usize) -> Option<u8> {
        self.bytes.get(at).copied()
    }

    fn word(self, at: usize) -> Option<u16> {
        Some(self.number(at, 2)? as u16)
    }

    fn dword(self, at: usize) -> Option<u32> {
        Some(self.number(at, 4)? as u32)
    }

    /// The name of another device, which ends with a 0. It is copied for each
    /// resource, so one that is longer than any device lies deep is none.
    fn name(self, at: usize) -> Option<Path> {
        const LONGEST: usize = 255;
        let name = self.bytes.get(at..)?;
        let end = name.iter().position(|&letter| letter == 0).unwrap_or(name.len());
        Path::parse(core::str::from_utf8(name.get(..end.min(LONGEST + 1))?).ok()?).filter(|_| end <= LONGEST)
    }
}

/// The descriptors of a buffer, up to the one that says it is the last.
fn descriptors(mut template: &[u8]) -> impl Iterator<Item = Descriptor<'_>> {
    core::iter::from_fn(move || {
        let &first = template.first()?;
        let (tag, length) = if first & 0x80 == 0 {
            (first & 0x78, 1 + usize::from(first & 7))
        } else {
            (first, 3 + little_endian(template.get(1..3)?) as usize)
        };
        let (bytes, rest) = template.split_at_checked(length)?;
        template = rest;
        (tag != tag::END).then_some(Descriptor { tag, bytes })
    })
}

/// An interrupt as one bit in 16. Without the byte for it, it is one of the
/// old kind: a moment, and nobody else on the line.
fn irq_flags(descriptor: Descriptor) -> (bool, bool, bool, bool) {
    let flags = descriptor.byte(3).unwrap_or(1);
    (flags & 1 == 0, flags & 8 != 0, flags & 0x10 != 0, flags & 0x20 != 0)
}

/// The numbers of a list of interrupts, unless they are lines of another chip
/// and not of the computer's I/O APICs.
fn interrupt_numbers<'a>(descriptor: Descriptor<'a>) -> impl Iterator<Item = u32> + 'a {
    let count = usize::from(descriptor.byte(4).unwrap_or(0));
    // Behind the numbers there is an index and the name of that chip.
    let of_another = descriptor.byte(6 + 4 * count).is_some_and(|letter| letter != 0);
    (0..if of_another { 0 } else { count }).map_while(move |at| descriptor.dword(5 + 4 * at))
}

/// What is in a buffer of `_CRS` or `_PRS`.
///
/// Three bytes can stand for sixteen interrupts, so the list of a table that is
/// broken could be a hundred times as large as the table. No device has even a
/// hundred of these, and after some hundreds the rest is left out.
pub fn resources(template: &[u8]) -> Vec<Resource> {
    const MOST: usize = 256;
    let mut found = Vec::new();
    for descriptor in descriptors(template) {
        if found.len() >= MOST {
            break;
        }
        // A descriptor without a part that it has to have says nothing.
        let _ = read(descriptor, &mut found);
    }
    found
}

fn read(descriptor: Descriptor, found: &mut Vec<Resource>) -> Option<()> {
    match descriptor.tag {
        tag::IRQ => {
            let lines = descriptor.word(1)?;
            let (level, active_low, shared, wakes) = irq_flags(descriptor);
            let lines = (0..16).filter(|line| lines >> line & 1 != 0);
            found.extend(lines.map(|gsi| Resource::Irq { gsi, level, active_low, shared, wakes }));
        }
        tag::INTERRUPTS => {
            let flags = descriptor.byte(3)?;
            let (level, active_low, shared, wakes) = (flags & 2 == 0, flags & 4 != 0, flags & 8 != 0, flags & 0x10 != 0);
            found.extend(interrupt_numbers(descriptor).map(|gsi| Resource::Irq { gsi, level, active_low, shared, wakes }));
        }
        tag::DMA => {
            let channels = descriptor.byte(1)?;
            let channels = (0..8).filter(|channel| channels >> channel & 1 != 0);
            found.extend(channels.map(|channel| Resource::Dma { channel, request: None }));
        }
        tag::FIXED_DMA => found.push(Resource::Dma { channel: descriptor.word(3)?, request: Some(descriptor.word(1)?) }),
        tag::IO => ports(found, descriptor.word(2)?, descriptor.byte(7)?.into()),
        // Ten address lines are all that such a device looks at.
        tag::FIXED_IO => ports(found, descriptor.word(1)? & 0x3ff, descriptor.byte(3)?.into()),
        tag::MEMORY_24 => memory(found, descriptor, u64::from(descriptor.word(4)?) << 8, u64::from(descriptor.word(10)?) << 8)?,
        tag::MEMORY_32 => memory(found, descriptor, descriptor.number(4, 4)?, descriptor.number(16, 4)?)?,
        tag::FIXED_MEMORY_32 => memory(found, descriptor, descriptor.number(4, 4)?, descriptor.number(8, 4)?)?,
        tag::WORD_SPACE => space(descriptor, 6, 2, found)?,
        tag::DWORD_SPACE => space(descriptor, 6, 4, found)?,
        tag::QWORD_SPACE => space(descriptor, 6, 8, found)?,
        // Two bytes more before the addresses, and something behind them.
        tag::EXTENDED_SPACE => space(descriptor, 8, 8, found)?,
        tag::GPIO => gpio(descriptor, found)?,
        tag::SERIAL_BUS => found.push(serial_bus(descriptor)?),
        _ => {}
    }
    Some(())
}

fn ports(found: &mut Vec<Resource>, base: u16, length: u32) {
    if length > 0 && length <= 0x1_0000 - u32::from(base) {
        found.push(Resource::Io { base, length });
    }
}

fn memory(found: &mut Vec<Resource>, descriptor: Descriptor, base: u64, length: u64) -> Option<()> {
    let writable = descriptor.byte(3)? & 1 != 0;
    if length > 0 {
        found.push(Resource::Memory { base, length, writable });
    }
    Some(())
}

/// Addresses of any kind, with five numbers of the same width: how fine they
/// are, the first, the last, what is added on the way, and how many.
fn space(descriptor: Descriptor, at: usize, width: usize, found: &mut Vec<Resource>) -> Option<()> {
    let number = |index: usize| descriptor.number(at + index * width, width);
    let (first, last, translation, length) = (number(1)?, number(2)?, number(3)?, number(4)?);
    let (flags, special) = (descriptor.byte(4)?, descriptor.byte(5)?);
    // Firmware puts the addresses in at run time and forgets one of them now
    // and then. What both agree on is there; a window with a length of 0, or
    // with its end before its beginning, is one that is not used.
    let length = length.min(last.checked_sub(first)?.saturating_add(1));
    if length == 0 {
        return None;
    }
    let consumer = flags & 1 != 0;
    let kind = match descriptor.byte(3)? {
        0 => WindowKind::Memory,
        1 => WindowKind::Io,
        2 => {
            let (first, count) = (u16::try_from(first).ok()?, u16::try_from(length).ok()?);
            first.checked_add(count)?;
            found.push(Resource::Bus { first, count });
            return Some(());
        }
        _ => return None,
    };
    let at = first.wrapping_add(translation);
    first.checked_add(length).and(at.checked_add(length))?;
    match kind {
        _ if !consumer => found.push(Resource::Window { kind, base: first, length, translation }),
        WindowKind::Memory => found.push(Resource::Memory { base: at, length, writable: special & 1 != 0 }),
        WindowKind::Io => ports(found, u16::try_from(at).ok()?, u32::try_from(length).ok()?),
    }
    Some(())
}

/// More than the chips of a chipset have in one group.
const MOST_PINS: usize = 256;

fn gpio(descriptor: Descriptor, found: &mut Vec<Resource>) -> Option<()> {
    let flags = descriptor.word(7)?;
    let interrupt = match descriptor.byte(4)? {
        0 => Some(PinInterrupt {
            level: flags & 1 == 0,
            active: match flags >> 1 & 3 {
                0 => Active::High,
                1 => Active::Low,
                2 => Active::Both,
                _ => return None,
            },
            shared: flags & 8 != 0,
            wakes: flags & 0x10 != 0,
        }),
        1 => None,
        _ => return None,
    };
    let pull = match descriptor.byte(9)? {
        1 => Pull::Up,
        2 => Pull::Down,
        3 => Pull::None,
        _ => Pull::Default,
    };
    let (pins, name) = (usize::from(descriptor.word(14)?), usize::from(descriptor.word(17)?));
    let controller = descriptor.name(name)?;
    // One descriptor can have as many as there are numbers for.
    for at in (pins..name).step_by(2).take(MOST_PINS) {
        found.push(Resource::Gpio { pin: descriptor.word(at)?, interrupt, pull, controller: controller.clone() });
    }
    Some(())
}

fn serial_bus(descriptor: Descriptor) -> Option<Resource> {
    let flags = descriptor.word(7)?;
    // Behind what each kind of bus has of its own comes the name.
    let controller = descriptor.name(12 + usize::from(descriptor.word(10)?))?;
    let speed_hz = descriptor.dword(12)?;
    Some(match descriptor.byte(5)? {
        1 => Resource::I2c { address: descriptor.word(16)?, speed_hz, ten_bit: flags & 1 != 0, controller },
        2 => Resource::Spi {
            selection: descriptor.word(19)?,
            speed_hz,
            word_bits: descriptor.byte(16)?,
            idle_high: descriptor.byte(18)? != 0,
            second_edge: descriptor.byte(17)? != 0,
            controller,
        },
        3 => Resource::Uart { baud: speed_hz, word_bits: 5 + (flags >> 4 & 7) as u8, controller },
        _ => return None,
    })
}

/// A register that a table describes, for instance the one that sends a
/// processor to sleep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Register {
    /// Where it is, as for a region.
    pub space: u8,
    pub bits: u8,
    pub first_bit: u8,
    pub address: u64,
}

pub(crate) fn register(template: &[u8]) -> Option<Register> {
    let descriptor = descriptors(template).find(|descriptor| descriptor.tag == tag::REGISTER)?;
    Some(Register { space: descriptor.byte(3)?, bits: descriptor.byte(4)?, first_bit: descriptor.byte(5)?, address: descriptor.number(7, 8)? })
}

/// What `_SRS` gets so that a device takes this interrupt: the descriptor of
/// `_PRS` that has it among others, with this one alone. A table writes into
/// its registers what stands at fixed places, so the kind of the descriptor
/// has to be the one it has said itself.
pub(crate) fn only_interrupt(possible: &[u8], gsi: u32) -> Option<Vec<u8>> {
    descriptors(possible).find_map(|descriptor| {
        let mut chosen = Vec::with_capacity(16);
        match descriptor.tag {
            tag::IRQ if gsi < 16 && descriptor.word(1)? >> gsi & 1 != 0 => {
                chosen.extend_from_slice(descriptor.bytes);
                chosen[1..3].copy_from_slice(&(1u16 << gsi).to_le_bytes());
            }
            tag::INTERRUPTS if interrupt_numbers(descriptor).any(|number| number == gsi) => {
                chosen.extend_from_slice(&[tag::INTERRUPTS, 6, 0, descriptor.byte(3)?, 1]);
                chosen.extend_from_slice(&gsi.to_le_bytes());
            }
            _ => return None,
        }
        // The end, with a checksum of 0, which stands for "not worked out".
        chosen.extend_from_slice(&[tag::END | 1, 0]);
        Some(chosen)
    })
}

impl Machine {
    /// What a device takes up: its `_CRS`. Nothing if it has none.
    pub fn resources(&mut self, host: &mut dyn Host, device: NodeId) -> Result<Vec<Resource>, Error> {
        Ok(self.template(host, device, "_CRS")?.map(|template| resources(&template)).unwrap_or_default())
    }

    /// An answer that is made of descriptors; `None` if nobody gives it.
    pub(crate) fn template(&mut self, host: &mut dyn Host, device: NodeId, name: &str) -> Result<Option<Vec<u8>>, Error> {
        match self.evaluate_at(host, device, name, &[])? {
            None => Ok(None),
            Some(Value::Buffer(template)) => Ok(Some(template)),
            Some(other) => Err(Why::WrongKind { wanted: "a buffer", found: other.words() }.into()),
        }
    }
}
