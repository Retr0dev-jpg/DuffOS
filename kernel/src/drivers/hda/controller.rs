//! The controller: its registers, and speaking to the codecs behind it.
//!
//! Commands go into a ring in memory, and the answers come back in another one. There
//! is one command at a time: the next is sent when the last was answered. What a codec
//! says by itself, that something was plugged in, comes in between and is kept.
//!
//! A register that cannot be right is all ones when the controller is gone. It answers
//! nothing any more then, and nobody waits for it ([`Controller::is_gone`]).

use alloc::boxed::Box;
use alloc::string::ToString;
use alloc::vec::Vec;
use core::fmt;
use core::sync::atomic::{AtomicBool, Ordering};

use duffos_audio::codec::Ask;
use duffos_audio::hda::{self, Answer, reg};
use duffos_kcore::pci::{Bar, COMMAND_BUS_MASTER, COMMAND_INTERRUPT_DISABLE, COMMAND_MEMORY};

use crate::arch::cpu;
use crate::audio::{self, Fault};
use crate::drivers::{pci, waiting};
use crate::irq::{self, Irq, Kinds, Mode};
use crate::mm::dma::DmaBuffer;
use crate::mm::mmio::MmioRegion;
use crate::mm::paging::MapError;
use crate::sync::Signal;
use crate::time::{self, Deadline};

/// What the controller is called in the log.
pub const WHAT: &str = "sound controller";

/// How long the controller may take to go into its reset and to come out of it.
const RESET_MS: u64 = 100;
/// How long the codecs have to report after it, in microseconds: 25 turns of the wire are
/// asked for, which are 521.
const REPORT_US: u64 = 1_000;
/// How long to wait for the first of them if none has by then.
const LATE_REPORT_MS: u64 = 50;
/// How long a codec may take to answer. It has the time of one turn of the wire, 21
/// microseconds.
const ANSWER_MS: u64 = 20;
/// How long the answer is waited for before other tasks have their turn.
const PATIENCE_US: u64 = 100;
/// How often a command is sent that is not answered. All of them can be sent twice without
/// doing anything twice.
const TRIES: usize = 3;
/// How much a codec can say by itself before anybody listens.
const MOST_REPORTS: usize = 64;

/// The rings lie in one page: commands of four bytes, and answers of eight at the
/// address that is a multiple of what the longest ring needs.
const ANSWERS_AT: usize = 2048;
const ANSWER_BYTES: usize = 8;
/// What stands where no answer has been written yet. None looks like that: most of its
/// bits are always zero.
const NO_ANSWER: [u8; ANSWER_BYTES] = [0xFF; ANSWER_BYTES];

/// Why there is no sound from a controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HdaError {
    /// It sleeps and could not be woken.
    Asleep(pci::Asleep),
    NoRegisters,
    /// It has fewer than its streams need.
    TooFewRegisters(u64),
    Map(MapError),
    NoMemory,
    /// It does not answer at its registers any more.
    Gone,
    /// It does not go into its reset, or does not come out of it.
    NoReset,
    NoRings,
    /// It has no stream that could play.
    NoOutput,
    /// The stream does not take what it is told.
    StreamStuck,
    /// What it says about how far it is cannot be true.
    Place(duffos_audio::lap::Fault),
}

impl fmt::Display for HdaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Asleep(error) => error.fmt(f),
            Self::NoRegisters => f.write_str("the firmware has given it no memory for its registers"),
            Self::TooFewRegisters(bytes) => write!(f, "its registers take {bytes} bytes, which are too few for its streams"),
            Self::Map(error) => write!(f, "its registers cannot be reached ({error})"),
            Self::NoMemory => f.write_str("there is no memory for it"),
            Self::Gone => f.write_str("it does not answer any more"),
            Self::NoReset => write!(f, "it was not ready {RESET_MS} ms after its reset"),
            Self::NoRings => f.write_str("it has no ring for commands"),
            Self::NoOutput => f.write_str("it has no stream that plays"),
            Self::StreamStuck => f.write_str("its stream does not take what it is told"),
            Self::Place(fault) => write!(f, "{fault}"),
        }
    }
}

impl From<HdaError> for Fault {
    fn from(error: HdaError) -> Self {
        Self { words: error.to_string(), is_final: error == HdaError::Gone, has_no_room: false }
    }
}

