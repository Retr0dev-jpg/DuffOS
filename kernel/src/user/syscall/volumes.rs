//! Calls 160 to 175: volumes, and more about files.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use duffos_abi::volume as abi;
use duffos_abi::{DateTime, Error, VolumeRecord, access, call};
use duffos_fs::access::FIRST_USER;
use duffos_fs::probe::Content;
use duffos_fs::{Access, FsError, Timestamp, VolumeKind, words};
use duffos_guard::asks::Word;
use duffos_guard::rules::Need;
use duffos_net::time::Date;

use super::Outcome;
use super::files::{failed, fs_list_readable, path_for, take_to};
use crate::boot::origin;
use crate::drivers::disk;
use crate::room::NoMemory;
use crate::{disklock, fs, rights, users};
use crate::user::{Process, files};
use crate::user::access::{copy_in, copy_out, path_in, text_out, unused};
use crate::volumes::{self, At, Info};

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::FS_SYNC => fs_sync(process, a[0], a[1]),
        call::FS_REPLACE => take_to(process, [a[0], a[1], a[2], a[3]], |files, from, to| files.replace(from, to)),
        call::FS_VOLUME => unused(&a[4..]).and_then(|()| fs_volume(process, a[0], a[1], a[2], a[3])),
        call::FS_SET_TIME => unused(&a[3..]).and_then(|()| fs_set_time(process, a[0], a[1], a[2])),
        call::FS_ACCESS => unused(&a[4..]).and_then(|()| fs_access(process, a[0], a[1], a[2], a[3])),
        call::FS_LIST_READABLE => unused(&a[5..]).and_then(|()| fs_list_readable(process, [a[0], a[1], a[2], a[3], a[4]])),
        call::FS_CHANGES => unused(&a[2..]).and_then(|()| fs_changes(process, a[0], a[1])),
        call::VOLUME_LIST => unused(&a[2..]).and_then(|()| volume_list(process, a[0], a[1])),
        call::VOLUME_CONTROL => unused(&a[2..]).and_then(|()| volume_control(process, a[0], a[1])),
        call::VOLUME_REPORT => unused(&a[3..]).and_then(|()| volume_report(process, a[0], a[1], a[2])),
        _ => Err(Error::BadCall),
    };
    result.into()
}

/// The path says which volume is meant, whether something is there or not. It changes nothing, so
/// whoever may see what is there may ask for this.
fn fs_sync(process: &Process, path: u64, path_len: u64) -> Result<u64, Error> {
    let path = path_in(process, path, path_len)?;
    path_for(process, &path, Need::See, |_, path| fs::sync(path))?;
    Ok(0)
}

/// Says of a file or folder when it was changed last. That is a change to it like any other.
fn fs_set_time(process: &Process, path: u64, path_len: u64, time: u64) -> Result<u64, Error> {
    let path = path_in(process, path, path_len)?;
    let mut bytes = [0u8; size_of::<DateTime>()];
    copy_in(process, time, &mut bytes)?;
    let time: DateTime = duffos_abi::from_bytes(&bytes).ok_or(Error::BadArgument)?;
    let DateTime { year, month, day, hour, minute, second, .. } = time;
    if time.valid == 0 || !(Date { year, month, day, hour, minute, second }).is_valid() {
        return Err(Error::BadArgument);
    }
    let time = Timestamp { year, month, day, hour, minute, second };
    path_for(process, &path, Need::Write, |files, path| files.set_modified(path, time))?;
    Ok(0)
}

/// Whether what is there is still what it was says no more than reading it again would.
fn fs_changes(process: &Process, path: u64, path_len: u64) -> Result<u64, Error> {
    let path = path_in(process, path, path_len)?;
    path_for(process, &path, Need::Read, |files, path| files.changes(path))
}

/// Whose a file or folder is and who may do what with it, and another answer to that. Only
/// somebody there is can be given something, or the system.
fn fs_access(process: &Process, path: u64, path_len: u64, owner: u64, mode: u64) -> Result<u64, Error> {
    let path = path_in(process, path, path_len)?;
    let owner = (owner != access::KEEP).then_some(owner);
    let mode = (mode != access::KEEP).then_some(mode);
    let every_bit = access::OWNER_READS | access::OWNER_WRITES | access::OTHERS_READ | access::OTHERS_WRITE;
    if mode.is_some_and(|mode| mode & !u64::from(every_bit) != 0) || owner.is_some_and(|owner| !is_somebody(owner)) {
        return Err(Error::BadArgument);
    }
    let found = if owner.is_none() && mode.is_none() {
        path_for(process, &path, Need::See, |files, path| files.access(path))?
    } else {
        rights::with_files(process, |judge| {
            let disk = judge.to_be_given(&path)?;
            judge.files().set_access(&disk, owner.map(|owner| owner as u32), mode.map(|mode| mode as u16))
        })?
    };
    // An answer from the upper half would be an error. No user has such a number.
    let owner = found.owner.min(i32::MAX as u32);
    Ok(u64::from(owner) << 32 | u64::from(found.mode))
}

