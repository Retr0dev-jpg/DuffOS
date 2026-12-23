//! Driver for Realtek's Ethernet adapters: the RTL8139C+ (QEMU's `rtl8139`)
//! and its descendants on PCI Express, the 8136, the 8111/8168 and the 8125,
//! which are on the boards of most PCs.
//!
//! They hand frames over like Intel's, through two rings of descriptors
//! ([`crate::net::rings`]), with one difference: a bit in each descriptor says
//! whose it is. The adapter goes on by itself as long as it finds descriptors
//! that are its own, and all of them are its own at first. The registers and
//! the descriptors are in `duffos_kcore::realtek`, and what is done with the
//! registers, in which order, is in `duffos_kcore::realtek::chip`, where it is
//! run against a made-up chip.
//!
//! **Only the 8139C+ was ever run, and only QEMU's.** Everything that is done
//! for the others alone is written from documents, and the log says so when it
//! finds one. It also says which chip it is, for the same number on the bus
//! stands for twenty of them; that is the first thing to ask for when one does
//! not work. The least is known about the 8125: if it turns out not to work on
//! a real computer, and it is not found why, its line in the table of models is
//! to go, and not to be left as a promise.
//!
//! **An order to send can get lost.** An adapter that has just looked into its
//! transmit ring for the last time, and is told in the same moment that there
//! is a frame, stops all the same. So as long as a frame waits it is told
//! again whenever somebody looks for frames that came in.
//!
//! **An adapter that ran out of descriptors** may receive nothing more until it
//! is told that this was seen. So it is told whenever the receive ring is
//! empty, whatever became of the frames in it: a burst of damaged ones, or of
//! ones that are too long, fills the ring as well as any other.
//!
//! **Interrupts** are all masked, by [`Chip::take_over`], and the network's task
//! looks at the receive ring when the timer says a frame has come (see
//! [`crate::net`]).

use alloc::boxed::Box;

use duffos_kcore::realtek::chip::{Chip, Registers};
use duffos_kcore::realtek::{self as layout, COUNTER_MISSED, COUNTERS_BYTES, Cplus, Missed, Model, reg};
use duffos_net::{Counters, Link, Mac};

use super::pci::Device;
use crate::klog::{log_info, log_warn};
use crate::mm::dma::DmaBuffer;
use crate::mm::mmio::MmioRegion;
use crate::net::adapter::{self, Adapter, Peek, Place, StartError};
use crate::net::rings::{RING, Rings};
use crate::time;

impl Registers for MmioRegion {
    fn read8(&self, register: usize) -> u8 {
        self.read(register)
    }

    fn read16(&self, register: usize) -> u16 {
        self.read(register)
    }

    fn read32(&self, register: usize) -> u32 {
        self.read(register)
    }

    fn write8(&self, register: usize, value: u8) {
        self.write(register, value)
    }

    fn write16(&self, register: usize, value: u16) {
        self.write(register, value)
    }

    fn write32(&self, register: usize, value: u32) {
        self.write(register, value)
    }

    fn pause_us(&self, microseconds: u64) {
        time::delay_us(microseconds);
    }
}

/// One adapter that runs.
struct Realtek {
    chip: Chip<MmioRegion>,
    model: &'static Model,
    place: Place,
    mac: Mac,
    rings: Rings<Cplus>,
    /// Where the adapter writes its counters, and what they have said.
    tally: DmaBuffer,
    missed: Missed,
    stopped: bool,
}

/// The model of the adapter at `device`, if this driver knows it.
pub fn model(device: &Device) -> Option<&'static dyn adapter::Model> {
    layout::model(device.vendor_id, device.device_id, device.revision).map(|model| model as &dyn adapter::Model)
}

/// Whether `device` is an 8139 that this driver does not drive, because it is
/// older than the C+ mode.
pub fn is_too_old(device: &Device) -> bool {
    layout::is_too_old(device.vendor_id, device.device_id, device.revision)
}

