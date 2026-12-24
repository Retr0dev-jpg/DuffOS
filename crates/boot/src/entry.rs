//! The list of systems the firmware can start.
//!
//! The firmware keeps it in variables: `Boot0000`, `Boot0001` and so on are the
//! entries, and `BootOrder` has their numbers in the order in which they are
//! tried. A disk with a system of its own starts without an entry only if
//! nobody else has put a program into `\EFI\BOOT`, so the installer makes one.
//!
//! What others have in the list is never changed. Reaching the variables is up
//! to whoever uses this ([`Variables`]): the boot manager has the firmware at
//! hand, a program goes through the kernel, and a test has a map.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::gpt::Guid;

use crate::origin::HardDrive;
use crate::path::{self, kind};
use crate::variables::OS_INDICATION_SETTINGS;
use crate::volume;

/// The variable with the order of the entries.
const ORDER: &str = "BootOrder";

/// What an entry of the firmware says (`EFI_LOAD_OPTION`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadOption {
    /// The bits below, and others.
    attributes: u32,
    /// What the menu of the firmware shows.
    pub description: String,
    /// One or more device paths, one after the other. The first is the program
    /// that is started.
    paths: Vec<u8>,
    /// What the program is told.
    pub data: Vec<u8>,
}

impl LoadOption {
    /// The firmware tries the entry by itself.
    const ACTIVE: u32 = 1;
    /// It is not shown.
    const HIDDEN: u32 = 8;
    /// Which category it is of: zero is a system, others are programs of the
    /// firmware such as its setup.
    const CATEGORY: u32 = 0x1F00;

    /// An entry for a file on a partition. `file` is written as everywhere in
    /// DuffOS, with `/`.
    pub fn file(partition: &HardDrive, file: &str, description: &str) -> Self {
        let mut paths = Vec::new();
        path::push(&mut paths, kind::HARD_DRIVE, &partition.node());
        path::push(&mut paths, kind::FILE, &path::text_bytes(&volume::firmware_path(file)));
        path::push(&mut paths, kind::END, &[]);
        Self {
            attributes: Self::ACTIVE,
            description: description.into(),
            paths,
            data: Vec::new(),
        }
    }

    /// Reads the value of a variable `Boot####`.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let (attributes, rest) = bytes.split_first_chunk::<4>()?;
        let (path_bytes, rest) = rest.split_first_chunk::<2>()?;
        let end = rest.as_chunks::<2>().0.iter().position(|unit| *unit == [0, 0])? * 2;
        let (description, rest) = (&rest[..end], &rest[end + 2..]);
        let (paths, data) = rest.split_at_checked(usize::from(u16::from_le_bytes(*path_bytes)))?;
        Some(Self {
            attributes: u32::from_le_bytes(*attributes),
            description: path::text(description),
            paths: paths.into(),
            data: data.into(),
        })
    }

    /// The value of the variable.
    pub fn bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::from(self.attributes.to_le_bytes());
        bytes.extend_from_slice(&(self.paths.len() as u16).to_le_bytes());
        bytes.extend_from_slice(&path::text_bytes(&self.description));
        bytes.extend_from_slice(&self.paths);
        bytes.extend_from_slice(&self.data);
        bytes
    }

    /// Whether it is a system one would want to choose: the firmware offers it,
    /// and it is no program of its own.
    fn is_system(&self) -> bool {
        self.attributes & (Self::ACTIVE | Self::HIDDEN | Self::CATEGORY) == Self::ACTIVE
    }

    /// The partition and the file it starts, the file written with `\`.
    /// `None` if it starts something else, such as a whole disk or the network.
    pub fn target(&self) -> Option<(HardDrive, String)> {
        let nodes = path::nodes(&self.paths)?;
        let drive = nodes.iter().find(|node| node.kind == kind::HARD_DRIVE).and_then(HardDrive::from_node)?;
        // The way to a file can be cut into several nodes, at a `\` that then
        // belongs to either of them, to both or to none.
        let mut file = String::new();
        for node in nodes.iter().filter(|node| node.kind == kind::FILE) {
            let part = path::text(node.data);
            if !file.is_empty() && !file.ends_with('\\') {
                file.push('\\');
            }
            file.push_str(if file.ends_with('\\') { part.trim_start_matches('\\') } else { &part });
        }
        (!file.is_empty()).then_some((drive, file))
    }

    /// Whether it starts this file on this partition, wherever the partition
    /// is on its disk now.
    fn starts(&self, partition: Guid, file: &str) -> bool {
        self.target().is_some_and(|(drive, found)| drive.guid == Some(partition) && found.eq_ignore_ascii_case(file))
    }
}

