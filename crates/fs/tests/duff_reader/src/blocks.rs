//! Reads blocks of a volume, with the images of the log in their places.

use std::collections::BTreeMap;

use crate::BLOCK;
use crate::source::Source;

/// The images that count, by the block each belongs to.
pub type Images = BTreeMap<u32, Vec<u8>>;

pub struct Blocks<'a> {
    source: &'a mut dyn Source,
    images: &'a Images,
}

impl<'a> Blocks<'a> {
    pub fn new(source: &'a mut dyn Source, images: &'a Images) -> Self {
        Self { source, images }
    }

    /// One block.
    pub fn read(&mut self, block: u32) -> Result<Vec<u8>, String> {
        if let Some(image) = self.images.get(&block) {
            return Ok(image.clone());
        }
        let mut bytes = vec![0; BLOCK];
        self.source.read_at(u64::from(block) * BLOCK as u64, &mut bytes)?;
        Ok(bytes)
    }

    /// Shows `count` blocks from the block `first` on, all of them read at
    /// once. If that is not possible, each of them is tried by itself.
    pub fn show(&mut self, first: u32, count: u32, mut visit: impl FnMut(u32, Result<&[u8], String>)) {
        let mut bytes = vec![0; count as usize * BLOCK];
        if self.source.read_at(u64::from(first) * BLOCK as u64, &mut bytes).is_ok() {
            for (block, image) in self.images.range(first..first + count) {
                let at = (block - first) as usize * BLOCK;
                bytes[at..at + BLOCK].copy_from_slice(image);
            }
            for (block, bytes) in (first..).zip(bytes.as_chunks::<BLOCK>().0) {
                visit(block, Ok(bytes));
            }
        } else {
            for block in first..first + count {
                let bytes = self.read(block);
                visit(block, bytes.as_deref().map_err(Clone::clone));
            }
        }
    }
}
