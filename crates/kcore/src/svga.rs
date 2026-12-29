//! The registers and the commands of the display adapter of VMware, the SVGA II.
//!
//! VMware Workstation has no other, VirtualBox has it as `VMSVGA`, and QEMU as
//! `vmware-svga`. It has registers of 32 bits behind two ports, a memory region with
//! the picture, and another one with a queue of commands.
//!
//! What is written to the picture is seen in two ways. As long as the queue is off,
//! the adapter finds out itself what was written: that is how the firmware leaves it,
//! and nothing has to be said. For a size that the system sets, the queue is on, and
//! the adapter is told which part of the picture is new ([`Queue::update`]). Every
//! adapter knows this way. One that can go on looking for itself as well
//! ([`capability::TRACES`]) is asked to, so that nothing depends on a single command.
//!
//! The adapter takes the commands when it has the time. Nobody ever waits for it: if
//! there is no room in the queue, [`Queue::update`] says so, and what was not told is
//! told with the next.

use crate::display::{Mode, SMALLEST, Size, Trouble};
use crate::rect::Rect;

/// The registers, by number.
pub mod register {
    /// Which version of the interface is spoken.
    pub const ID: u32 = 0;
    pub const ENABLE: u32 = 1;
    pub const WIDTH: u32 = 2;
    pub const HEIGHT: u32 = 3;
    pub const MOST_WIDTH: u32 = 4;
    pub const MOST_HEIGHT: u32 = 5;
    pub const BITS_PER_PIXEL: u32 = 7;
    pub const RED: u32 = 9;
    pub const GREEN: u32 = 10;
    pub const BLUE: u32 = 11;
    /// How many bytes a line has in memory, seen or not.
    pub const LINE_BYTES: u32 = 12;
    /// Where the picture begins in its memory region.
    pub const PICTURE_OFFSET: u32 = 14;
    /// How many bytes that region has.
    pub const PICTURE_MEMORY: u32 = 15;
    pub const CAPABILITIES: u32 = 17;
    /// How many bytes the region with the queue has.
    pub const QUEUE_MEMORY: u32 = 19;
    /// Whether the queue is on.
    pub const QUEUE_ON: u32 = 20;
    /// Has the adapter look at the queue now.
    pub const SYNC: u32 = 21;
    /// Whether it is still at it.
    pub const BUSY: u32 = 22;
    /// How many numbers at the beginning of the region with the queue have a meaning of
    /// their own.
    pub const QUEUE_NUMBERS: u32 = 30;
    /// A length of the lines that stays with every size, 0 for none.
    pub const LINE_LOCK: u32 = 32;
    /// Whether the adapter also finds out itself what is new in the picture.
    pub const TRACES: u32 = 45;
}

/// What an adapter can do, as bits of [`register::CAPABILITIES`].
pub mod capability {
    /// There is [`register::QUEUE_NUMBERS`](super::register::QUEUE_NUMBERS).
    pub const LONG_QUEUE: u32 = 1 << 15;
    /// There is [`register::LINE_LOCK`](super::register::LINE_LOCK).
    pub const LINE_LOCK: u32 = 1 << 17;
    /// There is [`register::TRACES`](super::register::TRACES).
    pub const TRACES: u32 = 1 << 21;
}

/// The two ports of the registers, counted from where the adapter has them: the number of
/// a register goes to the first, and the register is then behind the second.
pub const INDEX_PORT: u16 = 0;
pub const VALUE_PORT: u16 = 1;

/// The version of the interface that has the capabilities.
const VERSION: u32 = 0x9000_0002;
/// The command that says what is new in the picture. Its place and size follow.
const UPDATE: u32 = 1;
const UPDATE_NUMBERS: u32 = 5;
/// The numbers the region with the queue begins with, all in bytes: where the commands
/// begin and end, where the next one goes, and how far the adapter has come.
const FIRST: usize = 0;
const END: usize = 1;
const NEXT: usize = 2;
const TAKEN: usize = 3;
/// The commands begin a page after the numbers, which has room for all there are.
const NUMBERS_BYTES: u32 = 4096;
/// Fewer bytes than that for commands no adapter takes.
const LEAST_COMMANDS: u32 = 10 * 1024;

