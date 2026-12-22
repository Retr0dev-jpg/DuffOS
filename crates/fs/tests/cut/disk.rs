//! A disk in memory that writes down what it is told, and what a power cut
//! can leave of it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

use duffos_fs::block::{BlockDevice, BlockError, SECTOR_SIZE, check_range};

use super::Rng;

pub type Sector = [u8; SECTOR_SIZE];

/// What is on a disk: an image, and the sectors that differ from it. A copy
/// costs no more than those.
#[derive(Clone)]
pub struct Contents {
    image: Rc<Vec<u8>>,
    changed: HashMap<u64, Sector>,
}

impl Contents {
    pub fn new(image: Vec<u8>) -> Self {
        Self {
            image: Rc::new(image),
            changed: HashMap::new(),
        }
    }

    /// The whole of it in one piece.
    pub fn image(&self) -> Vec<u8> {
        let mut image = self.image.to_vec();
        for (lba, sector) in &self.changed {
            image[*lba as usize * SECTOR_SIZE..][..SECTOR_SIZE].copy_from_slice(sector);
        }
        image
    }

    pub fn write(&mut self, lba: u64, data: &[u8]) {
        for (index, sector) in data.as_chunks().0.iter().enumerate() {
            self.changed.insert(lba + index as u64, *sector);
        }
    }

    pub fn sector(&self, lba: u64) -> Sector {
        let mut sector = [0; SECTOR_SIZE];
        self.read(lba, &mut sector);
        sector
    }

    fn read(&self, lba: u64, buffer: &mut [u8]) {
        for (index, sector) in buffer.as_chunks_mut::<SECTOR_SIZE>().0.iter_mut().enumerate() {
            let lba = lba + index as u64;
            match self.changed.get(&lba) {
                Some(changed) => *sector = *changed,
                None => sector.copy_from_slice(&self.image[lba as usize * SECTOR_SIZE..][..SECTOR_SIZE]),
            }
        }
    }
}

/// Something a disk was told.
#[derive(Clone)]
pub enum Event {
    Write { lba: u64, data: Rc<[u8]> },
    Flush,
}

/// A disk that does what it is told and writes it down. A clone is the same
/// disk once more, for whoever wants to look at it while a volume has it.
#[derive(Clone)]
pub struct CutDisk {
    contents: Rc<RefCell<Contents>>,
    events: Rc<RefCell<Vec<Event>>>,
}

impl CutDisk {
    pub fn new(contents: Contents) -> Self {
        Self {
            contents: Rc::new(RefCell::new(contents)),
            events: Rc::default(),
        }
    }

    pub fn contents(&self) -> Contents {
        self.contents.borrow().clone()
    }

    pub fn events(&self) -> Vec<Event> {
        self.events.borrow().clone()
    }

    pub fn event_count(&self) -> usize {
        self.events.borrow().len()
    }
}

impl BlockDevice for CutDisk {
    fn sector_count(&self) -> u64 {
        (self.contents.borrow().image.len() / SECTOR_SIZE) as u64
    }

    fn read(&mut self, lba: u64, buffer: &mut [u8]) -> Result<(), BlockError> {
        check_range(self.sector_count(), lba, buffer.len())?;
        self.contents.borrow().read(lba, buffer);
        Ok(())
    }

    fn write(&mut self, lba: u64, data: &[u8]) -> Result<(), BlockError> {
        check_range(self.sector_count(), lba, data.len())?;
        self.contents.borrow_mut().write(lba, data);
        self.events.borrow_mut().push(Event::Write { lba, data: data.into() });
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.events.borrow_mut().push(Event::Flush);
        Ok(())
    }
}

/// In which order a disk brings to the medium what it is told between two
/// flushes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// In the order it is told.
    Kept,
    /// In any, sector by sector. A power cut leaves some of it.
    Any,
}

/// What a power cut took away of what the disk was told since the last flush.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Lost {
    Nothing,
    Everything,
    /// One write of them, and no other.
    One(usize),
    /// Some sectors, by this throw of the dice.
    Some(u64),
}

/// A moment at which the power goes, and what it takes away.
#[derive(Clone, Copy)]
pub struct Cut {
    /// What the disk was told by then: this many events.
    pub told: usize,
    pub lost: Lost,
}

impl fmt::Display for Cut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cut after {} events, ", self.told)?;
        match self.lost {
            Lost::Nothing => write!(f, "nothing lost"),
            Lost::Everything => write!(f, "all lost since the last flush"),
            Lost::One(index) => write!(f, "write {index} since the last flush lost"),
            Lost::Some(seed) => write!(f, "some lost (seed {seed:#x})"),
        }
    }
}

/// How often the dice are thrown for each moment.
const THROWS: u64 = 32;

/// Makes the power go at every moment while a disk with the contents `before`
/// is told `events`, and lets `look` see what may be on the medium then. The
/// first error of `look` ends it.
pub fn each_cut(
    before: &Contents,
    events: &[Event],
    order: Order,
    look: &mut dyn FnMut(&Cut, Contents) -> Result<(), String>,
) -> Result<(), String> {
    // What is on the medium for sure, and what was written since.
    let mut medium = before.clone();
    let mut pending: Vec<(u64, &[u8])> = Vec::new();
    for told in 0..=events.len() {
        match told.checked_sub(1).map(|last| &events[last]) {
            None => {}
            Some(Event::Write { lba, data }) => pending.push((*lba, data)),
            Some(Event::Flush) => pending.drain(..).for_each(|(lba, data)| medium.write(lba, data)),
        }
        let sectors: usize = pending.iter().map(|(_, data)| data.len() / SECTOR_SIZE).sum();
        let mut losses = vec![Lost::Nothing];
        if order == Order::Any {
            // One write of one is everything, and so is one sector.
            if !pending.is_empty() {
                losses.push(Lost::Everything);
            }
            if pending.len() > 1 {
                losses.extend((0..pending.len()).map(Lost::One));
            }
            if sectors > 1 {
                losses.extend((0..THROWS).map(|throw| Lost::Some((told as u64) << 8 | throw)));
            }
        }
        for lost in losses {
            let mut left = medium.clone();
            // Most throws lose about half, some much less or much more.
            let mut dice = Rng::new(if let Lost::Some(seed) = lost { seed } else { 0 });
            let chance = dice.below(100);
            for (index, (lba, data)) in pending.iter().enumerate() {
                match lost {
                    Lost::Nothing => left.write(*lba, data),
                    Lost::Everything => {}
                    Lost::One(other) if other == index => {}
                    Lost::One(_) => left.write(*lba, data),
                    Lost::Some(_) => {
                        for (offset, sector) in data.as_chunks::<SECTOR_SIZE>().0.iter().enumerate() {
                            if !dice.chance(chance) {
                                left.write(lba + offset as u64, sector);
                            }
                        }
                    }
                }
            }
            look(&Cut { told, lost }, left)?;
        }
    }
    Ok(())
}
