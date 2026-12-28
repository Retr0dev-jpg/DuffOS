//! The icons of DuffOS.
//!
//! Every icon is described by a few simple shapes (lines with round ends,
//! circles, rounded rectangles) and turned into pixels once: all of them
//! when the desktop starts ([`init`]), or each when it is first drawn, which
//! is how a program comes by the few it shows. An icon is a stack of layers;
//! a layer is a shape in one colour, either a colour of its own or the one
//! the caller asks for, so the same picture can be drawn in the colour of
//! the text around it. Colours of their own stay what they are in either
//! theme, but for the dark ones, which would not be seen in the dark theme:
//! those are roles of [`crate::theme`].
//!
//! There are no floating-point numbers here, so shapes are measured in whole
//! numbers: an icon is designed on a grid of 64 by 64 steps (a quarter of a
//! pixel at the size of 16 pixels), and each pixel is sampled at sixteen
//! points to make the edges smooth.
//!
//! # The icon of a program
//!
//! A program says in the note of its file which picture stands for it: by
//! the name of one of the pictures here (`icon = notepad`, see
//! [`Icon::name`]), or by describing one of its own with the same shapes
//! ([`Drawing`]), so that the file carries its picture with it:
//!
//! ```text
//! #2C6CB0 block 2 2 60 60 14; #FFFFFF ring 32 32 18 5, line 32 32 32 20 5, line 32 32 41 37 5
//! ```
//!
//! Layers stand one after the other, the bottom one first, with `;`
//! between them. A layer is a colour (`#RRGGBB`, or `tint` for the colour
//! of the text around the icon) and the shapes painted in it, with `,`
//! between them. A shape is a word and its measures in steps of the grid,
//! from 0 to 64:
//!
//! | Shape | Measures |
//! |---|---|
//! | `disc` | centre x, centre y, radius |
//! | `ring` | centre x, centre y, radius, width of the line |
//! | `line` | from x, from y, to x, to y, width (the ends are round) |
//! | `block` | left, top, width, height, radius of the corners |
//! | `outline` | left, top, width, height, radius of the corners, width of the line |
//!
//! A `-` in front of a shape takes what it covers away from what the
//! shapes before it in the same layer have painted (`disc 32 32 20, -disc
//! 32 32 8` is a disc with a hole).
//!
//! [`Icon::from_description`] reads either form. A drawing is kept from
//! then on and stands behind an [`Icon`] like every other picture.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::canvas::Canvas;
use crate::color::{Blender, Color};
use crate::once::InitCell;
use crate::theme;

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
    /// A program that names no picture of its own.
    Program,
    /// A package: a program to be installed.
    Package,
    /// The Recycle Bin.
    Bin,
    /// A shortcut; small, it is the mark on the picture of one.
    Shortcut,
    /// The Desktop: the program that draws the icons of the desktop.
    Desktop,
    /// The Recycle Bin with something in it.
    BinFull,
    /// Four squares: how things are shown. In lines of the colour of the
    /// text, like the five after it: for the items of a menu.
    Grid,
    /// An arrow up and an arrow down: the order of things.
    Sort,
    /// A board with a clip: what was copied, to be pasted.
    Clipboard,
    /// An arrow up and to the right: what leads somewhere else.
    Link,
    /// A folder, in lines.
    FolderOutline,
    /// The gear of the settings, in the colour of the text.
    Settings,
    /// Three machines on one cable: the network, and its sign in the
    /// taskbar while the computer has an address.
    Network,
    /// The same with a cross where one machine was: the cable is out.
    NetworkNoCable,
    /// The same with a dot there: the cable is in and there is no address.
    NetworkWaiting,
    /// The same, struck through: the computer has no adapter for it.
    NetworkNone,
    /// The Registry Editor: rows of names and values.
    Registry,
    /// Somebody who uses the computer, and everybody who does.
    User,
    Users,
    /// What is locked.
    Lock,
    /// A question about what somebody, or a program, may do.
    Shield,
    /// A password.
    Key,
    /// The pictures a user can have: a head in one of eight colours. See
    /// [`PEOPLE`].
    PersonBlue,
    PersonTeal,
    PersonGreen,
    PersonViolet,
    PersonRose,
    PersonAmber,
    PersonGraphite,
    PersonRed,
    /// Something happened and was not looked at yet: the sign of the notices
    /// in the taskbar.
    Bell,
    /// The Calculator.
    Calculator,
    /// The key that takes the last character away.
    Backspace,
    /// What was there before: a clock whose hand goes back.
    History,
    /// An archive: a folder with a zip.
    Archive,
    /// What was before: the counterpart of [`Icon::ChevronRight`].
    ChevronLeft,
    /// A magnifier with a minus and one with a plus: smaller and larger.
    ZoomOut,
    ZoomIn,
    /// Four corners around something: as large as there is room.
    Fit,
    /// A sheet, and an arrow that turns it to the right.
    Turn,
    /// A printer.
    Printer,
    /// A document in PDF.
    PdfFile,
    /// The headings of a document, some below others.
    Outline,
    /// The battery of the computer, empty: how full it is is drawn into it
    /// ([`BATTERY_FILLING`]).
    Battery,
    /// The same with a bolt over it: the computer is plugged in.
    BatteryCharging,
    /// The same with an exclamation mark in it: it is nearly empty.
    BatteryLow,
    /// The same, struck through: how full it is, it does not say.
    BatteryNone,
    /// A loudspeaker as loud as can be, with three waves.
    Sound,
    /// The same with two waves, with one, and with none: quieter, and quite
    /// silent.
    SoundMiddle,
    SoundLow,
    SoundNone,
    /// The same with a cross in place of the waves: it is switched off.
    SoundMuted,
    /// Two notes under one beam: music, and a file with music in it.
    Music,
    /// What the buttons of a player do: play, stop for a while, go to the one
    /// before and to the next one.
    Play,
    Pause,
    SkipBack,
    SkipForward,
    /// Two arrows that go round: it begins again after the end. With a one in it,
    /// it is the same one that does.
    Repeat,
    RepeatOne,
    /// A disk that is built in, and a stick or card that can be taken out: for
    /// lists of disks.
    Disk,
    Stick,
    /// A disk that something goes onto: installing the system.
    InstallDisk,
    /// Close what is on a disk, so that it can be taken out.
    Eject,
    /// What a program may do, in lines of the colour of the text like the folder, the document, the
    /// picture, the network and the printer: an eye, for reading; an arrow into a machine; a window that is started;
    /// a camera that films, seen from the side, which is also the sign in the taskbar; the sign of the USB; a microphone.
    Eye,
    Incoming,
    Launch,
    Camera,
    Usb,
    Microphone,
    /// The firewall: a shield in lines.
    Firewall,
    /// The network with the sign for no entry where one machine was: the firewall lets nothing through.
    NetworkBlocked,
    /// A picture that a program described ([`Drawing`]), by its place
    /// among the drawings that were read here. It means something only
    /// where it was read: in the kernel, or in one program.
    Drawn(u8),
}

/// The number that stands for every drawing where the number of an icon
/// crosses the border between a program and the kernel: which drawing it
/// is has to be asked for.
pub const DRAWN_NUMBER: u8 = 255;

impl Icon {
    /// The number that stands for the icon where it crosses the border
    /// between a program and the kernel.
    pub fn number(self) -> u8 {
        match self {
            Icon::Drawn(_) => DRAWN_NUMBER,
            named => ALL.iter().position(|&icon| icon == named).unwrap_or(0) as u8,
        }
    }

    /// The icon with this number, if there is one. A drawing has no number
    /// of its own.
    pub fn from_number(number: u8) -> Option<Icon> {
        ALL.get(number as usize).copied()
    }

    /// The name of the icon, as the note of a program has it. A drawing
    /// has none.
    pub fn name(self) -> Option<&'static str> {
        ALL.iter()
            .position(|&icon| icon == self)
            .map(|place| NAMES[place])
    }

    /// The icon with this name, if there is one. Capital and small letters
    /// are the same.
    pub fn from_name(name: &str) -> Option<Icon> {
        NAMES
            .iter()
            .position(|known| known.eq_ignore_ascii_case(name))
            .map(|place| ALL[place])
    }

    /// The icon that the note of a program asks for: one of the pictures
    /// here by its name, or a drawing of the program's own, which is read
    /// and kept. Asking for the same drawing again gives the same icon.
    pub fn from_description(description: &str) -> Result<Icon, IconError> {
        let description = description.trim();
        if let Some(icon) = Icon::from_name(description) {
            return Ok(icon);
        }
        drawn(description)
    }
}

/// The pictures a user can choose from, in the order they are offered. Which
/// one a user has is kept as its place here, so new ones go to the end.
pub const PEOPLE: [Icon; 8] = [
    Icon::PersonBlue,
    Icon::PersonTeal,
    Icon::PersonGreen,
    Icon::PersonViolet,
    Icon::PersonRose,
    Icon::PersonAmber,
    Icon::PersonGraphite,
    Icon::PersonRed,
];

