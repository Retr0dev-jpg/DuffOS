//! USB mass storage: disks and sticks that take SCSI commands by the
//! bulk-only transport.
//!
//! Every command is three transfers: the command itself goes out on the
//! bulk OUT endpoint, its data follows in one direction or the other, and
//! the device ends it with a status on the bulk IN endpoint. The driver
//! does what DuffOS needs to read and write sectors, and no more:
//!
//! * One command at a time, waited for. Every disk in the list of disks has
//!   a lock, which serializes the requests to it.
//! * Data passes through a buffer of the driver, as in the AHCI driver. It has
//!   1 MiB for a disk that is connected at the speed of USB 3, and 64 KiB for
//!   others, and no command moves more. Some older sticks and adapters do not
//!   take longer ones, and other systems do the same.
//! * Only the first logical unit of a device is used.
//!
//! When something goes wrong, the driver follows the recovery the
//! transport prescribes as far as that can be done without knowing the
//! device: an endpoint that refuses a transfer is released again, and
//! after anything else the device is told to forget the command it was
//! working on. A command the device says has failed is followed by the
//! question why.
//!
//! A disk can be plugged in and pulled out at any moment. One that comes while the
//! system runs is asked what it is by a task of its own, which ends when the disk is in
//! the list and its volumes are open ([`crate::volumes::disk_came`]). When it is pulled out,
//! every transfer ends at once. The controller may still be at work on one of them for a
//! moment, so the buffers stay with it until it has let go of the device
//! ([`xhci::leave_memory`]).

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec;
use core::fmt;
use core::mem;

use duffos_fs::block::{BlockDevice, BlockError, Sectors};
use duffos_fs::disk::{About, Disk};
use duffos_kcore::label::Label;
use duffos_kcore::scsi::{
    self, CAPACITY_10_BYTES, CAPACITY_16_BYTES, CBW_BYTES, CSW_BYTES, Capacity, Command, CommandStatus,
    DEVICE_TYPE_DISK, INQUIRY_BYTES, SENSE_BYTES, Sense, StatusError, sense_key,
};
use duffos_kcore::usb::configuration::Group;
use duffos_kcore::usb::{Kind, Speed, TransferType};

use crate::drivers::disk::{self, DiskRef};
use crate::klog::{log_info, log_ok, log_warn};
use crate::mm::dma::DmaBuffer;
use crate::sync::Mutex;
use crate::time::Deadline;
use crate::{task, volumes};

use super::class::{Claim, ClassDriver, DeviceInfo, Function, Stage, StartError};
use super::topology::Place;
use super::xhci::{self, DeviceId, EndpointSpec, UsbError};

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
const IO_TIMEOUT_MS: u64 = 10_000;
/// Flushing a cache or stopping a spindle may take a disk a long time.
const FLUSH_TIMEOUT_MS: u64 = 30_000;
/// Time a device gets to become ready after it was plugged in.
const READY_TIMEOUT_MS: u64 = 10_000;
const READY_POLL_MS: u64 = 100;
/// How many failed commands of one disk are explained in the log.
const LOGGED_FAILURES: u32 = 4;
/// Sense key of a command the device does not know.
const SENSE_ILLEGAL_REQUEST: u8 = 0x5;
/// Device type of a disk that takes a reduced set of commands.
const DEVICE_TYPE_SIMPLE_DISK: u8 = 0x0E;

/// A bulk endpoint, as the controller driver names it.
#[derive(Debug, Clone, Copy)]
struct Pipe {
    index: u8,
}

/// A mass-storage interface of a device.
#[derive(Debug, Clone, Copy)]
struct Interface {
    number: u8,
    bulk_in: Pipe,
    bulk_out: Pipe,
}

/// The driver for disks and sticks.
pub struct Driver;

impl ClassDriver for Driver {
    fn claim(&self, device: &DeviceInfo, group: &Group) -> Option<Claim> {
        let number = group.only_interface()?;
        let interface = device.interface(number)?;
        // By what the interface says it is, and not a group of one that it is
        // put into.
        if interface.header.code.kind() != Kind::Storage {
            return None;
        }
        let bulk_in = EndpointSpec::new(device.speed, number, &interface.find_endpoint(TransferType::Bulk, true)?)?;
        let bulk_out = EndpointSpec::new(device.speed, number, &interface.find_endpoint(TransferType::Bulk, false)?)?;
        Some(Claim {
            interfaces: vec![number],
            endpoints: vec![bulk_in, bulk_out],
            function: Box::new(Storage {
                interface: Interface {
                    number,
                    bulk_in: Pipe { index: bulk_in.index() },
                    bulk_out: Pipe { index: bulk_out.index() },
                },
                state: Arc::new(Mutex::new("usb-disk", State::NoDisk)),
            }),
        })
    }
}

