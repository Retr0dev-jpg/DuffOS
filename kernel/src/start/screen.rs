//! The phase that looks for a driver for the display adapter.

use super::Handoff;
use crate::boot::StoredScreen;
use crate::display;
use crate::drivers::screen;
use crate::gui::console;

/// Starts the driver, if there is one for the adapter. A size that was chosen in Settings and that
/// the firmware could not set is set now, before anything is asked or shown on the screen.
pub fn start_screen(handoff: &Handoff) {
    screen::attach();
    let StoredScreen::Size(chosen, _) = handoff.stored.screen else {
        return;
    };
    if !display::is_live() || display::current() == Some(chosen) || !display::sizes().contains(&chosen) {
        return;
    }
    console::release_screen();
    // What comes of it is in the log. The console draws itself anew either way.
    let _ = screen::set(chosen);
    console::take_screen();
}
