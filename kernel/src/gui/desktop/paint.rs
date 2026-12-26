//! Painting: the pointer, the windows and the taskbar, and the way from the
//! copy of the screen in memory to the screen itself.

use alloc::format;
use alloc::vec::Vec;

use duffos_kcore::places::{Edges, Place};
use duffos_lang::tr;

use super::geometry::{FRAME_BUTTONS, FrameButton, Hit, LAUNCHER_TEXT};
use super::menus::MenuOwner;
use super::mouse::Drag;
use super::windows::Managed;
use super::{Desktop, TITLE_BUTTON};
use crate::drivers::framebuffer::Color;
use crate::gui::canvas::{Canvas, Corners, Rect};
use crate::gui::font::{self, CELL_W, Weight};
use crate::gui::icons::{self, Icon};
use crate::gui::painter::{Painter, text_y};
use crate::gui::theme;

/// The shapes of the pointer. `X` is outline, `.` is fill.
const ARROW: [&[u8]; 19] = [
    b"X           ",
    b"XX          ",
    b"X.X         ",
    b"X..X        ",
    b"X...X       ",
    b"X....X      ",
    b"X.....X     ",
    b"X......X    ",
    b"X.......X   ",
    b"X........X  ",
    b"X.........X ",
    b"X......XXXXX",
    b"X...X..X    ",
    b"X..X X..X   ",
    b"X.X  X..X   ",
    b"XX    X..X  ",
    b"X     X..X  ",
    b"       XX   ",
    b"            ",
];
const TEXT_BAR: [&[u8]; 18] = [
    b"XXXX XXXX",
    b"X...X...X",
    b"XXX...XXX",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"  X...X  ",
    b"XXX...XXX",
    b"X...X...X",
    b"XXXX XXXX",
];
const SIDEWAYS: [&[u8]; 9] = [
    b"    XX       XX    ",
    b"   X.X       X.X   ",
    b"  X..X       X..X  ",
    b" X...XXXXXXXXX...X ",
    b"X.................X",
    b" X...XXXXXXXXX...X ",
    b"  X..X       X..X  ",
    b"   X.X       X.X   ",
    b"    XX       XX    ",
];
const SLANTED: [&[u8]; 13] = [
    b"XXXXXXX      ",
    b"X.....X      ",
    b"X....X       ",
    b"X.....X      ",
    b"X..X...X     ",
    b"X.X X...X XXX",
    b"XX   X...X..X",
    b"XXX X X...X.X",
    b"     X...X..X",
    b"      X.....X",
    b"       X....X",
    b"      X.....X",
    b"      XXXXXXX",
];
const POINTER_OUTLINE: Color = Color::hex(0xFFFFFF);
const POINTER_FILL: Color = Color::hex(0x1B2733);
/// The largest pointer shape fits into a square of this many pixels around
/// the pointer's position.
pub(super) const POINTER_REACH: i32 = 20;

/// Which shape the pointer has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pointer {
    Arrow,
    Text,
    /// For the left and right edges of a window.
    Sideways,
    /// For the top and bottom edges.
    Upright,
    /// For the top-left and bottom-right corners.
    Slanted,
    /// For the other two.
    SlantedBack,
}

impl Pointer {
    pub(super) fn for_edges(edges: Edges) -> Self {
        match (edges.left || edges.right, edges.top || edges.bottom) {
            (true, true) if edges.left == edges.top => Pointer::Slanted,
            (true, true) => Pointer::SlantedBack,
            (true, false) => Pointer::Sideways,
            (false, true) => Pointer::Upright,
            (false, false) => Pointer::Arrow,
        }
    }

