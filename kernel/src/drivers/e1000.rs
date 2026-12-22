//! Driver for the Intel e1000 family of Ethernet adapters: the 82540EM
//! (QEMU's `e1000`), the 82545EM (VMware's `e1000`) and the 82574L
//! (`e1000e` in both).
//!
//! The adapters on PCI Express interrupt by message (MSI): when a frame has
//! come in, and when the cable has changed. That wakes the network's task,
//! and the task looks at the receive ring. The older ones only have an
//! interrupt line, and the kernel cannot tell yet which input of the I/O APIC
//! it ends at ([`crate::irq`]). All interrupts of such an adapter stay masked,
//! and the task looks at the ring when the timer says a frame has come (see
//! [`crate::net`]).
//!
//! Frames are handed over in two rings of 64 descriptors, each with a
//! buffer of 2048 bytes of its own, so that a frame is always whole in one
//! buffer. The registers, the bits and the descriptors are in
//! `duffos_kcore::e1000`, where they are tested.

use alloc::boxed::Box;
use alloc::string::String;
use core::fmt::Write;

use duffos_kcore::e1000::{self as chip, Model, cause, ctrl, rctl, reg, tctl};
use duffos_kcore::pci::{self as layout, Bar};
use duffos_net::{Counters, Link, Mac};

use super::pci::{self, Device};
use crate::irq::{self, Kinds, Mode};
use crate::klog::{log_info, log_warn};
use crate::mm::dma::DmaBuffer;
use crate::mm::mmio::MmioRegion;
use crate::net;
use crate::net::adapter::{self, Adapter, Peek, Place, StartError};
use crate::sync::{Signal, SpinLock};
use crate::time::{self, Deadline};

/// Descriptors in each ring.
const RING: usize = 64;
/// The size of the buffer of one descriptor.
const BUFFER_BYTES: usize = 2048;
/// How long the adapter is given to come out of a reset.
const RESET_TIMEOUT_MS: u64 = 100;
/// How long a word of the EEPROM may take to be read.
const EEPROM_TIMEOUT_MS: u64 = 20;
/// How long the first interrupt may take, which the adapter is asked for.
const INTERRUPT_TIMEOUT_MS: u64 = 100;

/// The registers of the adapter that interrupts, for the handler. There is one
/// at most: DuffOS uses one adapter.
static INTERRUPTING: SpinLock<Option<MmioRegion>> = SpinLock::new("network-interrupt", None);
/// It has interrupted.
static INTERRUPTED: Signal = Signal::new();

/// Takes the causes from the adapter and has the network's task look.
fn on_interrupt(_context: usize) -> bool {
    let causes = match INTERRUPTING.lock().as_ref() {
        // Until the causes are taken back there is no further message. Reading
        // them does that, but not in every state of every model; writing them
        // does. A frame that comes in between has not been missed: the task
        // looks after this.
        Some(regs) => {
            let causes = regs.read32(reg::ICR);
            regs.write32(reg::ICR, causes);
            causes
        }
        None => 0,
    };
    if causes == 0 {
        return false;
    }
    INTERRUPTED.raise();
    net::kick();
    true
}

/// One adapter that runs.
pub struct E1000 {
    regs: MmioRegion,
    model: &'static Model,
    place: Place,
    mac: Mac,
    rx_ring: DmaBuffer,
    rx_buffers: DmaBuffer,
    /// The descriptor the adapter fills next.
    rx_next: usize,
    tx_ring: DmaBuffer,
    tx_buffers: DmaBuffer,
    /// The descriptor the next frame goes into.
    tx_next: usize,
    counters: Counters,
    stopped: bool,
}

/// The model of the adapter at `device`, if this driver knows it.
pub fn model(device: &Device) -> Option<&'static dyn adapter::Model> {
    chip::model(device.vendor_id, device.device_id).map(|model| model as &dyn adapter::Model)
}

