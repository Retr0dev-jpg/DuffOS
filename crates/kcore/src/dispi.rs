//! The registers of the display adapters of Bochs and its kin.
//!
//! Bochs gave its adapter a small set of registers of 16 bits for the size of the
//! picture, and others took them over: every VGA of QEMU, its adapter without a VGA
//! (`bochs-display`), Xen, and the older adapter of VirtualBox. The picture is plain
//! memory of the adapter, and what is written there is seen at once.
//!
//! [`look`] says what the adapter is and changes nothing, [`set`] gives it another
//! size. Whoever has the registers says how they are reached ([`Registers`]): they
//! are in a memory region of the adapter, or behind two ports.

use crate::display::{Mode, SMALLEST, Size, Trouble};

/// The registers, by number.
pub mod register {
    /// Which version of the interface this is: 0xB0C0 and the number.
    pub const ID: u16 = 0;
    pub const WIDTH: u16 = 1;
    pub const HEIGHT: u16 = 2;
    pub const BITS_PER_PIXEL: u16 = 3;
    pub const ENABLE: u16 = 4;
    /// How many pixels a line has in memory, seen or not.
    pub const LINE_PIXELS: u16 = 6;
    /// Which pixel of the memory is seen in the upper left corner.
    pub const LEFT: u16 = 8;
    pub const TOP: u16 = 9;
    /// How much memory there is, in pieces of 64 KiB. Not before [`SAYS_MEMORY`].
    pub const MEMORY: u16 = 10;
}

/// The two ports of an adapter that has the registers in no memory region: the number
/// of a register goes to the first, and the register is then behind the second.
pub const PORTS: [u16; 2] = [0x1CE, 0x1CF];
/// Where the registers are in the memory region that has them, two bytes for each.
pub const IN_REGION: usize = 0x500;
/// How many bytes they take there.
pub const REGION_BYTES: usize = 0x16;

/// What the ID begins with. The last digit is the version.
const ID: u16 = 0xB0C0;
/// The first version that says how much memory the adapter has.
const SAYS_MEMORY: u16 = 0xB0C5;
/// For the register [`register::ENABLE`]: the size counts, and all the memory is there in
/// one piece. The adapter clears the picture with that.
const ON: u16 = 0x01;
const IN_ONE_PIECE: u16 = 0x40;

/// How the registers of an adapter are reached.
pub trait Registers {
    fn read(&self, register: u16) -> u16;
    fn write(&self, register: u16, value: u16);
}

/// What an adapter says about itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Adapter {
    /// The bytes that pictures can be in.
    pub memory: u64,
}

/// Asks the adapter whose pictures are in a memory region of `region` bytes what it is.
/// `None` if these are not the registers they are taken for.
pub fn look(registers: &impl Registers, region: u64) -> Option<Adapter> {
    let id = registers.read(register::ID);
    if id & 0xFFF0 != ID {
        return None;
    }
    let memory = match id {
        SAYS_MEMORY.. => (u64::from(registers.read(register::MEMORY)) << 16).min(region),
        _ => region,
    };
    Some(Adapter { memory })
}

impl Adapter {
    /// Whether the adapter can have a picture of this size: it begins every line at a
    /// pixel whose number eight divides, and has to have the memory.
    pub fn takes(&self, size: Size) -> bool {
        SMALLEST.fits_in(size)
            && size.width.is_multiple_of(8)
            && size.width <= u32::from(u16::MAX)
            && size.height <= u32::from(u16::MAX)
            && size.area() * 4 <= self.memory
    }

