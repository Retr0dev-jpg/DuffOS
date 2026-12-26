//! Images: what is on a whole disk, as a file.
//!
//! An image goes to a disk in three parts. First goes what lies in the middle of the disk,
//! and is read back and compared. The first mebibyte and the last one of the disk are zeros
//! until then: in them are both copies of a partition table, the boot sector, and the marks
//! of nearly every file system, so that nobody takes the disk for anything yet. They come at
//! the end, the last mebibyte before the first one, and are compared as well.

use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::FsError;
use duffos_fs::block::{BlockDevice, SECTOR_SIZE};
use duffos_lang::{Plain, Said, Say, Speaker, said, say};
use duffos_setup::{DiskView, MIB, Refused, Run, Size, clear_ends};

use crate::change::{Obstacle, losses};
use crate::failed::{Failed, Left, Why};
use crate::pieces::Piece;
use crate::work::{Disk, PIECE, Step, Tools, guarded};

/// A file with an image.
pub trait Image {
    /// How many bytes it has.
    fn bytes(&self) -> u64;

    /// Fills `into` with what is in it from the byte `at` on. All of that is in the file.
    fn read(&mut self, at: u64, into: &mut [u8]) -> Result<(), FsError>;
}

/// What an image is, as far as its beginning says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Contents {
    /// A disk with a GUID partition table that counts in sectors of so many bytes.
    Gpt(u32),
    /// One that starts in the older way, or a volume.
    BootSector,
    /// A CD or a DVD, without anything that a disk starts by.
    Cd,
    Unknown,
}

/// Why a file is not written to any disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoImage {
    Empty,
    /// It has to be unpacked first.
    Packed,
    Unreadable(FsError),
}

impl Say for NoImage {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            NoImage::Empty => say!(to, "There is nothing in this file."),
            NoImage::Packed => say!(to, "This file is packed. Unpack it first, and write what was in it."),
            NoImage::Unreadable(error) => say!(to, "The file cannot be read: {error}.", error = error),
        }
    }
}

/// How the files begin that something was packed into: gzip, ZIP, xz, bzip2, Zstandard, 7-Zip.
const PACKED: [&[u8]; 6] = [b"\x1F\x8B\x08", b"PK\x03\x04", b"\xFD7zXZ\0", b"BZh", b"\x28\xB5\x2F\xFD", b"7z\xBC\xAF\x27\x1C"];
/// The mark of the first sector that a computer starts from in the older way. A volume has it
/// there as well.
const BOOT_MARK: (usize, &[u8]) = (510, &[0x55, 0xAA]);
const GPT_MARK: &[u8] = b"EFI PART";
/// Where a CD says that it is one.
const CD_MARK: (usize, &[u8]) = (16 * 2048 + 1, b"CD001");

/// An image that was looked at, and the disk it could go to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Writing {
    view: DiskView,
    bytes: u64,
    contents: Contents,
}

impl Writing {
    /// Looks at the beginning of an image.
    pub fn look(image: &mut dyn Image) -> Result<(u64, Contents), NoImage> {
        let bytes = image.bytes();
        if bytes == 0 {
            return Err(NoImage::Empty);
        }
        let mut head = vec![0; 40 * 1024];
        let there = (head.len() as u64).min(bytes) as usize;
        image.read(0, &mut head[..there]).map_err(NoImage::Unreadable)?;
        let has = |(at, mark): (usize, &[u8])| head[at..].starts_with(mark);
        if PACKED.iter().any(|mark| head.starts_with(mark)) {
            return Err(NoImage::Packed);
        }
        let table = [512, 1024, 2048, 4096].into_iter().find(|&sector| has((sector, GPT_MARK)));
        Ok((bytes, match table {
            Some(sector) => Contents::Gpt(sector as u32),
            None if has(BOOT_MARK) => Contents::BootSector,
            None if has(CD_MARK) => Contents::Cd,
            None => Contents::Unknown,
        }))
    }

