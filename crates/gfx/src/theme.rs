//! The look of DuffOS: one set of colours and measures for the desktop, the
//! windows, the taskbar, the menus, the dialogs and every program.
//!
//! Light and calm: white where content is, a pale blue-grey around it, soft
//! borders, slightly rounded corners, one accent colour. Or dark, for who
//! prefers that: the same with the greys turned round. Which of the two it
//! is, and which colour the accent is, the user chooses.
//!
//! Whoever draws does not have to know. A colour of this module is not a
//! value but a **role**: the ground of content, text that matters less. What
//! that looks like is looked up in the palette in use at the moment something
//! is drawn with it, and [`use_palette`] changes the palette. What was drawn
//! before stays as it is until it is drawn again.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use duffos_kcore::settings::{Accent, Backdrop, Theme};

use crate::color::Color;

// --- Roles and palettes --------------------------------------------------------

/// Makes the roles out of a list: for each what it is for, the name it is
/// drawn with, its name among the roles, and its colour in the light theme
/// and in the dark one.
macro_rules! roles {
    ($($(#[doc = $doc:literal])* $color:ident, $role:ident: $light:literal, $dark:literal;)*) => {
        /// What a colour is for: a place in a palette.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u8)]
        pub(crate) enum Role {
            $($role,)*
        }

        /// The colours of the roles in the light theme and in the dark one.
        /// The roles of the accent have those of [`Accent::Blue`] here.
        const COLOURS: &[(u32, u32)] = &[$(($light, $dark),)*];

        $($(#[doc = $doc])* pub const $color: Color = Color::of(Role::$role, $light);)*
    };
}

roles! {
    /// The desktop behind the windows, as it is unless the user chooses
    /// another of the colours of [`backdrop`].
    DESKTOP, Mist: 0xD7E4E9, 0x22303A;
    /// The other colours of the desktop, which [`backdrop`] gives out.
    SAND, Sand: 0xEBE3D2, 0x35302A;
    SAGE, Sage: 0xD9E6D8, 0x26332B;
    LILAC, Lilac: 0xE1DDEE, 0x2E2A3A;
    SLATE, Slate: 0xC5D0D8, 0x28313A;

    /// Where content is shown: lists, text, menus, dialogs.
    SURFACE, Surface: 0xFFFFFF, 0x1E252B;
    /// What surrounds content: title bars, toolbars, sidebars, the taskbar.
    CHROME, Chrome: 0xECF2F4, 0x29323A;
    /// The same for a window that is not in front.
    CHROME_INACTIVE, ChromeInactive: 0xF3F6F8, 0x232B32;

    /// Text.
    TEXT, Text: 0x1B2733, 0xE4EAEE;
    /// Text that matters less: sizes, dates, hints, the titles of windows
    /// behind.
    TEXT_MUTED, TextMuted: 0x62727D, 0xA3B0B9;
    /// Text of something that cannot be used right now.
    TEXT_FAINT, TextFaint: 0xA3AFB7, 0x66747E;

    /// The one colour that stands out, as the ground for something written
    /// on it with [`ON_ACCENT`]: the button the user most likely wants.
    ACCENT, Accent: 0x2C6CB0, 0x3A77BB;
    /// The same colour where nothing is written on it: the line around what
    /// has the keyboard, the mark of what is chosen, the part of a bar that
    /// is full. In the dark theme it is lighter, or a line of it would be
    /// lost.
    ACCENT_MARK, AccentMark: 0x2C6CB0, 0x7DB0EA;
    /// Text on [`ACCENT`] and on [`DANGER_GROUND`].
    ON_ACCENT, OnAccent: 0xFFFFFF, 0xFFFFFF;
    /// Text on a button that would have the accent and cannot be used right
    /// now: such a button has the colour of [`BORDER`].
    ON_DISABLED, OnDisabled: 0xFFFFFF, 0x8895A0;
    /// The part of a switch that moves.
    KNOB, Knob: 0xFFFFFF, 0xE4EAEE;
    /// Background of the selected row, and of selected text.
    SELECTION, Selection: 0xD2E3F5, 0x294460;

    /// Background of what the pointer is over, on [`SURFACE`].
    HOVER, Hover: 0xEDF3F7, 0x27313A;
    /// Background of what the pointer is over, on [`CHROME`].
    HOVER_CHROME, HoverChrome: 0xDDE7EC, 0x35414B;
    /// Background of what is being pressed.
    PRESSED, Pressed: 0xCDDAE1, 0x3F4D58;

    /// What went wrong, or is about to: text and marks.
    DANGER, Danger: 0xD6494A, 0xF08484;
    /// What the close button turns to under the pointer.
    DANGER_GROUND, DangerGround: 0xD6494A, 0xD6494A;
    /// What went well: the opposite of [`DANGER`].
    GOOD, Good: 0x2E8B6A, 0x4DB38C;

    /// Lines around windows, menus, fields and buttons.
    BORDER, Border: 0xBAC7CE, 0x46545F;
    /// Lines that only separate: between rows, between a bar and content.
    DIVIDER, Divider: 0xDCE4E8, 0x333E47;
    /// What is laid over something to make it darker.
    SHADE, Shade: 0x1B2733, 0x000000;

    /// The dark parts of the icons that have colours of their own: they
    /// would not be seen on the ground of the dark theme.
    ICON_SLATE, IconSlate: 0x2F3E4B, 0x5E7589;
    ICON_STEEL, IconSteel: 0x5B7083, 0x8297A8;
    ICON_BLUE, IconBlue: 0x2C6CB0, 0x3A77BB;
}

/// The colours the user can give the desktop: all of them pale in the light
/// theme and dark in the other, so that the names of the icons stay easy to
/// read on them.
pub const fn backdrop(backdrop: Backdrop) -> Color {
    match backdrop {
        Backdrop::Mist => DESKTOP,
        Backdrop::Sand => SAND,
        Backdrop::Sage => SAGE,
        Backdrop::Lilac => LILAC,
        Backdrop::Slate => SLATE,
    }
}

/// The colours of an accent: [`ACCENT`], [`ACCENT_MARK`] and [`SELECTION`].
const fn of_accent(theme: Theme, accent: Accent) -> [u32; 3] {
    match (theme, accent) {
        (Theme::Light, Accent::Blue) => [0x2C6CB0, 0x2C6CB0, 0xD2E3F5],
        (Theme::Light, Accent::Teal) => [0x1C7477, 0x1C7477, 0xCFE2E2],
        (Theme::Light, Accent::Green) => [0x2B7A4B, 0x2B7A4B, 0xD2E3D9],
        (Theme::Light, Accent::Violet) => [0x6A50B0, 0x6A50B0, 0xDFDAEE],
        (Theme::Light, Accent::Rose) => [0xAD3B62, 0xAD3B62, 0xEED5DE],
        (Theme::Light, Accent::Amber) => [0x9A5B10, 0x9A5B10, 0xEADCCC],
        (Theme::Light, Accent::Graphite) => [0x4C5D69, 0x4C5D69, 0xD9DDDF],
        (Theme::Dark, Accent::Blue) => [0x3A77BB, 0x7DB0EA, 0x294460],
        (Theme::Dark, Accent::Teal) => [0x21807F, 0x5FBDB9, 0x20474D],
        (Theme::Dark, Accent::Green) => [0x32855A, 0x6FC08F, 0x25473C],
        (Theme::Dark, Accent::Violet) => [0x7B63C4, 0xB3A0F0, 0x3F3B61],
        (Theme::Dark, Accent::Rose) => [0xBD4C74, 0xEB8FAE, 0x563345],
        (Theme::Dark, Accent::Amber) => [0xA4661B, 0xDBA860, 0x4F3D26],
        (Theme::Dark, Accent::Graphite) => [0x5F7280, 0xA3B1BC, 0x354049],
    }
}

/// What a role looks like with a theme and an accent, as `0xRRGGBB`.
const fn colour_of(place: usize, theme: Theme, accent: Accent) -> u32 {
    const ACCENT: usize = Role::Accent as usize;
    const MARK: usize = Role::AccentMark as usize;
    const SELECTION: usize = Role::Selection as usize;
    match place {
        ACCENT => of_accent(theme, accent)[0],
        MARK => of_accent(theme, accent)[1],
        SELECTION => of_accent(theme, accent)[2],
        _ => match theme {
            Theme::Light => COLOURS[place].0,
            Theme::Dark => COLOURS[place].1,
        },
    }
}

/// The palette in use. The light one with the accent `Blue` until somebody
/// says otherwise, so that a role always has a colour.
static PALETTE: [AtomicU32; COLOURS.len()] = {
    let mut palette = [const { AtomicU32::new(0) }; COLOURS.len()];
    let mut place = 0;
    while place < palette.len() {
        palette[place] = AtomicU32::new(COLOURS[place].0);
        place += 1;
    }
    palette
};
/// Whether the palette in use is a dark one.
static DARK: AtomicBool = AtomicBool::new(false);

/// Changes what the roles look like. What is on the screen does not follow
/// by itself: it has to be drawn again.
pub fn use_palette(theme: Theme, accent: Accent) {
    for (place, colour) in PALETTE.iter().enumerate() {
        colour.store(colour_of(place, theme, accent), Ordering::Relaxed);
    }
    DARK.store(theme == Theme::Dark, Ordering::Release);
}

/// Whether the dark theme is in use, for the few things that are more than a
/// colour.
pub fn is_dark() -> bool {
    DARK.load(Ordering::Acquire)
}

/// What a role looks like now, as `0xRRGGBB`.
pub(crate) fn in_use(place: usize) -> u32 {
    PALETTE[place].load(Ordering::Relaxed)
}

/// What a colour looks like with a theme and an accent that need not be in
/// use: for who shows what there is to choose from.
pub fn shown_in(color: Color, theme: Theme, accent: Accent) -> Color {
    match color.place() {
        Some(place) => Color::hex(colour_of(place, theme, accent)),
        None => color,
    }
}

// --- Measures ------------------------------------------------------------------

/// Radius of the corners of windows, menus and dialogs.
pub const RADIUS_PANEL: i32 = 8;
/// Radius of the corners of buttons, fields and highlighted rows.
pub const RADIUS_CONTROL: i32 = 5;

/// Blank space between the edge of an area and what is in it.
pub const PADDING: i32 = 10;
/// Height of a row in a list or a menu.
pub const ROW_HEIGHT: i32 = 26;
/// Height of a button or a text field.
pub const CONTROL_HEIGHT: i32 = 28;
/// Height of a toolbar.
pub const TOOLBAR_HEIGHT: i32 = 44;
/// Height of the line at the bottom of a window that sums it up.
pub const STATUS_HEIGHT: i32 = 26;
/// Width of a scroll bar.
pub const SCROLLBAR: i32 = 12;

/// How far the shadow of a window or a menu reaches.
pub const SHADOW_SPREAD: i32 = 18;
/// How far below its window a shadow lies.
pub const SHADOW_OFFSET: i32 = 4;
/// Darkness of the shadow of the window in front, of 255, on the light
/// desktop; [`shadow`] says what it is on the dark one.
pub const SHADOW_FOCUSED: u8 = 46;
/// Darkness of the shadows of the other windows and of menus.
pub const SHADOW_PLAIN: u8 = 24;

/// How dark a shadow is drawn that is to look as dark as `strength` says: on
/// a dark ground it takes more of it to be seen at all.
pub fn shadow(strength: u8) -> u8 {
    if is_dark() { strength.saturating_mul(3) } else { strength }
}

#[cfg(test)]
mod tests;
