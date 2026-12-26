//! The way to a storage device: SCSI commands by the bulk-only transport.
//!
//! Every command is three transfers: the command itself goes out on the
//! bulk OUT endpoint, its data follows in one direction or the other, and
//! the device ends it with a status on the bulk IN endpoint. The driver
//! does what DuffOS needs to read and write sectors, and no more:
//!
//! * One command at a time, waited for, whichever unit it is for: the device has one pair of
//!   endpoints, and whoever wants to use it has the lock of its [`Line`].
//! * Data passes through a buffer of the driver, as in the AHCI driver. It has
//!   1 MiB for a disk that is connected at the speed of USB 3, and 64 KiB for
//!   others, and no command moves more. Some older sticks and adapters do not
//!   take longer ones, and other systems do the same.
//!
//! When something goes wrong, the driver follows the recovery the
//! transport prescribes as far as that can be done without knowing the
//! device: an endpoint that refuses a transfer is released again, and
//! after anything else the device is told to forget the command it was
//! working on. A command the device says has failed is followed by the
//! question why, and what it says then about its medium is noted for everybody
//! ([`Unit::hear`]).

use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::block::BlockError;
use duffos_kcore::medium::Unit;
use duffos_kcore::scsi::{
    self, CAPACITY_10_BYTES, CAPACITY_16_BYTES, CBW_BYTES, CSW_BYTES, Capacity, Command, CommandStatus, MODE_BYTES,
    SENSE_BYTES, Sense, StatusError,
};
use duffos_kcore::usb::Speed;

use crate::drivers::usb::xhci::{self, DeviceId, UsbError};
use crate::mm::dma::DmaBuffer;
use crate::task::TaskId;

/// Size of the buffer the data of commands passes through, and that of a fast
/// disk: whole numbers of sectors, whichever size those of the disk have. At a
/// multiple of the first it can be of any length ([`xhci::transfer`]).
const DATA_BYTES: usize = 64 * 1024;
const FAST_DATA_BYTES: usize = 1024 * 1024;
/// Where in their buffer the command wrapper and the status wrapper lie, and what the
/// device says about a command that failed. That does not go where data goes: a write
/// may be sent again after it.
const COMMAND_OFFSET: usize = 0;
const STATUS_OFFSET: usize = 64;
const SENSE_OFFSET: usize = 128;
const WRAPPER_BYTES: usize = 4096;

/// Time a device gets to take a command.
const COMMAND_TIMEOUT_MS: u64 = 5_000;
pub const IO_TIMEOUT_MS: u64 = 10_000;
/// Flushing a cache or stopping a spindle may take a disk a long time.
pub const FLUSH_TIMEOUT_MS: u64 = 30_000;
/// Sense key of a command the device does not know.
const SENSE_ILLEGAL_REQUEST: u8 = 0x5;

/// A bulk endpoint, as the controller driver names it.
#[derive(Debug, Clone, Copy)]
pub struct Pipe {
    pub index: u8,
}

/// A mass-storage interface of a device.
#[derive(Debug, Clone, Copy)]
pub struct Interface {
    pub number: u8,
    pub bulk_in: Pipe,
    pub bulk_out: Pipe,
}

/// Why a command did not do what it was meant to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// A transfer of the command failed.
    Usb(UsbError),
    /// What the device sent as the status of the command is none.
    Status(StatusError),
    /// The device and the driver disagree about where in the command they
    /// are.
    Phase,
    /// The device sent less data than the command asks for.
    Short,
    /// The device says the command failed. Why is not known yet.
    Check,
    /// The device says the command failed, and why.
    Sense(Sense),
    /// The device says the command failed and does not say why.
    NoSense,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::Usb(error) => write!(f, "{error}"),
            Failure::Status(error) => write!(f, "{error}"),
            Failure::Phase => f.write_str("device lost track of the command (phase error)"),
            Failure::Short => f.write_str("device sent less data than the command asks for"),
            Failure::Check | Failure::NoSense => f.write_str("device reports a failed command without a reason"),
            Failure::Sense(sense) => write!(f, "device reports {sense}"),
        }
    }
}

impl Failure {
    pub fn block_error(&self) -> BlockError {
        match self {
            Failure::Usb(UsbError::Removed) => BlockError::Removed,
            Failure::Usb(UsbError::Timeout) => BlockError::Timeout,
            Failure::Sense(sense) if sense.is_write_protected() => BlockError::WriteProtected,
            _ => BlockError::DeviceError,
        }
    }