/// Every icon that has a name, in the order of their numbers.
const ALL: [Icon; 103] = [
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
    Icon::Program,
    Icon::Package,
    Icon::Bin,
    Icon::Shortcut,
    Icon::Desktop,
    Icon::BinFull,
    Icon::Grid,
    Icon::Sort,
    Icon::Clipboard,
    Icon::Link,
    Icon::FolderOutline,
    Icon::Settings,
    Icon::Network,
    Icon::NetworkNoCable,
    Icon::NetworkWaiting,
    Icon::NetworkNone,
    Icon::Registry,
    Icon::User,
    Icon::Users,
    Icon::Lock,
    Icon::Shield,
    Icon::Key,
    Icon::PersonBlue,
    Icon::PersonTeal,
    Icon::PersonGreen,
    Icon::PersonViolet,
    Icon::PersonRose,
    Icon::PersonAmber,
    Icon::PersonGraphite,
    Icon::PersonRed,
    Icon::Bell,
    Icon::Calculator,
    Icon::Backspace,
    Icon::History,
    Icon::Archive,
    Icon::ChevronLeft,
    Icon::ZoomOut,
    Icon::ZoomIn,
    Icon::Fit,
    Icon::Turn,
    Icon::Printer,
    Icon::PdfFile,
    Icon::Outline,
    Icon::Battery,
    Icon::BatteryCharging,
    Icon::BatteryLow,
    Icon::BatteryNone,
    Icon::Sound,
    Icon::SoundMiddle,
    Icon::SoundLow,
    Icon::SoundNone,
    Icon::SoundMuted,
    Icon::Music,
    Icon::Play,
    Icon::Pause,
    Icon::SkipBack,
    Icon::SkipForward,
    Icon::Repeat,
    Icon::RepeatOne,
    Icon::Disk,
    Icon::Stick,
    Icon::InstallDisk,
    Icon::Eject,
    Icon::Eye,
    Icon::Incoming,
    Icon::Launch,
    Icon::Camera,
    Icon::Usb,
    Icon::Microphone,
    Icon::Firewall,
    Icon::NetworkBlocked,
];

/// The names of the icons, in the same order.
const NAMES: [&str; ALL.len()] = [
    "folder",
    "file",
    "text-file",
    "home",
    "documents",
    "pictures",
    "computer",
    "search",
    "close",
    "maximize",
    "restore",
    "minimize",
    "notepad",
    "terminal",
    "power",
    "restart",
    "back",
    "up",
    "plus",
    "chevron-right",
    "chevron-down",
    "chevron-up",
    "info",
    "warning",
    "logo",
    "monitor",
    "home-folder",
    "documents-folder",
    "gear",
    "activity",
    "taskbar",
    "check",
    "program",
    "package",
    "bin",
    "shortcut",
    "desktop",
    "bin-full",
    "grid",
    "sort",
    "clipboard",
    "link",
    "folder-outline",
    "settings",
    "network",
    "network-no-cable",
    "network-waiting",
    "network-none",
    "registry",
    "user",
    "users",
    "lock",
    "shield",
    "key",
    "person-blue",
    "person-teal",
    "person-green",
    "person-violet",
    "person-rose",
    "person-amber",
    "person-graphite",
    "person-red",
    "bell",
    "calculator",
    "backspace",
    "history",
    "archive",
    "chevron-left",
    "zoom-out",
    "zoom-in",
    "fit",
    "turn",
    "printer",
    "pdf-file",
    "outline",
    "battery",
    "battery-charging",
    "battery-low",
    "battery-none",
    "sound",
    "sound-middle",
    "sound-low",
    "sound-none",
    "sound-muted",
    "music",
    "play",
    "pause",
    "skip-back",
    "skip-forward",
    "repeat",
    "repeat-one",
    "disk",
    "stick",
    "install-disk",
    "eject",
    "eye",
    "incoming",
    "launch",
    "camera",
    "usb",
    "microphone",
    "firewall",
    "network-blocked",
];

/// Side of a small icon in pixels: rows of lists and menus, buttons.
pub const SMALL: usize = 16;
/// Side of a large icon: the taskbar and the headings of dialogs.
pub const LARGE: usize = 20;
/// Where the filling of a [`Icon::Battery`] of the size [`LARGE`] goes, and as
/// much of it as a full one has: the pixels before it and above it, its width
/// and its height.
pub const BATTERY_FILLING: [i32; 4] = [4, 8, 10, 4];
/// Side of the icons that stand on the desktop. A picture of this size is
/// made when it is first drawn: only the program that draws the desktop
/// needs them.
pub const HUGE: usize = 32;
const SIZES: [usize; 2] = [SMALL, LARGE];

/// What a layer is painted with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
const BLUE: Color = theme::ICON_BLUE;
const SLATE: Color = theme::ICON_SLATE;
const WARNING: Color = Color::hex(0xD98B1F);
const GLASS: Color = Color::hex(0xBFDCF5);
const STEEL: Color = theme::ICON_STEEL;
const GREEN: Color = Color::hex(0x2E8B6A);
const RED: Color = Color::hex(0xD6494A);
// What stands behind the heads of the users: dark enough for white on it.
const PERSON_BLUE: Color = Color::hex(0x2C6CB0);
const PERSON_TEAL: Color = Color::hex(0x1C7477);
const PERSON_GREEN: Color = Color::hex(0x2B7A4B);
const PERSON_VIOLET: Color = Color::hex(0x6A50B0);
const PERSON_ROSE: Color = Color::hex(0xAD3B62);
const PERSON_AMBER: Color = Color::hex(0x9A5B10);
const PERSON_GRAPHITE: Color = Color::hex(0x4C5D69);
const PERSON_RED: Color = Color::hex(0xB23A33);

/// Steps of the design grid per pixel of a 16-pixel icon.
const GRID: i64 = 4;
/// Finer units the shapes are measured in, per step of the design grid.
const FINE: i64 = 16;
/// Width of the lines most icons are drawn with, in steps.
const LINE: i64 = 6;

/// A point of a pixel that is being sampled, in fine units.
#[derive(Clone, Copy)]
pub(crate) struct At {
    x: i64,
    y: i64,
}

