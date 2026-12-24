//! Checksums (section 2.1 of the document).

/// The volume id, which goes into the sum of every structure.
pub type Id = [u8; 16];

/// What eight more bits of zeros do to each value of the lowest byte.
const TABLE: [u32; 256] = {
    let mut table = [0; 256];
    let mut value = 0;
    while value < 256 {
        let mut crc = value as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            bit += 1;
        }
        table[value] = crc;
        value += 1;
    }
    table
};

/// A CRC-32 that is not finished yet.
#[derive(Clone, Copy)]
pub struct Crc(u32);

impl Crc {
    pub fn over(bytes: &[u8]) -> Self {
        Self(u32::MAX).and(bytes)
    }

    pub fn and(self, bytes: &[u8]) -> Self {
        Self(bytes.iter().fold(self.0, |crc, byte| {
            (crc >> 8) ^ TABLE[usize::from(crc as u8 ^ byte)]
        }))
    }

    pub fn finish(self) -> u32 {
        !self.0
    }
}

/// The CRC-32 of some bytes, with nothing in front of them.
pub fn crc(bytes: &[u8]) -> u32 {
    Crc::over(bytes).finish()
}

/// The sum a structure must have in its first four bytes.
pub fn sum(id: &Id, number: u32, structure: &[u8]) -> u32 {
    Crc::over(id).and(&number.to_le_bytes()).and(&[0; 4]).and(&structure[4..]).finish()
}

/// Whether a structure has the sum it must have.
pub fn is_whole(id: &Id, number: u32, structure: &[u8]) -> bool {
    u32_at(structure, 0) == sum(id, number, structure)
}

pub fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap())
}

pub fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

pub fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

pub fn i64_at(bytes: &[u8], at: usize) -> i64 {
    i64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: Id = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];

    #[test]
    fn the_examples_of_the_document() {
        assert_eq!(crc(b"123456789"), 0xCBF4_3926);
        assert_eq!(sum(&ID, 5, &[0; 4096]), 0x5E2A_923C);

        let mut folder = [0; 4096];
        folder[4..8].copy_from_slice(b"DFLD");
        for (at, value) in [(8, 1u32), (12, 1), (16, 0x1234_5678), (20, 3)] {
            folder[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        assert_eq!(sum(&ID, 325, &folder), 0xDF9C_126B);
        // The bytes of the sum are taken as zero, whatever they are.
        folder[0..4].copy_from_slice(&0xDF9C_126B_u32.to_le_bytes());
        assert!(is_whole(&ID, 325, &folder));
        assert!(!is_whole(&ID, 326, &folder));
    }
}
