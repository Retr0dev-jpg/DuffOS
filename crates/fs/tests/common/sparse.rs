//! A disk that can be larger than the memory of this computer.

use std::collections::HashMap;

use duffos_fs::block::{BlockDevice, BlockError, SECTOR_SIZE, check_range};

/// A disk of any size that takes memory only for what is not zero. It
/// refuses, as a real one does, what is not whole sectors of its own.
#[derive(Clone)]
pub struct SparseDisk {
    pages: HashMap<u64, Box<[u8; 4096]>>,
    pub bytes: u64,
    native: u32,
}

impl SparseDisk {
    pub fn new(bytes: u64, native: u32) -> Self {
        Self { pages: HashMap::new(), bytes, native }
    }

    pub fn get(&self, at: u64, buffer: &mut [u8]) {
        let mut done = 0;
        while done < buffer.len() {
            let place = at + done as u64;
            let within = (place % 4096) as usize;
            let length = (buffer.len() - done).min(4096 - within);
            let part = &mut buffer[done..done + length];
            match self.pages.get(&(place / 4096)) {
                Some(page) => part.copy_from_slice(&page[within..within + length]),
                None => part.fill(0),
            }
            done += length;
        }
    }

    pub fn put(&mut self, at: u64, data: &[u8]) {
        let mut done = 0;
        while done < data.len() {
            let place = at + done as u64;
            let within = (place % 4096) as usize;
            let part = &data[done..data.len().min(done + 4096 - within)];
            if part.iter().any(|&byte| byte != 0) || self.pages.contains_key(&(place / 4096)) {
                let page = self.pages.entry(place / 4096).or_insert_with(|| Box::new([0; 4096]));
                page[within..within + part.len()].copy_from_slice(part);
            }
            done += part.len();
        }
    }

    fn check(&self, lba: u64, bytes: usize) -> Result<(), BlockError> {
        check_range(self.sector_count(), lba, bytes)?;
        let native = self.native as u64;
        let whole = (lba * SECTOR_SIZE as u64).is_multiple_of(native) && (bytes as u64).is_multiple_of(native);
        if whole { Ok(()) } else { Err(BlockError::OutOfRange) }
    }
}

impl BlockDevice for SparseDisk {
    fn sector_count(&self) -> u64 {
        self.bytes / SECTOR_SIZE as u64
    }

    fn native_sector_bytes(&self) -> u32 {
        self.native
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.check(lba, buffer.len())?;
        self.get(lba * SECTOR_SIZE as u64, buffer);
        Ok(())
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.check(lba, data.len())?;
        self.put(lba * SECTOR_SIZE as u64, data);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        Ok(())
    }
}
