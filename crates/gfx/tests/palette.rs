//! Drawing with the palette that is in use. The palette is one for the whole
//! program, so this is the only test in this file: nothing else draws while
//! it changes.

use duffos_gfx::canvas::{Canvas, Rect};
use duffos_gfx::color::Color;
use duffos_gfx::controls::{Look, TextField, Touch, button, panel_over, switch, tick_box};
use duffos_gfx::font::TextStyle;
use duffos_gfx::icons::{self, Icon};
use duffos_gfx::painter::Painter;
use duffos_gfx::theme;
use duffos_kcore::settings::{Accent, Theme};

const WIDTH: usize = 320;
const HEIGHT: usize = 200;

/// A bit of everything: a bar, controls, a masked field, icons, a panel with
/// its shadow.
fn sheet() -> Vec<u32> {
    let mut pixels = vec![theme::SURFACE.to_native(); WIDTH * HEIGHT];
    let mut canvas = Canvas::from_slice(&mut pixels, WIDTH, HEIGHT, WIDTH);
    let mut painter = Painter::new(&mut canvas);
    painter.fill(Rect::new(0, 0, 320, 40), theme::CHROME);
    let area = |column: i32| Rect::new(8 + column * 100, 6, 92, theme::CONTROL_HEIGHT);
    button(&mut painter, area(0), "Save", Look::Primary, Touch::new(true, true));
    button(&mut painter, area(1), "Save", Look::Primary, Touch::default().disabled(true));
    button(&mut painter, area(2), "Cancel", Look::Plain, Touch::default().focused(true));
    switch(&mut painter, Rect::new(10, 50, 40, 22), true, Touch::default());
    tick_box(&mut painter, Rect::new(60, 50, 100, 22), 160, "Always", true, false, true);
    let mut field = TextField::new("").masked(true);
    field.place(Rect::new(180, 48, 120, theme::CONTROL_HEIGHT));
    field.set_text("abc");
    field.set_focused(true);
    field.paint(&mut painter);
    painter.icon(Icon::Monitor, icons::HUGE, 10, 80, theme::TEXT);
    painter.icon_faint(Icon::Users, icons::HUGE, 50, 80, theme::TEXT, 120);
    painter.text(100, 88, "In between", theme::DESKTOP.blend(theme::TEXT, 128));
    panel_over(&mut painter, Rect::new(0, 120, 320, 80), Rect::new(100, 140, 120, 40));
    pixels
}

#[test]
fn everything_follows_the_palette_and_comes_back() {
    let light = sheet();
    let style = TextStyle::new(theme::TEXT, theme::SURFACE);
    assert_eq!(style.background(), 0xFFFFFF);
    assert_eq!(theme::shadow(theme::SHADOW_FOCUSED), theme::SHADOW_FOCUSED);

    theme::use_palette(Theme::Dark, Accent::Teal);
    assert!(theme::is_dark());
    let dark = sheet();
    // The corner of the bar, the ground below it, and the ground of the
    // button with the accent, which gets darker while it is pressed.
    assert_eq!(dark[0], theme::shown_in(theme::CHROME, Theme::Dark, Accent::Teal).to_native());
    assert_eq!(dark[45 * WIDTH], theme::shown_in(theme::SURFACE, Theme::Dark, Accent::Teal).to_native());
    let accent = theme::shown_in(theme::ACCENT, Theme::Dark, Accent::Teal);
    assert_eq!(dark[10 * WIDTH + 12], accent.blend(Color::hex(0), 70).to_native());
    // No white is left where there was a white ground.
    let white = |pixels: &[u32]| pixels.iter().filter(|&&pixel| pixel == 0xFFFFFF).count();
    assert!(white(&light) > WIDTH * HEIGHT / 3);
    assert!(white(&dark) < 500, "{}", white(&dark));
    // What was made of the colours before stays as it was made.
    assert_eq!(style.background(), 0xFFFFFF);
    assert!(theme::shadow(theme::SHADOW_FOCUSED) > theme::SHADOW_FOCUSED);

    // Another accent is another picture, in either theme.
    let mut seen = vec![light.clone(), dark];
    for (theme, accent) in [(Theme::Dark, Accent::Rose), (Theme::Light, Accent::Teal), (Theme::Light, Accent::Rose)] {
        theme::use_palette(theme, accent);
        let sheet = sheet();
        assert!(!seen.contains(&sheet), "{theme:?} {accent:?}");
        seen.push(sheet);
    }

    // And back, to the pixel.
    theme::use_palette(Theme::Light, Accent::Blue);
    assert!(sheet() == light);
}