/// What is in the log about a device that is no disk for some reason.
const NAME: &str = "storage device";

/// A mass-storage interface, and the disk that it is.
struct Storage {
    interface: Interface,
    /// The USB task shares it with the one that sets a disk up that came late. Nobody
    /// waits for the device while it has the lock.
    state: Arc<Mutex<State>>,
}

/// What has become of a mass-storage interface.
enum State {
    /// Not yet in the list of the disks, or not a disk that can be used.
    NoDisk,
    /// This one of the list, which has the [`UsbDisk`] itself.
    Disk(DiskRef),
    /// The device was unplugged.
    Removed,
}

impl Function for Storage {
    fn description(&self) -> &'static str {
        "mass storage"
    }

    fn name(&self) -> &'static str {
        NAME
    }

    fn stage(&self) -> Stage {
        Stage::Storage
    }

    fn start(&mut self, device: &DeviceInfo) -> Result<(), StartError> {
        let (id, place, interface, speed) = (device.id, device.place, self.interface, device.speed);
        if !device.came_late {
            // Which of its volumes is wanted is known once all disks are there.
            return set_up(probe(id, place, interface, speed)?, &self.state).map(drop);
        }
        let state = self.state.clone();
        let look = move || match probe(id, place, interface, speed).map_err(StartError::from) {
            Ok(found) => match set_up(found, &state) {
                Ok(Some(disk)) => volumes::disk_came(&disk),
                Ok(None) => {}
                Err(error) => error.log(NAME, place),
            },
            // What came of it when it was unplugged says nothing about the device.
            Err(_) if matches!(*state.lock(), State::Removed) => {}
            Err(error) => error.log(NAME, place),
        };
        super::run_aside("new disk", look).map_err(|error| StartError::Failed(error.to_string()))
    }

    fn removed(&mut self, _device: &DeviceInfo) {
        let State::Disk(disk) = mem::replace(&mut *self.state.lock(), State::Removed) else {
            return;
        };
        // Nothing is lost with one that was stopped before it was pulled out.
        if disk.mark_gone() {
            log_warn!("Disk {} — its USB device was removed; what was not written to it yet is lost", disk.number());
        }
        volumes::disk_went(&disk);
    }
}

/// Puts a disk that has said what it is into the list of the disks. Nothing if it was
/// unplugged meanwhile.
fn set_up(found: UsbDisk, state: &Mutex<State>) -> Result<Option<DiskRef>, StartError> {
    let (info, place) = (found.info, found.place);
    let title = format!("{} {} on USB port {place}", info.vendor, info.product);
    // Whoever takes it out of the list again is kept waiting for as long as that takes.
    let mut state = state.lock();
    if matches!(*state, State::Removed) {
        return Ok(None);
    }
    let disk = disk::register(title, place.for_disk(), found)
        .map_err(|error| StartError::NotUsed(format!("it has {error}")))?;
    *state = State::Disk(disk.clone());
    log_ok!("Detected USB disk on port {place} as {}", disk.description());
    log_info!(
        "Disk {}: revision {}, {}{}",
        disk.number(),
        info.revision,
        if info.removable { "removable medium" } else { "fixed medium" },
        if info.units > 1 { "; only the first of its logical units is used" } else { "" }
    );
    Ok(Some(disk))
}

/// Why a command did not do what it was meant to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Failure {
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
    fn block_error(&self) -> BlockError {
        match self {
            Failure::Usb(UsbError::Removed) => BlockError::Removed,
            Failure::Usb(UsbError::Timeout) => BlockError::Timeout,
            _ => BlockError::DeviceError,
        }
    }

    /// Whether the device says it does not know the command.
    fn is_unknown_command(&self) -> bool {
        matches!(self, Failure::Sense(sense) if sense.key == SENSE_ILLEGAL_REQUEST)
    }
}

/// Why a storage device cannot be used as a disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StorageError {
    OutOfMemory,
    /// The device did not say what it is.
    Inquiry(Failure),
    /// No device is behind the first logical unit.
    NoUnit,
    /// The device is not a disk; the text says what it is.
    NotADisk(&'static str),
    /// A drive without a medium, like a card reader without a card.
    NoMedium,
    /// The device did not become ready.
    NotReady(Failure),
    /// The device did not say how large it is.
    Capacity(Failure),
    NoCapacity,
}

