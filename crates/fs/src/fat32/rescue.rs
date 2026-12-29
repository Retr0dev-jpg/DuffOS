//! What a volume has two copies of, and what is done when the first one is
//! damaged.
//!
//! The boot sector has its copy in the sixth sector behind it, and the FAT is
//! there twice. Both copies are kept by whoever writes to the volume, so a
//! sector that a disk lost, or that was written over, can be put right without
//! a guess. This is all that is put right here; damage to the folders has no
//! second source.
//!
//! # When a second copy is taken
//!
//! A copy can be old, or belong to a volume that was there before. So it is
//! believed only if the rest of the volume speaks for it:
//!
//! * The copy of the boot sector: nothing else has left its mark on the
//!   partition, the FSInfo sector is there, and the FATs begin where the copy
//!   says they do. If that cannot be seen from them, the whole volume was
//!   walked through as with the FAT below.
//! * A FAT other than the first: the whole volume was walked through with it,
//!   and nothing was found that speaks against it. That is more than a check
//!   asks for ([`Walk::is_beyond_doubt`]).
//!
//! Where a request to the disk failed nothing is put right at all: a disk that
//! is dying needs its contents copied, and not one write more.
//!
//! # The order of the writes
//!
//! Everything is read and decided before the first write. Then the boot sector
//! is written, with the mark that the volume has to be checked. If the FAT is
//! to be put right too, it also says from then on that only the good FAT
//! counts, which is a thing every boot sector can say. Only then are the others
//! made equal to it, and the boot sector says at last that all of them count
//! again. After a power cut the volume is as it was, and all this begins once
//! more, or the good copies are the ones that count, and [`Fat32::check`] does
//! the rest: the volume has its mark. Between any two of these steps the cache
//! of the disk is emptied, or they could reach the medium in another order.

use alloc::vec::Vec;

use super::bpb::{self, Geometry};
use super::check::Walk;
use super::table::FatTable;
use super::{Clock, Fat32};
use crate::FsError;
use crate::block::{BlockDevice, BlockError, SECTOR_SIZE};
use crate::probe;
use crate::progress::Progress;

/// What was damaged on a volume, and was taken from the copy there is of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rescue {
    /// The boot sector.
    pub boot_sector: bool,
    /// The first FAT.
    pub fat: bool,
    /// Why the copies could not be put in the place of what was damaged, if
    /// that is so. The volume can be read all the same. What is changed on it
    /// goes to the copies, or nowhere: before the first change there is another
    /// attempt with the boot sector.
    pub not_put_back: Option<FsError>,
}

/// Whether the FATs are where a boot sector says they are.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fats {
    /// The last one begins where it has to, for which all the numbers that
    /// matter must be right, and the first one begins with the same sector.
    Alike,
    /// The last one does, and the first one has another sector there, which can
    /// be the beginning of a FAT as well.
    Different { begins: bool },
    /// The last one does not.
    Elsewhere,
    /// There is only one that counts, or the disk does not say.
    Unknown,
}

