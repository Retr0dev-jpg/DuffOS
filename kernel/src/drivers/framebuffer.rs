//! Linear framebuffer description and colour handling.
//!
//! The framebuffer is set up by the UEFI Graphics Output Protocol before boot
//! services are exited. Afterwards it is plain memory: 32 bits per pixel,
//! `stride` pixels per scan line. This module records where it is and how a
//! pixel is laid out; drawing is done by [`crate::gui::canvas`].

use core::sync::atomic::{AtomicU64, Ordering};

use crate::sync::InitCell;

/// Position and width of the colour channels inside a 32-bit pixel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelLayout {
    pub red_shift: u8,
    pub red_bits: u8,
    pub green_shift: u8,
    pub green_bits: u8,
    pub blue_shift: u8,
    pub blue_bits: u8,
}

impl PixelLayout {
    /// Blue in the lowest byte, then green, then red (UEFI `PixelBlueGreenRedReserved8BitPerColor`).
    pub const BGR: Self = Self {
        red_shift: 16,
        red_bits: 8,
        green_shift: 8,
        green_bits: 8,
        blue_shift: 0,
        blue_bits: 8,
    };

    /// Red in the lowest byte, then green, then blue (UEFI `PixelRedGreenBlueReserved8BitPerColor`).
    pub const RGB: Self = Self {
        red_shift: 0,
        red_bits: 8,
        green_shift: 8,
        green_bits: 8,
        blue_shift: 16,
        blue_bits: 8,
    };

    /// Builds a layout from per-channel bit masks. Returns `None` if a mask is
    /// empty or not contiguous.
    pub fn from_masks(red: u32, green: u32, blue: u32) -> Option<Self> {
        fn channel(mask: u32) -> Option<(u8, u8)> {
            if mask == 0 {
                return None;
            }
            let shift = mask.trailing_zeros();
            let bits = mask.count_ones();
            // A contiguous mask is all ones once shifted down to bit 0.
            let contiguous = (mask >> shift) as u64 == (1u64 << bits) - 1;
            contiguous.then_some((shift as u8, bits as u8))
        }
        let (red_shift, red_bits) = channel(red)?;
        let (green_shift, green_bits) = channel(green)?;
        let (blue_shift, blue_bits) = channel(blue)?;
        Some(Self {
            red_shift,
            red_bits,
            green_shift,
            green_bits,
            blue_shift,
            blue_bits,
        })
    }

    const fn pack(self) -> u64 {
        (self.red_shift as u64)
            | (self.red_bits as u64) << 8
            | (self.green_shift as u64) << 16
            | (self.green_bits as u64) << 24
            | (self.blue_shift as u64) << 32
            | (self.blue_bits as u64) << 40
    }

    const fn unpack(value: u64) -> Self {
        Self {
            red_shift: value as u8,
            red_bits: (value >> 8) as u8,
            green_shift: (value >> 16) as u8,
            green_bits: (value >> 24) as u8,
            blue_shift: (value >> 32) as u8,
            blue_bits: (value >> 40) as u8,
        }
    }

    /// Whether every channel is one whole byte, which lets two pixels be
    /// mixed two channels at a time.
    pub const fn is_bytewise(self) -> bool {
        self.red_bits == 8
            && self.green_bits == 8
            && self.blue_bits == 8
            && self.red_shift.is_multiple_of(8)
            && self.green_shift.is_multiple_of(8)
            && self.blue_shift.is_multiple_of(8)
    }

    /// The colour a native pixel value stands for.
    pub fn decode(self, pixel: u32) -> Color {
        fn take(pixel: u32, shift: u8, bits: u8) -> u8 {
            let value = pixel.checked_shr(shift as u32).unwrap_or(0);
            if bits >= 8 {
                (value >> (bits - 8).min(24)) as u8
            } else {
                ((value & ((1 << bits) - 1)) << (8 - bits)) as u8
            }
        }
        Color {
            r: take(pixel, self.red_shift, self.red_bits),
            g: take(pixel, self.green_shift, self.green_bits),
            b: take(pixel, self.blue_shift, self.blue_bits),
        }
    }

