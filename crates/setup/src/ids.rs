//! The identifiers that tell a disk and a partition from every other.

use alloc::vec::Vec;

use duffos_fs::gpt::Guid;

/// An identifier that is none of those `taken`, and is one of them from now on. `None` if
/// there are no random numbers to make it of.
pub fn new_guid(random: &mut dyn FnMut() -> [u8; 16], taken: &mut Vec<Guid>) -> Option<Guid> {
    /// Random numbers that repeat this often are none.
    const ATTEMPTS: usize = 16;
    for _ in 0..ATTEMPTS {
        let mut bytes = random();
        // Zeros would be one that is not random at all.
        if bytes == [0; 16] {
            continue;
        }
        // The version is in the third group of digits, which has its lowest
        // byte first.
        bytes[7] = bytes[7] & 0x0F | 0x40;
        bytes[8] = bytes[8] & 0x3F | 0x80;
        let guid = Guid(bytes);
        if !taken.contains(&guid) {
            taken.push(guid);
            return Some(guid);
        }
    }
    None
}
