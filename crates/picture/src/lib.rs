//! Pictures in files: PNG, JPEG, BMP and GIF.
//!
//! [`probe`] says what a file is and how large the picture in it, [`decode`]
//! reads the picture, [`decode_to_fit`] a photograph as large as there is memory for,
//! and [`Animation`] the pictures of a GIF that moves. [`to_png`] writes one.
//!
//! ```
//! use duffos_picture::{Format, Size, decode, probe};
//!
//! // Two pixels, the smallest way to write them.
//! let file = b"BM\x3E\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0\x02\0\0\0\x01\0\0\0\x01\0\x18\0\0\0\0\0\
//!     \0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\xFF\x80\0\0\x80\xFF\0\0";
//! let (format, size) = probe(file).unwrap();
//! assert_eq!((format, size), (Format::Bmp, Size { width: 2, height: 1 }));
//! let picture = decode(file, Size { width: 4000, height: 4000 }).unwrap();
//! assert_eq!(picture.pixels, [0xFF00_80FF, 0xFFFF_8000]);
//! ```
//!
//! A picture comes from anywhere, and what the file says about it may be a mistake
//! or a trap:
//!
//! * The caller says how large a picture may be, and one that is larger is an error
//!   before any memory is asked for. A picture takes four bytes for each pixel,
//!   and reading it takes some more for a while; how much is said at [`decode`].
//!   If the computer does not have it, that is an error as well.
//! * A file that ends too early, or contradicts itself, is an error. It never
//!   ends the program, and it never keeps it busy without an end.
//! * What is not a part of the picture, such as descriptions and small copies
//!   of it, is not looked at. Of what cameras write about a photograph it is only
//!   how it has to be turned.
//!
//! A large photograph takes a while. A program that has a window to look after
//! reads it with [`decode_while`], which asks again and again whether to go on. When
//! the pictures of a GIF are to be seen is worked out by [`Play`].
//!
//! There is no floating point in it. Colours are taken as they are in the file:
//! profiles of colours are not followed.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod bmp;
mod chain;
mod gif;
mod jpeg;
mod memory;
mod play;
mod png;
mod turn;
mod watch;
mod write;

use alloc::vec::Vec;
use core::fmt;

use duffos_lang::t;

pub use gif::Animation;
pub use play::Play;
use watch::Watch;
pub use write::to_png;

/// A picture, row by row from the top.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// 0xAARRGGBB: how much the pixel covers what is behind it, and its colour. The
    /// colour is not multiplied with that.
    pub pixels: Vec<u32>,
}

impl Picture {
    pub fn size(&self) -> Size {
        Size { width: self.width, height: self.height }
    }
}

/// So many pixels across and down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

impl Size {
    /// How many there are together.
    pub fn pixels(self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }

    /// The size of a picture with its sides divided by `by`. What is over makes a pixel as well.
    pub fn divided(self, by: u32) -> Size {
        Size { width: self.width.div_ceil(by), height: self.height.div_ceil(by) }
    }

    /// Whether a picture can have this size at all.
    fn check(self) -> Result<(), PictureError> {
        if self.pixels() == 0 { Err(PictureError::Damaged(t!("it has no size"))) } else { Ok(()) }
    }

