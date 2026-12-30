//! How this system was started ([`info`]), what the next start of it does
//! ([`set_next_start`]), and what the computer starts next: the list of systems that its
//! firmware has, and which of them it takes. For programs of the system.
//!
//! The firmware keeps the list in variables ([`duffos_boot::variables`] has those that
//! can be used, [`duffos_boot::entry`] what is in them). Not every computer lets
//! them be used while a system runs, and one on which that went wrong twice is not asked
//! again before somebody wants it ([`try_the_firmware_again`]). A program that would like
//! to have something there, but gets on without, says so with [`if_offered`].
//!
//! ```ignore
//! // Another system, once. Where that cannot be done, the user has to choose it.
//! match boot::if_offered(boot::set_next(Some(entry)))? {
//!     Some(()) => system::restart(),
//!     None => explain(),
//! }
//! ```

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use duffos_abi::{BootInfo, Error, boot as abi, call, disk};
pub use duffos_boot::entry::{self, LoadOption, Variables};
pub use duffos_boot::next::NextStart;
pub use duffos_boot::origin::HardDrive;
pub use duffos_boot::secure::SecureBoot;
use duffos_boot::signature::{self, Signer};
use duffos_boot::variables::MAX_BYTES;
use duffos_fs::gpt::Guid;
use duffos_lang::{Plain, Say, Speaker, shown};
use duffos_pack::versions;

use crate::{fs, sys, system};

/// How this system was started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    /// The boot manager of DuffOS has started it. Without one there is no version to go
    /// back to, and nobody to tell what the next start is to do.
    pub manager: bool,
    /// Only what is needed to put something right is running.
    pub safe: bool,
    /// It was started to be put right. That is always safe mode as well.
    pub recovery: bool,
    /// This is the first start of a new version.
    pub trial: bool,
    /// The same, and it has not shown yet that it works. That is so until some ten seconds
    /// after the desktop was there.
    pub on_trial: bool,
    /// The version whose first start has failed, which is why this one runs.
    pub refused: Option<String>,
    /// The version one can go back to. Not known before this start has turned out to be a
    /// good one, some ten seconds after the desktop was there.
    pub before: Option<String>,
    /// The last new version whose first start has failed, this time or earlier. `None`
    /// again once another one is tried.
    pub failed: Option<String>,
    /// The volume of the system is in memory: it was started from a live medium.
    pub live: bool,
    /// The system does not use the variables of the firmware, because two starts ended with that
    /// ([`try_the_firmware_again`]).
    pub firmware_left_alone: bool,
    /// Whether the firmware only starts what is signed.
    pub secure_boot: SecureBoot,
    /// The number of the disk the firmware has started it from ([`crate::disk::list`]).
    /// `None` if that is a CD, or a disk DuffOS has no driver for.
    pub disk: Option<u32>,
    /// The partition of that disk with the boot files.
    pub partition: Option<BootPartition>,
    /// The volume of the system. `None` if there is none that can be used.
    pub root: Option<Root>,
    /// What the next start can be asked for here. [`NextStart::Previous`] is among them once
    /// [`Self::before`] is known.
    pub offers: Vec<NextStart>,
    /// What it was asked for until now.
    pub next: Option<NextStart>,
}

/// The partition the firmware has started the system from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BootPartition {
    /// Its number in the partition table, counted from one.
    pub number: u32,
    /// Where it is, in sectors of 512 bytes.
    pub first: u64,
    pub sectors: u64,
    /// `None` on a disk that was divided in the older way (MBR).
    pub guid: Option<Guid>,
}

/// Where the volume of the system is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Root {
    /// The number of the disk.
    pub disk: u32,
    /// The number of the partition, counted from one, and its GUID.
    pub partition: u32,
    pub guid: Guid,
}

