//! Files that the firmware reads, while it still runs the computer.
//!
//! It shows every volume with FAT that it finds. Those that belong to DuffOS are on the
//! disk of the one a program was started from.

use uefi::boot::{self, OpenProtocolAttributes, OpenProtocolParams, ScopedProtocol, SearchType};
use uefi::proto::ProtocolPointer;
use uefi::proto::device_path::DevicePath;
use uefi::proto::loaded_image::LoadedImage;
use uefi::proto::media::file::{File, FileAttribute, FileMode};
use uefi::proto::media::fs::SimpleFileSystem;
use uefi::{CStr16, Handle, Identify, Status};

/// The firmware hands a file over in pieces of this size.
const PIECE_BYTES: usize = 512;

/// Asks for a protocol and leaves the device with its driver. It is for looking at a
/// device, for as long as nothing else happens to it.
fn look_at<P: ProtocolPointer + ?Sized>(handle: Handle) -> uefi::Result<ScopedProtocol<P>> {
    let params = OpenProtocolParams { handle, agent: boot::image_handle(), controller: None };
    // SAFETY: the functions of this module use the protocol before they return and call
    // nothing meanwhile that takes the device away. There is one processor, and nobody
    // else runs on it.
    unsafe { boot::open_protocol::<P>(params, OpenProtocolAttributes::GetProtocol) }
}

/// The volume this program was started from.
pub fn own_volume() -> Option<Handle> {
    look_at::<LoadedImage>(boot::image_handle()).ok()?.get()?.device()
}

/// The bytes of a device path up to its last node, which is the one that tells the
/// partitions of a disk apart.
fn path_of_disk(path: &DevicePath) -> &[u8] {
    let mut total = 0;
    let mut last = 0;
    for node in path.node_iter() {
        last = usize::from(node.length());
        total += last;
    }
    path.as_bytes().get(..total - last).unwrap_or(&[])
}

/// Whether two volumes are on the same disk.
fn is_beside(volume: Handle, other: Handle) -> bool {
    let (Ok(path), Ok(other)) = (look_at::<DevicePath>(volume), look_at::<DevicePath>(other)) else {
        return false;
    };
    let disk = path.get().map(path_of_disk).filter(|disk| !disk.is_empty());
    disk.is_some() && disk == other.get().map(path_of_disk)
}

/// The other volumes on the disk of this one.
pub fn volumes_beside(own: Handle) -> impl Iterator<Item = Handle> {
    let all = boot::locate_handle_buffer(SearchType::ByProtocol(&SimpleFileSystem::GUID)).ok();
    let mut index = 0;
    let every = core::iter::from_fn(move || {
        index += 1;
        all.as_ref()?.get(index - 1).copied()
    });
    every.filter(move |&volume| volume != own && is_beside(own, volume))
}

/// Reads the beginning of a file on a volume, as much of it as there is room for, and says
/// how much that is. `Ok(None)` if the volume has no such file.
pub fn read_beginning(volume: Handle, path: &CStr16, room: &mut [u8]) -> Result<Option<usize>, Status> {
    let mut used = 0;
    let limit = room.len();
    let found = read_pieces(volume, path, limit, &mut |piece| {
        room[used..used + piece.len()].copy_from_slice(piece);
        used += piece.len();
    })?;
    Ok(found.then_some(used))
}

/// Shows `take` a file on a volume, up to `limit` bytes of it, which the firmware reads
/// piece by piece. `Ok(false)` if the volume has no such file.
pub fn read_pieces(volume: Handle, path: &CStr16, limit: usize, take: &mut dyn FnMut(&[u8])) -> Result<bool, Status> {
    let mut file_system = look_at::<SimpleFileSystem>(volume).map_err(|error| error.status())?;
    let file_system = file_system.get_mut().ok_or(Status::UNSUPPORTED)?;
    let mut root = file_system.open_volume().map_err(|error| error.status())?;
    let handle = match root.open(path, FileMode::Read, FileAttribute::empty()) {
        Ok(handle) => handle,
        Err(error) if error.status() == Status::NOT_FOUND => return Ok(false),
        Err(error) => return Err(error.status()),
    };
    let mut file = handle.into_regular_file().ok_or(Status::UNSUPPORTED)?;
    let mut piece = [0u8; PIECE_BYTES];
    let mut left = limit;
    while left > 0 {
        match file.read(&mut piece[..left.min(PIECE_BYTES)]) {
            Ok(0) => break,
            Ok(read) => {
                take(&piece[..read]);
                left -= read;
            }
            Err(error) => return Err(error.status()),
        }
    }
    Ok(true)
}
