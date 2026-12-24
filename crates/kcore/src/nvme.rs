//! NVMe: the registers of a controller, the commands it takes and the
//! answers it gives.
//!
//! An NVMe disk needs no other controller: it is one itself, on the PCI bus.
//! It takes its commands from memory. The driver writes a command of 64 bytes
//! into the next place of a ring, the *submission queue*, and tells the
//! controller by writing to a register, the *doorbell*, how far the ring is
//! filled. The controller carries the command out, moves the data itself, and
//! puts an answer of 16 bytes into a second ring, the *completion queue*. One
//! pair of rings is there from the start and takes the commands that set the
//! controller up; reads and writes go through others that are made with those.
//!
//! What the driver reads and writes is a *namespace*, a disk within the disk.
//! Nearly every controller has one of them.
//!
//! The layouts are those of the NVM Express Base Specification, revision 1.4;
//! newer revisions have kept them.

use core::fmt;

use crate::label::Label;

/// Class, subclass and programming interface of an NVMe controller on the
/// PCI bus.
pub const PCI_CLASS: (u8, u8, u8) = (crate::pci::CLASS_STORAGE, 0x08, 0x02);

/// Where the registers are in the block that BAR 0 names. Those of 64 bits
/// may be used in two halves, the lower one first.
pub mod register {
    /// What the controller can do: 64 bits, see [`super::Capabilities`].
    pub const CAPABILITIES: usize = 0x00;
    /// The revision of the specification, see [`super::Version`].
    pub const VERSION: usize = 0x08;
    /// Writing a one keeps the interrupt with that number back.
    pub const INTERRUPT_MASK_SET: usize = 0x0C;
    /// Takes interrupts out of those that are kept back. Of the first pair of queues
    /// it is the lowest bit here and above.
    pub const INTERRUPT_MASK_CLEAR: usize = 0x10;
    /// Switches the controller on and off, see [`super::configuration`].
    pub const CONFIGURATION: usize = 0x14;
    /// How the controller is doing, see [`super::status`].
    pub const STATUS: usize = 0x1C;
    /// Sizes of the first pair of queues, see [`super::admin_queue_sizes`].
    pub const ADMIN_QUEUE_SIZES: usize = 0x24;
    /// Address of the first submission queue: 64 bits.
    pub const ADMIN_SUBMISSION_QUEUE: usize = 0x28;
    /// Address of the first completion queue: 64 bits.
    pub const ADMIN_COMPLETION_QUEUE: usize = 0x30;
    /// Where the doorbells begin, see [`super::Capabilities::submission_doorbell`].
    pub const DOORBELLS: usize = 0x1000;
}

/// Values of the configuration register.
pub mod configuration {
    /// The controller runs. Taking the bit away resets it.
    pub const ENABLE: u32 = 1 << 0;
    /// The way DuffOS runs a controller: pages of 4096 bytes, commands of 64
    /// bytes (2 to the power of 6), answers of 16 (2 to the power of 4).
    pub const RUN: u32 = ENABLE | 6 << 16 | 4 << 20;
    /// Added to the others when the power is about to go away: the controller
    /// is to bring everything into order first.
    pub const SHUT_DOWN: u32 = 1 << 14;
}

/// Bits of the status register.
pub mod status {
    /// The controller takes commands. It follows the bit that switches the
    /// controller on, in both directions, after some time.
    pub const READY: u32 = 1 << 0;
    /// The controller has broken down, and only a reset can help.
    pub const FATAL: u32 = 1 << 1;
    /// How far shutting down has got, and the value of a controller that is
    /// done and can lose its power.
    pub const SHUTDOWN: u32 = 0b11 << 2;
    pub const SHUTDOWN_DONE: u32 = 0b10 << 2;
}

/// Bytes in a page, the unit in which a controller is told where data is.
pub const PAGE_BYTES: usize = 4096;
/// Bytes in a command, an entry of a submission queue.
pub const COMMAND_BYTES: usize = 64;
/// Bytes in an answer, an entry of a completion queue.
pub const ANSWER_BYTES: usize = 16;
/// Bytes in what a controller says about itself or about a namespace.
pub const IDENTIFY_BYTES: usize = 4096;

/// The revision of the specification a controller follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32);

impl Version {
    /// The first revision with a list of the namespaces that are in use
    /// ([`Identify::NamespacesAfter`]). An older controller only says how
    /// many there can be, and each number has to be tried.
    pub const WITH_NAMESPACE_LIST: Version = Version(0x0001_0100);
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.0 >> 16, (self.0 >> 8) & 0xFF)?;
        match self.0 & 0xFF {
            0 => Ok(()),
            patch => write!(f, ".{patch}"),
        }
    }
}

/// What a controller can do, as its first register says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    /// Most entries a queue for reads and writes can have, at least two.
    pub entries: u32,
    /// The longest time the controller may take to become ready, or to stop.
    pub ready_timeout_ms: u64,
    /// Bytes from one doorbell to the next.
    pub stride: usize,
    /// Whether it takes the commands for reading and writing blocks. There
    /// are controllers that are only there to be managed.
    pub nvm: bool,
    /// The smallest page the controller can work with, in bytes. One that
    /// needs more than [`PAGE_BYTES`] cannot be used.
    pub min_page: u64,
}

impl Capabilities {
    /// Reads the register.
    pub fn parse(register: u64) -> Self {
        // The time is counted in steps of half a second. A controller that
        // says zero gets a step all the same.
        let steps = (register >> 24 & 0xFF).max(1);
        Self {
            // The register has the number of the last entry. It must not be
            // zero: with a single entry a full queue looks like an empty one.
            entries: (register & 0xFFFF).max(1) as u32 + 1,
            ready_timeout_ms: steps * 500,
            stride: 4 << (register >> 32 & 0xF),
            nvm: register & 1 << 37 != 0,
            min_page: 4096 << (register >> 48 & 0xF),
        }
    }

