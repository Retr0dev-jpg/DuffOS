//! Painting: the windows and the taskbar, and the way from the copy of the
//! screen in memory to the screen itself.
//!
//! What lies over what is said here ([`Desktop::layers`]). How little of it has to be painted
//! is worked out in `duffos_gfx::scene`, and that this gives the same picture is tried there,
//! on the build machine. A test build can compare every picture on the way ([`check`]).

#[cfg(feature = "check-painting")]
mod check;

use alloc::format;
use alloc::vec::Vec;

use duffos_gfx::frame::Frame;
pub(super) use duffos_gfx::pointer::Pointer;
use duffos_gfx::scene::{Layer, covered_by_round};
use duffos_gfx::screen::Screen;
use duffos_guard::panel::Panel;
use duffos_lang::tr;

use super::Desktop;
use super::geometry::{Hit, LAUNCHER_TEXT};
use super::history::History;
use super::menus::MenuOwner;
use super::mouse::{Drag, Shown};
use super::sound::SoundPanel;
use super::tray::Hint;
use super::windows::Managed;
use crate::drivers::screen as display_adapter;
use crate::gui::canvas::Rect;
use crate::gui::font::{self, CELL_W, Weight};
use crate::gui::icons::{self, Icon};
use crate::gui::menu::Menu;
use crate::gui::painter::{Painter, text_y};
use crate::gui::preview::Preview;
use crate::gui::theme;
#[cfg(feature = "test-mirror")]
use crate::gui::timing;

