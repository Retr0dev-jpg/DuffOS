//! CRC-32 (IEEE 802.3, with the bits reflected): the checksum of partition
//! tables, and of whatever else on a disk has to be known to be whole.
//!
//! It is worked out eight bytes at a time, from tables that are made when
//! the crate is compiled. A partition table would not need that; a file
//! system that sums up every block it reads does.

/// The polynomial of the checksum, its bits reflected.
const POLYNOMIAL: u32 = 0xEDB8_8320;

/// `TABLES[n][byte]` is what `byte` adds to the checksum when `n` more bytes
/// follow it in the same group of eight.
static TABLES: [[u32; 256]; 8] = tables();

const fn tables() -> [[u32; 256]; 8] {
    let mut tables = [[0u32; 256]; 8];
    let mut byte = 0;
    while byte < 256 {
        let mut crc = byte as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ POLYNOMIAL } else { crc >> 1 };
            bit += 1;
        }
        tables[0][byte] = crc;
        byte += 1;
    }
    let mut table = 1;
    while table < 8 {
        let mut byte = 0;
        while byte < 256 {
            let before = tables[table - 1][byte];
            tables[table][byte] = (before >> 8) ^ tables[0][(before & 0xFF) as usize];
            byte += 1;
        }
        table += 1;
    }
    tables
}

/// The checksum of bytes that do not lie in one piece.
#[derive(Debug, Clone)]
pub struct Crc32(u32);

impl Crc32 {
    pub const fn new() -> Self {
        Self(!0)
    }

    /// Goes on with `data`, as if it followed what was added before.
    pub fn add(&mut self, data: &[u8]) {
        let mut crc = self.0;
        let (groups, rest) = data.as_chunks::<8>();
        for group in groups {
            let low = crc ^ u32::from_le_bytes([group[0], group[1], group[2], group[3]]);
            crc = TABLES[7][(low & 0xFF) as usize]
                ^ TABLES[6][(low >> 8 & 0xFF) as usize]
                ^ TABLES[5][(low >> 16 & 0xFF) as usize]
                ^ TABLES[4][(low >> 24) as usize]
                ^ TABLES[3][group[4] as usize]
                ^ TABLES[2][group[5] as usize]
                ^ TABLES[1][group[6] as usize]
                ^ TABLES[0][group[7] as usize];
        }
        for &byte in rest {
            crc = (crc >> 8) ^ TABLES[0][((crc ^ byte as u32) & 0xFF) as usize];
        }
        self.0 = crc;
    }

    /// The checksum of everything added so far.
    pub fn value(&self) -> u32 {
        !self.0
    }
}

impl Default for Crc32 {
    fn default() -> Self {
        Self::new()
    }
}

/// The checksum of `data`.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = Crc32::new();
    crc.add(data);
    crc.value()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The definition, one bit after the other.
    fn by_the_book(data: &[u8]) -> u32 {
        let mut crc = !0u32;
        for &byte in data {
            crc ^= byte as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        !crc
    }

    #[test]
    fn reference_vectors() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
        assert_eq!(crc32(&[0; 32]), 0x190A_55AD);
        assert_eq!(crc32(&[0xFF; 32]), 0xFF6C_AB0B);
        assert_eq!(crc32(b"The quick brown fox jumps over the lazy dog"), 0x414F_A339);
    }

    #[test]
    fn agrees_with_the_definition_however_the_bytes_are_cut() {
        let data: Vec<u8> = (0..600u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        for length in 0..100 {
            assert_eq!(crc32(&data[..length]), by_the_book(&data[..length]), "{length} bytes");
        }
        let whole = by_the_book(&data);
        assert_eq!(crc32(&data), whole);
        for cut in 0..=data.len() {
            let mut crc = Crc32::default();
            crc.add(&data[..cut]);
            assert_eq!(crc.value(), crc32(&data[..cut]));
            crc.add(&data[cut..]);
            assert_eq!(crc.value(), whole, "cut after {cut} bytes");
        }
    }
}
