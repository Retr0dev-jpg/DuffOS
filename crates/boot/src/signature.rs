//! Who has signed a program for the firmware.
//!
//! With Secure Boot the firmware starts a program only if somebody has signed it
//! whose certificate it knows. The signature is a part of the program: it lies behind
//! everything else in the file, with the certificate of whoever has made it, and the
//! headers say where. This way of signing is called Authenticode.
//!
//! Whether a signature is right is not asked here. That is the work of the firmware,
//! which does it before it starts anything, and nothing of what is found here opens a
//! door. It serves to tell a person who has signed a program, by the name in the
//! certificate, and to keep a boot manager that the firmware has accepted from being
//! replaced by one that it would refuse.
//!
//! Where the parts of the file are that a signature covers, and those it does not,
//! is here as well ([`Parts`]): whoever signs (`cargo xtask`) has to know the same.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::convert::Infallible;
use core::ops::Range;

use duffos_fs::{FileSystem, FsError};

/// The certificate that belongs to the key the boot manager is signed with, beside it:
/// whoever wants the firmware to start DuffOS with Secure Boot takes it from there. An
/// installation, a repair and an update bring it along with the boot manager.
pub const CERTIFICATE: &str = "/EFI/DUFFOS/duffos.cer";

/// As many bytes of the beginning of a program as [`Parts::of`] wants to see. The
/// headers of a program take less.
pub const HEAD_BYTES: usize = 4096;
/// Signatures with their certificates take less than this. What is said to be longer
/// is not read.
const MOST_BYTES: u64 = 256 * 1024;
/// A signature lies in a table with others, each behind eight bytes that say how long
/// it is and of which kind. This is the kind there is: its version, and PKCS #7.
const KIND: [u8; 4] = [0x00, 0x02, 0x02, 0x00];

/// The parts of a program as a signature sees them. All places are in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parts {
    /// The checksum in the headers, four bytes that no signature covers.
    pub checksum: usize,
    /// The eight bytes in the headers that say where the signatures are, and how long.
    /// No signature covers them either.
    pub entry: usize,
    /// How long the headers are.
    pub headers: usize,
    /// The sections, in the order in which they lie in the file.
    pub sections: Vec<Range<usize>>,
    /// The signatures. Empty if nobody has signed the program.
    pub signatures: Range<u64>,
}

fn u16_at(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?).into())
}

fn u32_at(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize)
}

impl Parts {
    /// Reads the headers at the beginning of a program. `None` if they are not those of
    /// a program for 64-bit computers.
    pub fn of(head: &[u8]) -> Option<Self> {
        /// The entry about signatures is the fifth of those that say where something is.
        const SIGNATURES: usize = 4;
        if !head.starts_with(b"MZ") {
            return None;
        }
        let start = u32_at(head, 0x3C)?;
        if head.get(start..start + 4)? != b"PE\0\0" {
            return None;
        }
        let optional = start + 24;
        if u16_at(head, optional)? != 0x20B || u32_at(head, optional + 108)? <= SIGNATURES {
            return None;
        }
        let entry = optional + 112 + 8 * SIGNATURES;
        let (first, length) = (u32_at(head, entry)? as u64, u32_at(head, entry + 4)? as u64);
        let first_section = optional + u16_at(head, start + 20)?;
        let mut sections = Vec::new();
        for section in 0..u16_at(head, start + 6)? {
            let at = first_section + 40 * section;
            let (bytes, place) = (u32_at(head, at + 16)?, u32_at(head, at + 20)?);
            if bytes > 0 {
                sections.push(place..place + bytes);
            }
        }
        sections.sort_by_key(|section| section.start);
        Some(Self {
            checksum: optional + 64,
            entry,
            headers: u32_at(head, optional + 60)?,
            sections,
            signatures: first..first + length,
        })
    }
}

