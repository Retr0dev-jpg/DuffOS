//! Volumes that were closed so that a program can write to their disk by itself.
//!
//! A program that takes a part of a disk for itself ([`crate::user`]) gets it only if no volume
//! there is open, and has the ones that are in the way closed ([`make_room`]). Which ones these
//! were is kept here and not by the program, for it can end at any moment, and it is no fault of
//! the user's then that his stick is closed. When nobody has their places any more they are opened
//! again ([`open_again`]):
//!
//! * not while another program has claimed some of the same place since. Then it is up to what
//!   that one does;
//! * not if something was written to the volume itself. What is there now is what the program has
//!   made of it, and if it has come to its end it knows best what to do with that. If it has
//!   ended in the middle of it the user is told, and can still open what is left. A disk that is
//!   write-protected has taken nothing of it, whatever was tried;
//! * if something was written beside it, for example to the table of the partitions, only if it is
//!   still there;
//! * not after its disk was pulled out, or during the shutdown.
//!
//! An encrypted volume is opened with the key that it was open with, which is kept here for as long. It
//! is forgotten when the user signs out who has said the password ([`super::lock_all`]).

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use duffos_desk::notices::Kind;
use duffos_fs::FsError;
use duffos_lang::{Name, shown, tf};

use super::{LOOKING, TABLE, Volume, look_at, on, open_volume};
use crate::drivers::disk::{DiskRef, InUse};
use crate::fs;
use crate::fs::open::Encryption;
use crate::gui::desktop::{self, Notification};
use crate::klog::{log_info, log_warn};
use crate::user::files;

/// A volume that was closed for a program.
pub(super) struct Parked {
    disk: DiskRef,
    first: u64,
    sectors: u64,
    name: String,
    /// What it is read with, if it is encrypted. `None` as well once nobody is to open it any more
    /// without its password.
    key: Option<Encryption>,
    /// Somebody has written to it since, or has tried to.
    is_written: bool,
}

/// The place of a volume that is about to be opened.
pub struct Ready {
    /// How it is encrypted, if it is and somebody has said its password.
    pub encryption: Option<Encryption>,
    /// It is nobody else's from here on.
    pub in_use: InUse,
    /// How many had signed out by the time that somebody has said the password. It is worth nothing
    /// once he has gone himself.
    pub sign_outs: u64,
}

impl Parked {
    pub(super) fn is_on(&self, disk: &DiskRef) -> bool {
        self.disk.serial() == disk.serial()
    }

    pub(super) fn is_place_of(&self, volume: &Volume) -> bool {
        self.is_on(&volume.disk) && self.first == volume.part.first
    }

    pub(super) fn forget_key(&mut self) {
        self.key = None;
    }

    fn has_some_of(&self, first: u64, sectors: u64) -> bool {
        self.first < first + sectors && first < self.first + self.sectors
    }
}

/// Why a volume stays open that is in the way.
pub struct StaysOpen {
    pub error: FsError,
    /// The program that has a file on it open, if that is why.
    pub program: Option<String>,
}

impl From<FsError> for StaysOpen {
    fn from(error: FsError) -> Self {
        Self { error, program: None }
    }
}

/// Closes the volumes that have some of these sectors, for a program that wants to write there by
/// itself. If one of them cannot be closed, those before it are: whoever calls this and does not
/// get the sectors has them opened again.
pub fn make_room(disk: &DiskRef, first: u64, sectors: u64) -> Result<(), StaysOpen> {
    for volume in on(disk) {
        let part = &volume.part;
        if !volume.is_held() || first >= part.first + part.sectors || part.first >= first + sectors {
            continue;
        }
        let mut mounted = volume.take()?;
        // Whoever opens a file has the volume locked, too.
        if let Some(program) = files::open_on(volume.id) {
            return Err(StaysOpen { error: FsError::InUse, program: Some(program) });
        }
        let Some(open) = &*mounted else {
            continue;
        };
        let key = open.encryption.clone();
        volume.close(&mut mounted, false)?;
        // Before anybody else can have the volume, or can close it because the user has gone.
        let mut table = TABLE.lock();
        if !table.is_over {
            table.parked.push(Parked {
                disk: disk.clone(),
                first: part.first,
                sectors: part.sectors,
                name: volume.name.clone(),
                key,
                is_written: false,
            });
        }
        drop(table);
        drop(mounted);
        volume.forget_report();
    }
    fs::note_change();
    Ok(())
}

/// Somebody is about to write to these sectors.
pub fn is_written_to(disk: &DiskRef, first: u64, sectors: u64) {
    for parked in TABLE.lock().parked.iter_mut().filter(|parked| parked.is_on(disk)) {
        parked.is_written |= parked.has_some_of(first, sectors);
    }
}

/// Opens the volumes of a disk again that were closed for a program and are in nobody's way any
/// more: somebody has given back a part of the disk. `ended` is what the program is called that had it,
/// if it has not done that itself but has ended.
pub fn open_again(disk: &DiskRef, ended: Option<&str>) {
    let places: Vec<_> = {
        let table = TABLE.lock();
        table.parked.iter().filter(|parked| parked.is_on(disk)).map(|parked| (parked.first, parked.sectors)).collect()
    };
    for (first, sectors) in places {
        // Another program has it. When that one gives it back this is asked once more.
        let Some(in_use) = disk.set_in_use(first, sectors) else {
            continue;
        };
        let (parked, sign_outs) = {
            let mut table = TABLE.lock();
            let place = table.parked.iter().position(|parked| parked.is_on(disk) && parked.first == first);
            // Somebody else was quicker, or it is not to be opened any more.
            let Some(place) = place else {
                continue;
            };
            (table.parked.swap_remove(place), table.sign_outs)
        };
        open(&parked, in_use, sign_outs, ended);
    }
}

fn open(parked: &Parked, in_use: InUse, sign_outs: u64, ended: Option<&str>) {
    let (disk, name) = (&parked.disk, &parked.name);
    // The program may have divided the disk anew. One that is write-protected is as it was, whatever
    // was tried.
    let found = if parked.is_written && !disk.is_write_protected() {
        None
    } else {
        let _turn = LOOKING.lock();
        let _ = look_at(disk);
        let is_it = |volume: &Arc<Volume>| parked.is_place_of(volume) && volume.part.sectors == parked.sectors;
        on(disk).into_iter().find(|volume| is_it(volume) && volume.is_for_files())
    };
    if disk.is_gone() {
        return;
    }
    let Some(volume) = found else {
        if let Some(program) = ended {
            log_warn!("Volume {name} stays closed: {program} has ended while it was changing disk {}", disk.number());
            desktop::notify_as(Kind::Problem, Notification {
                title: &tf!("{name} stays closed", name = name),
                text: &tf!(
                    "{program} has ended while it was changing the disk. What is on it may be damaged.",
                    program = shown(&Name(program))
                ),
            });
        }
        return;
    };
    match open_volume(&volume, Some(Ready { encryption: parked.key.clone(), in_use, sign_outs })) {
        Ok(()) => {}
        Err(FsError::Locked) => {
            log_info!("{} is encrypted, and whoever has opened it has signed out; it stays closed", volume.path());
        }
        Err(_) if disk.is_gone() || TABLE.lock().is_over => {}
        Err(error) => volume.tell_that_it_stays_closed(&error),
    }
}
