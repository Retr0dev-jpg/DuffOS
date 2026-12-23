//! Methods that are asked with a UUID: what a device can do beyond its class
//! (`_DSM`), and who looks after what, the firmware or the system (`_OSC`).

use alloc::vec::Vec;

use crate::error::Error;
use crate::host::Host;
use crate::machine::Machine;
use crate::name::Uuid;
use crate::namespace::NodeId;
use crate::value::{Value, little_endian};

/// For [`Machine::negotiate`] with the root of a PCI bus. The first word has
/// what the system can do, the second what it wants to look after itself:
/// 33DB4D5B-1FF7-401C-9657-7441C03DD766.
pub const PCI_ROOT: Uuid = Uuid([0x5b, 0x4d, 0xdb, 0x33, 0xf7, 0x1f, 0x1c, 0x40, 0x96, 0x57, 0x74, 0x41, 0xc0, 0x3d, 0xd7, 0x66]);

/// The same for processors: 4077A616-290C-47BE-9EBD-D87058713953.
const PROCESSOR: Uuid = Uuid([0x16, 0xa6, 0x77, 0x40, 0x0c, 0x29, 0xbe, 0x47, 0x9e, 0xbd, 0xd8, 0x70, 0x58, 0x71, 0x39, 0x53]);

/// The first word of `_OSC`, in the question.
const ONLY_ASKING: u32 = 1;
/// The same word in the answer: it went wrong, or this UUID or this revision
/// is not known there. Another bit says that not everything was granted, and
/// that is seen in the other words.
const NO: u32 = 2 | 4 | 8;

impl Machine {
    /// Asks a device something that is not in the specification but in that of
    /// its maker, who has given it a UUID. The argument is an empty package
    /// for most functions. `None` if the device has no such
    /// method. What the answer looks like depends on the question; a device
    /// that does not know it often gives a buffer with one 0 in it.
    pub fn dsm(&mut self, host: &mut dyn Host, device: NodeId, uuid: &Uuid, revision: u64, function: u64, argument: Value) -> Result<Option<Value>, Error> {
        let arguments = [Value::Buffer(uuid.0.to_vec()), Value::Integer(revision), Value::Integer(function), argument];
        self.evaluate_at(host, device, "_DSM", &arguments)
    }

    /// Which functions [`Machine::dsm`] has for a UUID: a bit for each. Bit 0
    /// is for the question for this list. Not every device that has a function
    /// says so here.
    pub fn dsm_functions(&mut self, host: &mut dyn Host, device: NodeId, uuid: &Uuid, revision: u64) -> Result<u64, Error> {
        let functions = match self.dsm(host, device, uuid, revision, 0, Value::Package(Vec::new()))? {
            Some(Value::Buffer(functions)) => little_endian(&functions),
            Some(Value::Integer(functions)) => functions,
            _ => 0,
        };
        // Without bit 0 there is none, whatever the others say.
        Ok(if functions & 1 != 0 { functions } else { 0 })
    }

    /// Tells the firmware with `_OSC` what the system can do (the first word)
    /// and asks to be left what it wants to look after (the others). The answer
    /// is what it was granted of those; `None` if the firmware knows nothing of
    /// this, and then everything stays as it is.
    pub fn negotiate(&mut self, host: &mut dyn Host, device: NodeId, uuid: &Uuid, able: u32, wanted: &[u32]) -> Result<Option<Vec<u32>>, Error> {
        let mut wanted = wanted.to_vec();
        if !wanted.is_empty() {
            // What is granted has to be asked for once more as it is: whoever
            // asks for too much may get nothing.
            let Some(granted) = self.osc(host, device, uuid, ONLY_ASKING, able, &wanted)? else { return Ok(None) };
            wanted.iter_mut().zip(granted).for_each(|(wanted, granted)| *wanted &= granted);
        }
        let granted = self.osc(host, device, uuid, 0, able, &wanted)?;
        Ok(granted.map(|granted| wanted.iter().zip(granted).map(|(wanted, granted)| wanted & granted).collect()))
    }

    fn osc(&mut self, host: &mut dyn Host, device: NodeId, uuid: &Uuid, asking: u32, able: u32, wanted: &[u32]) -> Result<Option<Vec<u32>>, Error> {
        let words: Vec<u32> = [asking, able].into_iter().chain(wanted.iter().copied()).collect();
        let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
        let arguments = [Value::Buffer(uuid.0.to_vec()), Value::Integer(1), Value::Integer(words.len() as u64), Value::Buffer(bytes)];
        let Some(Value::Buffer(answer)) = self.evaluate_at(host, device, "_OSC", &arguments)? else { return Ok(None) };
        let answer: Vec<u32> = answer.as_chunks().0.iter().map(|&word| u32::from_le_bytes(word)).collect();
        Ok(match answer.as_slice() {
            [status, _, granted @ ..] if status & NO == 0 && granted.len() == wanted.len() => Some(granted.to_vec()),
            _ => None,
        })
    }

    /// Tells the firmware which ways to save power the system knows, by the
    /// bits that Intel has laid down for processors. Only then does `_CST` have
    /// the ways that are worth something. `false` if nobody listens.
    pub fn tell_processor(&mut self, host: &mut dyn Host, processor: NodeId, able: u32) -> Result<bool, Error> {
        let told = self.negotiate(host, processor, &PROCESSOR, able, &[]);
        if let Ok(Some(_)) = told {
            return Ok(true);
        }
        // What it was called before: a revision, how many words, and the word.
        // Where the new way fails, this one may still work.
        let words: Vec<u8> = [1, 1, able].iter().flat_map(|word: &u32| word.to_le_bytes()).collect();
        match self.evaluate_at(host, processor, "_PDC", &[Value::Buffer(words)])? {
            Some(_) => Ok(true),
            None => told.map(|_| false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_uuids_are_those_of_the_specification() {
        assert_eq!(Uuid::parse("33DB4D5B-1FF7-401C-9657-7441C03DD766"), Some(PCI_ROOT));
        assert_eq!(Uuid::parse("4077A616-290C-47BE-9EBD-D87058713953"), Some(PROCESSOR));
    }
}