impl<D: BlockDevice> Fat32<D> {
    /// Mounts the FAT32 volume on `device`, also if its boot sector or its
    /// first FAT is damaged and the second copy is not. That copy is put in its
    /// place at once, and the result says so. The volume counts as one that was
    /// not unmounted cleanly then ([`Self::was_dirty`]).
    ///
    /// Nothing is written to a volume where nothing of this is damaged, nor to
    /// one where the second copies do not help: that one is refused as
    /// [`Self::mount`] does it.
    pub fn open(mut device: D, clock: Clock) -> Result<(Self, Option<Rescue>), FsError> {
        let mut sector = [0u8; SECTOR_SIZE];
        device.read(0, &mut sector)?;
        let first = bpb::parse(&sector, device.sector_count());
        // Why the volume cannot be mounted as it is, if that is so.
        let error = match &first {
            Ok(geometry) => {
                let mut volume = Self::new(device, geometry.clone(), clock)?;
                let error = match volume.read_label() {
                    Ok(()) => None,
                    Err(error @ FsError::Corrupt(_)) => Some(error),
                    // What the disk can read of it can be saved if the rest is as it should be.
                    // Nothing is put right on a disk that fails.
                    Err(error @ FsError::Disk(BlockError::DeviceError)) => {
                        return match volume.find_fats(&sector) {
                            Fats::Elsewhere | Fats::Different { begins: false } => Err(error),
                            _ => volume.read_label_left().map(|()| (volume, None)),
                        };
                    }
                    Err(error) => return Err(error),
                };
                // Any place on a disk can be taken for a root folder, so that
                // there is one does not say that everything is right.
                let fats = volume.find_fats(&sector);
                if error.is_none() && !matches!(fats, Fats::Elsewhere | Fats::Different { begins: false }) {
                    return Ok((volume, None));
                }
                if fats != Fats::Elsewhere && let Ok((_, rescue)) = volume.use_other_table(0) {
                    volume.read_label()?;
                    return Ok((volume, Some(rescue)));
                }
                device = volume.into_device();
                error
            }
            Err(error) => Some(*error),
        };
        // Wrong numbers can make a boot sector that looks like one, so its copy
        // is asked in every case. One with the same numbers has nothing to add.
        let copy = probe::read_copy_of_fat32(&mut device)?
            .filter(|(_, geometry)| !first.is_ok_and(|first| first.has_places_of(geometry)));
        if let Some((copy, geometry)) = copy {
            match Self::with_copy(device, copy, geometry, clock)? {
                Ok(opened) => return Ok(opened),
                Err(back) => device = back,
            }
        }
        match error {
            Some(error) => Err(error),
            None => Ok((Self::mount(device, clock)?, None)),
        }
    }

    /// Mounts the volume with the copy of its boot sector. If that does not
    /// help the device comes back, with nothing written to it.
    fn with_copy(
        device: D,
        copy: Vec<u8>,
        mut geometry: Geometry,
        clock: Clock,
    ) -> Result<Result<(Self, Option<Rescue>), D>, FsError> {
        // Whether the volume was in use when it was damaged the copy does not
        // know: only the boot sector itself is marked.
        geometry.dirty = true;
        let mut volume = Self::new(device, geometry, clock)?;
        // The first write to the disk is the boot sector.
        volume.flag_set = false;
        let fats = volume.find_fats(&copy);
        if volume.device.failed {
            return Ok(Err(volume.into_device()));
        }
        volume.lost_boot_sector = Some(copy);
        let readable = fats == Fats::Alike
            && match volume.read_label() {
                Ok(()) => true,
                Err(FsError::Corrupt(_)) => false,
                Err(error) => return Err(error),
            };
        if !readable {
            if fats != Fats::Elsewhere && let Ok((_, rescue)) = volume.use_other_table(0) {
                volume.read_label()?;
                return Ok(Ok((volume, Some(Rescue { boot_sector: true, ..rescue }))));
            }
            // There may be one FAT only, or it is the second one that is
            // damaged. Then the folders have to show that everything is where
            // the copy says it is.
            let walk = volume.walk(&mut Progress::new(&mut |_| {}))?;
            if volume.device.failed || walk.report.entries() == 0 || !walk.is_beyond_doubt() {
                return Ok(Err(volume.into_device()));
            }
            volume.read_label()?;
        }
        let put_back = volume.write_state().and_then(|()| Ok(volume.device.flush()?));
        let rescue = Rescue { boot_sector: true, fat: false, not_put_back: put_back.err() };
        Ok(Ok((volume, Some(rescue))))
    }

