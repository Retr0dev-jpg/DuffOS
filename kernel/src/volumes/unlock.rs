//! Opening an encrypted volume: somebody has to say its password.

use duffos_fs::FsError;
use duffos_guard::panel::{Answer, Question, Verdict};
use duffos_secrets::keyarea::Kind;

use super::{PULLED_OUT, by_id, open_volume};
use crate::disklock::{Locked, Tries};
use crate::drivers::disk::InUse;
use crate::fs::open::Encryption;
use crate::gui::desktop::guard;

/// The wrong passwords of all volumes but that of the system. There are no more tries for
/// having two of them.
static TRIES: Tries = Tries::new();

/// A volume that somebody has said the password of.
pub struct Unlocked {
    pub encryption: Encryption,
    /// The place on its disk. It is nobody else's from the question on.
    pub in_use: InUse,
}

/// Has the guard ask for the password of a volume, or for its recovery key, and opens it. The
/// answer is whether it is open: it stays closed if nobody wants that any more, or if `stop`
/// says so.
///
/// Whoever wants the same volume opened meanwhile hears that it is in use.
pub fn unlock(id: u32, stop: &dyn Fn() -> bool) -> Result<bool, FsError> {
    let volume = by_id(id)?;
    let in_use = volume.claim()?;
    let part = &volume.part;
    let mut locked = Locked::read(volume.disk.clone(), part.partition, part.first, part.sectors)?;
    let question = |kind| Question::Volume { name: volume.name.clone(), by_key: kind == Kind::RecoveryKey };
    let (mut kind, mut opened) = (Kind::Password, None);
    guard::ask(question(kind), &|| stop() || volume.disk.is_gone(), |answer| match answer {
        Answer::UseRecoveryKey | Answer::UsePassword => {
            kind = if *answer == Answer::UsePassword { Kind::Password } else { Kind::RecoveryKey };
            Verdict::Ask(question(kind))
        }
        Answer::Password { text, .. } => match TRIES.look_at(&mut locked, &volume.name, text, kind) {
            Ok(found) => {
                opened = Some(found.encryption);
                Verdict::Taken
            }
            Err(verdict) => verdict,
        },
        _ => Verdict::Taken,
    });
    if volume.disk.is_gone() {
        return Err(PULLED_OUT);
    }
    // Whoever has typed the password may have gone while it was looked at.
    let Some(encryption) = opened.filter(|_| !stop()) else {
        return Ok(false);
    };
    open_volume(&volume, Some(Unlocked { encryption, in_use }))?;
    Ok(true)
}
