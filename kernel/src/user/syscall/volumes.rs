//! Calls 160 to 175: volumes, and more about files.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use duffos_abi::volume as abi;
use duffos_abi::{Error, VolumeRecord, call};
use duffos_fs::probe::Content;
use duffos_fs::{FsError, VolumeKind, words};
use duffos_guard::asks::Word;
use duffos_guard::rules::Need;

use super::Outcome;
use super::files::{failed, path_for, take_to};
use crate::boot::origin;
use crate::drivers::disk;
use crate::{fs, rights};
use crate::user::Process;
use crate::user::access::{copy_out, path_in, text_out, unused};
use crate::volumes::{self, At, Info};

pub(super) fn call(process: &Arc<Process>, number: u64, a: [u64; 6]) -> Outcome {
    let result = match number {
        call::FS_SYNC => fs_sync(process, a[0], a[1]),
        call::FS_REPLACE => take_to(process, [a[0], a[1], a[2], a[3]], fs::replace),
        call::FS_VOLUME => unused(&a[4..]).and_then(|()| fs_volume(process, a[0], a[1], a[2], a[3])),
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
    path_for(process, &path, Need::See, fs::sync)?;
    Ok(0)
}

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
fn push_record(bytes: &mut Vec<u8>, info: &Info, is_root: bool) {
    let is_open = info.path.is_some();
    let is_encrypted = matches!(info.content, Content::Encrypted | Content::BitLocker | Content::Luks);
    let flags = [
        (is_root, abi::ROOT),
        (is_open, abi::OPEN),
        (info.is_removable, abi::REMOVABLE),
        (info.is_read_only, abi::READ_ONLY),
        (info.is_damaged, abi::DAMAGED),
        (info.progress.is_some(), abi::BUSY),
        (info.is_system, abi::SYSTEM),
        (is_encrypted, abi::ENCRYPTED),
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
        cluster_bytes: info.cluster_bytes,
        name_len: info.name.len() as u16,
        path_len: path.len() as u16,
    };
    let end = bytes.len() + VolumeRecord::record_len(info.name.len() + path.len());
    bytes.extend_from_slice(duffos_abi::bytes_of(&header));
    bytes.extend_from_slice(info.name.as_bytes());
    bytes.extend_from_slice(path.as_bytes());
    bytes.resize(end, 0);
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
        name: info.label,
        path: Some("/".into()),
        is_removable: disk::open(number).is_some_and(|disk| disk.can_be_taken_out()),
        is_system: false,
        is_read_only: health.read_only.is_some(),
        // FAT32 has the mark also while it is changed.
        is_damaged: kind == VolumeKind::Duff && health.marked,
        progress: None,
        total_bytes: info.total_bytes,
        free_bytes: info.free_bytes,
        cluster_bytes: info.cluster_bytes,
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
    let mut bytes = Vec::new();
    match root() {
        Ok(root) => push_record(&mut bytes, &root, true),
        // If that one cannot be used, the others are all there is.
        Err(FsError::NotMounted) => {}
        Err(error) => return Err(failed(process, error)),
    }
    for info in volumes::list() {
        push_record(&mut bytes, &info, false);
    }
    let length = hand_out(process, &bytes, buffer, buffer_len)?;
    if length <= buffer_len {
        process.note_disks(known);
    }
    Ok(length)
}

fn fs_volume(process: &Process, path: u64, path_len: u64, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    let path = path_in(process, path, path_len)?;
    let (info, is_root) = path_for(process, &path, Need::See, |path| match volumes::find(path) {
        At::Root | At::Reserved => Ok((root()?, true)),
        At::Volume(volume, _) => Ok((volume.info(), false)),
        // The folder that they are in is on none.
        At::Folder | At::Nothing => Err(FsError::NotFound),
        At::PulledOut => Err(volumes::PULLED_OUT),
    })?;
    let mut bytes = Vec::new();
    push_record(&mut bytes, &info, is_root);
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
/// to look at the disks again is for whoever may write to them.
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
        abi::CONTROL_OPEN => other_than_root(id).and_then(volumes::open),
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
    done.map_err(|error| failed(process, error))?;
    Ok(0)
}

/// It names the files that are damaged.
fn volume_report(process: &Process, id: u64, buffer: u64, buffer_len: u64) -> Result<u64, Error> {
    rights::permission(process, Word::FilesRead)?;
    let text: String = other_than_root(id).and_then(volumes::report).map_err(|error| failed(process, error))?;
    text_out(process, &text, buffer, buffer_len)
}
