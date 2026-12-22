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

use duffos_fs::block::{BlockDevice, BlockError, SECTOR_SIZE, check_range};
use duffos_fs::disk::{About, Disk};
use duffos_kcore::pieces::{Part, parts};

/// Memory used as a disk. The memory is in pieces of equal size, which need
/// not be next to each other.
pub struct RamDisk {
    /// Address of each piece. All RAM is identity mapped, so this is where
    /// the kernel reaches it.
    chunks: &'static [u64],
    /// Size of each piece in bytes.
    chunk_bytes: usize,
    sectors: u64,
}

impl RamDisk {
    /// Makes a disk of `bytes` bytes out of the pieces of memory at the
    /// addresses `chunks`, each `chunk_bytes` long. Returns `None` if the
    /// sizes do not go together: the disk and its pieces must be a whole
    /// number of sectors, and the pieces must hold all of the disk.
    ///
    /// # Safety
    ///
    /// For as long as the disk exists, every piece must be memory that is
    /// mapped readable and writable and that nothing else uses.
    pub unsafe fn new(chunks: &'static [u64], chunk_bytes: u64, bytes: u64) -> Option<Self> {
        let sector = SECTOR_SIZE as u64;
        if bytes == 0 || !bytes.is_multiple_of(sector) || chunk_bytes == 0 || !chunk_bytes.is_multiple_of(sector) {
            return None;
        }
        if (chunks.len() as u64).checked_mul(chunk_bytes)? < bytes || chunks.contains(&0) {
            return None;
        }
        Some(Self {
            chunks,
            chunk_bytes: usize::try_from(chunk_bytes).ok()?,
            sectors: bytes / sector,
        })
    }

    /// Where in memory a part of the disk is.
    fn address(&self, part: Part) -> usize {
        self.chunks[part.piece] as usize + part.offset
    }
}

impl BlockDevice for RamDisk {
    fn sector_count(&self) -> u64 {
        self.sectors
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        check_range(self.sectors, lba, buffer.len())?;
        let mut rest = buffer;
        for part in parts(lba * SECTOR_SIZE as u64, rest.len(), self.chunk_bytes) {
            let (now, later) = rest.split_at_mut(part.len);
            // SAFETY: `check_range` has made sure that the request lies
            // within the disk, and a part lies within one piece of it, so
            // these `part.len` bytes are memory of the disk. `new` was
            // promised that this memory is the driver's alone, so it does
            // not overlap the caller's buffer.
            unsafe { core::ptr::copy_nonoverlapping(self.address(part) as *const u8, now.as_mut_ptr(), part.len) };
            rest = later;
        }
        Ok(())
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        check_range(self.sectors, lba, data.len())?;
        let mut rest = data;
        for part in parts(lba * SECTOR_SIZE as u64, rest.len(), self.chunk_bytes) {
            let (now, later) = rest.split_at(part.len);
            // SAFETY: as in `read`, in the other direction.
            unsafe { core::ptr::copy_nonoverlapping(now.as_ptr(), self.address(part) as *mut u8, part.len) };
            rest = later;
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