    /// Whether a picture of this size may be read.
    fn check_limit(self, limit: Size) -> Result<(), PictureError> {
        if self.width <= limit.width && self.height <= limit.height { Ok(()) } else { Err(PictureError::TooLarge(self)) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    Gif,
    Bmp,
}

impl Format {
    /// What the first bytes of a file say. The name of the file has no part in it:
    /// many a picture has the ending of another kind.
    fn of(bytes: &[u8]) -> Option<Self> {
        let formats = [(png::SIGNATURE, Format::Png), (jpeg::SIGNATURE, Format::Jpeg), (gif::SIGNATURE, Format::Gif), (bmp::SIGNATURE, Format::Bmp)];
        formats.into_iter().find(|(signature, _)| bytes.starts_with(signature)).map(|(_, format)| format)
    }
}

/// What a file is and how large the picture in it, as it will be shown. The first
/// 64 KiB of a file are enough for that, but for a photograph with very long
/// descriptions in front.
pub fn probe(bytes: &[u8]) -> Option<(Format, Size)> {
    let format = Format::of(bytes)?;
    let size = match format {
        Format::Png => png::size(bytes),
        Format::Jpeg => jpeg::size(bytes),
        Format::Gif => gif::size(bytes),
        Format::Bmp => bmp::size(bytes),
    };
    Some((format, size.ok()?))
}

/// By no more the sides of a photograph are divided. An eighth of 65,535 pixels, which is the most
/// a JPEG can have, are still more than a screen has.
const MOST_DIVIDED: u32 = 8;

/// Reads a picture; of a GIF that moves, the first one. A photograph is turned as
/// the camera was held.
///
/// It may have no side longer than that of `limit`. Whoever goes by the memory and
/// not by the sides asks [`probe`] first and gives the size it says.
///
/// Reading takes more memory than the picture has in the end, which is four bytes
/// for each pixel. In general that is not more than 300 KB and what 160 rows of
/// the picture have. Beside that a JPEG in several passes takes up to six bytes for
/// each pixel, or twelve if every pass has only one of the colours, and with four
/// colours a third more than that. A photograph that has to be turned to the side
/// is in memory twice while that is done.
pub fn decode(bytes: &[u8], limit: Size) -> Result<Picture, PictureError> {
    decode_while(bytes, limit, &mut || true)
}

/// Reads a picture as [`decode`] does, as long as whoever waits for it wants it.
///
/// `go_on` is called again and again while the picture is read, so that somebody
/// with a window can look after it in between. If it says no, that is the end, with
/// [`PictureError::Stopped`]. It is called after at most 4 KB of a PNG, a thousand
/// squares of a JPEG and 64 K pixels of the others: at a large photograph some
/// hundred times.
pub fn decode_while(bytes: &[u8], limit: Size, go_on: &mut dyn FnMut() -> bool) -> Result<Picture, PictureError> {
    let watch = &Watch::new(go_on);
    match Format::of(bytes) {
        Some(Format::Png) => png::decode(bytes, limit, watch),
        Some(Format::Jpeg) => jpeg::decode(bytes, limit, 1, watch).map(|(picture, _)| picture),
        Some(Format::Gif) => gif::decode(bytes, limit, watch),
        Some(Format::Bmp) => bmp::decode(bytes, limit, watch),
        None => Err(other_kind(bytes).map_or(PictureError::Unknown, PictureError::NotSupported)),
    }
}

/// Reads a picture as [`decode_while`] does, and a photograph in a smaller size if there is not
/// enough memory for all of it: every pixel is made of 2 by 2, of 4 by 4 or of 8 by 8. Says by
/// which number the sides were divided: 1, 2, 4 or 8.
///
/// `limit` is for what comes out. A smaller picture takes up to eight bytes more for each of its
/// own pixels while it is made. What a JPEG in several passes takes beside the picture is as much
/// at every size, because all of it is read before there is a picture.
pub fn decode_to_fit(bytes: &[u8], limit: Size, go_on: &mut dyn FnMut() -> bool) -> Result<(Picture, u32), PictureError> {
    if Format::of(bytes) == Some(Format::Jpeg) {
        return jpeg::decode(bytes, limit, MOST_DIVIDED, &Watch::new(go_on));
    }
    decode_while(bytes, limit, go_on).map(|picture| (picture, 1))
}

/// The name of a kind of picture that cannot be read here, so that nobody is told
/// that a photograph from a telephone is no picture.
fn other_kind(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*") {
        return Some("TIFF");
    }
    // A film without a film in it, and the kind it was made for.
    if bytes.get(4..8) == Some(b"ftyp") {
        return match bytes.get(8..12)? {
            b"heic" | b"heix" | b"heim" | b"heis" | b"hevc" | b"hevx" | b"mif1" | b"msf1" => Some("HEIC"),
            b"avif" | b"avis" => Some("AVIF"),
            _ => None,
        };
    }
    if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        return Some("WebP");
    }
    // A text, with or without what XML files begin with.
    let head = &bytes[..bytes.len().min(1024)];
    let is_text = head.trim_ascii_start().starts_with(b"<") || head.starts_with(b"\xEF\xBB\xBF<");
    if is_text && head.windows(5).any(|word| word == b"<svg " || word == b"<svg\n") { Some("SVG") } else { None }
}

/// Why a picture cannot be shown. The text reads on after "sunrise.png cannot be
/// shown: ".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PictureError {
    /// It is something else.
    Unknown,
    /// It is larger than the caller takes; this large.
    TooLarge(Size),
    /// It was cut off, or something in it is wrong; the words say what.
    Damaged(&'static str),
    /// It is a kind of picture that is not read here; the words say which.
    NotSupported(&'static str),
    /// There is not enough memory.
    NoMemory,
    /// Whoever wanted it does not want it any more.
    Stopped,
}

impl PictureError {
    /// What nearly everything comes to that was cut off.
    const ENDS: Self = PictureError::Damaged(t!("the data ends too early"));
    /// What a wrong bit in the middle comes to.
    const CONTRADICTS: Self = PictureError::Damaged(t!("the data contradicts itself"));
    const NO_PALETTE: Self = PictureError::Damaged(t!("its palette is missing"));
}

impl fmt::Display for PictureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PictureError::Unknown => f.write_str("it is not a picture"),
            PictureError::TooLarge(size) => write!(f, "it is too large ({} x {} pixels)", size.width, size.height),
            PictureError::Damaged(why) => write!(f, "it is damaged ({why})"),
            PictureError::NotSupported(what) => write!(f, "this kind of file is not read here ({what})"),
            PictureError::NoMemory => f.write_str("there is not enough memory for it"),
            PictureError::Stopped => f.write_str("nobody waits for it any more"),
        }
    }
}
