//! A logical unit of a storage device with the medium that is in it: a disk of the system.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use core::fmt;

use duffos_fs::block::{BlockDevice, BlockError, Sectors};
use duffos_fs::disk::{About, Disk};
use duffos_kcore::label::Label;
use duffos_kcore::scsi::{self, Command, DEVICE_TYPE_DISK, INQUIRY_BYTES, sense_key};

use crate::drivers::disk::OddSectors;
use crate::drivers::usb::class::StartError;
use crate::drivers::usb::topology::Place;
use crate::drivers::usb::xhci::UsbError;
use crate::klog::log_info;
use crate::sync::Mutex;
use crate::task;
use crate::time::Deadline;

use super::line::{FLUSH_TIMEOUT_MS, Failure, IO_TIMEOUT_MS, Line};

/// Time a device gets to become ready after it was plugged in.
const READY_TIMEOUT_MS: u64 = 10_000;
const READY_POLL_MS: u64 = 100;
/// How many failed commands of one disk are explained in the log.
const LOGGED_FAILURES: u32 = 4;
/// Device type of a disk that takes a reduced set of commands.
const DEVICE_TYPE_SIMPLE_DISK: u8 = 0x0E;

/// Why a storage device cannot be used as a disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageError {
    OutOfMemory,
    /// The device did not say what it is.
    Inquiry(Failure),
    /// No device is behind the logical unit.
    NoUnit,
    /// The device is not a disk; the text says what it is.
    NotADisk(&'static str),
    /// The device did not become ready.
    NotReady(Failure),
    /// The device did not say how large it is.
    Capacity(Failure),
    NoCapacity,
    Sectors(OddSectors),
}

impl From<StorageError> for StartError {
    fn from(error: StorageError) -> Self {
        let reason = format!("{error}");
        match error {
            // The device works, it only is not what DuffOS can use.
            StorageError::NotADisk(_) | StorageError::Sectors(_) => StartError::NotUsed(reason),
            _ => StartError::Failed(reason),
        }
    }
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StorageError::OutOfMemory => f.write_str("no memory below 4 GiB for its buffers"),
            StorageError::Inquiry(failure) => write!(f, "it did not say what it is: {failure}"),
            StorageError::NoUnit => f.write_str("it has no device at its first logical unit"),
            StorageError::NotADisk(kind) => write!(f, "it is a {kind}, not a disk"),
            StorageError::NotReady(failure) => write!(f, "it did not become ready: {failure}"),
            StorageError::Capacity(failure) => write!(f, "it did not say how large it is: {failure}"),
            StorageError::NoCapacity => f.write_str("it reports no capacity"),
            StorageError::Sectors(odd) => write!(f, "it has {odd}"),
        }
    }
}

/// What a disk said about itself.
#[derive(Debug, Clone, Copy)]
pub struct Info {
    pub vendor: Label<8>,
    pub product: Label<16>,
    pub revision: Label<4>,
    /// Whether the device says its medium can be taken out; sticks do.
    pub removable: bool,
    /// Whether it says that nothing can be written to its medium.
    pub is_write_protected: bool,
    pub sectors: Sectors,
}

/// A medium in a unit of a storage device: a stick, a disk in a case, a card in a reader.
pub struct UsbDisk {
    line: Arc<Mutex<Line>>,
    place: Place,
    unit: usize,
    /// The number of the medium that this is about ([`duffos_kcore::medium`]).
    medium: u32,
    info: Info,
    /// Failed commands that were explained in the log.
    explained: u32,
}

impl UsbDisk {
    /// Looks what is in a unit of the device at `place`: asks it what it is, waits for it to be
    /// ready and asks for its size. `None` if there is no medium in it, or if it was changed
    /// meanwhile.
    pub fn find(line: &Arc<Mutex<Line>>, place: Place, unit: usize) -> Result<Option<Self>, StorageError> {
        let inquiry = {
            let mut line = line.lock();
            let bytes = match line.command(unit, &Command::inquiry(), IO_TIMEOUT_MS) {
                Ok(bytes) => bytes,
                // That is no answer to this question, and some give it all the same.
                Err(Failure::Sense(sense)) if sense.is_no_medium() || sense.is_medium_changed() => return Ok(None),
                Err(failure) => return Err(StorageError::Inquiry(failure)),
            };
            let mut raw = [0u8; INQUIRY_BYTES];
            line.data.read(0, &mut raw);
            let inquiry = scsi::parse_inquiry(&raw[..bytes.min(INQUIRY_BYTES)]).ok_or(StorageError::NoUnit)?;
            if !matches!(inquiry.device_type, DEVICE_TYPE_DISK | DEVICE_TYPE_SIMPLE_DISK) {
                return Err(StorageError::NotADisk(inquiry.device_type_name()));
            }
            line.units[unit].set_removable(inquiry.removable);
            inquiry
        };

        // A disk that was just plugged in may still be starting.
        let deadline = Deadline::after_ms(READY_TIMEOUT_MS);
        let medium = loop {
            let (ready, medium) = {
                let mut line = line.lock();
                (line.ask_whether_ready(unit), line.units[unit].number())
            };
            match ready {
                Ok(()) => break medium,
                Err(Failure::Sense(sense)) if sense.is_no_medium() => return Ok(None),
                Err(Failure::Sense(sense))
                    if matches!(sense.key, sense_key::NOT_READY | sense_key::UNIT_ATTENTION) && !deadline.expired() =>
                {
                    task::sleep_ms(READY_POLL_MS);
                }
                Err(failure) => return Err(StorageError::NotReady(failure)),
            }
        };

        let mut line_of_it = line.lock();
        let capacity = line_of_it.capacity(unit);
        if line_of_it.units[unit].number() != medium {
            return Ok(None);
        }
        let capacity = capacity.map_err(StorageError::Capacity)?;
        if capacity.sectors == 0 {
            if !inquiry.removable {
                return Err(StorageError::NoCapacity);
            }
            // So some readers say that there is no card.
            line_of_it.units[unit].has_no_sectors();
            return Ok(None);
        }
        let is_write_protected = line_of_it.is_write_protected(unit);
        if line_of_it.units[unit].number() != medium {
            return Ok(None);
        }
        let info = Info {
            vendor: inquiry.vendor,
            product: inquiry.product,
            revision: inquiry.revision,
            removable: inquiry.removable,
            is_write_protected,
            sectors: Sectors { count: capacity.sectors, bytes: capacity.sector_bytes },
        };
        Ok(Some(Self { line: line.clone(), place, unit, medium, info, explained: 0 }))
    }