/// How the registers of an adapter are reached.
pub trait Registers {
    fn read(&self, register: u32) -> u32;
    fn write(&self, register: u32, value: u32);
}

/// How the region with the queue is reached: numbers of 32 bits, counted from its
/// beginning. A write is seen by the adapter after the ones before it.
pub trait QueueMemory {
    fn get(&self, number: usize) -> u32;
    fn put(&self, number: usize, value: u32);
}

/// What an adapter says about itself, and how the firmware has left it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Adapter {
    /// The bytes that pictures can be in.
    pub memory: u64,
    /// The largest size it has.
    pub largest: Size,
    /// How many bytes the region with the queue has.
    pub queue_bytes: u32,
    capabilities: u32,
    /// What it had in [`register::ENABLE`], [`register::WIDTH`] and [`register::HEIGHT`].
    found: [u32; 3],
    /// And in [`register::LINE_LOCK`], if it has that.
    line_lock: Option<u32>,
}

/// Asks the adapter with these registers what it is. `region` is how many bytes its memory
/// region for pictures has, and `queue_region` the one for the queue. Nothing that is
/// seen changes. `None` if it is something else, or speaks only an older version.
pub fn look(registers: &impl Registers, region: u64, queue_region: u64) -> Option<Adapter> {
    registers.write(register::ID, VERSION);
    if registers.read(register::ID) != VERSION {
        return None;
    }
    let queue_bytes = registers.read(register::QUEUE_MEMORY);
    if u64::from(queue_bytes) > queue_region || queue_bytes < NUMBERS_BYTES + LEAST_COMMANDS {
        return None;
    }
    let capabilities = registers.read(register::CAPABILITIES);
    Some(Adapter {
        memory: u64::from(registers.read(register::PICTURE_MEMORY)).min(region),
        largest: Size::new(registers.read(register::MOST_WIDTH), registers.read(register::MOST_HEIGHT)),
        queue_bytes,
        capabilities,
        found: [register::ENABLE, register::WIDTH, register::HEIGHT].map(|register| registers.read(register)),
        line_lock: (capabilities & capability::LINE_LOCK != 0).then(|| registers.read(register::LINE_LOCK)),
    })
}

impl Adapter {
    /// Whether the adapter can have a picture of this size.
    pub fn takes(&self, size: Size) -> bool {
        SMALLEST.fits_in(size) && size.fits_in(self.largest) && size.area() * 4 <= self.memory
    }

    /// Gives the adapter a picture of this size, and reads whether it has it. The first
    /// time the queue is set up; it is `queue` afterwards.
    pub fn set(
        &self,
        registers: &impl Registers,
        memory: &impl QueueMemory,
        queue: &mut Option<Queue>,
        size: Size,
    ) -> Result<Mode, Trouble> {
        if !self.takes(size) {
            return Err(Trouble::NotOffered);
        }
        if self.line_lock.is_some() {
            registers.write(register::LINE_LOCK, 0);
        }
        registers.write(register::WIDTH, size.width);
        registers.write(register::HEIGHT, size.height);
        registers.write(register::BITS_PER_PIXEL, 32);
        registers.write(register::ENABLE, 1);
        if queue.is_none() {
            // The firmware may have had one of its own: while the numbers of the new one are written
            // the adapter is not to look at them.
            registers.write(register::QUEUE_ON, 0);
            let numbers = match self.capabilities & capability::LONG_QUEUE {
                0 => 0,
                _ => registers.read(register::QUEUE_NUMBERS),
            };
            *queue = Some(Queue::begin(memory, numbers, self.queue_bytes).ok_or(Trouble::NoQueue)?);
            registers.write(register::QUEUE_ON, 1);
        }
        if self.capabilities & capability::TRACES != 0 {
            registers.write(register::TRACES, 1);
        }
        if registers.read(register::ENABLE) & 1 == 0 {
            return Err(Trouble::StaysOff);
        }
        if registers.read(register::QUEUE_ON) == 0 {
            return Err(Trouble::NoQueue);
        }
        let has = Size::new(registers.read(register::WIDTH), registers.read(register::HEIGHT));
        if has != size {
            return Err(Trouble::OtherSize(has));
        }
        let colours = [register::RED, register::GREEN, register::BLUE].map(|register| registers.read(register));
        let line = registers.read(register::LINE_BYTES);
        if registers.read(register::BITS_PER_PIXEL) != 32 || colours != [0xFF_0000, 0xFF00, 0xFF] || !line.is_multiple_of(4) {
            return Err(Trouble::OtherPixels);
        }
        let offset = registers.read(register::PICTURE_OFFSET).into();
        Mode { size, offset, line_pixels: line / 4 }.checked(self.memory)
    }

