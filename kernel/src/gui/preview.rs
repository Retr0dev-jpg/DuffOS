//! The windows of a program, shown small.
//!
//! When the taskbar has one button for all windows of a program, this is
//! what the button brings up: a panel above it with a card for each of the
//! windows, holding its title, a small picture of what it shows, and a
//! button that closes it. The desktop decides when the panel appears and
//! what a click on it does; this module lays it out and paints it.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use super::canvas::Rect;
use super::font::Weight;
use super::icons::{self, Icon};
use super::painter::{Painter, text_y};
use super::theme;
use super::window::Window;
use crate::apps::Identity;
use crate::time;

/// Width of a card when there is room for it.
const CARD_WIDTH: i32 = 208;
/// The narrowest a card gets when many windows share the width of the
/// screen.
const MIN_CARD_WIDTH: i32 = 88;
/// Blank space around the cards, and inside a card around its contents.
const PAD: i32 = 8;
/// Space between two cards.
const GAP: i32 = 4;
/// Height of the line with the title of a window.
const TITLE_ROW: i32 = 30;
/// Height of the room for the picture of a window.
const PICTURE_HEIGHT: i32 = 124;
/// Height of a card.
const CARD_HEIGHT: i32 = TITLE_ROW + PICTURE_HEIGHT + PAD;
/// Size of the button that closes a window.
const CLOSE_SIZE: i32 = 22;
/// How far above the taskbar the panel ends.
const LIFT: i32 = 8;

/// A window in a preview.
pub struct Card {
    pub window: Arc<Window>,
    pub title: String,
    pub minimized: bool,
    /// What the window shows, made small: rows of `picture_width` pixels.
    picture: Vec<u32>,
    picture_width: usize,
}

/// What of a preview the pointer can be over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Card(usize),
    /// The button that closes the window of a card.
    Close(usize),
}

impl Spot {
    /// The card the spot belongs to.
    pub fn card(self) -> usize {
        match self {
            Spot::Card(index) | Spot::Close(index) => index,
        }
    }
}

/// The panel with the windows of a program.
pub struct Preview {
    /// The program whose windows these are.
    pub program: Arc<Identity>,
    pub cards: Vec<Card>,
    pub rect: Rect,
    card_width: i32,
    /// How many cards stand beside each other.
    columns: usize,
    /// What the pointer is over.
    pub hovered: Option<Spot>,
    /// A click brought the panel up: it stays until it is put away, and it
    /// takes the keyboard. One that came up because the pointer rested on
    /// the button goes when the pointer does.
    pub pinned: bool,
    /// The card the keyboard is on.
    pub cursor: Option<usize>,
    /// The tick at which the pictures were last made.
    pub made: u64,
}

/// The largest size with the proportions of `source` that fits in `room`
/// and is not larger than `source`.
fn fit(source: (usize, usize), room: (usize, usize)) -> (usize, usize) {
    let (width, height) = (source.0.max(1), source.1.max(1));
    if width * room.1 >= height * room.0 {
        // Wider than the room is: the width decides.
        let fitted = room.0.min(width).max(1);
        (fitted, (height * fitted / width).max(1))
    } else {
        let fitted = room.1.min(height).max(1);
        ((width * fitted / height).max(1), fitted)
    }
}

impl Preview {
    /// A preview of the given windows (each with its title and whether it
    /// is minimized), centred above the button at `anchor` as far as
    /// `bounds`, the part of the screen above the taskbar, allows.
    pub fn new(
        program: Arc<Identity>,
        windows: Vec<(Arc<Window>, String, bool)>,
        anchor: Rect,
        bounds: Rect,
        pinned: bool,
    ) -> Self {
        let count = windows.len().max(1) as i32;
        // As many beside each other as the screen has room for; the others below them.
        let across = bounds.w - 2 * LIFT - 2 * PAD + GAP;
        let columns = (across / (MIN_CARD_WIDTH + GAP)).clamp(1, count);
        let rows = (count + columns - 1) / columns;
        let card_width = (across / columns - GAP).clamp(MIN_CARD_WIDTH, CARD_WIDTH);
        let width = 2 * PAD + columns * (card_width + GAP) - GAP;
        let height = 2 * PAD + rows * (CARD_HEIGHT + GAP) - GAP;
        let x = (anchor.x + anchor.w / 2 - width / 2).min(bounds.right() - LIFT - width).max(bounds.x + LIFT);
        let mut preview = Self {
            program,
            cards: windows
                .into_iter()
                .map(|(window, title, minimized)| Card {
                    window,
                    title,
                    minimized,
                    picture: Vec::new(),
                    picture_width: 0,
                })
                .collect(),
            rect: Rect::new(x, bounds.bottom() - LIFT - height, width, height),
            card_width,
            columns: columns as usize,
            hovered: None,
            pinned,
            cursor: None,
            made: 0,
        };
        preview.refresh();
        preview
    }