impl At {
    /// Inside the circle around `(cx, cy)`.
    pub(crate) fn disc(self, cx: i64, cy: i64, radius: i64) -> bool {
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
    pub(crate) fn line(self, x0: i64, y0: i64, x1: i64, y1: i64, width: i64) -> bool {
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
    pub(crate) fn block(self, x: i64, y: i64, w: i64, h: i64, radius: i64) -> bool {
        let (left, top, right, bottom) = (x * FINE, y * FINE, (x + w) * FINE, (y + h) * FINE);
        if self.x < left || self.x > right || self.y < top || self.y > bottom {
            return false;
        }
        let radius = radius * FINE;
        // The centre of the circle that rounds the nearest corner.
        let cx = self
            .x
            .clamp(left + radius, (right - radius).max(left + radius));
        let cy = self
            .y
            .clamp(top + radius, (bottom - radius).max(top + radius));
        let (dx, dy) = (self.x - cx, self.y - cy);
        dx * dx + dy * dy <= radius * radius
    }

    /// On the outline of the rectangle with rounded corners, `width` wide,
    /// lying just inside it.
    pub(crate) fn outline(self, x: i64, y: i64, w: i64, h: i64, radius: i64, width: i64) -> bool {
        self.block(x, y, w, h, radius)
            && !self.block(
                x + width,
                y + width,
                w - 2 * width,
                h - 2 * width,
                (radius - width).max(0),
            )
    }

    /// A triangle that points to one side: from an edge at `x`, which reaches
    /// `reach` up and down from the middle, to its tip. Its corners are round.
    fn pointer(self, x: i64, tip: i64, reach: i64) -> bool {
        let (way, gone) = ((tip - x).abs() * FINE, (self.x - x * FINE) * (tip - x).signum());
        let up = (self.y - 32 * FINE).abs();
        let inside = (0..=way).contains(&gone) && up * way <= reach * FINE * (way - gone);
        inside
            || self.line(x, 32 - reach, x, 32 + reach, 4)
            || self.line(x, 32 - reach, tip, 32, 4)
            || self.line(x, 32 + reach, tip, 32, 4)
    }

    /// Two arrows, one to the right above and one to the left below, each
    /// beginning where the other one ends.
    fn round_and_round(self) -> bool {
        self.line(10, 30, 10, 19, 5)
            || self.line(10, 19, 54, 19, 5)
            || self.line(54, 19, 45, 10, 5)
            || self.line(54, 19, 45, 28, 5)
            || self.line(54, 34, 54, 45, 5)
            || self.line(54, 45, 10, 45, 5)
            || self.line(10, 45, 19, 36, 5)
            || self.line(10, 45, 19, 54, 5)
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

    /// The network without the machine at its lower right: a machine
    /// above, the cable below it, and a machine at the lower left.
    fn network_left(self) -> bool {
        self.block(21, 5, 22, 17, 4)
            || self.line(32, 22, 32, 32, 5)
            || self.line(13, 32, 51, 32, 5)
            || self.line(13, 32, 13, 42, 5)
            || self.block(3, 42, 22, 17, 4)
    }

    /// The machine at the lower right of the network, and what leads to it.
    fn network_right(self) -> bool {
        self.line(51, 32, 51, 42, 5) || self.block(39, 42, 22, 17, 4)
    }

    /// A battery that lies: its case, and the knob at its right.
    fn battery(self) -> bool {
        self.outline(3, 16, 51, 32, 7, 5) || self.block(54, 26, 6, 12, 2)
    }

    /// A bolt, `width` wide.
    fn bolt(self, width: i64) -> bool {
        self.line(35, 9, 23, 33, width) || self.line(23, 33, 36, 31, width) || self.line(36, 31, 24, 55, width)
    }

    /// Somebody in lines, with the middle at `cx`: a head, and shoulders
    /// that are cut off straight.
    fn person_outline(self, cx: i64, head: i64, shoulders: i64) -> bool {
        self.ring(cx, 21, head, LINE)
            || (self.ring(cx, 56, shoulders, LINE) && self.y <= 56 * FINE)
            || self.line(cx - shoulders, 56, cx + shoulders, 56, LINE)
    }

    /// A loudspeaker that looks to the right.
    fn loudspeaker(self) -> bool {
        self.line(6, 24, 15, 24, 5)
            || self.line(15, 24, 28, 12, 5)
            || self.line(28, 12, 28, 52, 5)
            || self.line(28, 52, 15, 40, 5)
            || self.line(15, 40, 6, 40, 5)
            || self.line(6, 40, 6, 24, 5)
    }

    /// The part of a circle around the mouth of the loudspeaker that lies
    /// before it.
    fn wave(self, radius: i64) -> bool {
        let (ahead, aside) = (self.x - 28 * FINE, (self.y - 32 * FINE).abs());
        self.ring(28, 32, radius, 5) && ahead > 0 && aside <= ahead
    }

    /// A shield, made smaller by `inset` on every side: straight above, and
    /// below it two arcs that meet in a point.
    fn shield(self, inset: i64) -> bool {
        if self.y <= 26 * FINE {
            self.block(10 + inset, 5 + inset, 44 - 2 * inset, 30, 4)
        } else {
            self.disc(14, 26, 40 - inset) && self.disc(50, 26, 40 - inset)
        }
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
            Icon::PdfFile => &[Fixed(PAPER), Fixed(PAPER_EDGE), Fixed(INK), Fixed(RED), Fixed(PAPER)],
            Icon::Terminal => &[Fixed(SLATE), Fixed(PAPER)],
            Icon::Logo => &[Fixed(BLUE), Fixed(PAPER)],
            Icon::Warning => &[Fixed(WARNING)],
            Icon::Info => &[Fixed(BLUE)],
            Icon::Monitor => &[Fixed(SLATE), Fixed(GLASS)],
            Icon::HomeFolder | Icon::DocumentsFolder => {
                &[Fixed(AMBER_DARK), Fixed(AMBER), Fixed(PAPER)]
            }
            Icon::Gear => &[Fixed(STEEL)],
            Icon::Activity => &[Fixed(GREEN), Fixed(PAPER)],
            Icon::Registry => &[Fixed(BLUE), Fixed(PAPER)],
            Icon::Program => &[Fixed(STEEL), Fixed(PAPER), Fixed(GLASS)],
            Icon::Package => &[Fixed(AMBER_DARK), Fixed(AMBER), Fixed(PAPER)],
            Icon::Bin => &[Fixed(STEEL), Fixed(PAPER)],
            Icon::BinFull => &[Fixed(PAPER_EDGE), Fixed(PAPER), Fixed(STEEL), Fixed(PAPER)],
            Icon::Shortcut => &[Fixed(PAPER), Fixed(PAPER_EDGE), Fixed(BLUE)],
            Icon::Desktop => &[Fixed(SLATE), Fixed(GLASS), Fixed(PAPER)],
            Icon::NetworkNoCable | Icon::NetworkBlocked => &[Tint, Fixed(RED)],
            Icon::NetworkWaiting => &[Tint, Fixed(WARNING)],
            Icon::BatteryCharging => &[Tint, Fixed(WARNING)],
            Icon::Shield => &[Fixed(BLUE), Fixed(GLASS)],
            Icon::Archive => &[Fixed(AMBER_DARK), Fixed(AMBER), Fixed(SLATE)],
            Icon::Disk => &[Fixed(STEEL), Fixed(PAPER), Fixed(GLASS)],
            Icon::Stick => &[Fixed(PAPER_EDGE), Fixed(STEEL), Fixed(PAPER), Fixed(GLASS)],
            Icon::Calculator => &[Fixed(BLUE), Fixed(GLASS), Fixed(PAPER)],
            Icon::PersonBlue => &[Fixed(PERSON_BLUE), Fixed(PAPER)],
            Icon::PersonTeal => &[Fixed(PERSON_TEAL), Fixed(PAPER)],
            Icon::PersonGreen => &[Fixed(PERSON_GREEN), Fixed(PAPER)],
            Icon::PersonViolet => &[Fixed(PERSON_VIOLET), Fixed(PAPER)],
            Icon::PersonRose => &[Fixed(PERSON_ROSE), Fixed(PAPER)],
            Icon::PersonAmber => &[Fixed(PERSON_AMBER), Fixed(PAPER)],
            Icon::PersonGraphite => &[Fixed(PERSON_GRAPHITE), Fixed(PAPER)],
            Icon::PersonRed => &[Fixed(PERSON_RED), Fixed(PAPER)],
            Icon::InstallDisk => &[Fixed(STEEL), Fixed(PAPER), Fixed(BLUE)],
            // A drawing has layers of its own.
            Icon::Drawn(_) => &[],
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
                at.line(20, 32, 44, 32, 4)
                    || at.line(20, 40, 44, 40, 4)
                    || at.line(20, 48, 36, 48, 4)
            }

            (Icon::Monitor | Icon::Desktop, 0) => {
                at.block(5, 8, 54, 38, 6)
                    || at.line(32, 46, 32, 54, LINE)
                    || at.line(20, 56, 44, 56, LINE)
            }
            (Icon::Monitor | Icon::Desktop, 1) => at.block(10, 13, 44, 28, 2),
            (Icon::Monitor, _) => false,
            // Three icons on the screen.
            (Icon::Desktop, _) => {
                at.block(14, 17, 8, 8, 1) || at.block(14, 29, 8, 8, 1) || at.block(26, 17, 8, 8, 1)
            }

            // A bin with its lid, and the ribs on its side.
            (Icon::Bin, 0) => {
                at.line(12, 16, 52, 16, 6)
                    || at.line(26, 10, 38, 10, 5)
                    || at.block(16, 20, 32, 38, 5)
            }
            (Icon::Bin, _) => {
                at.line(24, 28, 24, 50, 3)
                    || at.line(32, 28, 32, 50, 3)
                    || at.line(40, 28, 40, 50, 3)
            }

            // A bin without its lid, lower than the empty one, and two
            // sheets that stand out of it: their edges, the sheets, the
            // bin in front of them, and its ribs.
            (Icon::BinFull, 0) => at.block(19, 5, 17, 21, 3) || at.block(31, 10, 16, 16, 3),
            (Icon::BinFull, 1) => at.block(21, 7, 13, 19, 2) || at.block(33, 12, 12, 14, 2),
            (Icon::BinFull, 2) => at.line(12, 24, 52, 24, 6) || at.block(16, 26, 32, 32, 5),
            (Icon::BinFull, _) => {
                at.line(24, 34, 24, 52, 3)
                    || at.line(32, 34, 32, 52, 3)
                    || at.line(40, 34, 40, 52, 3)
            }

            // An arrow that points up and to the right, on a sheet.
            (Icon::Shortcut, 0) => at.block(6, 6, 52, 52, 8),
            (Icon::Shortcut, 1) => at.outline(6, 6, 52, 52, 8, 4),
            (Icon::Shortcut, _) => {
                at.line(22, 44, 42, 24, 6)
                    || at.line(28, 22, 44, 22, 6)
                    || at.line(44, 22, 44, 38, 6)
            }

            // Four squares, two beside two.
            (Icon::Grid, _) => {
                at.outline(6, 6, 22, 22, 5, 5)
                    || at.outline(36, 6, 22, 22, 5, 5)
                    || at.outline(6, 36, 22, 22, 5, 5)
                    || at.outline(36, 36, 22, 22, 5, 5)
            }
            // An arrow up at the left, an arrow down at the right.
            (Icon::Sort, _) => {
                at.line(21, 52, 21, 12, 5)
                    || at.line(21, 12, 11, 22, 5)
                    || at.line(21, 12, 31, 22, 5)
                    || at.line(43, 12, 43, 52, 5)
                    || at.line(43, 52, 33, 42, 5)
                    || at.line(43, 52, 53, 42, 5)
            }
            // A board, its clip, and two lines of what is on it.
            (Icon::Clipboard, _) => {
                at.outline(12, 10, 40, 48, 6, 5)
                    || at.block(22, 4, 20, 13, 4)
                    || at.line(23, 31, 41, 31, 4)
                    || at.line(23, 43, 35, 43, 4)
            }
            (Icon::Link, _) => {
                at.line(18, 46, 44, 20, 6)
                    || at.line(24, 18, 46, 18, 6)
                    || at.line(46, 18, 46, 40, 6)
            }
            // The body of a folder, and the tab at its upper left.
            (Icon::FolderOutline, _) => {
                at.outline(6, 18, 52, 38, 6, 5)
                    || at.line(8, 24, 8, 13, 5)
                    || at.line(9, 12, 25, 12, 5)
                    || at.line(25, 12, 31, 20, 5)
            }

            // A disc with eight teeth and a hole in the middle.
            (Icon::Gear | Icon::Settings, _) => {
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

            // Three rows, each a small box for the name and a line for the
            // value.
            (Icon::Registry, 0) => at.block(4, 6, 56, 52, 10),
            (Icon::Registry, _) => [17, 29, 41]
                .into_iter()
                .any(|y| at.block(13, y, 9, 8, 2) || at.block(27, y + 2, 24, 4, 2)),

            // A window: its frame, what it shows, and a line of that.
            (Icon::Program, 0) => at.block(4, 8, 56, 48, 7),
            (Icon::Program, 1) => at.block(9, 21, 46, 30, 3),
            (Icon::Program, _) => at.line(16, 30, 36, 30, 4) || at.line(16, 40, 30, 40, 4),

            // A box, its lid, and the label on it.
            (Icon::Package, 0) => at.block(6, 12, 52, 44, 5),
            (Icon::Package, 1) => at.block(6, 12, 52, 15, 5),
            (Icon::Package, _) => at.block(26, 12, 12, 24, 0),

            (Icon::Network, _) => at.network_left() || at.network_right(),
            // The cable ends where the machine at the right was; a cross
            // stands there.
            (Icon::NetworkNoCable, 0) => at.network_left() && at.x <= 36 * FINE,
            (Icon::NetworkNoCable, _) => at.line(42, 39, 58, 55, 6) || at.line(58, 39, 42, 55, 6),
            (Icon::NetworkBlocked, 0) => at.network_left() && at.x <= 34 * FINE,
            (Icon::NetworkBlocked, _) => at.disc(49, 46, 14) && !at.line(43, 46, 55, 46, 6),
            (Icon::NetworkWaiting, 0) => at.network_left() || at.line(51, 32, 51, 34, 5),
            (Icon::NetworkWaiting, _) => at.disc(50, 49, 10),
            // A stroke from the lower left to the upper right, with room
            // around it.
            (Icon::NetworkNone, _) => {
                ((at.network_left() || at.network_right()) && !at.line(8, 58, 56, 6, 15))
                    || at.line(8, 58, 56, 6, 5)
            }

            (Icon::Drawn(_), _) => false,

            // A head, and shoulders below it.
            (Icon::User, _) => at.person_outline(32, 11, 20),
            // The same smaller, and what shows of somebody behind it.
            (Icon::Users, _) => {
                at.person_outline(23, 9, 17)
                    || (at.person_outline(43, 9, 17) && !at.disc(23, 21, 15) && at.x >= 47 * FINE)
                    || (at.ring(43, 21, 9, LINE) && !at.disc(23, 21, 15))
            }
            // The body with the hole for the key, and the bow above it.
            (Icon::Lock, _) => {
                (at.block(12, 28, 40, 30, 5)
                    && !at.disc(32, 41, 4)
                    && !at.line(32, 41, 32, 49, 4))
                    || (at.ring(32, 21, 12, LINE) && at.y <= 21 * FINE)
                    || at.line(20, 21, 20, 30, LINE)
                    || at.line(44, 21, 44, 30, LINE)
            }
            // The shield, and its right half in a lighter colour.
            (Icon::Shield, 0) => at.shield(0),
            (Icon::Shield, _) => at.shield(5) && at.x >= 32 * FINE,
            (Icon::Firewall, _) => at.shield(0) && !at.shield(6),
            // The bow of a key, its stem, and two teeth.
            (Icon::Key, _) => {
                at.ring(18, 32, 11, 7)
                    || at.line(29, 32, 58, 32, LINE)
                    || at.line(46, 32, 46, 43, LINE)
                    || at.line(57, 32, 57, 41, LINE)
            }
            // A head and shoulders in white, in a disc that cuts them off
            // and keeps a rim around them.
            (
                Icon::PersonBlue
                | Icon::PersonTeal
                | Icon::PersonGreen
                | Icon::PersonViolet
                | Icon::PersonRose
                | Icon::PersonAmber
                | Icon::PersonGraphite
                | Icon::PersonRed,
                layer,
            ) => {
                if layer == 0 {
                    at.disc(32, 32, 30)
                } else {
                    at.disc(32, 25, 10) || (at.disc(32, 59, 20) && at.disc(32, 32, 26))
                }
            }

            (Icon::Taskbar, _) => at.outline(6, 10, 52, 44, 6, 5) || at.block(6, 40, 52, 14, 0),
            (Icon::Check, _) => at.line(14, 33, 26, 45, LINE) || at.line(26, 45, 50, 19, LINE),

            (Icon::File | Icon::TextFile, 0) => at.sheet(),
            (Icon::File | Icon::TextFile, 1) => at.sheet_outline(),
            (Icon::File, _) => false,
            (Icon::TextFile, _) => at.writing(),

            (Icon::Notepad, 0) => at.sheet(),
            (Icon::Notepad, 1) => at.sheet_outline() || (at.sheet() && at.y <= 15 * FINE),
            (Icon::Notepad, _) => {
                at.line(22, 26, 42, 26, 4)
                    || at.line(22, 36, 42, 36, 4)
                    || at.line(22, 46, 34, 46, 4)
            }

            // Two lines of writing on a sheet, and a band across it that is wider
            // than the sheet.
            (Icon::PdfFile, 0) => at.sheet(),
            (Icon::PdfFile, 1) => at.sheet_outline(),
            (Icon::PdfFile, 2) => at.line(22, 16, 42, 16, 4) || at.line(22, 25, 34, 25, 4),
            (Icon::PdfFile, 3) => at.block(4, 32, 56, 20, 4),
            (Icon::PdfFile, _) => {
                // The letters P, D and F, as far as so few pixels let them be.
                at.line(13, 37, 13, 47, 3)
                    || at.outline(12, 36, 11, 8, 3, 3)
                    || at.outline(27, 36, 11, 12, 5, 3)
                    || at.block(26, 36, 4, 12, 0)
                    || at.line(43, 37, 43, 47, 3)
                    || at.line(43, 37, 51, 37, 3)
                    || at.line(43, 42, 49, 42, 3)
            }

            (Icon::Terminal, 0) => at.block(4, 8, 56, 48, 8),
            (Icon::Terminal, _) => {
                at.line(15, 23, 24, 32, 5)
                    || at.line(24, 32, 15, 41, 5)
                    || at.line(31, 42, 45, 42, 5)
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
                at.outline(6, 8, 52, 36, 5, 5)
                    || at.line(32, 44, 32, 54, LINE)
                    || at.line(20, 55, 44, 55, LINE)
            }
            // Four headings with a mark in front of each; two are below another.
            (Icon::Outline, _) => {
                [(10, 14), (20, 26), (20, 38), (10, 50)]
                    .into_iter()
                    .any(|(x, y)| at.disc(x, y, 3) || at.line(x + 10, y, 54, y, 5))
            }
            (Icon::Search, _) => at.ring(27, 27, 16, LINE) || at.line(39, 39, 54, 54, LINE),
            (Icon::ZoomOut, _) => {
                at.ring(27, 27, 18, 5) || at.line(41, 41, 55, 55, LINE) || at.line(19, 27, 35, 27, 5)
            }
            (Icon::ZoomIn, _) => {
                at.ring(27, 27, 18, 5)
                    || at.line(41, 41, 55, 55, LINE)
                    || at.line(19, 27, 35, 27, 5)
                    || at.line(27, 19, 27, 35, 5)
            }
            (Icon::Fit, _) => {
                at.outline(8, 12, 48, 40, 4, 5)
                    && (at.x <= 20 * FINE || at.x >= 44 * FINE)
                    && (at.y <= 23 * FINE || at.y >= 41 * FINE)
                    || at.block(22, 24, 20, 16, 2)
            }
            // The arrow comes from the upper left and ends beside the sheet.
            (Icon::Turn, _) => {
                at.outline(7, 27, 30, 30, 4, 5)
                    || (at.ring(31, 32, 22, 5) && at.x >= 31 * FINE && at.y <= 32 * FINE)
                    || at.line(23, 10, 31, 10, 5)
                    || at.line(53, 34, 44, 25, 5)
                    || at.line(53, 34, 61, 25, 5)
            }
            // The sheet that goes in above, the body, and the sheet that comes
            // out in front of it.
            (Icon::Printer, _) => {
                (at.outline(16, 5, 32, 24, 3, 5) && at.y <= 22 * FINE)
                    || (at.outline(5, 21, 54, 27, 5, 5) && !at.block(17, 39, 30, 12, 0))
                    || at.outline(16, 36, 32, 23, 3, 5)
                    || at.disc(49, 30, 3)
            }

            // Two arcs that meet at the sides, and the pupil between them.
            (Icon::Eye, _) => {
                let lids = |inset: i64| at.disc(32, 50, 34 - inset) && at.disc(32, 14, 34 - inset);
                (lids(0) && !lids(5)) || at.disc(32, 32, 8)
            }
            // An arrow that comes down into a machine, which is open above.
            (Icon::Incoming, _) => {
                at.line(32, 6, 32, 37, 5)
                    || at.line(32, 38, 21, 27, 5)
                    || at.line(32, 38, 43, 27, 5)
                    || at.line(7, 34, 7, 56, 5)
                    || at.line(7, 56, 57, 56, 5)
                    || at.line(57, 56, 57, 34, 5)
            }
            // A window, and in it the sign for going.
            (Icon::Launch, _) => {
                at.outline(5, 8, 54, 48, 6, 5)
                    || at.line(7, 20, 57, 20, 4)
                    || at.line(27, 30, 27, 46, 5)
                    || at.line(27, 30, 40, 38, 5)
                    || at.line(27, 46, 40, 38, 5)
            }
            // The body, and the part in front of it that gets wider.
            (Icon::Camera, _) => {
                at.outline(5, 17, 36, 30, 7, 5)
                    || at.line(46, 28, 57, 20, 5)
                    || at.line(57, 20, 57, 44, 5)
                    || at.line(57, 44, 46, 36, 5)
                    || at.line(46, 28, 46, 36, 5)
            }
            // A stem with a point, and two branches: one ends in a disc, one in a square.
            (Icon::Usb, _) => {
                at.line(32, 11, 32, 52, 5)
                    || at.disc(32, 55, 6)
                    || at.line(32, 5, 26, 14, 5)
                    || at.line(32, 5, 38, 14, 5)
                    || at.line(32, 46, 16, 35, 5)
                    || at.line(16, 35, 16, 28, 5)
                    || at.disc(16, 24, 6)
                    || at.line(32, 38, 48, 28, 5)
                    || at.line(48, 28, 48, 22, 5)
                    || at.block(43, 13, 11, 11, 1)
            }
            // What one speaks into, held by an arc on a foot.
            (Icon::Microphone, _) => {
                at.outline(22, 4, 20, 34, 10, 5)
                    || (at.ring(32, 29, 19, 5) && at.y >= 29 * FINE)
                    || at.line(32, 48, 32, 58, 5)
                    || at.line(21, 59, 43, 59, 5)
            }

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
                    || (at.ring(32, 34, 19, LINE)
                        && !(at.y < 24 * FINE && (at.x - 32 * FINE).abs() < 11 * FINE))
            }
            (Icon::Restart, _) => {
                (at.ring(32, 33, 18, LINE) && !(at.x > 32 * FINE && at.y < 33 * FINE))
                    || at.line(36, 15, 27, 7, LINE)
                    || at.line(36, 15, 27, 24, LINE)
                    || at.line(32, 15, 36, 15, LINE)
            }
            (Icon::Back, _) => {
                at.line(50, 32, 14, 32, LINE)
                    || at.line(14, 32, 28, 18, LINE)
                    || at.line(14, 32, 28, 46, LINE)
            }
            (Icon::Up, _) => {
                at.line(32, 50, 32, 14, LINE)
                    || at.line(32, 14, 18, 28, LINE)
                    || at.line(32, 14, 46, 28, LINE)
            }
            (Icon::Plus, _) => at.line(32, 15, 32, 49, LINE) || at.line(15, 32, 49, 32, LINE),
            (Icon::ChevronRight, _) => at.line(26, 19, 39, 32, 5) || at.line(39, 32, 26, 45, 5),
            (Icon::ChevronLeft, _) => at.line(38, 19, 25, 32, 5) || at.line(25, 32, 38, 45, 5),
            (Icon::ChevronDown, _) => at.line(19, 26, 32, 39, 5) || at.line(32, 39, 45, 26, 5),
            (Icon::ChevronUp, _) => at.line(19, 38, 32, 25, 5) || at.line(32, 25, 45, 38, 5),

            // A bell: its dome, the sides that widen to the rim, the knob it
            // hangs by, and the clapper below.
            (Icon::Bell, _) => {
                (at.ring(32, 27, 15, 5) && at.y <= 27 * FINE)
                    || at.line(17, 27, 17, 38, 5)
                    || at.line(17, 38, 10, 48, 5)
                    || at.line(47, 27, 47, 38, 5)
                    || at.line(47, 38, 54, 48, 5)
                    || at.line(10, 48, 54, 48, 5)
                    || at.line(32, 6, 32, 11, 5)
                    || at.line(27, 57, 37, 57, 5)
            }
            (Icon::Archive, 0) => at.folder_back(),
            (Icon::Archive, 1) => at.folder_front(),
            // The teeth of the zip, by turns at its two sides, and what it is
            // pulled with.
            (Icon::Archive, _) => {
                [(28, 16), (32, 21), (28, 26), (32, 31)].into_iter().any(|(x, y)| at.block(x, y, 6, 5, 0))
                    || at.outline(26, 36, 14, 14, 3, 4)
            }
            // The body, what it shows, and nine keys.
            (Icon::Calculator, 0) => at.block(10, 4, 44, 56, 7),
            (Icon::Calculator, 1) => at.block(17, 11, 30, 11, 2),
            (Icon::Calculator, _) => {
                [28, 38, 48].into_iter().any(|y| [17, 28, 39].into_iter().any(|x| at.block(x, y, 8, 6, 1)))
            }
            // A label that points to the left, with a cross on it.
            (Icon::Backspace, _) => {
                at.line(23, 15, 56, 15, 5)
                    || at.line(56, 15, 56, 49, 5)
                    || at.line(56, 49, 23, 49, 5)
                    || at.line(23, 49, 7, 32, 5)
                    || at.line(7, 32, 23, 15, 5)
                    || at.line(31, 25, 45, 39, 5)
                    || at.line(45, 25, 31, 39, 5)
            }
            (Icon::Sound, _) => at.loudspeaker() || at.wave(11) || at.wave(21) || at.wave(31),
            (Icon::SoundMiddle, _) => at.loudspeaker() || at.wave(11) || at.wave(21),
            (Icon::SoundLow, _) => at.loudspeaker() || at.wave(11),
            (Icon::SoundNone, _) => at.loudspeaker(),
            (Icon::SoundMuted, _) => {
                at.loudspeaker() || at.line(40, 24, 56, 40, 5) || at.line(56, 24, 40, 40, 5)
            }
            (Icon::Music, _) => {
                at.disc(17, 48, 8)
                    || at.disc(45, 42, 8)
                    || at.line(23, 48, 23, 16, 5)
                    || at.line(51, 42, 51, 10, 5)
                    || at.line(23, 17, 51, 11, 8)
            }
            (Icon::Play, _) => at.pointer(20, 50, 20),
            (Icon::Pause, _) => at.block(17, 13, 11, 38, 3) || at.block(36, 13, 11, 38, 3),
            (Icon::SkipBack, _) => at.pointer(48, 22, 17) || at.line(15, 17, 15, 47, LINE),
            (Icon::SkipForward, _) => at.pointer(16, 42, 17) || at.line(49, 17, 49, 47, LINE),
            (Icon::Repeat, _) => at.round_and_round(),
            (Icon::RepeatOne, _) => {
                at.round_and_round() || at.line(32, 26, 32, 38, 5) || at.line(28, 29, 32, 26, 4)
            }
            // A ring that is open on the left, where it ends with an arrow, and
            // two hands.
            (Icon::History, _) => {
                (at.ring(35, 32, 21, 5) && !(at.x < 24 * FINE && at.y > 14 * FINE && at.y < 32 * FINE))
                    || at.line(14, 32, 6, 23, 5)
                    || at.line(14, 32, 23, 24, 5)
                    || at.line(35, 20, 35, 33, 5)
                    || at.line(35, 33, 44, 39, 5)
            }

            (Icon::Battery, _) => at.battery(),
            // The case is open where the bolt goes over it.
            (Icon::BatteryCharging, 0) => at.battery() && !at.bolt(14),
            (Icon::BatteryCharging, _) => at.bolt(6),
            (Icon::BatteryLow, _) => at.battery() || at.line(31, 24, 31, 32, 5) || at.disc(31, 40, 3),
            (Icon::BatteryNone, _) => (at.battery() && !at.line(8, 58, 56, 6, 15)) || at.line(8, 58, 56, 6, 5),

            // A flat box with a slot and a light.
            (Icon::Disk, 0) => at.block(4, 16, 56, 32, 6),
            (Icon::Disk, 1) => at.line(14, 38, 32, 38, 4),
            (Icon::Disk, _) => at.disc(49, 38, 3),
            // The plug above, the body below it, the two holes of the plug
            // with a line on the body, and a light.
            (Icon::Stick, 0) => at.block(21, 3, 22, 20, 2),
            (Icon::Stick, 1) => at.block(15, 20, 34, 41, 7),
            (Icon::Stick, 2) => {
                at.block(26, 9, 4, 6, 0) || at.block(34, 9, 4, 6, 0) || at.line(24, 30, 40, 30, 4)
            }
            (Icon::Stick, _) => at.disc(32, 50, 3),
            // The same box, lower, and an arrow that comes down to it.
            (Icon::InstallDisk, 0) => at.block(4, 38, 56, 22, 6),
            (Icon::InstallDisk, 1) => at.line(13, 50, 33, 50, 4) || at.disc(49, 50, 4),
            (Icon::InstallDisk, _) => {
                at.line(32, 6, 32, 30, 7) || at.line(32, 30, 21, 19, 7) || at.line(32, 30, 43, 19, 7)
            }
            // A triangle that points up, with round corners, over a line.
            (Icon::Eject, _) => {
                let (x, y) = ((at.x - 32 * FINE).abs(), at.y - 13 * FINE);
                (at.y <= 35 * FINE && 20 * y >= 22 * x)
                    || at.line(32, 13, 12, 35, 5)
                    || at.line(32, 13, 52, 35, 5)
                    || at.line(12, 35, 52, 35, 5)
                    || at.line(12, 50, 52, 50, LINE)
            }
            (Icon::Info, _) => {
                at.ring(32, 32, 25, 5) || at.disc(32, 20, 4) || at.line(32, 30, 32, 46, LINE)
            }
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
    fn rasterize(self, size: usize) -> Picture {
        match self {
            Icon::Drawn(place) => match DRAWN.get(place as usize).and_then(InitCell::get) {
                Some(drawn) => drawn.drawing.rasterize(size),
                None => Vec::new(),
            },
            named => rasterize(size, named.layers(), |layer, at| named.covers(layer, at)),
        }
    }
}

/// How much of a pixel lies inside a shape, from 0 to 255: the one in column
/// `px` and row `py` of a picture whose `size` rows are the 64 steps of the
/// design grid. `covers` says whether a point does.
pub(crate) fn coverage(size: usize, px: usize, py: usize, covers: impl Fn(At) -> bool) -> u8 {
    let (px, py) = (px as i64, py as i64);
    let mut inside = 0u32;
    for sample in 0..16i64 {
        // The centres of sixteen equal parts of the pixel, in eighths of a
        // pixel, brought to the design grid.
        let scale = |eighths: i64| eighths * 2 * GRID * FINE / size as i64;
        let at = At {
            x: scale(8 * px + 2 * (sample % 4) + 1),
            y: scale(8 * py + 2 * (sample / 4) + 1),
        };
        inside += covers(at) as u32;
    }
    (inside * 255 / 16) as u8
}

/// Turns layers into coverage values for a square of `size` pixels:
/// `paints` says what each layer is painted with, `covers` whether a point
/// belongs to a layer.
fn rasterize(size: usize, paints: &[Paint], covers: impl Fn(usize, At) -> bool) -> Picture {
    let mut layers = Vec::new();
    for (index, &paint) in paints.iter().enumerate() {
        let mut mask = alloc::vec![0u8; size * size];
        for (pixel, value) in mask.iter_mut().enumerate() {
            *value = coverage(size, pixel % size, pixel / size, |at| covers(index, at));
        }
        layers.push((paint, mask));
    }
    layers
}

/// A shape of a drawing, measured in steps of the design grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    Disc {
        cx: i64,
        cy: i64,
        radius: i64,
    },
    Ring {
        cx: i64,
        cy: i64,
        radius: i64,
        width: i64,
    },
    Line {
        x0: i64,
        y0: i64,
        x1: i64,
        y1: i64,
        width: i64,
    },
    Block {
        x: i64,
        y: i64,
        w: i64,
        h: i64,
        radius: i64,
    },
    Outline {
        x: i64,
        y: i64,
        w: i64,
        h: i64,
        radius: i64,
        width: i64,
    },
}

impl Shape {
    /// The shape with this name and these measures, if the name is one and
    /// the measures are as many as it has.
    fn new(name: &str, measures: &[i64]) -> Result<Shape, Trouble> {
        let shape = match (name, measures) {
            ("disc", &[cx, cy, radius]) => Shape::Disc { cx, cy, radius },
            ("ring", &[cx, cy, radius, width]) => Shape::Ring {
                cx,
                cy,
                radius,
                width,
            },
            ("line", &[x0, y0, x1, y1, width]) => Shape::Line {
                x0,
                y0,
                x1,
                y1,
                width,
            },
            ("block", &[x, y, w, h, radius]) => Shape::Block { x, y, w, h, radius },
            ("outline", &[x, y, w, h, radius, width]) => Shape::Outline {
                x,
                y,
                w,
                h,
                radius,
                width,
            },
            ("disc" | "ring" | "line" | "block" | "outline", _) => return Err(Trouble::Measures),
            _ => return Err(Trouble::Shape),
        };
        Ok(shape)
    }