    /// Where the doorbell of a submission queue is. It is told the place
    /// behind the last command.
    pub fn submission_doorbell(&self, queue: u16) -> usize {
        register::DOORBELLS + 2 * queue as usize * self.stride
    }

    /// Where the doorbell of a completion queue is. It is told the place
    /// behind the last answer that was read.
    pub fn completion_doorbell(&self, queue: u16) -> usize {
        self.submission_doorbell(queue) + self.stride
    }
}

/// The value for [`register::ADMIN_QUEUE_SIZES`]: both queues with `entries`
/// entries, 2 to 4096.
pub fn admin_queue_sizes(entries: u16) -> u32 {
    assert!(entries <= 4096, "the first NVMe queues have at most 4096 entries");
    let last = last_entry(entries);
    last << 16 | last
}

/// Sizes of queues are given by the number of the last entry.
fn last_entry(entries: u16) -> u32 {
    assert!(entries >= 2, "an NVMe queue has at least two entries");
    entries as u32 - 1
}

/// Where the data of a command is, page by page (PRP, "physical region
/// page"): the first page, and either the second one or the address of a list
/// of all others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Prps {
    pub first: u64,
    pub second: u64,
}

impl Prps {
    /// For a structure that fills one page and begins with it.
    fn page(address: u64) -> Self {
        Self {
            first: address,
            second: 0,
        }
    }
}

/// Says where `bytes` bytes of data are that lie in one piece of memory from
/// the physical address `buffer` on.
///
/// Data that touches more than two pages needs the list. It is written to
/// `list`, which is the page of memory at the physical address `list_at` or a
/// copy that is brought there before the command is given. A list has room
/// for 512 pages, and so a command for 2 MiB.
///
/// `None` if the list is too short for the data, or if an address is none a
/// controller takes: data begins at a multiple of four, the list with a page.
pub fn prps(buffer: u64, bytes: usize, list: &mut [u64], list_at: u64) -> Option<Prps> {
    const PAGE: u64 = PAGE_BYTES as u64;
    if !buffer.is_multiple_of(4) || !list_at.is_multiple_of(PAGE) {
        return None;
    }
    // Only the first address may lie inside a page.
    let in_first = PAGE - buffer % PAGE;
    let next = buffer - buffer % PAGE + PAGE;
    let pages = (bytes as u64).saturating_sub(in_first).div_ceil(PAGE) as usize;
    let second = match pages {
        0 => 0,
        1 => next,
        // The last entry of a full page would lead on to another list if
        // more were to come.
        pages if pages > PAGE_BYTES / 8 => return None,
        pages => {
            for (entry, page) in list.get_mut(..pages)?.iter_mut().zip(0..) {
                *entry = next + page * PAGE;
            }
            list_at
        }
    };
    Some(Prps { first: buffer, second })
}

/// What a controller can be asked to describe. The answer is
/// [`IDENTIFY_BYTES`] long.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Identify {
    /// The namespace with this number, see [`parse_namespace`].
    Namespace(u32),
    /// The controller itself, see [`parse_controller`].
    Controller,
    /// The namespaces in use whose numbers are above this one, see
    /// [`namespaces`]. Numbers begin with one.
    NamespacesAfter(u32),
}

/// A command, without the number that ties the answer to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command([u32; COMMAND_BYTES / 4]);

impl Command {
    fn new(operation: u8, namespace: u32, data: Prps) -> Self {
        let mut words = [0; COMMAND_BYTES / 4];
        words[0] = operation as u32;
        words[1] = namespace;
        words[6] = data.first as u32;
        words[7] = (data.first >> 32) as u32;
        words[8] = data.second as u32;
        words[9] = (data.second >> 32) as u32;
        Self(words)
    }

    /// Sets the words of the command that depend on what it does, from the
    /// tenth on.
    fn with(mut self, words: &[u32]) -> Self {
        self.0[10..10 + words.len()].copy_from_slice(words);
        self
    }

    /// The command as it goes into the queue. The answer to it will have the
    /// same `id`; no two commands that are under way may have one in common.
    pub fn to_bytes(&self, id: u16) -> [u8; COMMAND_BYTES] {
        let mut bytes = [0; COMMAND_BYTES];
        for (place, word) in bytes.as_chunks_mut().0.iter_mut().zip(self.0) {
            *place = word.to_le_bytes();
        }
        bytes[2..4].copy_from_slice(&id.to_le_bytes());
        bytes
    }

    // --- Commands for the first queue ----------------------------------------

    /// Asks for a description, to be put into the page at `page`.
    pub fn identify(what: Identify, page: u64) -> Self {
        let (kind, namespace) = match what {
            Identify::Namespace(number) => (0, number),
            Identify::Controller => (1, 0),
            Identify::NamespacesAfter(number) => (2, number),
        };
        Self::new(0x06, namespace, Prps::page(page)).with(&[kind])
    }

    /// Asks for `pairs` pairs of queues for reads and writes, at least one.
    /// It has to come before the first of them is made.
    pub fn set_queue_count(pairs: u16) -> Self {
        assert!(pairs > 0, "an NVMe controller has at least one pair of queues");
        let last = pairs as u32 - 1;
        // Feature 7, the number of queues of either kind.
        Self::new(0x09, 0, Prps::default()).with(&[0x07, last << 16 | last])
    }

    /// Makes the completion queue number `id` out of the memory at `at`, which
    /// is in one piece, begins with a page and is all zeros. With a `vector`
    /// the controller sends that interrupt when an answer has come.
    pub fn create_completion_queue(id: u16, entries: u16, at: u64, vector: Option<u16>) -> Self {
        let interrupts = vector.map_or(0, |vector| (vector as u32) << 16 | 1 << 1);
        // Bit 0: the queue is in one piece.
        Self::new(0x05, 0, Prps::page(at)).with(&[last_entry(entries) << 16 | id as u32, interrupts | 1])
    }

