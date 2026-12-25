//! Taking an update from the file it comes in, `DuffOS-0.8.0.dsu`.
//!
//! What such a file is, who may have made it and how it gets to the volume is in
//! [`duffos_pack::system`]; [`super::enter`] has the next start try it.

use alloc::string::String;
use core::fmt;

use duffos_lang::{Say, Speaker, say, t};
pub use duffos_pack::system::{ENDING, Refusal, Stage, has_signature};
use duffos_pack::PackError;
use duffos_pack::keys::Keyring;
use duffos_pack::system::{self as pack, Head, Known, Updater};
use duffos_pack::versions::KERNEL_FILE;

use super::{NotEntered, enter_on, on_the_esp};
use crate::packages::{Failure, Here, failed, read_whole};
use crate::{env, fs, system};

/// An update that can be taken, and what it costs.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Update {
    pub update: pack::Update,
    /// The version one could go back to until now, whose kernel has to make room.
    pub gives_up: Option<String>,
}

/// Why an update was not taken. The text reads on after a colon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotTaken {
    /// It is none for this system, or none at all.
    Refused(Refusal),
    /// It could not be written, and nothing of it is left.
    NotWritten(Failure),
    /// It can lie on the volume, whole, and the next start does not try it.
    NotEntered(NotEntered),
}

impl Say for NotTaken {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            NotTaken::Refused(why) => why.say(to),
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
/// not so is the answer. `progress` is told what of the file is being read, and how many
/// bytes were before that. Changes nothing, but that what is left of an update that was
/// broken off goes if its room is needed.
pub fn check_file(path: &str, progress: impl FnMut(&str, u64)) -> Result<Update, NotTaken> {
    let known = known(path)?;
    let read = |offset, into: &mut [u8]| read_whole(path, offset, into);
    let checked = on_the_esp(|volume| -> Result<Update, NotTaken> {
        let update = Updater::new(&mut Here).check(known)?;
        let Head { description, files, .. } = &update.head;
        let kernel_bytes = files.iter().find(|file| file.name == KERNEL_FILE).map_or(0, |file| file.size);
        let plan =
            duffos_boot::update::prepare(volume, &system::version(), &description.version, kernel_bytes).map_err(NotEntered::from)?;
        Ok(Update { update, gives_up: plan.gives_up })
    })?;
    pack::check_files(&checked.update.head, read, progress)?;
    Ok(checked)
}

/// Takes the update in the file at `path`, which [`check_file`] found good: writes the
/// version to the volume, reads it again, and has the next start try it. `progress` is
/// told what is done with which file, and with how many bytes that was done before.
///
/// The partition the computer starts from is this program's all that time, so that no
/// other one can be writing an update as well.
pub fn take_file(path: &str, update: &Update, progress: impl FnMut(Stage, &str, u64)) -> Result<(), NotTaken> {
    let read = |offset, into: &mut [u8]| read_whole(path, offset, into);
    on_the_esp(|volume| {
        Updater::new(&mut Here).write(&update.update, read, progress).map_err(NotTaken::NotWritten)?;
        enter_on(volume, &update.update.head.description.version)?;
        Ok(())
    })
}
