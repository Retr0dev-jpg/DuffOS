//! The structures of an ELF file, as far as a program needs them.
//!
//! Everything is read byte by byte from the slice that holds the file: no
//! structure is laid over memory, and no offset from the file is used before
//! it was checked against the length of the slice. The kernel reads the files of
//! programs with this, so it also waits for the answer of that check ([`barrier`]).

use duffos_abi::layout::{IMAGE_BASE, PAGE_SIZE};
use duffos_kcore::speculation::barrier;
use duffos_lang::t;

use crate::manifest::Manifest;
use crate::{BUILT_HEADER_BYTES, ExeError, MAX_NOTE_BYTES, NOTE_NAME, NOTE_TYPE, Segment};

/// The first four bytes of every ELF file.
pub const MAGIC: [u8; 4] = [0x7F, b'E', b'L', b'F'];

/// Size of the file header and of one program header, in the 64-bit format.
pub const HEADER_BYTES: usize = 64;
pub const PROGRAM_HEADER_BYTES: usize = 56;
/// More program headers than any linker writes; a count above it is damage.
const MAX_PROGRAM_HEADERS: usize = 64;

const CLASS_64: u8 = 2;
const DATA_LITTLE_ENDIAN: u8 = 1;
const TYPE_EXECUTABLE: u16 = 2;
const TYPE_SHARED: u16 = 3;
const MACHINE_X86_64: u16 = 62;

pub const PT_LOAD: u32 = 1;
pub const PT_DYNAMIC: u32 = 2;
pub const PT_INTERP: u32 = 3;
pub const PT_NOTE: u32 = 4;
pub const PT_TLS: u32 = 7;
/// What only has to be writable while the addresses in a program are put right,
/// which here happens before it is loaded.
pub const PT_GNU_RELRO: u32 = 0x6474_E552;

const FLAG_EXECUTE: u32 = 1;
const FLAG_WRITE: u32 = 2;
const FLAG_READ: u32 = 4;

fn u16_at(file: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([file[offset], file[offset + 1]])
}

fn u32_at(file: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([file[offset], file[offset + 1], file[offset + 2], file[offset + 3]])
}

pub fn u64_at(file: &[u8], offset: usize) -> u64 {
    u64::from(u32_at(file, offset)) | u64::from(u32_at(file, offset + 4)) << 32
}

/// What the file header says.
pub struct Header {
    pub entry: u64,
    /// It can be loaded at any address: those in the file count from its beginning.
    pub is_movable: bool,
    /// Where the program headers start in the file.
    program_header_offset: usize,
    pub program_headers: usize,
}

impl Header {
    pub fn read(file: &[u8]) -> Result<Self, ExeError> {
        Self::parse(file, file.len() as u64)
    }

    /// Reads the header from the beginning of a file that is `file_len`
    /// bytes long: [`HEADER_BYTES`] of it are enough.
    pub fn parse(file: &[u8], file_len: u64) -> Result<Self, ExeError> {
        if !file.starts_with(&MAGIC) {
            return Err(ExeError::NotElf);
        }
        if file.len() < HEADER_BYTES {
            return Err(ExeError::Truncated(t!("its header is complete")));
        }
        if file[4] != CLASS_64 {
            return Err(ExeError::WrongKind(t!("not a 64-bit executable")));
        }
        if file[5] != DATA_LITTLE_ENDIAN {
            return Err(ExeError::WrongKind(t!("made for a processor that stores numbers the other way round")));
        }
        if u16_at(file, 18) != MACHINE_X86_64 {
            return Err(ExeError::WrongKind(t!("made for another kind of processor")));
        }
        let is_movable = match u16_at(file, 16) {
            TYPE_EXECUTABLE => false,
            // Libraries are of this type as well. They have names in them that are to be found,
            // and are refused for that.
            TYPE_SHARED => true,
            _ => return Err(ExeError::WrongKind(t!("not a program but a part of one"))),
        };
        if file[6] != 1 || u32_at(file, 20) != 1 {
            return Err(ExeError::BadHeader(t!("unknown version of the format")));
        }
        if usize::from(u16_at(file, 52)) != HEADER_BYTES {
            return Err(ExeError::BadHeader(t!("wrong size of the header")));
        }
        let program_headers = usize::from(u16_at(file, 56));
        if program_headers == 0 {
            return Err(ExeError::NothingToLoad);
        }
        if usize::from(u16_at(file, 54)) != PROGRAM_HEADER_BYTES {
            return Err(ExeError::BadHeader(t!("wrong size of a program header")));
        }
        if program_headers > MAX_PROGRAM_HEADERS {
            return Err(ExeError::BadHeader(t!("too many program headers")));
        }
        let program_header_offset =
            usize::try_from(u64_at(file, 32)).map_err(|_| ExeError::Truncated(t!("its program headers start")))?;
        let table_end = program_header_offset
            .checked_add(program_headers * PROGRAM_HEADER_BYTES)
            .ok_or(ExeError::Truncated(t!("its program headers end")))?;
        if program_header_offset < HEADER_BYTES || table_end as u64 > file_len {
            return Err(ExeError::Truncated(t!("its program headers end")));
        }
        Ok(Self {
            entry: u64_at(file, 24),
            is_movable,
            program_header_offset,
            program_headers,
        })
    }
}

