//! What opens an encrypted disk: made for a new one, and changed for that of the system.
//!
//! No program ever sees the password. Whoever installs the system gets the key that everything
//! is encrypted with ([`create`]), because it writes all of it; no other program gets that. The
//! recovery key is made and shown by a program, which hands it on: the one before the screen is
//! to write it down, so it is no secret from what shows it.
//!
//! The key of the disk stays the same whatever changes. Only the slots of the key area become
//! others, and the area is written to both of its places, one after the other: at every moment
//! what opened the disk before opens it, or what is to open it afterwards. Whoever has a copy of
//! the disk from before a change opens that one as before.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use core::fmt;

use duffos_abi::Error;
use duffos_desk::notices::Kind as Notice;
use duffos_fs::FsError;
use duffos_fs::block::BlockError;
use duffos_guard::panel::{Answer, Question, Secret as Typed, Verdict, Whose};
use duffos_lang::{Say, Speaker, say, tr};
use duffos_secrets::keyarea::{AREA_BYTES, KeyArea, KeyAreaError, Kind, SLOT_RANDOM, SLOTS, Slot, VolumeKey};
use duffos_secrets::password::STEPS;
use duffos_secrets::recovery::{self, KEY_BYTES};
use duffos_secrets::Secret;

use super::at_start::{THE_DISK, TRIES};
use super::{LOCK, Locked, NotOpened, is_root_encrypted};
use crate::gui::desktop::{self, Notification, guard};
use crate::klog::{log_ok, log_warn};
use crate::password::{self, Trouble};
use crate::user::Process;
use crate::user::syscall::failed;
use crate::{fs, random, rights};

/// What a new volume of the system is called in front of its encryption.
const LABEL: &str = "DuffOS";
/// The number that the first user of a computer gets. The password of a new disk is his: if he
/// signs in with the same one, he types it once.
const FIRST_USER: u8 = 1;
/// How long to wait for random numbers, if there is nothing yet to make them from.
const RANDOM_WAIT_MS: u64 = 3_000;

/// What an administrator is asked for.
enum Wish {
    Password,
    RecoveryKey,
}

impl Say for Wish {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            Wish::Password => say!(to, "Change the password of the disk"),
            Wish::RecoveryKey => say!(to, "Make a new recovery key for the disk"),
        }
    }
}

/// What is to open the disk.
#[derive(Clone)]
enum Opener {
    Password(Typed),
    RecoveryKey(Arc<Secret<KEY_BYTES>>),
}

/// Why what opens the disk stays what it was.
enum NotDone {
    Trouble(Trouble),
    Area(KeyAreaError),
    Disk(BlockError),
}

/// The key area with one more slot.
fn with_one_more(area: &KeyArea, opener: Opener, user: u8, name: &str, key: &VolumeKey) -> Result<KeyArea, NotDone> {
    let (kind, strength) = match opener {
        Opener::Password(_) => (Kind::Password, password::strength_for_disk()),
        // Nobody guesses that one, however little work it makes.
        Opener::RecoveryKey(_) => (Kind::RecoveryKey, STEPS[STEPS.len() - 1]),
    };
    let mut random = [0; SLOT_RANDOM];
    random::fill(&mut random);
    let mut theirs = VolumeKey::empty();
    theirs.copy_from_slice(&key[..]);
    let (mut area, name) = (area.clone(), String::from(name));
    let added = password::with_memory(strength.memory_bytes(), move |memory| {
        let secret = match &opener {
            Opener::Password(typed) => typed.text().as_bytes(),
            Opener::RecoveryKey(key) => &key[..],
        };
        area.add(Slot { kind, user, name: &name }, secret, &theirs, &random, strength, memory).map(|_| area)
    });
    added.map_err(NotDone::Trouble)?.map_err(NotDone::Area)
}

/// What the panel says if there is not enough of something.
fn trouble_in_words(not_done: &NotDone) -> Verdict {
    let trouble = match not_done {
        NotDone::Trouble(trouble) => *trouble,
        // The strength is one of those there are, and it has the memory it asks for.
        NotDone::Area(_) | NotDone::Disk(_) => Trouble::NoMemory,
    };
    Verdict::Say(tr(trouble.words()).into())
}

/// The one who was asked has left the question, or the program was ended.
fn cancelled(process: &Process) -> Error {
    if process.is_killed() { Error::Interrupted } else { Error::Cancelled }
}

