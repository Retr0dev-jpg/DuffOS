//! The executable file of a DuffOS program.
//!
//! A program is an ELF file for x86_64, linked statically. It can run at any
//! address, and [`Places::random`] chooses one in the part of the address space
//! that belongs to programs ([`duffos_abi::layout`]). Those of DuffOS 0.6 and
//! before are linked to a fixed address, and run there ([`Places::FIXED`]).
//!
//! A note inside the file says that it is a DuffOS program: a few lines of text,
//! `key = value`, among them the version of the contract the program was built
//! against. The versions from
//! [`duffos_abi::ABI_OLDEST`] to [`duffos_abi::ABI_VERSION`] are taken: what
//! an older one says still holds, and a newer one may ask for something that
//! is not there yet.
//!
//! [`parse`] reads such a file and returns what the loader needs: where
//! execution starts, and which parts of the file go where in memory with
//! which rights. It trusts nothing in the file. Everything a loader would
//! otherwise have to check has been checked when it returns: every part
//! lies inside the file and inside the program's part of the address space,
//! no two share a page, none is writable and executable at once, and
//! execution starts in one that is executable.
//!
//! The addresses in the data of a program that can run anywhere have to be put
//! right once it is known where it goes. [`relocate`] does so in the bytes of
//! the file, before they are mapped. A linker marks the part of the data that
//! has to be writable only for that: tables of addresses that never change
//! afterwards. Since they are right before anything is mapped, such a part is
//! not writable at all here.
//!
//! The other parts that are only read are the same wherever the program is, so all its runs
//! can have one copy of them in memory ([`Program::constants`]).
//!
//! A library that programs share is an executable as well, by the same rules
//! ([`parse_library`]). Its note says that it is one, and in the place where execution
//! starts it has the table of its functions. What is a library is no program, and the other way round.
//!
//! What a program says about itself can also be read without the rest of
//! the file ([`read_note`]): the list of programs and the File Explorer
//! show a program's name and its picture, and do not load it for that.
//!
//! The crate needs no allocator and runs on the build machine, where its
//! tests feed it damaged files.

#![cfg_attr(not(test), no_std)]

use core::fmt;

use duffos_abi::layout::{HEAP_BASE, IMAGE_BASE, PAGE_SIZE, USER_BASE};
use duffos_abi::library::MAGIC;
use duffos_abi::{ABI_OLDEST, ABI_VERSION, LibraryHead};
use duffos_lang::{Plain, Say, Speaker, Word, say, t};

mod elf;
mod manifest;
mod place;
mod relocate;
mod shared;

pub use manifest::Manifest;
pub use place::{Places, library_place};
pub use relocate::relocate;
use relocate::Relocations;

/// The most parts of an executable that are loaded.
pub const MAX_SEGMENTS: usize = 8;

/// The most a program's image may take in memory.
pub const MAX_IMAGE_BYTES: u64 = 256 * 1024 * 1024;

/// The most bytes the notes of an executable take in its file. What a
/// program says about itself is a few lines; a picture of its own, drawn
/// in words, is the longest of them.
pub const MAX_NOTE_BYTES: usize = 4096;

/// The name of the note that marks an ELF file as a DuffOS program.
pub const NOTE_NAME: &[u8] = duffos_abi::note::NAME;
/// The type of that note.
pub const NOTE_TYPE: u32 = duffos_abi::note::TYPE;

/// A part of the file that is loaded into memory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Segment {
    /// Where its first byte goes.
    pub address: u64,
    /// How much memory it takes. What the file does not fill is zero.
    pub memory_size: u64,
    /// Where its bytes are in the file.
    pub file_offset: usize,
    /// How many bytes the file holds of it.
    pub file_size: usize,
    pub writable: bool,
    pub executable: bool,
    /// Addresses in it can be put right before the program runs: it is writable, or
    /// its linker wants it to be until then.
    pub relocated: bool,
}

impl Segment {
    /// Where the `bytes` from `address` on are in the file, if the segment has all of them
    /// from there.
    fn place_of(&self, address: u64, bytes: u64) -> Option<usize> {
        let offset = address.checked_sub(self.address)?;
        let is_inside = offset.checked_add(bytes)? <= self.file_size as u64;
        is_inside.then(|| self.file_offset + offset as usize)
    }

    /// The first page the segment touches.
    pub fn first_page(&self) -> u64 {
        self.address / PAGE_SIZE * PAGE_SIZE
    }

    /// The address after the last page the segment touches.
    pub fn end_page(&self) -> u64 {
        (self.address + self.memory_size).div_ceil(PAGE_SIZE) * PAGE_SIZE
    }