impl adapter::Model for Model {
    fn name(&self) -> &'static str {
        self.name
    }

    fn tried(&self) -> bool {
        self.tried
    }

    fn start(&'static self, device: &Device) -> Result<Box<dyn Adapter>, StartError> {
        let regs = E1000::registers(device)?;
        let place = Place::Pci(device.location);
        match E1000::start(regs.clone(), self, place) {
            Ok(adapter) => Ok(Box::new(adapter)),
            Err(error) => {
                let mut told = String::new();
                for (name, register) in reg::TOLD {
                    let _ = write!(told, ", {name} {:08x}", regs.read32(register));
                }
                log_info!("Registers of the network adapter at {place}: {}", told.trim_start_matches(", "));
                Err(error)
            }
        }
    }
}

/// The offset of a descriptor in its ring.
const fn descriptor_at(index: usize) -> usize {
    index * chip::DESCRIPTOR_BYTES
}

/// The offset of a buffer among the buffers of a ring.
const fn buffer_at(index: usize) -> usize {
    index * BUFFER_BYTES
}

impl E1000 {
    /// Lets the adapter at `device` answer and use the bus, and maps its
    /// registers.
    fn registers(device: &Device) -> Result<MmioRegion, StartError> {
        let Some(Bar::Memory { address, size, .. }) = device.bar(0) else {
            return Err(StartError::NoRegisters);
        };
        if (size as usize) < reg::END {
            return Err(StartError::NoRegisters);
        }
        let wanted = layout::COMMAND_MEMORY | layout::COMMAND_BUS_MASTER;
        // The adapter is never to raise its interrupt line.
        let command = device.update_command(wanted | layout::COMMAND_INTERRUPT_DISABLE, 0);
        if command & wanted != wanted {
            return Err(StartError::Command);
        }
        // SAFETY: BAR 0 of an adapter of this family is its block of
        // registers, and `model` has found the device in the table of the
        // family; this driver is the only one that touches it.
        unsafe { MmioRegion::map(address, reg::END) }.map_err(|_| StartError::Map)
    }

    /// Takes over the adapter with these registers, which is `model`: resets
    /// it, reads its address, gives it its rings, and lets it receive and
    /// send.
    fn start(regs: MmioRegion, model: &'static Model, place: Place) -> Result<Self, StartError> {
        // No interrupts, before and after the reset, which lets them all
        // through again.
        regs.write32(reg::IMC, u32::MAX);
        regs.write32(reg::RCTL, 0);
        regs.write32(reg::TCTL, 0);
        regs.write32(reg::CTRL, regs.read32(reg::CTRL) | ctrl::RST);
        // The manual asks for a pause before the register is read again.
        time::delay_us(2000);
        let deadline = Deadline::after_ms(RESET_TIMEOUT_MS);
        while regs.read32(reg::CTRL) & ctrl::RST != 0 {
            if deadline.expired() {
                return Err(StartError::ResetTimeout);
            }
            time::delay_us(100);
        }
        regs.write32(reg::IMC, u32::MAX);
        let _ = regs.read32(reg::ICR);

        let mac = Self::read_mac(&regs, model).ok_or(StartError::NoAddress)?;
        let (low, high) = chip::mac_to_registers(mac.0);
        regs.write32(reg::RAL0, low);
        regs.write32(reg::RAH0, high);
        for entry in 0..reg::MTA_ENTRIES {
            regs.write32(reg::MTA + entry * 4, 0);
        }

        let mut rx_ring = DmaBuffer::new(RING * chip::DESCRIPTOR_BYTES).ok_or(StartError::NoMemory)?;
        let rx_buffers = DmaBuffer::new(RING * BUFFER_BYTES).ok_or(StartError::NoMemory)?;
        let mut tx_ring = DmaBuffer::new(RING * chip::DESCRIPTOR_BYTES).ok_or(StartError::NoMemory)?;
        let tx_buffers = DmaBuffer::new(RING * BUFFER_BYTES).ok_or(StartError::NoMemory)?;
        for index in 0..RING {
            let buffer = rx_buffers.phys() + buffer_at(index) as u64;
            rx_ring.write(descriptor_at(index), &chip::rx_descriptor(buffer));
            tx_ring.write(descriptor_at(index), &chip::tx_idle_descriptor());
        }

        regs.write32(reg::RDBAL, rx_ring.phys() as u32);
        regs.write32(reg::RDBAH, (rx_ring.phys() >> 32) as u32);
        regs.write32(reg::RDLEN, (RING * chip::DESCRIPTOR_BYTES) as u32);
        regs.write32(reg::RDH, 0);
        // Every descriptor but the last is the adapter's to fill.
        regs.write32(reg::RDT, (RING - 1) as u32);
        regs.write32(reg::TDBAL, tx_ring.phys() as u32);
        regs.write32(reg::TDBAH, (tx_ring.phys() >> 32) as u32);
        regs.write32(reg::TDLEN, (RING * chip::DESCRIPTOR_BYTES) as u32);
        regs.write32(reg::TDH, 0);
        regs.write32(reg::TDT, 0);
        regs.write32(reg::TIPG, chip::TIPG_COPPER);

        // The link: up, at the speed the other end offers.
        let control = regs.read32(reg::CTRL);
        regs.write32(
            reg::CTRL,
            (control | ctrl::SLU | ctrl::ASDE) & !(ctrl::LRST | ctrl::ILOS | ctrl::PHY_RST | ctrl::VME),
        );
        regs.write32(reg::RCTL, rctl::EN | rctl::BAM | rctl::SECRC);
        regs.write32(
            reg::TCTL,
            tctl::EN | tctl::PSP | tctl::COLLISION_THRESHOLD | tctl::COLLISION_DISTANCE,
        );
        let _ = regs.read32(reg::MPC);

        Ok(Self {
            regs,
            model,
            place,
            mac,
            rx_ring,
            rx_buffers,
            rx_next: 0,
            tx_ring,
            tx_buffers,
            tx_next: 0,
            counters: Counters::default(),
            stopped: false,
        })
    }

