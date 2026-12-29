//! Drawing for DuffOS.
//!
//! Everything here works on pixels in memory and knows nothing about where
//! they end up: the kernel draws the desktop, the frames of the windows
//! and the panic screen with it, and every program draws what its window
//! shows. Both sides carry this code, so that a button looks the same
//! wherever it is drawn.
//!
//! * [`color`]: a colour, how a pixel of the screen is laid out, and how
//!   two pixels are mixed. The layout is set once ([`color::set_layout`]):
//!   by the kernel when it learns about the framebuffer, by a program when
//!   it is told what the kernel found.
//! * [`canvas`]: rectangles, text, pictures and rounded shapes on a buffer
//!   of pixels, clipped to its bounds.
//! * [`font`]: the one font, in two weights, and the files with the letters
//!   that are not built in.
//! * [`glyphs`]: finished letters, kept for the next time.
//! * [`grid`]: the measures of a grid of characters, as a terminal shows.
//! * [`painter`]: the canvas in the terms of the look: surfaces, lines,
//!   shadows, text in the colours of [`theme`].
//! * [`resize`]: pictures made larger and smaller.
//! * [`view`]: how a picture lies in a part of a window, moved, turned and in any size.
//! * [`theme`]: the colours and measures of DuffOS.
//! * [`icons`]: the pictures, described by shapes and turned into pixels
//!   when they are first needed.
//! * [`controls`]: buttons, switches, text fields, scroll bars, and what a
//!   panel is made of.
//! * [`scene`]: things that lie over each other, painted with as little work as they need: what
//!   [`damage`] says has to be painted, below the [`pointer`] of the mouse.
//! * [`screen`]: the memory of the screen, which is only written to, and [`scroll`]: lines of
//!   text that move up on it all the same.
//! * [`frame`]: what the desktop puts around the picture of a window.
//! * [`window`]: what happens to a window, as its program is told, and how
//!   that crosses the border between the kernel and a program.
//! * [`inbox`]: what of that waits for the program, and what is given up if it
//!   does not keep up.
//! * [`menu`]: the items of a menu, which a program hands to the desktop, and [`rows`]: where they
//!   are on the screen, and what of a menu shows that is longer than the screen is high.
//!
//! Whole numbers only: the kernel does not use floating point, and most programs
//! are built without the registers for it.

#![no_std]

extern crate alloc;

pub mod canvas;
pub mod color;
pub mod controls;
pub mod damage;
mod extra;
pub mod font;
pub mod frame;
pub mod glyphs;
pub mod grid;
pub mod icons;
pub mod inbox;
pub mod menu;
mod once;
pub mod painter;
pub mod pointer;
pub mod resize;
pub mod rows;
pub mod scene;
pub mod screen;
pub mod scroll;
pub mod theme;
pub mod view;
pub mod window;
