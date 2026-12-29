//! Linear framebuffer description and colour handling.
//!
//! The framebuffer is set up by the UEFI Graphics Output Protocol before boot
//! services are exited. Afterwards it is plain memory: 32 bits per pixel,
//! `stride` pixels per scan line. This module records where it is and how a
//! pixel is laid out; drawing is done by [`crate::gui::canvas`].
//!
//! It becomes another one when a driver gives the screen another size
//! ([`super::screen`]). Everybody who draws asks for it anew after that. The
//! numbers are read without a lock, since the screen for a panic needs them too,
//! whatever the processor was doing that it came to.

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering, fence};

pub use duffos_gfx::color::{Color, PixelLayout};

use crate::arch::cpu::{self, IrqGuard};
use crate::sync::InitCell;

/// Everything the kernel knows about the framebuffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

/// The numbers of the framebuffer in use, in the order of the fields.
static NUMBERS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
/// Goes up before the numbers are written and again after it: odd meanwhile, and zero until
/// there is a framebuffer.
static VERSION: AtomicU32 = AtomicU32::new(0);
/// The layout stays the same for good.
static LAYOUT: InitCell<PixelLayout> = InitCell::new();
/// Whether a driver is giving the screen another size: until that is over nobody can
/// say what the display adapter makes of what is written to its memory.
static CHANGES: AtomicBool = AtomicBool::new(false);

/// Records the framebuffer found at boot. Later calls are ignored. From
/// here on colours are turned into pixels the way this framebuffer lays
/// them out; until then blue, green, red is assumed.
pub fn register(info: FramebufferInfo) {
    if LAYOUT.set(info.layout).is_ok() {
        duffos_gfx::color::set_layout(info.layout);
        write(info);
    }
}

fn write(info: FramebufferInfo) {
    // A reader waits for the end, also one in the handler of an interrupt.
    let _masked = IrqGuard::new();
    VERSION.fetch_add(1, Ordering::AcqRel);
    let numbers = [info.base, info.size as u64, info.width as u64, info.height as u64, info.stride as u64];
    for (place, number) in NUMBERS.iter().zip(numbers) {
        place.store(number, Ordering::Release);
    }
    VERSION.fetch_add(1, Ordering::Release);
}

/// Returns the framebuffer, if one was found at boot.
pub fn info() -> Option<FramebufferInfo> {
    let layout = *LAYOUT.get()?;
    loop {
        let version = VERSION.load(Ordering::Acquire);
        let numbers = [0, 1, 2, 3, 4].map(|index: usize| NUMBERS[index].load(Ordering::Relaxed));
        fence(Ordering::Acquire);
        if version == 0 {
            return None;
        }
        if version.is_multiple_of(2) && VERSION.load(Ordering::Relaxed) == version {
            let [base, size, width, height, stride] = numbers;
            let [size, width, height, stride] = [size, width, height, stride].map(|number| number as usize);
            return Some(FramebufferInfo { base, size, width, height, stride, layout });
        }
        cpu::pause();
    }
}

/// The framebuffer for the screen of a panic, when the other processors have stopped: `None`
/// also if one of them was giving the screen another size.
pub fn after_panic() -> Option<FramebufferInfo> {
    if CHANGES.load(Ordering::Acquire) { None } else { info() }
}

/// Before a driver tells the display adapter anything about another size.
pub fn begin_change() {
    CHANGES.store(true, Ordering::SeqCst);
}

/// After it: the framebuffer that is there now.
pub fn end_change(info: FramebufferInfo) {
    write(info);
    CHANGES.store(false, Ordering::SeqCst);
}
