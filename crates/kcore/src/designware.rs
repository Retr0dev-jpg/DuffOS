//! The I2C controllers that Synopsys calls DesignWare. The chipsets of Intel have
//! had them since about 2013, and those of AMD have them too: the touchpad of most
//! laptops hangs on one.
//!
//! I2C is a bus of two wires, one for the clock and one for the data. The controller
//! says the address of a device and whether it wants to write or to read, the device
//! acknowledges, and then the bytes go over the wire one after the other. What nearly
//! every device wants is one transfer ([`Controller::exchange`]): some bytes are written,
//! which say what is meant, and without letting go of the bus some are read.
//!
//! The driver puts one *command* for each byte into a queue of the controller and
//! takes the bytes that were read out of another one. Both are short, and how short is
//! up to the chipset, so a transfer is carried out bit by bit: [`Transfer::go_on`]
//! does what can be done at this moment and says for what the next step has to wait.
//! How that is done is the business of the kernel ([`Waiter`]). Nothing here waits by
//! itself, but for a register that changes within a few clocks.
//!
//! Some controllers hold the clock down when no command waits and the transfer is not
//! over; others take that for its end. Which it is they do not say. So a transfer that
//! ended too early because nobody came in time is carried out once more, by somebody who
//! does not let go of it.
//!
//! **How fast the bus is** depends on the clock that the controller is given, and that
//! is nowhere in its registers. Many tables of the firmware have the right numbers
//! ([`Clock::said`]), and some firmware has written them into the registers before. Where
//! nobody says anything the numbers are those for the fastest clock there is
//! ([`Clock::for_the_fastest`]): with a slower one the bus is slower than it could
//! be, and never faster than its devices can follow.
//!
//! What the registers do is in the databook of the controller (DW_apb_i2c). It was not
//! at hand: this was written from what the drivers of free systems say about them.

use core::fmt;

/// The registers of a controller. The kernel has them in memory, and the tests have
/// somebody who plays them.
pub trait Registers {
    fn read(&self, register: usize) -> u32;
    fn write(&self, register: usize, value: u32);
}

/// How long the block of registers is, without what Intel has put behind it.
pub const BYTES: usize = 0x100;

/// Where the registers are.
pub mod register {
    /// What kind of controller it is to be, see [`super::control`].
    pub const CONTROL: usize = 0x00;
    /// The address of the device that is meant.
    pub const TARGET: usize = 0x04;
    /// The two queues: a write is a command, see [`super::command`], and a read takes
    /// a byte that has come.
    pub const DATA_COMMAND: usize = 0x10;
    /// For how many of its clocks the controller leaves the clock of the bus high and
    /// low: at 100 kHz, and at 400 kHz.
    pub const STANDARD_HIGH: usize = 0x14;
    pub const STANDARD_LOW: usize = 0x18;
    pub const FAST_HIGH: usize = 0x1C;
    pub const FAST_LOW: usize = 0x20;
    /// The events, see [`super::event`]: those that interrupt now, those that may, and
    /// all of them.
    pub const INTERRUPTS: usize = 0x2C;
    pub const INTERRUPT_MASK: usize = 0x30;
    pub const RAW_INTERRUPTS: usize = 0x34;
    /// There is something to take when more bytes than this have come, and something to
    /// give when no more commands than that are left.
    pub const RECEIVE_THRESHOLD: usize = 0x38;
    pub const COMMAND_THRESHOLD: usize = 0x3C;
    /// Reading these forgets all events, and that a transfer was broken off.
    pub const CLEAR_ALL: usize = 0x40;
    pub const CLEAR_ABORT: usize = 0x54;
    /// Switches the controller on and off, see [`super::enable`].
    pub const ENABLE: usize = 0x6C;
    /// How many commands wait, and how many bytes.
    pub const COMMANDS_WAITING: usize = 0x74;
    pub const BYTES_WAITING: usize = 0x78;
    /// For how many clocks the data stays after the clock has gone low.
    pub const HOLD: usize = 0x7C;
    /// Why a transfer was broken off, see [`super::Fault::of_abort`].
    pub const ABORT_SOURCE: usize = 0x80;
    /// Whether it is on. That it was switched off takes a moment.
    pub const IS_ENABLED: usize = 0x9C;
    /// How deep the queues are.
    pub const PARAMETERS: usize = 0xF4;
    /// Its version, as letters.
    pub const VERSION: usize = 0xF8;
    /// What all of them say here, see [`super::DESIGNWARE`].
    pub const TYPE: usize = 0xFC;
}

