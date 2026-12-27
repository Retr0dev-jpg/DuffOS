//! Memory of a size that somebody else has a say in: a file, a disk, a device or a program.
//!
//! A small thing the kernel takes without a word. That goes wrong only where nothing at all is
//! left, and then nothing can go on. But what others make large may be larger than what is
//! there. That is their error, and is told to them. So nobody writes `vec![0; found.size]`,
//! or puts a text together that a program has made long: that is done here, and says so
//! where there is no memory for it.

use alloc::alloc::{Layout, alloc_zeroed};
use alloc::collections::TryReserveError;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use duffos_fs::FsError;

use crate::mm::memmap::PAGE_SIZE;
use crate::mm::{SetAside, keeper, large};

/// There is not enough memory for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoMemory;

impl From<TryReserveError> for NoMemory {
    fn from(_: TryReserveError) -> Self {
        NoMemory
    }
}

impl From<NoMemory> for FsError {
    fn from(_: NoMemory) -> Self {
        FsError::NoMemory
    }
}

/// Whether the kernel can keep so many bytes for somebody. Something large may not eat into what is
/// kept back for the kernel so far that a program has to go for it: whoever has asked is
/// better told that there is no memory.
///
/// What this returns is to be kept until the memory is taken. Until then nobody else is told that these
/// pages are there: two that ask at the same moment would both find them.
fn check(bytes: usize) -> Result<Option<SetAside>, NoMemory> {
    if bytes < large::LEAST_BYTES {
        return Ok(None);
    }
    keeper::set_aside(bytes.div_ceil(PAGE_SIZE as usize)).map(Some).ok_or(NoMemory)
}

/// Memory for `bytes` bytes, filled with zeros.
pub fn zeros(bytes: usize) -> Result<Vec<u8>, NoMemory> {
    if bytes == 0 {
        return Ok(Vec::new());
    }
    let _aside = check(bytes)?;
    let layout = Layout::array::<u8>(bytes).map_err(|_| NoMemory)?;
    // Large pieces are empty when they are new, so this does not clear them again.
    // SAFETY: the layout is not empty.
    let start = unsafe { alloc_zeroed(layout) };
    if start.is_null() {
        return Err(NoMemory);
    }
    // SAFETY: the memory was just taken with the layout of so many bytes, and each of them is
    // a zero.
    Ok(unsafe { Vec::from_raw_parts(start, bytes, bytes) })
}

/// A copy of these bytes.
pub fn copy(bytes: &[u8]) -> Result<Vec<u8>, NoMemory> {
    let _aside = check(bytes.len())?;
    let mut copy = Vec::new();
    copy.try_reserve_exact(bytes.len())?;
    copy.extend_from_slice(bytes);
    Ok(copy)
}

/// A list with room for `count` things.
pub fn list<T>(count: usize) -> Result<Vec<T>, NoMemory> {
    let _aside = check(count.saturating_mul(size_of::<T>()))?;
    let mut list = Vec::new();
    list.try_reserve_exact(count)?;
    Ok(list)
}

/// Puts one more thing into a list that grows with what somebody has installed, opened or plugged in.
pub fn push<T>(list: &mut Vec<T>, thing: T) -> Result<(), NoMemory> {
    list.try_reserve(1)?;
    list.push(thing);
    Ok(())
}

/// A list of these things, of which nobody knows beforehand how many there are.
pub fn gather<T>(things: impl IntoIterator<Item = T>) -> Result<Vec<T>, NoMemory> {
    let mut list = Vec::new();
    for thing in things {
        push(&mut list, thing)?;
    }
    Ok(list)
}

/// A text that becomes as long as it becomes. To write to it fails where there is no memory
/// for more, and nowhere else.
#[derive(Default)]
struct Growing(String);

impl fmt::Write for Growing {
    fn write_str(&mut self, more: &str) -> fmt::Result {
        self.0.try_reserve(more.len()).map_err(|_| fmt::Error)?;
        self.0.push_str(more);
        Ok(())
    }
}

/// The text that `write` writes.
pub fn text(write: impl FnOnce(&mut dyn fmt::Write) -> fmt::Result) -> Result<String, NoMemory> {
    let mut text = Growing::default();
    write(&mut text).map_err(|_| NoMemory)?;
    Ok(text.0)
}

/// The text that `write` writes, in one piece from the beginning: a text that grows is moved, and
/// what was in it before stays where it was, where nobody wipes it. For what is a secret or may
/// have one in it. `write` is called twice, first for the length.
pub fn text_in_one_piece(write: impl Fn(&mut dyn fmt::Write) -> fmt::Result) -> Result<String, NoMemory> {
    let mut length = Length(0);
    write(&mut length).map_err(|_| NoMemory)?;
    let _aside = check(length.0)?;
    let mut text = Growing::default();
    text.0.try_reserve_exact(length.0)?;
    write(&mut text).map_err(|_| NoMemory)?;
    Ok(text.0)
}

/// Counts the bytes of a text and keeps nothing of it.
struct Length(usize);

impl fmt::Write for Length {
    fn write_str(&mut self, more: &str) -> fmt::Result {
        self.0 += more.len();
        Ok(())
    }
}

/// What `bytes` say as a text. What is no text in them is replaced by a sign that stands for
/// that.
pub fn text_of(bytes: Vec<u8>) -> Result<String, NoMemory> {
    String::from_utf8(bytes).or_else(|error| {
        text(|text| {
            error.as_bytes().utf8_chunks().try_for_each(|chunk| {
                text.write_str(chunk.valid())?;
                if chunk.invalid().is_empty() { Ok(()) } else { text.write_char(char::REPLACEMENT_CHARACTER) }
            })
        })
    })
}

/// Things in a row with a sign between them, for a line in the log. It is put together where it is
/// written, and needs no memory however many they are.
pub struct Joined<F>(pub &'static str, pub F);

impl<T: fmt::Display, I: Iterator<Item = T>, F: Fn() -> I> fmt::Display for Joined<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, thing) in (self.1)().enumerate() {
            if index != 0 {
                f.write_str(self.0)?;
            }
            write!(f, "{thing}")?;
        }
        Ok(())
    }
}
