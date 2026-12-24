//! Whoever waits for a picture is asked again and again whether to go on.
//!
//! A large photograph takes a while to be read. The one who asked for it can do
//! something else for a moment each time it is asked, such as looking after its
//! window, and it can say that nobody wants the picture any more.

use core::cell::{Cell, RefCell};

use zune_jpeg::CancelCheck;

use crate::PictureError;

/// So many pixels are worked out between two questions, where it is this crate that
/// works them out. That is less than a thousandth of a second.
const PIECE: usize = 1 << 16;

pub struct Watch<'a> {
    go_on: RefCell<&'a mut dyn FnMut() -> bool>,
    stopped: Cell<bool>,
    /// The pixels worked out since the last question.
    pixels: Cell<usize>,
}

impl<'a> Watch<'a> {
    pub fn new(go_on: &'a mut dyn FnMut() -> bool) -> Self {
        Self { go_on: RefCell::new(go_on), stopped: Cell::new(false), pixels: Cell::new(0) }
    }

    /// Asks whether to go on. After the first no there is no other answer.
    pub fn goes_on(&self) -> bool {
        if !self.stopped.get() {
            let go_on = &mut *self.go_on.borrow_mut();
            self.stopped.set(!go_on());
        }
        !self.stopped.get()
    }

    /// So many pixels more are worked out. Asks if there are enough of them by now.
    pub fn worked(&self, pixels: usize) -> Result<(), PictureError> {
        self.pixels.set(self.pixels.get() + pixels);
        if self.pixels.get() < PIECE {
            return Ok(());
        }
        self.pixels.set(0);
        if self.goes_on() { Ok(()) } else { Err(PictureError::Stopped) }
    }

    /// What an error of a crate from outside comes to: if it gave up because it was
    /// to stop, the file has no part in that.
    pub fn or(&self, error: PictureError) -> PictureError {
        if self.stopped.get() { PictureError::Stopped } else { error }
    }

    /// The watch for a decoder that wants to own whom it asks.
    ///
    /// # Safety
    ///
    /// The decoder has to be gone before the watch is, and must not go to another
    /// thread.
    pub unsafe fn lend(&self) -> Lent {
        Lent { watch: core::ptr::from_ref(self).cast() }
    }
}

/// See [`Watch::lend`].
pub struct Lent {
    watch: *const Watch<'static>,
}

// SAFETY: the decoder asks for these two because it can be used from several
// threads. Whoever lends a watch has promised that this one is not.
unsafe impl Send for Lent {}
// SAFETY: as above.
unsafe impl Sync for Lent {}

impl CancelCheck for Lent {
    fn is_cancelled(&self) -> bool {
        // SAFETY: whoever lent the watch has promised that it is still there. That
        // what it borrows does not live for ever, as the type says here, makes no
        // difference: it lives as long as the watch, and nothing is taken out of it.
        !unsafe { &*self.watch }.goes_on()
    }
}