/// Bits of the control register.
mod control {
    /// It asks, and does not answer.
    pub const MASTER: u32 = 1 << 0;
    pub const STANDARD: u32 = 1 << 1;
    pub const FAST: u32 = 2 << 1;
    /// It can begin anew without letting go of the bus.
    pub const RESTART: u32 = 1 << 5;
    pub const NO_DEVICE: u32 = 1 << 6;
}

/// Bits of a command, beside the byte that is to be written.
pub mod command {
    pub const READ: u32 = 1 << 8;
    /// The transfer ends behind this byte.
    pub const STOP: u32 = 1 << 9;
    /// The address is said anew before this byte.
    pub const RESTART: u32 = 1 << 10;
}

/// The events.
pub mod event {
    /// Bytes have come, more than the threshold.
    pub const RECEIVED: u32 = 1 << 2;
    /// There is room for commands.
    pub const WANTS_COMMANDS: u32 = 1 << 4;
    /// The transfer was broken off.
    pub const ABORT: u32 = 1 << 6;
    /// The bus is free again.
    pub const STOP: u32 = 1 << 9;
}

/// Bits of the register that switches it on.
mod enable {
    pub const ON: u32 = 1 << 0;
    /// The transfer that is under way is to be broken off. The bit goes away when it is.
    pub const ABORT: u32 = 1 << 1;
}

/// What [`register::TYPE`] says in every controller of this kind.
pub const DESIGNWARE: u32 = 0x4457_0140;
/// What a register says where nobody answers.
const NOBODY: u32 = u32::MAX;
/// From this version on ("1.11a") it can be told how long the data stays.
const KNOWS_HOLD: u32 = 0x3131_312A;
/// A register that changes within a few clocks is looked at this many times. Each look
/// takes about a microsecond.
const LOOKS: usize = 1_000;
/// The last bytes may be on their way into the queue when the end is reported.
const LATE_LOOKS: usize = 100;

/// A transfer is given up when nothing of it has moved for so long. A device may hold the
/// clock while it thinks, and none needs a tenth of this.
const STILL_MS: u64 = 100;
/// So long one may take that does move, on a bus where every byte is held up or on a computer
/// that has no time. The longest there is takes a tenth of a second.
const MOST_MS: u64 = 5_000;
/// So many times a transfer that ended too early is carried out in a hurry. Even
/// then something else can come in between.
const HURRIED: usize = 3;
/// Whoever is in a hurry and sees nothing move for longer than this waits like others.
const HURRY_MS: u64 = 2;

/// What the user of a bus wants of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speed {
    /// 100 kHz.
    Standard,
    /// 400 kHz. Faster ones there are, and no touchpad needs them.
    Fast,
}

impl Speed {
    /// The one for a device that can follow so many hertz.
    pub fn for_device(hertz: u32) -> Self {
        if hertz >= 400_000 { Speed::Fast } else { Speed::Standard }
    }

    pub fn kilohertz(self) -> u32 {
        match self {
            Speed::Standard => 100,
            Speed::Fast => 400,
        }
    }

    /// The method of a controller in the tables of the firmware that has the numbers
    /// for this speed.
    pub fn method(self) -> &'static str {
        match self {
            Speed::Standard => "SSCN",
            Speed::Fast => "FMCN",
        }
    }

    fn registers(self) -> (usize, usize) {
        match self {
            Speed::Standard => (register::STANDARD_HIGH, register::STANDARD_LOW),
            Speed::Fast => (register::FAST_HIGH, register::FAST_LOW),
        }
    }
}