    /// The colour of the pointer at `(dx, dy)` from its position, if it
    /// covers that pixel.
    fn dot(self, dx: i32, dy: i32) -> Option<Color> {
        let pick = |rows: &[&[u8]], column: i32, row: i32| -> Option<Color> {
            let dot = *rows.get(usize::try_from(row).ok()?)?.get(usize::try_from(column).ok()?)?;
            match dot {
                b'X' => Some(POINTER_OUTLINE),
                b'.' => Some(POINTER_FILL),
                _ => None,
            }
        };
        match self {
            // The tip of the arrow is its position; the other shapes are
            // centred on theirs.
            Pointer::Arrow => pick(&ARROW, dx, dy).map(|color| {
                // The arrow is drawn the other way round: dark outline.
                if color == POINTER_OUTLINE { POINTER_FILL } else { POINTER_OUTLINE }
            }),
            Pointer::Text => pick(&TEXT_BAR, dx + 4, dy + 9),
            Pointer::Sideways => pick(&SIDEWAYS, dx + 9, dy + 4),
            Pointer::Upright => pick(&SIDEWAYS, dy + 9, dx + 4),
            Pointer::Slanted => pick(&SLANTED, dx + 6, dy + 6),
            Pointer::SlantedBack => pick(&SLANTED, 6 - dx, dy + 6),
        }
    }
}

impl Desktop {
    fn paint_window(&self, painter: &mut Painter<'_, '_>, managed: &Managed, focused: bool) {
        let frame = managed.frame;
        let full = managed.place == Some(Place::Full);
        // A window in a place has the screen and its neighbours at its
        // edges: round corners would leave gaps there.
        let radius = if managed.place.is_some() { 0 } else { theme::RADIUS_PANEL };
        if !full {
            painter.shadow(
                frame,
                radius,
                if focused { theme::SHADOW_FOCUSED } else { theme::SHADOW_PLAIN },
            );
        }
        // The line around the window is what stays visible of this.
        painter.round(frame, radius, theme::BORDER);

        let bar = managed.title_bar();
        let chrome = if focused { theme::CHROME } else { theme::CHROME_INACTIVE };
        painter.round_corners(bar, radius - 1, chrome, Corners::TOP);
        painter.fill(Rect::new(bar.x, bar.bottom() - 1, bar.w, 1), theme::DIVIDER);
        let text = if focused { theme::TEXT } else { theme::TEXT_MUTED };
        painter.icon(managed.window.icon(), icons::SMALL, bar.x + 10, bar.y + (bar.h - icons::SMALL as i32) / 2, text);
        let buttons_left = bar.right() - FRAME_BUTTONS.len() as i32 * TITLE_BUTTON;
        painter.text_fitted(
            bar.x + 10 + icons::SMALL as i32 + 8,
            text_y(bar),
            &managed.title,
            buttons_left - (bar.x + 10 + icons::SMALL as i32 + 8) - 8,
            text,
            Weight::Bold,
        );
        for button in FRAME_BUTTONS {
            let area = managed.button(button);
            let here = Hit::TitleButton(managed.id(), button);
            let held = self.drag == Drag::Button(managed.id(), button);
            let lit = self.hover == here && (held || self.drag == Drag::None);
            let mut glyph = text;
            if lit {
                let fill = match (button, held) {
                    (FrameButton::Close, _) => theme::DANGER_GROUND,
                    (_, true) => theme::PRESSED,
                    (_, false) => theme::HOVER_CHROME,
                };
                if button == FrameButton::Close {
                    glyph = theme::ON_ACCENT;
                    painter.round_corners(area, radius - 1, fill, Corners::TOP_RIGHT);
                } else {
                    painter.fill(area, fill);
                }
            }
            let icon = match button {
                FrameButton::Close => Icon::Close,
                FrameButton::Maximize if full => Icon::Restore,
                FrameButton::Maximize => Icon::Maximize,
                FrameButton::Minimize => Icon::Minimize,
            };
            painter.icon_centred(icon, icons::SMALL, area, glyph);
        }

        let client = managed.client();
        let (ox, oy) = painter.origin();
        managed.window.with_surface(|surface| {
            let source = surface.canvas();
            let part = Rect::new(0, 0, client.w, client.h);
            painter
                .canvas()
                .copy_from_round_bottom(&source, part, client.x - ox, client.y - oy, (radius - 1).max(0));
        });
    }

