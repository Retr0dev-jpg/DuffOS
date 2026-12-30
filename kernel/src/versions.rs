//! The versions of the system on its volume: the programs that follow the kernel, and
//! what an update leaves to be put in order.
//!
//! Which kernel runs is decided by the boot manager. It can be another one than the
//! last time: the first start of a new version, or the one before, to which the
//! computer or the user went back. So before anything is read from it, the folder of
//! the programs is held against the version of the kernel, and changes place with the
//! one that is kept if it is of another ([`start`]). How that is done so that a power
//! cut leaves programs in any case is in [`duffos_pack::versions`].
//!
//! Once the start has turned out to be a good one ([`crate::proof`]), an update is
//! over. What it still leaves is done then, a little at every start until nothing is
//! left ([`put_in_order`]): the boot manager of this version takes the place of an older
//! one, and versions go that nobody can need any more. If something of that fails, the
//! next good start does it. The partition that the computer starts from is looked through
//! before anything is done there, and that is the moment at which somebody hears that it is
//! damaged.

use alloc::string::String;
use alloc::vec::Vec;

use duffos_boot::record::Record;
use duffos_boot::secure::SecureBoot;
use duffos_boot::update::{self, Replaced, Start};
use duffos_boot::volume;
use duffos_desk::notices::Kind;
use duffos_fs::{FileSystem, FsError};
use duffos_lang::{shown, tf, tr};
use duffos_pack::versions::{self, Change, FOLDERS, MANAGER_FILE, PROGRAMS, VERSIONS};
use duffos_pack::{SUMS_FILE, Sha256, Sums};

use crate::boot::origin;
use crate::esp::{self, NoEsp, Place};
use crate::gui::desktop::{self, Notification};
use crate::installer::Kernel;
use crate::klog::{log_fail, log_info, log_ok, log_warn};
use crate::sync::InitCell;
use crate::{VERSION, fs, proof};

/// No boot manager is larger, and what is larger is not read into memory.
const LARGEST_MANAGER: u64 = 16 * 1024 * 1024;

/// The versions that were on the volume when the system started, but for the one that
/// runs. Only these are removed: another one can only be there because somebody is just
/// bringing it. One that was brought before and is not entered yet stays as well, see
/// [`Record::may_use`].
static AT_START: InitCell<Vec<String>> = InitCell::new();

/// Programs of another version run instead of the own ones.
struct Others {
    version: String,
    /// The own ones are not there. Otherwise they could not be moved to their place, and
    /// the next start tries it again.
    has_none: bool,
}

static PROGRAMS_OF_OTHERS: InitCell<Others> = InitCell::new();

/// Sees to it that the programs are those of this kernel. After the volume is there and
/// before anything on it is read. Without a volume there is nothing to be done.
pub fn start() {
    if !fs::is_mounted() {
        return;
    }
    match versions::remove_unfinished(&mut Kernel) {
        Ok(0) => {}
        Ok(count) => log_info!("Removed what was left in {VERSIONS} of an update that was cut off ({count} folders)"),
        Err(failure) => log_warn!("What an update has left in {VERSIONS} — {failure}"),
    }
    for folder in FOLDERS {
        change_over(folder);
    }
    match versions::list(&mut Kernel) {
        Ok(mut versions) => {
            versions.retain(|version| !version.eq_ignore_ascii_case(VERSION));
            // It is the only time.
            let _ = AT_START.set(versions);
        }
        Err(failure) => log_warn!("The versions in {VERSIONS} — {failure}"),
    }
}

fn change_over(folder: &str) {
    let place = versions::place(folder);
    let is_trial = proof::goes_back_to().is_some();
    let trouble = match versions::change_over(&mut Kernel, folder, VERSION) {
        Ok(Change::None) => return,
        // On a volume without the folder there was never one.
        Ok(Change::Missing { here: None }) if folder != PROGRAMS => return,
        Ok(Change::Done { before }) => {
            let before = match &before {
                Some(before) => alloc::format!("{before} was put away"),
                None => String::from("nothing was in their place"),
            };
            if folder == PROGRAMS {
                log_ok!("Changed the programs of the system to version {VERSION} ({before})");
            } else {
                log_ok!("Changed {place} to version {VERSION} ({before})");
            }
            return;
        }
        // Only what was put on the disk by hand does not say it. An update cannot be tried
        // with it: its programs have nowhere to go.
        Ok(Change::Unknown) if folder != PROGRAMS || !is_trial => return,
        Ok(Change::Unknown) => String::from("nobody can say of which version it is"),
        Ok(Change::Missing { here: Some(here) }) => {
            let trouble = alloc::format!("it is that of DuffOS {here}, and there is none of {VERSION} in {VERSIONS}");
            if folder == PROGRAMS {
                let _ = PROGRAMS_OF_OTHERS.set(Others { version: here, has_none: true });
            }
            trouble
        }
        Ok(Change::Missing { here: None }) => alloc::format!("it is not there, and neither is one in {VERSIONS}"),
        Err(failure) => {
            if folder == PROGRAMS
                && let Some(version) = versions::whose(&mut Kernel, folder).filter(|here| !here.eq_ignore_ascii_case(VERSION))
            {
                let _ = PROGRAMS_OF_OTHERS.set(Others { version, has_none: false });
            }
            alloc::format!("it could not be changed to that of DuffOS {VERSION}: {failure}")
        }
    };
    // A new version without its programs has not become what the user wanted, and there
    // is one that is whole.
    if folder == PROGRAMS && is_trial {
        log_fail!("{place} — {trouble}");
        panic!("DuffOS {VERSION} does not have its programs");
    }
    log_warn!("{place} — {trouble}; what is there is used");
}

