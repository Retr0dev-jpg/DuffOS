//! The icons of DuffOS.
//!
//! Every icon is described by a few simple shapes (lines with round ends,
//! circles, rounded rectangles) and turned into pixels once, when the desktop
//! starts. An icon is a stack of layers; a layer is a shape in one colour,
//! either a colour of its own or the one the caller asks for, so the same
//! picture can be drawn in the colour of the text around it.
//!
//! The kernel has no floating-point numbers, so shapes are measured in whole
//! numbers: an icon is designed on a grid of 64 by 64 steps (a quarter of a
//! pixel at the size of 16 pixels), and each pixel is sampled at sixteen
//! points to make the edges smooth.

use alloc::vec::Vec;

use super::canvas::Canvas;
use crate::drivers::framebuffer::Color;
use crate::sync::InitCell;

/// The pictures there are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Folder,
    File,
    TextFile,
    Home,
    Documents,
    Pictures,
    Computer,
    Search,
    Close,
    Maximize,
    Restore,
    Minimize,
    Notepad,
    Terminal,
    Power,
    Restart,
    Back,
    Up,
    Plus,
    ChevronRight,
    ChevronDown,
    ChevronUp,
    Info,
    Warning,
    Logo,
    /// The computer, in colours: for the desktop.
    Monitor,
    /// The folder of the user, and the one for documents: for the desktop.
    HomeFolder,
    DocumentsFolder,
    /// The Settings program.
    Gear,
    /// The Task Manager.
    Activity,
    /// The taskbar, as a page of the settings.
    Taskbar,
    /// The mark of what is chosen.
    Check,
}

const ALL: [Icon; 32] = [
    Icon::Folder,
    Icon::File,
    Icon::TextFile,
    Icon::Home,
    Icon::Documents,
    Icon::Pictures,
    Icon::Computer,
    Icon::Search,
    Icon::Close,
    Icon::Maximize,
    Icon::Restore,
    Icon::Minimize,
    Icon::Notepad,
    Icon::Terminal,
    Icon::Power,
    Icon::Restart,
    Icon::Back,
    Icon::Up,
    Icon::Plus,
    Icon::ChevronRight,
    Icon::ChevronDown,
    Icon::ChevronUp,
    Icon::Info,
    Icon::Warning,
    Icon::Logo,
    Icon::Monitor,
    Icon::HomeFolder,
    Icon::DocumentsFolder,
    Icon::Gear,
    Icon::Activity,
    Icon::Taskbar,
    Icon::Check,
];

/// Side of a small icon in pixels: rows of lists and menus, buttons.
pub const SMALL: usize = 16;
/// Side of a large icon: the taskbar and the headings of dialogs.
pub const LARGE: usize = 20;
/// Side of the icons that stand on the desktop.
pub const HUGE: usize = 32;
const SIZES: [usize; 2] = [SMALL, LARGE];
/// The icons that are also drawn at the size for the desktop.
const HUGE_ICONS: [Icon; 9] = [
    Icon::Monitor,
    Icon::HomeFolder,
    Icon::DocumentsFolder,
    Icon::Notepad,
    Icon::Terminal,
    Icon::Gear,
    Icon::Activity,
    Icon::Folder,
    Icon::Logo,
];

/// What a layer is painted with.
#[derive(Clone, Copy)]
enum Paint {
    /// The colour the caller asks for.
    Tint,
    /// A colour of its own.
    Fixed(Color),
}

const AMBER_DARK: Color = Color::hex(0xDDA02A);
const AMBER: Color = Color::hex(0xF5C552);
const PAPER: Color = Color::hex(0xFFFFFF);
const PAPER_EDGE: Color = Color::hex(0x7C8C98);
const INK: Color = Color::hex(0x8FA1AD);
const BLUE: Color = Color::hex(0x2C6CB0);
const SLATE: Color = Color::hex(0x2F3E4B);
const WARNING: Color = Color::hex(0xD98B1F);
const GLASS: Color = Color::hex(0xBFDCF5);
const STEEL: Color = Color::hex(0x5B7083);
const GREEN: Color = Color::hex(0x2E8B6A);

