//! Colours, and what a pixel of the screen is made of.
//!
//! The screen has 32 bits per pixel; where red, green and blue lie in them
//! is the firmware's choice ([`PixelLayout`]). Everything that is drawn is
//! drawn in that layout from the start, so that showing it is a plain copy.
//!
//! Most colours are roles ([`crate::theme`]): which red, green and blue they
//! are is known when they become a pixel, or are mixed with another colour.

use core::sync::atomic::{AtomicU64, Ordering};

use crate::theme::{self, Role};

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

    /// The layout as one number, as a program is told it.
    pub const fn pack(self) -> u64 {
        (self.red_shift as u64)
            | (self.red_bits as u64) << 8
            | (self.green_shift as u64) << 16
            | (self.green_bits as u64) << 24
            | (self.blue_shift as u64) << 32
            | (self.blue_bits as u64) << 40
    }

    /// The layout out of the number [`PixelLayout::pack`] made.
    pub const fn unpack(value: u64) -> Self {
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
            role: PLAIN,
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
        let color = color.now();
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

/// The layout of the screen, packed. Blue, green, red until somebody says
/// otherwise, so that turning a colour into a pixel is always defined.
static LAYOUT: AtomicU64 = AtomicU64::new(PixelLayout::BGR.pack());

/// Says how the pixels of the screen are laid out. Once, before anything
/// is drawn: by the kernel for the framebuffer it found, by a program with
/// what the kernel told it.
pub fn set_layout(layout: PixelLayout) {
    LAYOUT.store(layout.pack(), Ordering::Release);
}

/// How the pixels of the screen are laid out.
pub fn layout() -> PixelLayout {
    PixelLayout::unpack(LAYOUT.load(Ordering::Relaxed))
}

/// The role of a colour that has none.
const PLAIN: u8 = 0;

/// A colour in 8-bit-per-channel RGB, independent of the framebuffer format;
/// or a role of the look, which is one colour or another as the user has
/// chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color {
    /// The colour. For a role, the one it has in the light theme.
    r: u8,
    g: u8,
    b: u8,
    /// The place of the role in a palette, counted from 1, or [`PLAIN`].
    role: u8,
}

impl Color {
    /// Creates a colour from a `0xRRGGBB` literal.
    pub const fn hex(value: u32) -> Self {
        Self {
            r: (value >> 16) as u8,
            g: (value >> 8) as u8,
            b: value as u8,
            role: PLAIN,
        }
    }

    /// The colour of a role, `light` being what it is in the light theme.
    pub(crate) const fn of(role: Role, light: u32) -> Self {
        Self { role: role as u8 + 1, ..Self::hex(light) }
    }

    /// The place of the role in a palette, if the colour is one.
    pub(crate) fn place(self) -> Option<usize> {
        usize::from(self.role).checked_sub(1)
    }

    /// What the colour is at this moment: for a role, what the palette in use
    /// says, and from then on no role any more.
    pub fn now(self) -> Color {
        match self.place() {
            Some(place) => Color::hex(theme::in_use(place)),
            None => self,
        }
    }

    /// Red, green and blue, as they are at this moment.
    pub fn rgb(self) -> (u8, u8, u8) {
        let Color { r, g, b, .. } = self.now();
        (r, g, b)
    }

    /// Linear blend from `self` (at `alpha == 0`) to `other` (at `alpha == 255`).
    pub fn blend(self, other: Color, alpha: u8) -> Color {
        fn mix(from: u8, to: u8, alpha: u8) -> u8 {
            let from = from as u32;
            let to = to as u32;
            let alpha = alpha as u32;
            ((from * (255 - alpha) + to * alpha + 127) / 255) as u8
        }
        let (from, to) = (self.now(), other.now());
        Color {
            r: mix(from.r, to.r, alpha),
            g: mix(from.g, to.g, alpha),
            b: mix(from.b, to.b, alpha),
            role: PLAIN,
        }
    }

