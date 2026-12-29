//! Encrypted volumes: what is in front of one, and what opens it.
//!
//! Such a volume has a key area ([`duffos_secrets::keyarea`]), one copy of it at the beginning of
//! its partition and one at the end. It has the key of the volume, wrapped once for each password
//! that opens it and once for the recovery key. Between the two lies the volume itself, FAT32 or
//! DuffFS, encrypted from its first byte to its last ([`duffos_crypt`]): whoever has the disk and
//! no password sees how large it is, what it is called, and that DuffOS has made it.
//!
//! [`Locked`] is a volume that nobody has opened. What comes of opening it is an [`Encryption`],
//! with which there is a device like any other ([`crate::fs::open::device`]) that both file systems
//! work on. The key is in the memory as long as one of the two is there, and is wiped with the last.
//!
//! The volume of the system is opened at the start ([`unlock_root`]), others when somebody wants
//! to see what is on them ([`crate::volumes`]).
//!
//! # What this does not do
//!
//! The key is in the memory of a computer that runs, also while the screen is locked. And what
//! is on the disk is hidden, not vouched for: whoever can write to it can put rubbish, or what
//! was there before, in the place of something.

use alloc::sync::{Arc, Weak};

use duffos_crypt::{Encrypted, UNIT, Xts};
use duffos_fs::block::{BlockDevice, BlockError, Partition, SECTOR_SIZE};
use duffos_fs::{FsError, words};
use duffos_guard::delay::Delay;
use duffos_guard::panel::{Secret as Typed, Verdict};
use duffos_lang::{shown, tf, tr};
use duffos_secrets::keyarea::{self, AREA_BYTES, COPIES, KeyArea, KeyAreaError, Kind, VolumeKey};
use duffos_secrets::password::PasswordError;
use duffos_secrets::recovery::{self, BadKey};

use crate::drivers::disk::DiskRef;
use crate::fs::open::Encryption;
use crate::klog::{log_ok, log_warn};
use crate::password::{self, Trouble};
use crate::sync::Mutex;
use crate::time;

/// An encrypted volume that is not open.
pub struct Locked {
    disk: DiskRef,
    /// The number of the partition, for the log.
    partition: u32,
    /// Where it is on the disk, in sectors.
    first: u64,
    sectors: u64,
    area: KeyArea,
}

/// One that was opened.
pub struct Opened {
    pub encryption: Encryption,
    /// The slot of the key area that has opened it.
    slot: usize,
}

/// Why it is still closed.
pub enum NotOpened {
    /// It was not the password, or not the recovery key.
    Wrong,
    /// This is no recovery key, of no volume.
    BadKey(BadKey),
    /// Nobody can say, for there is not the memory it takes to try a password of this volume. It
    /// was made on a computer that has more.
    TooLarge {
        bytes: usize,
        /// Whether there are others, and it was none of those.
        is_guess: bool,
        /// Whether there is a recovery key, which takes less.
        has_key: bool,
    },
    /// Nobody can say.
    Trouble(Trouble),
    /// The volume is not where the key area says.
    Volume(FsError),
}

/// The wrong passwords that were typed since the start, for one volume or for several. Whoever
/// has the disk in his hands can try them on another computer, where nobody makes him wait;
/// this is for the one who stands before the computer.
pub struct Tries(Mutex<Delay>);

impl Tries {
    pub const fn new() -> Self {
        Self(Mutex::new("disk-tries", Delay::NONE))
    }

    /// Tries to open the volume that is called `name` with what was typed. If that does not
    /// work, the answer is what the panel says about it.
    pub fn look_at(&self, locked: &mut Locked, name: &str, typed: &Typed, kind: Kind) -> Result<Opened, Verdict> {
        self.judge(|| locked.open(typed, kind), name, kind)
    }