    /// Whether the device says it does not know the command.
    pub fn is_unknown_command(&self) -> bool {
        matches!(self, Failure::Sense(sense) if sense.key == SENSE_ILLEGAL_REQUEST)
    }
}

/// The way to a storage device, for one command at a time.
pub struct Line {
    id: DeviceId,
    interface: Interface,
    /// Number of the last command, which its status has to repeat.
    tag: u32,
    /// Holds the command wrapper, the status wrapper and the reason of a failure.
    wrappers: DmaBuffer,
    /// What the commands move, for whoever has the line.
    pub data: DmaBuffer,
    /// Set when a transfer failed and the controller was not made to give it
    /// up: it may still write to the buffers.
    stuck: bool,
    /// The logical units of the device, by their numbers.
    pub units: Vec<Unit>,
    /// The task that looks after their media, to be woken when one is not there any more.
    pub watcher: Option<TaskId>,
}

impl Drop for Line {
    fn drop(&mut self) {
        if self.stuck {
            xhci::leave_memory(self.id, [self.wrappers.take(), self.data.take()]);
        }
    }
}

impl Line {
    /// The way to the device `id`. `None` if there is no memory for its buffers.
    pub fn new(id: DeviceId, interface: Interface, speed: Speed) -> Option<Self> {
        let fast = (speed == Speed::Super).then(|| DmaBuffer::aligned(FAST_DATA_BYTES, DATA_BYTES)).flatten();
        Some(Self {
            id,
            interface,
            tag: 0,
            wrappers: DmaBuffer::new(WRAPPER_BYTES)?,
            data: fast.or_else(|| DmaBuffer::aligned(DATA_BYTES, DATA_BYTES))?,
            stuck: false,
            units: vec![Unit::new()],
            watcher: None,
        })
    }

    /// Asks the device how many units it has.
    pub fn count_units(&mut self) {
        // A device with a single unit may refuse the question; that is an answer.
        let mut highest = [0u8; 1];
        if let Ok(1) = xhci::control(self.id, scsi::get_max_lun(self.interface.number), &[], &mut highest) {
            self.units.resize((highest[0] & 0x0F) as usize + 1, Unit::new());
        }
    }

    fn bulk(&mut self, pipe: Pipe, buffer: u64, length: usize, timeout_ms: u64) -> Result<usize, UsbError> {
        let result = xhci::transfer(self.id, pipe.index, buffer, length, timeout_ms);
        // Not after the other errors: they come once the endpoint has stopped.
        self.stuck |= matches!(result, Err(UsbError::Endpoint | UsbError::Removed | UsbError::Controller));
        result
    }

    /// A bulk transfer on an endpoint that may still be halted from an
    /// earlier failure: if the device refuses it, the transfer is tried
    /// once more. The controller driver has ended the halt by then.
    fn bulk_retried(&mut self, pipe: Pipe, buffer: u64, length: usize, timeout_ms: u64) -> Result<usize, UsbError> {
        match self.bulk(pipe, buffer, length, timeout_ms) {
            Err(UsbError::Stall) => self.bulk(pipe, buffer, length, timeout_ms),
            result => result,
        }
    }

    /// Tells the device to forget the command it is working on, after the
    /// two sides lost track of each other. Endpoints the device halts
    /// because of it are released when a transfer finds them so.
    fn reset(&mut self) {
        // If this fails too, the next command fails and says so.
        let _ = xhci::control(self.id, scsi::bulk_only_reset(self.interface.number), &[], &mut []);
    }