    fn covers(self, at: At) -> bool {
        match self {
            Shape::Disc { cx, cy, radius } => at.disc(cx, cy, radius),
            Shape::Ring {
                cx,
                cy,
                radius,
                width,
            } => at.ring(cx, cy, radius, width),
            Shape::Line {
                x0,
                y0,
                x1,
                y1,
                width,
            } => at.line(x0, y0, x1, y1, width),
            Shape::Block { x, y, w, h, radius } => at.block(x, y, w, h, radius),
            Shape::Outline {
                x,
                y,
                w,
                h,
                radius,
                width,
            } => at.outline(x, y, w, h, radius, width),
        }
    }
}

/// One layer of a drawing: what it is painted with, and its shapes in
/// their order, each with whether it takes away instead of adding.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Layer {
    paint: Paint,
    shapes: Vec<(Shape, bool)>,
}

/// A picture that a program describes in the note of its file; see the
/// top of this module for how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drawing {
    layers: Vec<Layer>,
}

/// The longest description of a drawing, in bytes.
pub const MAX_DESCRIPTION_BYTES: usize = 1024;
/// The most layers a drawing has.
pub const MAX_LAYERS: usize = 8;
/// The most shapes a layer has.
pub const MAX_SHAPES: usize = 32;
/// The largest measure of a shape: the side of the design grid.
pub const MAX_MEASURE: i64 = 64;