/// How the clock of the bus is made: how many clocks of the controller it is high and
/// low, and for how many the data stays after it has gone low.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clock {
    pub high: u16,
    pub low: u16,
    pub hold: u16,
}

impl Clock {
    /// The controller takes no less, and with more than the most even the fastest clock would
    /// make a bus that is slower than any.
    const LEAST: (u16, u16) = (6, 8);
    const MOST: u16 = 4_000;
    /// A quarter of a microsecond with the fastest clock, and half of one with 100 MHz.
    /// Some devices need that long to see that the clock has gone low, and none may be
    /// given more than nine tenths.
    const HOLD: u16 = 50;

    /// The numbers for a controller that is given 216 MHz, the fastest clock that is
    /// known of any chipset: what the bus has to be high and low at least, and 0.3
    /// microseconds in which a wire changes, less the clocks that the controller adds
    /// itself.
    pub const fn for_the_fastest(speed: Speed) -> Self {
        let (high, low) = match speed {
            Speed::Standard => (926, 1079),
            Speed::Fast => (192, 345),
        };
        Self { high, low, hold: Self::HOLD }
    }

    /// The numbers that the tables of the firmware have: high, low and hold. `None` if
    /// they cannot be right.
    pub fn said(numbers: &[u64]) -> Option<Self> {
        let number = |at: usize| u16::try_from(*numbers.get(at)?).ok();
        let hold = number(2).filter(|&hold| hold > 0).unwrap_or(Self::HOLD);
        Self { high: number(0)?, low: number(1)?, hold }.checked()
    }

    fn checked(self) -> Option<Self> {
        let is_right = (Self::LEAST.0..=Self::MOST).contains(&self.high) && (Self::LEAST.1..=Self::MOST).contains(&self.low);
        // The data has to be there before the clock is high again.
        is_right.then_some(Self { hold: self.hold.min(self.low / 2), ..self })
    }

    /// What the firmware has written into the registers: what stood there before a reset and
    /// does not after it. The firmware knows the clock. What is the same is what every
    /// controller begins with, and says nothing about this one.
    fn left_by_firmware(before: Self, after: Self) -> Option<Self> {
        let hold = if before.hold == after.hold { Self::HOLD } else { before.hold };
        ((before.high, before.low) != (after.high, after.low)).then_some(Self { hold, ..before })?.checked()
    }

    /// What stands in the registers.
    fn read(registers: &impl Registers, speed: Speed) -> Self {
        let (high, low) = speed.registers();
        let number = |register| registers.read(register) as u16;
        Self { high: number(high), low: number(low), hold: number(register::HOLD) }
    }

    fn write(self, registers: &impl Registers, speed: Speed) {
        let (high, low) = speed.registers();
        registers.write(high, self.high.into());
        registers.write(low, self.low.into());
        if registers.read(register::VERSION) >= KNOWS_HOLD {
            // The higher half is the same for what the devices say. With none at all
            // there a device that is quick to answer looks like somebody else on the bus.
            registers.write(register::HOLD, u32::from(self.hold) | 1 << 16);
        }
    }
}

/// How a controller is taken out of the reset in which it may be. Intel has put
/// registers of its own around those in its chipsets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reset {
    /// It has none that is known.
    None,
    /// In chipsets from 2015 on. It is reset as a whole and let go again.
    Whole,
    /// In those before. It is only let go: how it is set up from the beginning is not known.
    LetGo,
}

impl Reset {
    const WHOLE_AT: usize = 0x204;
    const LET_GO_AT: usize = 0x804;
    /// The two halves of the controller, and the engine for transfers beside it.
    const HALVES: u32 = 0b011;
    const ALL: u32 = 0b111;

    /// How long the block of registers has to be for it.
    pub fn bytes(self) -> usize {
        match self {
            Reset::None => BYTES,
            Reset::Whole => Self::WHOLE_AT + 4,
            Reset::LetGo => Self::LET_GO_AT + 4,
        }
    }

