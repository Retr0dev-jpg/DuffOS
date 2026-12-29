//! What the kernel knows about the screen and the sizes it could have.
//!
//! The boot finds out what the firmware offers, and chooses one of those sizes. The firmware is
//! left behind early, so without a driver for the display adapter the size stays
//! what it is until the next start. With one ([`crate::drivers::screen`]) the size changes
//! while the system runs, to any that the driver can set.

use duffos_kcore::display::{self as sizes, Size};

use crate::drivers::framebuffer;
use crate::sync::InitCell;

/// Sizes that are remembered at most; a firmware that offers more loses the
/// ones that come last in its list.
pub const MAX_SIZES: usize = 48;

/// Sizes of the screen, each once, the smallest first.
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
    /// The size the screen names as its own, if the firmware passes it on.
    pub native: Option<Size>,
    /// The sizes the firmware offers.
    pub sizes: SizeList,
}

static DISPLAY: InitCell<Display> = InitCell::new();
/// The sizes that can be set at once: empty without a driver.
static LIVE: InitCell<SizeList> = InitCell::new();

/// Records what the boot found out. Later calls are ignored.
pub fn register(display: Display) {
    let _ = DISPLAY.set(display);
}

/// Records what the driver of the display adapter can set. Later calls are ignored.
pub fn set_live_sizes(sizes: SizeList) {
    let _ = LIVE.set(sizes);
}

/// Whether the size of the screen can be changed while the system runs.
pub fn is_live() -> bool {
    LIVE.get().is_some()
}

/// The size of the screen now, if there is one.
pub fn current() -> Option<Size> {
    framebuffer::info().map(|screen| Size::new(screen.width as u32, screen.height as u32))
}

/// The size the screen names as its own.
pub fn native() -> Option<Size> {
    DISPLAY.get()?.native
}

/// The sizes the firmware offers.
pub fn firmware_sizes() -> &'static [Size] {
    DISPLAY.get().map_or(&[], |display| display.sizes.as_slice())
}

/// The sizes the screen can be given: at once with a driver, at the next start without.
pub fn sizes() -> &'static [Size] {
    LIVE.get().map_or(firmware_sizes(), SizeList::as_slice)
}

/// The size the screen has after a restart if `chosen` is set, or if the choice is left to the
/// system. The firmware sets it if it can, and the driver what only the driver can.
pub fn after_restart(chosen: Option<Size>) -> Option<Size> {
    // A test build for the smallest screen takes that one, whatever is set.
    if cfg!(feature = "small-screen") {
        return current();
    }
    if chosen.is_some_and(|size| sizes().contains(&size)) {
        return chosen;
    }
    sizes::choose(firmware_sizes(), chosen, native(), sizes::DEFAULT_LIMIT).map(|choice| choice.size)
}