    /// Makes the submission queue number `id` out of the memory at `at`, which
    /// is in one piece and begins with a page. The answers go to the queue
    /// `completion`, which has to be there already.
    pub fn create_submission_queue(id: u16, entries: u16, at: u64, completion: u16) -> Self {
        Self::new(0x01, 0, Prps::page(at)).with(&[last_entry(entries) << 16 | id as u32, (completion as u32) << 16 | 1])
    }

    // --- Commands for the others ---------------------------------------------

    /// Reads `blocks` blocks of the namespace, at least one, from the block
    /// `first` on. The size of a block is that of [`NamespaceInfo`].
    pub fn read(namespace: u32, first: u64, blocks: u16, data: Prps) -> Self {
        Self::transfer(0x02, namespace, first, blocks, data)
    }

    /// Writes `blocks` blocks, see [`Self::read`].
    pub fn write(namespace: u32, first: u64, blocks: u16, data: Prps) -> Self {
        Self::transfer(0x01, namespace, first, blocks, data)
    }

    fn transfer(operation: u8, namespace: u32, first: u64, blocks: u16, data: Prps) -> Self {
        // The count is stored minus one: zero blocks cannot be asked for, and
        // would become the largest request there is.
        assert!(blocks > 0, "an NVMe command moves at least one block");
        Self::new(operation, namespace, data).with(&[first as u32, (first >> 32) as u32, blocks as u32 - 1])
    }

    /// Brings what the namespace keeps in a cache to the medium.
    pub fn flush(namespace: u32) -> Self {
        Self::new(0x00, namespace, Prps::default())
    }
}

/// An answer of the controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answer {
    /// What the command gives back besides its data; most give nothing.
    pub result: u32,
    /// How far the controller has emptied the submission queue.
    pub submission_head: u16,
    /// The number of the command.
    pub id: u16,
    pub outcome: Result<(), Failure>,
}

impl Answer {
    /// Where the last word of an entry is, which says whether the entry is
    /// new ([`Ring::is_new`]). It has to be read before the others: the
    /// controller may be writing the entry at that moment, and the last word
    /// is the one that arrives last.
    pub const LAST_WORD: usize = 12;

    /// Reads an entry that is known to be new.
    pub fn parse(entry: &[u8; ANSWER_BYTES]) -> Self {
        let word = |offset: usize| {
            u32::from_le_bytes([entry[offset], entry[offset + 1], entry[offset + 2], entry[offset + 3]])
        };
        let last = word(Self::LAST_WORD);
        Self {
            result: word(0),
            submission_head: word(8) as u16,
            id: last as u16,
            outcome: Failure::parse(last),
        }
    }
}

/// Why a command was not carried out, as the controller says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Failure {
    /// The group the code belongs to: 0 for what any command can meet, 1 for
    /// what only this one can, 2 for errors of the medium, 7 for the maker's own.
    pub kind: u8,
    pub code: u8,
    /// Whether the same command may do better if it is given once more.
    pub again: bool,
}

impl Failure {
    /// Reads the last word of an answer.
    fn parse(last: u32) -> Result<(), Self> {
        let (code, kind) = ((last >> 17) as u8, (last >> 25) as u8 & 0b111);
        if (kind, code) == (0, 0) {
            return Ok(());
        }
        Err(Self {
            kind,
            code,
            again: last & 1 << 31 == 0,
        })
    }

    /// The usual ones in words.
    fn words(&self) -> Option<&'static str> {
        Some(match (self.kind, self.code) {
            (0, 0x01) => "unknown command",
            (0, 0x02) => "a field of the command cannot be",
            (0, 0x04) => "the data could not be moved",
            (0, 0x05) => "ended because the power is going away",
            (0, 0x06) => "internal error",
            (0, 0x0B) => "no such namespace, or one in a wrong format",
            (0, 0x13) => "the data begins at an address that cannot be",
            (0, 0x1C) => "erasing the disk failed, and only that can be done again",
            (0, 0x1D) => "the disk is being erased",
            (0, 0x20) => "the namespace is protected against writing",
            (0, 0x80) => "block beyond the end",
            (0, 0x81) => "no room is left behind the blocks",
            (0, 0x82) => "the namespace is not ready",
            (0, 0x84) => "the namespace is being formatted",
            (1, 0x00) => "the queue for the answers is missing",
            (1, 0x01) => "no queue can have this number",
            (1, 0x02) => "no queue can have this size",
            (1, 0x08) => "no interrupt can have this number",
            (1, 0x82) => "the blocks can only be read",
            (2, 0x80) => "the medium could not be written",
            (2, 0x81) => "the medium could not be read",
            (2, 0x82..=0x84) => "the check of the data failed",
            (2, 0x86) => "access denied",
            (2, 0x87) => "the block was never written",
            _ => return None,
        })
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.words() {
            Some(words) => write!(f, "{words} (error {}/{:#04x})", self.kind, self.code),
            None => write!(f, "error {}/{:#04x}", self.kind, self.code),
        }
    }
}

/// How far the driver has got in a queue: one for the commands it writes and
/// one for the answers it reads. Both begin anew with the queue.
///
/// Nothing here counts what is under way. Whoever gives several commands at
/// once must not let the place of the next one reach the
/// [`Answer::submission_head`] from behind: the controller would take the full
/// queue for an empty one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ring {
    entries: u16,
    next: u16,
    /// Every answer carries a bit that changes its value with each round of
    /// the ring. This is the value of the round the ring is in, and an entry
    /// with the other one is still left from the round before.
    phase: bool,
}

impl Ring {
    /// For a queue that is still empty and whose memory is all zeros.
    pub fn new(entries: u16) -> Self {
        last_entry(entries);
        Self {
            entries,
            next: 0,
            phase: true,
        }
    }

    /// The place of the next entry.
    pub fn next(&self) -> usize {
        self.next as usize
    }

