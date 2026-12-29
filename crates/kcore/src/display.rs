//! Screen sizes: what a screen says about itself, and which of the sizes the
//! firmware offers the kernel takes.
//!
//! The firmware can only be asked for another size while it still runs the
//! machine, so its choice is made once, early in the boot, from three things:
//! the size the user chose in Settings, the size the screen names as its own
//! (in its EDID, the description every screen carries), and the sizes the
//! firmware offers. Later the size changes only on a display adapter that the
//! system has a driver for: [`crate::dispi`] and [`crate::svga`] know the
//! registers of two kinds, and say what came of it ([`Mode`], [`Trouble`]).

use core::fmt;

/// A screen size in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

impl Size {
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    /// Number of pixels.
    pub const fn area(self) -> u64 {
        self.width as u64 * self.height as u64
    }

    /// Whether a screen of this size shows all of `self`.
    pub const fn fits_in(self, other: Size) -> bool {
        self.width <= other.width && self.height <= other.height
    }

    /// Whether both sizes have the same proportion of width to height.
    pub const fn same_shape(self, other: Size) -> bool {
        self.width as u64 * other.height as u64 == self.height as u64 * other.width as u64
    }

    /// Reads a size written as `1280x800`.
    pub fn parse(text: &str) -> Option<Size> {
        let (width, height) = text.trim().split_once(['x', 'X'])?;
        let (width, height) = (width.trim().parse().ok()?, height.trim().parse().ok()?);
        (width > 0 && height > 0).then_some(Size { width, height })
    }
}

impl fmt::Display for Size {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}x{}", self.width, self.height)
    }
}

/// The smallest screen the desktop can work with.
pub const SMALLEST: Size = Size::new(640, 480);
/// The largest size that is taken without the user asking for it. Text has
/// one size, 8 by 16 pixels, and gets hard to read on anything finer.
pub const AUTOMATIC_LIMIT: Size = Size::new(1920, 1200);
/// The largest size that is taken when the screen says nothing about itself.
pub const DEFAULT_LIMIT: Size = Size::new(1280, 800);

/// Why an EDID does not tell the size of its screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdidError {
    /// Fewer than the 128 bytes of the first block.
    TooShort,
    /// It does not begin with the eight bytes every EDID begins with.
    NoHeader,
    /// The bytes of the first block do not add up to zero.
    Checksum,
    /// The place of the preferred timing holds something else.
    NoTiming,
}

impl fmt::Display for EdidError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            EdidError::TooShort => "it is shorter than 128 bytes",
            EdidError::NoHeader => "it does not begin like an EDID",
            EdidError::Checksum => "its checksum is wrong",
            EdidError::NoTiming => "it names no preferred timing",
        })
    }
}

/// Length of the first block of an EDID, the only one that is read.
const EDID_BLOCK: usize = 128;
const EDID_HEADER: [u8; 8] = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];
/// Where the first detailed timing is: the one the screen prefers.
const EDID_FIRST_TIMING: usize = 54;

/// The size a screen names as its own in its EDID: the active pixels of its
/// preferred timing.
pub fn preferred_size(edid: &[u8]) -> Result<Size, EdidError> {
    let block = edid.get(..EDID_BLOCK).ok_or(EdidError::TooShort)?;
    if block[..8] != EDID_HEADER {
        return Err(EdidError::NoHeader);
    }
    if block.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte)) != 0 {
        return Err(EdidError::Checksum);
    }
    let timing = &block[EDID_FIRST_TIMING..EDID_FIRST_TIMING + 18];
    // A pixel clock of zero marks a descriptor that is not a timing.
    if timing[0] == 0 && timing[1] == 0 {
        return Err(EdidError::NoTiming);
    }
    let width = timing[2] as u32 | ((timing[4] as u32 & 0xF0) << 4);
    let mut height = timing[5] as u32 | ((timing[7] as u32 & 0xF0) << 4);
    if timing[17] & 0x80 != 0 {
        // Interlaced: the number is that of one of the two fields.
        height *= 2;
    }
    if width == 0 || height == 0 {
        return Err(EdidError::NoTiming);
    }
    Ok(Size { width, height })
}