    /// The reset of a controller that is a function of a PCI device.
    pub fn of_pci(vendor: u16, device: u16) -> Self {
        const INTEL: u16 = 0x8086;
        match (vendor, device) {
            // Haswell, Broadwell, Bay Trail and Braswell. There will be no more of these.
            (INTEL, 0x9C61 | 0x9C62 | 0x9CE1 | 0x9CE2 | 0x0F41..=0x0F47 | 0x22C1..=0x22C7) => Reset::LetGo,
            (INTEL, _) => Reset::Whole,
            _ => Reset::None,
        }
    }

    /// That of one that only the tables of the firmware know, by its name there.
    pub fn of_name(name: &str) -> Self {
        match name {
            // The same four chipsets, where the setup of the firmware hides it from the bus.
            "INT33C2" | "INT33C3" | "INT3432" | "INT3433" | "80860F41" | "808622C1" => Reset::LetGo,
            _ => Reset::None,
        }
    }

    fn carry_out(self, registers: &impl Registers) {
        match self {
            Reset::None => {}
            Reset::Whole => {
                registers.write(Self::WHOLE_AT, 0);
                registers.write(Self::WHOLE_AT, Self::ALL);
            }
            Reset::LetGo => {
                let before = registers.read(Self::LET_GO_AT);
                registers.write(Self::LET_GO_AT, before | Self::HALVES);
            }
        }
    }
}

/// Why a controller cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unfit {
    /// Its registers read as all ones.
    Asleep,
    /// It is another kind of controller; this is what it says instead.
    Unknown(u32),
    /// It does not switch itself off.
    Stuck,
}

impl fmt::Display for Unfit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unfit::Asleep => f.write_str("its registers do not answer, so it has no power or no clock"),
            Unfit::Unknown(says) => write!(f, "it is no DesignWare controller (its type is {says:#010x})"),
            Unfit::Stuck => f.write_str("it does not switch itself off"),
        }
    }
}

/// Why a transfer did not come to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// No device has acknowledged this address.
    NobodyAnswers(u16),
    /// The device did not take a byte that was written to it.
    Refused,
    /// Somebody else spoke at the same time, or it looked like that.
    Disturbed,
    /// The transfer never began: somebody holds a wire of the bus down.
    BusHeld,
    /// It began and did not end in time.
    Late,
    /// It ended before all bytes were there.
    CutShort,
    /// The controller does not switch itself off.
    Stuck,
    /// The registers of the controller do not answer any more.
    Gone,
    /// The controller has broken it off, for a reason that does not come up here.
    BrokenOff(u32),
}

impl Fault {
    /// What the register with the reasons means. `address` is that of the device.
    fn of_abort(reasons: u32, address: u16) -> Self {
        const NO_ADDRESS: u32 = 0b111;
        const NO_DATA: u32 = 1 << 3;
        const LOST: u32 = 1 << 12;
        const HELD: u32 = 1 << 17;
        if reasons & NO_ADDRESS != 0 {
            Fault::NobodyAnswers(address)
        } else if reasons & NO_DATA != 0 {
            Fault::Refused
        } else if reasons & LOST != 0 {
            Fault::Disturbed
        } else if reasons & HELD != 0 {
            Fault::BusHeld
        } else {
            Fault::BrokenOff(reasons)
        }
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Fault::NobodyAnswers(address) => write!(f, "nobody answers at address {address:#x}"),
            Fault::Refused => f.write_str("it did not take what was written to it"),
            Fault::Disturbed => f.write_str("something else spoke on the bus at the same time"),
            Fault::BusHeld => f.write_str("the bus does not get free"),
            Fault::Late => f.write_str("it stopped in the middle of a transfer"),
            Fault::CutShort => f.write_str("a transfer ended before all of it was there"),
            Fault::Stuck => f.write_str("the I2C controller does not switch itself off"),
            Fault::Gone => f.write_str("the I2C controller does not answer any more"),
            Fault::BrokenOff(reasons) => write!(f, "the I2C controller broke a transfer off (reason {reasons:#x})"),
        }
    }
}