    /// Looks at something that was typed, and counts what comes of it. While whoever has typed
    /// wrong ones has to wait, nobody looks.
    fn judge<T>(&self, look: impl FnOnce() -> Result<T, NotOpened>, name: &str, kind: Kind) -> Result<T, Verdict> {
        let until_ms = self.0.lock().until_ms();
        if time::uptime_ms() < until_ms {
            return Err(Verdict::Wrong { until_ms });
        }
        let refused = match look() {
            Ok(right) => {
                self.0.lock().right();
                return Ok(right);
            }
            Err(refused) => refused,
        };
        Err(match refused {
            NotOpened::Wrong => {
                let (count, until_ms) = {
                    let mut tries = self.0.lock();
                    tries.wrong(time::uptime_ms());
                    (tries.count(), tries.until_ms())
                };
                let what = if kind == Kind::Password { "password" } else { "recovery key" };
                log_warn!("Unlocking {name} — wrong {what} ({count} in a row)");
                Verdict::Wrong { until_ms }
            }
            // That is no guess: everybody can see that this is no key.
            NotOpened::BadKey(why) => Verdict::Say(match why {
                BadKey::Sign(sign) => tf!("There is no {sign} in a recovery key.", sign = sign),
                BadKey::Length(signs) => tf!("These are {count} letters and digits. A key has 40.", count = signs),
                BadKey::Mistyped => tr("One of the letters and digits is not right.").into(),
            }),
            NotOpened::TooLarge { bytes, is_guess, has_key } => {
                if is_guess {
                    self.0.lock().wrong(time::uptime_ms());
                }
                let mib = bytes.div_ceil(1024 * 1024);
                log_warn!("Unlocking {name} — to try its password takes {mib} MiB of memory, and so much is not free");
                Verdict::Say(if has_key {
                    tf!("To try this password takes {count} MiB of memory, and so much is not free. The recovery key takes less.", count = mib)
                } else {
                    tf!("To try this password takes {count} MiB of memory, and so much is not free. A computer with more memory opens it.", count = mib)
                })
            }
            NotOpened::Trouble(trouble) => {
                log_warn!("Unlocking {name} — {}", trouble.words());
                Verdict::Say(tr(trouble.words()).into())
            }
            NotOpened::Volume(error) => {
                log_warn!("Unlocking {name} — {error}");
                Verdict::Say(tf!("{name} cannot be opened: {error}.", name = name, error = shown(&error)))
            }
        })
    }
}

mod at_start;
mod change;

pub use at_start::{take_user, unlock_root};
pub use change::{create, follow_the_user, set_password, set_recovery_key};
#[cfg(feature = "test-unlock")]
pub use at_start::test_unlock;

/// The cipher with the key of the volume of the system, if that is encrypted. Whoever looks
/// here does not keep it.
static ROOT: Mutex<Option<Weak<Xts>>> = Mutex::new("disk-key", None);

/// The same volume as it lies on the disk, for whoever changes what opens it. Whoever does holds
/// this until it is written.
static LOCK: Mutex<Option<Locked>> = Mutex::new("disk-lock", None);

/// Whether the volume of the system is encrypted.
pub fn is_root_encrypted() -> bool {
    ROOT.lock().is_some()
}

/// The line of the log about the end. The volume of the system is closed by now, and with it
/// the last one should have gone who had its key.
pub fn log_stop() {
    *LOCK.lock() = None;
    match ROOT.lock().take() {
        None => {}
        Some(key) if key.strong_count() == 0 => log_ok!("Forgot the key of the disk"),
        Some(_) => log_warn!("The key of the disk stays in the memory: the volume is still in use"),
    }
}

/// What opens the volume of the system: how many passwords, and whether there is a recovery key.
/// `None` if it is not encrypted.
pub fn root_opens_with() -> Option<(usize, bool)> {
    let lock = LOCK.lock();
    let area = &lock.as_ref()?.area;
    let of = |kind| area.slots().filter(|(_, slot)| slot.kind == kind).count();
    Some((of(Kind::Password), of(Kind::RecoveryKey) > 0))
}

fn note_root(encryption: &Encryption) {
    *ROOT.lock() = Some(Arc::downgrade(&encryption.cipher));
}

/// What an error of the key area is for whoever wants to open the volume.
fn as_volume(error: KeyAreaError) -> FsError {
    match error {
        KeyAreaError::Unknown => FsError::Unsupported(words::KEY_AREA_UNKNOWN),
        _ => FsError::Corrupt(words::KEY_AREA_DAMAGED),
    }
}