    /// Makes the pictures of the windows again. Returns whether one of them
    /// looks different now.
    pub fn refresh(&mut self) -> bool {
        self.made = time::ticks();
        let room = ((self.card_width - 2 * PAD).max(1) as usize, PICTURE_HEIGHT as usize);
        let mut changed = false;
        for card in &mut self.cards {
            let (width, height) = fit(card.window.size(), room);
            let picture = card.window.with_surface(|surface| surface.shrunk(width, height));
            if picture != card.picture {
                card.picture = picture;
                card.picture_width = width;
                changed = true;
            }
        }
        changed
    }

    /// Everything the panel puts on the screen, its shadow included.
    pub fn outer(&self) -> Rect {
        self.rect.inset(-(theme::SHADOW_SPREAD + theme::SHADOW_OFFSET))
    }

    fn card_rect(&self, index: usize) -> Rect {
        let (row, column) = ((index / self.columns) as i32, (index % self.columns) as i32);
        Rect::new(
            self.rect.x + PAD + column * (self.card_width + GAP),
            self.rect.y + PAD + row * (CARD_HEIGHT + GAP),
            self.card_width,
            CARD_HEIGHT,
        )
    }

    fn close_rect(&self, index: usize) -> Rect {
        let card = self.card_rect(index);
        Rect::new(card.right() - 4 - CLOSE_SIZE, card.y + (TITLE_ROW - CLOSE_SIZE) / 2, CLOSE_SIZE, CLOSE_SIZE)
    }

    /// What of the panel a point of the screen is on.
    pub fn spot_at(&self, x: i32, y: i32) -> Option<Spot> {
        (0..self.cards.len()).find_map(|index| {
            if self.close_rect(index).contains(x, y) {
                Some(Spot::Close(index))
            } else if self.card_rect(index).contains(x, y) {
                Some(Spot::Card(index))
            } else {
                None
            }
        })
    }

    /// Moves the keyboard to the next card, or to the one before.
    pub fn step(&mut self, forward: bool) {
        let count = self.cards.len();
        if count == 0 {
            return;
        }
        self.cursor = Some(match (self.cursor, forward) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(at), true) => (at + 1) % count,
            (Some(at), false) => (at + count - 1) % count,
        });
    }

    pub fn paint(&self, painter: &mut Painter<'_, '_>) {
        painter.shadow(self.rect, theme::RADIUS_PANEL, theme::SHADOW_FOCUSED);
        painter.panel(self.rect, theme::RADIUS_PANEL, theme::SURFACE, theme::BORDER);
        let side = icons::SMALL as i32;
        for (index, card) in self.cards.iter().enumerate() {
            let area = self.card_rect(index);
            let on_card = self.hovered.is_some_and(|spot| spot.card() == index);
            if on_card || self.cursor == Some(index) {
                painter.round(area, theme::RADIUS_CONTROL, theme::HOVER);
            }
            if self.cursor == Some(index) {
                painter.stroke(area, theme::RADIUS_CONTROL, theme::ACCENT_MARK);
            }

            let color = if card.minimized { theme::TEXT_MUTED } else { theme::TEXT };
            let title = Rect::new(area.x, area.y, area.w, TITLE_ROW);
            painter.icon(card.window.icon(), icons::SMALL, title.x + PAD, title.y + (title.h - side) / 2, color);
            let close = self.close_rect(index);
            let text_x = title.x + PAD + side + 6;
            painter.text_fitted(text_x, text_y(title), &card.title, close.x - 4 - text_x, color, Weight::Regular);
            if self.hovered == Some(Spot::Close(index)) {
                painter.round(close, theme::RADIUS_CONTROL, theme::DANGER_GROUND);
                painter.icon_centred(Icon::Close, icons::SMALL, close, theme::ON_ACCENT);
            } else {
                painter.icon_centred(Icon::Close, icons::SMALL, close, theme::TEXT_MUTED);
            }

            let room = Rect::new(area.x + PAD, area.y + TITLE_ROW, area.w - 2 * PAD, PICTURE_HEIGHT);
            if card.picture_width == 0 || card.picture.is_empty() {
                // No memory for a picture, or nothing to make one from.
                painter.panel(room, 0, theme::CHROME, theme::BORDER);
                continue;
            }
            let width = card.picture_width as i32;
            let height = (card.picture.len() / card.picture_width) as i32;
            let (x, y) = (room.x + (room.w - width) / 2, room.y + (room.h - height) / 2);
            painter.fill(Rect::new(x - 1, y - 1, width + 2, height + 2), theme::BORDER);
            painter.image(x, y, &card.picture, card.picture_width);
        }
    }
}