/// A controller that is ready for transfers. It is off between them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Controller {
    /// How many commands and how many bytes fit into its queues.
    commands: usize,
    bytes: usize,
    speed: Speed,
    clock: Clock,
}

impl Controller {
    /// Gets a controller ready, whatever the firmware has left it at. `said` is what the
    /// tables have about its clock ([`Clock::said`]).
    pub fn start(registers: &impl Registers, reset: Reset, speed: Speed, said: Option<Clock>) -> Result<Self, Unfit> {
        // One that is still in its reset, or asleep, has nothing to say.
        let was_awake = registers.read(register::TYPE) == DESIGNWARE;
        let before = Clock::read(registers, speed);
        reset.carry_out(registers);
        match registers.read(register::TYPE) {
            DESIGNWARE => {}
            NOBODY => return Err(Unfit::Asleep),
            says => return Err(Unfit::Unknown(says)),
        }
        let by_firmware = || Clock::left_by_firmware(before, Clock::read(registers, speed)).filter(|_| was_awake && reset == Reset::Whole);
        let clock = said.or_else(by_firmware).unwrap_or(Clock::for_the_fastest(speed));

        let parameters = registers.read(register::PARAMETERS);
        // One that does not say it has a zero there, and then no more than one is certain.
        let depth = |shift: u32| (parameters >> shift & 0xFF) as usize + 1;
        let controller = Self { commands: depth(16), bytes: depth(8), speed, clock };
        controller.set_up(registers)?;
        Ok(controller)
    }

    /// Tells a controller everything it has to know, as after it has slept.
    pub fn set_up(&self, registers: &impl Registers) -> Result<(), Unfit> {
        if !switch_off(registers) {
            return Err(Unfit::Stuck);
        }
        let speed = match self.speed {
            Speed::Standard => control::STANDARD,
            Speed::Fast => control::FAST,
        };
        registers.write(register::INTERRUPT_MASK, 0);
        registers.write(register::CONTROL, control::MASTER | speed | control::RESTART | control::NO_DEVICE);
        self.clock.write(registers, self.speed);
        registers.write(register::COMMAND_THRESHOLD, self.commands as u32 / 2);
        registers.write(register::RECEIVE_THRESHOLD, (self.bytes as u32 / 2).saturating_sub(1));
        Ok(())
    }

    pub fn speed(&self) -> Speed {
        self.speed
    }

    /// Has the controller interrupt once, without a word on the bus: a controller that is
    /// switched on and has nothing to do wants commands.
    pub fn ask_for_interrupt(&self, registers: &impl Registers) {
        registers.write(register::ENABLE, enable::ON);
        let_interrupt(registers, event::WANTS_COMMANDS);
    }

    /// Writes to the device at `address`, and then reads as many bytes as there is room for in
    /// `read`. At least one of the two has something in it. Returns when that is over, or
    /// when nothing goes on any more.
    pub fn exchange(
        &self,
        registers: &impl Registers,
        waiter: &mut impl Waiter,
        address: u16,
        write: &[u8],
        read: &mut [u8],
    ) -> Result<(), Fault> {
        let mut result = self.carry_out(registers, waiter, address, write, read, false);
        for _ in 0..HURRIED {
            if result != Err(Fault::CutShort) {
                break;
            }
            result = self.carry_out(registers, waiter, address, write, read, true);
        }
        result
    }

