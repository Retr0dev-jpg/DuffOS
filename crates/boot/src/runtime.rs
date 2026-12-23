//! The memory that the firmware uses for its runtime services, and what each part of
//! it may be used for.
//!
//! The firmware goes on being there when the system has taken over, for a few
//! services: its variables, the end of the power. The memory map says which memory
//! belongs to them, in large pieces. The programs of the firmware are loaded into
//! those of the type "runtime services code" as a whole, with their variables, so
//! such a piece is written to as well as run. Memory that can be both is what
//! somebody needs who has found a mistake in a system. Since UEFI 2.6 the firmware
//! says more: the *memory attributes table* has the parts of the programs one by one,
//! and which of them are never written to and which are never run.
//!
//! The table was made by the firmware, and there are firmwares that have it wrong.
//! What does not fit into the memory map is passed over, and the memory it was about
//! is treated as if there was no table.

use alloc::vec::Vec;

/// Size of a page of the firmware, in every table of it.
const PAGE: u64 = 4096;

/// An attribute of memory: whether it is cached like any other.
pub const WRITE_BACK: u64 = 1 << 3;
/// Nothing is run from it.
const NEVER_RUN: u64 = 1 << 14;
/// Nobody writes to it.
const READ_ONLY: u64 = 1 << 17;
/// It belongs to the runtime services.
pub const RUNTIME: u64 = 1 << 63;

/// What the memory map says a piece of memory is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Code,
    Data,
    /// Something else that the services use: the registers of a device, such as the
    /// memory chip with the variables, or memory of another type.
    Other,
}

/// A piece of the memory map that belongs to the runtime services.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub start: u64,
    /// The first address after it.
    pub end: u64,
    pub kind: Kind,
    /// It is memory that is cached, and not the registers of a device.
    pub cached: bool,
}

/// How a part of it has to be mapped while a service runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Access {
    /// It is run, and never written to.
    Code,
    /// It is written to, and never run.
    Data,
    /// Neither of the two.
    ReadOnly,
    /// Nobody knows which parts of it are code. It has to be both.
    CodeAndData,
    /// It is not cached: every access reaches the device.
    Device,
}

/// Memory that is mapped in one way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Piece {
    pub start: u64,
    pub end: u64,
    pub access: Access,
}

/// How long the memory attributes table is that begins with these bytes. `None` if
/// it is none, or has more in it than any firmware has.
pub fn table_bytes(head: &[u8; HEAD_BYTES]) -> Option<usize> {
    const MOST_ENTRIES: usize = 4096;
    let [version, count, entry_bytes, _] = numbers(head);
    // The second version has only more to say in the field that nobody needs here.
    let is_one = matches!(version, 1 | 2)
        && (1..=MOST_ENTRIES).contains(&(count as usize))
        && (ENTRY_BYTES..=4 * ENTRY_BYTES).contains(&(entry_bytes as usize))
        && entry_bytes % 8 == 0;
    is_one.then(|| HEAD_BYTES + count as usize * entry_bytes as usize)
}

/// Bytes in front of the entries.
pub const HEAD_BYTES: usize = 16;
/// Bytes of an entry that this knows.
const ENTRY_BYTES: usize = 40;

fn numbers(head: &[u8; HEAD_BYTES]) -> [u32; 4] {
    core::array::from_fn(|index| {
        let at = index * 4;
        u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]])
    })
}

/// What the table says about a part of the memory.
fn entry(bytes: &[u8]) -> Option<(u64, u64, u64)> {
    let word = |at: usize| Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?));
    let (start, pages, attributes) = (word(8)?, word(24)?, word(32)?);
    let end = start.checked_add(pages.checked_mul(PAGE)?)?;
    (start.is_multiple_of(PAGE) && start < end).then_some((start, end, attributes))
}

/// How the memory of the runtime services has to be mapped.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Layout {
    /// In the order of their addresses. None of them overlap.
    pub pieces: Vec<Piece>,
    /// How many entries of the table were of no use.
    pub passed_over: usize,
}

