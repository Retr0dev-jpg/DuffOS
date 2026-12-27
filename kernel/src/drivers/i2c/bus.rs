//! The I2C controllers: where their registers are, how they are switched on, and how somebody waits
//! for a transfer.
//!
//! A controller is a function of a PCI device, or the firmware hides it from the bus and has its
//! registers in its tables. Either way the tables are what leads to it. They switch it on as
//! well: in many laptops it sleeps until somebody asks for it, and its registers read as all ones.
//!
//! A transfer takes less than a millisecond for a report and some ten for a descriptor. Whoever wants
//! one waits for the interrupt of the controller, and the other tasks run meanwhile. Where that
//! does not arrive the controller is looked at every hundredth of a second. Nobody yields in a loop
//! instead: whoever does that stands behind all the others, and on a computer with one processor that
//! has something to draw the pointer would stop now and then. When a transfer is given up, and
//! when somebody has to hurry, is the business of [`Controller::exchange`].

use alloc::format;
use alloc::string::String;
use core::fmt;
use core::sync::atomic::{AtomicU64, Ordering};

use duffos_aml::{Resource, Value};
use duffos_kcore::designware::{self, Clock, Controller, Fault, Registers, Reset, Speed, Unfit, Wait, Waiter};
use duffos_kcore::pci::{Bar, COMMAND_BUS_MASTER, COMMAND_INTERRUPT_DISABLE, COMMAND_MEMORY};

use super::MOST;
#[cfg(feature = "played-i2c")]
use super::played::Stage;
use crate::acpi::firmware::{self, DeviceRef};
use crate::drivers::pci;
use crate::irq::{self, Irq, Kinds, Mode};
use crate::klog::{log_info, log_ok, log_warn};
use crate::mm::mmio::MmioRegion;
use crate::sync::{InitCell, Mutex, Signal};
use crate::time;

/// How long somebody sleeps before they look at the controller themselves, for an interrupt can get
/// lost, or if there is none.
const LOOK_AGAIN_MS: u64 = 10;
/// What the log calls a controller.
const WHAT: &str = "I2C controller";
/// How long the first interrupt may take, which the controller is asked for.
const FIRST_INTERRUPT_MS: u64 = 100;

/// A controller of AMD that the security processor uses as well. The two would have to come to
/// terms by a mailbox that nobody describes.
const SHARED: &str = "AMDI0019";

/// Where a controller is, for the log.
#[derive(Clone, Copy)]
enum Place {
    Pci(pci::Location),
    Memory(u64),
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Place::Pci(location) => location.fmt(f),
            Place::Memory(address) => write!(f, "{address:#x}"),
        }
    }
}

/// The registers of a controller.
enum Block {
    Memory(MmioRegion),
    /// Those of one that is played for a test.
    #[cfg(feature = "played-i2c")]
    Played(&'static Stage),
}

impl Registers for Block {
    fn read(&self, register: usize) -> u32 {
        match self {
            Block::Memory(region) => region.read32(register),
            #[cfg(feature = "played-i2c")]
            Block::Played(stage) => stage.read(register),
        }
    }

    fn write(&self, register: usize, value: u32) {
        match self {
            Block::Memory(region) => region.write32(register, value),
            #[cfg(feature = "played-i2c")]
            Block::Played(stage) => stage.write(register, value),
        }
    }
}

/// What the tables and the PCI bus say about a controller.
struct Found {
    place: Place,
    address: u64,
    /// How long its block of registers is.
    size: u64,
    reset: Reset,
    /// The function that it is, or the line that it pulls if it is none.
    function: Option<&'static pci::Device>,
    line: Option<Line>,
}

/// An interrupt line as the tables have it.
#[derive(Clone, Copy)]
pub struct Line {
    pub number: u32,
    pub level: bool,
    pub active_low: bool,
}

impl Line {
    /// The first of what a device takes up.
    pub fn among(resources: &[Resource]) -> Option<Self> {
        resources.iter().find_map(|resource| match *resource {
            Resource::Irq { gsi, level, active_low, .. } => Some(Self { number: gsi, level, active_low }),
            _ => None,
        })
    }
}

impl Found {
    /// Where a controller is that the tables call `path`.
    fn find(controller: &DeviceRef, path: &str) -> Result<Self, String> {
        let name = controller.name();
        if name == SHARED {
            return Err(format!("its I2C controller ({path}) cannot be used: the security processor uses it as well, and the two cannot come to terms"));
        }
        // The firmware may have a controller both ways, and which one counts is whether the bus has it.
        if let Some(function) = controller.pci_function() {
            let Some(Bar::Memory { address, size, .. }) = function.bar(0) else {
                return Err(format!("its I2C controller at {} ({path}) cannot be used: its registers have no address", function.location));
            };
            let reset = Reset::of_pci(function.vendor_id, function.device_id);
            return Ok(Self { place: Place::Pci(function.location), address, size, reset, function: Some(function), line: None });
        }
        let resources = controller.resources().map_err(|error| format!("its I2C controller could not be found ({path}): {error}"))?;
        let memory = resources.iter().find_map(|resource| match *resource {
            Resource::Memory { base, length, .. } => Some((base, length)),
            _ => None,
        });
        // One without either is not there, or the firmware has not set it up.
        let Some((address, size)) = memory.filter(|&(address, _)| address != 0) else {
            return Err(format!("its I2C controller could not be found ({path})"));
        };
        let reset = Reset::of_name(&name);
        Ok(Self { place: Place::Memory(address), address, size, reset, function: None, line: Line::among(&resources) })
    }