impl From<BootInfo> for Info {
    fn from(record: BootInfo) -> Self {
        let has = |flag: u32| record.flags & flag != 0;
        let version = |text: &str| (!text.is_empty()).then(|| text.into());
        let number = |disk: u32| (disk != disk::NONE).then_some(disk);
        Self {
            manager: has(abi::MANAGER),
            safe: has(abi::SAFE),
            recovery: has(abi::RECOVERY),
            trial: has(abi::TRIAL),
            on_trial: has(abi::ON_TRIAL),
            refused: has(abi::WENT_BACK).then(|| record.refused().into()),
            before: version(record.before()),
            failed: version(record.failed()),
            live: has(abi::LIVE),
            firmware_left_alone: has(abi::FIRMWARE_LEFT_ALONE),
            secure_boot: match record.secure_boot {
                abi::SECURE_BOOT_OFF => SecureBoot::Off,
                abi::SECURE_BOOT_ON => SecureBoot::On,
                abi::SECURE_BOOT_SETUP => SecureBoot::SetupMode,
                _ => SecureBoot::NotOffered,
            },
            disk: number(record.boot_disk),
            partition: (record.boot_partition != 0).then_some(BootPartition {
                number: record.boot_partition,
                first: record.boot_first,
                sectors: record.boot_sectors,
                guid: Some(Guid(record.boot_guid)).filter(|&guid| guid != Guid::UNUSED),
            }),
            root: number(record.root_disk).map(|disk| Root {
                disk,
                partition: record.root_partition,
                guid: Guid(record.root_guid),
            }),
            offers: NextStart::ALL.into_iter().filter(|next| record.offers & 1 << next.number() != 0).collect(),
            next: NextStart::from_number(record.next),
        }
    }
}

/// How this system was started.
pub fn info() -> Result<Info, Error> {
    let mut record = BootInfo::empty();
    let length = core::mem::size_of::<BootInfo>() as u64;
    // SAFETY: the kernel writes at most `length` bytes to the address, which is that of a
    // record of this function with that length.
    unsafe { sys::ask(call::BOOT_INFO, [(&raw mut record) as u64, length, 0, 0, 0, 0]) }?;
    Ok(record.into())
}

/// Has the next start do this, and only that one; `None` takes back what was asked for.
/// There is one wish at a time, and the last one counts. It holds for whenever the computer
/// is started again: who wants that now goes on with [`system::restart`].
///
/// This is for an administrator, since it is for everybody who uses the computer.
pub fn set_next_start(next: Option<NextStart>) -> Result<(), Failure> {
    let number = next.map_or(abi::NEXT_NOTHING, NextStart::number);
    // SAFETY: the call takes a number and no address.
    unsafe { sys::ask(call::BOOT_NEXT, [number.into(), 0, 0, 0, 0, 0]) }.map(|_| ()).map_err(Failure::new)
}

/// Whose key this kernel is signed with for Secure Boot, by the name in the certificate;
/// `None` if nobody has signed it. Whether the signature is a good one is for the firmware
/// to say.
///
/// It is read from the place where the system keeps the files that start it. What the
/// computer has started was a copy of those.
pub fn signer() -> Result<Option<String>, Error> {
    Ok(kernel_signer()?.map(|signer| signer.name.unwrap_or_else(|| "?".into())))
}

/// The same, with the certificate.
pub(crate) fn kernel_signer() -> Result<Option<Signer>, Error> {
    let kernel = versions::kept(&system::version(), versions::KERNEL_FILE);
    signature::signer(|at, into: &mut [u8]| fs::read_at(&kernel, at, into))
}

/// Has the system use the variables of the firmware again, if it leaves them alone because two
/// starts ended with that ([`Info::firmware_left_alone`]). If it happens once more the first
/// time is forgiven again. This is for an administrator.
pub fn try_the_firmware_again() -> Result<(), Failure> {
    // SAFETY: the call takes no argument.
    unsafe { sys::ask(call::FIRMWARE_AGAIN, [0; 6]) }.map(|_| ()).map_err(Failure::new)
}

/// Why a variable could not be read or written, or the next start cannot be asked for
/// something: "the firmware reported an error (SetVariable answers OUT_OF_RESOURCES)". In
/// English as it stands, and through [`crate::lang::shown`] in the language of the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// [`Error::NotOffered`] if there are no variables to use, or nobody who would do it at
    /// the next start, and [`Error::FirmwareError`] if the firmware has said that it cannot
    /// do it.
    pub error: Error,
    /// What the system adds to it, in the language of the user. Empty for nothing.
    why: String,
}

