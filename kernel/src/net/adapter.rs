//! What the network needs from an adapter, which adapters there are, and
//! which of them is used.
//!
//! The stack does not know the e1000: it sees an [`Adapter`]. A driver that
//! is to stand beside it has a type with that trait and one with the trait
//! [`Model`] for the kinds of adapter it knows, and gets a line in
//! [`DRIVERS`].

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::{self, Write};

use duffos_kcore::adapter::Change;
use duffos_kcore::network::{CLASS_NETWORK, is_wifi, wifi_maker, without_driver};
use duffos_kcore::pci::{self as layout, Bar};
use duffos_net::status::NO_WIFI;
use duffos_net::{Counters, Link, Mac, Unused};

use crate::drivers::pci::{self, Asleep, Device, Location};
use crate::drivers::{e1000, igb, realtek};
use crate::irq::Mode;
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::mm::mmio::MmioRegion;
use crate::util::FixedString;

/// A driver: says whether it knows a device, by the numbers of the device.
type Driver = fn(&Device) -> Option<&'static dyn Model>;

/// How long the name of an adapter may be: so much of it fits in the state of the network that
/// programs are told.
pub const ADAPTER_BYTES: usize = 48;

/// The drivers there are.
const DRIVERS: [Driver; 3] = [e1000::model, igb::model, realtek::model];

/// A kind of adapter that a driver knows.
pub trait Model: Sync {
    /// What the adapter is: "Intel 82540EM Gigabit Ethernet".
    fn name(&self) -> &'static str;
    /// Whether somebody has run the driver with such an adapter, be it one
    /// that a virtual machine makes up. What was only written from
    /// documents says so in the log, and is not taken for more by whoever
    /// sees it fail.
    fn tried(&self) -> bool;
    /// Takes over the adapter at `device`, which is of this kind: afterwards
    /// it receives and sends. A driver that cannot do that leaves a line in
    /// the log about the registers it found.
    fn start(&'static self, device: &Device) -> Result<Box<dyn Adapter>, StartError>;
}

/// Why an adapter could not be started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartError {
    /// The adapter does not have its registers where the driver expects them.
    NoRegisters,
    /// The registers could not be mapped.
    Map,
    /// The adapter sleeps and could not be woken.
    Asleep(Asleep),
    /// The adapter would not let its memory be reached or its bus be used.
    Command,
    /// The adapter did not come out of its reset.
    ResetTimeout,
    /// No address of the adapter could be read.
    NoAddress,
    /// No memory for the rings and their buffers.
    NoMemory,
    /// The adapter did not say that it uses the rings it was given.
    Rings,
}

impl StartError {
    /// The same for whoever sees that there is no network, in the taskbar or in Settings.
    pub fn why(self) -> Unused {
        match self {
            StartError::NoRegisters => Unused::NoRegisters,
            StartError::Map => Unused::Map,
            StartError::Asleep(_) => Unused::Asleep,
            StartError::Command => Unused::Command,
            StartError::ResetTimeout => Unused::ResetTimeout,
            StartError::NoAddress => Unused::NoAddress,
            StartError::NoMemory => Unused::NoMemory,
            StartError::Rings => Unused::Rings,
        }
    }
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // The log says how deep it sleeps as well.
            StartError::Asleep(error) => error.fmt(f),
            _ => f.write_str(self.why().words()),
        }
    }
}

/// Where an adapter is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// On the PCI bus, soldered to the board or in a slot of it.
    Pci(Location),
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Place::Pci(location) => location.fmt(f),
        }
    }
}

/// A byte of memory that says whether a frame waits in an adapter: the bits
/// of `mask` are those of `wanted` in it then. Most adapters set a bit when
/// they have put a frame down; others clear the one that says that the
/// place is theirs. The timer looks at the byte a hundred times a second,
/// without a lock and without touching the adapter.
///
/// Only the address changes while an adapter runs: `mask` and `wanted` are
/// the same for each of its frames.
#[derive(Clone, Copy)]
pub struct Peek {
    pub address: u64,
    pub mask: u8,
    pub wanted: u8,
}