    /// Whether there is an answer at [`Self::next`] that was not read yet, by
    /// the last word of the entry ([`Answer::LAST_WORD`]).
    pub fn is_new(&self, last_word: u32) -> bool {
        (last_word & 1 << 16 != 0) == self.phase
    }

    /// Goes on to the next entry, after the command was written or the answer
    /// read. Returns what the doorbell of the queue has to be told.
    pub fn advance(&mut self) -> u32 {
        self.next += 1;
        if self.next == self.entries {
            self.next = 0;
            self.phase = !self.phase;
        }
        self.next as u32
    }
}

/// What a controller says about itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControllerInfo {
    pub model: Label<40>,
    pub serial: Label<20>,
    pub firmware: Label<8>,
    /// Most bytes one command may move; `None` if the controller sets no limit.
    pub max_bytes: Option<u32>,
    /// Whether what is written may stay in a cache that loses it with the
    /// power, until it is flushed.
    pub write_cache: bool,
    /// The highest number a namespace can have.
    pub namespaces: u32,
    /// How long shutting down may take.
    pub shutdown_ms: u32,
}

/// Shutting down gets at least this long, whatever the controller says, and
/// no longer than that.
const SHUTDOWN_MS: core::ops::RangeInclusive<u32> = 5_000..=60_000;

fn word_at(page: &[u8; IDENTIFY_BYTES], offset: usize) -> u32 {
    u32::from_le_bytes([page[offset], page[offset + 1], page[offset + 2], page[offset + 3]])
}

/// Reads the answer to [`Identify::Controller`].
pub fn parse_controller(page: &[u8; IDENTIFY_BYTES]) -> ControllerInfo {
    let text = |first: usize, bytes: usize| page[first..first + bytes].iter().copied();
    // The limit is a power of two of the smallest page the controller knows.
    // That is one of 4096 bytes, or the controller cannot be used at all.
    let max_bytes = match page[77] {
        0 => None,
        power => 1u32.checked_shl(power as u32).and_then(|pages| pages.checked_mul(PAGE_BYTES as u32)),
    };
    ControllerInfo {
        serial: Label::decode(text(4, 20)),
        model: Label::decode(text(24, 40)),
        firmware: Label::decode(text(64, 8)),
        max_bytes,
        write_cache: page[525] & 1 != 0,
        namespaces: word_at(page, 516),
        // Given in microseconds, and zero if the controller does not say.
        shutdown_ms: word_at(page, 88).div_ceil(1000).clamp(*SHUTDOWN_MS.start(), *SHUTDOWN_MS.end()),
    }
}

/// How many namespaces of a controller are looked at. The ones in computers have
/// one, and the largest in data centers up to 128. A controller that says there
/// could be four thousand million is not asked about each of them.
pub const MOST_NAMESPACES: usize = 256;

/// Reads the answer to [`Identify::NamespacesAfter`]: the numbers, in rising
/// order, 1024 at most, which is more than [`MOST_NAMESPACES`]. The list ends
/// where they do not rise any more, whatever stands behind that, so that nobody
/// takes a namespace for two.
pub fn namespaces(page: &[u8; IDENTIFY_BYTES]) -> impl Iterator<Item = u32> {
    let mut last = 0;
    (0..IDENTIFY_BYTES).step_by(4).map(|offset| word_at(page, offset)).take_while(move |&number| {
        let rises = number > last;
        last = number;
        rises
    })
}

/// The size of a namespace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NamespaceInfo {
    /// How many blocks it has. Their bytes can be counted with 64 bits,
    /// whatever the controller says.
    pub blocks: u64,
    /// Bytes in a block: 512, 1024, 2048 or 4096.
    pub block_bytes: u32,
}

/// Why a namespace cannot be used as a disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamespaceError {
    /// It has no blocks. That is also the answer for a number that is not in use.
    Empty,
    /// There are more bytes to each block than its data, and the driver would
    /// have to move them as well.
    Metadata,
    /// Each block comes with a checksum the driver would have to make.
    Protection,
    /// Blocks of a size no disk of DuffOS has.
    SectorSize(u32),
}

impl fmt::Display for NamespaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NamespaceError::Empty => f.write_str("it has no blocks"),
            NamespaceError::Metadata => f.write_str("blocks with metadata"),
            NamespaceError::Protection => f.write_str("blocks with protection information"),
            NamespaceError::SectorSize(bytes) => write!(f, "blocks of {bytes} bytes"),
        }
    }
}