    /// Carries out one command and returns the number of bytes of data
    /// that were moved. Data comes from or goes to the physical address `data`.
    fn execute(&mut self, unit: usize, command: &Command, data: u64, timeout_ms: u64) -> Result<usize, Failure> {
        self.tag = self.tag.wrapping_add(1);
        let tag = self.tag;
        self.wrappers.write(COMMAND_OFFSET, &command.wrapper(tag, unit as u8));
        let wrappers = self.wrappers.phys();
        let (to_host, to_device) = (self.interface.bulk_in, self.interface.bulk_out);

        match self.bulk_retried(to_device, wrappers + COMMAND_OFFSET as u64, CBW_BYTES, COMMAND_TIMEOUT_MS) {
            Ok(CBW_BYTES) => {}
            Ok(_) => {
                self.reset();
                return Err(Failure::Phase);
            }
            Err(error) => {
                self.reset();
                return Err(Failure::Usb(error));
            }
        }

        let mut moved = 0;
        if command.data_bytes > 0 {
            let pipe = if command.to_host { to_host } else { to_device };
            match self.bulk(pipe, data, command.data_bytes as usize, timeout_ms) {
                Ok(bytes) => moved = bytes,
                // The device ends the data early; its status says why.
                Err(UsbError::Stall) => {}
                Err(error) => {
                    self.reset();
                    return Err(Failure::Usb(error));
                }
            }
        }

        let status = wrappers + STATUS_OFFSET as u64;
        let bytes = match self.bulk_retried(to_host, status, CSW_BYTES, timeout_ms) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.reset();
                return Err(Failure::Usb(error));
            }
        };
        let mut raw = [0u8; CSW_BYTES];
        self.wrappers.read(STATUS_OFFSET, &mut raw);
        match scsi::parse_status(&raw[..bytes.min(CSW_BYTES)], tag) {
            Ok(status) => match status.status {
                CommandStatus::Passed => Ok(moved),
                CommandStatus::Failed => Err(Failure::Check),
                CommandStatus::PhaseError => {
                    self.reset();
                    Err(Failure::Phase)
                }
            },
            Err(error) => {
                self.reset();
                Err(Failure::Status(error))
            }
        }
    }

    /// Carries out a command for a unit. If the device says it failed, the device is
    /// asked why; if the reason is that something about the device changed
    /// (it was reset, for one), the command is sent once more, but never if there may be
    /// another medium in the unit now. Data comes from or goes to the data buffer.
    pub fn command(&mut self, unit: usize, command: &Command, timeout_ms: u64) -> Result<usize, Failure> {
        let (data, reason) = (self.data.phys(), self.wrappers.phys() + SENSE_OFFSET as u64);
        let mut retried = false;
        loop {
            match self.execute(unit, command, data, timeout_ms) {
                Err(Failure::Check) => {}
                result => return result,
            }
            let sense = self.execute(unit, &Command::request_sense(), reason, IO_TIMEOUT_MS).ok().and_then(|bytes| {
                let mut raw = [0u8; SENSE_BYTES];
                self.wrappers.read(SENSE_OFFSET, &mut raw);
                scsi::parse_sense(&raw[..bytes.min(SENSE_BYTES)])
            });
            let Some(sense) = sense else {
                return Err(Failure::NoSense);
            };
            if !self.units[unit].hear(&sense) || retried {
                return Err(Failure::Sense(sense));
            }
            retried = true;
        }
    }

    /// Asks a unit whether it is ready. The answer is noted, whoever wants to know.
    pub fn ask_whether_ready(&mut self, unit: usize) -> Result<(), Failure> {
        self.command(unit, &Command::test_unit_ready(), IO_TIMEOUT_MS)?;
        self.units[unit].is_ready();
        Ok(())
    }

    /// Asks a unit how large its medium is.
    pub fn capacity(&mut self, unit: usize) -> Result<Capacity, Failure> {
        let bytes = self.command(unit, &Command::read_capacity_10(), IO_TIMEOUT_MS)?;
        if bytes < CAPACITY_10_BYTES {
            return Err(Failure::Short);
        }
        let mut short = [0u8; CAPACITY_10_BYTES];
        self.data.read(0, &mut short);
        if let Some(capacity) = scsi::parse_capacity_10(&short) {
            return Ok(capacity);
        }
        // More than 2 TiB: the answer has to be asked for in the long form.
        let bytes = self.command(unit, &Command::read_capacity_16(), IO_TIMEOUT_MS)?;
        let mut long = [0u8; CAPACITY_16_BYTES];
        self.data.read(0, &mut long);
        scsi::parse_capacity_16(&long[..bytes.min(CAPACITY_16_BYTES)]).ok_or(Failure::Short)
    }

    /// Asks a unit whether its medium is write-protected. Not every device knows the question, and
    /// then it is not, as far as anybody can tell before something is written to it.
    pub fn is_write_protected(&mut self, unit: usize) -> bool {
        let bytes = self.command(unit, &Command::mode_sense(), IO_TIMEOUT_MS).unwrap_or(0);
        let mut raw = [0u8; MODE_BYTES];
        self.data.read(0, &mut raw);
        scsi::parse_write_protection(&raw[..bytes.min(MODE_BYTES)]).unwrap_or(false)
    }
}
