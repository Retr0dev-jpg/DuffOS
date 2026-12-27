//! Unlocking the volume of the system, before it is mounted.
//!
//! This comes earlier than nearly everything else a user sees, so little is there: no registry, no
//! list of users, no file with translations. The language and the layout of the keyboard come from
//! the copy of the settings on the EFI partition ([`crate::bootfile`]), which everybody can read, and the
//! words from the kernel itself ([`lang::before_the_volume`]). The keyboard and the mouse are started
//! for the question, those on I2C buses among them. A keyboard by Bluetooth cannot be: the key of its
//! pairing is on the disk, and the question says so where there is an adapter. If the password was made
//! with another layout than the start knows of, there is a button that goes through all of them.
//!
//! The question waits for as long as it takes. Whoever cannot answer it restarts the computer or switches it off.
//! There is no desktop without an answer, and no Command Prompt either.

use alloc::string::{String, ToString};

use duffos_boot::settings::StartSettings;
use duffos_guard::panel::{Answer, Question, Secret as Typed, Verdict};
use duffos_secrets::keyarea::{Kind, Slot};

use super::{LOCK, Locked, Opened, Tries, note_root};
use crate::drivers::framebuffer;
use crate::fs::open::Encryption;
use crate::gui::desktop::guard;
use crate::klog::{log_info, log_ok};
use crate::power::{self, Action};
use crate::start::desktop::start_input;
use crate::sync::Mutex;
use crate::{acpi, bluetooth, lang, settings};

/// What the volume is called where its password is asked for.
pub(super) const THE_DISK: &str = "the disk";

/// What was typed for the volume of the system, here and later.
pub(super) static TRIES: Tries = Tries::new();
/// The user whose slot has opened the disk, and what was typed, until somebody has looked whether
/// that is his password as well.
static UNLOCKED_BY: Mutex<Option<(u16, Typed)>> = Mutex::new("disk-user", None);

/// What has opened the volume.
struct Key {
    typed: Typed,
    kind: Kind,
}

/// Opens the volume of the system: somebody has to type its password, or its recovery key. If it
/// stays closed, the answer is why. Does not come back if the computer is to be restarted or
/// switched off.
pub fn unlock_root(mut locked: Locked, settings: &StartSettings) -> Result<Encryption, String> {
    #[cfg(feature = "test-unlock")]
    let known = test_unlock::open(&mut locked);
    #[cfg(not(feature = "test-unlock"))]
    let known = None;
    let (opened, key) =
        known.or_else(|| ask(&mut locked, settings)).ok_or("it is encrypted and was not unlocked")?;
    let slot = locked.area.slots().find(|(number, _)| *number == opened.slot).map(|(_, slot)| slot);
    // Whose password it was is not said. Whoever reads the log would know from it that somebody has
    // one password for both.
    log_ok!("Unlocked the disk (AES-256-XTS; {})", if key.kind == Kind::RecoveryKey { "recovery key" } else { "password" });
    if let Some(Slot { kind: Kind::Password, user, .. }) = slot
        && user != 0
    {
        *UNLOCKED_BY.lock() = Some((user.into(), key.typed));
    }
    note_root(&opened.encryption);
    *LOCK.lock() = Some(locked);
    Ok(opened.encryption)
}

/// The user whose slot has opened the disk, with what was typed for it. Only once.
pub fn take_user() -> Option<(u16, Typed)> {
    UNLOCKED_BY.lock().take()
}

/// Asks until the volume is open. `None` if nobody can be asked.
fn ask(locked: &mut Locked, settings: &StartSettings) -> Option<(Opened, Key)> {
    let fb = framebuffer::info()?;
    settings::before_the_volume(settings.layout);
    lang::before_the_volume(settings.language);
    start_input(acpi::devices::find_inputs());
    log_info!("The disk is encrypted; waiting for its password");
    let question = Question::Disk { label: locked.label().to_string(), bluetooth_waits: bluetooth::is_waiting() };
    let mut kind = Kind::Password;
    let mut opened = None;
    let answer = guard::run_alone(fb, question.clone(), |answer| match answer {
        Answer::UseRecoveryKey => {
            kind = Kind::RecoveryKey;
            Verdict::Ask(Question::RecoveryKey)
        }
        Answer::UsePassword => {
            kind = Kind::Password;
            Verdict::Ask(question.clone())
        }
        Answer::Password { text, .. } => match TRIES.look_at(locked, THE_DISK, text, kind) {
            Ok(found) => {
                opened = Some((found, Key { typed: text.clone(), kind }));
                Verdict::Taken
            }
            Err(verdict) => verdict,
        },
        _ => Verdict::Taken,
    });
    match answer {
        Answer::Restart => power::shut_down_at_the_lock(Action::Reboot),
        Answer::ShutDown => power::shut_down_at_the_lock(Action::PowerOff),
        _ => opened,
    }
}

/// Test builds only: the password of the volume of the system is in the file with the options
/// on the EFI partition, as `unlock=Password`, or its recovery key as `unlock-key=`. So a
/// scenario that is about what comes after that need not type it.
#[cfg(feature = "test-unlock")]
pub mod test_unlock {
    use super::*;
    use crate::boot::origin::OPTIONS_NAME;
    use crate::klog::log_warn;
    use crate::sync::InitCell;

    const WORDS: [(&str, Kind); 2] = [("unlock=", Kind::Password), ("unlock-key=", Kind::RecoveryKey)];

    static NOTED: InitCell<(Typed, Kind)> = InitCell::new();

    /// Looks for the password in what the file says. Nobody else hears of it: the log shows
    /// only words that it knows.
    pub fn look_into(file: &[u8]) {
        let text = str::from_utf8(file).unwrap_or_default();
        for (word, kind) in WORDS {
            if let Some(found) = text.split_whitespace().find_map(|found| found.strip_prefix(word)) {
                let _ = NOTED.set((Typed::from_text(found), kind));
            }
        }
    }

    /// Opens the volume with it. `None` if there is none, or if it is wrong.
    pub(super) fn open(locked: &mut Locked) -> Option<(Opened, Key)> {
        let (typed, kind) = NOTED.get()?;
        match locked.open(typed, *kind) {
            Ok(opened) => Some((opened, Key { typed: typed.clone(), kind: *kind })),
            Err(_) => {
                log_warn!("Unlocking the disk — what {OPTIONS_NAME} says does not open it");
                None
            }
        }
    }
}