    /// Paints the part of the background that lies in `rect`, a rectangle
    /// of the screen: what its program has drawn there.
    fn paint_backdrop(&self, painter: &mut Painter<'_, '_>, managed: &Managed, rect: Rect) {
        let client = managed.client();
        let visible = client.intersect(&rect);
        if visible.is_empty() {
            return;
        }
        let (ox, oy) = painter.origin();
        managed.window.with_surface(|surface| {
            let source = surface.canvas();
            let part = visible.translate(-client.x, -client.y);
            painter.canvas().copy_from(&source, part, visible.x - ox, visible.y - oy);
        });
    }

    fn paint_taskbar(&self, painter: &mut Painter<'_, '_>) {
        let bar = self.taskbar();
        painter.fill(bar, theme::CHROME);
        painter.fill(Rect::new(bar.x, bar.y, bar.w, 1), theme::BORDER);

        let launcher = self.launcher();
        let open = matches!(self.menu, Some((MenuOwner::System | MenuOwner::Programs, _)));
        if open {
            painter.round(launcher, theme::RADIUS_CONTROL, theme::PRESSED);
        } else if self.hover == Hit::Launcher {
            painter.round(launcher, theme::RADIUS_CONTROL, theme::HOVER_CHROME);
        }
        painter.icon(
            Icon::Logo,
            icons::LARGE,
            launcher.x + 8,
            launcher.y + (launcher.h - icons::LARGE as i32) / 2,
            theme::ACCENT,
        );
        painter.bold(launcher.x + LAUNCHER_TEXT, text_y(launcher), tr("Menu"), theme::TEXT);

        for (position, entry) in self.entries.iter().enumerate() {
            let area = self.task_button(position);
            let members: Vec<&Managed> = entry
                .windows
                .iter()
                .filter_map(|&id| self.index_of(id))
                .map(|index| &self.windows[index])
                .collect();
            let Some(first) = members.first() else {
                continue;
            };
            let many = members.len() > 1;
            let focused = members.iter().any(|managed| self.focused_main() == Some(managed.id()));
            // The button whose windows a click has brought up.
            let showing = many
                && self
                    .preview
                    .as_ref()
                    .is_some_and(|preview| preview.pinned && preview.program == entry.program);
            if focused {
                painter.panel(area, theme::RADIUS_CONTROL, theme::SURFACE, theme::BORDER);
                // The mark of the window in front.
                let mark = (area.w / 3).clamp(12, 48);
                painter.round(
                    Rect::new(area.x + (area.w - mark) / 2, area.bottom() - 3, mark, 3),
                    1,
                    theme::ACCENT_MARK,
                );
            } else if showing {
                painter.round(area, theme::RADIUS_CONTROL, theme::PRESSED);
            } else if self.hover == Hit::TaskButton(entry.key()) {
                painter.round(area, theme::RADIUS_CONTROL, theme::HOVER_CHROME);
            }
            let hidden = members.iter().all(|managed| managed.minimized);
            let color = if hidden { theme::TEXT_MUTED } else { theme::TEXT };
            painter.icon(first.window.icon(), icons::SMALL, area.x + 9, area.y + (area.h - icons::SMALL as i32) / 2, color);
            let text_x = area.x + 9 + icons::SMALL as i32 + 8;
            let mut text_right = area.right() - 8;
            // Several windows: the name of the program, and how many.
            if many && area.w >= 64 {
                let count = format!("{}", members.len());
                let width = font::text_width(&count) + 12;
                let badge = Rect::new(area.right() - 7 - width, area.y + (area.h - 18) / 2, width, 18);
                painter.round(badge, 9, if focused { theme::SELECTION } else { theme::PRESSED });
                painter.text(badge.x + 6, text_y(badge), &count, theme::TEXT);
                text_right = badge.x - 6;
            }
            let label = if many { entry.program.shown_title() } else { first.title.as_str() };
            if text_right - text_x >= 3 * CELL_W as i32 {
                painter.text_fitted(text_x, text_y(area), label, text_right - text_x, color, Weight::Regular);
            }
        }

        self.paint_tray(painter);
    }