    /// The native pixel value of a colour.
    pub fn encode(self, color: Color) -> u32 {
        fn place(value: u8, shift: u8, bits: u8) -> u32 {
            let value = value as u32;
            let scaled = if bits >= 8 {
                value << (bits - 8).min(24)
            } else {
                value >> (8 - bits)
            };
            scaled.checked_shl(shift as u32).unwrap_or(0)
        }
        place(color.r, self.red_shift, self.red_bits)
            | place(color.g, self.green_shift, self.green_bits)
            | place(color.b, self.blue_shift, self.blue_bits)
    }

    /// Short human-readable name for the log.
    pub fn name(self) -> &'static str {
        if self == Self::BGR {
            "BGRX"
        } else if self == Self::RGB {
            "RGBX"
        } else {
            "bitmask"
        }
    }
}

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

/// The active pixel layout, packed. Defaults to BGR until a framebuffer is
/// registered so that colour conversion is always defined.
static LAYOUT: AtomicU64 = AtomicU64::new(PixelLayout::BGR.pack());

/// Records the framebuffer found at boot. Later calls are ignored.
pub fn register(info: FramebufferInfo) {
    if INFO.set(info).is_ok() {
        LAYOUT.store(info.layout.pack(), Ordering::Release);
    }
}

/// Returns the framebuffer, if one was found at boot.
pub fn info() -> Option<FramebufferInfo> {
    INFO.get().copied()
}

/// A colour in 8-bit-per-channel RGB, independent of the framebuffer format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    /// Creates a colour from a `0xRRGGBB` literal.
    pub const fn hex(value: u32) -> Self {
        Self {
            r: (value >> 16) as u8,
            g: (value >> 8) as u8,
            b: value as u8,
        }
    }

    /// Linear blend from `self` (at `alpha == 0`) to `other` (at `alpha == 255`).
    pub fn blend(self, other: Color, alpha: u8) -> Color {
        fn mix(from: u8, to: u8, alpha: u8) -> u8 {
            let from = from as u32;
            let to = to as u32;
            let alpha = alpha as u32;
            ((from * (255 - alpha) + to * alpha + 127) / 255) as u8
        }
        Color {
            r: mix(self.r, other.r, alpha),
            g: mix(self.g, other.g, alpha),
            b: mix(self.b, other.b, alpha),
        }
    }

    /// Converts the colour to the framebuffer's native pixel value.
    pub fn to_native(self) -> u32 {
        PixelLayout::unpack(LAYOUT.load(Ordering::Relaxed)).encode(self)
    }
}

/// Mixes native pixel values: what drawing something half transparent, or
/// the smooth edge of a shape, comes down to.
#[derive(Clone, Copy)]
pub struct Blender {
    layout: PixelLayout,
    bytewise: bool,
}

impl Blender {
    /// A blender for the pixel layout of the framebuffer.
    pub fn current() -> Self {
        let layout = PixelLayout::unpack(LAYOUT.load(Ordering::Relaxed));
        Self {
            layout,
            bytewise: layout.is_bytewise(),
        }
    }

    /// `above` laid over `below` with the given opacity: 0 leaves `below`
    /// as it is, 255 gives `above`.
    #[inline]
    pub fn blend(&self, below: u32, above: u32, alpha: u8) -> u32 {
        match alpha {
            0 => below,
            255 => above,
            _ if self.bytewise => {
                // Opacity on a scale of 0 to 256, so that the division is a shift.
                let alpha = alpha as u32 + (alpha as u32 >> 7);
                let rest = 256 - alpha;
                const LOW: u32 = 0x00FF_00FF;
                let even = ((below & LOW) * rest + (above & LOW) * alpha) >> 8;
                let odd = ((below >> 8) & LOW) * rest + ((above >> 8) & LOW) * alpha;
                (even & LOW) | (odd & !LOW)
            }
            _ => self
                .layout
                .encode(self.layout.decode(below).blend(self.layout.decode(above), alpha)),
        }
    }
}