impl Failure {
    /// Has to be made before the program asks the system for anything else.
    fn new(error: Error) -> Self {
        let why = match error {
            Error::NotOffered
            | Error::FirmwareError
            | Error::NotAllowed
            | Error::InUse
            | Error::Corrupt
            | Error::Unsupported => fs::error_detail(),
            _ => String::new(),
        };
        Self { error, why }
    }
}

impl Say for Failure {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        if self.why.is_empty() {
            self.error.say(to)
        } else {
            to.say("{error} ({why})", &[("error", &self.error), ("why", &Plain(&self.why))])
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// Makes `None` of a failure that only says that this computer has no variables to
/// use, for whoever does without them.
pub fn if_offered<T>(result: Result<T, Failure>) -> Result<Option<T>, Failure> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(failure) if failure.error == Error::NotOffered => Ok(None),
        Err(failure) => Err(failure),
    }
}

/// Reads a variable, one of those that may be read. `None` if the firmware does not
/// have it, which is quite usual: there is a `BootNext` only between the wish and the
/// start.
pub fn read(name: &str) -> Result<Option<Vec<u8>>, Failure> {
    let mut value = alloc::vec![0; MAX_BYTES];
    let ((name_at, name_len), (value_at, value_len)) = (sys::span(name.as_bytes()), sys::span_mut(&mut value));
    // SAFETY: the kernel reads the name, and writes at most `value_len` bytes to the
    // buffer, which is this function's.
    match unsafe { sys::ask(call::FIRMWARE_READ, [name_at, name_len, value_at, value_len, 0, 0]) } {
        Ok(length) => {
            value.truncate(length as usize);
            Ok(Some(value))
        }
        Err(Error::NotFound) => Ok(None),
        Err(error) => Err(Failure::new(error)),
    }
}

/// Writes a variable, one of those that may be written, for every start from now on;
/// without any data, takes it away. What is not a value for this variable is
/// [`Error::BadArgument`].
pub fn write(name: &str, data: &[u8]) -> Result<(), Failure> {
    let ((name_at, name_len), (data_at, data_len)) = (sys::span(name.as_bytes()), sys::span(data));
    // SAFETY: the kernel only reads both.
    unsafe { sys::ask(call::FIRMWARE_WRITE, [name_at, name_len, data_at, data_len, 0, 0]) }
        .map(|_| ())
        .map_err(Failure::new)
}

/// The variables, for [`entry::install_entry`] and its kind. What those say about an
/// error is in the language of the user.
pub struct Firmware;

impl Variables for Firmware {
    fn read(&mut self, name: &str) -> Result<Option<Vec<u8>>, String> {
        read(name).map_err(|failure| shown(&failure).to_string())
    }

    fn write(&mut self, name: &str, data: &[u8]) -> Result<(), String> {
        write(name, data).map_err(|failure| shown(&failure).to_string())
    }
}

/// Reads a variable that has numbers of entries in it.
fn numbers(name: &str) -> Result<Vec<u16>, Failure> {
    let value = read(name)?.unwrap_or_default();
    Ok(value.as_chunks::<2>().0.iter().map(|&pair| u16::from_le_bytes(pair)).collect())
}

/// The numbers of the entries in the order in which the firmware tries them.
pub fn order() -> Result<Vec<u16>, Failure> {
    numbers("BootOrder")
}

/// Has the firmware try the entries in this order. Those that are not in it stay, and
/// can be chosen in its menu.
pub fn set_order(order: &[u16]) -> Result<(), Failure> {
    let bytes: Vec<u8> = order.iter().flat_map(|number| number.to_le_bytes()).collect();
    write("BootOrder", &bytes)
}

/// What the entry with this number says. `None` if there is none, or if what is there
/// cannot be read.
pub fn entry(number: u16) -> Result<Option<LoadOption>, Failure> {
    Ok(read(&alloc::format!("Boot{number:04X}"))?.as_deref().and_then(LoadOption::parse))
}