/// What the interrupt handler needs of the controller.
struct Interrupting {
    registers: MmioRegion,
    /// Somebody waits for an answer. If not, a codec has said something by itself.
    is_asking: AtomicBool,
    /// Whoever looks for answers has found some, and may have been faster than the
    /// interrupt that came with them.
    has_taken: AtomicBool,
    answered: Signal,
}

/// A ring in memory.
struct Ring {
    /// How many entries it has.
    len: u16,
    /// The last one that was written or read.
    at: u16,
}

impl Ring {
    /// The one after it.
    fn next(&self) -> u16 {
        (self.at + 1) % self.len
    }
}

/// What a codec has said by itself: which one, and the number that its node was given.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Report {
    pub codec: u8,
    pub number: u8,
}

pub struct Controller {
    device: pci::Device,
    pub registers: MmioRegion,
    pub has: hda::Controller,
    commands: Ring,
    answers: Ring,
    rings: DmaBuffer,
    irq: Option<Irq>,
    /// Lives as long as the interrupt does.
    interrupting: Box<Interrupting>,
    reports: Vec<Report>,
    /// The codecs that have not answered a command, a bit for each. They are not spoken to
    /// any more: every command would take that long.
    silent: u16,
    is_gone: bool,
}

/// Called for an interrupt of the controller.
fn on_interrupt(context: usize) -> bool {
    // SAFETY: the context is the address of a structure that lives in a box until the
    // interrupt has been given back, and that is only read.
    let this = unsafe { &*(context as *const Interrupting) };
    let status = this.registers.read32(reg::INTSTS);
    // All ones say that the controller is gone. Then it was somebody else on its line.
    if status == u32::MAX {
        return false;
    }
    if status & reg::INT_CONTROLLER == 0 {
        // It was this one all the same if somebody has taken the answer already. A line
        // that too often nobody says was his is given up, with all that are on it.
        return this.has_taken.swap(false, Ordering::SeqCst);
    }
    this.registers.write(reg::RIRBSTS, reg::RIRBSTS_ANSWERS | reg::RIRBSTS_OVERRUN);
    this.answered.raise();
    if !this.is_asking.load(Ordering::SeqCst) {
        audio::look_again();
    }
    true
}

impl Controller {
    /// Finds the registers of a controller, resets it, and has it ready to speak to its
    /// codecs.
    pub fn new(device: &pci::Device) -> Result<Self, HdaError> {
        device.rouse(WHAT).map_err(HdaError::Asleep)?;
        let Some(Bar::Memory { address, size, .. }) = device.bar(0) else {
            return Err(HdaError::NoRegisters);
        };
        let least = hda::Controller::registers_of(0);
        if size < least as u64 {
            return Err(HdaError::TooFewRegisters(size));
        }
        // It must answer at its registers. It moves nothing by itself as long as it may still
        // be at what the firmware wanted of it, and does not pull its line before somebody
        // listens there.
        device.update_command(COMMAND_MEMORY | COMMAND_INTERRUPT_DISABLE, COMMAND_BUS_MASTER);
        see_what_is_written(device);
        // SAFETY: BAR 0 of a controller for Intel HD Audio locates its registers, and this
        // driver is the only code that touches them.
        let registers = unsafe { MmioRegion::map(address, least) }.map_err(HdaError::Map)?;
        let gcap: u16 = registers.read(reg::GCAP);
        if registers.read32(reg::GCTL) == u32::MAX {
            return Err(HdaError::Gone);
        }
        let has = hda::Controller::new(gcap);
        let end = hda::Controller::registers_of(has.streams());
        if size < end as u64 {
            return Err(HdaError::TooFewRegisters(size));
        }
        // SAFETY: as above.
        let registers = unsafe { MmioRegion::map(address, end) }.map_err(HdaError::Map)?;
        let mut controller = Self {
            device: *device,
            registers: registers.clone(),
            has,
            commands: Ring { len: 0, at: 0 },
            answers: Ring { len: 0, at: 0 },
            rings: DmaBuffer::new(2 * ANSWERS_AT).ok_or(HdaError::NoMemory)?,
            irq: None,
            interrupting: Box::new(Interrupting {
                registers,
                is_asking: AtomicBool::new(false),
                has_taken: AtomicBool::new(false),
                answered: Signal::new(),
            }),
            reports: Vec::new(),
            silent: 0,
            is_gone: false,
        };
        controller.reset()?;
        device.update_command(COMMAND_BUS_MASTER, 0);
        controller.start_rings()?;
        Ok(controller)
    }

