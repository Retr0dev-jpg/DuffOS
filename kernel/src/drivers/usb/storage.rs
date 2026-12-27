//! USB mass storage: disks and sticks that take SCSI commands by the
//! bulk-only transport, and card readers, which are the same with a medium that comes and goes.
//!
//! How a command gets to the device and back is in [`line`], and what the rest of the system
//! sees of it, a disk, in [`unit`]. Here is what becomes of a device from the moment it is
//! plugged in until it is pulled out.
//!
//! # Units
//!
//! A device has one or more logical units: a stick one, a card reader one for each slot. Each
//! that has a medium is a disk of its own in the list of the disks. All of them share the way
//! to the device, and so the lock of [`line::Line`]: one command at a time.
//!
//! # A medium that is taken out
//!
//! With its medium the disk is gone, as if the stick had been pulled out, with the same words to the
//! user and to the programs. What is put in after it is a new disk, also if it is the same card
//! again. How the driver notices is in [`duffos_kcore::medium`]. That holds without a gap:
//! a disk knows the number that its medium had, and none of its commands is sent once that is
//! another one.
//!
//! Somebody has to ask, for a device says nothing by itself. A task for each device whose medium can
//! be taken out does so every one or two seconds, whether a medium is there or not. It never waits
//! for a turn at the device: who has it at the moment hears the same.
//!
//! # A device that comes and goes
//!
//! A disk can be plugged in and pulled out at any moment. One that comes while the
//! system runs is asked what it is by a task of its own, which ends when the disk is in
//! the list and its volumes are open ([`crate::volumes::disk_came`]). When it is pulled out,
//! every transfer ends at once. The controller may still be at work on one of them for a
//! moment, so the buffers stay with it until it has let go of the device
//! ([`super::xhci::leave_memory`]).

mod line;
mod unit;

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::mem;
use core::sync::atomic::{AtomicBool, Ordering};

use duffos_kcore::medium::{Next, Pace};
use duffos_kcore::usb::configuration::Group;
use duffos_kcore::usb::{Kind, TransferType};

use crate::drivers::disk::{self, DiskRef};
use crate::klog::{log_info, log_ok, log_warn};
use crate::sync::Mutex;
use crate::{task, time, volumes};

use super::class::{Claim, ClassDriver, DeviceInfo, Function, Stage, StartError};
use super::topology::Place;
use super::xhci::EndpointSpec;

use line::{Interface, Line, Pipe};
use unit::{StorageError, UsbDisk};

/// What is in the log about a device that is no disk for some reason.
const NAME: &str = "storage device";

/// The driver for disks, sticks and card readers.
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
        let interface = Interface {
            number,
            bulk_in: Pipe { index: bulk_in.index() },
            bulk_out: Pipe { index: bulk_out.index() },
        };
        Some(Claim {
            interfaces: vec![number],
            endpoints: vec![bulk_in, bulk_out],
            function: Box::new(Storage { interface, device: None, is_watched: false, is_told: false }),
        })
    }
}

/// A mass-storage interface.
struct Storage {
    interface: Interface,
    /// The device, once it was begun to use it.
    device: Option<Arc<Device>>,
    /// Somebody asks it for its media.
    is_watched: bool,
    /// The log has that nobody could be found for that so far.
    is_told: bool,
}

/// A device with what is made of its units.
struct Device {
    place: Place,
    line: Arc<Mutex<Line>>,
    /// The USB task shares it with those that set disks up. Nobody waits for the device while
    /// it has the lock.
    state: Mutex<State>,
    /// It was asked for the first time what it has in its units.
    has_begun: AtomicBool,
}

/// What has become of a mass-storage interface.
enum State {
    /// The disks of the list that its units are at the moment, one after the other. Each of
    /// them has its [`UsbDisk`] itself.
    Here(Vec<Option<DiskRef>>),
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