/// Steps of the design grid per pixel of a 16-pixel icon.
const GRID: i64 = 4;
/// Finer units the shapes are measured in, per step of the design grid.
const FINE: i64 = 16;
/// Width of the lines most icons are drawn with, in steps.
const LINE: i64 = 6;

/// A point of a pixel that is being sampled, in fine units.
#[derive(Clone, Copy)]
struct At {
    x: i64,
    y: i64,
}

impl At {
    /// Inside the circle around `(cx, cy)`.
    fn disc(self, cx: i64, cy: i64, radius: i64) -> bool {
        let (dx, dy) = (self.x - cx * FINE, self.y - cy * FINE);
        dx * dx + dy * dy <= radius * radius * FINE * FINE
    }

    /// On the circle line around `(cx, cy)` that is `width` wide.
    fn ring(self, cx: i64, cy: i64, radius: i64, width: i64) -> bool {
        let (dx, dy) = (self.x - cx * FINE, self.y - cy * FINE);
        let distance = dx * dx + dy * dy;
        // Twice the radii, so that half a width stays a whole number.
        let outer = (2 * radius + width) * FINE;
        let inner = ((2 * radius - width) * FINE).max(0);
        4 * distance <= outer * outer && 4 * distance >= inner * inner
    }

    /// On the line from `(x0, y0)` to `(x1, y1)` that is `width` wide and
    /// has round ends.
    fn line(self, x0: i64, y0: i64, x1: i64, y1: i64, width: i64) -> bool {
        let (ax, ay) = (x0 * FINE, y0 * FINE);
        let (dx, dy) = (x1 * FINE - ax, y1 * FINE - ay);
        let (px, py) = (self.x - ax, self.y - ay);
        let along = px * dx + py * dy;
        let length = dx * dx + dy * dy;
        // Four times the squared radius, as above.
        let reach = width * width * FINE * FINE;
        if along <= 0 || length == 0 {
            4 * (px * px + py * py) <= reach
        } else if along >= length {
            let (qx, qy) = (px - dx, py - dy);
            4 * (qx * qx + qy * qy) <= reach
        } else {
            // The squared distance from the line is |p|² - along² / length.
            4 * ((px * px + py * py) * length - along * along) <= reach * length
        }
    }

    /// Inside the rectangle with rounded corners.
    fn block(self, x: i64, y: i64, w: i64, h: i64, radius: i64) -> bool {
        let (left, top, right, bottom) = (x * FINE, y * FINE, (x + w) * FINE, (y + h) * FINE);
        if self.x < left || self.x > right || self.y < top || self.y > bottom {
            return false;
        }
        let radius = radius * FINE;
        // The centre of the circle that rounds the nearest corner.
        let cx = self.x.clamp(left + radius, (right - radius).max(left + radius));
        let cy = self.y.clamp(top + radius, (bottom - radius).max(top + radius));
        let (dx, dy) = (self.x - cx, self.y - cy);
        dx * dx + dy * dy <= radius * radius
    }

    /// On the outline of the rectangle with rounded corners, `width` wide,
    /// lying just inside it.
    fn outline(self, x: i64, y: i64, w: i64, h: i64, radius: i64, width: i64) -> bool {
        self.block(x, y, w, h, radius)
            && !self.block(x + width, y + width, w - 2 * width, h - 2 * width, (radius - width).max(0))
    }

    /// The sheet of paper that the file icons share, with `width` to spare
    /// around it for the outline.
    fn sheet(self) -> bool {
        self.block(12, 4, 40, 56, 6)
    }

    fn sheet_outline(self) -> bool {
        self.outline(12, 4, 40, 56, 6, 5)
    }

    /// The lines of writing on a sheet.
    fn writing(self) -> bool {
        self.line(22, 20, 42, 20, 4) || self.line(22, 30, 42, 30, 4) || self.line(22, 40, 36, 40, 4)
    }