impl adapter::Model for Model {
    fn name(&self) -> &'static str {
        self.name
    }

    fn tried(&self) -> bool {
        self.tried
    }

    fn start(&'static self, device: &Device) -> Result<Box<dyn Adapter>, StartError> {
        let regs = adapter::registers(device, self.family.registers())?;
        let place = Place::Pci(device.location);
        let chip = Chip::new(regs.clone(), self.family);
        if let Some(version) = chip.version() {
            log_info!("Network adapter at {place} has chip {version} (Realtek's number for its version)");
        }
        let tell = || adapter::tell_registers(place, &regs, &reg::TOLD);
        let mut adapter = Realtek::prepare(chip, self, place).inspect_err(|_| tell())?;
        if !adapter.run() {
            // The registers are told before the reset, which brings back what
            // they hold without a driver. And the adapter has the addresses
            // of the rings, so it has to stand still before their memory is
            // given back.
            tell();
            adapter.stop();
            return Err(StartError::Rings);
        }
        Ok(Box::new(adapter))
    }
}

/// The address the adapter has, if it can be one.
fn address(chip: &Chip<MmioRegion>) -> Option<Mac> {
    chip.addresses().map(Mac).find(|mac| mac.is_unicast())
}

impl Realtek {
    /// Takes over the adapter, which is `model`: resets it, reads its
    /// address, and sees to the cable. It has no rings yet.
    fn prepare(chip: Chip<MmioRegion>, model: &'static Model, place: Place) -> Result<Self, StartError> {
        // The firmware has left the address there, too.
        let left = address(&chip);
        if !chip.take_over() {
            return Err(StartError::ResetTimeout);
        }
        let mac = address(&chip).or(left).ok_or(StartError::NoAddress)?;
        chip.set_address(mac.0);
        if !chip.wake_cable() {
            log_warn!(
                "Network adapter at {place} — the part of it that drives the cable could not be woken; the cable may not be noticed"
            );
        }
        let mut rings = Rings::new()?;
        rings.shortest = chip.shortest_frame();
        Ok(Self {
            chip,
            model,
            place,
            mac,
            rings,
            tally: DmaBuffer::new(COUNTERS_BYTES).ok_or(StartError::NoMemory)?,
            missed: Missed::default(),
            stopped: false,
        })
    }

    /// Gives the adapter its rings, and lets it receive and send. `false` if
    /// it does not say that it does.
    fn run(&self) -> bool {
        self.chip.run(self.rings.receive_address(), self.rings.transmit_address());
        self.chip.count(self.tally.phys());
        self.chip.is_running()
    }
}

impl Adapter for Realtek {
    fn name(&self) -> &'static str {
        self.model.name
    }

    fn place(&self) -> Place {
        self.place
    }

    fn mac(&self) -> Mac {
        self.mac
    }

    fn rings(&self) -> (usize, usize) {
        (RING, RING)
    }

    fn link(&mut self) -> Link {
        let (up, speed, full_duplex) = self.chip.link();
        Link { up, speed, full_duplex }
    }

    fn receive(&mut self, frame: &mut [u8]) -> Option<usize> {
        // The adapter sees by itself which descriptors are empty again.
        let received = self.rings.receive(frame, |_| {});
        if received.is_some() {
            return received;
        }
        // Every descriptor is the adapter's now. If it had run out of them,
        // this is when it can go on.
        self.chip.forget();
        if self.rings.is_sending() {
            self.chip.look_for_frames();
        }
        None
    }

    fn can_transmit(&mut self) -> bool {
        self.rings.can_transmit()
    }

    fn transmit(&mut self, frame: &[u8]) -> bool {
        let sent = self.rings.transmit(frame).is_some();
        if sent {
            self.chip.look_for_frames();
        }
        sent
    }

    fn counters(&mut self) -> Counters {
        // What the adapter had no room for while nobody looked. It takes a
        // moment to write that down: what is read here is from the last time
        // somebody asked.
        if self.chip.has_counted() {
            let mut missed = [0; 2];
            self.tally.read(COUNTER_MISSED, &mut missed);
            self.rings.counters.dropped += self.missed.more(u16::from_le_bytes(missed));
            self.chip.count(self.tally.phys());
        }
        self.rings.counters
    }

    fn peek(&self) -> Peek {
        self.rings.peek()
    }

    fn stop(&mut self) -> bool {
        if self.stopped {
            return true;
        }
        if !self.chip.stop() {
            self.rings.abandon();
            self.tally.abandon();
            return false;
        }
        self.stopped = true;
        true
    }
}