    /// Whether the registers do not answer any more.
    pub fn is_gone(&mut self) -> bool {
        self.is_gone = self.is_gone || self.registers.read32(reg::GCTL) == u32::MAX;
        self.is_gone
    }

    /// Whether a codec has not answered a command, and is not spoken to any more.
    pub fn is_silent(&self, codec: u8) -> bool {
        self.is_gone || self.silent >> (codec & 0xF) & 1 != 0
    }

    /// Everything as after power came. The codecs report meanwhile.
    fn reset(&mut self) -> Result<(), HdaError> {
        let registers = &self.registers;
        // Nothing moves any more, nothing interrupts, nothing wakes the computer.
        registers.write32(reg::INTCTL, 0);
        registers.write::<u16>(reg::WAKEEN, 0);
        // Which codecs have reported is remembered through a reset, and it is waited for the
        // first one of them.
        registers.write(reg::STATESTS, reg::STATESTS_ALL);
        registers.write32(reg::GCTL, 0);
        let is = |wanted: u32| {
            let deadline = Deadline::after_ms(RESET_MS);
            loop {
                match registers.read32(reg::GCTL) {
                    u32::MAX => return Err(HdaError::Gone),
                    control if control & reg::GCTL_RUN == wanted => return Ok(()),
                    _ if deadline.expired() => return Err(HdaError::NoReset),
                    _ => cpu::pause(),
                }
            }
        };
        is(0)?;
        // The wire has to rest for a moment.
        time::delay_us(REPORT_US);
        registers.write32(reg::GCTL, reg::GCTL_RUN);
        is(reg::GCTL_RUN)?;
        time::delay_us(REPORT_US);
        let deadline = Deadline::after_ms(LATE_REPORT_MS);
        while registers.read::<u16>(reg::STATESTS) == 0 && !deadline.expired() {
            cpu::pause();
        }
        time::delay_us(REPORT_US);
        Ok(())
    }

    /// The addresses of the codecs that have reported since the reset.
    pub fn codecs(&self) -> impl Iterator<Item = u8> + use<> {
        let reported: u16 = self.registers.read(reg::STATESTS);
        (0..15).filter(move |codec| reported != u16::MAX && reported >> codec & 1 != 0)
    }

    fn start_rings(&mut self) -> Result<(), HdaError> {
        let registers = &self.registers;
        let ring = |register: usize| {
            let (len, code) = hda::ring(registers.read(register)).ok_or(HdaError::NoRings)?;
            registers.write::<u8>(register, code);
            Ok(Ring { len, at: 0 })
        };
        self.commands = ring(reg::CORBSIZE)?;
        self.answers = ring(reg::RIRBSIZE)?;

        for answer in 0..usize::from(self.answers.len) {
            self.rings.write(ANSWERS_AT + answer * ANSWER_BYTES, &NO_ANSWER);
        }
        let (commands, answers) = (self.rings.phys(), self.rings.phys() + ANSWERS_AT as u64);
        registers.write32(reg::CORBLBASE, commands as u32);
        registers.write32(reg::CORBUBASE, (commands >> 32) as u32);
        registers.write32(reg::RIRBLBASE, answers as u32);
        registers.write32(reg::RIRBUBASE, (answers >> 32) as u32);

        // Both begin at their beginning. Some controllers want to see the bit for that go
        // back and say when it is there; in others it goes by itself, and has done so
        // before anybody could look.
        registers.write::<u16>(reg::CORBWP, 0);
        registers.write::<u16>(reg::CORBRP, reg::CORBRP_RESET);
        for (value, wanted) in [(None, reg::CORBRP_RESET), (Some(0), 0)] {
            if let Some(value) = value {
                registers.write::<u16>(reg::CORBRP, value);
            }
            let deadline = Deadline::after_us(REPORT_US);
            while registers.read::<u16>(reg::CORBRP) & reg::CORBRP_RESET != wanted && !deadline.expired() {
                cpu::pause();
            }
        }
        registers.write::<u16>(reg::RIRBWP, reg::RIRBWP_RESET);
        // An interrupt after each answer: there is only one at a time.
        registers.write::<u16>(reg::RINTCNT, 1);
        // Nobody wants to have written down how far the streams are.
        registers.write32(reg::DPLBASE, 0);
        registers.write32(reg::DPUBASE, 0);

        registers.write::<u8>(reg::CORBCTL, reg::CORB_RUN);
        registers.write::<u8>(reg::RIRBCTL, reg::RIRB_RUN | reg::RIRB_INTERRUPT);
        registers.write32(reg::GCTL, registers.read32(reg::GCTL) | reg::GCTL_UNSOLICITED);
        Ok(())
    }