    fn start(&mut self, info: &DeviceInfo) -> Result<(), StartError> {
        let line = Line::new(info.id, self.interface, info.speed).ok_or(StorageError::OutOfMemory)?;
        let device = Arc::new(Device {
            place: info.place,
            line: Arc::new(Mutex::new("usb-line", line)),
            state: Mutex::new("usb-disk", State::Here(Vec::new())),
            has_begun: AtomicBool::new(false),
        });
        self.device = Some(device.clone());
        if !info.came_late {
            // Which of its volumes is wanted is known once all disks are there.
            return Ok(device.begin().map(drop)?);
        }
        let begin = move || match device.begin() {
            Ok(disks) => disks.iter().for_each(volumes::disk_came),
            // What came of it when it was unplugged says nothing about the device.
            Err(_) if device.is_removed() => {}
            Err(error) => StartError::from(error).log(NAME, device.place),
        };
        super::run_aside("new disk", begin).map_err(|error| StartError::Failed(error.to_string()))
    }

    fn service(&mut self, _info: &DeviceInfo) {
        if self.is_watched {
            return;
        }
        let Some(device) = self.device.as_ref().filter(|device| device.wants_a_watch()) else {
            return;
        };
        let own = device.clone();
        match super::run_aside("removable disk", move || own.watch()) {
            Ok(()) => self.is_watched = true,
            // There may be room for a task in a second, when this is called again.
            Err(_) if self.is_told => {}
            Err(error) => {
                self.is_told = true;
                log_warn!("USB {NAME} on port {} — {error}; what is put into it is not noticed for now", device.place);
            }
        }
    }

    fn removed(&mut self, _info: &DeviceInfo) {
        let Some(device) = &self.device else {
            return;
        };
        let State::Here(disks) = mem::replace(&mut *device.state.lock(), State::Removed) else {
            return;
        };
        disks.iter().flatten().for_each(|disk| volumes::disk_lost(disk, "its USB device was removed"));
    }
}

impl Device {
    fn is_removed(&self) -> bool {
        matches!(*self.state.lock(), State::Removed)
    }

    /// Whether somebody has to ask it now and then for its media. Does not wait for the device.
    fn wants_a_watch(&self) -> bool {
        self.has_begun.load(Ordering::Acquire)
            && self.line.try_lock().is_some_and(|line| line.units.iter().any(|unit| unit.is_removable()))
    }

    /// Asks the device for the first time what it is, and makes disks of what is in its units.
    /// Fails if it is of no use, whatever is put into it. A card that cannot be used says nothing
    /// about its reader.
    fn begin(&self) -> Result<Vec<DiskRef>, StorageError> {
        let units = {
            let mut line = self.line.lock();
            line.count_units();
            line.units.len()
        };
        if let State::Here(disks) = &mut *self.state.lock() {
            disks.resize_with(units, || None);
        }
        let mut found = Vec::new();
        let mut of_no_use = Vec::new();
        for unit in 0..units {
            match self.look_at(unit) {
                Ok(Some(disk)) => found.push(disk),
                Ok(None) => log_info!(
                    "USB {NAME} on port {}{}: there is no medium in it; it is asked for one now and then",
                    self.place,
                    self.called(unit)
                ),
                Err(error) => of_no_use.push((unit, error)),
            }
        }
        let is_over = self.is_removed() || !self.line.lock().units.iter().any(|unit| unit.is_removable());
        if of_no_use.len() == units && is_over {
            return Err(of_no_use.swap_remove(0).1);
        }
        of_no_use.into_iter().for_each(|(unit, error)| self.say_why_not(unit, error));
        self.has_begun.store(true, Ordering::Release);
        Ok(found)
    }

    /// How a unit is told from the others in the log, if there are others.
    fn called(&self, unit: usize) -> String {
        match &*self.state.lock() {
            State::Here(disks) if disks.len() > 1 => format!(", unit {}", unit + 1),
            _ => String::new(),
        }
    }

    /// Says in the log why nothing comes of what is in a unit.
    fn say_why_not(&self, unit: usize, error: StorageError) {
        match self.called(unit).as_str() {
            "" => StartError::from(error).log(NAME, self.place),
            // Many devices say that they have more units than there are.
            _ if error == StorageError::NoUnit => {}
            which => log_info!("USB {NAME} on port {}{which} is not used: {error}", self.place),
        }
    }

    /// Looks what is in a unit, and puts it into the list of the disks. Nothing if there is
    /// no medium in it, or if the device was unplugged meanwhile.
    fn look_at(&self, unit: usize) -> Result<Option<DiskRef>, StorageError> {
        let result = UsbDisk::find(&self.line, self.place, unit).and_then(|found| match found {
            Some(found) => self.set_up(unit, found),
            None => Ok(None),
        });
        if result.is_err() {
            self.line.lock().units[unit].is_of_no_use();
        }
        result
    }