/// Who has signed a program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signer {
    /// The name in the certificate. Whoever makes a certificate chooses it, so it proves
    /// nothing.
    pub name: Option<String>,
    /// The certificate itself. Two programs with the same one are signed with the same
    /// key, and a firmware that takes one takes the other.
    pub certificate: Vec<u8>,
}

/// Finds out who has signed a program, which `read` gives out: bytes from a place in
/// the file on, and it says how many there were. `None` if nobody has, or in a way that
/// is not understood. Of several signatures the first one counts.
pub fn signer<E>(mut read: impl FnMut(u64, &mut [u8]) -> Result<usize, E>) -> Result<Option<Signer>, E> {
    let mut head = vec![0; HEAD_BYTES];
    fill(&mut head, 0, &mut read)?;
    let Some(Parts { signatures, .. }) = Parts::of(&head) else {
        return Ok(None);
    };
    let length = signatures.end - signatures.start;
    if !(8..=MOST_BYTES).contains(&length) {
        return Ok(None);
    }
    let mut table = vec![0; length as usize];
    fill(&mut table, signatures.start, &mut read)?;
    // A firmware takes no program whose end is missing.
    let is_whole = table.len() as u64 == length;
    Ok(is_whole.then(|| signature_in(&table)).flatten().and_then(signer_of))
}

/// The same for a program that is in memory.
pub fn signer_in(program: &[u8]) -> Option<Signer> {
    let read = |at: u64, into: &mut [u8]| -> Result<usize, Infallible> {
        let rest = usize::try_from(at).ok().and_then(|at| program.get(at..)).unwrap_or_default();
        let count = rest.len().min(into.len());
        into[..count].copy_from_slice(&rest[..count]);
        Ok(count)
    };
    let Ok(signer) = signer(read);
    signer
}

/// The same for a file of a volume. `None` as well if there is no such file.
pub fn signer_on(volume: &mut dyn FileSystem, path: &str) -> Result<Option<Signer>, FsError> {
    match signer(|at, into| volume.read_at(path, at, into)) {
        Err(FsError::NotFound | FsError::NotAFolder) => Ok(None),
        found => found,
    }
}

/// Reads until `into` is full or there is no more, and cuts it off there.
fn fill<E>(into: &mut Vec<u8>, from: u64, read: &mut impl FnMut(u64, &mut [u8]) -> Result<usize, E>) -> Result<(), E> {
    let mut done = 0;
    while done < into.len() {
        match read(from + done as u64, &mut into[done..])? {
            0 => break,
            count => done += count,
        }
    }
    into.truncate(done);
    Ok(())
}

/// The first signature in a table of them.
fn signature_in(table: &[u8]) -> Option<&[u8]> {
    let length = u32_at(table, 0)?;
    (table.get(4..8)? == KIND).then(|| table.get(8..length)).flatten()
}

/// Who has made a signature. It has the certificates of several people if one of them
/// vouches for another; the last part says whose it is.
fn signer_of(signature: &[u8]) -> Option<Signer> {
    let mut content = Der(signature).inside(SEQUENCE)?;
    content.take(OBJECT)?;
    let mut signed = content.inside(FIRST)?.inside(SEQUENCE)?;
    signed.take(INTEGER)?;
    signed.take(SET)?;
    signed.take(SEQUENCE)?;
    let mut certificates = signed.inside(FIRST)?;
    // A list of certificates that are not valid any more, which nobody makes.
    signed.take(SECOND);
    let mut by = signed.inside(SET)?.inside(SEQUENCE)?;
    by.take(INTEGER)?;
    let mut by = by.inside(SEQUENCE)?;
    let (issuer, number) = (by.take(SEQUENCE)?.contents, by.take(INTEGER)?.contents);
    loop {
        let certificate = certificates.take(SEQUENCE)?;
        if let Some(about) = About::read(certificate.whole)
            && (about.issuer, about.number) == (issuer, number)
        {
            return Some(Signer { name: name_in(about.subject), certificate: certificate.whole.into() });
        }
    }
}

