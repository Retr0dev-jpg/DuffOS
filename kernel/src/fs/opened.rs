//! The files that programs have open.
//!
//! No file system knows of them ([`duffos_fs::opened`]): what is open is a path that stays
//! what it is. So whoever is about to remove something, to give it another name or to put a
//! file in its place asks here first ([`may_go`]), and whoever is about to close or repair a
//! volume as well ([`on`]). All of them ask with the volume locked, and a file is opened with
//! the volume locked, so nothing comes in between.
//!
//! Whether a program may use the file was asked when it was opened ([`Files::open`]). What
//! [`Opened`] does is not asked for again, whoever is signed in by then and whatever has become
//! of the rights of the file.
//!
//! [`Files::open`]: super::Files::open

use alloc::string::String;
use core::ops::Range;

use duffos_fs::opened::{Keep, Left, LockError, OpenFiles, Program, real_path};
use duffos_fs::{FsError, Metadata, VolumeKind, WriteMode};

use super::{AnyVolume, modifying, reading, sync_at};
use crate::klog::log_warn;
use crate::sync::Mutex;
use crate::user::telling::{self, About};
use crate::volumes::{self, At, PULLED_OUT};

static OPEN: Mutex<OpenFiles> = Mutex::new("open-files", OpenFiles::new());

/// What a file is opened for.
#[derive(Debug, Clone, Copy)]
pub struct How {
    pub reads: bool,
    pub writes: bool,
    /// It is made if it is not there.
    pub makes: Option<Make>,
    /// What is in it is thrown away.
    pub empties: bool,
    /// It is removed when nobody has it open any more.
    pub passes: bool,
}

/// How a file is made that is opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Make {
    /// One that is there is opened.
    IfMissing,
    /// One that is there is in the way.
    New,
}

/// A file that a program has opened, until this is dropped.
pub struct Opened {
    /// The number of the volume; 0 is the root.
    volume: u32,
    /// Where it is on that volume.
    path: String,
    /// The number of the file, as long as anybody has it open.
    number: u64,
    /// The number of the program.
    program: u32,
}

/// Fails if somebody has the file at `path` open on the volume with the number `on`, or one that
/// is in the folder there. For whoever has the volume locked.
pub fn may_go(volume: &mut AnyVolume, on: u32, path: &str) -> Result<(), FsError> {
    // Mostly nothing is open.
    if OPEN.lock().who_is_on(on).is_none() {
        return Ok(());
    }
    let path = real_path(volume, path)?;
    if OPEN.lock().who_has(on, &path).is_some() { Err(FsError::InUse) } else { Ok(()) }
}

/// The name of the program that has the thing at `path`, or something in it, open, for the
/// program with the number `asker`, which was in its way. Nobody is as long as the volume is
/// being checked: then that is why it is in use.
pub fn who_has(path: &str, asker: u32) -> Option<String> {
    let at = volumes::find(path);
    let (on, inside) = match &at {
        At::Volume(volume, _) if volume.is_busy() => return None,
        At::Volume(volume, inside) => (volume.id(), inside.as_str()),
        _ => (0, path),
    };
    OPEN.lock().who_is_in_the_way(on, inside, asker).map(String::from)
}

/// The name of a program that has a file open on the volume with this number.
pub fn on(volume: u32) -> Option<String> {
    OPEN.lock().who_is_on(volume).map(String::from)
}

/// Fails if another program keeps some of these bytes for itself. Nobody keeps the system from
/// anything.
pub fn ask(
    volume: &mut AnyVolume,
    on: u32,
    path: &str,
    by: Option<Program<'_>>,
    bytes: Range<u64>,
    writes: bool,
) -> Result<(), FsError> {
    let Some(program) = by.filter(|_| OPEN.lock().has_locks()) else {
        return Ok(());
    };
    let path = real_path(volume, path)?;
    OPEN.lock().ask(on, &path, program.number, bytes, writes)
}

/// The same for who is about to write a file anew, or to add to its end.
pub fn ask_to_write(
    volume: &mut AnyVolume,
    on: u32,
    path: &str,
    by: Option<Program<'_>>,
    mode: WriteMode,
) -> Result<(), FsError> {
    if by.is_none() || !OPEN.lock().has_locks() {
        return Ok(());
    }
    let first = match mode {
        WriteMode::Replace => 0,
        WriteMode::Append => match volume.metadata(path) {
            Err(FsError::NotFound) => return Ok(()),
            found => found?.size,
        },
    };
    ask(volume, on, path, by, first..u64::MAX, true)
}

impl Opened {
    /// Notes that a program has opened a file on the volume with the number `on`. For
    /// [`super::Files::open`], which has it locked.
    pub(super) fn enter(
        volume: &mut AnyVolume,
        on: u32,
        path: &str,
        program: Program<'_>,
        how: &How,
    ) -> Result<Self, FsError> {
        let path = real_path(volume, path)?;
        let number = OPEN.lock().enter(on, &path, program, how.passes)?;
        Ok(Self { volume: on, path, number, program: program.number })
    }

