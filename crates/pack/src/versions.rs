//! The versions of the system that its volume keeps, and the folders that
//! follow the kernel.
//!
//! ```text
//! /System/Apps/                 the programs of the version that runs; version.txt says which it is
//! /System/Versions/0.7.0/       kernel.efi, bootmgr.efi, contents.txt (names and sums)
//! /System/Versions/0.6.0/       the same, and Apps/ with its version.txt: not in use now
//! ```
//!
//! Which kernel runs is decided before anything of the system is read, by the
//! boot manager. The programs belong to that kernel, and with them the libraries
//! they share, the texts they show and the letters those are drawn with ([`FOLDERS`]). So a kernel
//! first looks whose they are ([`change_over`]). If they are of another version,
//! and its own ones are kept, the two change places. That is two moves of a
//! folder; after a power cut between them the folder is missing, and the kernel
//! that is started then, this one or the one before, makes the second one with
//! its own.
//!
//! What says whose a folder is, is the file [`VERSION_FILE`] in it. The installer
//! writes it, and an update brings it. In a folder without one, that of an image
//! somebody has written to a stick for one, nothing is moved.
//!
//! The registry, `/Home`, `/Apps` and the certificates belong to no version: each
//! reads what it knows and leaves the rest.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::install::{Failure, System, remove_tree};
use crate::is_version;

/// What a version needs to be started, and what it brings along: a folder for
/// each version.
pub const VERSIONS: &str = "/System/Versions";
/// The programs of the system.
pub const PROGRAMS: &str = "Apps";
/// The libraries that programs share.
pub const LIBRARIES: &str = "Libraries";
/// The folders of the system that belong to a version: the programs, the libraries,
/// the texts and the letters.
pub const FOLDERS: [&str; 4] = [PROGRAMS, LIBRARIES, "Languages", "Fonts"];
/// The kernel in the folder of a version.
pub const KERNEL_FILE: &str = "kernel.efi";
/// The boot manager there.
pub const MANAGER_FILE: &str = "bootmgr.efi";
/// The certificate of the key that those two are signed with, for a firmware that starts
/// only what is signed. It is there if they are.
pub const CERTIFICATE_FILE: &str = "duffos.cer";
/// The file in such a folder that says which version it is of.
pub const VERSION_FILE: &str = "version.txt";
/// How the name of the folder of a version ends that is not whole yet.
pub const UNFINISHED: &str = ".new";

/// Where a folder of the version that runs is.
pub fn place(folder: &str) -> String {
    format!("/System/{folder}")
}

/// Where the same folder is kept of a version that does not run.
pub fn kept(version: &str, folder: &str) -> String {
    format!("{VERSIONS}/{version}/{folder}")
}

/// What the file [`VERSION_FILE`] of a version says.
pub fn version_text(version: &str) -> String {
    format!("{version}\n")
}

/// The version that the contents of a [`VERSION_FILE`] name, if they do.
pub fn version_in(contents: &[u8]) -> Option<&str> {
    str::from_utf8(contents).ok().map(str::trim).filter(|text| is_version(text))
}

/// What has to be done with a folder, so that it is that of the version that
/// runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Nothing,
    /// It is of this other version, and goes where that one is kept.
    PutAway { to: String },
    /// Its place is free, and it is taken from where it is kept.
    TakeOut,
    /// It is of another version or not there at all, and there is none of the
    /// version that runs.
    Missing,
}

/// The next step for a folder. `own`: the version that runs. `here`: whether the
/// folder is in its place, and which version it says it is of. `own_is_kept`:
/// whether that of the version that runs is where versions are kept.
pub fn next_step(own: &str, here: Option<Option<&str>>, own_is_kept: bool) -> Step {
    match here {
        Some(Some(version)) if version.eq_ignore_ascii_case(own) => Step::Nothing,
        // Nobody can say whose it is.
        Some(None) => Step::Nothing,
        Some(Some(version)) if own_is_kept => Step::PutAway { to: version.into() },
        None if own_is_kept => Step::TakeOut,
        _ => Step::Missing,
    }
}

/// What [`change_over`] has done with a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// It is that of the version that runs.
    None,
    /// It does not say of which version it is, and was left alone.
    Unknown,
    /// It is that of the version that runs now. `before`: the version that was
    /// put away for it; `None` if its place was free, because the power went the
    /// last time.
    Done { before: Option<String> },
    /// That of the version that runs is not there. `here`: the version of the
    /// one that is; `None` if there is none.
    Missing { here: Option<String> },
}

/// Whether a folder is there, and which version it says it is of.
fn version_of(system: &mut impl System, folder: &str) -> Result<Option<Option<String>>, Failure> {
    if system.find(folder)? != Some(true) {
        return Ok(None);
    }
    let file = format!("{folder}/{VERSION_FILE}");
    if system.find(&file)? != Some(false) {
        return Ok(Some(None));
    }
    Ok(Some(version_in(&system.read(&file)?).map(String::from)))
}

