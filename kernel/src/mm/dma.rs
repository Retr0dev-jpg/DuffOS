//! Memory that devices read and write by themselves (DMA).
//!
//! Such memory has to be physically contiguous, stay where it is, and lie at
//! an address the device can express. All RAM is identity mapped, so the
//! kernel reaches the buffer at its physical address.

use core::hint::black_box;
use core::sync::atomic::{Ordering, fence};

use super::memmap::PAGE_SIZE;
use super::phys;

/// Devices get memory below this address, which every DMA-capable device can
/// reach, whether it supports 64-bit addresses or not.
const DMA_LIMIT: u64 = 1 << 32;

/// A physically contiguous, zero-initialized buffer below 4 GiB.
///
/// The compiler cannot see what a device does to the buffer. All access
/// therefore goes through the copy methods, which hide the address from the
/// optimizer and are fenced, so that data written before a device is told to
/// look is really in memory, and data read afterwards really comes from it.
pub struct DmaBuffer {
    address: u64,
    pages: usize,
    /// Set when the frames must never be handed out again.
    abandoned: bool,
}

impl DmaBuffer {
    /// Allocates a buffer of at least `bytes` bytes.
    pub fn new(bytes: usize) -> Option<Self> {
        Self::aligned(bytes, PAGE_SIZE as usize)
    }

    /// Allocates a buffer of at least `bytes` bytes whose address is a
    /// multiple of `align_bytes`, for devices that cannot cross certain
    /// boundaries within one buffer.
    pub fn aligned(bytes: usize, align_bytes: usize) -> Option<Self> {
        let pages = bytes.div_ceil(PAGE_SIZE as usize).max(1);
        let align_frames = align_bytes.div_ceil(PAGE_SIZE as usize).max(1);
        let address = phys::alloc_contiguous(pages, align_frames, DMA_LIMIT)?;
        let buffer = Self {
            address,
            pages,
            abandoned: false,
        };
        // SAFETY: the frames were just allocated, so nothing else refers to
        // them, and all RAM is identity mapped and writable.
        unsafe { core::ptr::write_bytes(buffer.pointer(), 0, buffer.len()) };
        Some(buffer)
    }

    /// The physical address to give to the device.
    pub fn phys(&self) -> u64 {
        self.address
    }

    /// Size of the buffer in bytes.
    pub fn len(&self) -> usize {
        self.pages * PAGE_SIZE as usize
    }

    fn pointer(&self) -> *mut u8 {
        black_box(self.address) as *mut u8
    }

    #[track_caller]
    fn check(&self, offset: usize, len: usize) {
        assert!(
            offset.checked_add(len).is_some_and(|end| end <= self.len()),
            "access outside of a DMA buffer"
        );
    }

    /// Copies `data` into the buffer at `offset`.
    #[track_caller]
    pub fn write(&mut self, offset: usize, data: &[u8]) {
        self.check(offset, data.len());
        // SAFETY: the range was checked against the buffer, which this
        // object owns; `data` cannot overlap memory nothing else refers to.
        unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), self.pointer().add(offset), data.len()) };
        fence(Ordering::SeqCst);
    }

    /// Writes a word of 32 bits at `offset`, which is a multiple of four, in
    /// one piece: a device that reads it at this moment finds either what was
    /// there or `word`, and everything written before.
    #[track_caller]
    pub fn write_word(&mut self, offset: usize, word: u32) {
        self.check(offset, size_of::<u32>());
        assert!(offset.is_multiple_of(size_of::<u32>()), "a word of a DMA buffer is not where one can be");
        // SAFETY: as in `write`; the buffer begins at a page, so the word is
        // aligned. The access is volatile, for the compiler to leave it whole.
        unsafe { self.pointer().add(offset).cast::<u32>().write_volatile(word.to_le()) };
        fence(Ordering::SeqCst);
    }

    /// Fills `len` bytes at `offset` with zeros.
    #[track_caller]
    pub fn clear(&mut self, offset: usize, len: usize) {
        self.check(offset, len);
        // SAFETY: as in `write`.
        unsafe { core::ptr::write_bytes(self.pointer().add(offset), 0, len) };
        fence(Ordering::SeqCst);
    }

    /// Copies from the buffer at `offset` into `data`.
    ///
    /// Takes `&mut self` although it only reads: a device may have written
    /// the buffer, and the exclusive borrow keeps the driver from handing it
    /// to a device while it is being read.
    #[track_caller]
    pub fn read(&mut self, offset: usize, data: &mut [u8]) {
        self.check(offset, data.len());
        fence(Ordering::SeqCst);
        // SAFETY: as in `write`.
        unsafe { core::ptr::copy_nonoverlapping(self.pointer().add(offset), data.as_mut_ptr(), data.len()) };
    }

    /// Hands the memory to somebody else, for a driver that ends before its device has let
    /// go of it. What is left here has no bytes.
    pub fn take(&mut self) -> Self {
        let rest = Self {
            address: self.address,
            pages: 0,
            abandoned: true,
        };
        core::mem::replace(self, rest)
    }

    /// Keeps the memory out of circulation for good, even after the buffer
    /// is dropped. For a driver whose device could not be stopped and may
    /// still write to the memory.
    pub fn abandon(&mut self) {
        self.abandoned = true;
    }
}

impl Drop for DmaBuffer {
    fn drop(&mut self) {
        if !self.abandoned {
            phys::free_frames(self.address, self.pages);
        }
    }
}