/// A network adapter that runs.
pub trait Adapter: Send {
    /// What the adapter is, as its [`Model`] calls it.
    fn name(&self) -> &'static str;
    /// Where it is.
    fn place(&self) -> Place;
    /// Its address on the cable.
    fn mac(&self) -> Mac;
    /// How many descriptors its receive and its transmit ring have.
    fn rings(&self) -> (usize, usize);
    /// What the cable is doing.
    fn link(&mut self) -> Link;
    /// Takes the next frame that came in, if there is one: copies it into
    /// `frame` and returns its length.
    fn receive(&mut self, frame: &mut [u8]) -> Option<usize>;
    /// Whether a frame can be handed to the adapter right now.
    fn can_transmit(&mut self) -> bool;
    /// Hands a frame to the adapter to send. `false` if it has no room.
    fn transmit(&mut self, frame: &[u8]) -> bool;
    /// Has it take the frames that are for a group of machines as well, or leave them. As it is started it leaves them.
    fn hear_groups(&mut self, on: bool);
    /// What went over the cable since the adapter was started.
    fn counters(&mut self) -> Counters;
    /// Where the timer can see that a frame waits.
    fn peek(&self) -> Peek;
    /// Has the adapter interrupt from here on when a frame has come in or the
    /// cable has changed: its handler wakes the network's task
    /// ([`super::kick`]). Returns how it does; if not at all, the timer looks.
    fn interrupts(&mut self) -> Mode {
        Mode::Polled
    }
    /// Stops the adapter for good. `false` if it would not stop.
    fn stop(&mut self) -> bool;
}

/// For a driver: wakes the adapter at `device` if it sleeps, lets it answer and
/// use the bus, and maps its registers: the first `bytes` bytes of the first
/// block that it has in memory. Some have the same registers in front of it as
/// input and output ports, which are not used.
pub fn registers(device: &Device, bytes: usize) -> Result<MmioRegion, StartError> {
    if cfg!(feature = "sleeping-adapter") {
        device.sleep();
    }
    device.rouse("network adapter").map_err(StartError::Asleep)?;
    // A device has six of them at the most.
    let in_memory = (0..6).find_map(|index| match device.bar(index) {
        Some(Bar::Memory { address, size, .. }) => Some((address, size)),
        _ => None,
    });
    let (address, size) = in_memory.ok_or(StartError::NoRegisters)?;
    if (size as usize) < bytes {
        return Err(StartError::NoRegisters);
    }
    let wanted = layout::COMMAND_MEMORY | layout::COMMAND_BUS_MASTER;
    // The adapter does not pull its interrupt line before somebody listens there.
    let command = device.update_command(wanted | layout::COMMAND_INTERRUPT_DISABLE, 0);
    if command & wanted != wanted {
        return Err(StartError::Command);
    }
    // SAFETY: a driver asks for the registers of a device it has found in the
    // table of its models, and the first block in memory of every one of them
    // is its registers. Nobody else touches the device.
    unsafe { MmioRegion::map(address, bytes) }.map_err(|_| StartError::Map)
}

/// For a driver of an adapter that is known to fail when its link on PCI Express
/// goes to sleep between two frames, which the firmware may have allowed: does
/// not let it.
pub fn keep_link_awake(device: &Device) {
    if device.keep_link_awake() {
        log_info!(
            "The PCI Express link of the network adapter at {} does not go to sleep any more (ASPM), which this kind of adapter does not bear",
            device.location
        );
    }
}

/// For a driver: changes registers the way its kind of adapter wants it.
pub fn change(regs: &MmioRegion, changes: &[Change]) {
    for change in changes {
        regs.write32(change.register, change.of(regs.read32(change.register)));
    }
}

/// For a driver whose adapter could not be started: leaves the registers that
/// show how far it came in the log, with their names.
pub fn tell_registers(place: Place, regs: &MmioRegion, told: &[(&str, usize)]) {
    let mut words = String::new();
    for (name, register) in told {
        let _ = write!(words, ", {name} {:08x}", regs.read32(*register));
    }
    log_info!("Registers of the network adapter at {place}: {}", words.trim_start_matches(", "));
}

/// What the search for an adapter came to.
pub struct Found {
    /// The adapter that is used.
    pub adapter: Option<Box<dyn Adapter>>,
    /// The start has waited for a cable already, and no adapter has one.
    pub without_cable: bool,
    /// There is an adapter for Wi-Fi, which nobody drives.
    pub wifi_unused: bool,
    /// The one to talk of if none is used: the first that a driver knows and could not start, or
    /// else the first with a socket for a cable that nobody drives.
    pub unused: Option<NotUsed>,
}