/// What is wrong with the description of a drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// There is no description, or a layer with nothing in it.
    Empty,
    /// It is longer than [`MAX_DESCRIPTION_BYTES`].
    TooLong,
    /// It has more than [`MAX_LAYERS`] layers.
    Layers,
    /// A layer does not begin with `#RRGGBB` or `tint`.
    Colour,
    /// A layer has more than [`MAX_SHAPES`] shapes.
    Shapes,
    /// A shape is none of `disc`, `ring`, `line`, `block` and `outline`.
    Shape,
    /// A shape has more or fewer measures than it needs.
    Measures,
    /// A measure is not a whole number from 0 to [`MAX_MEASURE`].
    Measure,
}

/// Why a description is not a drawing: what is wrong, and where.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawingError {
    pub trouble: Trouble,
    /// The layer the trouble is in, counted from 1; zero if it is about
    /// the description as a whole.
    pub layer: usize,
    /// The shape in that layer, counted from 1; zero if it is about the
    /// layer as a whole.
    pub shape: usize,
}

impl fmt::Display for DrawingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.layer, self.shape) {
            (0, _) => {}
            (layer, 0) => write!(f, "layer {layer}: ")?,
            (layer, shape) => write!(f, "layer {layer}, shape {shape}: ")?,
        }
        match self.trouble {
            Trouble::Empty if self.layer == 0 => f.write_str("there is nothing in it"),
            Trouble::Empty => f.write_str("it has no shapes"),
            Trouble::TooLong => write!(f, "it is longer than {MAX_DESCRIPTION_BYTES} characters"),
            Trouble::Layers => write!(f, "it has more than {MAX_LAYERS} layers"),
            Trouble::Colour => f.write_str("it does not begin with a colour (#RRGGBB, or tint)"),
            Trouble::Shapes => write!(f, "it has more than {MAX_SHAPES} shapes"),
            Trouble::Shape => f.write_str("it is none of disc, ring, line, block and outline"),
            Trouble::Measures => f.write_str("it has more or fewer measures than the shape needs"),
            Trouble::Measure => {
                write!(f, "a measure is not a whole number from 0 to {MAX_MEASURE}")
            }
        }
    }
}

