//! The disks of the system.
//!
//! A storage driver registers every disk it finds here. The rest of the
//! kernel refers to a disk by its number, through a [`DiskRef`], and does not
//! need to know which driver is behind it. Keeping the disks in one place
//! also lets the shutdown sequence stop all of them, whether or not a file
//! system was mounted on them.
//!
//! It is also the place where failed requests are noticed: the caller gets
//! the error, and the log gets a line about it.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::block::{BlockDevice, BlockError, SECTOR_SIZE};

use crate::klog::{log_info, log_warn};
use crate::sync::Mutex;

/// How many failed requests of one disk are written to the log. A disk
/// that has broken down fails every request, and the lines that came before
/// are worth more than a thousand copies of the same one. All failures are
/// counted, and the count is reported when the disk is stopped.
const LOGGED_FAILURES: u64 = 4;

/// A disk as the kernel uses it: a block device that can also be stopped.
pub trait Disk: BlockDevice + Send {
    /// Makes the disk safe to reset or to switch off: its write cache is
    /// committed and, with `power_off`, it is told that the power is about
    /// to go away. The disk is not used again afterwards.
    ///
    /// Returns what was done, in a few words, for the shutdown log.
    fn stop(&mut self, power_off: bool) -> Result<&'static str, BlockError>;
}

struct Entry {
    name: String,
    disk: Box<dyn Disk>,
    /// Requests the disk did not carry out.
    failures: u64,
}

/// Disk access can take long, so the list is guarded by a [`Mutex`], which
/// also serializes the requests to the disks.
static DISKS: Mutex<Vec<Entry>> = Mutex::new("disks", Vec::new());

/// Adds a disk and returns its number. `name` describes it in the log.
pub fn register(name: String, disk: Box<dyn Disk>) -> usize {
    let mut disks = DISKS.lock();
    disks.push(Entry {
        name,
        disk,
        failures: 0,
    });
    disks.len() - 1
}

/// Number of registered disks.
pub fn count() -> usize {
    DISKS.lock().len()
}

/// Gives access to disk `index`, if it exists.
pub fn open(index: usize) -> Option<DiskRef> {
    let disks = DISKS.lock();
    let entry = disks.get(index)?;
    Some(DiskRef {
        index,
        sectors: entry.disk.sector_count(),
    })
}

/// Stops every disk and removes it from the list. `report` is called with
/// the number and the name of each disk, with how many of its requests
/// failed while it was in use, and with how stopping it went.
///
/// A request that is under way is waited for, but not for longer than
/// `timeout_ms` milliseconds; if it has not finished by then, nothing is
/// stopped and the result is `false`.
pub fn stop_all(
    power_off: bool,
    timeout_ms: u64,
    mut report: impl FnMut(usize, &str, u64, Result<&'static str, BlockError>),
) -> bool {
    let Some(mut disks) = DISKS.lock_timeout(timeout_ms) else {
        return false;
    };
    for (index, entry) in disks.iter_mut().enumerate() {
        let result = entry.disk.stop(power_off);
        report(index, &entry.name, entry.failures, result);
    }
    disks.clear();
    true
}

/// A registered disk, usable as a block device.
///
/// Requests fail with [`BlockError::DeviceError`] once the disks have been
/// stopped.
pub struct DiskRef {
    index: usize,
    sectors: u64,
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

impl DiskRef {
    /// Passes a request on to the disk. One that fails is counted, and the
    /// first few of each disk are logged.
    fn request(
        &self,
        request: Request,
        f: impl FnOnce(&mut dyn Disk) -> Result<(), BlockError>,
    ) -> Result<(), BlockError> {
        let (error, failures) = {
            let mut disks = DISKS.lock();
            let entry = disks.get_mut(self.index).ok_or(BlockError::DeviceError)?;
            match f(entry.disk.as_mut()) {
                Ok(()) => return Ok(()),
                Err(error) => {
                    entry.failures += 1;
                    (error, entry.failures)
                }
            }
        };
        // The disks have been let go of by now: writing the log takes time,
        // and nobody should have to wait for a disk because of it.
        if failures <= LOGGED_FAILURES {
            log_warn!("Disk {} — {request}: {error}", self.index);
        }
        if failures == LOGGED_FAILURES {
            log_info!("Disk {}: from now on its failed requests are counted, not logged", self.index);
        }
        Err(error)
    }
}

impl BlockDevice for DiskRef {
    fn sector_count(&self) -> u64 {
        self.sectors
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