/// One program header: a part of the file and what it is for.
pub struct ProgramHeader {
    pub kind: u32,
    flags: u32,
    offset: u64,
    address: u64,
    file_size: u64,
    pub memory_size: u64,
}

impl ProgramHeader {
    /// Reads the header with the given index. [`Header::read`] has made sure
    /// that the whole table lies inside the file.
    pub fn read(file: &[u8], header: &Header, index: usize) -> Result<Self, ExeError> {
        let at = Self::place(header, index);
        let bytes = file.get(at..at + PROGRAM_HEADER_BYTES).ok_or(ExeError::Truncated(t!("its program headers end")))?;
        barrier();
        Ok(Self::parse(bytes))
    }

    /// Where the header with the given index starts in the file.
    pub fn place(header: &Header, index: usize) -> usize {
        header.program_header_offset + index * PROGRAM_HEADER_BYTES
    }

    /// Reads a header from its [`PROGRAM_HEADER_BYTES`] bytes.
    pub fn parse(bytes: &[u8]) -> Self {
        Self {
            kind: u32_at(bytes, 0),
            flags: u32_at(bytes, 4),
            offset: u64_at(bytes, 8),
            address: u64_at(bytes, 16),
            file_size: u64_at(bytes, 32),
            memory_size: u64_at(bytes, 40),
        }
    }

    /// Where the notes this header names are in the file, and how many
    /// bytes they take: [`MAX_NOTE_BYTES`] at most, so that whoever reads
    /// them apart from the rest of the file knows how much room they need.
    pub fn notes(&self) -> Result<(u64, usize), ExeError> {
        match usize::try_from(self.file_size) {
            Ok(size) if size <= MAX_NOTE_BYTES => Ok((self.offset, size)),
            _ => Err(ExeError::BadNote(t!("it is longer than a note may be"))),
        }
    }

    /// The bytes of the file this header names.
    fn bytes<'a>(&self, file: &'a [u8], what: &'static str) -> Result<&'a [u8], ExeError> {
        let start = usize::try_from(self.offset).map_err(|_| ExeError::Truncated(what))?;
        let size = usize::try_from(self.file_size).map_err(|_| ExeError::Truncated(what))?;
        let end = start.checked_add(size).ok_or(ExeError::Truncated(what))?;
        let bytes = file.get(start..end).ok_or(ExeError::Truncated(what))?;
        barrier();
        Ok(bytes)
    }

    /// The table that says what the linker has left to be done when the program starts.
    pub fn table<'a>(&self, file: &'a [u8]) -> Result<&'a [u8], ExeError> {
        self.bytes(file, t!("what its linker has left to be done ends"))
    }

    /// The addresses this header names: the first, and the one after the
    /// last. `None` if they do not fit into an address.
    pub fn range(&self) -> Option<(u64, u64)> {
        Some((self.address, self.address.checked_add(self.memory_size)?))
    }

    /// The part to load that this header describes.
    pub fn segment(&self, file: &[u8]) -> Result<Segment, ExeError> {
        let bytes = self.bytes(file, t!("one of the parts to load ends"))?;
        if self.file_size > self.memory_size {
            return Err(ExeError::BadHeader(t!("a part holds more in the file than it takes in memory")));
        }
        if self.address.checked_add(self.memory_size).is_none() {
            return Err(ExeError::OutsideUserSpace { address: self.address });
        }
        if self.flags & FLAG_READ == 0 && self.flags & (FLAG_WRITE | FLAG_EXECUTE) == 0 {
            return Err(ExeError::BadHeader(t!("a part to load that may not be used at all")));
        }
        Ok(Segment {
            address: self.address,
            memory_size: self.memory_size,
            file_offset: self.offset as usize,
            file_size: bytes.len(),
            writable: self.flags & FLAG_WRITE != 0,
            relocated: self.flags & FLAG_WRITE != 0,
            executable: self.flags & FLAG_EXECUTE != 0,
        })
    }

    /// Looks through the notes this header names for the one of DuffOS.
    pub fn find_note<'a>(&self, file: &'a [u8]) -> Result<Option<Manifest<'a>>, ExeError> {
        let notes = self.bytes(file, t!("its notes end"))?;
        self.notes()?;
        match note_in(notes)? {
            Some((start, end)) => Ok(Some(manifest_in(&notes[start..end])?)),
            None => Ok(None),
        }
    }
}