/// The version that a folder which is in its place says it is of.
pub fn whose(system: &mut impl System, folder: &str) -> Option<String> {
    version_of(system, &place(folder)).ok()??
}

/// Whether the programs of a version are on the volume: where they are kept, or in their
/// place. Without them its kernel would have to do with those of another version.
pub fn has_programs(system: &mut impl System, version: &str) -> bool {
    [kept(version, PROGRAMS), place(PROGRAMS)].iter().any(|folder| {
        let whose = version_of(system, folder).ok().flatten().flatten();
        whose.is_some_and(|whose| whose.eq_ignore_ascii_case(version))
    })
}

/// Puts the folder of the version `own`, the one that runs, in its place if that
/// of another version is there. Before any program runs: they are read from it.
///
/// After an error there is as much as before in most cases. If not, the next
/// start goes on.
pub fn change_over(system: &mut impl System, folder: &str, own: &str) -> Result<Change, Failure> {
    let here = version_of(system, &place(folder))?;
    let own_is_kept =
        version_of(system, &kept(own, folder))?.flatten().is_some_and(|version| version.eq_ignore_ascii_case(own));
    match next_step(own, here.as_ref().map(Option::as_deref), own_is_kept) {
        Step::Nothing if here == Some(None) => Ok(Change::Unknown),
        Step::Nothing => Ok(Change::None),
        Step::Missing => Ok(Change::Missing { here: here.flatten() }),
        Step::TakeOut => {
            take_out(system, folder, own)?;
            Ok(Change::Done { before: None })
        }
        Step::PutAway { to } => {
            if let Err(why) = put_away(system, folder, &to).and_then(|()| take_out(system, folder, own)) {
                // The programs of another version are better than none. Where there
                // are some, they stay: nothing is moved over them.
                let _ = system.rename(&kept(&to, folder), &place(folder));
                return Err(why);
            }
            Ok(Change::Done { before: Some(to) })
        }
    }
}

fn put_away(system: &mut impl System, folder: &str, to: &str) -> Result<(), Failure> {
    for needed in [VERSIONS.into(), format!("{VERSIONS}/{to}")] {
        if system.find(&needed)?.is_none() {
            system.create_dir(&needed)?;
        }
    }
    // One can be left there if that version was installed anew over another one.
    // While it is being removed it must not pass for a whole one.
    let target = kept(to, folder);
    remove_tree(system, &format!("{target}/{VERSION_FILE}"), 0)?;
    remove_tree(system, &target, 0)?;
    system.rename(&place(folder), &target)?;
    // The disk is free to do what it is told in another order. The place has to
    // be free before anything else gets it.
    system.sync()
}

fn take_out(system: &mut impl System, folder: &str, own: &str) -> Result<(), Failure> {
    system.rename(&kept(own, folder), &place(folder))?;
    system.sync()
}

/// The versions that are kept, in the order of the folder.
pub fn list(system: &mut impl System) -> Result<Vec<String>, Failure> {
    let mut versions = folders(system)?;
    versions.retain(|name| is_version(name) && !name.ends_with(UNFINISHED));
    Ok(versions)
}

/// Removes the folders of versions that did not become whole: the power went
/// while an update was written, or the program that wrote it was ended. Says how many
/// there were. When nobody is writing one: at the start of the system, and by whoever
/// is about to.
pub fn remove_unfinished(system: &mut impl System) -> Result<usize, Failure> {
    let mut unfinished = folders(system)?;
    unfinished.retain(|name| name.ends_with(UNFINISHED));
    for name in &unfinished {
        remove_tree(system, &format!("{VERSIONS}/{name}"), 0)?;
    }
    Ok(unfinished.len())
}

/// Removes a version, one of [`list`], that is needed neither now nor for going
/// back. Its folders stop saying whose they are first: what is left of it if the
/// power goes in the middle must not pass for a whole one.
pub fn remove(system: &mut impl System, version: &str) -> Result<(), Failure> {
    for folder in FOLDERS {
        remove_tree(system, &format!("{}/{VERSION_FILE}", kept(version, folder)), 0)?;
    }
    remove_tree(system, &format!("{VERSIONS}/{version}"), 0)
}

/// The names of the folders where versions are kept.
fn folders(system: &mut impl System) -> Result<Vec<String>, Failure> {
    if system.find(VERSIONS)? != Some(true) {
        return Ok(Vec::new());
    }
    let entries = system.list(VERSIONS)?;
    Ok(entries.into_iter().filter(|entry| entry.is_folder).map(|entry| entry.name).collect())
}

#[cfg(test)]
mod tests;
