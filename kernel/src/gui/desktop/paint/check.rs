//! Test builds only: every picture is painted once more in the plain way, all of it and from the
//! back to the front, and compared with the one on the screen. A pixel that differs ends in a
//! panic: something was not said to have changed, or a layer covers less than it says.
//!
//! The programs go on drawing meanwhile, and the settings can change. So a difference only
//! counts if it is still there when nothing is left that the desktop has not looked at yet.

use alloc::vec::Vec;
use core::sync::atomic::Ordering;

use duffos_gfx::scene::Layer;

use super::Placed;
use crate::gui::canvas::Canvas;
use crate::gui::desktop::{Desktop, LANGUAGE_CHANGED, PAINT_AGAIN, SETTINGS_CHANGED, SIGNS_CHANGED};
use crate::gui::painter::Painter;
use crate::{task, time};

/// So many times it is painted anew before a difference is one.
const TRIES: usize = 5;
/// The time in between: whoever changes something says so right after it.
const BETWEEN_MS: u64 = 2 * time::MS_PER_TICK;

impl Desktop {
    pub(super) fn check_picture(&self, layers: &[Placed<'_>], picture: &Canvas<'_>) {
        let (width, height) = picture.size();
        // Where a program has taken all there is, a picture is not compared.
        let mut plain = Vec::new();
        if plain.try_reserve_exact(width * height).is_err() {
            return;
        }
        plain.resize(width * height, 0);
        let mut wrong = None;
        for _ in 0..TRIES {
            let mut canvas = Canvas::from_slice(&mut plain, width, height, width);
            let mut painter = Painter::new(&mut canvas);
            layers.iter().for_each(|layer| layer.draw(&mut painter, picture.bounds()));
            self.pointer_shape.draw(&mut canvas, self.pointer);
            wrong = canvas.first_difference(picture);
            if wrong.is_none() || self.something_waits() {
                return;
            }
            task::sleep_ms(BETWEEN_MS);
        }
        if let Some((x, y)) = wrong {
            panic!("the picture is wrong at {x},{y}: {:?} belongs there", self.hit(x, y));
        }
    }

    /// Whether something has changed that the desktop has not shown yet.
    fn something_waits(&self) -> bool {
        [&LANGUAGE_CHANGED, &PAINT_AGAIN, &SETTINGS_CHANGED, &SIGNS_CHANGED].iter().any(|changed| changed.load(Ordering::Acquire))
            || self.windows.iter().any(|managed| managed.window.with_surface(|surface| surface.has_changed()))
    }
}