impl From<StorageError> for StartError {
    fn from(error: StorageError) -> Self {
        match error {
            // The device works, it only is not what DuffOS can use.
            StorageError::NotADisk(_) | StorageError::NoMedium => StartError::NotUsed(error.to_string()),
            _ => StartError::Failed(error.to_string()),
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
            StorageError::NoMedium => f.write_str("there is no medium in it"),
            StorageError::NotReady(failure) => write!(f, "it did not become ready: {failure}"),
            StorageError::Capacity(failure) => write!(f, "it did not say how large it is: {failure}"),
            StorageError::NoCapacity => f.write_str("it reports no capacity"),
        }
    }
}

/// What a disk said about itself.
#[derive(Debug, Clone, Copy)]
struct Info {
    vendor: Label<8>,
    product: Label<16>,
    revision: Label<4>,
    /// Whether the device says its medium can be taken out; sticks do.
    removable: bool,
    /// Number of logical units of the device.
    units: usize,
    sectors: Sectors,
}

/// A disk or stick on a USB port.
struct UsbDisk {
    id: DeviceId,
    place: Place,
    interface: Interface,
    /// Number of the last command, which its status has to repeat.
    tag: u32,
    info: Info,
    /// Holds the command wrapper, the status wrapper and the reason of a failure.
    wrappers: DmaBuffer,
    data: DmaBuffer,
    /// Set when a transfer failed and the controller was not made to give it
    /// up: it may still write to the buffers.
    stuck: bool,
    /// Failed commands that were explained in the log.
    explained: u32,
}

impl Drop for UsbDisk {
    fn drop(&mut self) {
        if self.stuck {
            xhci::leave_memory(self.id, [self.wrappers.take(), self.data.take()]);
        }
    }
}

/// Starts to use a mass-storage interface of the device `id` at `place`: asks
/// the device what it is, waits for it to be ready and asks for its size.
fn probe(id: DeviceId, place: Place, interface: Interface, speed: Speed) -> Result<UsbDisk, StorageError> {
    let fast = (speed == Speed::Super).then(|| DmaBuffer::aligned(FAST_DATA_BYTES, DATA_BYTES)).flatten();
    let data = fast.or_else(|| DmaBuffer::aligned(DATA_BYTES, DATA_BYTES));
    let (Some(wrappers), Some(data)) = (DmaBuffer::new(WRAPPER_BYTES), data) else {
        return Err(StorageError::OutOfMemory);
    };
    let mut disk = UsbDisk {
        id,
        place,
        interface,
        tag: 0,
        info: Info {
            vendor: Label::default(),
            product: Label::default(),
            revision: Label::default(),
            removable: false,
            units: 1,
            sectors: Sectors { count: 0, bytes: 0 },
        },
        wrappers,
        data,
        stuck: false,
        explained: 0,
    };

    // A device with a single unit may refuse the question; that is an answer.
    let mut highest = [0u8; 1];
    if let Ok(1) = xhci::control(id, scsi::get_max_lun(interface.number), &[], &mut highest) {
        disk.info.units = (highest[0] & 0x0F) as usize + 1;
    }

    let mut raw = [0u8; INQUIRY_BYTES];
    let bytes = disk.command(&Command::inquiry(), IO_TIMEOUT_MS).map_err(StorageError::Inquiry)?;
    disk.data.read(0, &mut raw);
    let inquiry = scsi::parse_inquiry(&raw[..bytes.min(INQUIRY_BYTES)]).ok_or(StorageError::NoUnit)?;
    if !matches!(inquiry.device_type, DEVICE_TYPE_DISK | DEVICE_TYPE_SIMPLE_DISK) {
        return Err(StorageError::NotADisk(inquiry.device_type_name()));
    }
    disk.info.vendor = inquiry.vendor;
    disk.info.product = inquiry.product;
    disk.info.revision = inquiry.revision;
    disk.info.removable = inquiry.removable;

    // A disk that was just plugged in may still be starting.
    let deadline = Deadline::after_ms(READY_TIMEOUT_MS);
    loop {
        match disk.command(&Command::test_unit_ready(), IO_TIMEOUT_MS) {
            Ok(_) => break,
            Err(Failure::Sense(sense)) if sense.is_no_medium() => return Err(StorageError::NoMedium),
            Err(Failure::Sense(sense))
                if matches!(sense.key, sense_key::NOT_READY | sense_key::UNIT_ATTENTION) && !deadline.expired() =>
            {
                task::sleep_ms(READY_POLL_MS);
            }
            Err(failure) => return Err(StorageError::NotReady(failure)),
        }
    }

    let capacity = disk.capacity().map_err(StorageError::Capacity)?;
    if capacity.sectors == 0 {
        return Err(StorageError::NoCapacity);
    }
    disk.info.sectors = Sectors {
        count: capacity.sectors,
        bytes: capacity.sector_bytes,
    };
    Ok(disk)
}

