//! The disks of the system.
//!
//! A storage driver registers every disk it finds here. The rest of the
//! kernel refers to a disk by its number, or by a [`DiskRef`], and does not
//! need to know which driver is behind it. Keeping the disks in one place
//! also lets the shutdown sequence stop all of them, whether or not a file
//! system was mounted on them.
//!
//! Every disk has a lock of its own: a request waits for the other requests
//! to the same disk, and never for another disk, which may be a slow stick or
//! one that does not answer any more. The list itself has a lock as well,
//! which is only held to look a disk up or to add one. What is known about a
//! disk is kept beside it, so that asking for it does not wait for the disk.
//!
//! A disk can go while the system runs. Whoever notices says so with
//! [`mark_gone`], and every request to it fails from then on. It stays in the
//! list, so that its number is never given to another disk: whoever still
//! has the number must not find a different disk under it.
//!
//! It is also the place where failed requests are noticed: the caller gets
//! the error, and the log gets a line about it.
//!
//! Every address here and above is in units of 512 bytes. A disk whose sectors are
//! larger gets [`Whole`] in front of it when it is registered, so its driver is only
//! asked for whole sectors.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use duffos_fs::block::{BlockDevice, BlockError, SECTOR_SIZE, Whole};
use duffos_fs::disk::{About, Disk, PciBridge, PciPath, Place, SectorsInUse};

use crate::drivers::pci;
use crate::klog::{log_info, log_warn};
use crate::sync::Mutex;
use crate::time;
use crate::util::Mib;

/// How many failed requests of one disk are written to the log. A disk
/// that has broken down fails every request, and the lines that came before
/// are worth more than a thousand copies of the same one. All failures are
/// counted, and the count is reported when the disk is stopped.
const LOGGED_FAILURES: u64 = 4;

/// A disk in the list.
struct Slot {
    number: usize,
    /// Describes the disk in the log.
    name: String,
    place: Place,
    about: About,
    sectors: u64,
    /// The size of the sectors the disk really has.
    native_sector_bytes: u32,
    /// Set when the disk is not there any more.
    gone: AtomicBool,
    /// Requests the disk did not carry out.
    failures: AtomicU64,
    in_use: Mutex<SectorsInUse>,
    /// The disk itself, until somebody takes it out to stop it.
    disk: Mutex<Option<Box<dyn Disk>>>,
}

/// All disks there ever were, by number. The lock is let go of before a disk
/// is asked for anything.
static DISKS: Mutex<Vec<Arc<Slot>>> = Mutex::new("disks", Vec::new());

/// Why a disk is not used: the bytes in its sectors, which are no number that a
/// sector can have here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OddSectors(u32);

impl fmt::Display for OddSectors {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "sectors of {} bytes", self.0)
    }
}

/// Adds a disk to the list. `name` describes it in the log, `place` is where
/// it is connected.
pub fn register(name: String, place: Place, disk: impl Disk + 'static) -> Result<DiskRef, OddSectors> {
    let native_sector_bytes = disk.native_sector_bytes();
    let disk: Box<dyn Disk> = if native_sector_bytes as usize == SECTOR_SIZE {
        Box::new(disk)
    } else {
        Box::new(Whole::new(disk).ok_or(OddSectors(native_sector_bytes))?)
    };
    let (about, sectors) = (disk.about(), disk.sector_count());
    let mut disks = DISKS.lock();
    let slot = Arc::new(Slot {
        number: disks.len(),
        name,
        place,
        about,
        sectors,
        native_sector_bytes,
        gone: AtomicBool::new(false),
        failures: AtomicU64::new(0),
        in_use: Mutex::new("disk-sectors", SectorsInUse::new(sectors)),
        disk: Mutex::new("disk", Some(disk)),
    });
    disks.push(slot.clone());
    Ok(DiskRef { slot })
}

/// How many disks were registered. Their numbers are those below.
pub fn count() -> usize {
    DISKS.lock().len()
}