    /// The same file for another program, which is given it by the one that has it. What it is allowed
    /// to do with it was asked when the file was opened.
    pub fn for_another(&self, program: Program<'_>) -> Result<Self, FsError> {
        OPEN.lock().enter_too(self.number, program)?;
        Ok(Self { volume: self.volume, path: self.path.clone(), number: self.number, program: program.number })
    }

    /// The number of the volume it is on.
    pub fn volume(&self) -> u32 {
        self.volume
    }

    /// The number of the file.
    pub fn number(&self) -> u64 {
        self.number
    }

    /// The name of the program that has it open as well, for the one with the number `asker`,
    /// which was in its way. As with [`who_has`], a check is nobody's fault.
    pub fn who_has(&self, asker: u32) -> Option<String> {
        if matches!(self.at(), At::Volume(volume, _) if volume.is_busy()) {
            return None;
        }
        OPEN.lock().who_is_in_the_way(self.volume, &self.path, asker).map(String::from)
    }

    /// Where it is now. Its volume can only be gone with its disk.
    fn at(&self) -> At {
        volumes::at(self.volume, &self.path)
    }

    pub fn metadata(&self) -> Result<Metadata, FsError> {
        reading(self.at(), &self.path, |volume, path| volume.metadata(path))
    }

    /// Reads for the program with this number; returns the number of bytes read.
    pub fn read_at(&self, by: u32, offset: u64, buffer: &mut [u8]) -> Result<usize, FsError> {
        let bytes = offset..offset.saturating_add(buffer.len() as u64);
        reading(self.at(), &self.path, |volume, path| {
            OPEN.lock().ask(self.volume, path, by, bytes, false)?;
            volume.read_at(path, offset, buffer)
        })
    }

    /// Writes at a place of the file, for the program with this number. If the file ends more
    /// than `most_gap` bytes in front of that place nothing happens, and it is
    /// [`FsError::BeyondEnd`].
    pub fn write_at(&self, by: u32, offset: u64, data: &[u8], most_gap: u64) -> Result<(), FsError> {
        let bytes = offset..offset.saturating_add(data.len() as u64);
        modifying(self.at(), &self.path, |volume, path| {
            OPEN.lock().ask(self.volume, path, by, bytes, true)?;
            volume.write_near(path, offset, data, most_gap)
        })
    }

    /// Writes to its end, wherever that is. Returns where it is afterwards.
    pub fn append(&self, by: u32, data: &[u8]) -> Result<u64, FsError> {
        let mut end = 0;
        modifying(self.at(), &self.path, |volume, path| {
            let size = volume.metadata(path)?.size;
            end = size + data.len() as u64;
            OPEN.lock().ask(self.volume, path, by, size..end, true)?;
            volume.write(path, data, WriteMode::Append)
        })?;
        Ok(end)
    }

    /// Gives it another length, if it has the length `from` now. Returns whether it had.
    pub fn set_len(&self, by: u32, from: u64, to: u64) -> Result<bool, FsError> {
        let mut had = false;
        modifying(self.at(), &self.path, |volume, path| {
            had = volume.metadata(path)?.size == from;
            if !had {
                return Ok(());
            }
            OPEN.lock().ask(self.volume, path, by, from.min(to)..from.max(to), true)?;
            volume.set_len(path, to)
        })?;
        Ok(had)
    }

    /// Fails if a file of this size cannot be on its volume, or if there is no room for
    /// `more` bytes there.
    pub fn has_room(&self, size: u64, more: u64) -> Result<(), FsError> {
        reading(self.at(), &self.path, |volume, _| {
            if volume.kind() == VolumeKind::Fat32 && size > u32::MAX.into() {
                return Err(FsError::FileTooLarge);
            }
            let info = volume.info()?;
            // Some of it may still go into the last piece that the file has.
            if more > info.free_bytes + u64::from(info.cluster_bytes) { Err(FsError::NoSpace) } else { Ok(()) }
        })
    }

    /// Puts it on the medium, with everything else that was changed on its volume.
    pub fn sync(&self) -> Result<(), FsError> {
        sync_at(self.at())
    }

    /// Keeps other programs than the one with this number from a part of it, or gives the part
    /// back.
    pub fn lock(&self, by: u32, bytes: Range<u64>, keep: Option<Keep>) -> Result<(), LockError> {
        OPEN.lock().lock(self.number, by, bytes, keep)
    }
}

impl Drop for Opened {
    /// Closes it. That is never done with a volume locked.
    fn drop(&mut self) {
        let left = OPEN.lock().leave(self.number, self.program);
        if left == Left::Closed {
            return;
        }
        let removed = modifying(self.at(), &self.path, |volume, path| {
            // Somebody may have opened it in this moment, and closes it later.
            if OPEN.lock().may_be_removed(self.number) { volume.remove(path) } else { Ok(()) }
        });
        if let Err(error) = removed {
            // The volume may not even have been asked.
            OPEN.lock().may_be_removed(self.number);
            if error != PULLED_OUT {
                // On a volume that can only be read a program can bring this about in a loop.
                telling::caller_tells(About::Files, || {
                    log_warn!("A file that was to be removed as soon as it is closed is still there: {error}");
                });
            }
        }
    }
}