    /// The plan to write this image to a disk that was found to be `view`; `refused` is why
    /// nothing is written to it.
    pub fn new(view: &DiskView, refused: Option<Refused>, (bytes, contents): (u64, Contents)) -> Result<Self, Obstacle> {
        if let Some(why) = refused {
            return Err(Obstacle::Refused(why));
        }
        if bytes > view.bytes() {
            return Err(Obstacle::ImageTooLarge { image: bytes, disk: view.bytes() });
        }
        Ok(Self { view: view.clone(), bytes, contents })
    }

    /// The size of the image.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// What is written to: all of the disk.
    pub fn writes(&self) -> Vec<Run> {
        Vec::from([Run::between(0, self.view.sectors)])
    }

    /// What a person is asked, with the disk by the name `disk` and the image by that of its
    /// file. `pieces` are those of the disk as they are seen.
    pub fn question(&self, disk: &str, file: &str, pieces: &[Piece]) -> Said {
        said!(
            "Write {file} ({size}) to {disk}? {losses}",
            file = Plain(file),
            size = Size(self.bytes),
            disk = Plain(disk),
            losses = losses(&self.view, pieces)
        )
    }

    /// What somebody has to know besides, before he says yes.
    pub fn warnings(&self) -> Vec<Said> {
        let sector_bytes = self.view.sector_bytes;
        let words = match self.contents {
            Contents::Gpt(theirs) if theirs != sector_bytes => said!(
                "The image was made for a disk with sectors of {theirs} bytes, and this one has sectors of {ours}. Computers may not find anything on it.",
                theirs = Plain(theirs),
                ours = Plain(sector_bytes)
            ),
            Contents::Gpt(_) | Contents::BootSector => return Vec::new(),
            Contents::Cd => said!("It is the image of a CD. Many computers do not start from it on a disk."),
            Contents::Unknown => said!("DuffOS does not know what is in this file. It may not be the image of a disk."),
        };
        Vec::from([words])
    }

    /// How many sectors the image takes on the disk.
    fn sectors(&self) -> u64 {
        // What it lacks to a whole sector of the disk is written as zeros.
        self.bytes.next_multiple_of(self.view.sector_bytes as u64) / SECTOR_SIZE as u64
    }

    /// The parts it goes to the disk in: the middle, the last mebibyte of the disk, the first.
    fn parts(&self) -> [Run; 3] {
        let end = self.sectors();
        let first = end.min(MIB);
        // The disk can be smaller than two of them.
        let last = end.min((self.view.sectors - self.view.sectors.min(MIB)).max(first));
        [Run::between(first, last), Run::between(last, end), Run::between(0, first)]
    }
}

/// Writes an image to a disk and compares every byte of it.
pub fn write_image(
    disk: &mut dyn BlockDevice,
    plan: &Writing,
    image: &mut dyn Image,
    tools: &mut Tools<'_>,
) -> Result<(), Failed> {
    let writes = plan.writes();
    guarded(disk, &plan.view, writes, tools, |disk, tools, left| {
        *left = Left::Erased;
        clear_ends(disk, Run::between(0, plan.view.sectors))?;
        *left = Left::HalfImage;
        let mut carry = Carry { bytes: plan.bytes, image, on_disk: Vec::new(), in_image: Vec::new() };
        let [middle, last, first] = plan.parts();
        for (step, writes) in [(Step::Write, true), (Step::Compare, false)] {
            carry.go(disk, middle, writes, &mut |done, all| {
                (tools.say)(step, done, all);
                (tools.stop)()
            })?;
        }
        // From here on it is over in a moment, and the disk is what the image is.
        (tools.say)(Step::Finish, 0, 0);
        let parts = [(last, true), (last, false), (first, true), (first, false)];
        let finished = parts.into_iter().try_for_each(|(part, writes)| carry.go(disk, part, writes, &mut |_, _| false));
        if finished.is_err() {
            // It must not look like a disk that can be used. If the disk does not do that
            // either, there is nothing more to be done.
            let _ = clear_ends(disk, Run::between(0, plan.view.sectors));
        }
        finished
    })
}