impl Drawing {
    /// Reads the description of a drawing.
    pub fn parse(description: &str) -> Result<Drawing, DrawingError> {
        let whole = |trouble| DrawingError {
            trouble,
            layer: 0,
            shape: 0,
        };
        let description = description.trim();
        if description.is_empty() {
            return Err(whole(Trouble::Empty));
        }
        if description.len() > MAX_DESCRIPTION_BYTES {
            return Err(whole(Trouble::TooLong));
        }
        let mut layers = Vec::new();
        for (index, text) in description.split(';').enumerate() {
            if index == MAX_LAYERS {
                return Err(whole(Trouble::Layers));
            }
            let layer = index + 1;
            let wrong = |trouble, shape| DrawingError {
                trouble,
                layer,
                shape,
            };
            let text = text.trim();
            let (colour, shapes) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
            let paint = if colour.eq_ignore_ascii_case("tint") {
                Paint::Tint
            } else {
                let digits = colour.strip_prefix('#').filter(|digits| {
                    digits.len() == 6 && digits.bytes().all(|digit| digit.is_ascii_hexdigit())
                });
                match digits.and_then(|digits| u32::from_str_radix(digits, 16).ok()) {
                    Some(value) => Paint::Fixed(Color::hex(value)),
                    None => return Err(wrong(Trouble::Colour, 0)),
                }
            };
            if shapes.trim().is_empty() {
                return Err(wrong(Trouble::Empty, 0));
            }
            let mut read = Vec::new();
            for (index, text) in shapes.split(',').enumerate() {
                if index == MAX_SHAPES {
                    return Err(wrong(Trouble::Shapes, 0));
                }
                let shape = index + 1;
                let text = text.trim();
                let (text, cuts) = match text.strip_prefix('-') {
                    Some(rest) => (rest.trim_start(), true),
                    None => (text, false),
                };
                let mut words = text.split_whitespace();
                let name = words.next().unwrap_or("");
                let mut measures = [0i64; 6];
                let mut count = 0;
                for word in words {
                    let measure = word
                        .parse::<i64>()
                        .ok()
                        .filter(|measure| (0..=MAX_MEASURE).contains(measure));
                    match (measure, measures.get_mut(count)) {
                        (None, _) => return Err(wrong(Trouble::Measure, shape)),
                        (Some(_), None) => return Err(wrong(Trouble::Measures, shape)),
                        (Some(measure), Some(place)) => *place = measure,
                    }
                    count += 1;
                }
                match Shape::new(&name.to_ascii_lowercase(), &measures[..count]) {
                    Ok(found) => read.push((found, cuts)),
                    Err(trouble) => return Err(wrong(trouble, shape)),
                }
            }
            layers.push(Layer {
                paint,
                shapes: read,
            });
        }
        Ok(Drawing { layers })
    }