    /// Carries a transfer out once.
    ///
    /// Whether it is late says what has moved, and not the clock alone: on a computer that has a
    /// lot to do, whoever is to give the next commands can be kept from it for longer than all
    /// of it would take, and the device can do nothing for that.
    fn carry_out(
        &self,
        registers: &impl Registers,
        waiter: &mut impl Waiter,
        address: u16,
        write: &[u8],
        read: &mut [u8],
        in_a_hurry: bool,
    ) -> Result<(), Fault> {
        let result = self.begin(registers, address, write, read).and_then(|mut transfer| {
            let begun_ms = waiter.now_ms();
            let (mut moved, mut moved_ms) = (0, begun_ms);
            loop {
                // In this order: what has moved while nobody looked is seen before it is late.
                let now_ms = waiter.now_ms();
                let Progress::Waits(events) = transfer.go_on(registers)? else {
                    return Ok(());
                };
                let is_still = transfer.moved() == moved;
                if !is_still {
                    (moved, moved_ms) = (transfer.moved(), now_ms);
                }
                let still_ms = now_ms.saturating_sub(moved_ms);
                if still_ms > STILL_MS || now_ms.saturating_sub(begun_ms) > MOST_MS {
                    return Err(transfer.too_late(registers));
                }
                // Once the controller has all commands nothing gets lost however long nobody looks.
                let is_urgent = in_a_hurry && !transfer.is_given() && still_ms <= HURRY_MS;
                waiter.wait(if is_urgent { Wait::Hurry } else { Wait::For(events) });
            }
        });
        // A transfer that the controller has broken off is over, and it has let go of the bus.
        stop(registers, !matches!(result, Err(Fault::BusHeld | Fault::Late)));
        result
    }

    /// Begins a transfer. Whatever comes of it, [`stop`] has to follow.
    fn begin<'a>(
        &self,
        registers: &impl Registers,
        address: u16,
        write: &'a [u8],
        read: &'a mut [u8],
    ) -> Result<Transfer<'a>, Fault> {
        if !switch_off(registers) {
            return Err(if registers.read(register::TYPE) == NOBODY { Fault::Gone } else { Fault::Stuck });
        }
        registers.write(register::INTERRUPT_MASK, 0);
        registers.write(register::TARGET, address.into());
        registers.read(register::CLEAR_ALL);
        registers.write(register::ENABLE, enable::ON);
        Ok(Transfer { controller: *self, address, write, read, given: 0, taken: 0 })
    }
}

/// Switches a controller off and forgets what waits in its queues. Returns whether it is off.
fn switch_off(registers: &impl Registers) -> bool {
    registers.write(register::ENABLE, 0);
    goes_away(registers, register::IS_ENABLED, enable::ON)
}

/// Waits a moment for a bit to go away. Returns whether it has.
fn goes_away(registers: &impl Registers, register: usize, bit: u32) -> bool {
    (0..LOOKS).any(|_| registers.read(register) & bit == 0)
}

/// Ends whatever a controller is doing: after a transfer, and in the middle of one that takes
/// too long, so that the bus is free again.
pub fn stop(registers: &impl Registers, is_over: bool) {
    registers.write(register::INTERRUPT_MASK, 0);
    if !is_over {
        registers.write(register::ENABLE, enable::ON | enable::ABORT);
        // If it does not, there is nothing else that could be done but to switch it off.
        let _ = goes_away(registers, register::ENABLE, enable::ABORT);
    }
    registers.write(register::ENABLE, 0);
}

/// Has the controller interrupt when one of these events comes ([`Wait`]).
pub fn let_interrupt(registers: &impl Registers, events: u32) {
    registers.write(register::INTERRUPT_MASK, events);
}

/// For the handler of the interrupt: whether it is that of this controller. Then it
/// interrupts no more until it is let ([`let_interrupt`]).
pub fn has_interrupted(registers: &impl Registers) -> bool {
    let interrupted = !matches!(registers.read(register::INTERRUPTS), 0 | NOBODY);
    if interrupted {
        registers.write(register::INTERRUPT_MASK, 0);
    }
    interrupted
}

/// How somebody waits until a transfer goes on. It does no harm to return too early.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    /// For one of these events ([`let_interrupt`]). Without an interrupt a hundredth of a
    /// second is a good time.
    For(u32),
    /// Somebody was too late before. No other task is to have its turn now, and it is over
    /// within some thousandths of a second.
    Hurry,
}

