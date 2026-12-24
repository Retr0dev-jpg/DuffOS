//! Some parts of a file, one behind the other as if there was nothing between
//! them.
//!
//! The crates from outside get to see what the picture itself is made of, and
//! nothing else that is in the file: there it could only do harm.

use alloc::vec::Vec;

use zune_core::bytestream::{ZByteIoError, ZByteReaderTrait, ZSeekFrom};

use crate::watch::Watch;

/// The most that is handed out in one go. Of a PNG as much as this can become four
/// megabytes of pixels, and in between the one who waits is asked whether to go on.
const PIECE: usize = 4096;

pub struct Chain<'a, 'w> {
    parts: &'a [&'a [u8]],
    watch: &'a Watch<'w>,
    /// How many bytes they have together.
    length: u64,
    place: Place,
}

/// How far a chain has been read. A decoder may go past the end.
#[derive(Clone, Copy, Default)]
struct Place {
    at: u64,
    /// The part that is in, or one in front of it, and where that one begins. So
    /// nobody has to go through all of them for every byte.
    part: usize,
    from: u64,
}

impl<'a, 'w> Chain<'a, 'w> {
    pub fn new(parts: &'a [&'a [u8]], watch: &'a Watch<'w>) -> Self {
        Self { parts, watch, length: parts.iter().map(|part| part.len() as u64).sum(), place: Place::default() }
    }

    /// What comes next without a gap; nothing at the end.
    fn rest(&mut self) -> &'a [u8] {
        while let Some(part) = self.parts.get(self.place.part) {
            let within = usize::try_from(self.place.at - self.place.from).unwrap_or(usize::MAX);
            match part.get(within..) {
                Some(rest) if !rest.is_empty() => return rest,
                _ => {
                    self.place.from += part.len() as u64;
                    self.place.part += 1;
                }
            }
        }
        &[]
    }

    /// Fills the buffer, as far as there is something. Returns how much there was.
    fn fill(&mut self, buffer: &mut [u8]) -> usize {
        let mut done = 0;
        while done < buffer.len() {
            let rest = self.rest();
            let count = rest.len().min(buffer.len() - done);
            if count == 0 {
                break;
            }
            buffer[done..done + count].copy_from_slice(&rest[..count]);
            self.place.at += count as u64;
            done += count;
        }
        done
    }
}

impl ZByteReaderTrait for Chain<'_, '_> {
    fn read_byte_no_error(&mut self) -> u8 {
        let byte = self.rest().first().copied().unwrap_or_default();
        self.place.at = self.place.at.saturating_add(1);
        byte
    }

    fn read_exact_bytes(&mut self, buffer: &mut [u8]) -> Result<(), ZByteIoError> {
        let from = self.place;
        let count = self.fill(buffer);
        if count < buffer.len() {
            self.place = from;
            return Err(ZByteIoError::NotEnoughBytes(count, buffer.len()));
        }
        Ok(())
    }

    /// Reads a part of what is asked for, as every reader may. The decoder for PNG
    /// comes here for all that is packed.
    fn read_bytes(&mut self, buffer: &mut [u8]) -> Result<usize, ZByteIoError> {
        if !self.watch.goes_on() {
            return Err(ZByteIoError::Generic("nobody waits for it any more"));
        }
        let length = buffer.len().min(PIECE);
        Ok(self.fill(&mut buffer[..length]))
    }

    fn peek_bytes(&mut self, buffer: &mut [u8]) -> Result<usize, ZByteIoError> {
        let from = self.place;
        let count = self.fill(buffer);
        self.place = from;
        Ok(count)
    }

    fn peek_exact_bytes(&mut self, buffer: &mut [u8]) -> Result<(), ZByteIoError> {
        let from = self.place;
        let result = self.read_exact_bytes(buffer);
        self.place = from;
        result
    }