    /// Turns the drawing into coverage values for a square of `size`
    /// pixels.
    fn rasterize(&self, size: usize) -> Picture {
        let paints: Vec<Paint> = self.layers.iter().map(|layer| layer.paint).collect();
        rasterize(size, &paints, |layer, at| {
            let mut covered = false;
            for &(shape, cuts) in &self.layers[layer].shapes {
                if shape.covers(at) {
                    covered = !cuts;
                }
            }
            covered
        })
    }
}

/// Why the note of a program names no icon that can be shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconError {
    /// It is not the name of a picture, and not a drawing either.
    Drawing(DrawingError),
    /// [`MAX_DRAWN`] different drawings have been read here already.
    NoRoom,
}

impl fmt::Display for IconError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IconError::Drawing(error) => write!(
                f,
                "it is not the name of a picture, and as a drawing it cannot be read: {error}"
            ),
            IconError::NoRoom => write!(
                f,
                "{MAX_DRAWN} different drawings are kept already, and there is no room for another"
            ),
        }
    }
}

/// How many different drawings are kept at most. They are never given up:
/// an icon that stands for one stays good for as long as the system, or the
/// program, runs.
pub const MAX_DRAWN: usize = 48;

/// A drawing that was read, with the pictures made of it.
struct Drawn {
    description: String,
    drawing: Drawing,
    pictures: [InitCell<Picture>; KEPT_SIZES.len()],
}

/// The drawings that were read, in the order they came in.
static DRAWN: [InitCell<Drawn>; MAX_DRAWN] = [const { InitCell::new() }; MAX_DRAWN];

/// The icon that stands for the drawing with this description, which is
/// read and kept if it was not before.
fn drawn(description: &str) -> Result<Icon, IconError> {
    keep(&DRAWN, description).map(Icon::Drawn)
}

/// The place in `table` of the drawing with this description, which is
/// read and put in the first free place if it was not there before.
fn keep(table: &[InitCell<Drawn>], description: &str) -> Result<u8, IconError> {
    // What the description says is read once, and only if it has to be: a
    // drawing that is kept already needs no reading.
    let mut read = None;
    for (place, cell) in table.iter().enumerate() {
        if cell.get().is_none() {
            let drawing = match read.take() {
                Some(drawing) => drawing,
                None => Drawing::parse(description).map_err(IconError::Drawing)?,
            };
            let entry = Drawn {
                description: String::from(description),
                drawing,
                pictures: [const { InitCell::new() }; KEPT_SIZES.len()],
            };
            // Somebody else may take the place at this very moment: then it
            // is looked at like every place that is taken.
            if let Err(entry) = cell.set(entry) {
                read = Some(entry.drawing);
            }
        }
        if cell
            .get()
            .is_some_and(|kept| kept.description == description)
        {
            return Ok(place as u8);
        }
    }
    // No room. One who asks with a mistake in the description still hears
    // of the mistake first.
    if read.is_none() {
        Drawing::parse(description).map_err(IconError::Drawing)?;
    }
    Err(IconError::NoRoom)
}

/// An icon at one size: its layers as pixels.
type Picture = Vec<(Paint, Vec<u8>)>;

/// The sizes pictures are kept for.
const KEPT_SIZES: [usize; 3] = [SMALL, LARGE, HUGE];

/// The pictures that were made of the icons with a name, by icon and by
/// size. Each is written once, by whoever needs it first, and only read
/// from then on.
static PICTURES: [InitCell<Picture>; ALL.len() * KEPT_SIZES.len()] =
    [const { InitCell::new() }; ALL.len() * KEPT_SIZES.len()];

/// Where the picture of an icon at a size is kept, if pictures of that size
/// are kept at all.
fn kept(icon: Icon, size: usize) -> Option<&'static InitCell<Picture>> {
    let index = KEPT_SIZES.iter().position(|&kept| kept == size)?;
    match icon {
        Icon::Drawn(place) => DRAWN.get(place as usize)?.get()?.pictures.get(index),
        named => PICTURES.get(named.number() as usize * KEPT_SIZES.len() + index),
    }
}

/// The picture of an icon at one of the sizes that are kept, made now if
/// nobody needed it before.
fn picture(icon: Icon, size: usize) -> Option<&'static Picture> {
    let cell = kept(icon, size)?;
    if cell.get().is_none() {
        // Two that come here at the same moment both make the picture, and
        // one of the two is dropped.
        let _ = cell.set(icon.rasterize(size));
    }
    cell.get()
}

/// Makes the pictures of every icon at the sizes of lists and of the
/// taskbar, so that drawing the first one does not have to. Returns the
/// number of pictures.
pub fn init() -> usize {
    let mut count = 0;
    for icon in ALL {
        for size in SIZES {
            count += picture(icon, size).is_some() as usize;
        }
    }
    count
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
    match picture(icon, size) {
        Some(picture) => paint_layers(canvas, picture),
        // A size no pictures are kept for: drawn on the spot.
        None => paint_layers(canvas, &icon.rasterize(size)),
    }
}

