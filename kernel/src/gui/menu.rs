//! Menus: the lists of things to do that open under the pointer, under a
//! heading of a menu bar, or above the taskbar.
//!
//! A program only says which items it wants and where; the desktop shows
//! the menu, follows the pointer and the keyboard, and tells the program
//! what was chosen. That keeps every menu of the system looking and behaving
//! the same, and lets a menu reach beyond the window it belongs to.
//!
//! An item can stand for a menu of its own. It has an arrow at its right,
//! and its menu opens beside the menu the item is in: to the right, or to
//! the left where the screen ends.
//!
//! Where the items are, and which of them show when there are more than the screen
//! has room for, is worked out in [`duffos_gfx::rows`].

use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;

pub use duffos_gfx::menu::MenuItem;
pub use duffos_gfx::rows::Move;
use duffos_gfx::rows::{ARROW_HEIGHT, EDGE, Row, Rows, SEPARATOR_HEIGHT};

use super::canvas::Rect;
use super::font::{self, Weight};
use super::icons::{self, Icon};
use super::painter::{Painter, text_y};
use super::theme;

/// Blank space left and right of the text of an item.
const INDENT: i32 = 12;
/// Blank space between the label and the shortcut.
const SHORTCUT_GAP: i32 = 28;
const MIN_WIDTH: i32 = 168;
/// How far the menu of an item lies over the menu the item is in.
const OVERLAP: i32 = 4;
/// Blank space between a menu and the edge of the part of the screen it lies in.
const MARGIN: i32 = 4;

/// A menu on the screen.
pub(super) struct Menu {
    /// Where the menu is, in screen coordinates.
    pub rect: Rect,
    pub items: Arc<Vec<MenuItem>>,
    /// The item under the pointer, or the one the arrow keys went to.
    pub hovered: Option<usize>,
    has_icons: bool,
    rows: Rows,
    /// The menu of one of the items, open beside this one, with the
    /// number of that item.
    pub sub: Option<(usize, Box<Menu>)>,
}

impl Menu {
    /// A menu with its top-left corner at `(x, y)`, or with its bottom-left
    /// corner there if `above` is set. It is moved as far as needed to lie
    /// inside `bounds`, and its items are closer together if there is no room for it otherwise. If there is
    /// none even so, they can be moved, but for the last `foot` of them.
    pub fn new(items: Arc<Vec<MenuItem>>, foot: usize, x: i32, y: i32, above: bool, bounds: Rect) -> Self {
        let width = Self::width_of(&items);
        let rows = Rows::new(&items, foot, bounds.h - 2 * MARGIN);
        let height = rows.height();
        let y = if above { y - height } else { y };
        let x = x.min(bounds.right() - width - MARGIN).max(bounds.x + MARGIN);
        let y = y.min(bounds.bottom() - height - MARGIN).max(bounds.y + MARGIN);
        Self {
            rect: Rect::new(x, y, width, height),
            has_icons: items.iter().any(|item| item.icon.is_some()),
            items,
            rows,
            hovered: None,
            sub: None,
        }
    }

    /// How wide a menu with these items is. The keys beside
    /// an item and the arrow of an item with a menu of its own share the
    /// right end of the menu.
    fn width_of(items: &[MenuItem]) -> i32 {
        let has_icons = items.iter().any(|item| item.icon.is_some());
        let label = items.iter().map(|item| font::text_width(&item.label)).max().unwrap_or(0);
        let shortcut = items.iter().map(|item| font::text_width(&item.shortcut)).max().unwrap_or(0);
        let arrow = if items.iter().any(MenuItem::opens) { icons::SMALL as i32 } else { 0 };
        let mut width = 2 * INDENT + label;
        if shortcut.max(arrow) > 0 {
            width += SHORTCUT_GAP + shortcut.max(arrow);
        }
        if has_icons {
            width += icons::SMALL as i32 + 10;
        }
        width.max(MIN_WIDTH)
    }

    /// The menu of item number `index`, as it would open beside this
    /// menu: at the right with its first item level with that item, at the
    /// left if there is no room at the right, and inside `bounds` in any
    /// case. `None` if the item has no menu of its own.
    pub fn beside(&self, index: usize, bounds: Rect) -> Option<Menu> {
        let item = self.items.get(index).filter(|item| item.opens())?;
        let width = Self::width_of(&item.children);
        let item_y = self.rows.rows(&self.items).nth(index).map_or(self.rect.y, |row| self.area(&row).y);
        let right = self.rect.right() - OVERLAP;
        let x = if right + width <= bounds.right() - MARGIN { right } else { self.rect.x + OVERLAP - width };
        Some(Menu::new(Arc::new(item.children.clone()), 0, x, item_y - EDGE, false, bounds))
    }

    /// The menu that the keys and a choice go to: the one of an item, if
    /// one is open, or else this one.
    pub fn innermost(&mut self) -> &mut Menu {
        match self.sub {
            Some((_, ref mut sub)) => sub,
            None => self,
        }
    }

    /// Marks the first item that can be chosen.
    pub fn mark_first(&mut self) {
        self.hovered = self.items.iter().position(MenuItem::selectable);
    }

    /// The area of the screen that an item takes.
    fn area(&self, row: &Row) -> Rect {
        Rect::new(self.rect.x, self.rect.y + row.top, self.rect.w, row.height)
    }

    /// The item at a point of the screen that can be chosen.
    pub fn item_at(&self, x: i32, y: i32) -> Option<usize> {
        self.rect.contains(x, y).then(|| self.rows.item_at(&self.items, y - self.rect.y))?
    }