/// Tells the user what they cannot see: that a new version was left again, and that the
/// programs are not those of this one. The language stands on the volume, so it is said
/// once that is known.
pub fn tell() {
    if let Some(failed) = origin::start().and_then(|start| start.options.refused.as_deref()) {
        desktop::notify_as(Kind::Warning, Notification {
            title: &tf!("DuffOS {version} did not get to the desktop", version = failed),
            text: &tf!("The computer went back to DuffOS {version}.", version = VERSION),
        });
    }
    if let Some(others) = PROGRAMS_OF_OTHERS.get() {
        desktop::notify_as(Kind::Warning, Notification {
            title: &tf!("The programs are those of DuffOS {version}", version = &others.version),
            text: &if others.has_none {
                tf!(
                    "DuffOS {version} is running, and its own programs are not on the disk. Installing it once more puts that right.",
                    version = VERSION
                )
            } else {
                tf!(
                    "DuffOS {version} is running, and its own programs could not be put in their place. The next start tries it again.",
                    version = VERSION
                )
            },
        });
    }
}

/// Tells the user that a new version stays. `before`: the one they can go back to.
pub fn tell_of_the_update(before: Option<&str>) {
    let text = match before {
        Some(before) => tf!(
            "DuffOS {version} is kept. If something does not work any more, you can start it from the list that F8 shows \
             when the computer starts.",
            version = before
        ),
        None => String::from(tr("There is no version before it on the disk that could be started in its place.")),
    };
    desktop::notify_as(Kind::Info, Notification {
        title: &tf!("DuffOS {version} is used from now on", version = VERSION),
        text: &text,
    });
}

/// Tells the user that a new version works, and is left again nevertheless.
pub fn tell_that_nobody_knows(error: &NoEsp, before: &str) {
    desktop::notify_as(Kind::Warning, Notification {
        title: &tf!("The next start goes back to DuffOS {version}", version = before),
        text: &tf!(
            "DuffOS {version} works, but that could not be written down for the next start: {error}.",
            version = VERSION,
            error = shown(error)
        ),
    });
}

/// Does what is left of an update after a good start, which the boot record knows of
/// already. `record` is what it says.
pub fn put_in_order(record: &Record) {
    let done = esp::is_sound().and_then(|is_sound| {
        if is_sound {
            return esp::with_esp(|volume, place| on_the_esp(volume, place, record));
        }
        desktop::notify_with_recovery(Kind::Warning, Notification {
            title: tr("The partition the computer starts from is damaged"),
            text: tr(
                "DuffOS works, but one day the computer may not start any more. Until this is repaired no new version is taken. Click here to open Recovery, and choose Repair the start.",
            ),
        });
        Ok(())
    });
    if let Err(error) = done {
        log_warn!("Boot files — {error}; the next start puts them in order");
    }
    for version in AT_START.get().into_iter().flatten().filter(|version| !record.may_use(version, VERSION)) {
        match versions::remove(&mut Kernel, version) {
            Ok(()) => log_ok!("Removed DuffOS {version} from {VERSIONS}; nobody can go back to it any more"),
            Err(failure) => log_warn!("DuffOS {version} in {VERSIONS} — {failure}; it is not needed any more, but stays"),
        }
    }
}

fn on_the_esp(volume: &mut dyn FileSystem, place: Place, record: &Record) -> Result<(), FsError> {
    let start = Start {
        running: VERSION,
        by: origin::start().and_then(|start| start.options.by.as_deref()),
        signed_only: origin::start().is_some_and(|start| start.secure_boot == SecureBoot::On),
    };
    let done = update::put_in_order(volume, record, &start, own_manager)?;
    if done.removed > 0 {
        log_ok!("Removed the kernels that nobody needs any more ({place}; {} files)", done.removed);
    }
    match done.manager {
        Ok(None) => {}
        Ok(Some(Replaced::Usual)) => log_ok!("Put the boot manager of version {VERSION} in its place ({place})"),
        Ok(Some(Replaced::WithoutEntry)) => {
            log_ok!("Put the boot manager of version {VERSION} at {} as well ({place})", volume::firmware_path(volume::WITHOUT_ENTRY));
        }
        Err(error) => log_warn!("Boot manager ({place}) — {error}; the one that is there stays"),
    }
    Ok(())
}

/// The boot manager that has come with this version, if it is what it was. A system
/// somebody has put together by hand has none.
fn own_manager() -> Option<Vec<u8>> {
    let path = versions::kept(VERSION, MANAGER_FILE);
    let read = || -> Result<Vec<u8>, FsError> {
        let size = fs::metadata(&path)?.size;
        if size > LARGEST_MANAGER {
            return Err(FsError::NoMemory);
        }
        fs::read_first(&path, size as usize)
    };
    let program = match read() {
        Ok(program) => program,
        Err(FsError::NotFound) => return None,
        Err(error) => {
            log_warn!("{path} — {error}");
            return None;
        }
    };
    let sums = fs::read_first(&versions::kept(VERSION, SUMS_FILE), 4096).ok();
    let sum = sums.as_deref().and_then(Sums::parse).and_then(|sums| sums.of(MANAGER_FILE).copied());
    if sum != Some(Sha256::of(&program)) {
        log_warn!("{path} — it is not what {SUMS_FILE} says; it is not used");
        return None;
    }
    Some(program)
}