/// Gives access to disk `number`, if there is or was one.
pub fn open(number: usize) -> Option<DiskRef> {
    let slot = DISKS.lock().get(number)?.clone();
    Some(DiskRef { slot })
}

/// Says that a disk is not there any more. Every request to it fails with
/// [`BlockError::Removed`] from now on, also one that is under way.
///
/// This does not wait for the disk, so the task that looks after the USB ports
/// can call it while a request hangs because of the very stick that is gone. The
/// result is whether that is news: a disk that was stopped for it ([`take_out`])
/// counts as gone already.
pub fn mark_gone(number: usize) -> bool {
    open(number).is_some_and(|disk| !disk.slot.gone.swap(true, Ordering::AcqRel))
}

/// Takes a disk out of the list, to be stopped and dropped by the caller.
/// `None` if that was done before, or if there never was such a disk. Its
/// number stays taken; requests to it fail with [`BlockError::DeviceError`],
/// or with [`BlockError::Removed`] if it was said to be gone.
///
/// A request that is under way is waited for, but not for longer than
/// `timeout_ms` milliseconds.
pub fn take(number: usize, timeout_ms: u64) -> Result<Option<Box<dyn Disk>>, StopError> {
    let Some(disk) = open(number) else {
        return Ok(None);
    };
    let mut disk = disk.slot.disk.lock_timeout(timeout_ms).ok_or(StopError::Busy)?;
    Ok(disk.take())
}

/// Stops a disk that is to be taken out. Every request to it fails from then on, as if it
/// was gone already. A request that is under way is waited for, but not for longer than
/// `timeout_ms` milliseconds. The result is what the disk has done.
pub fn take_out(number: usize, timeout_ms: u64) -> Result<&'static str, StopError> {
    let taken = take(number, timeout_ms)?;
    mark_gone(number);
    match taken {
        Some(mut disk) => disk.stop(true).map_err(StopError::Disk),
        None => Err(StopError::Disk(BlockError::Removed)),
    }
}

/// Why a disk could not be stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopError {
    /// A request to it is under way and does not end.
    Busy,
    /// The disk did not do what it was told.
    Disk(BlockError),
}

impl fmt::Display for StopError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StopError::Busy => f.write_str("a task that did not stop is still using it"),
            StopError::Disk(error) => write!(f, "{error}"),
        }
    }
}

/// Stops every disk and takes it out of the list. `report` is called with
/// the number and the name of each disk, with how many of its requests
/// failed while it was in use, and with how stopping it went.
///
/// Requests that are under way are waited for, but for all disks together
/// not for longer than `timeout_ms` milliseconds. A disk that is still busy
/// then is left as it is, and the result is `false`. What the disks need to
/// stop does not count: one that takes long to write its cache out must not
/// cost the next one the time to finish its request.
pub fn stop_all(
    power_off: bool,
    timeout_ms: u64,
    mut report: impl FnMut(usize, &str, u64, Result<&'static str, StopError>),
) -> bool {
    let mut left = timeout_ms;
    let mut all = true;
    for DiskRef { slot } in (0..count()).filter_map(open) {
        let start = time::uptime_ms();
        let taken = take(slot.number, left);
        left = left.saturating_sub(time::uptime_ms() - start);
        let result = match taken {
            Ok(None) => continue,
            // It cannot be told to do anything any more.
            Ok(Some(_)) if slot.is_gone() => Err(StopError::Disk(BlockError::Removed)),
            Ok(Some(mut disk)) => disk.stop(power_off).map_err(StopError::Disk),
            Err(error) => {
                all = false;
                Err(error)
            }
        };
        report(slot.number, &slot.name, slot.failures.load(Ordering::Relaxed), result);
    }
    all
}

/// The way to a device on the PCI bus, for the [`Place`] of a disk.
pub fn pci_path(location: pci::Location) -> PciPath {
    let bridges: Vec<PciBridge> = pci::devices()
        .iter()
        .filter_map(|device| {
            Some(PciBridge {
                bus: device.location.bus,
                device: device.location.device,
                function: device.location.function,
                secondary: device.secondary_bus?,
            })
        })
        .collect();
    PciPath::find(location.bus, location.device, location.function, &bridges)
}

/// Sectors of a disk that belong to somebody, see [`DiskRef::set_in_use`].
/// Dropping it gives them back.
pub struct InUse {
    slot: Arc<Slot>,
    first: u64,
}

impl Drop for InUse {
    fn drop(&mut self) {
        self.slot.in_use.lock().remove(self.first);
    }
}

/// Why a disk cannot be used after a panic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutOfReach {
    /// It is not there any more.
    Gone,
    /// The shutdown has stopped it.
    Stopped,
    /// Its driver cannot do without the rest of the kernel, or the disk did not do
    /// what it was told.
    NotReady,
}

