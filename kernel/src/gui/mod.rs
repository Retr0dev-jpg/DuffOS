//! Graphics: the bitmap font, drawing primitives, the boot text console and
//! the desktop with its windows, its taskbar and its menus.

// The drawing code is shared with the programs: see the `duffos-gfx` crate.
pub use duffos_gfx::{canvas, font, icons, painter, theme};

pub mod carry;
pub mod console;
pub mod desktop;
pub mod fonts;
pub mod menu;
pub mod preview;
#[cfg(feature = "test-mirror")]
pub mod timing;
pub mod window;
