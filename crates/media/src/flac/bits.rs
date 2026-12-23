//! Bits, beginning with the highest one of each byte.

use super::Fault;

pub struct Bits<'a> {
    bytes: &'a [u8],
    /// Where the bytes begin that were not taken yet.
    at: usize,
    /// Bits that were taken and not read, at the upper end, zeros behind them, and how
    /// many they are.
    held: u64,
    count: u32,
}

impl<'a> Bits<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0, held: 0, count: 0 }
    }

    /// Takes as many bytes as there is room for: afterwards there are at least 57 bits,
    /// or all that are left.
    fn fill(&mut self) {
        if let Some(eight) = self.bytes.get(self.at..).and_then(|rest| rest.first_chunk::<8>()) {
            let some = (64 - self.count) / 8;
            if some > 0 {
                let kept = u64::from_be_bytes(*eight) >> (64 - 8 * some) << (64 - 8 * some);
                self.held |= kept >> self.count;
                self.at += some as usize;
                self.count += 8 * some;
            }
            return;
        }
        while self.count <= 56 && self.at < self.bytes.len() {
            self.held |= u64::from(self.bytes[self.at]) << (56 - self.count);
            self.at += 1;
            self.count += 8;
        }
    }

    /// The next bits as a number, 57 at most.
    pub fn read(&mut self, bits: u32) -> Result<u64, Fault> {
        if bits == 0 {
            return Ok(0);
        }
        if self.count < bits {
            self.fill();
            if self.count < bits {
                return Err(Fault::Ends);
            }
        }
        let number = self.held >> (64 - bits);
        self.held <<= bits;
        self.count -= bits;
        Ok(number)
    }

    /// The same, for a number whose highest bit stands for less than nothing.
    pub fn read_signed(&mut self, bits: u32) -> Result<i64, Fault> {
        let number = self.read(bits)?;
        Ok(if bits == 0 { 0 } else { (number << (64 - bits)) as i64 >> (64 - bits) })
    }

    /// How many zeros there are in front of the next one that is set, which is read as
    /// well.
    pub fn read_zeros(&mut self) -> Result<u64, Fault> {
        let mut zeros = 0;
        loop {
            let here = self.held.leading_zeros();
            if here < self.count {
                self.held = self.held << here << 1;
                self.count -= here + 1;
                return Ok(zeros + u64::from(here));
            }
            zeros += u64::from(self.count);
            self.held = 0;
            self.count = 0;
            self.fill();
            if self.count == 0 {
                return Err(Fault::Ends);
            }
        }
    }

    /// How many bytes were read, the last one as a whole.
    pub fn bytes_read(&self) -> usize {
        self.at - (self.count / 8) as usize
    }

    /// Leaves out what is left of the last byte. It has to be zeros.
    pub fn end_byte(&mut self) -> Result<(), Fault> {
        if self.read(self.count % 8)? == 0 { Ok(()) } else { Err(Fault::Damaged) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bits of a text of zeros and ones.
    fn bytes(text: &str) -> Vec<u8> {
        let bits: Vec<u8> = text.bytes().filter(|byte| *byte != b' ').map(|byte| byte - b'0').collect();
        bits.chunks(8).map(|bits| bits.iter().enumerate().fold(0, |byte, (index, bit)| byte | bit << (7 - index))).collect()
    }

    #[test]
    fn numbers_and_runs() {
        let bytes = bytes("101 0000 11110000 1 0001 0000000000 0000000000 0000000000 0000000000 0000000000 0000000000 00001 100");
        let mut bits = Bits::new(&bytes);
        assert_eq!(bits.read(3).ok(), Some(5));
        assert_eq!(bits.read(0).ok(), Some(0));
        assert_eq!(bits.read(4).ok(), Some(0));
        assert_eq!(bits.read_signed(8).ok(), Some(-16));
        assert_eq!(bits.read_zeros().ok(), Some(0));
        assert_eq!(bits.read_zeros().ok(), Some(3));
        assert_eq!(bits.read_zeros().ok(), Some(64));
        assert_eq!(bits.bytes_read(), 11);
        assert!(matches!(bits.end_byte(), Err(Fault::Damaged)));
        assert!(matches!(bits.read(1), Err(Fault::Ends)));
        assert!(matches!(bits.read_zeros(), Err(Fault::Ends)));
    }

    #[test]
    fn numbers_of_every_length_at_every_place() {
        let bytes: Vec<u8> = (0..200u32).map(|index| ((index * index * 31 + index * 7) >> 3) as u8).collect();
        let bit = |at: usize| u64::from(bytes[at / 8] >> (7 - at % 8) & 1);
        for first in 0..64 {
            for length in 1..=57 {
                let mut bits = Bits::new(&bytes);
                bits.read(first.min(57)).ok().unwrap();
                bits.read(first.saturating_sub(57)).ok().unwrap();
                let mut at = first as usize;
                while at + length as usize <= 8 * bytes.len() {
                    let expected = (0..length as usize).fold(0, |number, index| number << 1 | bit(at + index));
                    assert_eq!(bits.read(length).ok(), Some(expected), "{first}, {length}, {at}");
                    at += length as usize;
                    assert_eq!(bits.bytes_read(), at.div_ceil(8));
                }
                assert!(matches!(bits.read(length), Err(Fault::Ends)));
            }
        }
    }
}