/// Reads the answer to [`Identify::Namespace`].
pub fn parse_namespace(page: &[u8; IDENTIFY_BYTES]) -> Result<NamespaceInfo, NamespaceError> {
    let blocks = word_at(page, 0) as u64 | (word_at(page, 4) as u64) << 32;
    if blocks == 0 {
        return Err(NamespaceError::Empty);
    }
    if page[29] & 0b111 != 0 {
        return Err(NamespaceError::Protection);
    }
    // The namespace lists the formats it could have; one byte says which it
    // has. Bits 5 and 6 are the upper half of that number, but were left
    // undefined before there could be more than 16 formats.
    let more_than_16 = page[25] >= 16;
    let format = page[26] & 0xF | if more_than_16 { page[26] >> 1 & 0x30 } else { 0 };
    let format = word_at(page, 128 + 4 * format as usize);
    if format & 0xFFFF != 0 {
        return Err(NamespaceError::Metadata);
    }
    let block_bytes = 1u32.checked_shl(format >> 16 & 0xFF).unwrap_or(u32::MAX);
    if !(512..=4096).contains(&block_bytes) {
        return Err(NamespaceError::SectorSize(block_bytes));
    }
    Ok(NamespaceInfo {
        blocks: blocks.min(u64::MAX / block_bytes as u64),
        block_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page that is all zeros but for these pieces.
    fn page(pieces: &[(usize, &[u8])]) -> [u8; IDENTIFY_BYTES] {
        let mut page = [0; IDENTIFY_BYTES];
        for (at, bytes) in pieces {
            page[*at..*at + bytes.len()].copy_from_slice(bytes);
        }
        page
    }

    /// What the controller of QEMU 8.2.2 says about itself with
    /// `-device nvme,serial=duffos0,drive=..`, up to what comes after the
    /// parts that every controller has.
    fn qemu_controller() -> [u8; IDENTIFY_BYTES] {
        page(&[
            (0, &[0x36, 0x1B, 0xF4, 0x1A]),
            (4, b"duffos0             "),
            (24, b"QEMU NVMe Ctrl                          "),
            (64, b"8.2.2   "),
            (72, &[6, 0, 84, 82, 0, 7, 0, 0, 0, 4, 1]),
            (93, &[1, 0, 0, 0, 128]),
            (111, &[1]),
            (256, &[42, 1, 3, 3, 3, 7]),
            (266, &[87, 1, 117, 1]),
            (512, &[102, 68, 0, 0, 0, 1, 0, 0, 93, 1, 0, 0, 0, 7]),
            (534, &[3, 0, 1]),
            (768, b"nqn.2019-08.org.qemu:duffos0"),
            (2048, &[196, 9, 0, 0, 16, 0, 0, 0, 4]),
        ])
    }

    /// The formats every namespace of QEMU offers, and the bytes before the
    /// one that says which of them it has.
    const QEMU_NAMESPACE: [(usize, &[u8]); 2] = [
        (24, &[20, 7]),
        (130, &[9, 0, 8, 0, 9, 0, 16, 0, 9, 0, 64, 0, 9, 0, 0, 0, 12, 0, 8, 0, 12, 0, 16, 0, 12, 0, 64, 0, 12]),
    ];

    /// The small steps of a generator whose numbers are the same each time.
    fn noise(state: &mut u64) -> u64 {
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        *state
    }

    #[test]
    fn reads_what_a_controller_can_do() {
        // The register of QEMU's controller.
        let qemu = Capabilities::parse(0x0040_1820_0F01_07FF);
        assert_eq!(
            qemu,
            Capabilities {
                entries: 2048,
                ready_timeout_ms: 7_500,
                stride: 4,
                nvm: true,
                min_page: 4096,
            }
        );
        // The least and the most a controller can say.
        let least = Capabilities::parse(0);
        assert_eq!((least.entries, least.ready_timeout_ms, least.stride), (2, 500, 4));
        assert_eq!((least.nvm, least.min_page), (false, 4096));
        let most = Capabilities::parse(u64::MAX);
        assert_eq!((most.entries, most.ready_timeout_ms, most.stride), (65_536, 127_500, 4 << 15));
        assert_eq!((most.nvm, most.min_page), (true, 4096 << 15));
    }

    #[test]
    fn the_doorbells_follow_each_other_at_the_distance_the_controller_names() {
        let close = Capabilities::parse(0);
        let places = |of: &Capabilities| {
            [of.submission_doorbell(0), of.completion_doorbell(0), of.submission_doorbell(1), of.completion_doorbell(1)]
        };
        assert_eq!(places(&close), [0x1000, 0x1004, 0x1008, 0x100C]);
        let apart = Capabilities::parse(5 << 32);
        assert_eq!(places(&apart), [0x1000, 0x1080, 0x1100, 0x1180]);
        assert_eq!(close.submission_doorbell(u16::MAX), 0x1000 + 8 * 65_535);
    }

    #[test]
    fn values_of_the_registers() {
        // Bit 0 on, commands of 2^6 bytes, answers of 2^4, everything else
        // zero: blocks and no other set of commands, pages of 4096 bytes.
        assert_eq!(configuration::RUN, 0x0046_0001);
        assert_eq!(configuration::RUN & !configuration::ENABLE, 0x0046_0000);
        assert_eq!(configuration::RUN | configuration::SHUT_DOWN, 0x0046_4001);
        assert_eq!(status::SHUTDOWN & status::SHUTDOWN_DONE, status::SHUTDOWN_DONE);
        assert_eq!(admin_queue_sizes(16), 0x000F_000F);
        assert_eq!(admin_queue_sizes(4096), 0x0FFF_0FFF);
        let (class, subclass, prog_if) = PCI_CLASS;
        assert_eq!(crate::pci::class_name(class, subclass, prog_if), "NVMe controller");

        let version = Version(0x0001_0400);
        assert_eq!(version.to_string(), "1.4");
        assert_eq!(Version(0x0001_0201).to_string(), "1.2.1");
        assert!(version > Version::WITH_NAMESPACE_LIST);
        assert!(Version(0x0001_0000) < Version::WITH_NAMESPACE_LIST);
    }

    /// The words of a command as the controller finds them.
    fn words(command: Command, id: u16) -> [u32; 16] {
        let bytes = command.to_bytes(id);
        core::array::from_fn(|index| u32::from_le_bytes(bytes[index * 4..index * 4 + 4].try_into().unwrap()))
    }

    #[test]
    fn commands_have_the_layout_of_the_specification() {
        const AT: u64 = 0x1_2345_6000;
        let data = Prps {
            first: 0xA_BCDE_F004,
            second: 0x9_8765_4000,
        };
        let (low, high) = (AT as u32, (AT >> 32) as u32);

        // Word 0 has the operation and the number of the command, word 1 the
        // namespace, words 6 to 9 where the data is.
        let identify = |what| words(Command::identify(what, AT), 7);
        assert_eq!(identify(Identify::Namespace(3)), [0x0007_0006, 3, 0, 0, 0, 0, low, high, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(identify(Identify::Controller), [0x0007_0006, 0, 0, 0, 0, 0, low, high, 0, 0, 1, 0, 0, 0, 0, 0]);
        assert_eq!(
            identify(Identify::NamespacesAfter(9)),
            [0x0007_0006, 9, 0, 0, 0, 0, low, high, 0, 0, 2, 0, 0, 0, 0, 0]
        );
        assert_eq!(
            words(Command::set_queue_count(1), 0xFFFF),
            [0xFFFF_0009, 0, 0, 0, 0, 0, 0, 0, 0, 0, 7, 0, 0, 0, 0, 0]
        );
        assert_eq!(words(Command::set_queue_count(4), 0)[11], 0x0003_0003);
        assert_eq!(
            words(Command::create_completion_queue(1, 16, AT, None), 1),
            [0x0001_0005, 0, 0, 0, 0, 0, low, high, 0, 0, 0x000F_0001, 0x0000_0001, 0, 0, 0, 0]
        );
        assert_eq!(words(Command::create_completion_queue(1, 16, AT, Some(0)), 1)[11], 0x0000_0003);
        assert_eq!(words(Command::create_completion_queue(1, 16, AT, Some(5)), 1)[11], 0x0005_0003);
        assert_eq!(
            words(Command::create_submission_queue(2, 64, AT, 1), 1),
            [0x0001_0001, 0, 0, 0, 0, 0, low, high, 0, 0, 0x003F_0002, 0x0001_0001, 0, 0, 0, 0]
        );
        assert_eq!(
            words(Command::read(1, 0x12_3456_789A, 256, data), 2),
            [0x0002_0002, 1, 0, 0, 0, 0, 0xBCDE_F004, 0xA, 0x8765_4000, 0x9, 0x3456_789A, 0x12, 255, 0, 0, 0]
        );
        assert_eq!(
            words(Command::write(u32::MAX - 1, 8, 1, data), 2),
            [0x0002_0001, u32::MAX - 1, 0, 0, 0, 0, 0xBCDE_F004, 0xA, 0x8765_4000, 0x9, 8, 0, 0, 0, 0, 0]
        );
        assert_eq!(words(Command::read(1, 0, u16::MAX, data), 0)[12], 65_534);
        assert_eq!(words(Command::flush(1), 3), [0x0003_0000, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn counts_that_would_turn_into_the_largest_there_is_stop_the_driver() {
        fn stops<T>(f: fn() -> T) -> bool {
            std::panic::catch_unwind(f).is_err()
        }
        assert!(stops(|| Command::read(1, 0, 0, Prps::default())));
        assert!(stops(|| Command::write(1, 0, 0, Prps::default())));
        assert!(stops(|| Command::set_queue_count(0)));
        assert!(stops(|| Command::create_completion_queue(1, 0, 0, None)));
        assert!(stops(|| Command::create_submission_queue(1, 1, 0, 1)));
        assert!(stops(|| admin_queue_sizes(1)));
        assert!(stops(|| admin_queue_sizes(4097)));
        assert!(stops(|| Ring::new(1)));
    }

    /// The addresses a controller uses for `bytes` bytes of data, piece by
    /// piece, by the rules of the specification for these two entries.
    fn pieces(data: Prps, bytes: usize, list: &[u64], list_at: u64) -> Vec<(u64, usize)> {
        const PAGE: usize = PAGE_BYTES;
        let mut pieces = Vec::new();
        let first = (PAGE - data.first as usize % PAGE).min(bytes);
        pieces.push((data.first, first));
        let mut left = bytes - first;
        if left > PAGE {
            assert_eq!(data.second, list_at);
            for &entry in list {
                pieces.push((entry, left.min(PAGE)));
                left -= left.min(PAGE);
                if left == 0 {
                    break;
                }
            }
        } else if left > 0 {
            pieces.push((data.second, left));
            left = 0;
        } else {
            assert_eq!(data.second, 0, "an entry nobody looks at is zero");
        }
        assert_eq!(left, 0, "the list ends too early");
        assert!(pieces[1..].iter().all(|(address, _)| address.is_multiple_of(PAGE as u64)));
        pieces
    }

    #[test]
    fn a_controller_finds_the_data_of_every_length_at_every_place() {
        const LIST_AT: u64 = 0x7_0000_3000;
        const UNTOUCHED: u64 = 0xEEEE_EEEE_EEEE_EEEE;
        for page in [0x0010_0000, 0x3_FFFF_F000u64] {
            for offset in (0..PAGE_BYTES as u64).step_by(4) {
                for bytes in (512..=40 * 1024).step_by(512) {
                    let buffer = page + offset;
                    let mut list = [UNTOUCHED; 12];
                    let data = prps(buffer, bytes, &mut list, LIST_AT).unwrap();
                    // One piece follows the other: the buffer, and no more.
                    let mut next = buffer;
                    for (address, length) in pieces(data, bytes, &list, LIST_AT) {
                        assert_eq!(address, next, "{bytes} bytes at {buffer:#x}");
                        next += length as u64;
                    }
                    assert_eq!(next, buffer + bytes as u64);
                    // The list has the pages that are needed and no others.
                    let pages = (offset as usize + bytes).div_ceil(PAGE_BYTES);
                    let listed = if pages > 2 { pages - 1 } else { 0 };
                    assert!(list[listed..].iter().all(|&entry| entry == UNTOUCHED));
                }
            }
        }
    }

    #[test]
    fn a_list_has_an_end() {
        const MIB: usize = 1 << 20;
        let mut list = [0; 600];
        // The first page is not in the list: 513 pages in all.
        assert!(prps(0, 2 * MIB + PAGE_BYTES, &mut list, 0x1000).is_some());
        assert_eq!((list[0], list[511], list[512]), (0x1000, 2 * MIB as u64, 0));
        assert_eq!(prps(0, 2 * MIB + PAGE_BYTES + 512, &mut list, 0x1000), None);
        assert_eq!(prps(4, 2 * MIB + PAGE_BYTES, &mut list, 0x1000), None);
        // One that is too short for the data is not used half.
        assert!(prps(0, 4 * PAGE_BYTES, &mut [0; 3], 0x1000).is_some());
        assert_eq!(prps(0, 4 * PAGE_BYTES + 512, &mut [0; 3], 0x1000), None);
        assert_eq!(prps(0, 4 * PAGE_BYTES, &mut [], 0x1000), None);
        assert!(prps(0, 2 * PAGE_BYTES, &mut [], 0x1000).is_some());
        // Addresses no controller takes.
        assert_eq!(prps(0x2002, 512, &mut list, 0x1000), None);
        assert_eq!(prps(0x2000, 512, &mut list, 0x1008), None);
    }

    /// An entry of a completion queue.
    fn entry(result: u32, head: u16, id: u16, phase: bool, status: u16) -> [u8; ANSWER_BYTES] {
        let mut entry = [0; ANSWER_BYTES];
        entry[0..4].copy_from_slice(&result.to_le_bytes());
        entry[8..10].copy_from_slice(&head.to_le_bytes());
        // The queue the command came from, which the driver knows anyway.
        entry[10..12].copy_from_slice(&1u16.to_le_bytes());
        entry[12..14].copy_from_slice(&id.to_le_bytes());
        entry[14..16].copy_from_slice(&(status << 1 | phase as u16).to_le_bytes());
        entry
    }

    #[test]
    fn reads_answers() {
        let done = Answer {
            result: 0x003F_003F,
            submission_head: 4,
            id: 0xABCD,
            outcome: Ok(()),
        };
        assert_eq!(Answer::parse(&entry(0x003F_003F, 4, 0xABCD, true, 0)), done);
        assert_eq!(Answer::parse(&entry(0x003F_003F, 4, 0xABCD, false, 0)), done);

        // An error of the medium, once with the word that it stays that way.
        let failure = |status| Answer::parse(&entry(0, 0, 0, true, status)).outcome.unwrap_err();
        let unreadable = failure(0x0281);
        assert_eq!((unreadable.kind, unreadable.code, unreadable.again), (2, 0x81, true));
        assert_eq!(unreadable.to_string(), "the medium could not be read (error 2/0x81)");
        assert!(!failure(0x4281).again);
        assert_eq!(failure(0x4080).to_string(), "block beyond the end (error 0/0x80)");
        // The maker's own, and the bits that ask to look into a log.
        assert_eq!(failure(0x2000 | 0x07C3).to_string(), "error 7/0xc3");
        assert_eq!(Answer::parse(&entry(0, 0, 0, true, 0x2000)).outcome, Ok(()));
        // Whatever the status is, its numbers are in the text.
        for status in 1..0x800 {
            let text = failure(status).to_string();
            assert!(text.contains(&format!("error {}/{:#04x}", status >> 8, status & 0xFF)), "{text}");
        }
    }

    #[test]
    fn an_answer_is_told_from_those_of_the_round_before() {
        for entries in [2, 3, 5, 16] {
            let mut memory = vec![[0u8; ANSWER_BYTES]; entries as usize];
            let (mut commands, mut answers) = (Ring::new(entries), Ring::new(entries));
            let last_word = |entry: &[u8; ANSWER_BYTES]| {
                u32::from_le_bytes(entry[Answer::LAST_WORD..].try_into().unwrap())
            };
            // The controller, which counts for itself.
            let (mut place, mut round) = (0, 0);
            for id in 0..5 * entries {
                assert_eq!(commands.next(), id as usize % entries as usize);
                let tail = commands.advance();
                assert_eq!(tail, (id as u32 + 1) % entries as u32);
                assert!(!answers.is_new(last_word(&memory[answers.next()])), "{entries} entries, command {id}");

                memory[place] = entry(0, tail as u16, id, round % 2 == 0, 0);
                place += 1;
                if place == entries as usize {
                    (place, round) = (0, round + 1);
                }
                let found = &memory[answers.next()];
                assert!(answers.is_new(last_word(found)), "{entries} entries, command {id}");
                assert_eq!(Answer::parse(found).id, id);
                assert_eq!(answers.advance(), tail);
            }
        }
    }

    #[test]
    fn reads_what_a_controller_says_about_itself() {
        let info = parse_controller(&qemu_controller());
        assert_eq!(info.model.as_str(), "QEMU NVMe Ctrl");
        assert_eq!(info.serial.as_str(), "duffos0");
        assert_eq!(info.firmware.as_str(), "8.2.2");
        assert_eq!(info.max_bytes, Some(512 * 1024));
        assert!(info.write_cache);
        assert_eq!(info.namespaces, 256);
        assert_eq!(info.shutdown_ms, 5_000);

        let with = |at: usize, bytes: &[u8]| {
            let mut page = qemu_controller();
            page[at..at + bytes.len()].copy_from_slice(bytes);
            parse_controller(&page)
        };
        // Two pages; no limit; and limits no number of 32 bits can hold,
        // which are none either.
        assert_eq!(with(77, &[1]).max_bytes, Some(8192));
        assert_eq!(with(77, &[19]).max_bytes, Some(1 << 31));
        for power in [0, 20, 31, 32, 64, 255] {
            assert_eq!(with(77, &[power]).max_bytes, None, "{power}");
        }
        assert!(!with(525, &[0]).write_cache);
        assert!(!with(525, &[6]).write_cache);
        for (microseconds, ms) in [(1, 5_000), (8_000_000, 8_000), (8_000_001, 8_001), (u32::MAX, 60_000)] {
            assert_eq!(with(88, &microseconds.to_le_bytes()).shutdown_ms, ms);
        }
    }

    #[test]
    fn reads_the_list_of_namespaces() {
        let list = |page| namespaces(&page).collect::<Vec<_>>();
        assert_eq!(list(page(&[])), []);
        assert_eq!(list(page(&[(0, &[1])])), [1]);
        assert_eq!(list(page(&[(0, &[1, 0, 0, 0, 3, 0, 0, 0, 0, 0, 1, 0])])), [1, 3, 0x1_0000]);
        // What stands behind the end belongs to nothing.
        assert_eq!(list(page(&[(0, &[1]), (8, &[2])])), [1]);
        // A controller that repeats itself, or goes back.
        assert_eq!(list([1; IDENTIFY_BYTES]), [0x0101_0101]);
        assert_eq!(list(page(&[(0, &[2, 0, 0, 0, 5, 0, 0, 0, 5, 0, 0, 0, 6])])), [2, 5]);
        assert_eq!(list(page(&[(0, &[2, 0, 0, 0, 5, 0, 0, 0, 4, 0, 0, 0, 6])])), [2, 5]);
        // A full page.
        let mut full = [0; IDENTIFY_BYTES];
        for (entry, number) in full.as_chunks_mut().0.iter_mut().zip(1u32..) {
            *entry = number.to_le_bytes();
        }
        assert_eq!(list(full).len(), 1024);
        const { assert!(MOST_NAMESPACES <= IDENTIFY_BYTES / 4) };
    }

    #[test]
    fn reads_the_size_of_a_namespace() {
        let namespace = |blocks: u64, format: u8, protection: u8| {
            let (blocks, rest) = (blocks.to_le_bytes(), [format, 3, 31, protection]);
            let mut pieces = vec![(0, &blocks[..]), (26, &rest[..])];
            pieces.extend(QEMU_NAMESPACE);
            parse_namespace(&page(&pieces))
        };
        // The namespaces of QEMU with blocks of 512 and of 4096 bytes, with
        // `ms=8`, and with `ms=8,pi=1`.
        let size = |blocks, block_bytes| Ok(NamespaceInfo { blocks, block_bytes });
        assert_eq!(namespace(262_144, 0, 0), size(262_144, 512));
        assert_eq!(namespace(135_680, 4, 0), size(135_680, 4096));
        assert_eq!(namespace(32_263, 1, 0), Err(NamespaceError::Metadata));
        assert_eq!(namespace(32_263, 1, 1), Err(NamespaceError::Protection));
        assert_eq!(namespace(1 << 40, 0, 0), size(1 << 40, 512));
        // No disk has that many, but whoever counts the bytes needs a number.
        assert_eq!(namespace(u64::MAX, 4, 0), size((1 << 52) - 1, 4096));
        // A number nobody uses is answered with zeros.
        assert_eq!(parse_namespace(&page(&[])), Err(NamespaceError::Empty));
        // Metadata lies behind each block or in a buffer of its own (bit 4):
        // neither is moved here. Without any, the bit says nothing.
        assert_eq!(namespace(1000, 1 | 1 << 4, 0), Err(NamespaceError::Metadata));
        assert_eq!(namespace(1000, 1 << 4, 0), size(1000, 512));
        assert_eq!(NamespaceError::Metadata.to_string(), "blocks with metadata");
    }

    #[test]
    fn blocks_of_other_sizes_are_refused_and_named() {
        let with_format = |power: u8| parse_namespace(&page(&[(0, &[1]), (130, &[power])]));
        for power in 9..=12 {
            assert_eq!(with_format(power).unwrap().block_bytes, 1 << power);
        }
        for power in [0, 1, 8, 13, 31] {
            assert_eq!(with_format(power), Err(NamespaceError::SectorSize(1 << power)));
        }
        for power in [32, 33, 255] {
            assert_eq!(with_format(power), Err(NamespaceError::SectorSize(u32::MAX)));
        }
        assert_eq!(with_format(13).unwrap_err().to_string(), "blocks of 8192 bytes");
    }

    #[test]
    fn a_namespace_can_have_one_of_64_formats() {
        // Format 0 has blocks of 512 bytes and format 37 of 4096; what says
        // so is spread over bits 0 to 3 and 5 to 6.
        let number = 37;
        let chosen = |formats: u8| {
            let number = number & 0xF | (number & 0x30) << 1;
            page(&[(0, &[1]), (25, &[formats - 1, number]), (130, &[9]), (150, &[10]), (278, &[12])])
        };
        assert_eq!(parse_namespace(&chosen(64)).unwrap().block_bytes, 4096);
        // With no more than 16 of them the upper bits have no meaning.
        assert_eq!(parse_namespace(&chosen(16)).unwrap().block_bytes, 1024);
    }

    #[test]
    fn nonsense_does_no_harm() {
        let mut state = 0x2545_F491_4F6C_DD1D;
        for round in 0..5_000 {
            // Noise throughout, or a real page with a few wrong bytes.
            let mut page = if round % 2 == 0 { qemu_controller() } else { [0; IDENTIFY_BYTES] };
            let changes = if round % 4 < 2 { 16 } else { IDENTIFY_BYTES };
            for _ in 0..changes {
                let number = noise(&mut state);
                page[number as usize % IDENTIFY_BYTES] = (number >> 32) as u8;
            }
            let info = parse_controller(&page);
            assert!(info.max_bytes.is_none_or(|bytes| bytes >= 8192 && bytes.is_power_of_two()));
            assert!(SHUTDOWN_MS.contains(&info.shutdown_ms));
            assert!(info.model.as_str().bytes().all(|byte| byte == b' ' || byte.is_ascii_graphic()));
            if let Ok(size) = parse_namespace(&page) {
                assert!(size.blocks > 0 && [512, 1024, 2048, 4096].contains(&size.block_bytes));
                assert!(size.blocks.checked_mul(size.block_bytes as u64).is_some());
            }
            assert!(namespaces(&page).count() <= 1024);
            let capabilities = Capabilities::parse(noise(&mut state));
            assert!(capabilities.ready_timeout_ms >= 500 && capabilities.min_page >= 4096);
            // What the driver makes its queues with.
            Ring::new(capabilities.entries.min(16) as u16);
            let entry = [noise(&mut state).to_le_bytes(), noise(&mut state).to_le_bytes()].concat();
            if let Err(error) = Answer::parse(&entry.try_into().unwrap()).outcome {
                assert!(error.to_string().contains("error "));
            }
        }
    }
}
