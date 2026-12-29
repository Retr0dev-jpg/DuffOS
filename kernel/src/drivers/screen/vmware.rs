//! The display adapter of VMware, which VirtualBox and QEMU have as well:
//! [`duffos_kcore::svga`] with a way to the registers and to the queue of commands.
//!
//! The firmware has its picture there without the queue, and so it stays until the size
//! is changed for the first time.

use duffos_kcore::display::{Mode, Size, Trouble};
use duffos_kcore::pci::Bar;
use duffos_kcore::rect::Rect;
use duffos_kcore::svga::{self, INDEX_PORT, Queue, QueueMemory, Registers, VALUE_PORT, register};

use super::{MOST_MEMORY, Region};
use crate::arch::{cpu, port};
use crate::drivers::framebuffer::FramebufferInfo;
use crate::drivers::pci::Device;
use crate::mm::mmio::MmioRegion;
use crate::sync::SpinLock;
use crate::time::Deadline;

/// Manufacturer and device.
pub const ID: (u16, u16) = (0x15AD, 0x0405);

/// The regions of the adapter, by number: the ports, the picture, and the queue.
const PORTS: u8 = 0;
const PICTURE: u8 = 1;
const QUEUE: u8 = 2;
/// How long the adapter may take for the commands that are left when the size changes, in
/// milliseconds. They are about a picture that is gone by then.
const REST_MS: u64 = 100;

/// The first of the two ports of the registers.
struct Ports(u16);

impl Registers for Ports {
    fn read(&self, register: u32) -> u32 {
        // SAFETY: the ports are those of the adapter, which this driver alone uses, and one
        // processor at a time: with the lock `STATE`, or before anybody else knows the adapter.
        // Reading changes nothing but the time the adapter takes for its commands.
        unsafe {
            port::outl(self.0 + INDEX_PORT, register);
            port::inl(self.0 + VALUE_PORT)
        }
    }

    fn write(&self, register: u32, value: u32) {
        // SAFETY: as above. The registers that are written say how the picture is shown and
        // where the commands are; no command that is given has the adapter write to memory.
        unsafe {
            port::outl(self.0 + INDEX_PORT, register);
            port::outl(self.0 + VALUE_PORT, value);
        }
    }
}

struct Commands(MmioRegion);

impl QueueMemory for Commands {
    fn get(&self, number: usize) -> u32 {
        self.0.read32(number * 4)
    }

    fn put(&self, number: usize, value: u32) {
        self.0.write32(number * 4, value);
    }
}

/// What is going on with the queue. Whoever has it also has the ports.
struct State {
    /// The queue, once the size was changed.
    queue: Option<Queue>,
    /// The part of the picture that is new and that the adapter could not be told of.
    untold: Rect,
}

static STATE: SpinLock<State> = SpinLock::new("screen-commands", State { queue: None, untold: Rect::new(0, 0, 0, 0) });

pub struct Adapter {
    ports: Ports,
    commands: Commands,
    adapter: svga::Adapter,
}

/// The adapter, if `picture` is in its memory and it says what it should, and its memory for
/// pictures.
pub fn find(device: &Device, picture: &FramebufferInfo) -> Option<(Adapter, Region)> {
    let region = Region::with_picture(device, PICTURE, picture)?;
    let ports = match device.bar(PORTS)? {
        // Both ports are there, and what is read from the second is 32 bits wide.
        Bar::Io { port, size } if size >= 8 => Ports(u16::try_from(port).ok()?),
        _ => return None,
    };
    let queue = Region::of(device, QUEUE)?;
    let adapter = svga::look(&ports, region.bytes.min(MOST_MEMORY), queue.bytes)?;
    // SAFETY: the region holds the queue of the adapter, which has no other driver.
    let commands = Commands(unsafe { MmioRegion::map(queue.address, adapter.queue_bytes as usize) }.ok()?);
    Some((Adapter { ports, commands, adapter }, Region { address: region.address, bytes: adapter.memory }))
}

impl Adapter {
    pub fn takes(&self, size: Size) -> bool {
        self.adapter.takes(size)
    }

    pub fn set(&self, size: Size) -> Result<Mode, Trouble> {
        self.finish_commands();
        let mut state = STATE.lock();
        state.untold = Rect::default();
        self.adapter.set(&self.ports, &self.commands, &mut state.queue, size)
    }

    /// Leaves the adapter as the firmware had it.
    pub fn undo(&self) {
        let mut state = STATE.lock();
        state.queue = None;
        self.adapter.undo(&self.ports);
    }

    /// Gives the adapter time for the commands that it has not taken yet.
    fn finish_commands(&self) {
        let deadline = Deadline::after_ms(REST_MS);
        loop {
            {
                let state = STATE.lock();
                let Some(queue) = &state.queue else {
                    return;
                };
                if queue.is_empty(&self.commands) {
                    return;
                }
                // Some adapters take the commands only while they are asked whether they do.
                self.ports.write(register::SYNC, 1);
                self.ports.read(register::BUSY);
            }
            if deadline.expired() {
                return;
            }
            cpu::pause();
        }
    }

    pub fn present(&self, parts: &[Rect]) {
        self.tell(&mut STATE.lock(), parts);
    }

    pub fn present_after_panic(&self) {
        // The other processors have stopped. If one of them was at the queue, there is no
        // command in it but whole ones: see `Queue::update`.
        if let Some(mut state) = STATE.take_after_panic() {
            self.tell(&mut state, &[Rect::new(0, 0, i32::MAX, i32::MAX)]);
        }
    }

    fn tell(&self, state: &mut State, parts: &[Rect]) {
        let State { queue: Some(queue), untold } = state else {
            return;
        };
        let rest = [core::mem::take(untold)];
        let mut has_news = false;
        for part in rest.iter().chain(parts).filter(|part| !part.is_empty()) {
            let part = if untold.is_empty() { *part } else { untold.union(part) };
            *untold = if queue.update(&self.commands, part) { Rect::default() } else { part };
            has_news = true;
        }
        if has_news {
            self.ports.write(register::SYNC, 1);
        }
    }
}