/// What a certificate says, as far as it is of use here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct About<'a> {
    /// Its number, by which whoever has made it knows it. The contents of the element.
    pub number: &'a [u8],
    /// Who has made it, and whose it is, both as lists of names. The contents of the
    /// elements.
    pub issuer: &'a [u8],
    pub subject: &'a [u8],
    /// The public half of the key, as `SubjectPublicKeyInfo`.
    pub key: &'a [u8],
}

impl<'a> About<'a> {
    /// Reads a certificate in the form DER.
    pub fn read(certificate: &'a [u8]) -> Option<Self> {
        let mut parts = Der(certificate).inside(SEQUENCE)?.inside(SEQUENCE)?;
        // The version. Without it, it is the first.
        parts.take(FIRST);
        let number = parts.take(INTEGER)?.contents;
        // How it is signed.
        parts.take(SEQUENCE)?;
        let issuer = parts.take(SEQUENCE)?.contents;
        // From when until when.
        parts.take(SEQUENCE)?;
        let subject = parts.take(SEQUENCE)?.contents;
        let key = parts.take(SEQUENCE)?.whole;
        Some(Self { number, issuer, subject, key })
    }

    /// Whose it is, in a word.
    pub fn name(&self) -> Option<String> {
        name_in(self.subject)
    }
}

/// The name in a list of names: how somebody is called, not where they live.
fn name_in(names: &[u8]) -> Option<String> {
    /// `commonName`.
    const COMMON_NAME: [u8; 3] = [0x55, 0x04, 0x03];
    let mut names = Der(names);
    loop {
        let mut name = names.inside(SET)?.inside(SEQUENCE)?;
        if name.take(OBJECT)?.contents != COMMON_NAME {
            continue;
        }
        // It is shown to people, on one line.
        let text = String::from_utf8_lossy(name.next()?.contents);
        let text: String = text.chars().map(|ch| if ch.is_control() { ' ' } else { ch }).collect();
        return (!text.trim().is_empty()).then(|| text.trim().into());
    }
}

/// The marks of the elements that are looked for.
const INTEGER: u8 = 0x02;
const OBJECT: u8 = 0x06;
const SEQUENCE: u8 = 0x30;
const SET: u8 = 0x31;
/// Those that have a number of their own in a sequence.
const FIRST: u8 = 0xA0;
const SECOND: u8 = 0xA1;

/// Elements in the form DER that lie one behind the other.
#[derive(Clone, Copy)]
struct Der<'a>(&'a [u8]);

struct Element<'a> {
    mark: u8,
    whole: &'a [u8],
    contents: &'a [u8],
}

impl<'a> Der<'a> {
    fn next(&mut self) -> Option<Element<'a>> {
        let (mark, first) = (*self.0.first()?, usize::from(*self.0.get(1)?));
        let (start, length) = if first < 0x80 {
            (2, first)
        } else {
            // So many bytes have the length. Nothing here is longer than three can say.
            let bytes = self.0.get(2..2 + (first & 0x7F)).filter(|bytes| (1..=3).contains(&bytes.len()))?;
            (2 + bytes.len(), bytes.iter().fold(0, |length, &byte| length << 8 | usize::from(byte)))
        };
        let whole = self.0.get(..start + length)?;
        self.0 = &self.0[whole.len()..];
        Some(Element { mark, whole, contents: &whole[start..] })
    }

    /// The next element, if it has this mark. Otherwise it stays the next one.
    fn take(&mut self, mark: u8) -> Option<Element<'a>> {
        let mut after = *self;
        let element = after.next().filter(|element| element.mark == mark)?;
        *self = after;
        Some(element)
    }

    /// What is in the next element, if it has this mark.
    fn inside(&mut self, mark: u8) -> Option<Der<'a>> {
        self.take(mark).map(|element| Der(element.contents))
    }
}

#[cfg(test)]
mod tests;
