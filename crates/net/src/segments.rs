//! How long the segments of a connection over IPv6 are.
//!
//! No router on the way cuts a packet of IPv6 into pieces. One that is too long for the next cable is thrown away, and a message
//! says so to whoever has sent it. The stack does nothing with such a message, and many networks swallow it: the connection would
//! stand, and hang with the first page that is longer than a line. So both sides are held to what gets through everywhere (RFC
//! 8200: 1280 bytes with all headers). Each side says how long a segment may be when the connection begins, and that is made
//! smaller here, in what comes in and in what goes out.

use crate::firewall::frame::Ipv6Packet;

/// The most bytes of a segment: what every cable takes, without the header of the packet and that of the segment.
pub const MOST_BYTES: u16 = 1280 - 40 - 20;

/// Where the checksum of a segment stands, the byte with how long its header is, and the one that says whether it begins a
/// connection.
const CHECKSUM: usize = 16;
const HEADER_WORDS: usize = 12;
const FLAGS: usize = 13;
const BEGINS: u8 = 1 << 1;
/// The header without options.
const HEADER: usize = 20;

/// If a connection over IPv6 begins with this frame, it allows for no longer segments than that. Any other frame stays as it is.
pub fn keep_short(frame: &mut [u8]) {
    let Some(at) = Ipv6Packet::of(frame).and_then(|packet| packet.segment_at()) else {
        return;
    };
    let Some(place) = allowance_in(&frame[at..]) else {
        return;
    };
    let segment = &mut frame[at..];
    let before = [segment[place], segment[place + 1]];
    if u16::from_be_bytes(before) <= MOST_BYTES {
        return;
    }
    let after = MOST_BYTES.to_be_bytes();
    // The checksum is about numbers of two bytes, and an option can begin in the middle of one.
    let weigh = |bytes: [u8; 2]| if place % 2 == 0 { u16::from_be_bytes(bytes) } else { u16::from_le_bytes(bytes) };
    let checksum = !u16::from_be_bytes([segment[CHECKSUM], segment[CHECKSUM + 1]]);
    let mut sum = u32::from(checksum) + u32::from(!weigh(before)) + u32::from(weigh(after));
    while sum > 0xFFFF {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    segment[place..place + 2].copy_from_slice(&after);
    segment[CHECKSUM..CHECKSUM + 2].copy_from_slice(&(!(sum as u16)).to_be_bytes());
}

/// Where in a segment stands how long those of the other side may be. Only the first one of each side says so.
fn allowance_in(segment: &[u8]) -> Option<usize> {
    const END: u8 = 0;
    const FILLS_UP: u8 = 1;
    const ALLOWANCE: u8 = 2;
    if segment.get(FLAGS)? & BEGINS == 0 {
        return None;
    }
    let end = usize::from(segment[HEADER_WORDS] >> 4) * 4;
    let options = segment.get(..end)?;
    let mut at = HEADER;
    while let Some(kind) = options.get(at) {
        let length = match *kind {
            END => return None,
            FILLS_UP => 1,
            // One that says it has no length would be read for ever.
            _ => usize::from(*options.get(at + 1).filter(|length| **length >= 2)?),
        };
        if *kind == ALLOWANCE {
            return (length == 4 && at + 4 <= end).then_some(at + 2);
        }
        at += length;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::firewall::tests::six::{frame, tcp_of};

    const SYN: u8 = 2;
    const ACK: u8 = 16;

    /// A segment with these options and the right checksum.
    fn segment(flags: u8, options: &[u8]) -> Vec<u8> {
        let mut bytes = tcp_of(40000, 80, flags);
        bytes.extend_from_slice(options);
        bytes[HEADER_WORDS] = ((HEADER + options.len()) as u8 / 4) << 4;
        let mut whole = frame(6, "2001:db8:77::5", "2001:db8:99::7", &bytes);
        let sum = checksum(&whole);
        whole[54 + CHECKSUM..][..2].copy_from_slice(&sum.to_be_bytes());
        whole
    }

    /// What the checksum has to be so that this one would be right.
    fn checksum(frame: &[u8]) -> u16 {
        let (addresses, segment) = (&frame[22..54], &frame[54..]);
        let sum: u32 = addresses.chunks(2).chain(segment.chunks(2)).map(|pair| u32::from(u16::from_be_bytes([pair[0], pair[1]]))).sum();
        let mut sum = sum + 6 + segment.len() as u32;
        while sum > 0xFFFF {
            sum = (sum & 0xFFFF) + (sum >> 16);
        }
        !(sum as u16)
    }

    #[test]
    fn a_connection_begins_with_short_segments() {
        for (flags, options, expected) in [
            (SYN, &[2, 4, 0x05, 0xA0][..], Some([0x04, 0xC4])),
            (SYN | ACK, &[2, 4, 0x05, 0xA0], Some([0x04, 0xC4])),
            // Behind others, and in the middle of a number.
            (SYN, &[1, 2, 4, 0x05, 0xA0, 1, 1, 0], Some([0x04, 0xC4])),
            (SYN, &[3, 3, 7, 2, 4, 0xFF, 0xFF, 0], Some([0x04, 0xC4])),
            // It allows for less by itself.
            (SYN, &[2, 4, 0x04, 0xC4], None),
            (SYN, &[2, 4, 0x02, 0x18], None),
            // The connection stands already.
            (ACK, &[2, 4, 0x05, 0xA0], None),
            // Nothing is said, or something that nobody can read.
            (SYN, &[], None),
            (SYN, &[0, 2, 4, 0x05, 0xA0, 0, 0, 0], None),
            (SYN, &[8, 0, 2, 4, 0x05, 0xA0, 0, 0], None),
            (SYN, &[2, 3, 0x05, 0xA0], None),
            (SYN, &[1, 1, 2, 4], None),
        ] {
            let before = segment(flags, options);
            let mut after = before.clone();
            keep_short(&mut after);
            assert_eq!(checksum(&after), 0, "{options:?}");
            match expected {
                None => assert_eq!(after, before, "{options:?}"),
                Some(bytes) => {
                    let place = 54 + allowance_in(&before[54..]).unwrap();
                    assert_eq!(after[place..place + 2], bytes, "{options:?}");
                    assert_eq!((&after[..54], &after[place + 2..]), (&before[..54], &before[place + 2..]));
                }
            }
        }
    }

    #[test]
    fn it_reads_no_further_than_there_is_something() {
        let whole = segment(SYN, &[3, 3, 7, 2, 4, 0xFF, 0xFF, 0]);
        for length in 0..whole.len() {
            let mut cut = whole[..length].to_vec();
            keep_short(&mut cut);
            // The header says how long the packet is, so what is not all there is none.
            assert_eq!(cut, whole[..length]);
        }
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        for _ in 0..20_000 {
            let mut odd = whole.clone();
            for _ in 0..3 {
                state = state.wrapping_mul(0xD134_2543_DE82_EF95).wrapping_add(1);
                let at = (state >> 32) as usize % odd.len();
                odd[at] = (state >> 56) as u8;
            }
            keep_short(&mut odd);
        }
    }
}