/// Why a size was taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The user chose it in Settings.
    Chosen,
    /// It is the size the screen names as its own.
    Native,
    /// The screen's own size is not offered or too fine for the text; this
    /// is the largest size offered that fits in it.
    NearNative,
    /// The screen says nothing about itself; this is the largest size
    /// offered up to the limit for that case.
    Default,
    /// Nothing offered is small enough for any of the above.
    Smallest,
}

/// The size to use, of those the firmware offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    /// Its place in the list of offered sizes.
    pub index: usize,
    pub size: Size,
    pub reason: Reason,
    /// The user chose a size that the firmware does not offer.
    pub chosen_missing: bool,
}

/// The largest size, by pixels and then by width, that `wanted` accepts.
fn largest(offered: &[Size], wanted: impl Fn(Size) -> bool) -> Option<(usize, Size)> {
    offered
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, size)| SMALLEST.fits_in(*size) && wanted(*size))
        .max_by_key(|(_, size)| (size.area(), size.width))
}

/// Picks one of the sizes the firmware offers.
///
/// `chosen` is the size from Settings, `native` the size the screen names
/// as its own. `default_limit` is the largest size to take when neither
/// decides. Sizes smaller than [`SMALLEST`] are never taken. Returns `None`
/// if nothing usable is offered.
pub fn choose(offered: &[Size], chosen: Option<Size>, native: Option<Size>, default_limit: Size) -> Option<Choice> {
    let pick = |(index, size): (usize, Size), reason| Choice {
        index,
        size,
        reason,
        chosen_missing: false,
    };
    let automatic = || {
        if let Some(native) = native.filter(|native| SMALLEST.fits_in(*native)) {
            let limit = Size::new(native.width.min(AUTOMATIC_LIMIT.width), native.height.min(AUTOMATIC_LIMIT.height));
            if native.fits_in(AUTOMATIC_LIMIT)
                && let Some(found) = largest(offered, |size| size == native)
            {
                return Some(pick(found, Reason::Native));
            }
            let near = largest(offered, |size| size.fits_in(limit) && size.same_shape(native))
                .or_else(|| largest(offered, |size| size.fits_in(limit)));
            if let Some(found) = near {
                return Some(pick(found, Reason::NearNative));
            }
        }
        if let Some(found) = largest(offered, |size| size.fits_in(default_limit)) {
            return Some(pick(found, Reason::Default));
        }
        // The smallest of what is left.
        offered
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, size)| SMALLEST.fits_in(*size))
            .min_by_key(|(_, size)| (size.area(), size.width))
            .map(|found| pick(found, Reason::Smallest))
    };
    match chosen {
        Some(chosen) => match largest(offered, |size| size == chosen) {
            Some(found) => Some(pick(found, Reason::Chosen)),
            None => automatic().map(|choice| Choice {
                chosen_missing: true,
                ..choice
            }),
        },
        None => automatic(),
    }
}

/// A picture as an adapter has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mode {
    pub size: Size,
    /// Where it begins, in bytes from the beginning of the memory.
    pub offset: u64,
    /// How many pixels a line has in memory, seen or not.
    pub line_pixels: u32,
}

impl Mode {
    /// The same, if all of it is within `memory` bytes.
    pub fn checked(self, memory: u64) -> Result<Self, Trouble> {
        let bytes = u64::from(self.line_pixels) * u64::from(self.size.height) * 4;
        let fits = self.line_pixels >= self.size.width
            && self.offset.is_multiple_of(4)
            && self.offset.checked_add(bytes).is_some_and(|end| end <= memory);
        if fits { Ok(self) } else { Err(Trouble::OutsideMemory) }
    }
}

/// Why an adapter does not have the size it was given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// It cannot have it, and was not asked.
    NotOffered,
    /// It does not switch on.
    StaysOff,
    /// It says that it has this size.
    OtherSize(Size),
    /// It lays the pixels out in another way.
    OtherPixels,
    /// It says that the picture is where it has no memory.
    OutsideMemory,
    /// It does not take the queue.
    NoQueue,
}

