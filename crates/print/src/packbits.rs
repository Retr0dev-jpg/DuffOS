//! Runs of equal bytes, made short.
//!
//! PostScript and PDF call it `RunLengthDecode`, printers with PCL compression mode
//! 2, and everybody else PackBits. A byte below 128 says that so many and one more
//! follow as they are; one above 128 that the next byte is meant 257 less so many
//! times. 128 itself is never written here: it is the end for the one, and nothing at
//! all for the other.

use alloc::vec::Vec;

/// What ends such data in PostScript and PDF.
pub(crate) const END: u8 = 128;

/// The most bytes one packet stands for.
const LONGEST: usize = 128;

/// Adds the packets for `bytes` to `out`. More can follow them, which makes the data
/// of both.
pub(crate) fn pack(bytes: &[u8], out: &mut Vec<u8>) {
    let mut rest = bytes;
    while let Some(&first) = rest.first() {
        let run = rest.iter().take(LONGEST).take_while(|&&byte| byte == first).count();
        let packet = if run > 1 { run } else { plain(rest) };
        let (now, later) = rest.split_at(packet);
        if run > 1 {
            out.extend([(257 - run) as u8, first]);
        } else {
            out.push((packet - 1) as u8);
            out.extend(now);
        }
        rest = later;
    }
}

/// How many bytes at the front are best left as they are: up to where three are equal.
/// Two of a kind in the middle would take the two bytes they have, and one more for
/// going on after them.
fn plain(bytes: &[u8]) -> usize {
    let longest = &bytes[..bytes.len().min(LONGEST)];
    longest.windows(3).position(|three| three[0] == three[1] && three[1] == three[2]).unwrap_or(longest.len())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::vec;

    use super::*;

    /// The other way, from what the standard of PDF says about `RunLengthDecode`.
    pub(crate) fn unpack(mut packed: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        while let [length, rest @ ..] = packed {
            let length = usize::from(*length);
            packed = match length {
                0..=127 => {
                    out.extend(&rest[..length + 1]);
                    &rest[length + 1..]
                }
                128 => return out,
                _ => {
                    out.extend(vec![rest[0]; 257 - length]);
                    &rest[1..]
                }
            };
        }
        out
    }

    fn packed(bytes: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        pack(bytes, &mut out);
        out
    }

    /// The example that Apple gave when it described PackBits.
    #[test]
    fn the_example_of_packbits() {
        let bytes = [
            0xAA, 0xAA, 0xAA, 0x80, 0x00, 0x2A, 0xAA, 0xAA, 0xAA, 0xAA, 0x80, 0x00, 0x2A, 0x22, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA,
            0xAA, 0xAA, 0xAA, 0xAA,
        ];
        assert_eq!(packed(&bytes), [0xFE, 0xAA, 0x02, 0x80, 0x00, 0x2A, 0xFD, 0xAA, 0x03, 0x80, 0x00, 0x2A, 0x22, 0xF7, 0xAA]);
    }

    #[test]
    fn every_length_comes_back() {
        assert_eq!(packed(&[]), []);
        for length in 1..400 {
            let same = vec![7; length];
            let other: Vec<u8> = (0..length).map(|at| at as u8).collect();
            let pairs: Vec<u8> = (0..length).map(|at| (at / 2) as u8).collect();
            let mixed: Vec<u8> = (0..length).map(|at| if at % 11 < 4 { 0 } else { (at * at) as u8 }).collect();
            for bytes in [&same, &other, &pairs, &mixed] {
                let packed = packed(bytes);
                assert_eq!(&unpack(&packed), bytes);
                assert!(packed.len() <= length + length.div_ceil(128));
                // An end in the middle would cut off the rest.
                assert_eq!(unpack(&[&packed[..], &packed].concat()).len(), 2 * length);
            }
            assert_eq!(packed(&same).len(), 2 * length.div_ceil(128));
        }
    }
}