    /// Leaves the adapter the way the firmware had it, with the queue off: the way back
    /// from the first size, if the adapter does not do with it what it should.
    pub fn undo(&self, registers: &impl Registers) {
        let [enable, width, height] = self.found;
        registers.write(register::QUEUE_ON, 0);
        if let Some(line) = self.line_lock {
            registers.write(register::LINE_LOCK, line);
        }
        registers.write(register::WIDTH, width);
        registers.write(register::HEIGHT, height);
        registers.write(register::ENABLE, enable);
    }
}

/// Where the commands go. What the adapter writes there is only looked at to see how far
/// it has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Queue {
    /// In bytes from the beginning of the region, as all of it.
    first: u32,
    end: u32,
    next: u32,
}

impl Queue {
    /// Sets the queue up in a region of `bytes` bytes that begins with so many `numbers`.
    /// `None` if that leaves too little room.
    fn begin(memory: &impl QueueMemory, numbers: u32, bytes: u32) -> Option<Self> {
        let first = numbers.checked_mul(4)?.max(NUMBERS_BYTES);
        let end = bytes & !3;
        if end < first.checked_add(LEAST_COMMANDS)? {
            return None;
        }
        for (number, value) in [(FIRST, first), (END, end), (NEXT, first), (TAKEN, first)] {
            memory.put(number, value);
        }
        Some(Self { first, end, next: first })
    }

    /// How far the adapter has come, if it says something that can be.
    fn taken(&self, memory: &impl QueueMemory) -> Option<u32> {
        let taken = memory.get(TAKEN);
        (taken.is_multiple_of(4) && taken >= self.first && taken < self.end).then_some(taken)
    }

    /// Whether the adapter has taken every command.
    pub fn is_empty(&self, memory: &impl QueueMemory) -> bool {
        self.taken(memory) == Some(self.next)
    }