impl core::fmt::Display for Trouble {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Trouble::NotOffered => f.write_str("it does not offer that size"),
            Trouble::StaysOff => f.write_str("it does not switch on"),
            Trouble::OtherSize(size) => write!(f, "it says that it has {size}"),
            Trouble::OtherPixels => f.write_str("its pixels are laid out in another way"),
            Trouble::OutsideMemory => f.write_str("it says that the picture is outside of its memory"),
            Trouble::NoQueue => f.write_str("it does not take commands"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OFFERED: [Size; 8] = [
        Size::new(640, 480),
        Size::new(800, 600),
        Size::new(1024, 768),
        Size::new(1280, 720),
        Size::new(1280, 800),
        Size::new(1920, 1080),
        Size::new(1920, 1200),
        Size::new(2560, 1440),
    ];

    /// An EDID whose preferred timing has the given active pixels.
    fn edid(width: u32, height: u32, interlaced: bool) -> [u8; 128] {
        let mut block = [0u8; 128];
        block[..8].copy_from_slice(&EDID_HEADER);
        let timing = &mut block[54..72];
        timing[0] = 0x3A;
        timing[1] = 0x02;
        timing[2] = width as u8;
        timing[4] = ((width >> 4) & 0xF0) as u8;
        timing[5] = height as u8;
        timing[7] = ((height >> 4) & 0xF0) as u8;
        timing[17] = if interlaced { 0x80 } else { 0 };
        let sum = block.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
        block[127] = 0u8.wrapping_sub(sum);
        block
    }

    #[test]
    fn sizes_are_written_and_read() {
        assert_eq!(Size::parse("1280x800"), Some(Size::new(1280, 800)));
        assert_eq!(Size::parse(" 1920 X 1080 "), Some(Size::new(1920, 1080)));
        assert_eq!(Size::parse("1280"), None);
        assert_eq!(Size::parse("0x800"), None);
        assert_eq!(Size::parse("axb"), None);
        assert_eq!(Size::parse("-1x5"), None);
        let mut text = String::new();
        use core::fmt::Write;
        write!(text, "{}", Size::new(1024, 768)).unwrap();
        assert_eq!(text, "1024x768");
    }

    #[test]
    fn shapes_are_compared() {
        assert!(Size::new(1920, 1080).same_shape(Size::new(1280, 720)));
        assert!(!Size::new(1920, 1080).same_shape(Size::new(1280, 800)));
        assert!(Size::new(800, 600).fits_in(Size::new(800, 600)));
        assert!(!Size::new(801, 600).fits_in(Size::new(800, 600)));
    }

    #[test]
    fn edid_names_the_size() {
        assert_eq!(preferred_size(&edid(1920, 1080, false)), Ok(Size::new(1920, 1080)));
        assert_eq!(preferred_size(&edid(3840, 2160, false)), Ok(Size::new(3840, 2160)));
        assert_eq!(preferred_size(&edid(1920, 540, true)), Ok(Size::new(1920, 1080)));
        // Blocks that follow the first one are not looked at.
        let mut long = [0u8; 256];
        long[..128].copy_from_slice(&edid(1366, 768, false));
        assert_eq!(preferred_size(&long), Ok(Size::new(1366, 768)));
    }

    #[test]
    fn broken_edids_are_refused() {
        assert_eq!(preferred_size(&[0u8; 64]), Err(EdidError::TooShort));
        let mut block = edid(1920, 1080, false);
        block[3] = 0;
        assert_eq!(preferred_size(&block), Err(EdidError::NoHeader));
        let mut block = edid(1920, 1080, false);
        block[100] ^= 1;
        assert_eq!(preferred_size(&block), Err(EdidError::Checksum));
        let mut block = edid(1920, 1080, false);
        let sum = block[54].wrapping_add(block[55]);
        block[54] = 0;
        block[55] = 0;
        block[127] = block[127].wrapping_add(sum);
        assert_eq!(preferred_size(&block), Err(EdidError::NoTiming));
        assert_eq!(preferred_size(&edid(0, 1080, false)), Err(EdidError::NoTiming));
    }

    #[test]
    fn a_chosen_size_wins_if_it_is_offered() {
        let choice = choose(&OFFERED, Some(Size::new(1024, 768)), Some(Size::new(1920, 1080)), DEFAULT_LIMIT).unwrap();
        assert_eq!((choice.size, choice.reason, choice.chosen_missing), (Size::new(1024, 768), Reason::Chosen, false));
        assert_eq!(OFFERED[choice.index], choice.size);
        // Also one that would be too fine to be taken unasked.
        let choice = choose(&OFFERED, Some(Size::new(2560, 1440)), None, DEFAULT_LIMIT).unwrap();
        assert_eq!((choice.size, choice.reason), (Size::new(2560, 1440), Reason::Chosen));
    }

    #[test]
    fn a_chosen_size_that_is_not_offered_is_reported() {
        let choice = choose(&OFFERED, Some(Size::new(1600, 900)), None, DEFAULT_LIMIT).unwrap();
        assert_eq!((choice.size, choice.reason, choice.chosen_missing), (Size::new(1280, 800), Reason::Default, true));
    }

    #[test]
    fn the_screen_decides_when_it_can() {
        let choice = choose(&OFFERED, None, Some(Size::new(1920, 1080)), DEFAULT_LIMIT).unwrap();
        assert_eq!((choice.size, choice.reason), (Size::new(1920, 1080), Reason::Native));
        // Too fine: the largest of the same shape below the limit.
        let choice = choose(&OFFERED, None, Some(Size::new(2560, 1440)), DEFAULT_LIMIT).unwrap();
        assert_eq!((choice.size, choice.reason), (Size::new(1920, 1080), Reason::NearNative));
        let choice = choose(&OFFERED, None, Some(Size::new(3840, 2400)), DEFAULT_LIMIT).unwrap();
        assert_eq!((choice.size, choice.reason), (Size::new(1920, 1200), Reason::NearNative));
        // Not offered: the largest that fits in it, of its shape if there is one.
        let choice = choose(&OFFERED, None, Some(Size::new(1366, 768)), DEFAULT_LIMIT).unwrap();
        assert_eq!((choice.size, choice.reason), (Size::new(1280, 720), Reason::NearNative));
        let choice = choose(&OFFERED, None, Some(Size::new(1600, 900)), DEFAULT_LIMIT).unwrap();
        assert_eq!((choice.size, choice.reason), (Size::new(1280, 720), Reason::NearNative));
    }

    #[test]
    fn without_a_word_from_the_screen_the_old_rule_holds() {
        let choice = choose(&OFFERED, None, None, DEFAULT_LIMIT).unwrap();
        assert_eq!((choice.size, choice.reason), (Size::new(1280, 800), Reason::Default));
        let choice = choose(&OFFERED, None, None, SMALLEST).unwrap();
        assert_eq!((choice.size, choice.reason), (Size::new(640, 480), Reason::Default));
        // A screen that names a size below the smallest counts as silent.
        let choice = choose(&OFFERED, None, Some(Size::new(320, 200)), DEFAULT_LIMIT).unwrap();
        assert_eq!((choice.size, choice.reason), (Size::new(1280, 800), Reason::Default));
    }

    #[test]
    fn when_everything_is_too_large_the_smallest_is_taken() {
        let offered = [Size::new(3840, 2160), Size::new(2560, 1440), Size::new(320, 200)];
        let choice = choose(&offered, None, None, DEFAULT_LIMIT).unwrap();
        assert_eq!((choice.size, choice.reason, choice.index), (Size::new(2560, 1440), Reason::Smallest, 1));
        assert_eq!(choose(&[Size::new(320, 200)], None, None, DEFAULT_LIMIT), None);
        assert_eq!(choose(&[], Some(Size::new(800, 600)), None, DEFAULT_LIMIT), None);
    }
}