/// An adapter that is there and is not used.
#[derive(Clone, Copy)]
pub struct NotUsed {
    pub name: FixedString<ADAPTER_BYTES>,
    pub place: Place,
    pub why: Unused,
}

/// An adapter that was started, and its numbers for the log.
struct Started {
    adapter: Box<dyn Adapter>,
    numbers: String,
}

/// Looks for network adapters, starts those that a driver knows, and
/// chooses one of them. Says in the log what it found.
///
/// With several, the first on the bus that has a cable in it is chosen. The
/// first of all is given the time an adapter needs to agree with the other
/// end, so that it is the same one at every start as long as nobody moves a
/// cable. A computer with one adapter does not wait here.
pub fn probe() -> Found {
    let mut started: Vec<Started> = Vec::new();
    let mut seen = 0;
    let mut wifi_unused = false;
    let mut unused: Option<NotUsed> = None;
    for device in pci::devices().iter().filter(|device| device.class == CLASS_NETWORK) {
        let place = Place::Pci(device.location);
        let numbers = alloc::format!("[{:04x}:{:04x}]", device.vendor_id, device.device_id);
        seen += 1;
        let mut keep = |name: &str, why: Unused| {
            if unused.is_none_or(|first| first.why == Unused::NoDriver && why != Unused::NoDriver) {
                unused = Some(NotUsed { name: name.into(), place, why });
            }
        };
        let Some(model) = DRIVERS.iter().find_map(|knows| knows(device)) else {
            if is_wifi(device.class, device.subclass) {
                wifi_unused = true;
                let maker = wifi_maker(device.vendor_id).map_or_else(String::new, |maker| alloc::format!("{maker} "));
                log_info!("Wi-Fi adapter at {place} ({maker}{numbers}) is not used: {NO_WIFI}");
            } else if realtek::is_too_old(device) {
                keep("Realtek RTL8139 Fast Ethernet", Unused::NoDriver);
                log_info!(
                    "Network adapter at {place} ({numbers}) is not used: it is an RTL8139 without the C+ mode, which DuffOS has no driver for"
                );
            } else if let Some(name) = without_driver(device.vendor_id, device.device_id) {
                let why = Unused::NoDriver;
                log_info!("Network adapter at {place} ({name} {numbers}) is not used: {}", why.words());
                keep(name, why);
            } else {
                let name = alloc::format!("{} {numbers}", device.class_name());
                log_info!("Network adapter at {place} is not one DuffOS knows ({name}); it is not used");
                keep(&name, Unused::NoDriver);
            }
            continue;
        };
        match model.start(device) {
            Ok(adapter) => {
                log_ok!(
                    "Found network adapter at {place} ({} {numbers}, MAC {})",
                    model.name(),
                    adapter.mac()
                );
                started.push(Started { adapter, numbers });
            }
            Err(error) => {
                log_fail!("Network adapter at {place} ({}) — {error}", model.name());
                keep(model.name(), error.why());
            }
        }
        if !model.tried() {
            log_info!(
                "The driver for the {} has not been tried on a real machine yet; if it does not work, this log says how far it came",
                model.name()
            );
        }
    }
    if seen == 0 {
        log_info!("No network adapter found; the network is not used");
    }
    let (chosen, with_cable) = match started.len() {
        0 | 1 => (0, true),
        _ => {
            // The first one is all there is to wait for: if it has a cable,
            // it is used whatever the others have.
            super::wait_until(super::LINK_WAIT_MS, || started[0].adapter.link().up);
            let with_cable = started.iter_mut().position(|other| other.adapter.link().up);
            (with_cable.unwrap_or(0), with_cable.is_some())
        }
    };
    let mut adapter = None;
    for (index, mut other) in started.into_iter().enumerate() {
        if index == chosen {
            adapter = Some(other.adapter);
            continue;
        }
        let place = other.adapter.place();
        log_info!(
            "Network adapter at {place} ({} {}) is not used: DuffOS uses one adapter, the first {}",
            other.adapter.name(),
            other.numbers,
            if with_cable { "with a cable in it" } else { "if none has a cable in it" }
        );
        if !other.adapter.stop() {
            warn_of_reset(place);
        }
    }
    Found {
        adapter,
        without_cable: !with_cable,
        wifi_unused,
        unused,
    }
}

/// An adapter would not stop: it is still in the reset it was put into.
pub fn warn_of_reset(place: Place) {
    log_warn!("Network adapter at {place} — it did not come out of its reset; it is left as it is");
}
