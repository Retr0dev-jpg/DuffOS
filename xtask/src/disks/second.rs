//! The second reader of DuffFS for the disks of this computer. It was made from
//! `docs/DUFFFS.md` by somebody who had not seen the driver of the kernel
//! (`crates/fs/tests/duff_reader`), so what the two find is what the document says.

use duffos_duff_reader::{self as reader, Kind, Source, Volume};
use duffos_fs::block::{BlockDevice, SECTOR_SIZE};
use duffos_fs::duff::BLOCKS_ASIDE;

use crate::Result;

/// A disk for the second reader, which asks for any bytes and not for sectors.
pub struct Bytes<'a>(pub &'a mut dyn BlockDevice);

impl Source for Bytes<'_> {
    fn bytes(&self) -> u64 {
        self.0.sector_count() * SECTOR_SIZE as u64
    }

    fn read_at(&mut self, at: u64, into: &mut [u8]) -> std::result::Result<(), String> {
        let in_front = (at % SECTOR_SIZE as u64) as usize;
        let mut around = vec![0; (in_front + into.len()).next_multiple_of(SECTOR_SIZE)];
        self.0.read(at / SECTOR_SIZE as u64, &mut around).map_err(|e| e.to_string())?;
        into.copy_from_slice(&around[in_front..][..into.len()]);
        Ok(())
    }
}

/// What the second reader has to say about a volume.
#[derive(Debug, PartialEq, Eq)]
pub struct Opinion {
    pub files: u32,
    pub folders: u32,
    /// What was removed and still has its blocks: the driver gives them back as soon as
    /// it opens the volume.
    pub in_attic: u32,
    /// The changes that a power cut has left in the journal, and that count.
    pub changes: u32,
    /// The room for files: without the blocks that are kept aside.
    pub free_bytes: u64,
    /// What is wrong, and what does no harm, a line each.
    pub faults: Vec<String>,
    pub remarks: Vec<String>,
    /// Whether anything is wrong that every check has to find.
    pub is_damaged: bool,
}

impl Opinion {
    pub fn of(volume: &Volume) -> Self {
        let lines = |findings: &reader::Findings| findings.to_string().lines().map(String::from).collect();
        let tree = volume.tree();
        let folders = tree.iter().filter(|item| item.node.kind == Kind::Folder).count() as u32;
        Self {
            files: tree.len() as u32 - folders,
            folders,
            in_attic: volume.attic().len() as u32,
            changes: volume.journal.records.len() as u32,
            free_bytes: u64::from(volume.free_blocks.saturating_sub(BLOCKS_ASIDE)) * reader::BLOCK as u64,
            faults: lines(&volume.faults),
            remarks: lines(&volume.remarks),
            is_damaged: volume.faults.must_be_found(),
        }
    }
}

/// Reads a whole volume as it is, with what the journal has. Nothing is written.
pub fn look(disk: &mut dyn BlockDevice) -> Result<Opinion> {
    Ok(Opinion::of(&reader::read(&mut Bytes(disk))?))
}