impl Layout {
    /// Works it out from the memory map and from the bytes of the memory attributes
    /// table, if there is one, which [`table_bytes`] has found to be one.
    pub fn new(regions: &[Region], table: Option<&[u8]>) -> Self {
        let mut told = Vec::new();
        let mut passed_over = 0;
        if let Some((head, entries)) = table.and_then(<[u8]>::split_first_chunk::<HEAD_BYTES>) {
            let [_, count, entry_bytes, _] = numbers(head);
            for bytes in entries.chunks_exact((entry_bytes as usize).max(ENTRY_BYTES)).take(count as usize) {
                let is_in = |region: &Region, start, end| region.start <= start && end <= region.end;
                let found = entry(bytes).filter(|&(start, end, _)| {
                    regions.iter().any(|region| region.kind != Kind::Other && is_in(region, start, end))
                });
                match found {
                    Some(found) => told.push(found),
                    None => passed_over += 1,
                }
            }
        }

        let mut pieces: Vec<Piece> = Vec::new();
        let mut regions: Vec<Region> = regions.iter().copied().filter(|region| region.start < region.end).collect();
        regions.sort_unstable_by_key(|region| region.start);
        let mut done = 0;
        for region in regions {
            // Two regions that overlap are a mistake of the firmware. The first one has it.
            let start = region.start.max(done);
            if start >= region.end {
                continue;
            }
            done = region.end;
            // From each place where something begins or ends to the next.
            let mut places: Vec<u64> = told.iter().flat_map(|&(from, to, _)| [from, to]).collect();
            places.retain(|place| (start + 1..region.end).contains(place));
            places.extend([start, region.end]);
            places.sort_unstable();
            places.dedup();
            for pair in places.windows(2) {
                let (from, to) = (pair[0], pair[1]);
                let attributes = told.iter().rfind(|(start, end, _)| (*start..*end).contains(&from)).map(|(_, _, found)| *found);
                add(&mut pieces, Piece { start: from, end: to, access: access(&region, attributes) });
            }
        }
        Self { pieces, passed_over }
    }

    /// Whether all of the memory from `start` on, `bytes` bytes, may be run.
    pub fn can_run(&self, start: u64, bytes: u64) -> bool {
        self.pieces
            .iter()
            .find(|piece| (piece.start..piece.end).contains(&start))
            .is_some_and(|piece| matches!(piece.access, Access::Code | Access::CodeAndData) && piece.end - start >= bytes)
    }

    /// How many bytes are mapped in this way.
    pub fn bytes(&self, access: Access) -> u64 {
        self.pieces.iter().filter(|piece| piece.access == access).map(|piece| piece.end - piece.start).sum()
    }
}

/// Adds a piece, to the one before it if it only goes on with that.
fn add(pieces: &mut Vec<Piece>, piece: Piece) {
    match pieces.last_mut() {
        Some(last) if last.end == piece.start && last.access == piece.access => last.end = piece.end,
        _ => pieces.push(piece),
    }
}

