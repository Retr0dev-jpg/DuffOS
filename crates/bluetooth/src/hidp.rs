//! How keyboards and mice speak on their two channels.
//!
//! Everything begins with one byte that says what it is (Human Interface Device
//! Profile, section 3.1). Behind it is a report just as it would come over USB, so
//! `duffos-hid` reads it, whichever of the two protocols the device uses.

use alloc::vec::Vec;

use duffos_hid::{Role, parse, roles};

use crate::class::Kind;
use crate::sdp::Record;

/// The device says whether it has done what it was told, or that it is busy and wants to
/// be told again. Every other number up to 0x0F means that it does not do it.
const DONE: u8 = 0x00;
const NOT_READY: u8 = 0x01;
/// It tells the computer to forget it.
const UNPLUGGED: u8 = 0x15;
/// The device is to send plain reports.
const USE_BOOT_PROTOCOL: u8 = 0x70;
/// A report from the device, and one to it.
const INPUT: u8 = 0xA1;
const OUTPUT: u8 = 0xA2;

/// Which reports a device sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    /// Its own, which it has described.
    Report,
    /// The plain ones that all keyboards and mice share. Used if the device has
    /// not described its own, or in a way that is not understood.
    Boot,
}

/// The plain reports of a keyboard, in the words of a report descriptor: number
/// 1, a bit for each of the eight modifiers, a byte without a meaning, and six
/// keys. The lights go the other way.
const BOOT_KEYBOARD: [u8; 65] = [
    0x05, 0x01, 0x09, 0x06, 0xA1, 0x01, 0x85, 0x01, // keyboard, report 1
    0x05, 0x07, 0x19, 0xE0, 0x29, 0xE7, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x08, 0x81, 0x02, // modifiers
    0x95, 0x01, 0x75, 0x08, 0x81, 0x01, // nothing
    0x05, 0x08, 0x19, 0x01, 0x29, 0x05, 0x95, 0x05, 0x75, 0x01, 0x91, 0x02, 0x95, 0x01, 0x75, 0x03, 0x91, 0x01, // lights
    0x05, 0x07, 0x19, 0x00, 0x2A, 0xFF, 0x00, 0x26, 0xFF, 0x00, 0x75, 0x08, 0x95, 0x06, 0x81, 0x00, // keys
    0xC0,
];

/// The plain reports of a mouse: number 2, three buttons, and how far it was
/// moved.
const BOOT_MOUSE: [u8; 52] = [
    0x05, 0x01, 0x09, 0x02, 0xA1, 0x01, 0x85, 0x02, 0x09, 0x01, 0xA1, 0x00, // mouse, report 2
    0x05, 0x09, 0x19, 0x01, 0x29, 0x03, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x03, 0x81, 0x02, // buttons
    0x75, 0x05, 0x95, 0x01, 0x81, 0x01, // nothing
    0x05, 0x01, 0x09, 0x30, 0x09, 0x31, 0x15, 0x81, 0x25, 0x7F, 0x75, 0x08, 0x95, 0x02, 0x81, 0x06, // movement
    0xC0, 0xC0,
];

/// How a device is to be used that has said this of itself, and what it can be
/// used as. `None` if it is of no use: a pad for games, or a device whose
/// description is damaged and that has no plain reports.
pub(crate) fn choose(record: &Record, kind: Kind) -> Option<(Protocol, Vec<Role>)> {
    let described = parse(&record.descriptor).map(|descriptor| roles(&descriptor)).unwrap_or_default();
    if !described.is_empty() {
        return Some((Protocol::Report, described));
    }
    if !record.has_boot_protocol {
        return None;
    }
    // What a device calls itself is all there is to go by. If it says neither the
    // one nor the other, both are listened for.
    let is_unclear = !kind.has_keys() && !kind.moves_the_pointer();
    let plain = [
        (kind.has_keys() || is_unclear, &BOOT_KEYBOARD[..]),
        (kind.moves_the_pointer() || is_unclear, &BOOT_MOUSE),
    ];
    let wanted = plain.into_iter().filter(|&(is_wanted, _)| is_wanted);
    let roles = wanted.filter_map(|(_, descriptor)| parse(descriptor).ok()).flat_map(|descriptor| roles(&descriptor));
    Some((Protocol::Boot, roles.collect()))
}

/// Something a device says on the channel for speaking to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Word {
    /// It has done what it was told, or cannot do it now, or not at all.
    Done,
    NotReady,
    Refused,
    /// It does not belong to this computer any more.
    Unplugged,
}

pub(crate) fn read_word(content: &[u8]) -> Option<Word> {
    match *content.first()? {
        UNPLUGGED => Some(Word::Unplugged),
        DONE => Some(Word::Done),
        NOT_READY => Some(Word::NotReady),
        0x02..=0x0F => Some(Word::Refused),
        _ => None,
    }
}

/// The report in what came on the channel for reports.
pub(crate) fn read_report(content: &[u8]) -> Option<&[u8]> {
    match content {
        [INPUT, report @ ..] if !report.is_empty() => Some(report),
        _ => None,
    }
}

/// Tells a device to send plain reports. It answers with [`Word::Done`] or one of the
/// two others.
pub(crate) fn use_boot_protocol() -> Vec<u8> {
    [USE_BOOT_PROTOCOL].to_vec()
}

/// Tells a device that it does not belong to this computer any more.
pub(crate) fn unplug() -> Vec<u8> {
    [UNPLUGGED].to_vec()
}

/// A report for the device, such as the lights of a keyboard.
pub(crate) fn output(report: &[u8]) -> Vec<u8> {
    [&[OUTPUT], report].concat()
}