/// Whether files can belong to this number.
fn is_somebody(number: u64) -> bool {
    let (list, _) = users::all();
    let is_a_user = list.iter().any(|user| u64::from(user.number) == number);
    number == u64::from(access::SYSTEM) || is_a_user || list.is_empty() && number == u64::from(FIRST_USER)
}

/// What the call has for the rights is what the volumes have.
const _: () = {
    assert!(access::SYSTEM == duffos_fs::access::SYSTEM);
    assert!(access::OWNER_READS == Access::OWNER_READS as u32 && access::OWNER_WRITES == Access::OWNER_WRITES as u32);
    assert!(access::OTHERS_READ == Access::OTHERS_READ as u32 && access::OTHERS_WRITE == Access::OTHERS_WRITE as u32);
};

/// The crate of the file systems counts what can be on a volume as programs do.
const _: () = {
    let pairs = [
        (Content::Unknown, abi::UNKNOWN),
        (Content::Empty, abi::EMPTY),
        (Content::Fat32, abi::FAT32),
        (Content::Duff, abi::DUFF),
        (Content::Encrypted, abi::ENCRYPTED_DUFF),
        (Content::Fat16, abi::FAT16),
        (Content::ExFat, abi::EXFAT),
        (Content::Ntfs, abi::NTFS),
        (Content::BitLocker, abi::BITLOCKER),
        (Content::Ext, abi::EXT),
        (Content::Luks, abi::LUKS),
        (Content::Swap, abi::SWAP),
    ];
    let mut index = 0;
    while index < pairs.len() {
        assert!(pairs[index].0 as u32 == pairs[index].1);
        index += 1;
    }
};

/// Adds the record of a volume to `bytes`.
fn push_record(bytes: &mut Vec<u8>, info: &Info, is_root: bool) -> Result<(), NoMemory> {
    let is_open = info.path.is_some();
    let is_encrypted = info.is_encrypted || matches!(info.content, Content::BitLocker | Content::Luks);
    let flags = [
        (is_root, abi::ROOT),
        (is_open, abi::OPEN),
        (info.is_removable, abi::REMOVABLE),
        (info.is_read_only, abi::READ_ONLY),
        (info.is_damaged, abi::DAMAGED),
        (info.progress.is_some(), abi::BUSY),
        (info.is_system, abi::SYSTEM),
        (is_encrypted, abi::ENCRYPTED),
        (info.content == Content::Encrypted, abi::LOCKED),
        (info.is_write_protected, abi::WRITE_PROTECTED),
    ];
    let path = info.path.as_deref().unwrap_or("");
    let header = VolumeRecord {
        id: info.id,
        disk: info.disk as u32,
        partition: info.partition,
        content: info.content as u32,
        flags: flags.iter().filter(|(is_set, _)| *is_set).fold(0, |flags, (_, flag)| flags | flag),
        progress: info.progress.unwrap_or(0),
        total_bytes: info.total_bytes,
        free_bytes: info.free_bytes,
        first_sector: info.first,
        sectors: info.sectors,
        files: info.files.map_or(0, |files| files.there),
        most_files: info.files.map_or(0, |files| files.most),
        cluster_bytes: info.cluster_bytes,
        name_len: info.name.len() as u16,
        path_len: path.len() as u16,
    };
    let length = VolumeRecord::record_len(info.name.len() + path.len());
    let end = bytes.len() + length;
    bytes.try_reserve(length)?;
    bytes.extend_from_slice(duffos_abi::bytes_of(&header));
    bytes.extend_from_slice(info.name.as_bytes());
    bytes.extend_from_slice(path.as_bytes());
    bytes.resize(end, 0);
    Ok(())
}

/// The volume that the system runs from. It is not in the table of the others.
fn root() -> Result<Info, FsError> {
    let info = fs::info()?;
    let (kind, health) = fs::kind_and_health()?;
    let origin = origin::root();
    let number = origin.map_or(0, |root| root.disk);
    Ok(Info {
        id: 0,
        disk: number,
        partition: origin.map_or(0, |root| root.partition),
        content: if kind == VolumeKind::Duff { Content::Duff } else { Content::Fat32 },
        is_encrypted: disklock::is_root_encrypted(),
        name: info.label,
        path: Some("/".into()),
        is_removable: disk::open(number).is_some_and(|disk| disk.can_be_taken_out()),
        is_write_protected: disk::open(number).is_some_and(|disk| disk.is_write_protected()),
        is_system: false,
        is_read_only: health.read_only.is_some(),
        // FAT32 has the mark also while it is changed.
        is_damaged: kind == VolumeKind::Duff && health.marked,
        progress: None,
        total_bytes: info.total_bytes,
        free_bytes: info.free_bytes,
        first: origin.map_or(0, |root| root.first),
        sectors: origin.map_or(0, |root| root.sectors),
        cluster_bytes: info.cluster_bytes,
        files: info.files,
    })
}