    /// The number of pages the segment touches.
    pub fn pages(&self) -> u64 {
        (self.end_page() - self.first_page()) / PAGE_SIZE
    }
}

/// What of an executable has to be mapped, and where.
#[derive(Clone, Copy, Debug)]
pub struct Program {
    /// Where execution starts; in a library, where the table of its functions is.
    pub entry: u64,
    segments: [Segment; MAX_SEGMENTS],
    count: usize,
    /// The addresses to be put right in a program that can run anywhere and has no place yet.
    relocations: Option<Relocations>,
}

/// What [`parse`] found in an executable.
#[derive(Clone, Copy, Debug)]
pub struct Image<'a> {
    pub program: Program,
    /// What the program says about itself.
    pub manifest: Manifest<'a>,
}

impl Program {
    /// The parts to load, in the order of the file.
    pub fn segments(&self) -> &[Segment] {
        &self.segments[..self.count]
    }

    /// The number of pages all parts take together.
    pub fn pages(&self) -> u64 {
        self.segments().iter().map(Segment::pages).sum()
    }

    /// The first address behind all parts.
    pub fn end(&self) -> u64 {
        self.segments().iter().map(Segment::end_page).max().unwrap_or(0)
    }

    /// Whether the program can run at any address and has none yet: all addresses here
    /// count from its beginning. [`relocate`] gives it one.
    pub fn is_movable(&self) -> bool {
        self.relocations.is_some()
    }

    /// Gives a program that can run anywhere its address.
    fn move_to(&mut self, base: u64) {
        self.entry += base;
        for segment in &mut self.segments[..self.count] {
            segment.address += base;
        }
        self.relocations = None;
    }
}