    /// Converts the colour to the framebuffer's native pixel value.
    pub fn to_native(self) -> u32 {
        layout().encode(self)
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
        let layout = layout();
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
            _ if self.bytewise => Share::of(above, alpha).over(below),
            _ => self.layout.encode(
                self.layout
                    .decode(below)
                    .blend(self.layout.decode(above), alpha),
            ),
        }
    }

    /// Lays one colour with one opacity over a row of pixels.
    pub fn blend_row(&self, row: &mut [u32], above: u32, alpha: u8) {
        if self.bytewise && !matches!(alpha, 0 | 255) {
            let share = Share::of(above, alpha);
            row.iter_mut().for_each(|pixel| *pixel = share.over(*pixel));
        } else {
            row.iter_mut().for_each(|pixel| *pixel = self.blend(*pixel, above, alpha));
        }
    }
}

/// What a colour with some opacity brings to every pixel it is laid over, where each channel is
/// a whole byte: worked out once, two channels at a time.
#[derive(Clone, Copy)]
struct Share {
    /// The channels in the first and the third byte of a pixel, and those in the other two.
    even: u32,
    odd: u32,
    /// How much is left of what is below, of 256.
    rest: u32,
}

/// The first and the third byte of a pixel.
const EVEN: u32 = 0x00FF_00FF;

impl Share {
    #[inline]
    fn of(above: u32, alpha: u8) -> Self {
        // Opacity on a scale of 0 to 256, so that the division is a shift.
        let alpha = u32::from(alpha) + (u32::from(alpha) >> 7);
        Self {
            even: (above & EVEN).wrapping_mul(alpha),
            odd: ((above >> 8) & EVEN).wrapping_mul(alpha),
            rest: 256 - alpha,
        }
    }

    /// The two parts of a channel are 255 times 256 together at most, which is 16 bits. So
    /// nothing here goes beyond what a number holds, and it need not be looked at for every
    /// pixel.
    #[inline]
    fn over(self, below: u32) -> u32 {
        let even = (below & EVEN).wrapping_mul(self.rest).wrapping_add(self.even) >> 8;
        let odd = ((below >> 8) & EVEN).wrapping_mul(self.rest).wrapping_add(self.odd);
        (even & EVEN) | (odd & !EVEN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_laid_over_like_each_of_its_pixels() {
        let ten_bits = PixelLayout { red_shift: 20, red_bits: 10, green_shift: 10, green_bits: 10, blue_shift: 0, blue_bits: 10 };
        for layout in [PixelLayout::BGR, PixelLayout::RGB, ten_bits] {
            let blender = Blender { layout, bytewise: layout.is_bytewise() };
            let below: [u32; 64] = core::array::from_fn(|at| (at as u32).wrapping_mul(0x9E37_79B9));
            for alpha in 0..=255 {
                for above in [0, u32::MAX, 0x1234_5678, 0x00FF_00FF, 0xFF00_FF00] {
                    let mut row = below;
                    blender.blend_row(&mut row, above, alpha);
                    assert_eq!(row, below.map(|below| blender.blend(below, above, alpha)), "{layout:?} {alpha}");
                }
            }
        }
    }

    #[test]
    fn what_is_mixed_lies_between_the_two() {
        let blender = Blender { layout: PixelLayout::BGR, bytewise: true };
        assert_eq!(blender.blend(0xFFFF_FFFF, 0, 128), 0x7E7E_7E7E);
        assert_eq!(blender.blend(0x0010_2030, 0x0010_2030, 77), 0x0010_2030);
        for alpha in 0..=255 {
            // The way it was written until it was worked out once for a whole row.
            let (below, above): (u32, u32) = (0xFFFE_0180, 0x00FF_FF7F);
            let share = u32::from(alpha) + (u32::from(alpha) >> 7);
            let even = ((below & EVEN) * (256 - share) + (above & EVEN) * share) >> 8;
            let odd = ((below >> 8) & EVEN) * (256 - share) + ((above >> 8) & EVEN) * share;
            let mixed = if alpha == 0 { below } else if alpha == 255 { above } else { (even & EVEN) | (odd & !EVEN) };
            assert_eq!(blender.blend(below, above, alpha), mixed);
        }
    }
}
