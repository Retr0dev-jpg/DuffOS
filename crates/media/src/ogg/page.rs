//! Ogg: pages of up to 65,307 bytes, each with a checksum, on which the packets of one
//! stream or of several stand one behind the other. A packet may go on on the next page.

use crate::MediaError;
use crate::input::{Input, WINDOW};
use crate::tags::Pull;

/// How far a page is looked for in one go, and how often something may look like one.
const SEARCH_BYTES: u64 = 1024 * 1024;
const TRIES: usize = 16;

pub const SIGN: &[u8; 4] = b"OggS";
const HEAD_BYTES: usize = 27;

/// The head of a page.
#[derive(Clone)]
pub struct Page {
    /// Where it begins in the file.
    pub at: u64,
    flags: u8,
    /// The place in the sound at the end of the last packet that ends here, if one does.
    pub place: Option<i64>,
    /// Which stream it belongs to, and which page of it this is.
    pub stream: u32,
    pub number: u32,
    /// The bytes of a packet are written as pieces of 255 bytes and a last one that is
    /// shorter. These are their lengths.
    pieces: [u8; 255],
    count: usize,
}

impl Page {
    /// Reads the page at `at`, if there is one that is whole and right.
    pub fn read(input: &mut Input, at: u64) -> Result<Option<Self>, MediaError> {
        let Some(&head) = input.look(at, HEAD_BYTES)?.first_chunk::<HEAD_BYTES>() else {
            return Ok(None);
        };
        if !head.starts_with(SIGN) || head[4] != 0 {
            return Ok(None);
        }
        let [_, _, _, _, _, flags, middle @ .., count] = head;
        let count = usize::from(count);
        let Some((place, rest)) = middle.split_first_chunk::<8>() else {
            return Ok(None);
        };
        let numbers = rest.as_chunks::<4>().0;
        let place = i64::from_le_bytes(*place);
        let mut page = Self {
            at,
            flags,
            // All bits set mean that no packet ends here. Nobody has listened for as long as
            // the largest numbers would be.
            place: (0..1 << 62).contains(&place).then_some(place),
            stream: u32::from_le_bytes(numbers[0]),
            number: u32::from_le_bytes(numbers[1]),
            pieces: [0; 255],
            count,
        };
        let pieces = input.look(at + HEAD_BYTES as u64, count)?;
        if pieces.len() < count {
            return Ok(None);
        }
        page.pieces[..count].copy_from_slice(pieces);

        let length = (page.end() - at) as usize;
        let whole = input.look(at, length)?;
        if whole.len() < length {
            return Ok(None);
        }
        // The checksum is made while its own place is empty.
        let sum = checksum(checksum(checksum(0, &whole[..22]), &[0; 4]), &whole[26..]);
        Ok((sum == u32::from_le_bytes(numbers[2])).then_some(page))
    }

    /// Whether it begins with the rest of a packet.
    pub fn is_continued(&self) -> bool {
        self.flags & 1 != 0
    }

    /// Whether a stream begins with it.
    pub fn is_first(&self) -> bool {
        self.flags & 2 != 0
    }

    /// Whether its stream ends with it.
    pub fn is_last(&self) -> bool {
        self.flags & 4 != 0
    }

    pub fn end(&self) -> u64 {
        let body: u64 = self.pieces[..self.count].iter().map(|&piece| u64::from(piece)).sum();
        self.at + (HEAD_BYTES + self.count) as u64 + body
    }
}

/// The checksum of Ogg, which goes on from `sum`.
fn checksum(sum: u32, bytes: &[u8]) -> u32 {
    static TABLE: [u32; 256] = {
        let mut table = [0; 256];
        let mut byte = 0;
        while byte < 256 {
            let mut sum = (byte as u32) << 24;
            let mut bit = 0;
            while bit < 8 {
                sum = if sum >> 31 != 0 { sum << 1 ^ 0x04C1_1DB7 } else { sum << 1 };
                bit += 1;
            }
            table[byte] = sum;
            byte += 1;
        }
        table
    };
    bytes.iter().fold(sum, |sum, &byte| sum << 8 ^ TABLE[usize::from((sum >> 24) as u8 ^ byte)])
}

/// Why a page was not found.
pub enum Miss {
    /// Not yet: this is where looking for it goes on.
    Later(u64),
    /// There is none any more.
    End,
}