/// Hands records to the program if its buffer holds them all. Answers the number of bytes
/// they take either way.
fn hand_out(process: &Process, bytes: &[u8], buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    if bytes.len() as u64 <= buffer_len {
        copy_out(process, buffer, bytes)?;
    }
    Ok(bytes.len() as u64)
}

fn volume_list(process: &Process, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let known = disk::registered();
    let no_memory = |NoMemory| Error::NoMemory;
    let mut bytes = Vec::new();
    match root() {
        Ok(root) => push_record(&mut bytes, &root, true).map_err(no_memory)?,
        // If that one cannot be used, the others are all there is.
        Err(FsError::NotMounted) => {}
        Err(error) => return Err(failed(process, error)),
    }
    for info in volumes::list().map_err(no_memory)? {
        push_record(&mut bytes, &info, false).map_err(no_memory)?;
    }
    let length = hand_out(process, &bytes, buffer, buffer_len)?;
    if length <= buffer_len {
        process.note_disks(known);
    }
    Ok(length)
}

fn fs_volume(process: &Process, path: u64, path_len: u64, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let path = path_in(process, path, path_len)?;
    let (info, is_root) = path_for(process, &path, Need::See, |_, path| match volumes::find(path) {
        At::Root | At::Reserved => Ok((root()?, true)),
        At::Volume(volume, _) => Ok((volume.info(), false)),
        // The folder that they are in is on none.
        At::Folder | At::Nothing => Err(FsError::NotFound),
        At::PulledOut => Err(volumes::PULLED_OUT),
    })?;
    let mut bytes = Vec::new();
    push_record(&mut bytes, &info, is_root).map_err(|NoMemory| Error::NoMemory)?;
    hand_out(process, &bytes, buffer, buffer_len)
}

/// The volume with a number that a program has named, for something that is not done to the
/// one the system runs from.
fn other_than_root(id: u64) -> Result<u32, FsError> {
    match u32::try_from(id) {
        Ok(0) => Err(FsError::NotAllowed(words::RUNS_FROM_IT)),
        Ok(id) => Ok(id),
        Err(_) => Err(FsError::NotFound),
    }
}

/// Whoever may use the files on the volumes may open and close them, as the user may, and have
/// one looked at. A repair may cost files, everybody's, so an administrator says whether; and
/// to look at the disks again is for whoever may write to them. If a program has a file on the
/// volume open, whoever is refused for that is told its name.
fn volume_control(process: &Process, what: u64, id: u64) -> Result<u64, Error> {
    if matches!(what, abi::CONTROL_REPAIR | abi::CONTROL_LOOK_AGAIN) && !process.is_system() {
        return Err(failed(process, FsError::NotAllowed(words::ONLY_BY_THE_SYSTEM)));
    }
    if matches!(what, abi::CONTROL_OPEN | abi::CONTROL_EJECT | abi::CONTROL_CLOSE | abi::CONTROL_CHECK) {
        rights::permission(process, Word::Files)?;
    }
    if what == abi::CONTROL_REPAIR {
        rights::administrator(process)?;
    }
    let done = match what {
        abi::CONTROL_OPEN if id == 0 => Ok(()),
        abi::CONTROL_OPEN => match other_than_root(id).and_then(volumes::open) {
            Err(FsError::Locked) => return open_encrypted(process, id as u32),
            opened => opened,
        },
        abi::CONTROL_EJECT => other_than_root(id).and_then(volumes::eject),
        abi::CONTROL_CLOSE => other_than_root(id).and_then(volumes::close),
        abi::CONTROL_CHECK => other_than_root(id).and_then(|id| volumes::check(id, false)),
        abi::CONTROL_REPAIR => other_than_root(id).and_then(|id| volumes::check(id, true)),
        abi::CONTROL_LOOK_AGAIN if id == 0 => {
            volumes::disk_has_changed(None);
            Ok(())
        }
        _ => return Err(Error::BadArgument),
    };
    done.map_err(|error| {
        // A check does not mind what is open, and is only kept waiting by another one.
        let minds = matches!(what, abi::CONTROL_EJECT | abi::CONTROL_CLOSE | abi::CONTROL_REPAIR);
        let program = u32::try_from(id).ok().filter(|id| minds && !volumes::is_busy(*id)).and_then(files::open_on);
        rights::refused_by(process, error, program)
    })?;
    Ok(0)
}

/// Opens an encrypted volume. The user is asked for its password, and the program hears only
/// what came of it.
fn open_encrypted(process: &Process, id: u32) -> Result<u64, Error> {
    match volumes::unlock(id, &|| process.is_killed()) {
        Ok(true) => Ok(0),
        Ok(false) if process.is_killed() => Err(Error::Interrupted),
        Ok(false) => Err(Error::Cancelled),
        Err(error) => Err(failed(process, error)),
    }
}

/// It names the files that are damaged.
fn volume_report(process: &Process, id: u64, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    rights::permission(process, Word::FilesRead)?;
    let text: String = other_than_root(id).and_then(volumes::report).map_err(|error| failed(process, error))?;
    text_out(process, &text, buffer, buffer_len)
}