    fn map(&self) -> Result<Block, String> {
        let bytes = self.reset.bytes();
        if self.size < bytes as u64 {
            return Err(format!("its registers would take {bytes} bytes, and it has {}", self.size));
        }
        if self.function.is_none() && !firmware::may_use(self.address, bytes as u64) {
            return Err(String::from("where its registers would be is something else"));
        }
        // SAFETY: this is where the first BAR of the function is that the tables call an I2C controller,
        // or where they have the registers of one that is no such function, and nothing that the
        // kernel knows of is there. Nobody else drives such a controller. It is asked first what it is,
        // by a register that can be read without consequences.
        let region = unsafe { MmioRegion::map(self.address, bytes) };
        region.map(Block::Memory).map_err(|error| format!("its registers cannot be mapped: {error}"))
    }
}

/// A controller that is in use.
pub struct Bus {
    place: Place,
    registers: Block,
    /// Held during a transfer: there is one at a time.
    controller: Mutex<Controller>,
    /// Raised by its interrupt.
    has_interrupted: Signal,
    /// Not there if nothing arrives.
    irq: InitCell<Irq>,
    transfers: AtomicU64,
}

/// The controllers, where the handler of their interrupts finds them.
static BUSES: [InitCell<Bus>; MOST] = [const { InitCell::new() }; MOST];

fn on_interrupt(number: usize) -> bool {
    let Some(bus) = BUSES[number].get() else {
        return false;
    };
    let is_its_own = designware::has_interrupted(&bus.registers);
    if is_its_own {
        bus.has_interrupted.raise();
    }
    is_its_own
}

/// Gets the controller ready that will have the number `number`, for devices that can follow
/// `speed`. An error is why it cannot be used, with its name and place.
pub fn open(number: usize, controller: &DeviceRef, speed: Speed) -> Result<&'static Bus, String> {
    let path = controller.path();
    let found = Found::find(controller, &path)?;
    let bus = set_up(controller, &found, speed).map_err(|why| format!("its I2C controller at {} ({path}) cannot be used: {why}", found.place))?;
    // The numbers are given out by one task and each once.
    let _ = BUSES[number].set(bus);
    let bus = BUSES[number].get().ok_or("there is no place for its I2C controller")?;
    let mode = bus.listen(number, &found);
    let kilohertz = bus.controller.lock().speed().kilohertz();
    log_ok!("Initialized I2C controller at {} (DesignWare, {kilohertz} kHz, {})", found.place, Interrupting(mode));
    Ok(bus)
}

/// How something interrupts, as the log says it.
pub struct Interrupting(pub Mode);

impl fmt::Display for Interrupting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Mode::Polled => f.write_str("no interrupt"),
            mode => write!(f, "interrupts by {mode}"),
        }
    }
}