fn access(region: &Region, attributes: Option<u64>) -> Access {
    match (region.kind, attributes) {
        (Kind::Other, _) if !region.cached => Access::Device,
        (Kind::Other, _) | (Kind::Data, None) => Access::Data,
        (Kind::Code, None) => Access::CodeAndData,
        (kind, Some(attributes)) => match (attributes & READ_ONLY != 0, attributes & NEVER_RUN != 0) {
            (true, true) => Access::ReadOnly,
            (true, false) if kind == Kind::Code => Access::Code,
            // Nothing in it was ever meant to be run.
            (true, false) => Access::ReadOnly,
            (false, true) => Access::Data,
            (false, false) if kind == Kind::Code => Access::CodeAndData,
            (false, false) => Access::Data,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn region(start: u64, end: u64, kind: Kind) -> Region {
        Region { start: start * PAGE, end: end * PAGE, kind, cached: true }
    }

    fn piece(start: u64, end: u64, access: Access) -> Piece {
        Piece { start: start * PAGE, end: end * PAGE, access }
    }

    /// A table with these entries: the first page, the number of pages, and the
    /// attributes.
    fn table(entry_bytes: usize, entries: &[(u64, u64, u64)]) -> Vec<u8> {
        let mut bytes = Vec::new();
        for number in [1, entries.len() as u32, entry_bytes as u32, 0] {
            bytes.extend_from_slice(&number.to_le_bytes());
        }
        for &(start, pages, attributes) in entries {
            let from = bytes.len();
            for word in [5, start * PAGE, 0, pages, attributes] {
                bytes.extend_from_slice(&word.to_le_bytes());
            }
            bytes.resize(from + entry_bytes, 0xEE);
        }
        bytes
    }

    #[test]
    fn without_a_table_code_is_written_to_as_well() {
        let mut flash = region(100, 102, Kind::Other);
        flash.cached = false;
        let regions = [flash, region(20, 30, Kind::Data), region(10, 20, Kind::Code), region(40, 41, Kind::Other)];
        let layout = Layout::new(&regions, None);
        assert_eq!(layout.pieces, [
            piece(10, 20, Access::CodeAndData),
            piece(20, 30, Access::Data),
            piece(40, 41, Access::Data),
            piece(100, 102, Access::Device),
        ]);
        assert_eq!(layout.bytes(Access::CodeAndData), 10 * PAGE);
    }

    #[test]
    fn a_table_tells_the_parts_of_a_program_apart() {
        let regions = [region(10, 20, Kind::Code), region(20, 30, Kind::Data)];
        // As EDK II does it: the head of a program, its code, its variables; and entries
        // that are longer than what is known of them.
        for entry_bytes in [40, 48] {
            let bytes = table(entry_bytes, &[
                (10, 1, NEVER_RUN | RUNTIME),
                (11, 4, READ_ONLY | RUNTIME),
                (15, 5, NEVER_RUN | RUNTIME),
                (20, 9, NEVER_RUN | RUNTIME),
                (29, 1, NEVER_RUN | READ_ONLY | RUNTIME),
            ]);
            assert_eq!(table_bytes(bytes.first_chunk().unwrap()), Some(bytes.len()));
            let layout = Layout::new(&regions, Some(&bytes));
            assert_eq!(layout.passed_over, 0);
            assert_eq!(layout.pieces, [
                piece(10, 11, Access::Data),
                piece(11, 15, Access::Code),
                piece(15, 29, Access::Data),
                piece(29, 30, Access::ReadOnly),
            ]);
            assert!(layout.can_run(11 * PAGE, 16) && layout.can_run(15 * PAGE - 16, 16));
            assert!(!layout.can_run(15 * PAGE - 15, 16) && !layout.can_run(10 * PAGE, 16) && !layout.can_run(0, 1));
        }
    }

    #[test]
    fn what_the_table_leaves_out_is_as_without_it() {
        let regions = [region(10, 20, Kind::Code)];
        let layout = Layout::new(&regions, Some(&table(40, &[(12, 2, READ_ONLY)])));
        assert_eq!(layout.pieces, [
            piece(10, 12, Access::CodeAndData),
            piece(12, 14, Access::Code),
            piece(14, 20, Access::CodeAndData),
        ]);
    }

    #[test]
    fn entries_that_do_not_fit_the_map_are_passed_over() {
        let regions = [region(10, 20, Kind::Code), region(30, 40, Kind::Data), region(50, 60, Kind::Other)];
        let without = Layout::new(&regions, None);
        for wrong in [(5, 10, READ_ONLY), (18, 5, READ_ONLY), (25, 1, READ_ONLY), (52, 1, READ_ONLY), (12, 0, 0), (12, u64::MAX, 0)] {
            let layout = Layout::new(&regions, Some(&table(40, &[wrong])));
            assert_eq!((layout.pieces, layout.passed_over), (without.pieces.clone(), 1), "{wrong:?}");
        }
        // One that begins in the middle of a page.
        let mut bytes = table(40, &[(12, 1, READ_ONLY)]);
        bytes[HEAD_BYTES + 8] = 1;
        assert_eq!(Layout::new(&regions, Some(&bytes)).passed_over, 1);
        // The memory of data is never run, whatever the table says.
        let layout = Layout::new(&regions, Some(&table(40, &[(30, 5, READ_ONLY), (35, 5, 0)])));
        assert_eq!(layout.pieces[1..3], [piece(30, 35, Access::ReadOnly), piece(35, 40, Access::Data)]);
    }

    #[test]
    fn a_map_that_overlaps_itself_is_mapped_once() {
        let regions = [region(10, 20, Kind::Code), region(15, 25, Kind::Data), region(16, 18, Kind::Data), region(9, 9, Kind::Data)];
        let layout = Layout::new(&regions, None);
        assert_eq!(layout.pieces, [piece(10, 20, Access::CodeAndData), piece(20, 25, Access::Data)]);
    }

    #[test]
    fn only_a_table_is_taken_for_one() {
        let head = |numbers: [u32; 4]| {
            let bytes: Vec<u8> = numbers.iter().flat_map(|number| number.to_le_bytes()).collect();
            table_bytes(bytes.first_chunk().unwrap())
        };
        assert_eq!(head([1, 3, 48, 0]), Some(16 + 3 * 48));
        assert_eq!(head([2, 1, 40, 1]), Some(16 + 40));
        for wrong in [[0, 3, 48, 0], [3, 3, 48, 0], [1, 0, 48, 0], [1, 5000, 48, 0], [1, 3, 39, 0], [1, 3, 41, 0], [1, 3, 4096, 0]] {
            assert_eq!(head(wrong), None, "{wrong:?}");
        }
        // A table that is cut off gives what is there.
        let bytes = table(40, &[(10, 1, READ_ONLY), (11, 1, READ_ONLY)]);
        let layout = Layout::new(&[region(10, 20, Kind::Code)], Some(&bytes[..bytes.len() - 1]));
        assert_eq!(layout.pieces, [piece(10, 11, Access::Code), piece(11, 20, Access::CodeAndData)]);
    }
}
