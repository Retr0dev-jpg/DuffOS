//! A second reader and checker of DuffFS volumes.
//!
//! It was made from `docs/DUFFFS.md` alone, by somebody who had not seen the
//! driver (`crates/fs/src/duff`). Whoever writes a driver reads what they have
//! misunderstood back in the same way, and notices nothing; so the two are held
//! against each other, in `crates/fs/tests/duff_second` and wherever a volume is
//! made or left behind on the computer the system is built on.
//! Where they differ, one of them does not do what the document says, or the
//! document can be understood in two ways. **Nothing from the driver belongs in
//! here**, not even a table: that is why this is a crate that depends on
//! nothing, and not a module of the tests.
//!
//! It only reads. What it finds is in a [`Volume`]: the superblock, the state
//! of the journal, all files and folders, and what is wrong with them. The
//! images of the log are put in their places in memory, as section 7.3 has it
//! for a reader that must not write.
//!
//! ```no_run
//! let image = std::fs::File::open("disk.img").unwrap();
//! let mut partition = duffos_duff_reader::Part::new(image, 1 << 20, 64 << 20);
//! let volume = duffos_duff_reader::read(&mut partition).unwrap();
//! for item in volume.tree() {
//!     println!("{item}");
//! }
//! print!("{}", volume.faults);
//! ```

mod blocks;
mod check;
mod date;
mod findings;
mod journal;
pub mod name;
mod nodes;
mod rights;
mod source;
pub mod sum;
mod superblock;
mod tree;

use std::collections::BTreeMap;

pub use date::Date;
pub use findings::{Finding, Findings, Place};
pub use journal::{End, Header, Journal, NEEDS_CHECK, REPAIR_BEGUN, Record};
pub use nodes::{ATTIC, Extent, Kind, Node, ROOT};
pub use rights::{Allowed, Person};
pub use source::{Part, Source};
pub use superblock::{BITS, Superblock, usual_sizes};
pub use tree::Item;

/// How many bytes a block has.
pub const BLOCK: usize = 4096;

/// All there is to know about a volume, but for the contents of its files.
#[derive(Clone, Debug)]
pub struct Volume {
    pub superblock: Superblock,
    pub journal: Journal,
    /// Everything that is in use, by its number, the root folder and the attic
    /// too. What is damaged is not in it.
    pub nodes: BTreeMap<u32, Node>,
    /// How many blocks are used by nothing.
    pub free_blocks: u32,
    /// What is not as the document has it, or could not be read: nothing, after
    /// any change and after a power cut at any moment. Whoever holds it against
    /// what the driver says asks [`Findings::must_be_found`].
    pub faults: Findings,
    /// What does no harm, but is not written as the document asks for: bytes
    /// that should be zero, above all.
    pub remarks: Findings,
    /// What is in each folder, as its blocks have it.
    children: BTreeMap<u32, Vec<u32>>,
}

/// Reads a volume from the first byte to the last and checks it. The error says
/// why it is not one, or why this reader is not meant to read it.
pub fn read(source: &mut dyn Source) -> Result<Volume, String> {
    let mut notes = findings::Notes::default();
    let superblock = Superblock::find(source, &mut notes)?;
    let (journal, images) = Journal::read(source, &superblock, &mut notes);
    Ok(check::volume(source, superblock, journal, &images, notes))
}