fn set_up(controller: &DeviceRef, found: &Found, speed: Speed) -> Result<Bus, String> {
    // What it forgets when it is switched on, be it by the tables or by the bus. Its registers can be read
    // before that, too.
    let before = found.function.map(|function| (function.power_state(), function.save()));
    // If that goes wrong it may be on all the same. If it is not, this is why.
    let switched_on = controller.power_on();
    if let (Some(function), Some((state, before))) = (found.function, before) {
        // One that does not wake is found out by its registers below.
        if function.wake() {
            before.restore();
            if state != 0 {
                log_info!("Woke the {WHAT} at {} (it was left in power state D{state})", found.place);
            }
        }
        function.update_command(COMMAND_MEMORY | COMMAND_BUS_MASTER | COMMAND_INTERRUPT_DISABLE, 0);
    }
    #[cfg(feature = "played-i2c")]
    let registers = match Stage::set(controller) {
        Some(stage) => Block::Played(stage),
        None => found.map()?,
    };
    #[cfg(not(feature = "played-i2c"))]
    let registers = found.map()?;
    let said = controller.evaluate(speed.method(), &[]).ok().flatten().and_then(|numbers| clock_of(&numbers));
    let ready = Controller::start(&registers, found.reset, speed, said).map_err(|unfit| match switched_on {
        Err(error) if unfit == Unfit::Asleep => format!("{unfit}, and the tables of the firmware could not switch it on: {error}"),
        _ => format!("{unfit}"),
    })?;
    Ok(Bus {
        place: found.place,
        registers,
        controller: Mutex::new("i2c-bus", ready),
        has_interrupted: Signal::new(),
        irq: InitCell::new(),
        transfers: AtomicU64::new(0),
    })
}

/// The clock that the tables have for a speed.
fn clock_of(numbers: &Value) -> Option<Clock> {
    let Value::Package(numbers) = numbers else {
        return None;
    };
    let mut read = [0; 3];
    for (place, number) in read.iter_mut().zip(numbers.iter()) {
        *place = number.integer()?;
    }
    Clock::said(&read[..numbers.len().min(3)])
}

impl Bus {
    /// Has the controller interrupt, if one of the ways to do so works. Returns which.
    fn listen(&self, number: usize, found: &Found) -> Mode {
        let irq = match (found.function, found.line) {
            (Some(function), _) => irq::try_attach(WHAT, function, Kinds { msi_x: false, msi: true }, on_interrupt, number),
            (None, Some(line)) => irq::attach_line(WHAT, line.number, line.level, line.active_low, on_interrupt, number)
                .inspect_err(|error| log_warn!("Interrupt line {} — the I2C controller at {}: {error}", line.number, self.place))
                .ok(),
            (None, None) => None,
        };
        let Some(irq) = irq else {
            return Mode::Polled;
        };
        // That somebody listens does not mean that anything arrives.
        self.controller.lock().ask_for_interrupt(&self.registers);
        let has_arrived = self.has_interrupted.wait(FIRST_INTERRUPT_MS);
        designware::stop(&self.registers, true);
        let mode = irq.mode();
        if has_arrived {
            // It is set here and nowhere else.
            let _ = self.irq.set(irq);
            return mode;
        }
        irq::detach(irq);
        // If it was on a line that had to be given up meanwhile, the log says so already.
        if mode != Mode::Polled {
            log_warn!(
                "I2C controller at {} — an interrupt by {mode} that it was asked for did not arrive; it is looked at again and again instead",
                self.place
            );
        }
        Mode::Polled
    }

    fn interrupts(&self) -> bool {
        self.irq.get().is_some_and(|irq| irq.interrupts().arrive())
    }

    /// Writes to the device at `address`, and then reads as many bytes as there is room for in
    /// `read`. At least one of the two has something in it. Waits for the bus, and until
    /// the transfer is over.
    pub fn exchange(&self, address: u16, write: &[u8], read: &mut [u8]) -> Result<(), Fault> {
        let controller = self.controller.lock();
        self.transfers.fetch_add(1, Ordering::Relaxed);
        controller.exchange(&self.registers, &mut Patience(self), address, write, read)
    }
}

/// Somebody who waits for a transfer.
struct Patience<'a>(&'a Bus);

impl Waiter for Patience<'_> {
    fn now_ms(&self) -> u64 {
        time::uptime_ms()
    }

    fn wait(&mut self, wait: Wait) {
        let Self(bus) = self;
        match wait {
            Wait::For(events) => {
                if bus.interrupts() {
                    designware::let_interrupt(&bus.registers, events);
                }
                bus.has_interrupted.wait(LOOK_AGAIN_MS);
            }
            Wait::Hurry => core::hint::spin_loop(),
        }
    }
}

/// Stops the controllers that are in use.
pub fn stop_all() {
    for bus in BUSES.iter().filter_map(InitCell::get) {
        let _controller = bus.controller.lock();
        designware::stop(&bus.registers, true);
        log_ok!("Stopped I2C controller at {} ({} transfers)", bus.place, bus.transfers.load(Ordering::Relaxed));
    }
}