/// Draws an icon like [`draw`], but faint: `opacity` says how much of it
/// shows, 255 for all of it. What is below shows through every part of the
/// icon alike: its layers are laid over each other first, and the whole is
/// made faint. For a thing that is shown on its way, as an icon is that
/// goes with the pointer.
pub fn draw_faint(
    canvas: &mut Canvas<'_>,
    icon: Icon,
    size: usize,
    x: i32,
    y: i32,
    tint: Color,
    opacity: u8,
) {
    let made;
    let layers: &Picture = match picture(icon, size) {
        Some(picture) => picture,
        None => {
            made = icon.rasterize(size);
            &made
        }
    };
    if size == 0 || opacity == 0 {
        return;
    }
    let blender = Blender::current();
    for pixel in 0..size * size {
        // The colour of the layers at this pixel, and how much of the
        // pixel they cover together.
        let mut color = tint;
        let mut covered = 0u32;
        for (paint, mask) in layers {
            let coverage = u32::from(mask.get(pixel).copied().unwrap_or(0));
            if coverage == 0 {
                continue;
            }
            let above = match paint {
                Paint::Tint => tint,
                Paint::Fixed(own) => *own,
            };
            let below = covered * (255 - coverage) / 255;
            let both = coverage + below;
            color = if covered == 0 {
                above
            } else {
                color.blend(above, (coverage * 255 / both) as u8)
            };
            covered = both;
        }
        let alpha = (covered * u32::from(opacity) / 255) as u8;
        canvas.blend_pixel(
            x + (pixel % size) as i32,
            y + (pixel / size) as i32,
            color.to_native(),
            alpha,
            &blender,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_number_of_an_icon_is_its_place_in_the_list() {
        for (place, icon) in ALL.into_iter().enumerate() {
            assert_eq!(icon.number() as usize, place);
            assert_eq!(Icon::from_number(place as u8), Some(icon));
        }
        assert_eq!(Icon::from_number(ALL.len() as u8), None);
        // A drawing has no number of its own, and no number gives one.
        assert_eq!(Icon::Drawn(3).number(), DRAWN_NUMBER);
        assert_eq!(Icon::from_number(DRAWN_NUMBER), None);
    }

    #[test]
    fn every_icon_has_a_name_of_its_own() {
        for (place, icon) in ALL.into_iter().enumerate() {
            let name = icon.name().unwrap();
            assert_eq!(name, NAMES[place]);
            assert_eq!(Icon::from_name(name), Some(icon));
            assert_eq!(Icon::from_name(&name.to_ascii_uppercase()), Some(icon));
            assert_eq!(Icon::from_description(name), Ok(icon));
            assert!(
                name.bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte == b'-'),
                "{name}"
            );
            assert_eq!(
                NAMES.iter().filter(|other| **other == name).count(),
                1,
                "{name}"
            );
        }
        assert_eq!(Icon::from_name("no-such-picture"), None);
        assert_eq!(Icon::from_name(""), None);
        assert_eq!(Icon::Drawn(0).name(), None);
    }

    #[test]
    fn a_drawing_is_read_from_its_description() {
        let drawing = Drawing::parse(
            "#2C6CB0 block 2 2 60 60 14; tint ring 32 32 18 5, LINE 32 32 32 20 5 , - disc 32 32 3",
        )
        .unwrap();
        assert_eq!(
            drawing,
            Drawing {
                layers: alloc::vec![
                    Layer {
                        paint: Paint::Fixed(Color::hex(0x2C6CB0)),
                        shapes: alloc::vec![(
                            Shape::Block {
                                x: 2,
                                y: 2,
                                w: 60,
                                h: 60,
                                radius: 14
                            },
                            false
                        )],
                    },
                    Layer {
                        paint: Paint::Tint,
                        shapes: alloc::vec![
                            (
                                Shape::Ring {
                                    cx: 32,
                                    cy: 32,
                                    radius: 18,
                                    width: 5
                                },
                                false
                            ),
                            (
                                Shape::Line {
                                    x0: 32,
                                    y0: 32,
                                    x1: 32,
                                    y1: 20,
                                    width: 5
                                },
                                false
                            ),
                            (
                                Shape::Disc {
                                    cx: 32,
                                    cy: 32,
                                    radius: 3
                                },
                                true
                            ),
                        ],
                    },
                ],
            }
        );
        assert!(Drawing::parse("  #ffffff outline 6 10 52 44 6 5  ").is_ok());
    }

    #[test]
    fn a_description_that_is_no_drawing_is_refused_with_the_place_of_the_trouble() {
        let long = alloc::format!("tint disc 32 32 8{}", ", disc 1 1 1".repeat(100));
        let many_layers = "tint disc 1 1 1; ".repeat(MAX_LAYERS) + "tint disc 1 1 1";
        let many_shapes = alloc::format!("tint disc 1 1 1{}", ", disc 1 1 1".repeat(MAX_SHAPES));
        for (description, trouble, layer, shape, words) in [
            ("", Trouble::Empty, 0, 0, "there is nothing in it"),
            ("   ", Trouble::Empty, 0, 0, "there is nothing in it"),
            (
                long.as_str(),
                Trouble::TooLong,
                0,
                0,
                "it is longer than 1024 characters",
            ),
            (
                many_layers.as_str(),
                Trouble::Layers,
                0,
                0,
                "it has more than 8 layers",
            ),
            (
                "disc 32 32 8",
                Trouble::Colour,
                1,
                0,
                "layer 1: it does not begin with a colour (#RRGGBB, or tint)",
            ),
            (
                "#12345 disc 32 32 8",
                Trouble::Colour,
                1,
                0,
                "layer 1: it does not begin with a colour (#RRGGBB, or tint)",
            ),
            (
                "tint disc 1 1 1; #GGGGGG disc 1 1 1",
                Trouble::Colour,
                2,
                0,
                "layer 2: it does not begin with a colour (#RRGGBB, or tint)",
            ),
            (
                "#+12345 disc 1 1 1",
                Trouble::Colour,
                1,
                0,
                "layer 1: it does not begin with a colour (#RRGGBB, or tint)",
            ),
            ("tint", Trouble::Empty, 1, 0, "layer 1: it has no shapes"),
            (
                "tint disc 1 1 1;",
                Trouble::Colour,
                2,
                0,
                "layer 2: it does not begin with a colour (#RRGGBB, or tint)",
            ),
            (
                many_shapes.as_str(),
                Trouble::Shapes,
                1,
                0,
                "layer 1: it has more than 32 shapes",
            ),
            (
                "tint star 1 2 3",
                Trouble::Shape,
                1,
                1,
                "layer 1, shape 1: it is none of disc, ring, line, block and outline",
            ),
            (
                "tint disc 1 1 1,",
                Trouble::Shape,
                1,
                2,
                "layer 1, shape 2: it is none of disc, ring, line, block and outline",
            ),
            (
                "tint disc 1 1",
                Trouble::Measures,
                1,
                1,
                "layer 1, shape 1: it has more or fewer measures than the shape needs",
            ),
            (
                "tint disc 1 1 1, line 1 2 3 4 5 6",
                Trouble::Measures,
                1,
                2,
                "layer 1, shape 2: it has more or fewer measures than the shape needs",
            ),
            (
                "tint disc 1 1 1 1 1 1 1",
                Trouble::Measures,
                1,
                1,
                "layer 1, shape 1: it has more or fewer measures than the shape needs",
            ),
            (
                "tint disc 1 1 65",
                Trouble::Measure,
                1,
                1,
                "layer 1, shape 1: a measure is not a whole number from 0 to 64",
            ),
            (
                "tint disc 1 -1 5",
                Trouble::Measure,
                1,
                1,
                "layer 1, shape 1: a measure is not a whole number from 0 to 64",
            ),
            (
                "tint disc 1 1.5 5",
                Trouble::Measure,
                1,
                1,
                "layer 1, shape 1: a measure is not a whole number from 0 to 64",
            ),
        ] {
            let error = Drawing::parse(description).unwrap_err();
            assert_eq!(
                (error.trouble, error.layer, error.shape),
                (trouble, layer, shape),
                "{description:?}"
            );
            assert_eq!(alloc::format!("{error}"), words, "{description:?}");
        }
    }

    #[test]
    fn a_shape_with_a_minus_takes_away() {
        let whole = Drawing::parse("tint disc 32 32 28")
            .unwrap()
            .rasterize(SMALL);
        let holed = Drawing::parse("tint disc 32 32 28, -disc 32 32 12")
            .unwrap()
            .rasterize(SMALL);
        let centre = SMALL * (SMALL / 2) + SMALL / 2;
        assert_eq!(whole[0].1[centre], 255);
        assert_eq!(holed[0].1[centre], 0);
        // Half way out, both are painted.
        let ring = SMALL * (SMALL / 2) + 2;
        assert_eq!(whole[0].1[ring], 255);
        assert_eq!(holed[0].1[ring], 255);
        // A shape that adds after one that took away paints again.
        let filled = Drawing::parse("tint disc 32 32 28, -disc 32 32 12, disc 32 32 8")
            .unwrap()
            .rasterize(SMALL);
        assert_eq!(filled[0].1[centre], 255);
    }

    #[test]
    fn the_drawing_of_a_program_becomes_an_icon_once() {
        let description = "#2E8B6A block 4 6 56 52 10; #FFFFFF line 12 34 52 34 5";
        let icon = Icon::from_description(description).unwrap();
        assert!(matches!(icon, Icon::Drawn(_)));
        assert_eq!(
            Icon::from_description(&alloc::format!("  {description} ")),
            Ok(icon)
        );
        let other =
            Icon::from_description("#2E8B6A block 4 6 56 52 10; #FFFFFF line 12 30 52 30 5")
                .unwrap();
        assert_ne!(other, icon);

        // It is drawn like every other icon, and its pictures are kept.
        for size in KEPT_SIZES {
            let layers = icon.rasterize(size);
            assert_eq!(layers.len(), 2);
            assert_eq!(layers[0].0, Paint::Fixed(Color::hex(0x2E8B6A)));
            assert!(layers.iter().all(|(_, mask)| mask.len() == size * size
                && mask.iter().any(|&coverage| coverage >= 128)));
            let first = picture(icon, size).unwrap() as *const Picture;
            assert_eq!(picture(icon, size).unwrap() as *const Picture, first);
        }
        assert!(picture(icon, 17).is_none());

        // What is neither a name nor a drawing is refused, in words.
        let error = Icon::from_description("clock-face").unwrap_err();
        assert_eq!(
            alloc::format!("{error}"),
            "it is not the name of a picture, and as a drawing it cannot be read: layer 1: it does not begin with a colour (#RRGGBB, or tint)"
        );
        // An icon that stands for no drawing shows nothing, and nothing
        // goes wrong.
        assert!(Icon::Drawn(MAX_DRAWN as u8).rasterize(SMALL).is_empty());
    }

    #[test]
    fn there_is_room_for_so_many_drawings_and_no_more() {
        let table: [InitCell<Drawn>; 3] = [const { InitCell::new() }; 3];
        assert_eq!(keep(&table, "tint disc 32 32 1"), Ok(0));
        assert_eq!(keep(&table, "tint disc 32 32 2"), Ok(1));
        assert_eq!(keep(&table, "tint disc 32 32 1"), Ok(0));
        assert_eq!(keep(&table, "tint disc 32 32 3"), Ok(2));
        assert_eq!(keep(&table, "tint disc 32 32 4"), Err(IconError::NoRoom));
        // One that was kept is still found, and a mistake is still told.
        assert_eq!(keep(&table, "tint disc 32 32 2"), Ok(1));
        assert!(matches!(
            keep(&table, "tint star"),
            Err(IconError::Drawing(_))
        ));
        assert_eq!(
            alloc::format!("{}", IconError::NoRoom),
            "48 different drawings are kept already, and there is no room for another"
        );
        // A mistake takes no place.
        let table: [InitCell<Drawn>; 1] = [const { InitCell::new() }; 1];
        assert!(matches!(
            keep(&table, "tint star"),
            Err(IconError::Drawing(_))
        ));
        assert_eq!(keep(&table, "tint disc 32 32 1"), Ok(0));
    }

    #[test]
    fn every_icon_shows_something_at_every_size() {
        for icon in ALL {
            for size in KEPT_SIZES {
                let layers = icon.rasterize(size);
                assert!(!layers.is_empty(), "{icon:?}");
                for (_, mask) in &layers {
                    assert_eq!(mask.len(), size * size);
                }
                assert!(
                    layers
                        .iter()
                        .any(|(_, mask)| mask.iter().any(|&coverage| coverage >= 128)),
                    "{icon:?} at {size}"
                );
            }
        }
    }

    #[test]
    fn pictures_are_made_once_and_kept() {
        let first = picture(Icon::Folder, SMALL).unwrap() as *const Picture;
        let second = picture(Icon::Folder, SMALL).unwrap() as *const Picture;
        assert_eq!(first, second);
        assert!(picture(Icon::Folder, 17).is_none());
        assert!(init() >= ALL.len() * SIZES.len());
    }
}