    /// Has the controller interrupt, and tries whether that arrives by asking `codec`
    /// something.
    pub fn attach(&mut self, codec: u8) {
        let context = core::ptr::from_ref(&*self.interrupting) as usize;
        let kinds = Kinds { msi_x: false, msi: true };
        let Some(irq) = waiting::attach(WHAT, &self.device, kinds, on_interrupt, context) else {
            return;
        };
        self.registers.write32(reg::INTCTL, reg::INT_ALL | reg::INT_CONTROLLER);
        // Its answer is known already. The interrupt that comes with it is what counts.
        self.interrupting.is_asking.store(true, Ordering::SeqCst);
        self.send(codec, 0, hda::verb::parameter(hda::verb::VENDOR));
        self.irq = waiting::has_arrived(WHAT, &self.device, irq, &self.interrupting.answered);
        self.interrupting.is_asking.store(false, Ordering::SeqCst);
        if self.irq.is_none() {
            self.registers.write32(reg::INTCTL, 0);
        }
        self.take_answers(codec);
    }

    /// How the controller says that a codec has something to say.
    pub fn mode(&self) -> Mode {
        self.irq.as_ref().map_or(Mode::Polled, Irq::mode)
    }

    fn send(&mut self, codec: u8, node: u8, verb: u32) {
        self.commands.at = self.commands.next();
        let at = usize::from(self.commands.at) * size_of::<u32>();
        self.rings.write_word(at, hda::command(codec, node, verb));
        self.registers.write(reg::CORBWP, self.commands.at);
    }

    /// Where the controller has written the last answer. `None` if it says something that
    /// cannot be.
    fn last_answer(&mut self) -> Option<u16> {
        let last: u16 = self.registers.read(reg::RIRBWP);
        self.is_gone |= last == u16::MAX;
        Some(last & 0xFF).filter(|&last| last < self.answers.len && !self.is_gone)
    }

    /// Reads what has come, and returns the answer of `codec` if it is among that.
    fn take_answers(&mut self, codec: u8) -> Option<u32> {
        // First this and then the look: whatever comes behind the look interrupts.
        self.registers.write(reg::RIRBSTS, reg::RIRBSTS_ANSWERS | reg::RIRBSTS_OVERRUN);
        let last = self.last_answer().filter(|&last| last != self.answers.at)?;
        let mut answer = None;
        while self.answers.at != last {
            let next = self.answers.next();
            let at = ANSWERS_AT + usize::from(next) * ANSWER_BYTES;
            let mut words = NO_ANSWER;
            self.rings.read(at, &mut words);
            // The controller has counted it, but it has not arrived. It may be on its way.
            if words == NO_ANSWER {
                break;
            }
            self.rings.write(at, &NO_ANSWER);
            self.answers.at = next;
            self.interrupting.has_taken.store(true, Ordering::SeqCst);
            let word = |at: usize| u32::from_le_bytes([words[at], words[at + 1], words[at + 2], words[at + 3]]);
            match Answer::new(word(0), word(4)) {
                Answer { codec, reported_by: Some(number), .. } => {
                    let report = Report { codec, number };
                    if self.reports.len() < MOST_REPORTS && !self.reports.contains(&report) {
                        self.reports.push(report);
                    }
                }
                Answer { codec: from, value, .. } if from == codec => answer = Some(value),
                // From one that has answered too late.
                _ => {}
            }
        }
        answer
    }

    /// Whether there is something for [`reports`](Self::reports) already.
    pub fn has_reports(&self) -> bool {
        !self.reports.is_empty()
    }

