//! What an installation that was cut off left behind is put right when the
//! system starts.
//!
//! Installing a program is the work of a program, the Installer. How it
//! keeps an installation whole is in `duffos_pack::install`: it writes
//! down what it is about to do before it changes anything, and removes
//! that note when everything is done. If the computer went off in between,
//! the note is still there at the next start, and the kernel undoes what
//! was begun ([`recover`]): the folder that was being filled goes, a
//! version that was being replaced comes back, and the registry says what
//! it said before. That happens before the Menu is made, so that the Menu
//! never lists a program that is only half there.
//!
//! The steps are those of `duffos_pack::install::recover`, which is tested
//! on the build machine with the power going at every step. Here is only
//! how the kernel reaches the volume and the registry for it.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use duffos_fs::{FsError, WriteMode};
use duffos_guard::view::{HOME, home_of};
use duffos_lang::{Plain, Said, Say};
use duffos_pack::install::{self, Entry, Failure, Recovered, Room, System};
use duffos_registry::Value;

use crate::klog::{log_fail, log_warn};
use crate::{fs, registry, room, users};

/// The most of a file that is read here: the note of an installation is a
/// few lines.
const MAX_READ_BYTES: usize = 4096;

/// The volume and the registry as the kernel reaches them. What the versions of the
/// system are moved with (`crate::versions`) as well, before there is a registry.
pub(crate) struct Kernel;

/// What could not be done with the file or the key `what`. Only the log is
/// told of it.
fn failed(what: &str, error: impl Say) -> Failure {
    Said::new("{what}: {error}", &[("what", &Plain(what)), ("error", &error)])
}

impl System for Kernel {
    fn find(&mut self, path: &str) -> Result<Option<bool>, Failure> {
        match fs::metadata(path) {
            Ok(found) => Ok(Some(found.is_dir)),
            Err(FsError::NotFound) => Ok(None),
            Err(error) => Err(failed(path, error)),
        }
    }

    fn list(&mut self, folder: &str) -> Result<Vec<Entry>, Failure> {
        let entries = fs::list(folder).map_err(|error| failed(folder, error))?;
        Ok(entries
            .into_iter()
            .map(|entry| Entry {
                name: entry.name,
                is_folder: entry.is_dir,
            })
            .collect())
    }

    fn create_dir(&mut self, path: &str) -> Result<(), Failure> {
        fs::create_dir(path).map_err(|error| failed(path, error))
    }

    fn write(&mut self, path: &str, data: &[u8], append: bool) -> Result<(), Failure> {
        let mode = if append { WriteMode::Append } else { WriteMode::Replace };
        fs::write(path, data, mode).map_err(|error| failed(path, error))
    }

    fn read(&mut self, path: &str) -> Result<Vec<u8>, Failure> {
        let mut bytes = room::zeros(MAX_READ_BYTES).map_err(|error| failed(path, FsError::from(error)))?;
        let count = fs::read_at(path, 0, &mut bytes).map_err(|error| failed(path, error))?;
        bytes.truncate(count);
        Ok(bytes)
    }

    fn read_at(&mut self, path: &str, at: u64, into: &mut [u8]) -> Result<usize, Failure> {
        fs::read_at(path, at, into).map_err(|error| failed(path, error))
    }

    fn remove(&mut self, path: &str) -> Result<(), Failure> {
        fs::remove(path).map_err(|error| failed(path, error))
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), Failure> {
        fs::rename(from, to).map_err(|error| failed(&format!("{from} to {to}"), error))
    }

    fn sync(&mut self) -> Result<(), Failure> {
        fs::sync("/").map_err(|error| failed("/", error))
    }

    fn room(&mut self) -> Result<Room, Failure> {
        let info = fs::info().map_err(|error| failed("/", error))?;
        Ok(Room {
            free_bytes: info.free_bytes,
            cluster_bytes: info.cluster_bytes,
        })
    }

    fn value(&mut self, key: &str) -> Option<String> {
        match registry::read(key) {
            Ok(Some(Value::Text(text))) => Some(text),
            _ => None,
        }
    }

    fn set(&mut self, key: &str, value: &str) -> Result<(), Failure> {
        let written = registry::write(key, Value::Text(String::from(value))).map_err(|error| failed(key, error))?;
        written.stored.map_err(|error| failed(key, error))
    }

    fn unset(&mut self, key: &str) -> Result<(), Failure> {
        match registry::remove(key) {
            Ok(Some(stored)) => stored.map_err(|error| failed(key, error)),
            Ok(None) => Ok(()),
            Err(error) => Err(failed(key, error)),
        }
    }

    fn values(&mut self, below: &str) -> Vec<(String, String)> {
        registry::list(below)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|entry| match entry.value {
                Value::Text(text) => Some((entry.key, text)),
                _ => None,
            })
            .collect()
    }

    fn keys(&mut self, below: &str) -> Vec<String> {
        registry::list(below).unwrap_or_default().into_iter().map(|entry| entry.key).collect()
    }

    fn homes(&mut self) -> Vec<String> {
        let (users, _) = users::all();
        if users.is_empty() { Vec::from([String::from(HOME)]) } else { users.iter().map(|user| home_of(&user.folder)).collect() }
    }
}

/// Undoes an installation that had not ended when the system was last
/// switched off, and says so in the log; what was fetched from the network
/// for one goes as well. For the boot, once the registry
/// is read and before the Menu is made; on a computer with accounts for the
/// moment in which somebody signs in, because the registry of the user belongs to
/// what is put right. Without a volume there is nothing to put right.
pub fn recover() {
    if fs::info().is_err() {
        return;
    }
    match install::recover(&mut Kernel) {
        Ok(Recovered::Nothing) => {}
        Ok(found) => log_warn!("Installer — {found}"),
        Err(failure) => log_fail!("Installer — what an installation left behind could not be put right ({failure})"),
    }
    match install::tidy(&mut Kernel) {
        Ok(false) => {}
        Ok(true) => log_warn!("Installer — a download had not ended; what it left behind was removed"),
        Err(failure) => log_warn!("Installer — what a download left behind could not be removed ({failure})"),
    }
}