    pub fn info(&self) -> Info {
        self.info
    }

    pub fn medium(&self) -> u32 {
        self.medium
    }

    /// Lets `f` have the device, if its medium is still the one that this disk is about, and
    /// was so to the end of it. If not, that is the reason why the request fails, and the
    /// task that looks after the media is told.
    fn on_the_medium<R>(&mut self, f: impl FnOnce(&mut Line, usize) -> Result<R, Failure>) -> Result<R, BlockError> {
        let (result, watcher) = {
            let mut line = self.line.lock();
            let is_there = |line: &Line| line.units[self.unit].number() == self.medium;
            let result = if is_there(&line) { Some(f(&mut line, self.unit)) } else { None };
            (result.filter(|_| is_there(&line)), line.watcher)
        };
        match result {
            Some(Ok(result)) => Ok(result),
            Some(Err(failure)) => Err(self.failed(failure)),
            None => {
                watcher.inspect(|&task| task::wake_soon(task));
                Err(BlockError::Removed)
            }
        }
    }

    /// Turns a failed command into the error of the request it was part
    /// of. The first few are explained in the log, where the list of disks
    /// only says that the request failed.
    fn failed(&mut self, failure: Failure) -> BlockError {
        if failure != Failure::Usb(UsbError::Removed) && self.explained < LOGGED_FAILURES {
            self.explained += 1;
            log_info!("USB disk on port {}: {failure}", self.place);
        }
        failure.block_error()
    }

    /// A command without data that a device is free not to know.
    fn optional(&mut self, command: &Command) -> Result<(), BlockError> {
        self.on_the_medium(|line, unit| match line.command(unit, command, FLUSH_TIMEOUT_MS) {
            Err(failure) if !failure.is_unknown_command() => Err(failure),
            _ => Ok(()),
        })
    }
}

impl Disk for UsbDisk {
    fn about(&self) -> About {
        About {
            model: format!("{} {}", self.info.vendor, self.info.product),
            // What the disk answers to INQUIRY has none in it.
            serial: String::new(),
            removable: self.info.removable,
        }
    }

    fn is_write_protected(&self) -> bool {
        self.info.is_write_protected
    }

    fn stop(&mut self, power_off: bool) -> Result<&'static str, BlockError> {
        let takes_nothing = match self.flush() {
            Ok(()) => false,
            // Whoever wanted something written has heard that it was refused, and nobody can do
            // more about it. That is no reason to leave the disk running.
            Err(BlockError::WriteProtected) => true,
            Err(error) => return Err(error),
        };
        if power_off {
            // A disk that is told beforehand parks its heads in an orderly
            // way; a stick may take it as the sign that it can be pulled.
            self.optional(&Command::stop_unit())?;
        }
        Ok(match (takes_nothing, power_off) {
            (false, false) => "write cache flushed",
            (false, true) => "write cache flushed, stopped",
            (true, false) => "write-protected",
            (true, true) => "write-protected, stopped",
        })
    }
}

impl BlockDevice for UsbDisk {
    fn sector_count(&self) -> u64 {
        self.info.sectors.units()
    }

    fn native_sector_bytes(&self) -> u32 {
        self.info.sectors.bytes
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        let mut first = self.info.sectors.first_of(lba, buffer.len())?;
        let bytes = self.info.sectors.bytes;
        let mut rest = buffer;
        while !rest.is_empty() {
            let length = self.on_the_medium(|line, unit| {
                let length = rest.len().min(line.data.len());
                let sectors = (length / bytes as usize) as u16;
                if line.command(unit, &Command::read(first, sectors, bytes), IO_TIMEOUT_MS)? != length {
                    return Err(Failure::Short);
                }
                line.data.read(0, &mut rest[..length]);
                Ok(length)
            })?;
            rest = &mut rest[length..];
            first += (length / bytes as usize) as u64;
        }
        Ok(())
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        let mut first = self.info.sectors.first_of(lba, data.len())?;
        let bytes = self.info.sectors.bytes;
        let mut rest = data;
        while !rest.is_empty() {
            let length = self.on_the_medium(|line, unit| {
                let length = rest.len().min(line.data.len());
                let sectors = (length / bytes as usize) as u16;
                line.data.write(0, &rest[..length]);
                if line.command(unit, &Command::write(first, sectors, bytes), IO_TIMEOUT_MS)? != length {
                    return Err(Failure::Short);
                }
                Ok(length)
            })?;
            rest = &rest[length..];
            first += (length / bytes as usize) as u64;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        match self.optional(&Command::synchronize_cache()) {
            // Nothing was ever written to it, so there is nothing to put on the medium.
            Err(BlockError::WriteProtected) if self.info.is_write_protected => Ok(()),
            result => result,
        }
    }
}
