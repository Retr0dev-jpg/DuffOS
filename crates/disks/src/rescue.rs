//! Making an image of a disk, also of one that is dying.
//!
//! Such a disk is slow where it is damaged, and every question there can be the last one that
//! it answers. So what can be read easily comes first, in large pieces, and where one of them
//! cannot be read some of what is behind it is passed over as well: damage is seldom alone.
//! Then the places that are missing are read once more, in smaller and smaller pieces, down
//! to single sectors. What cannot be read even then is zeros in the image, and [`Missing`]
//! says where. Whoever stops it can keep what is there until then, and if the disk does not
//! answer at all any more what was read is kept.

use alloc::string::String;
use alloc::vec::Vec;
use core::mem;

use duffos_fs::FsError;
use duffos_fs::block::{BlockDevice, BlockError, SECTOR_SIZE};
use duffos_lang::{locale, tf, tr};
use duffos_setup::Run;

use crate::failed::{Failed, Left, Why};
use crate::image::room;
use crate::work::{PIECE, Step, Tools};

/// Where the image of a disk goes.
pub trait Target {
    /// Puts something behind what is there.
    fn write(&mut self, data: &[u8]) -> Result<(), FsError>;

    /// Puts something in the place of zeros that were written before, from the byte `at` on.
    fn overwrite(&mut self, at: u64, data: &[u8]) -> Result<(), FsError>;

    /// The image gets its name, and beside it a list of what is missing in it, if something
    /// is.
    fn finish(&mut self, missing: &Missing) -> Result<(), FsError>;

    /// Nothing comes of it, and nothing of it is left behind.
    fn give_up(&mut self);

    /// Whether the person who has stopped it wants to have what there is of it.
    fn keeps_part(&self) -> bool;
}

/// What an image lacks of its disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missing {
    /// What could not be read, in the order of the disk. In the image there are zeros there.
    places: Vec<Run>,
    /// How many sectors there are in the image. If somebody has stopped it, or the disk does
    /// not answer any more, that can be fewer than there are on the disk.
    in_image: u64,
    on_disk: u64,
}

/// An image that was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    pub missing: Missing,
    /// Why it came to its end before everything was tried.
    pub ended: Option<Why>,
}

/// How many places are told apart. Beyond that what lies between two of them counts as
/// missing with them: the list rather has too much than too little.
const MOST_PLACES: usize = 64 * 1024;
/// So much is passed over at most behind a place that cannot be read.
const MOST_PASSED: u64 = 32 * PIECE;
/// How large the pieces are in which the places that are missing are read once more. After
/// that it is one sector of the disk at a time.
const SMALLER: [u64; 2] = [128, 8];
/// If so many questions in a row have no answer the disk is as good as gone. It takes its time
/// for each of them.
const MOST_UNANSWERED: u32 = 4;

/// Adds a place behind all that are there. `places` has room for one more if it is empty.
fn add(places: &mut Vec<Run>, place: Run) {
    let is_full = places.len() >= MOST_PLACES || places.try_reserve(1).is_err();
    match places.last_mut() {
        Some(last) if is_full || last.end() == place.first => last.sectors = place.end() - last.first,
        _ => places.push(place),
    }
}

/// A list with room for its first place, so that nothing is ever missing without a word.
fn no_places() -> Result<Vec<Run>, Why> {
    let mut places = Vec::new();
    places.try_reserve(1).map_err(|_| Why::NoMemory)?;
    Ok(places)
}

impl Missing {
    pub fn is_nothing(&self) -> bool {
        self.sectors() == 0
    }

    /// What could not be read, in the order of the disk.
    pub fn places(&self) -> &[Run] {
        &self.places
    }

    /// How many sectors are missing, those behind the end of the image with them.
    pub fn sectors(&self) -> u64 {
        self.places.iter().map(|place| place.sectors).sum::<u64>() + self.on_disk - self.in_image
    }

