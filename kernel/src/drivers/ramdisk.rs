//! A disk whose sectors are kept in memory.
//!
//! When DuffOS is started from a live medium (the ISO), the firmware reads a
//! small disk image from that medium into memory before the kernel takes
//! over (see `boot::load_live_image`). This driver presents the memory as a
//! disk, so that the partition table and the file system on it are found and
//! used like those of any other disk.
//!
//! What is written to it changes the copy in memory only, never the medium,
//! and is gone when the computer is switched off or restarted.
//!
//! The image has room for what somebody saves there, and nobody can say beforehand how much that will be. So a
//! piece of it with nothing but zeros takes no memory, neither when it is loaded nor when it is read. It gets some
//! as soon as something else is written into it, and if there is none to spare, it is that which fails.

use alloc::vec::Vec;

use duffos_fs::block::{BlockDevice, BlockError, SECTOR_SIZE, check_range};
use duffos_fs::disk::{About, Disk};
use duffos_kcore::pieces::parts;

use crate::room;

/// Memory used as a disk. The memory is in pieces of equal size, which need
/// not be next to each other.
pub struct RamDisk {
    /// `None` for one with nothing but zeros in it.
    pieces: Vec<Option<&'static mut [u8]>>,
    /// Size of each piece in bytes.
    piece_bytes: usize,
    sectors: u64,
}

impl RamDisk {
    /// Makes a disk of `bytes` bytes out of the pieces of memory at the
    /// addresses `pieces`, each `piece_bytes` long; an address of zero is a piece with
    /// nothing but zeros in it. Returns `None` if the
    /// sizes do not go together: the disk and its pieces must be a whole
    /// number of sectors, and the pieces must hold all of the disk.
    ///
    /// # Safety
    ///
    /// Every piece must be memory that is mapped readable and writable, and from now on
    /// nothing else uses it.
    pub unsafe fn new(pieces: &[u64], piece_bytes: u64, bytes: u64) -> Option<Self> {
        let sector = SECTOR_SIZE as u64;
        if bytes == 0 || !bytes.is_multiple_of(sector) || piece_bytes == 0 || !piece_bytes.is_multiple_of(sector) {
            return None;
        }
        if (pieces.len() as u64).checked_mul(piece_bytes)? < bytes {
            return None;
        }
        let piece_bytes = usize::try_from(piece_bytes).ok()?;
        // SAFETY: the caller promises that this memory is there and is the disk's alone. All RAM is identity
        // mapped, so its address is where the kernel reaches it, and any byte is a good one.
        let piece = |&address: &u64| (address != 0).then(|| unsafe { core::slice::from_raw_parts_mut(address as *mut u8, piece_bytes) });
        Some(Self { pieces: room::gather(pieces.iter().map(piece)).ok()?, piece_bytes, sectors: bytes / sector })
    }
}

impl BlockDevice for RamDisk {
    fn sector_count(&self) -> u64 {
        self.sectors
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        check_range(self.sectors, lba, buffer.len())?;
        let mut rest = buffer;
        for part in parts(lba * SECTOR_SIZE as u64, rest.len(), self.piece_bytes) {
            let (now, later) = rest.split_at_mut(part.len);
            match &self.pieces[part.piece] {
                Some(piece) => now.copy_from_slice(&piece[part.offset..][..part.len]),
                None => now.fill(0),
            }
            rest = later;
        }
        Ok(())
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        check_range(self.sectors, lba, data.len())?;
        let mut rest = data;
        for part in parts(lba * SECTOR_SIZE as u64, rest.len(), self.piece_bytes) {
            let (now, later) = rest.split_at(part.len);
            rest = later;
            let place = &mut self.pieces[part.piece];
            if place.is_none() {
                if now.iter().all(|&byte| byte == 0) {
                    continue;
                }
                // The disk is there for as long as the system runs.
                *place = Some(room::zeros(self.piece_bytes).map_err(|_| BlockError::NoMemory)?.leak());
            }
            if let Some(piece) = place {
                piece[part.offset..][..part.len].copy_from_slice(now);
            }
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        // There is nothing between a write and the memory it changes.
        Ok(())
    }
}

impl Disk for RamDisk {
    fn about(&self) -> About {
        About {
            model: "RAM disk".into(),
            ..About::default()
        }
    }

    fn stop(&mut self, _power_off: bool) -> Result<&'static str, BlockError> {
        Ok("its contents are not kept")
    }
}
