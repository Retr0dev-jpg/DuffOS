//! A disk that writes down what it is told, and what a power cut can leave of it.

use std::collections::HashMap;
use std::rc::Rc;

use duffos_fs::block::{BlockDevice, BlockError, SECTOR_SIZE, check_range};
use duffos_fs::fat32::{Fat32, Format, format};

use super::{Rng, moment};

type Sector = [u8; SECTOR_SIZE];

/// What is on a disk. Only what is not zero takes memory, and a copy shares it.
#[derive(Clone)]
pub struct Contents {
    sectors: u64,
    there: Rc<HashMap<u64, Rc<Sector>>>,
}

/// Something a disk was told.
#[derive(Clone)]
pub enum Event {
    Write { lba: u64, data: Rc<[u8]> },
    Flush,
}

impl BlockDevice for Contents {
    fn sector_count(&self) -> u64 {
        self.sectors
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        check_range(self.sectors, lba, buffer.len())?;
        for (at, sector) in (lba..).zip(buffer.as_chunks_mut::<SECTOR_SIZE>().0) {
            *sector = self.there.get(&at).map_or([0; SECTOR_SIZE], |sector| **sector);
        }
        Ok(())
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        check_range(self.sectors, lba, data.len())?;
        let there = Rc::make_mut(&mut self.there);
        for (at, sector) in (lba..).zip(data.as_chunks::<SECTOR_SIZE>().0) {
            if sector.iter().all(|&byte| byte == 0) {
                there.remove(&at);
            } else {
                there.insert(at, Rc::new(*sector));
            }
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        Ok(())
    }
}

/// A disk with an empty FAT32 volume. Its clusters are as small as they can be, so that
/// folders and files have several.
pub fn empty() -> Contents {
    let mut contents = Contents { sectors: 68_000, there: Rc::default() };
    let made = moment(super::NOW);
    let wanted = Format { label: "SAFE", serial: 7, hidden_sectors: 0, cluster_bytes: Some(512), made };
    format(&mut contents, &wanted, &mut |_, _| {}).unwrap();
    contents
}

/// Mounts the volume without looking at it.
pub fn mount_blindly<D: BlockDevice>(device: D) -> Fat32<D> {
    Fat32::mount(device, || moment(super::NOW)).unwrap()
}

/// Mounts the volume as the kernel does after a power cut: with a check. Says whether
/// everything is in order with it.
pub fn mount_any<D: BlockDevice>(device: D) -> (Fat32<D>, bool) {
    let mut volume = mount_blindly(device);
    let is_sound = volume.check().is_ok_and(|report| report.damage.is_none());
    (volume, is_sound)
}

/// Mounts a volume that is in order.
pub fn mount<D: BlockDevice>(device: D) -> Fat32<D> {
    let (volume, is_sound) = mount_any(device);
    assert!(is_sound);
    volume
}

/// A disk that does what it is told and writes it down.
pub struct Recorder {
    pub contents: Contents,
    pub events: Vec<Event>,
}

impl BlockDevice for Recorder {
    fn sector_count(&self) -> u64 {
        self.contents.sectors
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        self.contents.read(lba, buffer)
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        self.events.push(Event::Write { lba, data: data.into() });
        self.contents.write(lba, data)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.events.push(Event::Flush);
        Ok(())
    }
}

/// What a power cut took of what the disk was told since the last flush.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Lost {
    Nothing,
    Everything,
    /// The last write and nothing else.
    Last,
    /// Some sectors, by this throw of the dice.
    Some(u64),
}

/// What is on the medium when the power goes after each event. `see` gets the number of
/// events, what was lost, and the disk.
pub fn each_cut(before: &Contents, events: &[Event], ways: &[Lost], mut see: impl FnMut(usize, Lost, Contents)) {
    // Everything up to the last flush is on the medium.
    let mut safe = before.clone();
    let mut since: Vec<(u64, Rc<[u8]>)> = Vec::new();
    for (index, event) in events.iter().enumerate() {
        match event {
            Event::Flush => {
                for (lba, data) in since.drain(..) {
                    safe.write(lba, &data).unwrap();
                }
            }
            Event::Write { lba, data } => since.push((*lba, data.clone())),
        }
        for &lost in ways {
            if since.is_empty() && lost != Lost::Everything {
                continue;
            }
            let mut medium = safe.clone();
            let mut dice = match lost {
                Lost::Some(seed) => Rng::new(seed ^ (index as u64) << 16),
                _ => Rng::new(0),
            };
            for (number, (lba, data)) in since.iter().enumerate() {
                if lost == Lost::Everything || lost == Lost::Last && number + 1 == since.len() {
                    continue;
                }
                for (at, sector) in (*lba..).zip(data.chunks(SECTOR_SIZE)) {
                    if !matches!(lost, Lost::Some(_)) || dice.next() & 0x100 != 0 {
                        medium.write(at, sector).unwrap();
                    }
                }
            }
            see(index + 1, lost, medium);
        }
    }
}