    /// The back and the front of a folder.
    fn folder_back(self) -> bool {
        self.block(4, 8, 26, 16, 5) || self.block(4, 14, 56, 40, 6)
    }

    fn folder_front(self) -> bool {
        self.block(4, 22, 56, 34, 6)
    }
}

impl Icon {
    /// The layers of the icon, from the bottom one up.
    fn layers(self) -> &'static [Paint] {
        use Paint::{Fixed, Tint};
        match self {
            Icon::Folder => &[Fixed(AMBER_DARK), Fixed(AMBER)],
            Icon::File => &[Fixed(PAPER), Fixed(PAPER_EDGE)],
            Icon::TextFile => &[Fixed(PAPER), Fixed(PAPER_EDGE), Fixed(INK)],
            Icon::Notepad => &[Fixed(PAPER), Fixed(BLUE), Fixed(INK)],
            Icon::Terminal => &[Fixed(SLATE), Fixed(PAPER)],
            Icon::Logo => &[Fixed(BLUE), Fixed(PAPER)],
            Icon::Warning => &[Fixed(WARNING)],
            Icon::Info => &[Fixed(BLUE)],
            Icon::Monitor => &[Fixed(SLATE), Fixed(GLASS)],
            Icon::HomeFolder | Icon::DocumentsFolder => &[Fixed(AMBER_DARK), Fixed(AMBER), Fixed(PAPER)],
            Icon::Gear => &[Fixed(STEEL)],
            Icon::Activity => &[Fixed(GREEN), Fixed(PAPER)],
            _ => &[Tint],
        }
    }

    /// Whether the point belongs to the given layer of the icon.
    fn covers(self, layer: usize, at: At) -> bool {
        match (self, layer) {
            (Icon::Folder | Icon::HomeFolder | Icon::DocumentsFolder, 0) => at.folder_back(),
            (Icon::Folder | Icon::HomeFolder | Icon::DocumentsFolder, 1) => at.folder_front(),
            (Icon::Folder, _) => false,
            // A small house on the folder.
            (Icon::HomeFolder, _) => {
                at.line(21, 39, 32, 29, 4)
                    || at.line(32, 29, 43, 39, 4)
                    || at.line(25, 39, 25, 49, 4)
                    || at.line(25, 49, 39, 49, 4)
                    || at.line(39, 49, 39, 39, 4)
            }
            // Lines of writing on the folder.
            (Icon::DocumentsFolder, _) => {
                at.line(20, 32, 44, 32, 4) || at.line(20, 40, 44, 40, 4) || at.line(20, 48, 36, 48, 4)
            }

            (Icon::Monitor, 0) => {
                at.block(5, 8, 54, 38, 6) || at.line(32, 46, 32, 54, LINE) || at.line(20, 56, 44, 56, LINE)
            }
            (Icon::Monitor, _) => at.block(10, 13, 44, 28, 2),

            // A disc with eight teeth and a hole in the middle.
            (Icon::Gear, _) => {
                !at.disc(32, 32, 8)
                    && (at.disc(32, 32, 18)
                        || at.line(32, 9, 32, 55, 9)
                        || at.line(9, 32, 55, 32, 9)
                        || at.line(16, 16, 48, 48, 9)
                        || at.line(48, 16, 16, 48, 9))
            }

            // The line a heart monitor draws.
            (Icon::Activity, 0) => at.block(4, 6, 56, 52, 10),
            (Icon::Activity, _) => {
                at.line(12, 34, 22, 34, 5)
                    || at.line(22, 34, 28, 20, 5)
                    || at.line(28, 20, 36, 46, 5)
                    || at.line(36, 46, 42, 34, 5)
                    || at.line(42, 34, 52, 34, 5)
            }

            (Icon::Taskbar, _) => at.outline(6, 10, 52, 44, 6, 5) || at.block(6, 40, 52, 14, 0),
            (Icon::Check, _) => at.line(14, 33, 26, 45, LINE) || at.line(26, 45, 50, 19, LINE),

            (Icon::File | Icon::TextFile, 0) => at.sheet(),
            (Icon::File | Icon::TextFile, 1) => at.sheet_outline(),
            (Icon::File, _) => false,
            (Icon::TextFile, _) => at.writing(),

            (Icon::Notepad, 0) => at.sheet(),
            (Icon::Notepad, 1) => at.sheet_outline() || (at.sheet() && at.y <= 15 * FINE),
            (Icon::Notepad, _) => at.line(22, 26, 42, 26, 4) || at.line(22, 36, 42, 36, 4) || at.line(22, 46, 34, 46, 4),

            (Icon::Terminal, 0) => at.block(4, 8, 56, 48, 8),
            (Icon::Terminal, _) => {
                at.line(15, 23, 24, 32, 5) || at.line(24, 32, 15, 41, 5) || at.line(31, 42, 45, 42, 5)
            }

            (Icon::Logo, 0) => at.block(2, 2, 60, 60, 14),
            (Icon::Logo, _) => {
                at.line(23, 19, 23, 45, 7)
                    || at.line(23, 19, 30, 19, 7)
                    || at.line(23, 45, 30, 45, 7)
                    || (at.x >= 30 * FINE && at.ring(30, 32, 13, 7))
            }

            (Icon::Home, _) => {
                at.line(8, 32, 32, 10, LINE)
                    || at.line(32, 10, 56, 32, LINE)
                    || at.line(15, 30, 15, 54, LINE)
                    || at.line(15, 54, 49, 54, LINE)
                    || at.line(49, 54, 49, 30, LINE)
                    || at.outline(26, 38, 12, 16, 2, 5)
            }
            (Icon::Documents, _) => at.sheet_outline() || at.writing(),
            (Icon::Pictures, _) => {
                at.outline(6, 10, 52, 44, 6, 5)
                    || at.disc(21, 24, 5)
                    || at.line(11, 48, 26, 34, 5)
                    || at.line(26, 34, 35, 42, 5)
                    || at.line(35, 42, 43, 35, 5)
                    || at.line(43, 35, 53, 45, 5)
            }
            (Icon::Computer, _) => {
                at.outline(6, 8, 52, 36, 5, 5) || at.line(32, 44, 32, 54, LINE) || at.line(20, 55, 44, 55, LINE)
            }
            (Icon::Search, _) => at.ring(27, 27, 16, LINE) || at.line(39, 39, 54, 54, LINE),

            (Icon::Close, _) => at.line(17, 17, 47, 47, 5) || at.line(47, 17, 17, 47, 5),
            (Icon::Maximize, _) => at.outline(15, 15, 34, 34, 4, 5),
            (Icon::Restore, _) => {
                at.outline(13, 22, 29, 29, 4, 5)
                    || at.line(24, 15, 46, 15, 5)
                    || at.line(49, 18, 49, 40, 5)
                    || (at.ring(45, 19, 4, 5) && at.x >= 45 * FINE && at.y <= 19 * FINE)
            }
            (Icon::Minimize, _) => at.line(16, 33, 48, 33, 5),

            (Icon::Power, _) => {
                at.line(32, 8, 32, 30, LINE)
                    || (at.ring(32, 34, 19, LINE) && !(at.y < 24 * FINE && (at.x - 32 * FINE).abs() < 11 * FINE))
            }
            (Icon::Restart, _) => {
                (at.ring(32, 33, 18, LINE) && !(at.x > 32 * FINE && at.y < 33 * FINE))
                    || at.line(36, 15, 27, 7, LINE)
                    || at.line(36, 15, 27, 24, LINE)
                    || at.line(32, 15, 36, 15, LINE)
            }
            (Icon::Back, _) => {
                at.line(50, 32, 14, 32, LINE) || at.line(14, 32, 28, 18, LINE) || at.line(14, 32, 28, 46, LINE)
            }
            (Icon::Up, _) => {
                at.line(32, 50, 32, 14, LINE) || at.line(32, 14, 18, 28, LINE) || at.line(32, 14, 46, 28, LINE)
            }
            (Icon::Plus, _) => at.line(32, 15, 32, 49, LINE) || at.line(15, 32, 49, 32, LINE),
            (Icon::ChevronRight, _) => at.line(26, 19, 39, 32, 5) || at.line(39, 32, 26, 45, 5),
            (Icon::ChevronDown, _) => at.line(19, 26, 32, 39, 5) || at.line(32, 39, 45, 26, 5),
            (Icon::ChevronUp, _) => at.line(19, 38, 32, 25, 5) || at.line(32, 25, 45, 38, 5),

            (Icon::Info, _) => at.ring(32, 32, 25, 5) || at.disc(32, 20, 4) || at.line(32, 30, 32, 46, LINE),
            (Icon::Warning, _) => {
                at.line(32, 8, 6, 54, LINE)
                    || at.line(6, 54, 58, 54, LINE)
                    || at.line(58, 54, 32, 8, LINE)
                    || at.line(32, 25, 32, 38, LINE)
                    || at.disc(32, 46, 4)
            }
        }
    }

    /// Turns the layers of the icon into coverage values for a square of
    /// `size` pixels.
    fn rasterize(self, size: usize) -> Vec<(Paint, Vec<u8>)> {
        let mut layers = Vec::new();
        for (index, &paint) in self.layers().iter().enumerate() {
            let mut mask = alloc::vec![0u8; size * size];
            for (pixel, coverage) in mask.iter_mut().enumerate() {
                let (px, py) = ((pixel % size) as i64, (pixel / size) as i64);
                let mut inside = 0u32;
                for sample in 0..16i64 {
                    // The centres of sixteen equal parts of the pixel, in
                    // eighths of a pixel, brought to the design grid.
                    let scale = |eighths: i64| eighths * 2 * GRID * FINE / size as i64;
                    let at = At {
                        x: scale(8 * px + 2 * (sample % 4) + 1),
                        y: scale(8 * py + 2 * (sample / 4) + 1),
                    };
                    inside += self.covers(index, at) as u32;
                }
                *coverage = (inside * 255 / 16) as u8;
            }
            layers.push((paint, mask));
        }
        layers
    }
}