/// What it takes to bring an image to a disk.
struct Carry<'a> {
    bytes: u64,
    image: &'a mut dyn Image,
    in_image: Vec<u8>,
    on_disk: Vec<u8>,
}

impl Carry<'_> {
    /// Writes a part of the disk as it is in the image, or compares it. `says_stop` hears how
    /// far that is, and says whether it is to end.
    fn go(
        &mut self,
        disk: &mut Disk<'_>,
        part: Run,
        writes: bool,
        says_stop: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<(), Why> {
        let mut at = part.first;
        while at < part.end() {
            if says_stop(at - part.first, part.sectors) {
                return Err(Why::Stopped);
            }
            let sectors = (part.end() - at).min(PIECE);
            self.read_image(at, sectors)?;
            if writes {
                disk.write(at, &self.in_image)?;
            } else {
                room(&mut self.on_disk, sectors)?;
                disk.read(at, &mut self.on_disk)?;
                if let Some(byte) = self.in_image.iter().zip(&self.on_disk).position(|(one, other)| one != other) {
                    return Err(Why::Differs { sector: at + (byte / SECTOR_SIZE) as u64 });
                }
            }
            at += sectors;
        }
        if writes {
            disk.flush()?;
        }
        Ok(())
    }

    fn read_image(&mut self, first: u64, sectors: u64) -> Result<(), Why> {
        room(&mut self.in_image, sectors)?;
        let from = first * SECTOR_SIZE as u64;
        let there = (self.in_image.len() as u64).min(self.bytes - from) as usize;
        let (image, behind) = self.in_image.split_at_mut(there);
        behind.fill(0);
        self.image.read(from, image).map_err(Why::From)
    }
}

/// Makes a buffer as large as so many sectors.
fn room(buffer: &mut Vec<u8>, sectors: u64) -> Result<(), Why> {
    let bytes = sectors as usize * SECTOR_SIZE;
    if buffer.len() < bytes {
        buffer.try_reserve_exact(bytes - buffer.len()).map_err(|_| Why::NoMemory)?;
    }
    buffer.resize(bytes, 0);
    Ok(())
}

/// Where the image of a disk goes.
pub trait Target {
    /// Puts something behind what is there.
    fn write(&mut self, data: &[u8]) -> Result<(), FsError>;

    /// All of it is there: it gets its name.
    fn finish(&mut self) -> Result<(), FsError>;

    /// Nothing comes of it, and nothing of it is left behind.
    fn give_up(&mut self);
}

/// Makes an image of a disk, every byte of it. Nothing is written to the disk. Whoever calls
/// this has seen to it that nobody else writes there meanwhile, or the image is of a disk
/// that never was.
pub fn make_image(disk: &mut dyn BlockDevice, target: &mut dyn Target, tools: &mut Tools<'_>) -> Result<(), Failed> {
    let result = read_disk(disk, target, tools).and_then(|()| target.finish().map_err(Why::To));
    if result.is_err() {
        target.give_up();
    }
    result.map_err(|why| Failed { why, left: Left::Untouched })
}

fn read_disk(disk: &mut dyn BlockDevice, target: &mut dyn Target, tools: &mut Tools<'_>) -> Result<(), Why> {
    let (sectors, mut piece) = (disk.sector_count(), Vec::new());
    let mut at = 0;
    while at < sectors {
        (tools.say)(Step::Read, at, sectors);
        if (tools.stop)() {
            return Err(Why::Stopped);
        }
        let count = (sectors - at).min(PIECE);
        room(&mut piece, count)?;
        disk.read(at, &mut piece).map_err(|error| Why::Disk { sector: at, error })?;
        target.write(&piece).map_err(Why::To)?;
        at += count;
    }
    Ok(())
}
