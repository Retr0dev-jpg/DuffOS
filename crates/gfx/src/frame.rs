//! What the desktop puts around the picture of a window: a line, the title bar with its
//! buttons, and the shadow the window throws on what is below it.

use duffos_kcore::rect::Rect;

use crate::canvas::{Canvas, Corners};
use crate::font::Weight;
use crate::icons::{self, Icon};
use crate::painter::{Painter, text_y};
use crate::scene;
use crate::theme;

/// Width of the line around a window.
pub const BORDER: i32 = 1;
/// Height of the title bar.
pub const TITLE_HEIGHT: i32 = 32;
/// Width of a button in the title bar.
pub const BUTTON_WIDTH: i32 = 42;

/// The buttons in a title bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameButton {
    Close,
    Maximize,
    Minimize,
}

/// All of them, from the right.
pub const BUTTONS: [FrameButton; 3] = [FrameButton::Close, FrameButton::Maximize, FrameButton::Minimize];

/// Where the title bar of a window is that takes `window` of the screen.
pub fn title_bar(window: Rect) -> Rect {
    Rect::new(window.x + BORDER, window.y + BORDER, window.w - 2 * BORDER, TITLE_HEIGHT)
}

/// Where its program draws.
pub fn client(window: Rect) -> Rect {
    Rect::new(
        window.x + BORDER,
        window.y + BORDER + TITLE_HEIGHT,
        window.w - 2 * BORDER,
        window.h - 2 * BORDER - TITLE_HEIGHT,
    )
}

/// The window whose program draws in `client`: what [`client`] undoes.
pub fn around(client: Rect) -> Rect {
    let title = BORDER + TITLE_HEIGHT;
    Rect::new(client.x - BORDER, client.y - title, client.w + 2 * BORDER, client.h + title + BORDER)
}

/// Where a button is.
pub fn button(window: Rect, button: FrameButton) -> Rect {
    let bar = title_bar(window);
    let position = BUTTONS.iter().position(|&other| other == button).unwrap_or(0) as i32;
    Rect::new(bar.right() - (position + 1) * BUTTON_WIDTH, bar.y, BUTTON_WIDTH, TITLE_HEIGHT - 1)
}

/// How a window stands on the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stand {
    /// Anywhere, with round corners.
    Loose,
    /// In a half or a quarter of the screen. It has the screen and its neighbours at its edges,
    /// where round corners would leave gaps.
    Beside,
    /// It takes all of the screen, and throws no shadow.
    Full,
}

impl Stand {
    fn radius(self) -> i32 {
        if self == Stand::Loose { theme::RADIUS_PANEL } else { 0 }
    }

    /// Everything a window in this place puts on the screen, its shadow included.
    pub fn reach(self, window: Rect) -> Rect {
        match self {
            Stand::Full => window,
            _ => window.inset(-(theme::SHADOW_SPREAD + theme::SHADOW_OFFSET)),
        }
    }

    /// The part of that in which nothing can be seen of what is below.
    pub fn covers(self, window: Rect) -> Rect {
        scene::covered_by_round(window, self.radius())
    }
}

/// A window with everything around its picture.
pub struct Frame<'a> {
    /// What the window takes of the screen, its shadow not counted.
    pub window: Rect,
    pub stand: Stand,
    pub icon: Icon,
    pub title: &'a str,
    /// It has the keyboard.
    pub is_focused: bool,
    /// The button that the pointer lights up, and whether it is held down.
    pub lit: Option<(FrameButton, bool)>,
}

impl Frame<'_> {
    /// Draws all but the picture of the window, which has this size.
    pub fn draw(&self, painter: &mut Painter<'_, '_>, picture: (usize, usize)) {
        let (window, radius) = (self.window, self.stand.radius());
        // What the picture covers completely need not be painted before it is.
        let client = client(window);
        let hidden = client.intersect(&Rect::new(client.x, client.y, picture.0 as i32, picture.1 as i32));
        let hidden = Rect { h: hidden.h.min(client.h - (radius - 1).max(0)), ..hidden };
        painter.around(hidden, |painter| {
            if self.stand != Stand::Full {
                let strength = if self.is_focused { theme::SHADOW_FOCUSED } else { theme::SHADOW_PLAIN };
                painter.shadow(window, radius, strength);
            }
            // The line around the window is what stays visible of this.
            painter.round(window, radius, theme::BORDER);
        });
        self.draw_title_bar(painter, radius);
    }

    fn draw_title_bar(&self, painter: &mut Painter<'_, '_>, radius: i32) {
        let bar = title_bar(self.window);
        if !painter.shows(bar) {
            return;
        }
        let chrome = if self.is_focused { theme::CHROME } else { theme::CHROME_INACTIVE };
        painter.round_corners(bar, radius - 1, chrome, Corners::TOP);
        painter.fill(Rect::new(bar.x, bar.bottom() - 1, bar.w, 1), theme::DIVIDER);
        let text = if self.is_focused { theme::TEXT } else { theme::TEXT_MUTED };
        let side = icons::SMALL as i32;
        painter.icon(self.icon, icons::SMALL, bar.x + 10, bar.y + (bar.h - side) / 2, text);
        let title = bar.x + 10 + side + 8;
        let buttons = bar.right() - BUTTONS.len() as i32 * BUTTON_WIDTH;
        painter.text_fitted(title, text_y(bar), self.title, buttons - title - 8, text, Weight::Bold);
        for each in BUTTONS {
            let area = button(self.window, each);
            let mut glyph = text;
            if let Some((_, held)) = self.lit.filter(|(lit, _)| *lit == each) {
                let fill = match (each, held) {
                    (FrameButton::Close, _) => theme::DANGER_GROUND,
                    (_, true) => theme::PRESSED,
                    (_, false) => theme::HOVER_CHROME,
                };
                if each == FrameButton::Close {
                    glyph = theme::ON_ACCENT;
                    painter.round_corners(area, radius - 1, fill, Corners::TOP_RIGHT);
                } else {
                    painter.fill(area, fill);
                }
            }
            let icon = match each {
                FrameButton::Close => Icon::Close,
                FrameButton::Maximize if self.stand == Stand::Full => Icon::Restore,
                FrameButton::Maximize => Icon::Maximize,
                FrameButton::Minimize => Icon::Minimize,
            };
            painter.icon_centred(icon, icons::SMALL, area, glyph);
        }
    }

    /// Draws the picture of the window: what its program shows.
    pub fn draw_picture(&self, painter: &mut Painter<'_, '_>, picture: &Canvas<'_>) {
        let client = client(self.window);
        let (ox, oy) = painter.origin();
        let part = Rect::new(0, 0, client.w, client.h);
        let radius = (self.stand.radius() - 1).max(0);
        painter.canvas().copy_from_round_bottom(picture, part, client.x - ox, client.y - oy, radius);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_around_the_screen_shows_its_picture_and_nothing_else() {
        let screen = Rect::new(0, 0, 640, 480);
        let window = around(screen);
        assert_eq!(client(window), screen);
        assert!(title_bar(window).intersect(&screen).is_empty());
        for each in BUTTONS {
            assert!(button(window, each).intersect(&screen).is_empty(), "{each:?}");
        }
        assert_eq!(Stand::Full.covers(window).intersect(&screen), screen);
    }
}