impl Locked {
    /// Reads the key area of the volume on these sectors of a disk. One copy that the disk cannot
    /// read is as good as a damaged one: there is the other.
    pub fn read(disk: DiskRef, partition: u32, first: u64, sectors: u64) -> Result<Self, FsError> {
        let mut place = Partition::new(disk.clone(), first, sectors)?;
        let bytes = sectors * SECTOR_SIZE as u64;
        let places = keyarea::places(bytes).ok_or(as_volume(KeyAreaError::NoKeyArea))?;
        let mut copies = [[0; AREA_BYTES]; COPIES];
        let mut failed = None;
        for (copy, at) in copies.iter_mut().zip(places) {
            if let Err(error) = place.read(at / SECTOR_SIZE as u64, copy) {
                copy.fill(0);
                failed = Some(error);
            }
        }
        let [copy_1, copy_2] = &copies;
        let area = KeyArea::read(bytes, copy_1, copy_2).map_err(|error| match (error, failed) {
            // For that one copy is enough. In the other cases the one that cannot be read may be
            // whole.
            (KeyAreaError::Unknown, _) | (_, None) => as_volume(error),
            (_, Some(failed)) => FsError::Disk(failed),
        })?;
        Ok(Self { disk, partition, first, sectors, area })
    }

    /// What the volume is called in front of the encryption.
    pub fn label(&self) -> &str {
        self.area.label()
    }

    /// Opens the volume with what somebody has typed: a password, or the recovery key.
    ///
    /// Each password that opens it is tried, the ones that take the least work first, which takes as
    /// long as that of as many users.
    pub fn open(&mut self, typed: &Typed, kind: Kind) -> Result<Opened, NotOpened> {
        let (slot, key) = self.find_key(typed, kind)?;
        let place = Partition::new(self.disk.clone(), self.first, self.sectors);
        let device = place.and_then(|place| Encrypted::open(place, &key, self.area.data()));
        let device = device.map_err(|error| NotOpened::Volume(error.into()))?;
        log_ok!(
            "Opened encrypted partition {} of disk {} (AES-256-XTS, pieces of {UNIT} bytes)",
            self.partition,
            self.disk.number()
        );
        if self.area.has_to_be_written() {
            self.put_in_order();
        }
        let (first, sectors) = device.place();
        Ok(Opened { encryption: Encryption { cipher: device.cipher(), first, sectors }, slot })
    }

    /// Looks which slot this opens, and what key is in it.
    fn find_key(&self, typed: &Typed, kind: Kind) -> Result<(usize, VolumeKey), NotOpened> {
        let bytes = self.area.memory_needed(kind);
        if bytes == 0 {
            // There is none of this kind.
            return Err(NotOpened::Wrong);
        }
        let area = self.area.clone();
        let tried = match kind {
            Kind::Password => {
                let typed = typed.clone();
                password::with_memory_for_each(move |take| area.open(typed.text().as_bytes(), kind, take))
            }
            Kind::RecoveryKey => {
                let key = recovery::from_text(typed.text()).map_err(NotOpened::BadKey)?;
                password::with_memory_for_each(move |take| area.open(&key[..], kind, take))
            }
        };
        let (found, given) = tried.map_err(NotOpened::Trouble)?;
        found.map_err(|error| match error {
            KeyAreaError::Password(PasswordError::TooLittleMemory) if kind == Kind::Password => {
                let has_key = self.area.slots().any(|(_, slot)| slot.kind == Kind::RecoveryKey);
                NotOpened::TooLarge { bytes, is_guess: given > 0, has_key }
            }
            KeyAreaError::Password(PasswordError::TooLittleMemory) => NotOpened::Trouble(Trouble::NoMemory),
            _ => NotOpened::Wrong,
        })
    }

    /// Writes both copies of the key area again. One of them is damaged, or a change was cut off
    /// between the two, after which a password that was taken away would still open the volume.
    fn put_in_order(&mut self) {
        let number = self.disk.number();
        match self.write_area() {
            Ok(()) => log_ok!(
                "Repaired key area of \"{}\" on disk {number} (its two copies were not the same)",
                self.area.label()
            ),
            Err(error) => log_warn!(
                "Key area of \"{}\" (disk {number}) — its two copies are not the same, and stay so: {error}",
                self.area.label()
            ),
        }
    }

    /// Writes the key area to the disk, one copy after the other.
    fn write_area(&mut self) -> Result<(), BlockError> {
        let mut place = Partition::new(self.disk.clone(), self.first, self.sectors)?;
        self.area.write(|at, copy| {
            place.write(at / SECTOR_SIZE as u64, copy)?;
            place.flush()
        })
    }
}