/// Finds the page of a stream that is at `at` or behind it. Pages of other streams are
/// passed over, but where another one begins, those before it have ended.
pub fn find(input: &mut Input, stream: u32, at: u64) -> Result<Result<Page, Miss>, MediaError> {
    let end = at.saturating_add(SEARCH_BYTES);
    let mut at = at;
    let mut tries = 0;
    while at < end && tries < TRIES {
        match Page::read(input, at)? {
            Some(page) if page.is_first() => return Ok(Err(Miss::End)),
            Some(page) if page.stream == stream => return Ok(Ok(page)),
            Some(page) => {
                at = page.end();
                continue;
            }
            None => tries += 1,
        }
        let mut from = at + 1;
        at = loop {
            let bytes = input.look(from, WINDOW)?;
            if let Some(place) = bytes.windows(SIGN.len()).position(|four| four == SIGN) {
                break from + place as u64;
            }
            if bytes.len() < WINDOW {
                return Ok(Err(Miss::End));
            }
            from += (WINDOW + 1 - SIGN.len()) as u64;
            if from >= end {
                return Ok(Err(Miss::Later(from)));
            }
        };
    }
    Ok(Err(Miss::Later(at)))
}

/// What a page has of a packet.
pub struct Part {
    pub at: u64,
    pub bytes: usize,
    /// Whether the packet ends with it.
    pub is_end: bool,
}

/// What a page has of packets, one after the other.
#[derive(Clone)]
pub struct Parts {
    pub page: Page,
    /// The next piece, and where it begins.
    piece: usize,
    at: u64,
}

impl Parts {
    pub fn new(page: Page) -> Self {
        Self { piece: 0, at: page.at + (HEAD_BYTES + page.count) as u64, page }
    }

    /// The next one, which stays the next one.
    pub fn peek(&self) -> Option<Part> {
        self.clone().next()
    }
}

impl Iterator for Parts {
    type Item = Part;

    fn next(&mut self) -> Option<Part> {
        let pieces = self.page.pieces[..self.page.count].get(self.piece..).filter(|pieces| !pieces.is_empty())?;
        let long = pieces.iter().take_while(|&&piece| piece == 255).count();
        let last = pieces.get(long);
        let part = Part { at: self.at, bytes: 255 * long + last.map_or(0, |&piece| usize::from(piece)), is_end: last.is_some() };
        self.piece += long + 1;
        self.at += part.bytes as u64;
        Some(part)
    }
}

/// A packet that is read piece by piece, over as many pages as it has.
pub struct Packet<'a> {
    input: &'a mut Input,
    pub parts: Parts,
    /// The part that is read, as far as it was not yet.
    part: Option<Part>,
    is_begun: bool,
    is_over: bool,
}

impl<'a> Packet<'a> {
    /// The one that begins with the page.
    pub fn new(input: &'a mut Input, page: Page) -> Self {
        Self { input, parts: Parts::new(page), part: None, is_begun: false, is_over: false }
    }

    /// Goes on with the packet behind this one.
    pub fn next(&mut self) -> Result<(), MediaError> {
        self.skip(u64::MAX)?;
        (self.is_begun, self.is_over) = (false, false);
        Ok(())
    }
}

impl Pull for Packet<'_> {
    fn pull(&mut self, buffer: &mut [u8]) -> Result<usize, MediaError> {
        loop {
            match &mut self.part {
                Some(part) if part.bytes > 0 => {
                    let bytes = self.input.look(part.at, part.bytes.min(buffer.len()))?;
                    buffer[..bytes.len()].copy_from_slice(bytes);
                    part.at += bytes.len() as u64;
                    part.bytes -= bytes.len();
                    return Ok(bytes.len());
                }
                Some(part) if part.is_end => {
                    self.is_over = true;
                    self.part = None;
                }
                _ => {}
            }
            if self.is_over {
                return Ok(0);
            }
            self.part = self.parts.next();
            if self.part.is_some() {
                self.is_begun = true;
            } else {
                let page = &self.parts.page;
                match find(self.input, page.stream, page.end())? {
                    Ok(next) if next.is_continued() == self.is_begun && next.number == page.number.wrapping_add(1) => self.parts = Parts::new(next),
                    // The rest is not there.
                    _ => self.is_over = true,
                }
            }
        }
    }
}
