//! Taking an update from the file it comes in, `DuffOS-0.8.0.dsu`.
//!
//! What such a file is, who may have made it and how it gets to the volume is in
//! [`duffos_pack::system`]; [`super::enter`] has the next start try it.

use alloc::string::String;
use core::fmt;

use duffos_boot::signature;
use duffos_lang::{Say, Speaker, say, t};
pub use duffos_pack::system::{ENDING, Refusal, Stage, has_signature};
use duffos_pack::PackError;
use duffos_pack::keys::Keyring;
use duffos_pack::system::{self as pack, Halt, Head, Known, Updater};
use duffos_pack::versions::KERNEL_FILE;

use super::{Doubt, NotEntered, enter_on, on_a_sound_esp};
use crate::packages::{Failure, Here, failed, read_whole};
use crate::{boot, env, fs, system};

/// An update that can be taken, and what it costs.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Update {
    pub update: pack::Update,
    /// The version one could go back to until now, whose kernel has to make room.
    pub gives_up: Option<String>,
    /// Why the computer may not start its kernel, with Secure Boot.
    pub doubt: Option<Doubt>,
}

/// Why an update was not taken. The text reads on after a colon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotTaken {
    /// It is none for this system, or none at all.
    Refused(Refusal),
    /// Whoever was told how far it is did not want it to go on.
    Stopped,
    /// It could not be written, and nothing of it is left.
    NotWritten(Failure),
    /// It can lie on the volume, whole, and the next start does not try it.
    NotEntered(NotEntered),
}

impl Say for NotTaken {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            NotTaken::Refused(why) => why.say(to),
            NotTaken::Stopped => say!(to, "it was stopped, and nothing was changed"),
            NotTaken::NotWritten(why) => say!(to, "{why}. Nothing was changed", why = why),
            NotTaken::NotEntered(why) => why.say(to),
        }
    }
}

impl fmt::Display for NotTaken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

impl From<Refusal> for NotTaken {
    fn from(why: Refusal) -> Self {
        NotTaken::Refused(why)
    }
}

impl From<Halt<Refusal>> for NotTaken {
    fn from(halt: Halt<Refusal>) -> Self {
        match halt {
            Halt::Stopped => NotTaken::Stopped,
            Halt::Failed(why) => NotTaken::Refused(why),
        }
    }
}

impl From<Halt<Failure>> for NotTaken {
    fn from(halt: Halt<Failure>) -> Self {
        match halt {
            Halt::Stopped => NotTaken::Stopped,
            Halt::Failed(why) => NotTaken::NotWritten(why),
        }
    }
}

impl From<NotEntered> for NotTaken {
    fn from(why: NotEntered) -> Self {
        NotTaken::NotEntered(why)
    }
}

/// What the update in the file at `path` says about itself, if its makers are those of
/// DuffOS and it is a later version. [`check_file`] begins with this and goes on to the
/// disk, which on a computer with accounts needs an administrator. This does not, so whoever
/// is asked for him can say which version it is about.
pub fn known(path: &str) -> Result<Known, NotTaken> {
    let found = fs::metadata(path).map_err(|error| Refusal::System(failed(t!("{path} cannot be read: {error}"), path, error)))?;
    if found.is_folder {
        return Err(Refusal::File(PackError::NotAPackage(t!("it is a folder"))).into());
    }
    let keys = Keyring::of_the_system(env::is_test());
    Ok(pack::known(&keys, &system::version(), found.size, |offset, into| read_whole(path, offset, into))?)
}

/// Finds out whether the update in the file at `path` can be taken here: whether its
/// makers are those of DuffOS and it is a later version, whether this system is one that
/// can be updated, whether there is room for it on the volume and on the partition the
/// computer starts from, and at last whether the file is whole. The first thing that is
/// not so is the answer. If the version is on the volume already, that is read as well, before
/// the file. `progress` is told what is being read, how many bytes were before that, and how many
/// there are altogether, and says whether to go on. Changes nothing, but that what is
/// left of an update that was broken off goes if its room is needed.
pub fn check_file(path: &str, mut progress: impl FnMut(&str, u64, u64) -> bool) -> Result<Update, NotTaken> {
    let known = known(path)?;
    let read = |offset, into: &mut [u8]| read_whole(path, offset, into);
    let in_the_file = known.head.bytes;
    // What was read of the version that is on the volume. That is less than all of it if a file
    // there is another one.
    let mut before = 0;
    let checked = on_a_sound_esp(|volume| -> Result<Update, NotTaken> {
        let update = Updater::new(&mut Here).check(known, |name, done| {
            before = done;
            progress(name, done, 2 * in_the_file)
        })?;
        let Head { description, files, .. } = &update.head;
        let kernel_bytes = files.iter().find(|file| file.name == KERNEL_FILE).map_or(0, |file| file.size);
        let plan =
            duffos_boot::update::prepare(volume, &system::version(), &description.version, kernel_bytes).map_err(NotEntered::from)?;
        Ok(Update { update, gives_up: plan.gives_up, doubt: None })
    })?;
    pack::check_files(&checked.update.head, read, |name, done| progress(name, before + done, before + in_the_file))?;
    let doubt = doubt_about(path, &checked.update.head);
    Ok(Update { doubt, ..checked })
}

/// Whether the computer will start the kernel of an update that was found whole.
fn doubt_about(path: &str, head: &Head) -> Option<Doubt> {
    let secure_boot = boot::info().ok()?.secure_boot;
    let kernel = head.files.iter().find(|file| file.name == KERNEL_FILE)?;
    let read = |at: u64, into: &mut [u8]| {
        let count = kernel.size.saturating_sub(at).min(into.len() as u64) as usize;
        if read_whole(path, kernel.offset + at, &mut into[..count]) { Ok(count) } else { Err(()) }
    };
    // What cannot be read now cannot be taken either, and says so then.
    let new = signature::signer(read).ok()?;
    Doubt::about(secure_boot, boot::kernel_signer().ok().flatten().as_ref(), new.as_ref())
}

/// Takes the update in the file at `path`, which [`check_file`] found good: writes the
/// version to the volume, reads it again, and has the next start try it. `progress` is
/// told what is done with which file, and with how many bytes that was done before, and
/// says whether to go on. If not, nothing of it stays. It is asked for the last time with
/// [`Stage::Entering`], once: what comes then takes a moment, and cannot be stopped.
///
/// The partition the computer starts from is this program's all that time, so that no
/// other one can be writing an update as well.
pub fn take_file(path: &str, update: &Update, mut progress: impl FnMut(Stage, &str, u64) -> bool) -> Result<(), NotTaken> {
    let read = |offset, into: &mut [u8]| read_whole(path, offset, into);
    let Update { update, .. } = update;
    on_a_sound_esp(|volume| {
        let mut system = Here;
        let mut updater = Updater::new(&mut system);
        updater.write(update, read, &mut progress)?;
        if !progress(Stage::Entering, KERNEL_FILE, update.head.bytes) {
            if !update.is_there {
                // One that stays because it cannot be removed is whole, and is in nobody's
                // way: the next update that is taken puts it aside.
                let _ = updater.take_back(update);
            }
            return Err(NotTaken::Stopped);
        }
        enter_on(volume, &update.head.description.version)?;
        Ok(())
    })
}