    /// How many sectors the disk has.
    pub fn on_disk(&self) -> u64 {
        self.on_disk
    }

    /// The list for whoever wants to know what is missing in the image called `name`.
    pub fn list(&self, name: &str) -> String {
        let locale = locale();
        let bytes = |sectors: u64| sectors * SECTOR_SIZE as u64;
        if self.is_nothing() {
            return tf!("Nothing is missing in {name}.\n", name = name);
        }
        let mut list = tf!(
            "What is missing in {name}: {missing} of {all}.\n",
            name = name,
            missing = locale.size(bytes(self.sectors())),
            all = locale.size(bytes(self.on_disk))
        );
        if !self.places.is_empty() {
            list.push('\n');
            list.push_str(tr("The disk could not read these places. In the image there are zeros there."));
            list.push('\n');
        }
        for place in &self.places {
            list.push_str(&tf!(
                "from byte {byte} on: {bytes} bytes (sectors {first} to {last})",
                byte = bytes(place.first),
                bytes = bytes(place.sectors),
                first = place.first,
                last = place.end() - 1
            ));
            list.push('\n');
        }
        if self.in_image < self.on_disk {
            list.push('\n');
            list.push_str(&tf!(
                "The image ends at byte {byte}. What is behind that on the disk was not read.",
                byte = bytes(self.in_image)
            ));
            list.push('\n');
        }
        list
    }
}

/// Makes an image of a disk, as much of it as can be read. Nothing is written to the disk.
/// Whoever calls this has seen to it that nobody else writes there meanwhile, or the image is
/// of a disk that never was.
///
/// It fails, and leaves nothing behind, if nothing at all can be read, if there is no room for
/// what was read, or if somebody has stopped it who does not want what there is.
pub fn make_image(disk: &mut dyn BlockDevice, target: &mut dyn Target, tools: &mut Tools<'_>) -> Result<Made, Failed> {
    let on_disk = disk.sector_count();
    let made = no_places().and_then(|places| {
        let missing = Missing { places, in_image: 0, on_disk };
        let mut rescue = Rescue { disk, target, tools, missing, piece: Vec::new(), unanswered: 0 };
        let ended = rescue.run()?;
        Ok(Made { missing: rescue.missing, ended })
    });
    let finished = made.and_then(|made| target.finish(&made.missing).map(|()| made).map_err(Why::To));
    finished.map_err(|why| {
        target.give_up();
        Failed { why, left: Left::Untouched }
    })
}

/// What became of a piece of the disk that was asked for.
enum Read {
    Yes,
    /// This place cannot be read, which says nothing of the others.
    NotHere(Why),
}

struct Rescue<'a, 'b> {
    disk: &'a mut dyn BlockDevice,
    target: &'a mut dyn Target,
    tools: &'a mut Tools<'b>,
    missing: Missing,
    piece: Vec<u8>,
    /// How many questions in a row had no answer.
    unanswered: u32,
}

impl Rescue<'_, '_> {
    /// Reads what can be read. Says why there was an end to it before everything was tried,
    /// if there was. An error if there is nothing worth keeping.
    fn run(&mut self) -> Result<Option<Why>, Why> {
        let (mut ended, first) = match self.once() {
            Ok(first) => (None, first),
            // What was read for hours is not thrown away with a disk that is gone, or because
            // somebody has no more time for it.
            Err(why @ (Why::Stopped | Why::Disk { .. })) => (Some(why), None),
            Err(why) => return Err(why),
        };
        let has_read = self.missing.in_image > self.missing.places.iter().map(|place| place.sectors).sum();
        if !has_read {
            return Err(ended.or(first).unwrap_or(Why::Stopped));
        }
        let native = u64::from(self.disk.native_sector_bytes()) / SECTOR_SIZE as u64;
        for size in SMALLER.into_iter().filter(|&size| size > native).chain([native]) {
            if ended.is_some() || self.missing.places.is_empty() {
                break;
            }
            ended = self.again(size).err();
        }
        if ended == Some(Why::Stopped) && !self.target.keeps_part() {
            return Err(Why::Stopped);
        }
        Ok(ended)
    }

