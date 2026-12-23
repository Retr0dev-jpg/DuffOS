//! Bits, beginning with the lowest one of each byte. A packet may end anywhere: whoever
//! writes them leaves out what would only be zeros.

pub struct Bits<'a> {
    bytes: &'a [u8],
    /// The bit that is read next, counted from the first one of the packet.
    at: usize,
}

impl<'a> Bits<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    /// The next 32 bits, and zeros where the packet has ended. They are not taken away.
    pub fn peek(&self) -> u32 {
        let from = self.at / 8;
        let eight = match self.bytes.get(from..).and_then(|rest| rest.first_chunk::<8>()) {
            Some(eight) => u64::from_le_bytes(*eight),
            None => self.bytes.iter().skip(from).rev().fold(0, |number, &byte| number << 8 | u64::from(byte)),
        };
        (eight >> (self.at % 8)) as u32
    }

    /// Takes bits away, if there are as many.
    pub fn skip(&mut self, bits: u32) -> Option<()> {
        let at = self.at + bits as usize;
        (at <= 8 * self.bytes.len()).then(|| self.at = at)
    }

    /// The next bits as a number, 32 at most. `None` if the packet does not have them.
    pub fn read(&mut self, bits: u32) -> Option<u32> {
        let number = self.peek();
        self.skip(bits)?;
        Some(if bits == 32 { number } else { number & ((1 << bits) - 1) })
    }

    pub fn read_flag(&mut self) -> Option<bool> {
        Some(self.read(1)? != 0)
    }
}

/// How many bits a number needs.
pub fn width(number: u32) -> u32 {
    u32::BITS - number.leading_zeros()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_at_every_place() {
        let bytes: Vec<u8> = (0..40u32).map(|index| (index * index * 31 + index * 7) as u8).collect();
        let bit = |at: usize| u32::from(bytes[at / 8] >> (at % 8) & 1);
        for first in 0..33 {
            for length in 0..=32 {
                let mut bits = Bits::new(&bytes);
                bits.read(first).unwrap();
                let mut at = first as usize;
                while at + length as usize <= 8 * bytes.len() && at < 300 {
                    let expected = (0..length as usize).rev().fold(0, |number, index| number << 1 | bit(at + index));
                    assert_eq!(bits.read(length), Some(expected));
                    at += length.max(1) as usize;
                    if length == 0 {
                        bits.skip(1).unwrap();
                    }
                }
                if at + length as usize > 8 * bytes.len() {
                    assert_eq!(bits.read(length), None);
                    // What was not there was not taken either.
                    assert_eq!(bits.read(1).is_some(), at < 8 * bytes.len());
                }
            }
        }
    }

    #[test]
    fn widths() {
        assert_eq!([0, 1, 2, 3, 4, 7, 8, u32::MAX].map(width), [0, 1, 2, 2, 3, 3, 4, 32]);
    }
}