    /// The arrow at a point of the screen: `true` for the one that says that there is more below.
    pub fn arrow_at(&self, x: i32, y: i32) -> Option<bool> {
        self.rect.contains(x, y).then(|| self.rows.arrow_at(y - self.rect.y))?
    }

    /// Puts the mark where a key says, and moves the items if that one does not show. Returns
    /// whether they have moved.
    pub fn go(&mut self, wish: Move) -> bool {
        let Some(index) = self.rows.after(&self.items, self.hovered, wish) else {
            return false;
        };
        self.hovered = Some(index);
        self.rows.bring(&self.items, index)
    }

    /// Moves the items by so many notches of the wheel, or by a page. Returns whether they have moved.
    pub fn turn(&mut self, notches: i32) -> bool {
        let has_moved = self.rows.turn(notches);
        self.drop_hidden_mark();
        has_moved
    }

    pub fn turn_page(&mut self, down: bool) -> bool {
        let has_moved = self.rows.turn_page(down);
        self.drop_hidden_mark();
        has_moved
    }

    /// Nobody is to choose an item that he does not see.
    fn drop_hidden_mark(&mut self) {
        let shows = |&index: &usize| self.rows.rows(&self.items).nth(index).is_some_and(|row| self.rows.is_whole(&row));
        self.hovered = self.hovered.filter(shows);
    }

    /// The first and the last of the items that can be moved and show, for the tests.
    pub fn ends(&self) -> Option<(&str, &str)> {
        let is_seen = |row: &Row| self.rows.is_moved(row.index) && self.rows.is_whole(row);
        let seen = self.rows.rows(&self.items).filter(is_seen).map(|row| &self.items[row.index]);
        let mut labels = seen.filter(|item| !item.separator).map(|item| item.label.as_str());
        let first = labels.next()?;
        Some((first, labels.last().unwrap_or(first)))
    }

    /// The area that has to be painted again when the menu comes or goes,
    /// with the menu of an item that is open beside it.
    pub fn outer(&self) -> Rect {
        let own = self.rect.inset(-(theme::SHADOW_SPREAD + theme::SHADOW_OFFSET));
        match &self.sub {
            Some((_, sub)) => own.union(&sub.outer()),
            None => own,
        }
    }

    pub fn paint(&self, painter: &mut Painter<'_, '_>) {
        painter.shadow(self.rect, theme::RADIUS_PANEL, theme::SHADOW_FOCUSED);
        painter.panel(self.rect, theme::RADIUS_PANEL, theme::SURFACE, theme::BORDER);
        if self.rows.is_cut() {
            self.paint_moved(painter);
        }
        for row in self.rows.rows(&self.items).filter(|row| !self.rows.is_cut() || !self.rows.is_moved(row.index)) {
            self.paint_item(painter, &row);
        }
        if let Some((_, sub)) = &self.sub {
            sub.paint(painter);
        }
    }

    /// Paints the items that can be moved, as far as they show, and the arrow above them and the one below. One that
    /// leads nowhere is faint.
    fn paint_moved(&self, painter: &mut Painter<'_, '_>) {
        let (top, height) = self.rows.view();
        let view = Rect::new(self.rect.x, self.rect.y + top, self.rect.w, height);
        let (above, below) = self.rows.hidden();
        for (icon, y, leads_on) in [(Icon::ChevronUp, view.y - ARROW_HEIGHT, above), (Icon::ChevronDown, view.bottom(), below)] {
            let color = if leads_on { theme::TEXT } else { theme::TEXT_FAINT };
            painter.icon_centred(icon, icons::SMALL, Rect::new(view.x, y, view.w, ARROW_HEIGHT), color);
        }
        // The first and the last may show in part only: no pixel of them comes over what is beside.
        let (ox, oy) = painter.origin();
        let canvas = painter.canvas();
        let shown = canvas.bounds().translate(ox, oy).intersect(&view);
        if shown.is_empty() {
            return;
        }
        let mut part = canvas.region(shown.translate(-ox, -oy));
        let mut inner = Painter::with_origin(&mut part, shown.x, shown.y);
        for row in self.rows.rows(&self.items).filter(|row| self.rows.is_moved(row.index) && self.rows.shows(row)) {
            self.paint_item(&mut inner, &row);
        }
    }

    fn paint_item(&self, painter: &mut Painter<'_, '_>, row: &Row) {
        let (item, area) = (&self.items[row.index], self.area(row));
        if item.separator {
            painter.fill(Rect::new(area.x + 1, area.y + SEPARATOR_HEIGHT / 2, area.w - 2, 1), theme::DIVIDER);
            return;
        }
        // The item whose menu is open stays marked while the pointer
        // is in that menu.
        let open = self.sub.as_ref().is_some_and(|(parent, _)| *parent == row.index);
        let chosen = (self.hovered == Some(row.index) || open) && item.enabled;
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
        if item.opens() {
            // The arrow that says there is more: at the very right.
            let color = if item.enabled { theme::TEXT_MUTED } else { theme::TEXT_FAINT };
            painter.icon(
                Icon::ChevronRight,
                icons::SMALL,
                area.right() - INDENT - icons::SMALL as i32 + 5,
                area.y + (area.h - icons::SMALL as i32) / 2,
                color,
            );
        } else if !item.shortcut.is_empty() {
            let color = if item.enabled { theme::TEXT_MUTED } else { theme::TEXT_FAINT };
            painter.text(
                area.right() - INDENT - font::text_width(&item.shortcut),
                text_y(area),
                &item.shortcut,
                color,
            );
        }
    }
}