/// The variables of the firmware, of which the ones named here all have the
/// GUID of the UEFI specification. The error is what the firmware said, for the
/// log and for the user.
pub trait Variables {
    /// `None` if there is no such variable.
    fn read(&mut self, name: &str) -> Result<Option<Vec<u8>>, String>;
    /// Writes a variable that survives a restart; without any data it is
    /// taken away.
    fn write(&mut self, name: &str, data: &[u8]) -> Result<(), String>;
}

/// Why the list could not be changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryError {
    /// The firmware did not give out this variable, and why.
    Read(String, String),
    /// The firmware did not take this variable, and why.
    Write(String, String),
    /// Every number there can be is taken.
    Full,
    /// The entry is for a partition that has no GUID, or for no file.
    NoPartition,
    /// The firmware said that it took this variable, and has something else
    /// in it.
    NotKept(String),
}

impl fmt::Display for EntryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EntryError::Read(name, why) => write!(f, "the firmware did not give out {name} ({why})"),
            EntryError::Write(name, why) => write!(f, "the firmware did not take {name} ({why})"),
            EntryError::Full => f.write_str("the firmware has no room for another entry"),
            EntryError::NoPartition => f.write_str("the entry is not for a file on a partition with a GUID"),
            EntryError::NotKept(name) => write!(f, "the firmware did not keep {name}"),
        }
    }
}

/// The name of the variable with this entry.
fn name_of(number: u16) -> String {
    format!("Boot{number:04X}")
}

fn read(variables: &mut impl Variables, name: &str) -> Result<Option<Vec<u8>>, EntryError> {
    variables.read(name).map_err(|why| EntryError::Read(name.into(), why))
}

fn write(variables: &mut impl Variables, name: &str, data: &[u8]) -> Result<(), EntryError> {
    variables.write(name, data).map_err(|why| EntryError::Write(name.into(), why))
}

/// The order of the entries. A computer that has never had one has none.
fn read_order(variables: &mut impl Variables) -> Result<Vec<u16>, EntryError> {
    let bytes = read(variables, ORDER)?.unwrap_or_default();
    Ok(bytes.as_chunks::<2>().0.iter().map(|&pair| u16::from_le_bytes(pair)).collect())
}

fn write_order(variables: &mut impl Variables, order: &[u16]) -> Result<(), EntryError> {
    let bytes: Vec<u8> = order.iter().flat_map(|number| number.to_le_bytes()).collect();
    write(variables, ORDER, &bytes)
}

/// Makes the firmware start `option` first, and says which entry it is now.
///
/// An entry for the same file on the same partition is used again, so nothing
/// piles up when this is done more than once; otherwise it is the lowest number
/// that is free. Nothing is written that is there already, because the memory
/// of the firmware wears out. The entry comes before the order: a power cut
/// between the two leaves an entry nobody sees, and the next time it is found.
pub fn install_entry(variables: &mut impl Variables, option: &LoadOption) -> Result<u16, EntryError> {
    let (partition, file) = match option.target() {
        Some((HardDrive { guid: Some(guid), .. }, file)) => (guid, file),
        _ => return Err(EntryError::NoPartition),
    };
    let order = read_order(variables)?;
    let bytes = option.bytes();
    let is_ours = |found: &[u8]| LoadOption::parse(found).is_some_and(|found| found.starts(partition, &file));

    // Ours is in the order if anywhere. If it is not, the numbers are gone
    // through from zero on, to the first that is free.
    let mut place = None;
    for &number in &order {
        if let Some(found) = read(variables, &name_of(number))?.filter(|found| is_ours(found)) {
            place = Some((number, Some(found)));
            break;
        }
    }
    if place.is_none() {
        for number in 0..=u16::MAX {
            let found = read(variables, &name_of(number))?;
            if found.as_deref().is_none_or(is_ours) {
                place = Some((number, found));
                break;
            }
        }
    }
    let (number, found) = place.ok_or(EntryError::Full)?;
    let name = name_of(number);
    let is_new = found.is_none();
    if found.as_ref() != Some(&bytes) {
        write(variables, &name, &bytes)?;
    }

    let mut wanted = Vec::from([number]);
    wanted.extend(order.iter().copied().filter(|&other| other != number));
    if wanted != order
        && let Err(error) = write_order(variables, &wanted)
    {
        // Without its place in the order the entry is of no use. Whether it
        // goes away again changes nothing for the user, who is told that it
        // did not work.
        if is_new {
            let _ = variables.write(&name, &[]);
        }
        return Err(error);
    }

    if read(variables, &name)?.as_ref() != Some(&bytes) {
        return Err(EntryError::NotKept(name));
    }
    // Some firmware sorts others into the order as it likes. What counts is
    // who comes first.
    if read_order(variables)?.first() != Some(&number) {
        return Err(EntryError::NotKept(ORDER.into()));
    }
    Ok(number)
}

