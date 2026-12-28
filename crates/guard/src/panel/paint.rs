//! How the panel looks. It is drawn with the controls every window has.

use duffos_gfx::color::Color;
use duffos_gfx::controls::{Look, Touch, button, panel_over, tick_box};
use duffos_gfx::font::{CELL_H, Weight, text_width};
use duffos_gfx::icons;
use duffos_gfx::painter::{Painter, text_y};
use duffos_gfx::theme;

use super::arrange::in_groups;
use super::{Item, Panel, Part, Tone, What, network};

impl Panel {
    /// Draws the panel. A question darkens what the painter has below it; a
    /// full panel covers the screen with `ground`, the colour of the desktop.
    pub fn paint(&self, painter: &mut Painter<'_, '_>, ground: Color) {
        if self.question.is_full() {
            painter.fill(self.screen, ground);
            painter.shadow(self.area, theme::RADIUS_PANEL, theme::SHADOW_FOCUSED);
            painter.panel(self.area, theme::RADIUS_PANEL, theme::SURFACE, theme::BORDER);
        } else {
            panel_over(painter, self.screen, self.area);
        }
        for item in &self.items {
            self.paint_item(painter, item);
        }
    }

    fn paint_item(&self, painter: &mut Painter<'_, '_>, item: &Item) {
        let area = item.area;
        match &item.what {
            What::Icon(icon) => painter.icon_centred(*icon, icons::HUGE, area, theme::TEXT),
            What::Text { text, tone, centred } => {
                let (color, weight) = match tone {
                    Tone::Heading => (theme::TEXT, Weight::Bold),
                    Tone::Plain => (theme::TEXT, Weight::Regular),
                    Tone::Muted => (theme::TEXT_MUTED, Weight::Regular),
                    Tone::Trouble => (theme::DANGER, Weight::Regular),
                };
                let blank = if *centred { (area.w - text_width(text)).max(0) / 2 } else { 0 };
                painter.text_fitted(area.x + blank, text_y(area), text, area.w, color, weight);
            }
            What::Typed => {
                let typed = in_groups(self.fields[0].secret().unwrap_or_default());
                painter.text_fitted(area.x, text_y(area), &typed, area.w, theme::TEXT, Weight::Bold);
            }
            What::Person(index) => self.paint_person(painter, item, *index),
            What::Field(index) => self.fields[*index].paint(painter),
            What::Tick => {
                let is = |other| other == Some(Part::Tick);
                tick_box(painter, area, area.right(), network::until_it_ends(), self.for_now, is(self.hovered), is(self.focus));
            }
            What::Layout => button(painter, area, &self.layout, Look::Quiet, self.touch(Part::Layout)),
            What::Button(kind) => {
                let is_answer = *kind == self.answers_with();
                let look = if is_answer { Look::Primary } else { Look::Plain };
                button(painter, area, kind.label(), look, self.touch(Part::Button(*kind)));
            }
        }
    }

    /// What the user is doing with a part.
    fn touch(&self, part: Part) -> Touch {
        let is = |other: Option<Part>| other == Some(part);
        Touch::new(is(self.hovered), is(self.pressed)).disabled(!self.works(part)).focused(is(self.focus))
    }

    /// A user among others: his picture, and his name as far as there is room.
    fn paint_person(&self, painter: &mut Painter<'_, '_>, item: &Item, index: usize) {
        let Some(user) = self.question.people().get(index) else {
            return;
        };
        let (area, touch) = (item.area.inset(2), self.touch(Part::Person(index)));
        if index == self.chosen {
            painter.round(area, theme::RADIUS_CONTROL, theme::SELECTION);
        } else if touch.hovered {
            painter.round(area, theme::RADIUS_CONTROL, theme::HOVER);
        }
        if touch.focused {
            painter.stroke(area, theme::RADIUS_CONTROL, theme::ACCENT_MARK);
        }
        let side = icons::HUGE as i32;
        painter.icon(user.picture, icons::HUGE, area.x + (area.w - side) / 2, area.y + 5, theme::TEXT);
        let room = area.w - 6;
        let width = text_width(&user.name).min(room);
        let y = area.bottom() - CELL_H as i32 - 3;
        painter.text_fitted(area.x + (area.w - width) / 2, y, &user.name, room, theme::TEXT, Weight::Regular);
    }
}