/// Why a file is not a program that can be started. The text is what the
/// log and the user get to read after "it is not a DuffOS program: "; that of
/// [`ExeError::WrongContract`] stands alone, for such a file is one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExeError {
    /// The file does not start with the signature of an ELF file.
    NotElf,
    /// The file ends before what its own headers say it holds.
    Truncated(&'static str),
    /// It is an ELF file, but of a kind DuffOS does not run.
    WrongKind(&'static str),
    /// A header gives a size or a count that cannot be right.
    BadHeader(&'static str),
    /// It needs something DuffOS does not have.
    Needs(&'static str),
    /// A part to load lies outside the address space of a program.
    OutsideUserSpace { address: u64 },
    /// Two parts to load share a page.
    Overlap { address: u64 },
    /// A part to load is writable and executable at once.
    WritableAndExecutable { address: u64 },
    /// There are more parts to load than [`MAX_SEGMENTS`].
    TooManySegments,
    /// There is nothing to load.
    NothingToLoad,
    /// The image is larger than [`MAX_IMAGE_BYTES`].
    TooLarge,
    /// Execution would start outside every executable part.
    BadEntry { address: u64 },
    /// A library does not have the table of its functions here, among what never changes in it.
    BadTable { address: u64 },
    /// An address is to be put right where the program has no data. Where that is counts from
    /// the beginning of the program.
    BadPlace { address: u64 },
    /// It is an ELF file for x86_64, but not a DuffOS program: the note that
    /// says so is missing.
    NoNote,
    /// The note is there and cannot be read.
    BadNote(&'static str),
    /// The program was built against a version of the contract that this
    /// system does not have yet, or no longer keeps.
    WrongContract { found: u32 },
}

/// An address, as a programmer writes it.
struct Hex(u64);

impl Say for Hex {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        Plain(format_args!("{:#x}", self.0)).say(to)
    }
}

impl Say for ExeError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match *self {
            ExeError::NotElf => say!(to, "the file does not start with the signature of an executable"),
            ExeError::Truncated(what) => say!(to, "the file ends before {what}", what = Word(what)),
            ExeError::WrongKind(what) => say!(to, "it is {what}", what = Word(what)),
            ExeError::BadHeader(what) => say!(to, "its header is damaged ({what})", what = Word(what)),
            ExeError::Needs(what) => say!(to, "it needs {what}, which DuffOS does not have", what = Word(what)),
            ExeError::OutsideUserSpace { address } => {
                say!(to, "a part of it is to be loaded at {address}, outside the memory of a program", address = Hex(address))
            }
            ExeError::Overlap { address } => say!(to, "two of its parts are to be loaded at {address}", address = Hex(address)),
            ExeError::WritableAndExecutable { address } => {
                say!(to, "the part at {address} is writable and executable at once", address = Hex(address))
            }
            ExeError::TooManySegments => say!(to, "it has more than {most} parts to load", most = Plain(MAX_SEGMENTS)),
            ExeError::NothingToLoad => say!(to, "it has nothing to load"),
            ExeError::TooLarge => say!(to, "it takes more than {most} MiB of memory", most = Plain(MAX_IMAGE_BYTES >> 20)),
            ExeError::BadEntry { address } => {
                say!(to, "it would start at {address}, which is not inside its code", address = Hex(address))
            }
            ExeError::BadTable { address } => {
                say!(to, "the table of its functions is not at {address}, where it should be", address = Hex(address))
            }
            ExeError::BadPlace { address } => {
                say!(to, "it wants an address written at {address}, where it has no data", address = Hex(address))
            }
            ExeError::NoNote => say!(to, "it is an executable for x86_64, but it carries no DuffOS note"),
            ExeError::BadNote(what) => say!(to, "its DuffOS note is damaged ({what})", what = Word(what)),
            ExeError::WrongContract { found } if found > ABI_VERSION => say!(
                to,
                "it was made for a newer DuffOS (system calls of version {found}; this system has {has})",
                found = Plain(found),
                has = Plain(ABI_VERSION)
            ),
            ExeError::WrongContract { found } => say!(
                to,
                "it was made for version {found} of the system calls, and this system keeps those from {oldest} on",
                found = Plain(found),
                oldest = Plain(ABI_OLDEST)
            ),
        }
    }
}

impl fmt::Display for ExeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// Whether a file that starts with these bytes claims to be an executable:
/// the first thing to look at when a name ends in `.app`.
pub fn has_signature(start: &[u8]) -> bool {
    start.starts_with(&elf::MAGIC)
}

/// Where the libraries are that programs share, and how the names of their files end: the library `tls` is
/// the file `/System/Libraries/tls.dlib`.
pub const LIBRARY_FOLDER: &str = "/System/Libraries";
pub const LIBRARY_ENDING: &str = ".dlib";
/// The line of a note that says, with `yes`, that this is a library. Its name is the `id`, as with a program.
const LIBRARY_KEY: &str = "library";

/// Reads the executable of a program. See the top of this file for what is checked.
pub fn parse(file: &[u8]) -> Result<Image<'_>, ExeError> {
    let read = |header: &elf::Header| {
        let image = image_of(file, header)?;
        if says_library(&image.manifest) {
            return Err(ExeError::WrongKind(t!("a library that programs share")));
        }
        let is_code = |segment: &Segment| {
            segment.executable && header.entry >= segment.address && header.entry - segment.address < segment.memory_size
        };
        if !image.program.segments().iter().any(is_code) {
            return Err(ExeError::BadEntry { address: header.entry });
        }
        check_contract(&image.manifest)?;
        Ok(image)
    };
    let header = elf::Header::read(file)?;
    read(&header).map_err(|error| later_contract(file, &header).unwrap_or(error))
}

/// Reads the executable of a library that programs share, and the head of the table of its functions. It is
/// held against the same rules, can run at any address, and says in its note that it is one.
pub fn parse_library(file: &[u8]) -> Result<(Image<'_>, LibraryHead), ExeError> {
    let read = |header: &elf::Header| {
        let image = image_of(file, header)?;
        if !says_library(&image.manifest) {
            return Err(ExeError::WrongKind(t!("a program to be started")));
        }
        if !header.is_movable {
            return Err(ExeError::WrongKind(t!("linked to one address, and a library has to run at any")));
        }
        let head = table_head(file, &image.program).ok_or(ExeError::BadTable { address: header.entry })?;
        check_contract(&image.manifest)?;
        Ok((image, head))
    };
    let header = elf::Header::read(file)?;
    read(&header).map_err(|error| later_contract(file, &header).unwrap_or(error))
}

fn says_library(manifest: &Manifest<'_>) -> bool {
    manifest.get(LIBRARY_KEY).is_some_and(|says| says.eq_ignore_ascii_case("yes"))
}

/// What the table of a library begins with, if the whole table is in a part that nobody writes to once
/// it is loaded. (It has addresses in it, so they are put right before.)
fn table_head(file: &[u8], library: &Program) -> Option<LibraryHead> {
    let constants = library.segments().iter().filter(|segment| !segment.writable && !segment.executable);
    let place_of = |bytes| constants.clone().find_map(|segment| segment.place_of(library.entry, bytes));
    let at = place_of(size_of::<LibraryHead>() as u64).filter(|_| library.entry.is_multiple_of(align_of::<LibraryHead>() as u64))?;
    let number = |from: usize| Some(u32::from_le_bytes(file.get(at + from..at + from + 4)?.try_into().ok()?));
    let head = LibraryHead {
        magic: u64::from(number(0)?) | u64::from(number(4)?) << 32,
        interface: number(8)?,
        bytes: number(12)?,
    };
    let is_whole = head.bytes as usize >= size_of::<LibraryHead>() && place_of(head.bytes.into()).is_some();
    (head.magic == MAGIC && is_whole).then_some(head)
}