    /// The address of the adapter: what the reset has loaded into its
    /// address registers, or else the first three words of its EEPROM.
    fn read_mac(regs: &MmioRegion, model: &Model) -> Option<Mac> {
        let loaded = chip::mac_from_registers(regs.read32(reg::RAL0), regs.read32(reg::RAH0)).map(Mac);
        if let Some(mac) = loaded.filter(|mac| mac.is_unicast()) {
            return Some(mac);
        }
        let mut words = [0u16; 3];
        for (index, word) in words.iter_mut().enumerate() {
            regs.write32(reg::EERD, model.eeprom.read_command(index as u8));
            let deadline = Deadline::after_ms(EEPROM_TIMEOUT_MS);
            *word = loop {
                if let Some(word) = model.eeprom.read_result(regs.read32(reg::EERD)) {
                    break word;
                }
                if deadline.expired() {
                    return None;
                }
                time::delay_us(50);
            };
        }
        Some(Mac(chip::mac_from_eeprom(words))).filter(|mac| mac.is_unicast())
    }

    fn descriptor(ring: &mut DmaBuffer, index: usize) -> [u8; chip::DESCRIPTOR_BYTES] {
        let mut descriptor = [0u8; chip::DESCRIPTOR_BYTES];
        ring.read(descriptor_at(index), &mut descriptor);
        descriptor
    }
}