/// Makes the lock of a new volume in a partition of `bytes` bytes, which `recovery_key` opens as
/// well: the guard asks for its password. The answer is the key of the volume, and the bytes that
/// are to be written in front of it and behind it. Nothing is on a disk yet.
pub fn create(process: &Process, bytes: u64, recovery_key: &str) -> Result<(VolumeKey, Box<[u8]>), Error> {
    rights::administrator(process)?;
    let recovery_key = recovery::from_text(recovery_key).map_err(|_| Error::BadText)?;
    if !random::wait_until_ready(RANDOM_WAIT_MS, &|| process.is_killed()) {
        return Err(Error::TimedOut);
    }
    let (mut volume, mut key) = ([0; 16], VolumeKey::empty());
    random::fill(&mut volume);
    random::fill(&mut key[..]);
    let mut area = KeyArea::new(volume, bytes).map_err(|_| Error::BadArgument)?;
    area.set_label(LABEL);
    let mut area = with_one_more(&area, Opener::RecoveryKey(Arc::new(recovery_key)), 0, "", &key)
        .map_err(|_| Error::NoMemory)?;

    let mut is_made = false;
    guard::ask(Question::NewPassword { whose: Whose::Disk, old: false }, &|| process.is_killed(), |answer| {
        let Answer::NewPassword { new, .. } = answer else {
            return Verdict::Taken;
        };
        match with_one_more(&area, Opener::Password(new.clone()), FIRST_USER, "", &key) {
            Ok(done) => {
                (area, is_made) = (done, true);
                Verdict::Taken
            }
            Err(not_done) => trouble_in_words(&not_done),
        }
    });
    if !is_made {
        return Err(cancelled(process));
    }
    let mut copy = vec![0; AREA_BYTES].into_boxed_slice();
    // It goes to no disk here, so nothing can fail.
    let _ = area.write(|_, bytes| {
        copy.copy_from_slice(bytes);
        Ok::<(), Error>(())
    });
    log_ok!("Made the lock of a new disk (AES-256-XTS; a password and a recovery key open it)");
    Ok((key, copy))
}

impl Locked {
    /// Looks whether this opens the disk: its password, or its recovery key, which nobody takes for
    /// a password. The answer has the slot if it was the password.
    fn look_at(&self, typed: &Typed) -> Result<(Option<usize>, VolumeKey), Verdict> {
        if recovery::from_text(typed.text()).is_ok()
            && let Ok((_, key)) = self.find_key(typed, Kind::RecoveryKey)
        {
            return Ok((None, key));
        }
        let found = TRIES.judge(|| self.find_key(typed, Kind::Password), THE_DISK, Kind::Password)?;
        Ok((Some(found.0), found.1))
    }

    /// The slot that something new takes the place of.
    fn first_of(&self, kind: Kind) -> Option<usize> {
        self.area.slots().find(|(_, slot)| slot.kind == kind).map(|(number, _)| number)
    }

    /// Has something else open the disk in the place of what is in the slot `old`, and writes that
    /// to the disk.
    fn replace(&mut self, old: Option<usize>, opener: Opener, key: &VolumeKey) -> Result<(), NotDone> {
        let slot = old.and_then(|old| self.area.slots().find(|(number, _)| *number == old));
        let (user, name) = slot.map_or((0, String::new()), |(_, slot)| (slot.user, String::from(slot.name)));
        let area = match with_one_more(&self.area, opener.clone(), user, &name, key) {
            Ok(mut area) => {
                if let Some(old) = old {
                    area.remove(old).map_err(NotDone::Area)?;
                }
                area
            }
            // Then the old one goes first. The disk hears of nothing but the end.
            Err(NotDone::Area(KeyAreaError::Full)) if let Some(old) = old => {
                let mut area = self.area.clone();
                area.remove(old).map_err(NotDone::Area)?;
                with_one_more(&area, opener, user, &name, key)?
            }
            Err(not_done) => return Err(not_done),
        };
        self.area = area;
        self.write_area().map_err(|error| {
            // Which of the two is on the disk now only the disk can say.
            if let Ok(there) = Self::read(self.disk.clone(), self.partition, self.first, self.sectors) {
                *self = there;
            }
            NotDone::Disk(error)
        })
    }
}