impl UsbDisk {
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
    fn execute(&mut self, command: &Command, data: u64, timeout_ms: u64) -> Result<usize, Failure> {
        self.tag = self.tag.wrapping_add(1);
        let tag = self.tag;
        self.wrappers.write(COMMAND_OFFSET, &command.wrapper(tag, 0));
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

    /// Carries out a command. If the device says it failed, the device is
    /// asked why; if the reason is that something about the device changed
    /// (it was reset, for one), the command is sent once more. Data comes from
    /// or goes to the data buffer.
    fn command(&mut self, command: &Command, timeout_ms: u64) -> Result<usize, Failure> {
        let (data, reason) = (self.data.phys(), self.wrappers.phys() + SENSE_OFFSET as u64);
        let mut retried = false;
        loop {
            match self.execute(command, data, timeout_ms) {
                Err(Failure::Check) => {}
                result => return result,
            }
            let sense = self.execute(&Command::request_sense(), reason, IO_TIMEOUT_MS).ok().and_then(|bytes| {
                let mut raw = [0u8; SENSE_BYTES];
                self.wrappers.read(SENSE_OFFSET, &mut raw);
                scsi::parse_sense(&raw[..bytes.min(SENSE_BYTES)])
            });
            match sense {
                Some(sense) if sense.is_unit_attention() && !retried => retried = true,
                Some(sense) => return Err(Failure::Sense(sense)),
                None => return Err(Failure::NoSense),
            }
        }
    }

    /// Asks the device how large its medium is.
    fn capacity(&mut self) -> Result<Capacity, Failure> {
        let bytes = self.command(&Command::read_capacity_10(), IO_TIMEOUT_MS)?;
        if bytes < CAPACITY_10_BYTES {
            return Err(Failure::Short);
        }
        let mut short = [0u8; CAPACITY_10_BYTES];
        self.data.read(0, &mut short);
        if let Some(capacity) = scsi::parse_capacity_10(&short) {
            return Ok(capacity);
        }
        // More than 2 TiB: the answer has to be asked for in the long form.
        let bytes = self.command(&Command::read_capacity_16(), IO_TIMEOUT_MS)?;
        let mut long = [0u8; CAPACITY_16_BYTES];
        self.data.read(0, &mut long);
        scsi::parse_capacity_16(&long[..bytes.min(CAPACITY_16_BYTES)]).ok_or(Failure::Short)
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
        match self.command(command, FLUSH_TIMEOUT_MS) {
            Ok(_) => Ok(()),
            Err(failure) if failure.is_unknown_command() => Ok(()),
            Err(failure) => Err(self.failed(failure)),
        }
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

    fn stop(&mut self, power_off: bool) -> Result<&'static str, BlockError> {
        self.flush()?;
        if power_off {
            // A disk that is told beforehand parks its heads in an orderly
            // way; a stick may take it as the sign that it can be pulled.
            self.optional(&Command::stop_unit())?;
            return Ok("write cache flushed, stopped");
        }
        Ok("write cache flushed")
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
        let bytes = self.info.sectors.bytes;
        let mut first = self.info.sectors.first_of(lba, buffer.len())?;
        for chunk in buffer.chunks_mut(self.data.len()) {
            let sectors = (chunk.len() / bytes as usize) as u16;
            let command = Command::read(first, sectors, bytes);
            match self.command(&command, IO_TIMEOUT_MS) {
                Ok(bytes) if bytes == chunk.len() => self.data.read(0, chunk),
                Ok(_) => return Err(self.failed(Failure::Short)),
                Err(failure) => return Err(self.failed(failure)),
            }
            first += sectors as u64;
        }
        Ok(())
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        let bytes = self.info.sectors.bytes;
        let mut first = self.info.sectors.first_of(lba, data.len())?;
        for chunk in data.chunks(self.data.len()) {
            let sectors = (chunk.len() / bytes as usize) as u16;
            self.data.write(0, chunk);
            let command = Command::write(first, sectors, bytes);
            match self.command(&command, IO_TIMEOUT_MS) {
                Ok(bytes) if bytes == chunk.len() => {}
                Ok(_) => return Err(self.failed(Failure::Short)),
                Err(failure) => return Err(self.failed(failure)),
            }
            first += sectors as u64;
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.optional(&Command::synchronize_cache())
    }
}