impl Adapter for E1000 {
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
        let (up, speed, full_duplex) = chip::link(self.regs.read32(reg::STATUS));
        Link { up, speed, full_duplex }
    }

    fn receive(&mut self, frame: &mut [u8]) -> Option<usize> {
        loop {
            let index = self.rx_next;
            let received = chip::rx_take(|| Self::descriptor(&mut self.rx_ring, index))?;
            let usable = received.whole && !received.damaged && received.length <= frame.len().min(BUFFER_BYTES);
            if usable {
                self.rx_buffers.read(buffer_at(index), &mut frame[..received.length]);
            }
            // The descriptor is empty again, and the adapter's to fill.
            let buffer = self.rx_buffers.phys() + buffer_at(index) as u64;
            self.rx_ring.write(descriptor_at(index), &chip::rx_descriptor(buffer));
            self.regs.write32(reg::RDT, index as u32);
            self.rx_next = (index + 1) % RING;
            if usable {
                self.counters.received_frames += 1;
                self.counters.received_bytes += received.length as u64;
                return Some(received.length);
            }
            self.counters.dropped += 1;
        }
    }

    fn can_transmit(&mut self) -> bool {
        chip::tx_is_done(&Self::descriptor(&mut self.tx_ring, self.tx_next))
    }

    fn transmit(&mut self, frame: &[u8]) -> bool {
        if frame.len() > chip::MAX_FRAME || !self.can_transmit() {
            self.counters.dropped += 1;
            return false;
        }
        let index = self.tx_next;
        let length = frame.len().max(chip::MIN_FRAME);
        self.tx_buffers.write(buffer_at(index), frame);
        if frame.len() < length {
            self.tx_buffers.clear(buffer_at(index) + frame.len(), length - frame.len());
        }
        let buffer = self.tx_buffers.phys() + buffer_at(index) as u64;
        self.tx_ring.write(descriptor_at(index), &chip::tx_descriptor(buffer, length));
        self.tx_next = (index + 1) % RING;
        self.regs.write32(reg::TDT, self.tx_next as u32);
        self.counters.sent_frames += 1;
        self.counters.sent_bytes += frame.len() as u64;
        true
    }

    fn counters(&mut self) -> Counters {
        // What the adapter had no room for while nobody looked.
        self.counters.dropped += self.regs.read32(reg::MPC) as u64;
        self.counters
    }

    fn peek(&self) -> Peek {
        Peek {
            address: self.rx_ring.phys() + (descriptor_at(self.rx_next) + chip::RX_STATUS_OFFSET) as u64,
            mask: chip::RX_DONE,
            wanted: chip::RX_DONE,
        }
    }

    fn interrupts(&mut self) -> Mode {
        let Place::Pci(location) = self.place;
        let Some(device) = pci::device_at(location) else {
            return Mode::Polled;
        };
        // An adapter from before PCI Express may say that it can interrupt by
        // message as well. The drivers of other systems leave that alone.
        let by_message = device.is_express();
        let kinds = Kinds {
            // The 82574L has a table of messages, too, and nothing to gain
            // from it: one message is enough here, and with the table it
            // counts its causes in another way.
            msi_x: by_message && cfg!(feature = "force-msi-x"),
            msi: by_message,
        };
        *INTERRUPTING.lock() = Some(self.regs.clone());
        let irq = irq::attach("network adapter", device, kinds, on_interrupt, 0);
        let mode = irq.mode();
        if mode == Mode::Polled {
            *INTERRUPTING.lock() = None;
            return mode;
        }
        let mut wanted = cause::WANTED;
        if mode == Mode::MsiX {
            self.regs.write32(reg::IVAR, chip::IVAR_ALL_FIRST);
            wanted |= cause::BY_TABLE;
        }
        self.regs.write32(reg::ITR, chip::INTERRUPT_GAP);
        self.regs.write32(reg::IMS, wanted);
        // That it can send messages does not mean that they arrive: that is up
        // to the chipset and what the firmware has made of it. So it is asked
        // for one. The task looks at the cable then, which does no harm.
        self.regs.write32(reg::ICS, cause::LINK);
        if INTERRUPTED.wait(INTERRUPT_TIMEOUT_MS) {
            return mode;
        }
        self.regs.write32(reg::IMC, u32::MAX);
        *INTERRUPTING.lock() = None;
        irq::detach(irq);
        log_warn!(
            "Network adapter at {} — an interrupt by {mode} that it was asked for did not arrive; it is looked at {} times a second instead",
            self.place,
            time::TICK_HZ
        );
        Mode::Polled
    }

    fn stop(&mut self) -> bool {
        if self.stopped {
            return true;
        }
        *INTERRUPTING.lock() = None;
        self.regs.write32(reg::IMC, u32::MAX);
        self.regs.write32(reg::RCTL, 0);
        self.regs.write32(reg::TCTL, 0);
        self.regs.write32(reg::CTRL, self.regs.read32(reg::CTRL) | ctrl::RST);
        time::delay_us(2000);
        let deadline = Deadline::after_ms(RESET_TIMEOUT_MS);
        while self.regs.read32(reg::CTRL) & ctrl::RST != 0 {
            if deadline.expired() {
                // It may still write to its rings: they are never handed
                // out again.
                self.rx_ring.abandon();
                self.rx_buffers.abandon();
                self.tx_ring.abandon();
                self.tx_buffers.abandon();
                return false;
            }
            time::delay_us(100);
        }
        self.regs.write32(reg::IMC, u32::MAX);
        self.stopped = true;
        true
    }
}