/// Has the guard ask something, and changes what opens the disk if the answer does. `change` gets
/// the answer; `None` if it is not one to this question.
fn ask_and_change(
    process: &Process,
    wish: &Wish,
    question: Question,
    mut change: impl FnMut(&mut Locked, &Answer) -> Option<Result<Result<(), NotDone>, Verdict>>,
) -> Result<(), Error> {
    if !is_root_encrypted() {
        return Err(Error::NotOffered);
    }
    // Before anybody types a password for nothing.
    if LOCK.lock().as_ref().is_some_and(|locked| locked.disk.is_write_protected()) {
        return Err(failed(process, fs::WRITE_PROTECTED));
    }
    rights::allow_for_users(process, wish)?;
    let mut result = Err(cancelled(process));
    guard::ask(question, &|| process.is_killed(), |answer| {
        let mut lock = LOCK.lock();
        match lock.as_mut().and_then(|locked| change(locked, answer)) {
            None => Verdict::Taken,
            Some(Err(verdict)) => verdict,
            Some(Ok(Ok(()))) => {
                result = Ok(());
                Verdict::Taken
            }
            Some(Ok(Err(NotDone::Disk(error)))) => {
                log_warn!("Lock of the disk — {error}; it may be the old one or the new one that opens it");
                result = Err(failed(process, FsError::Disk(error)));
                Verdict::Taken
            }
            Some(Ok(Err(not_done))) => trouble_in_words(&not_done),
        }
    });
    result.map_err(|error| if process.is_killed() { Error::Interrupted } else { error })
}

/// Gives the disk of the system another password, which somebody types who knows the one there is,
/// or has the recovery key.
pub fn set_password(process: &Process) -> Result<(), Error> {
    let question = Question::NewPassword { whose: Whose::Disk, old: true };
    ask_and_change(process, &Wish::Password, question, |locked, answer| {
        let Answer::NewPassword { old: Some(old), new } = answer else {
            return None;
        };
        Some(locked.look_at(old).map(|(slot, key)| {
            let old = slot.or_else(|| locked.first_of(Kind::Password));
            locked.replace(old, Opener::Password(new.clone()), &key)
        }))
    })?;
    log_ok!("Changed the password of the disk");
    Ok(())
}

/// Has `text` open the disk of the system in the place of the recovery key there is.
pub fn set_recovery_key(process: &Process, text: &str) -> Result<(), Error> {
    let new = Opener::RecoveryKey(Arc::new(recovery::from_text(text).map_err(|_| Error::BadText)?));
    ask_and_change(process, &Wish::RecoveryKey, Question::NewRecoveryKey, |locked, answer| {
        let Answer::Password { text, .. } = answer else {
            return None;
        };
        Some(locked.look_at(text).map(|(_, key)| locked.replace(locked.first_of(Kind::RecoveryKey), new.clone(), &key)))
    })?;
    log_ok!("Changed the recovery key of the disk");
    Ok(())
}

/// The user `number` has another password for signing in. If the old one was that of the disk as
/// well, and stands there for him, the new one opens the disk from now on: he goes on typing one
/// password, and once.
pub fn follow_the_user(number: u16, old: &Typed, new: &Typed) {
    let mut lock = LOCK.lock();
    let Some(locked) = lock.as_mut().filter(|_| !new.text().is_empty()) else {
        return;
    };
    // Whether it is, only the disk can say, and that is work.
    let is_his = |slot: usize| locked.area.slots().any(|(place, about)| place == slot && u16::from(about.user) == number);
    let done = match locked.find_key(old, Kind::Password) {
        Ok((slot, key)) if is_his(slot) => locked.replace(Some(slot), Opener::Password(new.clone()), &key),
        Err(NotOpened::TooLarge { .. } | NotOpened::Trouble(_)) if (0..SLOTS).any(is_his) => {
            Err(NotDone::Trouble(Trouble::NoMemory))
        }
        _ => return,
    };
    drop(lock);
    let what_opens_it = match done {
        // As if somebody had changed it by itself: that the two are one is nobody else's business.
        Ok(()) => return log_ok!("Changed the password of the disk"),
        Err(NotDone::Disk(error)) => {
            log_warn!("Lock of the disk — {error}; it may be the old password or the new one that opens it");
            tr("Your old password or the new one opens the disk now. Keep both, and change it in Settings, Encryption.")
        }
        Err(_) => {
            log_warn!("Lock of the disk — there was not enough memory to change it; it stays as it was");
            tr("The disk still opens with the password it had. Change it in Settings, Encryption.")
        }
    };
    // His own is another one already, and he would find this out at the next start.
    let title = tr("The password of the disk was not changed with yours");
    desktop::notify_as(Notice::Problem, Notification { title, text: what_opens_it });
}