/// Whoever carries a transfer out.
pub trait Waiter {
    /// The time in milliseconds, from any beginning.
    fn now_ms(&self) -> u64;
    fn wait(&mut self, wait: Wait);
}

/// How far a transfer has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Progress {
    Done,
    /// There is nothing to do before one of these events has come.
    Waits(u32),
}

/// A transfer that is under way.
#[derive(Debug, PartialEq, Eq)]
struct Transfer<'a> {
    controller: Controller,
    address: u16,
    write: &'a [u8],
    read: &'a mut [u8],
    /// How many commands were given, and how many bytes have come.
    given: usize,
    taken: usize,
}

impl Transfer<'_> {
    /// One command for each byte.
    fn commands(&self) -> usize {
        self.write.len() + self.read.len()
    }

    /// The command for one byte.
    fn command(&self, at: usize) -> u32 {
        let what = match self.write.get(at) {
            Some(&byte) => byte.into(),
            None if at == self.write.len() && at > 0 => command::READ | command::RESTART,
            None => command::READ,
        };
        if at + 1 == self.commands() { what | command::STOP } else { what }
    }

    /// How many bytes were asked for and have not come.
    fn under_way(&self) -> usize {
        self.given.saturating_sub(self.write.len()) - self.taken
    }

    fn take(&mut self, registers: &impl Registers) {
        let waiting = registers.read(register::BYTES_WAITING) as usize;
        for _ in 0..waiting.min(self.under_way()) {
            self.read[self.taken] = registers.read(register::DATA_COMMAND) as u8;
            self.taken += 1;
        }
    }

    fn give(&mut self, registers: &impl Registers) {
        let waiting = registers.read(register::COMMANDS_WAITING) as usize;
        for _ in waiting..self.controller.commands {
            // Not more than there is room for when it comes.
            if self.is_given() || self.under_way() == self.controller.bytes {
                break;
            }
            registers.write(register::DATA_COMMAND, self.command(self.given));
            self.given += 1;
        }
    }

    /// Whether the controller has all commands.
    fn is_given(&self) -> bool {
        self.given == self.commands()
    }

    /// It grows whenever something has gone over the bus.
    fn moved(&self) -> usize {
        self.given + self.taken
    }

    /// Does what can be done now.
    fn go_on(&mut self, registers: &impl Registers) -> Result<Progress, Fault> {
        let raised = registers.read(register::RAW_INTERRUPTS);
        if raised == NOBODY {
            return Err(Fault::Gone);
        }
        if raised & event::ABORT != 0 {
            let reasons = registers.read(register::ABORT_SOURCE);
            registers.read(register::CLEAR_ABORT);
            return Err(Fault::of_abort(reasons, self.address));
        }
        self.take(registers);
        if raised & event::STOP != 0 {
            for _ in 0..LATE_LOOKS {
                if self.taken == self.read.len() {
                    break;
                }
                self.take(registers);
            }
            let is_whole = self.is_given() && self.taken == self.read.len();
            return if is_whole { Ok(Progress::Done) } else { Err(Fault::CutShort) };
        }
        self.give(registers);
        let mut events = event::ABORT | event::STOP;
        if self.under_way() > 0 {
            events |= event::RECEIVED;
        }
        // If it is the bytes there is no room for, room for commands is no news.
        if !self.is_given() && self.under_way() < self.controller.bytes {
            events |= event::WANTS_COMMANDS;
        }
        Ok(Progress::Waits(events))
    }

    /// What has gone wrong with a transfer that is not over in time.
    fn too_late(&self, registers: &impl Registers) -> Fault {
        let waiting = registers.read(register::COMMANDS_WAITING);
        if waiting == NOBODY {
            Fault::Gone
        } else if self.taken == 0 && waiting as usize + 1 >= self.given {
            // The first may have left the queue and wait for the bus.
            Fault::BusHeld
        } else {
            Fault::Late
        }
    }
}

#[cfg(test)]
mod tests;
