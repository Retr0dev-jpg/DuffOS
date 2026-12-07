//! Linear framebuffer description and colour handling.
//!
//! The framebuffer is set up by the UEFI Graphics Output Protocol before boot
//! services are exited. Afterwards it is plain memory: 32 bits per pixel,
//! `stride` pixels per scan line. This module records where it is and how a
//! pixel is laid out; drawing is done by [`crate::gui::canvas`].

pub use duffos_gfx::color::{Color, PixelLayout};

use crate::sync::InitCell;

/// Everything the kernel knows about the framebuffer.
#[derive(Clone, Copy, Debug)]
pub struct FramebufferInfo {
    /// Physical (and, in the identity map, virtual) address of the first pixel.
    pub base: u64,
    /// Size of the framebuffer memory in bytes.
    pub size: usize,
    /// Visible width in pixels.
    pub width: usize,
    /// Visible height in pixels.
    pub height: usize,
    /// Pixels per scan line (may exceed `width`).
    pub stride: usize,
    /// Channel layout of a pixel.
    pub layout: PixelLayout,
}

static INFO: InitCell<FramebufferInfo> = InitCell::new();

/// Records the framebuffer found at boot. Later calls are ignored. From
/// here on colours are turned into pixels the way this framebuffer lays
/// them out; until then blue, green, red is assumed.
pub fn register(info: FramebufferInfo) {
    if INFO.set(info).is_ok() {
        duffos_gfx::color::set_layout(info.layout);
    }
}

/// Returns the framebuffer, if one was found at boot.
pub fn info() -> Option<FramebufferInfo> {
    INFO.get().copied()
}