    /// Reads a part of the disk into `piece`.
    fn read(&mut self, part: Run) -> Result<Read, Why> {
        room(&mut self.piece, part.sectors)?;
        let Err(error) = self.disk.read(part.first, &mut self.piece) else {
            self.unanswered = 0;
            return Ok(Read::Yes);
        };
        let why = Why::Disk { sector: part.first, error };
        self.unanswered = if error == BlockError::Timeout { self.unanswered + 1 } else { 0 };
        match error {
            BlockError::DeviceError => Ok(Read::NotHere(why)),
            BlockError::Timeout if self.unanswered < MOST_UNANSWERED => Ok(Read::NotHere(why)),
            _ => Err(why),
        }
    }

    /// Goes through the whole disk once. Says why the first place could not be read that
    /// could not.
    fn once(&mut self) -> Result<Option<Why>, Why> {
        let (all, mut behind, mut first) = (self.missing.on_disk, 0, None);
        while self.missing.in_image < all {
            let at = self.missing.in_image;
            (self.tools.say)(Step::Read, at, all);
            if (self.tools.stop)() {
                return Err(Why::Stopped);
            }
            let part = Run { first: at, sectors: (all - at).min(PIECE) };
            match self.read(part)? {
                Read::Yes => {
                    behind = 0;
                    self.target.write(&self.piece).map_err(Why::To)?;
                    self.missing.in_image = part.end();
                }
                Read::NotHere(why) => {
                    first = first.or(Some(why));
                    let passed = Run { first: at, sectors: (all - at).min(PIECE + behind) };
                    behind = (behind * 2).clamp(PIECE, MOST_PASSED);
                    add(&mut self.missing.places, passed);
                    self.zeros(passed)?;
                }
            }
        }
        Ok(first)
    }

    /// Puts zeros into the image for a part of the disk.
    fn zeros(&mut self, part: Run) -> Result<(), Why> {
        while self.missing.in_image < part.end() {
            let sectors = (part.end() - self.missing.in_image).min(PIECE);
            room(&mut self.piece, sectors)?;
            self.piece.fill(0);
            self.target.write(&self.piece).map_err(Why::To)?;
            self.missing.in_image += sectors;
        }
        Ok(())
    }

    /// Reads what is missing once more, in pieces of so many sectors. Whatever ends it, what
    /// was not tried stays missing.
    fn again(&mut self, size: u64) -> Result<(), Why> {
        let mut still = no_places()?;
        let places = mem::take(&mut self.missing.places);
        let all = places.iter().map(|place| place.sectors).sum();
        let (mut done, mut ended) = (0, Ok(()));
        for place in places {
            let mut at = place.first;
            while at < place.end() {
                let part = Run { first: at, sectors: (place.end() - at).min(size - at % size) };
                (self.tools.say)(Step::Again, done, all);
                let is_there = match ended {
                    Ok(()) if (self.tools.stop)() => Err(Why::Stopped),
                    Ok(()) => self.once_more(part),
                    Err(why) => Err(why),
                };
                match is_there {
                    Ok(true) => {}
                    Ok(false) => add(&mut still, part),
                    Err(why) => {
                        ended = Err(why);
                        add(&mut still, Run::between(at, place.end()));
                        break;
                    }
                }
                at = part.end();
                done += part.sectors;
            }
        }
        self.missing.places = still;
        ended
    }

    /// Reads a part that is missing, and puts it where it belongs. Says whether it is there
    /// now.
    fn once_more(&mut self, part: Run) -> Result<bool, Why> {
        match self.read(part)? {
            Read::Yes => {
                self.target.overwrite(part.first * SECTOR_SIZE as u64, &self.piece).map_err(Why::To)?;
                Ok(true)
            }
            Read::NotHere(_) => Ok(false),
        }
    }
}