    fn z_seek(&mut self, to: ZSeekFrom) -> Result<u64, ZByteIoError> {
        let at = match to {
            ZSeekFrom::Start(at) => Some(at),
            ZSeekFrom::Current(by) => self.place.at.checked_add_signed(by),
            ZSeekFrom::End(by) => self.length.checked_add_signed(by),
        }
        .ok_or(ZByteIoError::SeekError("in front of the beginning"))?;
        // Whoever goes back to another part looks for it from the first one on.
        self.place = if at < self.place.from { Place { at, ..Place::default() } } else { Place { at, ..self.place } };
        Ok(at)
    }

    fn is_eof(&mut self) -> Result<bool, ZByteIoError> {
        Ok(self.place.at >= self.length)
    }

    fn z_position(&mut self) -> Result<u64, ZByteIoError> {
        Ok(self.place.at)
    }

    fn read_remaining(&mut self, sink: &mut Vec<u8>) -> Result<usize, ZByteIoError> {
        let before = sink.len();
        loop {
            let rest = self.rest();
            if rest.is_empty() {
                break;
            }
            sink.extend_from_slice(rest);
            self.place.at += rest.len() as u64;
        }
        Ok(sink.len() - before)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parts_are_read_as_one() {
        let mut always = || true;
        let watch = Watch::new(&mut always);
        let mut chain = Chain::new(&[b"ab", b"", b"cdef"], &watch);
        let mut buffer = [0; 3];
        assert_eq!(chain.peek_bytes(&mut buffer).unwrap(), 3);
        assert_eq!(&buffer, b"abc");
        chain.read_exact_bytes(&mut buffer).unwrap();
        assert_eq!(&buffer, b"abc");
        assert_eq!(chain.read_byte_no_error(), b'd');
        assert!(chain.read_exact_bytes(&mut buffer).is_err());
        assert_eq!(chain.z_position().unwrap(), 4);
        assert_eq!(chain.read_bytes(&mut buffer).unwrap(), 2);
        assert_eq!(&buffer[..2], b"ef");
        assert!(chain.is_eof().unwrap());

        // Past the end there are zeros, and nothing goes wrong.
        assert_eq!(chain.read_byte_no_error(), 0);
        assert_eq!(chain.z_seek(ZSeekFrom::Current(i64::MAX)).unwrap(), 7 + i64::MAX as u64);
        assert_eq!(chain.read_bytes(&mut buffer).unwrap(), 0);
        assert!(chain.z_seek(ZSeekFrom::End(-7)).is_err());
        assert_eq!(chain.z_seek(ZSeekFrom::End(-5)).unwrap(), 1);
        let mut rest = Vec::new();
        assert_eq!(chain.read_remaining(&mut rest).unwrap(), 5);
        assert_eq!(rest, b"bcdef");
        assert_eq!(chain.z_seek(ZSeekFrom::Start(2)).unwrap(), 2);
        assert_eq!(chain.read_byte_no_error(), b'c');
    }

    #[test]
    fn the_one_who_waits_is_asked_at_every_piece() {
        let mut asked = 0;
        let mut twice = || {
            asked += 1;
            asked <= 2
        };
        let watch = Watch::new(&mut twice);
        let bytes = [7; 3 * PIECE];
        let parts = [&bytes[..PIECE + 1], &bytes[PIECE + 1..]];
        let mut chain = Chain::new(&parts, &watch);
        let mut buffer = [0; 3 * PIECE];
        assert_eq!(chain.read_bytes(&mut buffer).unwrap(), PIECE);
        assert_eq!(chain.read_bytes(&mut buffer[PIECE..]).unwrap(), PIECE);
        assert_eq!(buffer[..2 * PIECE], bytes[..2 * PIECE]);
        assert!(chain.read_bytes(&mut buffer).is_err());
        // Nobody is asked again who has said no.
        assert!(chain.read_bytes(&mut buffer).is_err());
        assert_eq!(asked, 3);
    }
}