    /// Paints the windows and the taskbar as far as they lie in `rect`, a rectangle of the
    /// screen, with everything that has come up over them.
    fn paint_windows(&self, painter: &mut Painter<'_, '_>, rect: Rect) {
        for managed in self.windows.iter().filter(|managed| !managed.minimized) {
            self.paint_outline(painter, managed.id());
            if managed.outer().intersect(&rect).is_empty() {
                continue;
            }
            if managed.backdrop {
                self.paint_backdrop(painter, managed, rect);
            } else {
                self.paint_window(painter, managed, self.focus == Some(managed.id()));
            }
        }
        if !self.taskbar().intersect(&rect).is_empty() {
            self.paint_taskbar(painter);
        }
        self.paint_notices(painter);
        if let Some(history) = &self.history {
            self.paint_history(painter, history);
        }
        if let Some(panel) = &self.sound_panel {
            self.paint_sound(painter, panel);
        }
        if let Some(hint) = &self.hint {
            self.paint_hint(painter, hint);
        }
        if let Some(preview) = &self.preview {
            preview.paint(painter);
        }
        if let Some((_, menu)) = &self.menu {
            menu.paint(painter);
            self.paint_camera_over_menu(painter);
        }
        if let Some(shown) = &self.carried {
            self.paint_carried(painter, shown);
        }
    }

    /// Paints one damaged rectangle into the back buffer.
    fn paint(&mut self, rect: Rect) {
        let (width, height) = (self.fb.width, self.fb.height);
        // The back buffer is taken out for the time of the painting, so that
        // the rest of the desktop can be read while it is drawn on.
        let mut pixels = core::mem::take(&mut self.back);
        {
            let mut back = Canvas::from_slice(&mut pixels, width, height, width);
            let mut canvas = back.region(rect);
            canvas.clear(theme::backdrop(self.settings.backdrop).to_native());
            // Everything is drawn in the coordinates of the screen.
            let mut painter = Painter::with_origin(&mut canvas, rect.x, rect.y);

            // Of what is behind a full panel nothing is painted, not even for a moment.
            if !self.guard.is_full() {
                self.paint_windows(&mut painter, rect);
            }
            if let Some(panel) = self.guard.panel() {
                panel.paint(&mut painter, theme::backdrop(self.settings.backdrop));
            }
            if self.guard.is_full() {
                self.paint_notices(&mut painter);
                self.paint_camera_mark(&mut painter);
                // The keys for the volume work here as well, and say how loud it is.
                if let Some(panel) = self.sound_panel.as_ref().filter(|panel| panel.is_brief()) {
                    self.paint_sound(&mut painter, panel);
                }
            }

            let (px, py) = self.pointer;
            if !self.pointer_rect().intersect(&rect).is_empty() {
                for dy in -POINTER_REACH..POINTER_REACH {
                    for dx in -POINTER_REACH..POINTER_REACH {
                        if let Some(color) = self.pointer_shape.dot(dx, dy) {
                            canvas.put_pixel(px + dx - rect.x, py + dy - rect.y, color.to_native());
                        }
                    }
                }
            }
        }
        self.back = pixels;
    }

    /// Paints everything that is damaged and copies it to the screen.
    pub(super) fn update_screen(&mut self) {
        let damage = core::mem::take(&mut self.damage);
        for rect in damage {
            self.paint(rect);
            let (width, height) = (self.fb.width, self.fb.height);
            let back = Canvas::from_slice(&mut self.back, width, height, width);
            // SAFETY: the framebuffer was described by the firmware and is
            // mapped; it holds `stride * height` pixels. While the desktop
            // runs, nothing else draws on it: the boot console has released
            // the screen, and the panic screen only appears once everything
            // else has stopped for good.
            let mut screen =
                unsafe { Canvas::from_raw(self.fb.base as *mut u32, self.fb.width, self.fb.height, self.fb.stride) };
            screen.copy_from(&back, rect, rect.x, rect.y);
        }
    }
}