/// Whether the system keeps the version of the contract that a program was
/// built against, by what the program says about itself.
pub fn check_contract(manifest: &Manifest<'_>) -> Result<(), ExeError> {
    match manifest.number("abi") {
        Some(version) if (ABI_OLDEST..=ABI_VERSION).contains(&version) => Ok(()),
        Some(found) => Err(ExeError::WrongContract { found }),
        None => Err(ExeError::BadNote(t!("it does not name the version of the system calls"))),
    }
}

/// What is wrong with a program this system cannot make sense of, if it was
/// built against a later version of the contract: that, and not the first
/// thing that looks odd from here. A later system may load parts of another
/// kind, or at other places, than this one knows of.
fn later_contract(file: &[u8], header: &elf::Header) -> Option<ExeError> {
    let manifest = (0..header.program_headers)
        .filter_map(|index| elf::ProgramHeader::read(file, header, index).ok())
        .filter(|entry| entry.kind == elf::PT_NOTE)
        .find_map(|entry| entry.find_note(file).ok().flatten())?;
    let error = check_contract(&manifest).err()?;
    matches!(error, ExeError::WrongContract { found } if found > ABI_VERSION).then_some(error)
}

/// The image an executable describes, whose file header has been read. Where it starts, and which version of the
/// contract it was built against, is looked at by whoever knows what it is to be.
fn image_of<'a>(file: &'a [u8], header: &elf::Header) -> Result<Image<'a>, ExeError> {
    let mut segments = [Segment::default(); MAX_SEGMENTS];
    let mut count = 0;
    let mut manifest = None;
    let mut relocated_only = None;
    let mut table = None;
    for index in 0..header.program_headers {
        let entry = elf::ProgramHeader::read(file, header, index)?;
        match entry.kind {
            elf::PT_LOAD if entry.memory_size == 0 => {}
            elf::PT_LOAD => {
                if count == MAX_SEGMENTS {
                    return Err(ExeError::TooManySegments);
                }
                segments[count] = entry.segment(file)?;
                count += 1;
            }
            elf::PT_NOTE if manifest.is_none() => manifest = entry.find_note(file)?,
            elf::PT_GNU_RELRO if relocated_only.is_none() => relocated_only = entry.range(),
            elf::PT_INTERP => return Err(ExeError::Needs(t!("another program to load it"))),
            elf::PT_DYNAMIC if !header.is_movable => {
                return Err(ExeError::Needs(t!("libraries that are linked while it starts")));
            }
            elf::PT_DYNAMIC if table.is_some() => return Err(relocate::DAMAGED),
            elf::PT_DYNAMIC => table = Some(entry.table(file)?),
            elf::PT_TLS => return Err(ExeError::Needs(t!("memory of its own for each thread"))),
            // Everything else describes the file and asks for nothing.
            _ => {}
        }
    }
    let segments_found = &segments[..count];
    if segments_found.is_empty() {
        return Err(ExeError::NothingToLoad);
    }
    // Where the parts may be, and how far the last one may reach: a program that can run
    // anywhere gets a place for everything from its beginning to its end, holes included.
    let (room, most) = if header.is_movable {
        (0..place::IMAGE_END - IMAGE_BASE, MAX_IMAGE_BYTES)
    } else {
        (USER_BASE..HEAP_BASE, u64::MAX)
    };
    let mut total = 0u64;
    for (index, segment) in segments_found.iter().enumerate() {
        let end = segment.address.checked_add(segment.memory_size);
        let inside = segment.address >= room.start && end.is_some_and(|end| end <= room.end);
        if !inside {
            return Err(ExeError::OutsideUserSpace { address: segment.address });
        }
        if segment.writable && segment.executable {
            return Err(ExeError::WritableAndExecutable { address: segment.address });
        }
        let shares_a_page = segments_found[..index]
            .iter()
            .any(|other| segment.first_page() < other.end_page() && other.first_page() < segment.end_page());
        if shares_a_page {
            return Err(ExeError::Overlap { address: segment.address });
        }
        total += segment.end_page() - segment.first_page();
        if total > MAX_IMAGE_BYTES || segment.end_page() > most {
            return Err(ExeError::TooLarge);
        }
    }
    let relocations = match table {
        _ if !header.is_movable => None,
        Some(table) => Some(Relocations::read(table, segments_found)?),
        // Without the table nobody can say whether there are addresses in it.
        None => return Err(relocate::DAMAGED),
    };
    if let Some((start, end)) = relocated_only {
        // Only a part that is covered whole: rights go by pages, and a part
        // of which the linker protects the beginning shares its last page
        // with data that must stay writable.
        for segment in &mut segments[..count] {
            if segment.writable && start <= segment.address && segment.address + segment.memory_size <= end {
                segment.writable = false;
            }
        }
    }
    let manifest = manifest.ok_or(ExeError::NoNote)?;
    let program = Program {
        entry: header.entry,
        segments,
        count,
        relocations,
    };
    Ok(Image { program, manifest })
}

