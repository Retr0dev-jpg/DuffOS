//! Menus: the lists of things to do that open under the pointer, under a
//! heading of a menu bar, or above the taskbar.
//!
//! A program only says which items it wants and where; the desktop shows
//! the menu, follows the pointer and the keyboard, and tells the program
//! what was chosen. That keeps every menu of the system looking and behaving
//! the same, and lets a menu reach beyond the window it belongs to.

use alloc::string::String;
use alloc::vec::Vec;

use super::canvas::Rect;
use super::font::{self, Weight};
use super::icons::{self, Icon};
use super::painter::{Painter, text_y};
use super::theme;

/// One line of a menu.
#[derive(Clone, Debug)]
pub struct MenuItem {
    /// What the program is told when the item is chosen.
    pub id: u16,
    pub label: String,
    /// The keys that do the same, shown at the right.
    pub shortcut: &'static str,
    pub enabled: bool,
    /// Not an item at all, but the line between two groups of items.
    pub separator: bool,
    pub icon: Option<Icon>,
}

impl MenuItem {
    pub fn new(id: u16, label: &str) -> Self {
        Self {
            id,
            label: String::from(label),
            shortcut: "",
            enabled: true,
            separator: false,
            icon: None,
        }
    }

    /// The line between two groups of items.
    pub fn separator() -> Self {
        Self {
            separator: true,
            enabled: false,
            ..Self::new(0, "")
        }
    }

    pub fn shortcut(mut self, shortcut: &'static str) -> Self {
        self.shortcut = shortcut;
        self
    }

    /// An item that cannot be chosen right now is shown faintly.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    fn selectable(&self) -> bool {
        self.enabled && !self.separator
    }
}

/// Blank space above the first and below the last item.
const EDGE: i32 = 5;
const ITEM_HEIGHT: i32 = 28;
const SEPARATOR_HEIGHT: i32 = 9;
/// Blank space left and right of the text of an item.
const INDENT: i32 = 12;
/// Blank space between the label and the shortcut.
const SHORTCUT_GAP: i32 = 28;
const MIN_WIDTH: i32 = 168;

/// A menu on the screen.
pub(super) struct Menu {
    /// Where the menu is, in screen coordinates.
    pub rect: Rect,
    pub items: Vec<MenuItem>,
    /// The item under the pointer, or the one the arrow keys went to.
    pub hovered: Option<usize>,
    has_icons: bool,
}

impl Menu {
    /// A menu with its top-left corner at `(x, y)`, or with its bottom-left
    /// corner there if `above` is set. It is moved as far as needed to lie
    /// inside `bounds`.
    pub fn new(items: Vec<MenuItem>, x: i32, y: i32, above: bool, bounds: Rect) -> Self {
        let has_icons = items.iter().any(|item| item.icon.is_some());
        let label = items.iter().map(|item| font::text_width(&item.label)).max().unwrap_or(0);
        let shortcut = items.iter().map(|item| font::text_width(item.shortcut)).max().unwrap_or(0);
        let mut width = 2 * INDENT + label;
        if shortcut > 0 {
            width += SHORTCUT_GAP + shortcut;
        }
        if has_icons {
            width += icons::SMALL as i32 + 10;
        }
        let width = width.max(MIN_WIDTH);
        let height = 2 * EDGE + items.iter().map(Self::height_of).sum::<i32>();
        let y = if above { y - height } else { y };
        let x = x.min(bounds.right() - width - 4).max(bounds.x + 4);
        let y = y.min(bounds.bottom() - height - 4).max(bounds.y + 4);
        Self {
            rect: Rect::new(x, y, width, height),
            items,
            hovered: None,
            has_icons,
        }
    }

    fn height_of(item: &MenuItem) -> i32 {
        if item.separator { SEPARATOR_HEIGHT } else { ITEM_HEIGHT }
    }

    /// The area of the screen that item number `index` takes.
    fn item_rect(&self, index: usize) -> Rect {
        let above: i32 = self.items[..index].iter().map(Self::height_of).sum();
        Rect::new(
            self.rect.x,
            self.rect.y + EDGE + above,
            self.rect.w,
            Self::height_of(&self.items[index]),
        )
    }

    /// The item at a point of the screen that can be chosen.
    pub fn item_at(&self, x: i32, y: i32) -> Option<usize> {
        (0..self.items.len()).find(|&index| self.items[index].selectable() && self.item_rect(index).contains(x, y))
    }

    /// Moves to the next item that can be chosen, or to the previous one.
    pub fn step(&mut self, forward: bool) {
        let count = self.items.len();
        if count == 0 {
            return;
        }
        let mut index = match (self.hovered, forward) {
            (Some(index), _) => index,
            (None, true) => count - 1,
            (None, false) => 0,
        };
        for _ in 0..count {
            index = if forward { (index + 1) % count } else { (index + count - 1) % count };
            if self.items[index].selectable() {
                self.hovered = Some(index);
                return;
            }
        }
    }

    /// The area that has to be painted again when the menu comes or goes.
    pub fn outer(&self) -> Rect {
        self.rect.inset(-(theme::SHADOW_SPREAD + theme::SHADOW_OFFSET))
    }

    pub fn paint(&self, painter: &mut Painter<'_, '_>) {
        painter.shadow(self.rect, theme::RADIUS_PANEL, theme::SHADOW_FOCUSED);
        painter.panel(self.rect, theme::RADIUS_PANEL, theme::SURFACE, theme::BORDER);
        for (index, item) in self.items.iter().enumerate() {
            let area = self.item_rect(index);
            if item.separator {
                painter.fill(
                    Rect::new(area.x + 1, area.y + SEPARATOR_HEIGHT / 2, area.w - 2, 1),
                    theme::DIVIDER,
                );
                continue;
            }
            let chosen = self.hovered == Some(index) && item.enabled;
            if chosen {
                painter.round(
                    Rect::new(area.x + 4, area.y, area.w - 8, area.h),
                    theme::RADIUS_CONTROL,
                    theme::SELECTION,
                );
            }
            let color = if item.enabled { theme::TEXT } else { theme::TEXT_FAINT };
            let mut x = area.x + INDENT;
            if self.has_icons {
                if let Some(icon) = item.icon {
                    painter.icon(icon, icons::SMALL, x, area.y + (area.h - icons::SMALL as i32) / 2, color);
                }
                x += icons::SMALL as i32 + 10;
            }
            painter.text_fitted(x, text_y(area), &item.label, area.right() - INDENT - x, color, Weight::Regular);
            if !item.shortcut.is_empty() {
                let color = if item.enabled { theme::TEXT_MUTED } else { theme::TEXT_FAINT };
                painter.text(
                    area.right() - INDENT - font::text_width(item.shortcut),
                    text_y(area),
                    item.shortcut,
                    color,
                );
            }
        }
    }
}