/// The entry that this start came from, if the firmware says so.
pub fn current() -> Result<Option<u16>, Failure> {
    Ok(numbers("BootCurrent")?.first().copied())
}

/// The entry that the next start takes, once, if somebody has asked for one.
pub fn next() -> Result<Option<u16>, Failure> {
    Ok(numbers("BootNext")?.first().copied())
}

/// Has the next start take the entry with this number, once; `None` takes the wish back.
pub fn set_next(number: Option<u16>) -> Result<(), Failure> {
    match number {
        Some(number) => write("BootNext", &number.to_le_bytes()),
        None => write("BootNext", &[]),
    }
}

/// Makes an entry for a file on a partition, or finds the one there is, and puts it first
/// in the order. Answers its number.
pub fn install_entry(option: &LoadOption) -> Result<u16, entry::EntryError> {
    entry::install_entry(&mut Firmware, option)
}

/// Takes away every entry of DuffOS for the partition with this GUID, and answers how many
/// there were.
pub fn remove_entry(partition: Guid) -> Result<usize, entry::EntryError> {
    entry::remove_entry(&mut Firmware, partition)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_system_says_about_its_start() {
        let mut record = BootInfo::empty();
        let nothing = Info::from(record);
        assert_eq!((nothing.disk, nothing.partition, nothing.root, nothing.refused), (None, None, None, None));
        assert_eq!((nothing.before, nothing.failed), (None, None));
        assert!(!nothing.safe && !nothing.manager && !nothing.live && !nothing.firmware_left_alone);
        assert_eq!(nothing.secure_boot, SecureBoot::NotOffered);
        assert_eq!((nothing.offers.len(), nothing.next), (0, None));

        record.flags = abi::MANAGER | abi::SAFE | abi::WENT_BACK;
        record.secure_boot = abi::SECURE_BOOT_SETUP;
        record.set_versions("0.8.0", "0.6.0", "0.8.0");
        record.boot_disk = 1;
        // A stick with a table of the older kind.
        (record.boot_partition, record.boot_first, record.boot_sectors) = (1, 2048, 4096);
        (record.root_disk, record.root_partition, record.root_guid) = (0, 2, [7; 16]);
        let info = Info::from(record);
        assert!(info.manager && info.safe && !info.recovery && !info.trial && !info.live);
        assert_eq!(info.refused.as_deref(), Some("0.8.0"));
        assert_eq!((info.before.as_deref(), info.failed.as_deref()), (Some("0.6.0"), Some("0.8.0")));
        assert_eq!(info.secure_boot, SecureBoot::SetupMode);
        assert_eq!(info.disk, Some(1));
        assert_eq!(info.partition, Some(BootPartition { number: 1, first: 2048, sectors: 4096, guid: None }));
        assert_eq!(info.root, Some(Root { disk: 0, partition: 2, guid: Guid([7; 16]) }));

        // And something that only a system to come knows.
        record.offers = 1 << abi::NEXT_SAFE | 1 << abi::NEXT_FIRMWARE | 1 << 30;
        record.next = abi::NEXT_FIRMWARE;
        record.flags = abi::MANAGER | abi::FIRMWARE_LEFT_ALONE;
        let info = Info::from(record);
        assert!(info.manager && info.firmware_left_alone && !info.safe);
        assert_eq!(info.offers, [NextStart::Safe, NextStart::Firmware]);
        assert_eq!(info.next, Some(NextStart::Firmware));
    }

    #[test]
    fn whoever_does_without_the_variables_hears_of_no_error() {
        let failed = |error| Failure { error, why: "SetVariable answers WRITE_PROTECTED".into() };
        assert_eq!(if_offered(Ok(3)), Ok(Some(3)));
        assert_eq!(if_offered::<()>(Err(failed(Error::NotOffered))), Ok(None));
        let refused = failed(Error::FirmwareError);
        assert_eq!(refused.to_string(), "the firmware reported an error (SetVariable answers WRITE_PROTECTED)");
        assert_eq!(if_offered::<()>(Err(refused.clone())), Err(refused));
    }
}