    /// Gives the adapter a picture of this size, and reads whether it has it.
    pub fn set(&self, registers: &impl Registers, size: Size) -> Result<Mode, Trouble> {
        if !self.takes(size) {
            return Err(Trouble::NotOffered);
        }
        let (width, height) = (size.width as u16, size.height as u16);
        // The numbers are taken over when the adapter is switched on.
        registers.write(register::ENABLE, 0);
        let wanted = [
            (register::WIDTH, width),
            (register::HEIGHT, height),
            (register::BITS_PER_PIXEL, 32),
            (register::LINE_PIXELS, width),
            (register::LEFT, 0),
            (register::TOP, 0),
        ];
        for (register, value) in wanted {
            registers.write(register, value);
        }
        registers.write(register::ENABLE, ON | IN_ONE_PIECE);
        if registers.read(register::ENABLE) & ON == 0 {
            return Err(Trouble::StaysOff);
        }
        for (register, value) in wanted {
            // A line may be longer than what is seen of it.
            if register != register::LINE_PIXELS && registers.read(register) != value {
                return Err(Trouble::OtherSize(Size::new(
                    registers.read(register::WIDTH).into(),
                    registers.read(register::HEIGHT).into(),
                )));
            }
        }
        let line = u32::from(registers.read(register::LINE_PIXELS));
        Mode { size, offset: 0, line_pixels: line }.checked(self.memory)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// An adapter as QEMU has it: the size is taken over when it is switched on, a line
    /// begins at a multiple of eight pixels, and what does not fit is made smaller.
    struct Played {
        registers: RefCell<[u16; 11]>,
        /// What is written to these registers is lost.
        deaf: Vec<u16>,
        writes: RefCell<usize>,
    }

    impl Played {
        fn new(id: u16, memory_64k: u16) -> Self {
            let mut registers = [0; 11];
            registers[usize::from(register::ID)] = id;
            registers[usize::from(register::MEMORY)] = memory_64k;
            Self { registers: RefCell::new(registers), deaf: Vec::new(), writes: RefCell::new(0) }
        }
    }

    impl Registers for Played {
        fn read(&self, register: u16) -> u16 {
            self.registers.borrow()[usize::from(register)]
        }

        fn write(&self, register: u16, value: u16) {
            *self.writes.borrow_mut() += 1;
            if self.deaf.contains(&register) {
                return;
            }
            let mut registers = self.registers.borrow_mut();
            registers[usize::from(register)] = value;
            if register == register::ENABLE && value & ON != 0 {
                let memory = u32::from(registers[usize::from(register::MEMORY)]) << 16;
                let width = registers[usize::from(register::WIDTH)] & !7;
                registers[usize::from(register::WIDTH)] = width;
                registers[usize::from(register::LINE_PIXELS)] = width;
                let lines = memory / (u32::from(width) * 4).max(1);
                let height = registers[usize::from(register::HEIGHT)];
                registers[usize::from(register::HEIGHT)] = u32::from(height).min(lines) as u16;
            }
        }
    }

    #[test]
    fn the_adapter_says_what_it_is_and_nothing_is_changed() {
        let adapter = Played::new(0xB0C5, 256);
        assert_eq!(look(&adapter, 16 << 20), Some(Adapter { memory: 16 << 20 }));
        // The region can be smaller than what the adapter says, or larger.
        assert_eq!(look(&adapter, 8 << 20), Some(Adapter { memory: 8 << 20 }));
        assert_eq!(look(&adapter, 64 << 20), Some(Adapter { memory: 16 << 20 }));
        // An older one does not know: what is read there is something else.
        let old = Played::new(0xB0C0, 1);
        assert_eq!(look(&old, 16 << 20), Some(Adapter { memory: 16 << 20 }));
        for id in [0, 0xFFFF, 0xB0D0, 0xB1C5] {
            assert_eq!(look(&Played::new(id, 256), 16 << 20), None);
        }
        assert_eq!(*adapter.writes.borrow(), 0);
    }

    #[test]
    fn it_is_given_another_size_and_back() {
        let registers = Played::new(0xB0C5, 256);
        let adapter = look(&registers, 16 << 20).unwrap();
        for (width, height) in [(1920, 1080), (640, 480), (1368, 768), (1280, 800)] {
            let size = Size::new(width, height);
            let mode = Mode { size, offset: 0, line_pixels: width };
            assert_eq!(adapter.set(&registers, size), Ok(mode));
            assert_eq!(registers.read(register::ENABLE), 0x41);
            assert_eq!(registers.read(register::BITS_PER_PIXEL), 32);
        }
    }

    #[test]
    fn what_it_cannot_have_is_not_even_tried() {
        let registers = Played::new(0xB0C5, 32);
        let adapter = look(&registers, 16 << 20).unwrap();
        // Two mebibytes: 800x600 fits, 1024x768 does not. 834 is no multiple of eight.
        assert!(adapter.takes(Size::new(800, 600)));
        for (width, height) in [(1024, 768), (834, 600), (632, 480), (0, 0), (65_536, 8), (640, 0)] {
            let size = Size::new(width, height);
            assert!(!adapter.takes(size));
            assert_eq!(adapter.set(&registers, size), Err(Trouble::NotOffered));
        }
        assert_eq!(*registers.writes.borrow(), 0);
    }

    #[test]
    fn an_adapter_that_does_something_else_is_found_out() {
        let memory = 16 << 20;
        let set = |deaf: &[u16], size| {
            let registers = Played { deaf: deaf.to_vec(), ..Played::new(0xB0C5, 256) };
            look(&registers, memory).unwrap().set(&registers, size)
        };
        let size = Size::new(1024, 768);
        assert_eq!(set(&[register::ENABLE], size), Err(Trouble::StaysOff));
        assert_eq!(set(&[register::WIDTH], size), Err(Trouble::OtherSize(Size::new(0, 768))));
        assert_eq!(set(&[register::HEIGHT], size), Err(Trouble::OtherSize(Size::new(1024, 0))));
        assert_eq!(set(&[register::BITS_PER_PIXEL], size), Err(Trouble::OtherSize(size)));
        // One that makes the picture smaller than it said it could be.
        let registers = Played::new(0xB0C5, 32);
        let adapter = Adapter { memory: 16 << 20 };
        assert_eq!(adapter.set(&registers, size), Err(Trouble::OtherSize(Size::new(1024, 512))));
    }
}
