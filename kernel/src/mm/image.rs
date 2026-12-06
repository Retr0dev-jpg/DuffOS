//! The kernel's own executable image.
//!
//! The firmware loads the kernel as a PE/COFF image and leaves its headers in
//! memory. Reading the section table from there tells the kernel exactly
//! where its code, read-only data and writable data are, which is what the
//! paging code needs to map each of them with the right permissions.

use core::fmt;

use crate::boot::ImageInfo;
use crate::sync::InitCell;

/// Maximum number of sections recorded.
const MAX_SECTIONS: usize = 16;

const SECTION_EXECUTE: u32 = 0x2000_0000;
const SECTION_WRITE: u32 = 0x8000_0000;

/// One section of the loaded image.
#[derive(Clone, Copy, Debug)]
pub struct Section {
    name: [u8; 8],
    /// Address of the first byte in memory.
    pub start: u64,
    /// Size in memory.
    pub size: u64,
    pub writable: bool,
    pub executable: bool,
}

impl Section {
    /// Section name, e.g. `.text`.
    pub fn name(&self) -> &str {
        let len = self.name.iter().position(|&b| b == 0).unwrap_or(8);
        core::str::from_utf8(&self.name[..len]).unwrap_or("?")
    }
}

/// The loaded kernel image and its sections.
pub struct KernelImage {
    pub base: u64,
    pub size: u64,
    sections: [Section; MAX_SECTIONS],
    section_count: usize,
}

impl KernelImage {
    /// The sections listed in the image headers.
    pub fn sections(&self) -> &[Section] {
        &self.sections[..self.section_count]
    }

    /// Returns the offset of `address` from the image base if it lies inside
    /// the image.
    pub fn offset_of(&self, address: u64) -> Option<u64> {
        (address >= self.base && address - self.base < self.size).then(|| address - self.base)
    }
}

/// Why the image headers could not be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageError {
    /// The image is too small or a header points outside of it.
    Truncated,
    /// The DOS or PE signature is missing.
    BadSignature,
    /// [`init`] was called twice.
    AlreadyInitialized,
}

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ImageError::Truncated => "image headers are truncated",
            ImageError::BadSignature => "image has no valid PE signature",
            ImageError::AlreadyInitialized => "already initialized",
        })
    }
}

static IMAGE: InitCell<KernelImage> = InitCell::new();

fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(offset..offset + 2)?.try_into().ok()?))
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(offset..offset + 4)?.try_into().ok()?))
}

fn parse(info: ImageInfo, headers: &[u8]) -> Result<KernelImage, ImageError> {
    if headers.get(0..2) != Some(b"MZ") {
        return Err(ImageError::BadSignature);
    }
    let pe = read_u32(headers, 0x3C).ok_or(ImageError::Truncated)? as usize;
    if headers.get(pe..pe.saturating_add(4)) != Some(b"PE\0\0") {
        return Err(ImageError::BadSignature);
    }
    let coff = pe + 4;
    let count = read_u16(headers, coff + 2).ok_or(ImageError::Truncated)? as usize;
    let optional_size = read_u16(headers, coff + 16).ok_or(ImageError::Truncated)? as usize;
    let table = coff + 20 + optional_size;

    let mut image = KernelImage {
        base: info.base,
        size: info.size,
        sections: [Section {
            name: [0; 8],
            start: 0,
            size: 0,
            writable: false,
            executable: false,
        }; MAX_SECTIONS],
        section_count: 0,
    };
    for index in 0..count.min(MAX_SECTIONS) {
        let entry = table + index * 40;
        let raw = headers.get(entry..entry + 40).ok_or(ImageError::Truncated)?;
        let virtual_size = read_u32(raw, 8).ok_or(ImageError::Truncated)? as u64;
        let virtual_address = read_u32(raw, 12).ok_or(ImageError::Truncated)? as u64;
        let characteristics = read_u32(raw, 36).ok_or(ImageError::Truncated)?;
        if virtual_address.saturating_add(virtual_size) > info.size {
            return Err(ImageError::Truncated);
        }
        let mut name = [0u8; 8];
        name.copy_from_slice(&raw[0..8]);
        image.sections[image.section_count] = Section {
            name,
            start: info.base + virtual_address,
            size: virtual_size,
            writable: characteristics & SECTION_WRITE != 0,
            executable: characteristics & SECTION_EXECUTE != 0,
        };
        image.section_count += 1;
    }
    Ok(image)
}

/// Parses the headers of the loaded kernel image.
pub fn init(info: ImageInfo) -> Result<&'static KernelImage, ImageError> {
    let header_len = info.size.min(4096) as usize;
    if info.base == 0 || header_len < 0x40 {
        return Err(ImageError::Truncated);
    }
    // SAFETY: the firmware reported that the image, including its headers,
    // occupies `size` bytes at `base`. The memory is identity mapped and the
    // headers are never written.
    let headers = unsafe { core::slice::from_raw_parts(info.base as *const u8, header_len) };
    let image = parse(info, headers)?;
    IMAGE.set(image).map_err(|_| ImageError::AlreadyInitialized)?;
    IMAGE.get().ok_or(ImageError::AlreadyInitialized)
}

/// The kernel image, once [`init`] has succeeded.
pub fn get() -> Option<&'static KernelImage> {
    IMAGE.get()
}