/// One of the things that lie over each other on the screen.
#[derive(Clone, Copy)]
enum What<'a> {
    /// The plain colour of the background.
    Ground,
    /// The background as its program draws it, and how much of the screen it covers.
    Backdrop(&'a Managed, Rect),
    Window(&'a Managed),
    /// Where the window with this number would go if it were let go now.
    Outline(u32, Rect),
    Taskbar,
    /// All notices that are on the screen, which lie beside each other.
    Notices,
    History(&'a History),
    Sound(&'a SoundPanel),
    Hint(&'a Hint),
    Preview(&'a Preview),
    Menu(&'a Menu),
    /// The sign of the camera once more, where a menu lies over it.
    CameraSign(Rect),
    /// What is carried from one window to another.
    Carried(&'a Shown),
    /// The panel in which the system asks for passwords.
    Guard(&'a Panel),
    /// The sign of the camera where there is no taskbar: a full panel is all there is to see, or a
    /// window has the whole screen.
    CameraMark,
}

/// Such a thing on its desktop.
struct Placed<'a> {
    desktop: &'a Desktop,
    what: What<'a>,
}

impl Layer for Placed<'_> {
    fn reach(&self) -> Rect {
        match self.what {
            What::Ground | What::Guard(_) => self.desktop.screen(),
            What::Backdrop(managed, _) | What::Window(managed) => managed.outer(),
            What::Outline(_, frame) => frame,
            What::Taskbar => self.desktop.taskbar(),
            What::Notices => self.desktop.toasts.iter().fold(Rect::default(), |all, toast| all.union(&with_shadow(toast.rect))),
            What::History(history) => with_shadow(history.rect),
            What::Sound(panel) => with_shadow(panel.rect),
            What::Hint(hint) => with_shadow(hint.rect),
            What::Preview(preview) => preview.outer(),
            What::Menu(menu) => menu.outer(),
            What::CameraSign(area) => area,
            What::Carried(shown) => with_shadow(shown.rect),
            What::CameraMark => self.desktop.camera_mark_rect(),
        }
    }

    fn covers(&self) -> Rect {
        let panel = |rect| covered_by_round(rect, theme::RADIUS_PANEL);
        match self.what {
            What::Ground => self.desktop.screen(),
            What::Backdrop(_, covered) => covered,
            What::Window(managed) => managed.covers(),
            What::Taskbar => self.desktop.taskbar(),
            What::History(history) => panel(history.rect),
            What::Sound(sound) => panel(sound.rect),
            What::Preview(preview) => panel(preview.rect),
            What::Menu(menu) => panel(menu.rect),
            What::Guard(guard) if guard.question().is_full() => self.desktop.screen(),
            What::Guard(guard) => panel(guard.area()),
            What::CameraSign(area) => area,
            What::Outline(..) | What::Notices | What::Hint(_) | What::Carried(_) | What::CameraMark => Rect::default(),
        }
    }

    fn draw(&self, painter: &mut Painter<'_, '_>, part: Rect) {
        let desktop = self.desktop;
        let ground = theme::backdrop(desktop.settings.backdrop);
        match self.what {
            What::Ground => painter.fill(part, ground),
            What::Backdrop(managed, _) => desktop.paint_backdrop(painter, managed, part),
            What::Window(managed) => desktop.paint_window(painter, managed),
            What::Outline(window, _) => desktop.paint_outline(painter, window),
            What::Taskbar => desktop.paint_taskbar(painter),
            What::Notices => desktop.paint_notices(painter),
            What::History(history) => desktop.paint_history(painter, history),
            What::Sound(panel) => desktop.paint_sound(painter, panel),
            What::Hint(hint) => desktop.paint_hint(painter, hint),
            What::Preview(preview) => preview.paint(painter),
            What::Menu(menu) => menu.paint(painter),
            What::CameraSign(area) => desktop.paint_camera_sign(painter, area),
            What::Carried(shown) => desktop.paint_carried(painter, shown),
            What::Guard(panel) => panel.paint(painter, ground),
            What::CameraMark => desktop.paint_camera_mark(painter),
        }
    }
}

/// What a panel in this place puts on the screen, its shadow included.
fn with_shadow(rect: Rect) -> Rect {
    rect.inset(-(theme::SHADOW_SPREAD + theme::SHADOW_OFFSET))
}

/// How many layers there are at most besides the windows and what belongs to one of them.
const OTHER_LAYERS: usize = 12;

impl Desktop {
    fn paint_window(&self, painter: &mut Painter<'_, '_>, managed: &Managed) {
        let id = managed.id();
        let lit = match self.hover {
            Hit::TitleButton(over, button) if over == id => {
                let held = self.drag == Drag::Button(id, button);
                (held || self.drag == Drag::None).then_some((button, held))
            }
            _ => None,
        };
        let frame = Frame {
            window: managed.frame,
            stand: managed.stand(),
            icon: managed.window.icon(),
            title: &managed.title,
            is_focused: self.focus == Some(id),
            lit,
        };
        managed.window.with_surface(|surface| {
            let picture = surface.canvas();
            frame.draw(painter, picture.size());
            frame.draw_picture(painter, &picture);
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

    /// Everything there is on the screen but the pointer, from the back to the front. `None` if
    /// there is no memory for the list.
    fn layers(&self) -> Option<Vec<Placed<'_>>> {
        // Of what is behind a full panel nothing is painted, not even for a moment. Nor is any
        // room asked for it: a lock has to come up where there is next to no memory.
        let is_full = self.guard.is_full();
        let has_taskbar = self.has_taskbar();
        let of_windows = if is_full { 0 } else { 2 * self.windows.len() };
        let mut layers = Vec::new();
        layers.try_reserve_exact(of_windows + OTHER_LAYERS).ok()?;
        let mut add = |what| layers.push(Placed { desktop: self, what });
        add(What::Ground);
        if !is_full {
            for managed in self.windows.iter().filter(|managed| !managed.minimized) {
                if let Some(frame) = self.outline_below(managed.id()) {
                    add(What::Outline(managed.id(), frame));
                }
                add(if managed.backdrop { What::Backdrop(managed, managed.covers()) } else { What::Window(managed) });
            }
            if has_taskbar {
                add(What::Taskbar);
            }
            add(What::Notices);
            let shown = [
                self.history.as_ref().map(What::History),
                self.sound_panel.as_ref().map(What::Sound),
                self.hint.as_ref().map(What::Hint),
                self.preview.as_ref().map(What::Preview),
                self.menu.as_ref().map(|(_, menu)| What::Menu(menu)),
                self.camera_below_menu().map(What::CameraSign),
                self.carried.as_ref().map(What::Carried),
                (!has_taskbar).then_some(What::CameraMark),
            ];
            shown.into_iter().flatten().for_each(&mut add);
        }
        if let Some(panel) = self.guard.panel() {
            add(What::Guard(panel));
        }
        if is_full {
            add(What::Notices);
            add(What::CameraMark);
            // The keys for the volume work here as well, and say how loud it is.
            if let Some(panel) = self.sound_panel.as_ref().filter(|panel| panel.is_brief()) {
                add(What::Sound(panel));
            }
        }
        Some(layers)
    }

    /// Whether the screen has to show something else than it does.
    pub(super) fn has_news(&self) -> bool {
        !self.back.is_up_to_date(self.pointer_shape, self.pointer)
    }

    /// Paints everything that is damaged and the pointer, and copies it to the screen.
    pub(super) fn update_screen(&mut self) {
        if !self.has_news() {
            display_adapter::present(&[]);
            return;
        }
        // The back buffer is taken out for the time of the painting, so that
        // the rest of the desktop can be read while it is drawn on.
        let mut back = core::mem::take(&mut self.back);
        // Without memory for the list everything stays as it is until the next time.
        if let Some(layers) = self.layers() {
            #[cfg(feature = "test-mirror")]
            let began = timing::now();
            let painted = back.paint(&layers, self.pointer_shape, self.pointer, &self.glyphs);
            #[cfg(feature = "test-mirror")]
            let drawn = timing::now();
            // SAFETY: the framebuffer was described by the firmware and is
            // mapped; it holds `stride * height` pixels. While the desktop
            // runs, nothing else draws on it: the boot console has released
            // the screen, and the panic screen only appears once everything
            // else has stopped for good.
            let mut screen =
                unsafe { Screen::from_raw(self.fb.base as *mut u32, self.fb.width, self.fb.height, self.fb.stride) };
            let picture = back.picture();
            painted.parts.parts().iter().for_each(|&part| screen.show(&picture, part));
            display_adapter::present(painted.parts.parts());
            #[cfg(feature = "test-mirror")]
            timing::painted(
                (painted.drawn, drawn.wrapping_sub(began)),
                (painted.parts.pixels(), timing::now().wrapping_sub(drawn)),
            );
            #[cfg(feature = "check-painting")]
            self.check_picture(&layers, &picture);
        }
        self.back = back;
    }
}
