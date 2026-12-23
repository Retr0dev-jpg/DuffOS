//! The checksums of FLAC: one byte over the head of a frame, two over all of it.

const fn table<const BITS: u32>(polynomial: u16) -> [u16; 256] {
    let mut table = [0; 256];
    let mut byte = 0;
    while byte < 256 {
        // At the upper end of the 16 bits, whatever the length is.
        let mut sum = (byte as u16) << 8;
        let mut bit = 0;
        while bit < 8 {
            sum = if sum & 0x8000 != 0 { sum << 1 ^ polynomial << (16 - BITS) } else { sum << 1 };
            bit += 1;
        }
        table[byte] = sum >> (16 - BITS);
        byte += 1;
    }
    table
}

static EIGHT: [u16; 256] = table::<8>(0x07);
static SIXTEEN: [u16; 256] = table::<16>(0x8005);

pub fn eight(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |sum, &byte| EIGHT[usize::from(sum ^ byte)] as u8)
}

pub fn sixteen(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0, |sum, &byte| sum << 8 ^ SIXTEEN[usize::from((sum >> 8) as u8 ^ byte)])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is known of these sums: what they make of the digits from 1 to 9.
    #[test]
    fn they_are_the_usual_ones() {
        assert_eq!(eight(b"123456789"), 0xF4);
        assert_eq!(sixteen(b"123456789"), 0xFEE8);
    }
}