    /// Tells the adapter that a part of the picture is new. `false` if there is no room
    /// for that now.
    #[must_use]
    pub fn update(&mut self, memory: &impl QueueMemory, part: Rect) -> bool {
        let Some(taken) = self.taken(memory) else {
            return false;
        };
        let size = self.end - self.first;
        let used = (self.next + size - taken) % size;
        // One number stays free, or a full queue would look like an empty one.
        if size - used <= UPDATE_NUMBERS * 4 {
            return false;
        }
        let [x, y, width, height] = [part.x, part.y, part.w, part.h].map(|number| number.max(0) as u32);
        let mut next = self.next;
        for number in [UPDATE, x, y, width, height] {
            memory.put(next as usize / 4, number);
            next += 4;
            if next == self.end {
                next = self.first;
            }
        }
        // Whoever is stopped before this leaves a command that is not there.
        self.next = next;
        // The adapter goes no further than this, so it comes last.
        memory.put(NEXT, self.next);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    const MOST: Size = Size::new(2368, 1770);
    const PICTURE_MEMORY: u32 = 16 << 20;
    const QUEUE_BYTES: u32 = 64 << 10;
    const ALL: u32 = capability::LONG_QUEUE | capability::LINE_LOCK | capability::TRACES;

    /// An adapter with what the three products have in common: the length of a line follows
    /// from the width unless it is locked, and the commands are taken when it is told to look.
    struct Played {
        registers: RefCell<[u32; 64]>,
        queue: RefCell<Vec<u32>>,
        /// What it was told is new, in order.
        updates: RefCell<Vec<Rect>>,
        /// It does not take commands any more.
        stuck: Cell<bool>,
        /// Somebody has said anew where the commands are while it was looking at them.
        was_disturbed: Cell<bool>,
        /// What is written to these registers is lost.
        deaf: Vec<u32>,
    }

    impl Played {
        fn new(capabilities: u32) -> Self {
            let mut registers = [0; 64];
            for (register, value) in [
                (register::ID, 0x9000_0000),
                (register::WIDTH, 1280),
                (register::HEIGHT, 800),
                (register::MOST_WIDTH, MOST.width),
                (register::MOST_HEIGHT, MOST.height),
                (register::BITS_PER_PIXEL, 32),
                (register::RED, 0xFF_0000),
                (register::GREEN, 0xFF00),
                (register::BLUE, 0xFF),
                (register::PICTURE_MEMORY, PICTURE_MEMORY),
                (register::CAPABILITIES, capabilities),
                (register::QUEUE_MEMORY, QUEUE_BYTES),
                (register::QUEUE_NUMBERS, 293),
            ] {
                registers[register as usize] = value;
            }
            Self {
                registers: RefCell::new(registers),
                queue: RefCell::new(vec![0; QUEUE_BYTES as usize / 4]),
                updates: RefCell::new(Vec::new()),
                stuck: Cell::new(false),
                was_disturbed: Cell::new(false),
                deaf: Vec::new(),
            }
        }

        fn without(register: u32) -> Self {
            Self { deaf: vec![register], ..Self::new(ALL) }
        }

        fn with(self, register: u32, value: u32) -> Self {
            self.registers.borrow_mut()[register as usize] = value;
            self
        }

        fn look(&self) -> Option<Adapter> {
            look(self, PICTURE_MEMORY.into(), QUEUE_BYTES.into())
        }

        /// Takes what is in the queue.
        fn take(&self) {
            let mut queue = self.queue.borrow_mut();
            let [first, end, next] = [FIRST, END, NEXT].map(|number| queue[number]);
            let mut place = queue[TAKEN];
            while place != next {
                let [command, x, y, w, h] = [(); 5].map(|()| {
                    let number = queue[place as usize / 4];
                    place = if place + 4 == end { first } else { place + 4 };
                    number
                });
                assert_eq!(command, UPDATE);
                self.updates.borrow_mut().push(Rect::new(x as i32, y as i32, w as i32, h as i32));
            }
            queue[TAKEN] = place;
        }
    }

    impl Registers for Played {
        fn read(&self, register: u32) -> u32 {
            let registers = self.registers.borrow();
            match register {
                register::LINE_BYTES => match registers[register::LINE_LOCK as usize] {
                    0 => registers[register as usize].max(registers[register::WIDTH as usize] * 4),
                    locked => locked,
                },
                _ => registers[register as usize],
            }
        }

        fn write(&self, register: u32, value: u32) {
            if !self.deaf.contains(&register) {
                self.registers.borrow_mut()[register as usize] = value;
            }
            if register == register::SYNC && !self.stuck.get() && self.read(register::QUEUE_ON) != 0 {
                self.take();
            }
        }
    }

    impl QueueMemory for Played {
        fn get(&self, number: usize) -> u32 {
            self.queue.borrow()[number]
        }

        fn put(&self, number: usize, value: u32) {
            if [FIRST, END, TAKEN].contains(&number) && self.read(register::QUEUE_ON) != 0 {
                self.was_disturbed.set(true);
            }
            self.queue.borrow_mut()[number] = value;
        }
    }

    #[test]
    fn the_adapter_says_what_it_is_and_goes_on_as_the_firmware_left_it() {
        let played = Played::new(ALL);
        let adapter = played.look().unwrap();
        assert_eq!((adapter.memory, adapter.largest, adapter.queue_bytes), (16 << 20, MOST, QUEUE_BYTES));
        assert_eq!([played.read(register::ENABLE), played.read(register::QUEUE_ON)], [0, 0]);
        assert_eq!(played.read(register::WIDTH), 1280);
        // One that has only the first version, and regions that cannot be those of it.
        assert_eq!(Played::without(register::ID).look(), None);
        assert_eq!(look(&played, 16 << 20, 32 << 10), None);
        assert_eq!(Played::new(ALL).with(register::QUEUE_MEMORY, 8 << 10).look(), None);
        // The region for pictures counts, if it is smaller than what the adapter says.
        assert_eq!(look(&played, 8 << 20, 64 << 10).unwrap().memory, 8 << 20);
    }

    #[test]
    fn it_is_given_another_size_and_back() {
        for capabilities in [0, ALL] {
            let played = Played::new(capabilities).with(register::LINE_LOCK, if capabilities == 0 { 0 } else { 5120 });
            let adapter = played.look().unwrap();
            let mut queue = None;
            for (width, height) in [(1920, 1080), (640, 480), (1366, 768), (2368, 1770), (1280, 800)] {
                let size = Size::new(width, height);
                let mode = Mode { size, offset: 0, line_pixels: width };
                assert_eq!(adapter.set(&played, &played, &mut queue, size), Ok(mode));
                assert!(queue.is_some());
            }
            assert_eq!([played.read(register::ENABLE), played.read(register::QUEUE_ON)], [1, 1]);
            assert_eq!(played.read(register::TRACES), u32::from(capabilities != 0));
            // The commands begin where the numbers end that the adapter has, and a page at least.
            assert_eq!(played.get(FIRST), NUMBERS_BYTES);
        }
        let long = Played::new(ALL).with(register::QUEUE_NUMBERS, 2048);
        assert!(long.look().unwrap().set(&long, &long, &mut None, Size::new(800, 600)).is_ok());
        assert_eq!(long.get(FIRST), 8192);
    }

    #[test]
    fn what_it_cannot_have_is_not_even_tried() {
        let played = Played::new(ALL).with(register::PICTURE_MEMORY, 4 << 20);
        let adapter = played.look().unwrap();
        for (width, height) in [(1920, 1080), (2376, 480), (640, 1776), (632, 480), (0, 0)] {
            let size = Size::new(width, height);
            assert!(!adapter.takes(size));
            assert_eq!(adapter.set(&played, &played, &mut None, size), Err(Trouble::NotOffered));
        }
        assert_eq!(played.read(register::ENABLE), 0);
    }

    #[test]
    fn an_adapter_that_does_something_else_is_found_out() {
        let size = Size::new(1024, 768);
        let set = |played: Played| {
            let trouble = played.look().unwrap().set(&played, &played, &mut None, size).unwrap_err();
            // And back to how it was found.
            played.look().unwrap().undo(&played);
            trouble
        };
        assert_eq!(set(Played::without(register::ENABLE)), Trouble::StaysOff);
        assert_eq!(set(Played::without(register::QUEUE_ON)), Trouble::NoQueue);
        assert_eq!(set(Played::without(register::WIDTH)), Trouble::OtherSize(Size::new(1280, 768)));
        assert_eq!(set(Played::new(ALL).with(register::RED, 0xFF)), Trouble::OtherPixels);
        assert_eq!(set(Played::new(ALL).with(register::LINE_BYTES, 4097)), Trouble::OtherPixels);
        assert_eq!(set(Played::new(ALL).with(register::LINE_BYTES, 1 << 20)), Trouble::OutsideMemory);
        assert_eq!(set(Played::new(ALL).with(register::PICTURE_OFFSET, 15 << 20)), Trouble::OutsideMemory);
        assert_eq!(set(Played::new(ALL).with(register::QUEUE_NUMBERS, 15 << 10)), Trouble::NoQueue);
        assert_eq!(set(Played::new(ALL).with(register::QUEUE_NUMBERS, u32::MAX)), Trouble::NoQueue);
        // A line that is locked and shorter than the size, where the lock does not open.
        assert_eq!(set(Played::without(register::LINE_LOCK).with(register::LINE_LOCK, 2560)), Trouble::OutsideMemory);
    }

    #[test]
    fn after_the_first_size_it_can_be_left_as_the_firmware_had_it() {
        // With lines of its own length, too, which the picture of the firmware goes on with.
        let played = Played::new(ALL).with(register::LINE_LOCK, 6144);
        let adapter = played.look().unwrap();
        adapter.set(&played, &played, &mut None, Size::new(1024, 768)).unwrap();
        assert_eq!(played.read(register::LINE_BYTES), 4096);
        adapter.undo(&played);
        let left = [register::ENABLE, register::WIDTH, register::HEIGHT, register::QUEUE_ON].map(|register| played.read(register));
        assert_eq!(left, [0, 1280, 800, 0]);
        assert_eq!(played.read(register::LINE_BYTES), 6144);
    }

    #[test]
    fn a_queue_of_the_firmware_is_off_before_there_is_another_one() {
        let played = Played::new(ALL).with(register::QUEUE_ON, 1);
        // The firmware had come somewhere else with its commands.
        played.queue.borrow_mut()[..4].copy_from_slice(&[1024, QUEUE_BYTES, 9000, 9000]);
        let mut queue = None;
        played.look().unwrap().set(&played, &played, &mut queue, Size::new(1024, 768)).unwrap();
        assert!(!played.was_disturbed.get());
        assert!(queue.as_mut().unwrap().update(&played, Rect::new(1, 2, 3, 4)));
        played.write(register::SYNC, 1);
        assert_eq!(*played.updates.borrow(), [Rect::new(1, 2, 3, 4)]);
    }

    /// An adapter with a queue, and how many commands go into it.
    fn ready() -> (Played, Queue, usize) {
        let played = Played::new(ALL);
        let mut queue = None;
        played.look().unwrap().set(&played, &played, &mut queue, Size::new(1280, 800)).unwrap();
        (played, queue.unwrap(), (QUEUE_BYTES - NUMBERS_BYTES) as usize / 20)
    }

    #[test]
    fn the_commands_arrive_in_order_also_over_the_end_of_the_queue() {
        let (played, mut queue, most) = ready();
        assert!(queue.is_empty(&played));
        let parts: Vec<Rect> = (0..3 * most as i32).map(|number| Rect::new(number, 2, 30, 4)).collect();
        for some in parts.chunks(most / 2 + 7) {
            assert!(some.iter().all(|part| queue.update(&played, *part)));
            assert!(!queue.is_empty(&played));
            played.write(register::SYNC, 1);
            assert!(queue.is_empty(&played));
        }
        assert_eq!(*played.updates.borrow(), parts);
    }

    #[test]
    fn a_full_queue_says_so_and_nothing_in_it_is_lost() {
        let (played, mut queue, most) = ready();
        played.stuck.set(true);
        let taken = (0..most + 5).filter(|_| queue.update(&played, Rect::new(1, 2, 3, 4))).count();
        assert!(taken == most || taken == most - 1, "{taken} of {most}");
        played.write(register::SYNC, 1);
        assert!(!queue.is_empty(&played) && !queue.update(&played, Rect::new(5, 6, 7, 8)));
        played.stuck.set(false);
        played.write(register::SYNC, 1);
        assert_eq!(played.updates.borrow().len(), taken);
        assert!(queue.update(&played, Rect::new(5, 6, 7, 8)));
    }

    #[test]
    fn what_the_adapter_says_about_the_queue_is_not_believed() {
        let (played, mut queue, _) = ready();
        for taken in [0, 4092, QUEUE_BYTES, u32::MAX, 4097] {
            played.put(TAKEN, taken);
            assert!(!queue.update(&played, Rect::new(0, 0, 8, 8)));
            assert!(!queue.is_empty(&played));
        }
        // What it writes over the other numbers changes nothing.
        played.put(TAKEN, NUMBERS_BYTES);
        played.put(NEXT, u32::MAX);
        played.put(END, 0);
        assert!(queue.update(&played, Rect::new(0, 0, 8, 8)));
        assert_eq!(played.get(NEXT), NUMBERS_BYTES + 20);
    }

    #[test]
    fn a_part_that_begins_outside_is_told_from_the_edge() {
        let (played, mut queue, _) = ready();
        assert!(queue.update(&played, Rect::new(-5, -1, 20, 10)));
        played.write(register::SYNC, 1);
        assert_eq!(*played.updates.borrow(), [Rect::new(0, 0, 20, 10)]);
    }
}
