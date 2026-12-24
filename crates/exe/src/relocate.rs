//! Programs that can run at any address.
//!
//! The linker lays such a program out from address 0 on, without knowing where
//! it will be. Its code finds everything from where it runs. What is left are
//! the addresses that stand in its data, such as those in a table of functions:
//! to each of them the address has to be added that the program is loaded at.
//! The linker has written down where they are, in two lists:
//!
//! * one with 24 bytes for each: where the address goes, what is to be done,
//!   and the address itself, counted from the beginning of the program (`RELA`);
//! * one that only says where, for addresses that stand in their place already
//!   (`RELR`). An entry of 8 bytes is such a place, or, if it is odd, says with
//!   one bit each which of the next 63 places hold another one.
//!
//! [`relocate`] adds the address in the bytes of the file, before any of them is
//! put into the memory of the program. So nothing has to be writable for it, and
//! a table of addresses is as safe from the program as its constants are.
//!
//! A linker can leave more to be done when a program starts: libraries that have
//! to be found, names that have to be looked up, code that has to be changed.
//! None of that is done here, and a file that asks for it is refused.

use duffos_abi::layout::{PAGE_SIZE, USER_BASE, USER_END};
use duffos_kcore::speculation::barrier;
use duffos_lang::t;

use crate::elf::u64_at;
use crate::{ExeError, Program, Segment};

/// The table that says what is left to be done: a tag and a value of 64 bits
/// each, up to the tag [`tag::NULL`].
const DYNAMIC_BYTES: usize = 16;
/// One entry of each of the two lists.
const RELA_BYTES: u64 = 24;
const RELR_BYTES: u64 = 8;
/// The size of an address.
const ADDRESS_BYTES: u64 = 8;
/// How many places an odd entry of the short list speaks of.
const PLACES_IN_AN_ENTRY: u64 = 63;
/// "Add the address the program is loaded at", with no symbol to be looked up:
/// the only thing that is done.
const RELATIVE: u64 = 8;

/// The tags that are known here.
mod tag {
    pub const NULL: u64 = 0;
    pub const NEEDED: u64 = 1;
    pub const PLT_REL_BYTES: u64 = 2;
    pub const HASH: u64 = 4;
    pub const STRING_TABLE: u64 = 5;
    pub const SYMBOL_TABLE: u64 = 6;
    pub const RELA: u64 = 7;
    pub const RELA_BYTES: u64 = 8;
    pub const RELA_ENTRY: u64 = 9;
    pub const STRING_BYTES: u64 = 10;
    pub const SYMBOL_ENTRY: u64 = 11;
    pub const PLT_REL: u64 = 20;
    pub const DEBUG: u64 = 21;
    pub const TEXT_REL: u64 = 22;
    pub const JUMP_REL: u64 = 23;
    pub const FLAGS: u64 = 30;
    pub const RELR_BYTES: u64 = 35;
    pub const RELR: u64 = 36;
    pub const RELR_ENTRY: u64 = 37;
    pub const GNU_HASH: u64 = 0x6FFF_FEF5;
    pub const RELA_COUNT: u64 = 0x6FFF_FFF9;
    pub const FLAGS_1: u64 = 0x6FFF_FFFB;
}

/// Two of the bits of [`tag::FLAGS`]: code that has to be changed, and memory of
/// its own for each thread.
const FLAG_TEXT_REL: u64 = 1 << 2;
const FLAG_STATIC_TLS: u64 = 1 << 4;

/// A table that is not what a linker writes.
pub const DAMAGED: ExeError = ExeError::BadHeader(t!("the list of the addresses that depend on where it is loaded"));

/// What the table says of one of the two lists.
#[derive(Clone, Copy, Default)]
struct Said {
    address: Option<u64>,
    bytes: Option<u64>,
    entry: Option<u64>,
}

impl Said {
    /// Where the list is in the file. It has to lie in the file whole, in one of
    /// the parts that are loaded.
    fn list(self, entry_bytes: u64, segments: &[Segment]) -> Result<List, ExeError> {
        let bytes = match (self.address, self.bytes) {
            (None, None) => return Ok(List::default()),
            (_, bytes) => bytes.ok_or(DAMAGED)?,
        };
        if self.entry != Some(entry_bytes) || !bytes.is_multiple_of(entry_bytes) {
            return Err(DAMAGED);
        }
        let address = self.address.ok_or(DAMAGED)?;
        let start = segments.iter().find_map(|segment| segment.place_of(address, bytes)).ok_or(DAMAGED)?;
        Ok(List { start, entries: (bytes / entry_bytes) as usize })
    }
}

/// One of the two lists: where it starts in the file, and how long it is.
#[derive(Clone, Copy, Debug, Default)]
struct List {
    start: usize,
    entries: usize,
}

impl List {
    /// Where its entries are in the file.
    fn places(self, entry_bytes: u64) -> impl Iterator<Item = usize> {
        (0..self.entries).map(move |index| self.start + index * entry_bytes as usize)
    }
}

/// The lists of the addresses in a program that depend on where it is loaded.
#[derive(Clone, Copy, Debug, Default)]
pub struct Relocations {
    full: List,
    short: List,
}