impl fmt::Display for OutOfReach {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            OutOfReach::Gone => "the disk was removed",
            OutOfReach::Stopped => "the disk has been stopped already",
            OutOfReach::NotReady => "the disk does not get ready",
        })
    }
}

/// A registered disk, usable as a block device.
#[derive(Clone)]
pub struct DiskRef {
    slot: Arc<Slot>,
}

/// A number of sectors with the right form of the word, for the log.
struct Sectors(usize, &'static str);

impl fmt::Display for Sectors {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.0, self.1)
    }
}

/// What a request asked of a disk, for the log.
enum Request {
    Read { lba: u64, bytes: usize },
    Write { lba: u64, bytes: usize },
    Flush,
}

impl fmt::Display for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sectors = |bytes: usize| match bytes / SECTOR_SIZE {
            1 => Sectors(1, "sector"),
            count => Sectors(count, "sectors"),
        };
        match *self {
            Request::Read { lba, bytes } => {
                write!(f, "could not read {} starting at sector {lba}", sectors(bytes))
            }
            Request::Write { lba, bytes } => {
                write!(f, "could not write {} starting at sector {lba}", sectors(bytes))
            }
            Request::Flush => f.write_str("could not commit its write cache"),
        }
    }
}

impl Slot {
    fn is_gone(&self) -> bool {
        self.gone.load(Ordering::Acquire)
    }

    /// Passes a request on to the disk, after those that came before it.
    /// `None` if somebody has taken the disk out.
    fn request(&self, f: impl FnOnce(&mut dyn Disk) -> Result<(), BlockError>) -> Option<Result<(), BlockError>> {
        // Nobody has to wait for a disk that is not there.
        if self.is_gone() {
            return Some(Err(BlockError::Removed));
        }
        let mut disk = self.disk.lock();
        // It may have gone while this request waited for its turn.
        if self.is_gone() {
            return Some(Err(BlockError::Removed));
        }
        // If it goes in the middle of the request, that is the reason why the
        // request fails, whatever the driver took it for.
        let result = f(disk.as_mut()?.as_mut());
        Some(result.map_err(|error| if self.is_gone() { BlockError::Removed } else { error }))
    }
}

impl DiskRef {
    /// The number of the disk.
    pub fn number(&self) -> usize {
        self.slot.number
    }

    /// Its number, its model and its size, for the log. How large its sectors are is
    /// only said if they are others than those that everything is counted in.
    pub fn description(&self) -> String {
        let pieces = match self.slot.native_sector_bytes {
            bytes if bytes as usize == SECTOR_SIZE => String::new(),
            bytes => format!("; written in pieces of {bytes} bytes"),
        };
        format!(
            "disk {} ({}, {}, {} sectors{pieces})",
            self.number(),
            self.about().model,
            Mib(self.sector_count() * SECTOR_SIZE as u64),
            self.sector_count()
        )
    }

    /// Where the disk is connected.
    pub fn place(&self) -> &Place {
        &self.slot.place
    }

