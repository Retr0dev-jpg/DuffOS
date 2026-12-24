//! A program with a window.
//!
//! A program that says in its note that it wants a window
//! (`window: "640x400"` in [`crate::program!`]) finds one made when it
//! starts ([`window::Window::open`]). It draws what the window shows with
//! the same code the desktop draws with, which is the `duffos-gfx` crate:
//! [`canvas`], [`font`], [`painter`], [`theme`] and [`icons`], and [`view`]
//! and [`resize`] for pictures in any size. The controls that every program
//! is made of (buttons, text fields, scroll bars, dialogs, the file picker)
//! are in [`widgets`].

pub use duffos_gfx::{canvas, color, font, grid, icons, painter, resize, theme, view};
/// The keys of the keyboard, as a window is told about them.
pub use duffos_kcore::keyboard;
/// Text that is being edited: what a text field and an editor are made of.
pub use duffos_text as text;

/// The items of a menu, which the program hands to the desktop
/// ([`window::Window::popup_menu`]).
pub mod menu {
    pub use duffos_gfx::menu::MenuItem;
}

pub mod widgets;
pub mod window;