/// An icon at one size.
struct Picture {
    icon: Icon,
    size: usize,
    layers: Vec<(Paint, Vec<u8>)>,
}

static PICTURES: InitCell<Vec<Picture>> = InitCell::new();

/// Draws every icon at every size once and keeps the pictures. Returns the
/// number of pictures there are.
pub fn init() -> usize {
    if PICTURES.get().is_none() {
        let mut pictures = Vec::new();
        for icon in ALL {
            for size in SIZES {
                pictures.push(Picture {
                    icon,
                    size,
                    layers: icon.rasterize(size),
                });
            }
        }
        for icon in HUGE_ICONS {
            pictures.push(Picture {
                icon,
                size: HUGE,
                layers: icon.rasterize(HUGE),
            });
        }
        // Two callers at once cannot happen during boot; a second set would
        // simply be dropped.
        let _ = PICTURES.set(pictures);
    }
    PICTURES.get().map_or(0, Vec::len)
}

/// Draws an icon with its top-left corner at `(x, y)`. `tint` is the colour
/// of the icons that have none of their own.
pub fn draw(canvas: &mut Canvas<'_>, icon: Icon, size: usize, x: i32, y: i32, tint: Color) {
    let paint_layers = |canvas: &mut Canvas<'_>, layers: &[(Paint, Vec<u8>)]| {
        for (paint, mask) in layers {
            let color = match paint {
                Paint::Tint => tint,
                Paint::Fixed(color) => *color,
            };
            canvas.draw_mask(x, y, mask, size, color.to_native());
        }
    };
    let ready = PICTURES
        .get()
        .and_then(|pictures| pictures.iter().find(|picture| picture.icon == icon && picture.size == size));
    match ready {
        Some(picture) => paint_layers(canvas, &picture.layers),
        // A size nobody prepared: drawn on the spot.
        None => paint_layers(canvas, &icon.rasterize(size)),
    }
}
