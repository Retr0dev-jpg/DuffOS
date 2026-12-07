//! What the kernel knows about the screen and the sizes it could have.
//!
//! The size of the screen is fixed for as long as the system runs: only the
//! firmware can change it, and the firmware is left behind early in the
//! boot. What the boot found out is kept here, for the Settings program,
//! which lets the user choose the size for the next start.

use duffos_kcore::display::Size;

use crate::sync::InitCell;

/// Sizes that are remembered at most; a firmware that offers more loses the
/// ones that come last in its list.
pub const MAX_SIZES: usize = 48;

/// The sizes the firmware offers, each once, the smallest first.
#[derive(Clone, Copy)]
pub struct SizeList {
    sizes: [Size; MAX_SIZES],
    len: usize,
}

impl SizeList {
    pub const fn new() -> Self {
        Self {
            sizes: [Size::new(0, 0); MAX_SIZES],
            len: 0,
        }
    }

    /// Puts a size where it belongs in the order, unless it is there
    /// already or the list is full.
    pub fn insert(&mut self, size: Size) {
        let key = |size: Size| (size.width, size.height);
        let at = self.sizes[..self.len].partition_point(|other| key(*other) < key(size));
        if self.len == MAX_SIZES || self.sizes[..self.len].get(at) == Some(&size) {
            return;
        }
        self.sizes.copy_within(at..self.len, at + 1);
        self.sizes[at] = size;
        self.len += 1;
    }

    pub fn as_slice(&self) -> &[Size] {
        &self.sizes[..self.len]
    }
}

/// What the boot found out about the screen.
#[derive(Clone, Copy)]
pub struct Display {
    /// The size in use.
    pub current: Size,
    /// The size the screen names as its own, if the firmware passes it on.
    pub native: Option<Size>,
    /// The sizes that can be asked for at the next start.
    pub sizes: SizeList,
}

static DISPLAY: InitCell<Display> = InitCell::new();

/// Records what the boot found out. Later calls are ignored.
pub fn register(display: Display) {
    let _ = DISPLAY.set(display);
}

/// What the boot found out about the screen, if there is one.
pub fn get() -> Option<&'static Display> {
    DISPLAY.get()
}