    /// What the codecs have said by themselves since the last look.
    pub fn reports(&mut self) -> Vec<Report> {
        self.take_answers(u8::MAX);
        core::mem::take(&mut self.reports)
    }

    /// Sends a command to a codec and waits for the answer. `None` if there is none, now
    /// or before.
    pub fn ask(&mut self, codec: u8, node: u8, verb: u32) -> Option<u32> {
        if self.is_silent(codec) {
            return None;
        }
        self.interrupting.is_asking.store(true, Ordering::SeqCst);
        let answer = (0..TRIES).find_map(|_| {
            // Whatever comes from here on is about this command. What has been counted before
            // and is not there will never be.
            self.take_answers(codec);
            self.answers.at = self.last_answer().unwrap_or(self.answers.at);
            self.send(codec, node, verb);
            self.wait_for_answer(codec)
        });
        self.interrupting.is_asking.store(false, Ordering::SeqCst);
        // What a codec has said by itself meanwhile has woken nobody. It is found here, or
        // else its interrupt comes after this.
        self.take_answers(codec);
        if answer.is_none() {
            self.silent |= 1 << (codec & 0xF);
        }
        answer
    }

    fn wait_for_answer(&mut self, codec: u8) -> Option<u32> {
        let (soon, at_last) = (Deadline::after_us(PATIENCE_US), Deadline::after_ms(ANSWER_MS));
        loop {
            // Asked before the look, so that an answer in the last moment counts.
            let is_over = at_last.expired();
            let answer = self.take_answers(codec);
            if answer.is_some() || is_over || self.is_gone {
                return answer;
            }
            if soon.expired() {
                waiting::rest(&self.interrupting.answered, self.irq.is_some());
            } else {
                cpu::pause();
            }
        }
    }

    pub fn location(&self) -> pci::Location {
        self.device.location
    }

    /// Holds the controller and its codecs in their reset, and gives the interrupt back.
    /// Returns whether nothing moves on the bus any more: only then may its memory be used
    /// for something else.
    pub fn switch_off(&mut self) -> bool {
        self.registers.write32(reg::INTCTL, 0);
        self.registers.write32(reg::GCTL, 0);
        if let Some(irq) = self.irq.take() {
            irq::detach(irq);
        }
        let command = self.device.update_command(0, COMMAND_BUS_MASTER);
        // One that is gone says so with ones only, and moves nothing.
        let is_quiet = command == u16::MAX || command & COMMAND_BUS_MASTER == 0;
        if !is_quiet {
            self.rings.abandon();
        }
        is_quiet
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        self.switch_off();
    }
}

/// Has the controller find in memory what the processors have written, also as long as
/// it is only in a cache. Firmware and other systems may have told it that it need not,
/// which is faster for whoever empties the caches himself.
fn see_what_is_written(device: &pci::Device) {
    const INTEL: u16 = 0x8086;
    const ATI: u16 = 0x1002;
    const AMD: u16 = 0x1022;
    device.keep_transfers_seen();
    match (device.vendor_id, device.device_id) {
        (INTEL, _) => {
            // The register for the class of the transfers. Only class 0 is always seen.
            // SAFETY: the lower three bits of this register, which all of Intel's have, are
            // the class; the other bits of the word stay as they are.
            unsafe { device.change_own_register(0x44, 0, 0b111) };
        }
        // The southbridges of ATI, and the first of AMD after it. Not the graphics cards of
        // the same maker, whose controllers have something else there.
        (ATI, 0x437B | 0x4383) | (AMD, 0x780D) => {
            // Bit 1 of the byte 0x42 has transfers seen, of the three that say so.
            // SAFETY: as above.
            unsafe { device.change_own_register(0x40, 0b010 << 16, 0b101 << 16) };
        }
        _ => {}
    }
}

/// Speaks to one codec, for what is found out about it. Not for longer than a while: one
/// that answers everything, but slowly, would keep the system from starting.
pub struct Codec<'a> {
    pub controller: &'a mut Controller,
    pub address: u8,
    pub until: Deadline,
}

impl Ask for Codec<'_> {
    fn ask(&mut self, node: u8, verb: u32) -> Option<u32> {
        if self.until.expired() {
            return None;
        }
        self.controller.ask(self.address, node, verb)
    }
}
