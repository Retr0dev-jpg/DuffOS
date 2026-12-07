//! The look of DuffOS: one set of colours and measures for the desktop, the
//! windows, the taskbar, the menus, the dialogs and every program.
//!
//! Light and calm: white where content is, a pale blue-grey around it, soft
//! borders, slightly rounded corners, one accent colour.

use duffos_kcore::settings::Backdrop;

use crate::drivers::framebuffer::Color;

/// The desktop behind the windows, as it is unless the user chooses
/// another of the colours below.
pub const DESKTOP: Color = Color::hex(0xD7E4E9);

/// The colours the user can give the desktop: all of them pale, so that the
/// names of the icons stay easy to read on them.
pub const fn backdrop(backdrop: Backdrop) -> Color {
    match backdrop {
        Backdrop::Mist => DESKTOP,
        Backdrop::Sand => Color::hex(0xEBE3D2),
        Backdrop::Sage => Color::hex(0xD9E6D8),
        Backdrop::Lilac => Color::hex(0xE1DDEE),
        Backdrop::Slate => Color::hex(0xC5D0D8),
    }
}
/// Where content is shown: lists, text, menus, dialogs.
pub const SURFACE: Color = Color::hex(0xFFFFFF);
/// What surrounds content: title bars, toolbars, sidebars, the taskbar.
pub const CHROME: Color = Color::hex(0xECF2F4);
/// The same for a window that is not in front.
pub const CHROME_INACTIVE: Color = Color::hex(0xF3F6F8);

/// Text.
pub const TEXT: Color = Color::hex(0x1B2733);
/// Text that matters less: sizes, dates, hints, the titles of windows behind.
pub const TEXT_MUTED: Color = Color::hex(0x62727D);
/// Text of something that cannot be used right now.
pub const TEXT_FAINT: Color = Color::hex(0xA3AFB7);

/// The one colour that stands out: what is selected, what has the keyboard.
pub const ACCENT: Color = Color::hex(0x2C6CB0);
/// Text on [`ACCENT`].
pub const ON_ACCENT: Color = Color::hex(0xFFFFFF);
/// Background of the selected row, and of selected text.
pub const SELECTION: Color = Color::hex(0xD2E3F5);
/// Background of what the pointer is over, on [`SURFACE`].
pub const HOVER: Color = Color::hex(0xEDF3F7);
/// Background of what the pointer is over, on [`CHROME`].
pub const HOVER_CHROME: Color = Color::hex(0xDDE7EC);
/// Background of what is being pressed.
pub const PRESSED: Color = Color::hex(0xCDDAE1);
/// What the close button turns to under the pointer.
pub const DANGER: Color = Color::hex(0xD6494A);

/// Lines around windows, menus, fields and buttons.
pub const BORDER: Color = Color::hex(0xBAC7CE);
/// Lines that only separate: between rows, between a bar and content.
pub const DIVIDER: Color = Color::hex(0xDCE4E8);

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
/// Darkness of the shadow of the window in front, of 255.
pub const SHADOW_FOCUSED: u8 = 46;
/// Darkness of the shadows of the other windows and of menus.
pub const SHADOW_PLAIN: u8 = 24;