    /// Whether somebody may take the disk out while the computer is on: it says so, or it is
    /// on a plug that is made for that.
    pub fn can_be_taken_out(&self) -> bool {
        self.about().removable || matches!(self.place(), Place::Usb { .. })
    }

    /// Whether it was said that the disk is not there any more ([`mark_gone`]).
    pub fn is_gone(&self) -> bool {
        self.slot.is_gone()
    }

    /// How many requests the disk has not carried out so far.
    pub fn failures(&self) -> u64 {
        self.slot.failures.load(Ordering::Relaxed)
    }

    /// What the disk said about itself when it was registered.
    pub fn about(&self) -> &About {
        &self.slot.about
    }

    /// Takes `sectors` sectors from `first` on for a volume, or for whoever
    /// writes to them by itself, for as long as the result is kept. `None` if
    /// some of them are in use already, or are not on the disk.
    pub fn set_in_use(&self, first: u64, sectors: u64) -> Option<InUse> {
        self.slot.in_use.lock().add(first, sectors).then(|| InUse {
            slot: self.slot.clone(),
            first,
        })
    }

    /// Lets `f` use the disk after a panic, whoever was in the middle of a request
    /// to it. What fails is up to `f`: nothing is counted and nothing is logged.
    pub fn after_panic<R>(&self, f: impl FnOnce(&mut dyn Disk) -> R) -> Result<R, OutOfReach> {
        if self.slot.is_gone() {
            return Err(OutOfReach::Gone);
        }
        self.slot.disk.break_open();
        let mut disk = self.slot.disk.try_lock().ok_or(OutOfReach::NotReady)?;
        let disk = disk.as_mut().ok_or(OutOfReach::Stopped)?;
        if !disk.emergency() {
            return Err(OutOfReach::NotReady);
        }
        Ok(f(disk.as_mut()))
    }

    /// Passes a request on to the disk. One that fails is counted, and the
    /// first few of each disk are logged. A request that comes after the disk
    /// was stopped fails without that: it says nothing about the disk.
    fn request(
        &self,
        request: Request,
        f: impl FnOnce(&mut dyn Disk) -> Result<(), BlockError>,
    ) -> Result<(), BlockError> {
        let error = match self.slot.request(f) {
            Some(Ok(())) => return Ok(()),
            Some(Err(error)) => error,
            None => return Err(BlockError::DeviceError),
        };
        // The disk has been let go of by now: writing the log takes time,
        // and nobody should have to wait for a disk because of it.
        let failures = self.slot.failures.fetch_add(1, Ordering::Relaxed) + 1;
        if failures <= LOGGED_FAILURES {
            log_warn!("Disk {} — {request}: {error}", self.number());
        }
        if failures == LOGGED_FAILURES {
            log_info!("Disk {}: from now on its failed requests are counted, not logged", self.number());
        }
        Err(error)
    }
}

/// Test builds only: what a panic can find a disk like.
#[cfg(feature = "crash-test")]
impl DiskRef {
    /// Panics in the middle of a request, with the disk in the hands of this task.
    pub fn panic_in_a_request(&self) {
        let _ = self.slot.request(|_| panic!("crash requested in the middle of a request to disk {}", self.number()));
    }

    /// Whether somebody is in the middle of a request.
    pub fn is_busy(&self) -> bool {
        self.slot.disk.try_lock().is_none()
    }
}

impl BlockDevice for DiskRef {
    fn sector_count(&self) -> u64 {
        self.slot.sectors
    }

    fn native_sector_bytes(&self) -> u32 {
        self.slot.native_sector_bytes
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        let bytes = buffer.len();
        self.request(Request::Read { lba, bytes }, |disk| disk.read(lba, buffer))
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        let bytes = data.len();
        self.request(Request::Write { lba, bytes }, |disk| disk.write(lba, data))
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.request(Request::Flush, |disk| disk.flush())
    }
}