/// Why [`read_note`] did not get at the note of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteError {
    /// The file could not be read.
    Unreadable,
    /// What is in the file is no program of DuffOS.
    NotAProgram(ExeError),
}

impl Say for NoteError {
    fn say(&self, to: &mut Speaker<'_>) -> fmt::Result {
        match self {
            NoteError::Unreadable => say!(to, "the file cannot be read"),
            NoteError::NotAProgram(error) => say!(to, "it is not a DuffOS program: {error}", error = error),
        }
    }
}

impl fmt::Display for NoteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.say(&mut Speaker::english(f))
    }
}

/// Reads what a program says about itself from a file of which only the
/// parts that are needed are read: the header, the table of its parts, and
/// its notes.
///
/// `file_len` is the length of the file. `read` fills the slice it is given
/// with the bytes of the file from an offset on; it returns `false` if it
/// could not, or if the file ends before the slice is full. `room` is where
/// the notes are put: [`MAX_NOTE_BYTES`] are always enough, and what is
/// returned lies in it.
///
/// Only what leads to the note is checked. That the file is a program that
/// can be started is for [`parse`] to say.
pub fn read_note<'a>(
    file_len: u64,
    mut read: impl FnMut(u64, &mut [u8]) -> bool,
    room: &'a mut [u8],
) -> Result<Manifest<'a>, NoteError> {
    let mut start = [0u8; elf::HEADER_BYTES];
    let wanted = start.len().min(usize::try_from(file_len).unwrap_or(usize::MAX));
    if !read(0, &mut start[..wanted]) {
        return Err(NoteError::Unreadable);
    }
    let header = elf::Header::parse(&start[..wanted], file_len).map_err(NoteError::NotAProgram)?;
    let mut found = None;
    for index in 0..header.program_headers {
        let mut bytes = [0u8; elf::PROGRAM_HEADER_BYTES];
        if !read(elf::ProgramHeader::place(&header, index) as u64, &mut bytes) {
            return Err(NoteError::Unreadable);
        }
        let entry = elf::ProgramHeader::parse(&bytes);
        if entry.kind != elf::PT_NOTE {
            continue;
        }
        let (offset, size) = entry.notes().map_err(NoteError::NotAProgram)?;
        let end = offset.checked_add(size as u64);
        if end.is_none_or(|end| end > file_len) {
            return Err(NoteError::NotAProgram(ExeError::Truncated(t!("its notes end"))));
        }
        let Some(notes) = room.get_mut(..size) else {
            return Err(NoteError::NotAProgram(ExeError::BadNote(t!("it is longer than a note may be"))));
        };
        if !read(offset, notes) {
            return Err(NoteError::Unreadable);
        }
        found = elf::note_in(notes).map_err(NoteError::NotAProgram)?;
        if found.is_some() {
            break;
        }
    }
    match found {
        Some((start, end)) => elf::manifest_in(&room[start..end]).map_err(NoteError::NotAProgram),
        None => Err(NoteError::NotAProgram(ExeError::NoNote)),
    }
}

/// Bytes of the file that [`build`] puts in front of the code.
pub const BUILT_HEADER_BYTES: usize = PAGE_SIZE as usize;

/// Wraps position-independent machine code as an executable with one part,
/// loaded at [`duffos_abi::layout::IMAGE_BASE`], where execution starts with
/// its first byte. For the kernel's self-test, which carries a program of a
/// few instructions inside itself, and for the tests of this crate.
///
/// Returns the length of the file, or `None` if `file` is too small or the
/// manifest too long for the first page.
pub fn build(code: &[u8], manifest: &str, file: &mut [u8]) -> Option<usize> {
    elf::build(code, manifest, file)
}

#[cfg(test)]
mod tests;