/// Looks through notes for the one of DuffOS, and says where its text
/// starts and ends in them.
pub fn note_in(notes: &[u8]) -> Result<Option<(usize, usize)>, ExeError> {
    let mut at = 0;
    // Each note: the lengths of its name and of its contents, its type,
    // then the name and the contents, each filled up to four bytes.
    while notes.len() - at >= 12 {
        let note = &notes[at..];
        let name_len = u32_at(note, 0) as usize;
        let contents_len = u32_at(note, 4) as usize;
        let kind = u32_at(note, 8);
        let name_end = 12usize.checked_add(name_len).ok_or(ExeError::BadNote(t!("a length is wrong")))?;
        let contents_start = name_end.checked_next_multiple_of(4).ok_or(ExeError::BadNote(t!("a length is wrong")))?;
        let contents_end = contents_start.checked_add(contents_len).ok_or(ExeError::BadNote(t!("a length is wrong")))?;
        if contents_end > note.len() {
            return Err(ExeError::BadNote(t!("it ends after the part of the file that holds it")));
        }
        barrier();
        if &note[12..name_end] == NOTE_NAME && kind == NOTE_TYPE {
            return Ok(Some((at + contents_start, at + contents_end)));
        }
        at += contents_end.checked_next_multiple_of(4).unwrap_or(usize::MAX).min(note.len());
    }
    Ok(None)
}

/// The text of the note of DuffOS, as what the program says about itself.
pub fn manifest_in(text: &[u8]) -> Result<Manifest<'_>, ExeError> {
    match core::str::from_utf8(text) {
        Ok(text) => Ok(Manifest::new(text)),
        Err(_) => Err(ExeError::BadNote(t!("its text is not valid UTF-8"))),
    }
}

fn put_u16(file: &mut [u8], offset: usize, value: u16) {
    file[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn put_u32(file: &mut [u8], offset: usize, value: u32) {
    file[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_u64(file: &mut [u8], offset: usize, value: u64) {
    file[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

/// See [`crate::build`]. The file: the header, two program headers (the
/// code, the note), the note, zeros up to the end of the first page, the
/// code.
pub fn build(code: &[u8], manifest: &str, file: &mut [u8]) -> Option<usize> {
    let note_at = HEADER_BYTES + 2 * PROGRAM_HEADER_BYTES;
    let name_bytes = NOTE_NAME.len().next_multiple_of(4);
    let note_bytes = 12 + name_bytes + manifest.len().next_multiple_of(4);
    let total = BUILT_HEADER_BYTES.checked_add(code.len())?;
    if note_at + note_bytes > BUILT_HEADER_BYTES || total > file.len() || code.is_empty() {
        return None;
    }
    file[..BUILT_HEADER_BYTES].fill(0);

    file[..4].copy_from_slice(&MAGIC);
    file[4] = CLASS_64;
    file[5] = DATA_LITTLE_ENDIAN;
    file[6] = 1;
    put_u16(file, 16, TYPE_EXECUTABLE);
    put_u16(file, 18, MACHINE_X86_64);
    put_u32(file, 20, 1);
    put_u64(file, 24, IMAGE_BASE);
    put_u64(file, 32, HEADER_BYTES as u64);
    put_u16(file, 52, HEADER_BYTES as u16);
    put_u16(file, 54, PROGRAM_HEADER_BYTES as u16);
    put_u16(file, 56, 2);

    let load = HEADER_BYTES;
    put_u32(file, load, PT_LOAD);
    put_u32(file, load + 4, FLAG_READ | FLAG_EXECUTE);
    put_u64(file, load + 8, BUILT_HEADER_BYTES as u64);
    put_u64(file, load + 16, IMAGE_BASE);
    put_u64(file, load + 24, IMAGE_BASE);
    put_u64(file, load + 32, code.len() as u64);
    put_u64(file, load + 40, code.len() as u64);
    put_u64(file, load + 48, PAGE_SIZE);

    let note = HEADER_BYTES + PROGRAM_HEADER_BYTES;
    put_u32(file, note, PT_NOTE);
    put_u32(file, note + 4, FLAG_READ);
    put_u64(file, note + 8, note_at as u64);
    put_u64(file, note + 32, note_bytes as u64);
    put_u64(file, note + 40, note_bytes as u64);
    put_u64(file, note + 48, 4);

    put_u32(file, note_at, NOTE_NAME.len() as u32);
    put_u32(file, note_at + 4, manifest.len() as u32);
    put_u32(file, note_at + 8, NOTE_TYPE);
    file[note_at + 12..note_at + 12 + NOTE_NAME.len()].copy_from_slice(NOTE_NAME);
    let text_at = note_at + 12 + name_bytes;
    file[text_at..text_at + manifest.len()].copy_from_slice(manifest.as_bytes());

    file[BUILT_HEADER_BYTES..total].copy_from_slice(code);
    Some(total)
}