    /// Looks whether the FATs are where the geometry says they are, which is
    /// what `boot_sector` says.
    fn find_fats(&mut self, boot_sector: &[u8]) -> Fats {
        let Geometry { fat_start, fat_sectors, fat_count, active_fat, .. } = self.geometry;
        if fat_count < 2 || active_fat.is_some() {
            return Fats::Unknown;
        }
        let (mut first, mut last) = ([0u8; SECTOR_SIZE], [0u8; SECTOR_SIZE]);
        let last_start = fat_start + (fat_count as u64 - 1) * fat_sectors;
        let read = self.device.read(fat_start, &mut first).and_then(|()| self.device.read(last_start, &mut last));
        match read {
            Err(_) => Fats::Unknown,
            Ok(()) if !bpb::is_start_of_fat(boot_sector, &last) => Fats::Elsewhere,
            Ok(()) if first == last => Fats::Alike,
            Ok(()) => Fats::Different { begins: bpb::is_start_of_fat(boot_sector, &first) },
        }
    }

    /// Looks for a FAT as [`Self::find_other_table`] does, and puts it in the
    /// place of the others.
    pub(super) fn use_other_table(&mut self, wanted: u32) -> Result<(Walk, Rescue), u32> {
        let walk = self.find_other_table(wanted)?;
        // The hints were made with the FAT that is damaged, or go with it.
        self.free_clusters = None;
        self.next_free = 2;
        self.was_dirty = true;
        self.trusted = false;
        self.lost_fat = true;
        let put_back = self.put_table_back();
        Ok((walk, Rescue { boot_sector: false, fat: true, not_put_back: put_back.err() }))
    }

    /// Looks for a FAT other than the first that leads to `wanted` files and
    /// folders at least and that nothing speaks against. Returns what the walk
    /// has found with it, and it is the one that is read from now on. If there
    /// is none everything stays as it is, and the error is how many files and
    /// folders one of them leads to that has something against it, but no damage.
    /// Nothing is written but what was changed before.
    pub(super) fn find_other_table(&mut self, wanted: u32) -> Result<Walk, u32> {
        // Where one FAT counts nobody has kept the others, and changes that are
        // not on the disk yet belong in every copy.
        if self.geometry.active_fat.is_some() || self.fat.flush(&mut self.device).is_err() {
            return Err(0);
        }
        let mut most = 0;
        for copy in 1..self.geometry.fat_count {
            self.read_table(Some(copy));
            // On a disk that fails nothing is put right, from another copy either.
            let Ok(walk) = self.walk(&mut Progress::new(&mut |_| {})) else {
                break;
            };
            if walk.report.entries() < wanted || !walk.is_beyond_doubt() {
                if walk.report.damage.is_none() {
                    most = most.max(walk.report.entries());
                }
                continue;
            }
            return Ok(walk);
        }
        self.read_table(None);
        Err(most)
    }

    /// Reads the FAT with this number from now on, as if only that one
    /// counted, or all of them.
    pub(super) fn read_table(&mut self, active: Option<u32>) {
        self.geometry.active_fat = active;
        self.fat = FatTable::new(&self.geometry);
        self.chains.clear();
    }

    /// Puts the FAT that is read in the place of the others.
    fn put_table_back(&mut self) -> Result<(), FsError> {
        // The disk does not know yet which one counts. Should it not take that
        // now, it is told before the first change.
        self.flag_unsure = true;
        self.mirror_tables(&mut Progress::new(&mut |_| {})).map(drop)
    }

    /// Makes all FATs equal to the one that is read, and if that one alone
    /// counted, makes all of them count again. Returns how many sectors had to
    /// be written for it.
    pub(super) fn mirror_tables(&mut self, progress: &mut Progress<'_>) -> Result<u64, FsError> {
        if self.geometry.active_fat.is_none() {
            return self.fat.mirror(&mut self.device, progress);
        }
        // Before anything is written to the others it has to be on the medium
        // that they do not count. An earlier attempt at it may have failed.
        self.write_state()?;
        self.device.flush()?;
        let rewritten = self.fat.mirror(&mut self.device, progress)?;
        self.device.flush()?;
        // From here on every change goes to all of them, whether the disk
        // says so yet or not: then it does not matter which is read.
        self.geometry.active_fat = None;
        self.fat.count_all();
        self.flag_unsure = true;
        self.write_state()?;
        self.device.flush()?;
        self.lost_fat = false;
        Ok(rewritten)
    }
}