    /// Puts a disk that has said what it is into the list of the disks. Nothing if it was
    /// unplugged meanwhile.
    fn set_up(&self, unit: usize, found: UsbDisk) -> Result<Option<DiskRef>, StorageError> {
        let (info, medium) = (found.info(), found.medium());
        let which = self.called(unit);
        let title = format!("{} {} on USB port {}{which}", info.vendor, info.product, self.place);
        let disk = {
            // Whoever takes it out of the list again is kept waiting for as long as that takes.
            let mut state = self.state.lock();
            let State::Here(disks) = &mut *state else {
                return Ok(None);
            };
            let disk = disk::register(title, self.place.for_disk(), found).map_err(StorageError::Sectors)?;
            disks[unit] = Some(disk.clone());
            disk
        };
        self.line.lock().units[unit].is_disk(medium);
        let comma = if which.is_empty() { "" } else { "," };
        log_ok!("Detected USB disk on port {}{which}{comma} as {}", self.place, disk.description());
        log_info!(
            "Disk {}: revision {}, {}{}",
            disk.number(),
            info.revision,
            if info.removable { "removable medium" } else { "fixed medium" },
            if info.is_write_protected { ", write-protected" } else { "" }
        );
        Ok(Some(disk))
    }

    /// The task that looks after the media until the device is pulled out.
    fn watch(&self) {
        self.line.lock().watcher = Some(task::current());
        let units = self.line.lock().units.len();
        let mut paces = vec![Pace::default(); units];
        while !self.is_removed() && !super::is_stopping() {
            let rests = paces.iter_mut().enumerate().filter_map(|(unit, pace)| self.follow(unit, pace)).min();
            // Nothing is left to be asked for: it has said of itself that it has a medium for good.
            let Some(rests) = rests else {
                break;
            };
            // Whoever waits for the end of this has woken it once, maybe in the middle of that.
            if super::is_stopping() {
                break;
            }
            task::wait_timeout(rests);
            for unit in 0..units {
                // Who has the device at the moment hears what it has to say about its media.
                if let Some(mut line) = self.line.try_lock()
                    && line.units[unit].is_removable()
                {
                    let _ = line.ask_whether_ready(unit);
                }
            }
        }
        self.line.lock().watcher = None;
    }

    /// Does what there is to do about a unit. Returns after how many milliseconds it is to be
    /// asked again.
    fn follow(&self, unit: usize, pace: &mut Pace) -> Option<u64> {
        loop {
            let (next, has_medium) = {
                let unit = &mut self.line.lock().units[unit];
                (unit.due(), unit.has_medium())
            };
            if !has_medium {
                // What is put in next has nothing to do with the one before.
                *pace = Pace::default();
            }
            match next {
                Next::Wait => return self.line.lock().units[unit].rests_ms(),
                Next::Lost => {
                    let disk = match &mut *self.state.lock() {
                        State::Here(disks) => disks[unit].take(),
                        State::Removed => return None,
                    };
                    if let Some(disk) = disk {
                        let how = if has_medium { "its medium was changed" } else { "its medium was taken out" };
                        volumes::disk_lost(&disk, how);
                    }
                }
                Next::Look => {
                    let now = time::uptime_ms();
                    if pace.left_ms(now) > 0 {
                        return Some(pace.left_ms(now));
                    }
                    pace.looks(now);
                    match self.look_at(unit) {
                        Ok(Some(disk)) => self.open(disk),
                        // It went while it was being looked at. A reader that says so every time is
                        // not asked faster than any other.
                        Ok(None) => return self.line.lock().units[unit].rests_ms(),
                        Err(_) if self.is_removed() => return None,
                        Err(error) => self.say_why_not(unit, error),
                    }
                }
            }
        }
    }

    /// Has the volumes of a new disk opened. That can take minutes if one has to be checked,
    /// and the other units are looked after meanwhile.
    fn open(&self, disk: DiskRef) {
        let own = disk.clone();
        if super::run_aside("new disk", move || volumes::disk_came(&own)).is_err() {
            volumes::disk_came(&disk);
        }
    }
}