/// Takes the entries for DuffOS on this partition out of the list, before the
/// partition goes away. Says how many there were. The entries of other systems
/// on the same partition stay.
pub fn remove_entry(variables: &mut impl Variables, partition: Guid) -> Result<usize, EntryError> {
    let order = read_order(variables)?;
    let mut removed = Vec::new();
    for &number in &order {
        let found = read(variables, &name_of(number))?;
        if found.and_then(|found| LoadOption::parse(&found)).is_some_and(|found| is_duffos_on(&found, partition))
            && !removed.contains(&number)
        {
            removed.push(number);
        }
    }
    if removed.is_empty() {
        return Ok(0);
    }
    let rest: Vec<u16> = order.into_iter().filter(|number| !removed.contains(number)).collect();
    write_order(variables, &rest)?;
    for &number in &removed {
        write(variables, &name_of(number), &[])?;
    }
    Ok(removed.len())
}

fn is_duffos_on(option: &LoadOption, partition: Guid) -> bool {
    option.starts(partition, &volume::firmware_path(volume::BOOT_MANAGER))
}

/// The other systems the firmware can start, in its order: the number and the
/// name of each. `own` is the partition the boot manager was started from, and
/// `without_entry` says that what the firmware starts from there without an entry
/// is the boot manager as well: some boards make an entry of their own for it.
///
/// It is what the entries say that start a file on a partition. What the
/// firmware makes up by itself for a disk or a network is left out, and so is an
/// entry that cannot be read: the others are of use without it.
pub fn other_systems(
    variables: &mut impl Variables,
    own: Option<Guid>,
    without_entry: bool,
) -> Result<Vec<(u16, String)>, EntryError> {
    let mut systems: Vec<(u16, String)> = Vec::new();
    for number in read_order(variables)? {
        let Ok(Some(bytes)) = variables.read(&name_of(number)) else {
            continue;
        };
        let Some(option) = LoadOption::parse(&bytes).filter(LoadOption::is_system) else {
            continue;
        };
        let is_own = own.is_some_and(|own| {
            is_duffos_on(&option, own)
                || without_entry && option.starts(own, &volume::firmware_path(volume::WITHOUT_ENTRY))
        });
        if option.target().is_some() && !is_own && systems.iter().all(|(known, _)| *known != number) {
            systems.push((number, option.description));
        }
    }
    Ok(systems)
}

/// Has the firmware start the entry with this number at the next start, once. So
/// another system is started by the firmware and by nobody else, and finds
/// everything as if DuffOS were not there; one whose disk is encrypted looks at
/// that.
pub fn start_next(variables: &mut impl Variables, number: u16) -> Result<(), EntryError> {
    write(variables, "BootNext", &number.to_le_bytes())
}

/// A variable that is a row of wishes, a bit for each.
fn read_wishes(variables: &mut impl Variables, name: &str) -> Result<Option<u64>, EntryError> {
    Ok(read(variables, name)?.and_then(|bytes| Some(u64::from_le_bytes(bytes.try_into().ok()?))))
}

/// Whether the firmware shows its settings if it is asked to.
pub fn has_settings(variables: &mut impl Variables) -> bool {
    let offered = read_wishes(variables, "OsIndicationsSupported");
    matches!(offered, Ok(Some(offered)) if offered & OS_INDICATION_SETTINGS != 0)
}

/// Has the firmware show its settings at the next start.
pub fn show_settings(variables: &mut impl Variables) -> Result<(), EntryError> {
    let asked = read_wishes(variables, "OsIndications")?.unwrap_or(0);
    write(variables, "OsIndications", &(asked | OS_INDICATION_SETTINGS).to_le_bytes())
}

#[cfg(test)]
mod tests;
