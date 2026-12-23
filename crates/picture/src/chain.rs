//! Some parts of a file, one behind the other as if there was nothing between
//! them.
//!
//! The crates from outside get to see what the picture itself is made of, and
//! nothing else that is in the file: there it could only do harm.

use alloc::vec::Vec;

use zune_core::bytestream::{ZByteIoError, ZByteReaderTrait, ZSeekFrom};

/// The most parts there are: a head put together here, the data of the picture
/// as it stands in the file, and an end.
const PARTS: usize = 3;

pub struct Chain<'a> {
    parts: [&'a [u8]; PARTS],
    /// How far it has been read. A decoder may go past the end.
    at: u64,
}

impl<'a> Chain<'a> {
    pub fn new(parts: [&'a [u8]; PARTS]) -> Self {
        Self { parts, at: 0 }
    }

    fn len(&self) -> u64 {
        self.parts.iter().map(|part| part.len() as u64).sum()
    }

    /// What comes next without a gap; nothing at the end.
    fn rest(&self) -> &'a [u8] {
        let mut at = self.at;
        for part in self.parts {
            match usize::try_from(at).ok().and_then(|at| part.get(at..)) {
                Some(rest) if !rest.is_empty() => return rest,
                _ => at = at.saturating_sub(part.len() as u64),
            }
        }
        &[]
    }
}

impl ZByteReaderTrait for Chain<'_> {
    fn read_byte_no_error(&mut self) -> u8 {
        let byte = self.rest().first().copied().unwrap_or_default();
        self.at = self.at.saturating_add(1);
        byte
    }

    fn read_exact_bytes(&mut self, buffer: &mut [u8]) -> Result<(), ZByteIoError> {
        let from = self.at;
        let count = self.read_bytes(buffer)?;
        if count < buffer.len() {
            self.at = from;
            return Err(ZByteIoError::NotEnoughBytes(count, buffer.len()));
        }
        Ok(())
    }

    fn read_bytes(&mut self, buffer: &mut [u8]) -> Result<usize, ZByteIoError> {
        let mut done = 0;
        while done < buffer.len() {
            let rest = self.rest();
            let count = rest.len().min(buffer.len() - done);
            if count == 0 {
                break;
            }
            buffer[done..done + count].copy_from_slice(&rest[..count]);
            self.at += count as u64;
            done += count;
        }
        Ok(done)
    }

    fn peek_bytes(&mut self, buffer: &mut [u8]) -> Result<usize, ZByteIoError> {
        let from = self.at;
        let count = self.read_bytes(buffer);
        self.at = from;
        count
    }

    fn peek_exact_bytes(&mut self, buffer: &mut [u8]) -> Result<(), ZByteIoError> {
        let from = self.at;
        let result = self.read_exact_bytes(buffer);
        self.at = from;
        result
    }

    fn z_seek(&mut self, to: ZSeekFrom) -> Result<u64, ZByteIoError> {
        self.at = match to {
            ZSeekFrom::Start(at) => Some(at),
            ZSeekFrom::Current(by) => self.at.checked_add_signed(by),
            ZSeekFrom::End(by) => self.len().checked_add_signed(by),
        }
        .ok_or(ZByteIoError::SeekError("in front of the beginning"))?;
        Ok(self.at)
    }

    fn is_eof(&mut self) -> Result<bool, ZByteIoError> {
        Ok(self.at >= self.len())
    }

    fn z_position(&mut self) -> Result<u64, ZByteIoError> {
        Ok(self.at)
    }

    fn read_remaining(&mut self, sink: &mut Vec<u8>) -> Result<usize, ZByteIoError> {
        let before = sink.len();
        while !self.rest().is_empty() {
            let rest = self.rest();
            sink.extend_from_slice(rest);
            self.at += rest.len() as u64;
        }
        Ok(sink.len() - before)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parts_are_read_as_one() {
        let mut chain = Chain::new([b"ab", b"", b"cdef"]);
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
}