impl Relocations {
    /// Reads the table that says what is left to be done at the start of a program
    /// with these parts. Anything but the two lists is an error.
    pub fn read(table: &[u8], segments: &[Segment]) -> Result<Self, ExeError> {
        let (mut full, mut short) = (Said::default(), Said::default());
        let mut count = None;
        let mut has_end = false;
        for entry in table.as_chunks::<DYNAMIC_BYTES>().0 {
            let value = u64_at(entry, 8);
            match u64_at(entry, 0) {
                tag::NULL => {
                    has_end = true;
                    break;
                }
                tag::RELA => full.address = Some(value),
                tag::RELA_BYTES => full.bytes = Some(value),
                tag::RELA_ENTRY => full.entry = Some(value),
                tag::RELA_COUNT => count = Some(value),
                tag::RELR => short.address = Some(value),
                tag::RELR_BYTES => short.bytes = Some(value),
                tag::RELR_ENTRY => short.entry = Some(value),
                tag::TEXT_REL => return Err(ExeError::Needs(t!("code that is changed while it starts"))),
                tag::FLAGS if value & FLAG_TEXT_REL != 0 => {
                    return Err(ExeError::Needs(t!("code that is changed while it starts")));
                }
                tag::FLAGS if value & FLAG_STATIC_TLS != 0 => {
                    return Err(ExeError::Needs(t!("memory of its own for each thread")));
                }
                // The linker writes these tables for every such program. They hold
                // nothing as long as there is no name in the one with the names,
                // which begins with a zero byte in any case.
                tag::STRING_BYTES if value <= 1 => {}
                tag::STRING_TABLE | tag::SYMBOL_TABLE | tag::SYMBOL_ENTRY | tag::HASH | tag::GNU_HASH => {}
                // How it was linked, and room for a debugger.
                tag::FLAGS | tag::FLAGS_1 | tag::DEBUG => {}
                tag::NEEDED | tag::STRING_BYTES | tag::PLT_REL | tag::PLT_REL_BYTES | tag::JUMP_REL => {
                    return Err(ExeError::Needs(t!("libraries that are linked while it starts")));
                }
                _ => return Err(ExeError::Needs(t!("something its linker has left to be done while it starts"))),
            }
        }
        let relocations = Self {
            full: full.list(RELA_BYTES, segments)?,
            short: short.list(RELR_BYTES, segments)?,
        };
        // The linker counts those that are nothing but an address. There are no others.
        let is_counted = count.is_none_or(|count| count == relocations.full.entries as u64);
        if has_end && is_counted { Ok(relocations) } else { Err(DAMAGED) }
    }
}

/// Reads eight bytes of the file.
fn read(file: &[u8], at: usize) -> Result<u64, ExeError> {
    let bytes = file.get(at..).and_then(|rest| rest.first_chunk()).ok_or(DAMAGED)?;
    Ok(u64::from_le_bytes(*bytes))
}

/// Where in the file the address is kept that has its place at `address`: in a part that the
/// linker lets be written to until the program runs, and in what the file holds of it.
fn place(program: &Program, address: u64) -> Result<usize, ExeError> {
    let place = program
        .segments()
        .iter()
        .filter(|segment| segment.relocated)
        .find_map(|segment| segment.place_of(address, ADDRESS_BYTES))
        .ok_or(ExeError::BadPlace { address })?;
    // The file has chosen it.
    barrier();
    Ok(place)
}

/// Writes an address into the file.
fn write(file: &mut [u8], at: usize, value: u64) -> Result<(), ExeError> {
    let place = file.get_mut(at..).and_then(|rest| rest.first_chunk_mut()).ok_or(DAMAGED)?;
    *place = value.to_le_bytes();
    Ok(())
}

/// Has a program run at `base`: puts right the addresses that stand in its file,
/// which is the one that `program` was read from, and says in `program` where its
/// parts and its first instruction are from then on. Returns how many addresses
/// there were.
///
/// `base` is the beginning of a page, and the program has to fit into the part of
/// the address space that belongs to programs from there on. One that is linked to
/// its address stays where it is, whatever `base` says.
///
/// Every place is looked at before something is written there. After an error the
/// file is of no use any more, because some of its addresses may be changed already.
pub fn relocate(file: &mut [u8], program: &mut Program, base: u64) -> Result<usize, ExeError> {
    let Some(relocations) = program.relocations else {
        return Ok(0);
    };
    let fits = base.checked_add(program.end()).is_some_and(|end| end <= USER_END);
    if base < USER_BASE || !base.is_multiple_of(PAGE_SIZE) || !fits {
        return Err(ExeError::OutsideUserSpace { address: base });
    }
    let mut count = 0;
    for at in relocations.full.places(RELA_BYTES) {
        let (address, kind, target) = (read(file, at)?, read(file, at + 8)?, read(file, at + 16)?);
        if kind != RELATIVE {
            return Err(ExeError::Needs(t!("libraries that are linked while it starts")));
        }
        // What the address leads to is the program's own affair. It need not even be in the
        // program: some lead to right behind the end of something.
        write(file, place(program, address)?, base.wrapping_add(target))?;
        count += 1;
    }
    // The place that the next odd entry begins with, and where the last address ends.
    let mut next = None;
    let mut behind = 0;
    for at in relocations.short.places(RELR_BYTES) {
        let entry = read(file, at)?;
        let (first, mut bits, reaches) =
            if entry & 1 == 0 { (entry, 1, 1) } else { (next.ok_or(DAMAGED)?, entry >> 1, PLACES_IN_AN_ENTRY) };
        while bits != 0 {
            let address = first.checked_add(u64::from(bits.trailing_zeros()) * ADDRESS_BYTES).ok_or(DAMAGED)?;
            // The places are in order, so each of them comes once. That also keeps a small file
            // from making a lot of work, since one entry can name sixty-three.
            if address < behind {
                return Err(DAMAGED);
            }
            let at = place(program, address)?;
            let target = read(file, at)?;
            write(file, at, base.wrapping_add(target))?;
            count += 1;
            behind = address + ADDRESS_BYTES;
            bits &= bits - 1;
        }
        next = Some(first.checked_add(reaches * ADDRESS_BYTES).ok_or(DAMAGED)?);
    }
    program.move_to(base);
    Ok(count)
}
