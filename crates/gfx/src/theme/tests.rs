extern crate std;

use super::*;

/// How bright a colour is to the eye, from 0 to 1, by the formula of the
/// Web Content Accessibility Guidelines.
fn luminance(colour: u32) -> f64 {
    let part = |shift: u32| {
        let value = f64::from(colour >> shift & 0xFF) / 255.0;
        if value <= 0.03928 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0)
}

/// The contrast of two colours by the same guidelines: from 1, for none, to
/// 21, for black and white.
fn contrast(one: u32, other: u32) -> f64 {
    let (one, other) = (luminance(one), luminance(other));
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

/// Every theme with every accent.
fn looks() -> impl Iterator<Item = (Theme, Accent)> {
    Theme::ALL.into_iter().flat_map(|theme| Accent::ALL.map(|accent| (theme, accent)))
}

fn colour(color: Color, (theme, accent): (Theme, Accent)) -> u32 {
    let (r, g, b) = shown_in(color, theme, accent).rgb();
    u32::from_be_bytes([0, r, g, b])
}

const BACKDROPS: [Color; 5] = [DESKTOP, SAND, SAGE, LILAC, SLATE];

/// Asks for a contrast between everything in `above` and everything in
/// `below`, in every look.
fn at_least(least: f64, above: &[(&str, Color)], below: &[(&str, Color)]) {
    for look in looks() {
        for (name, color) in above {
            for (ground, under) in below {
                let found = contrast(colour(*color, look), colour(*under, look));
                assert!(found >= least, "{name} on {ground}, {look:?}: {found:.2}, not {least}");
            }
        }
    }
}

/// Lists colours with their names.
macro_rules! named {
    ($($color:ident),* $(,)?) => { &[$((stringify!($color), $color)),*] };
}

#[test]
fn the_light_theme_with_blue_is_the_look_there_always_was() {
    for (color, was) in [
        (DESKTOP, 0xD7E4E9),
        (SAND, 0xEBE3D2),
        (SAGE, 0xD9E6D8),
        (LILAC, 0xE1DDEE),
        (SLATE, 0xC5D0D8),
        (SURFACE, 0xFFFFFF),
        (CHROME, 0xECF2F4),
        (CHROME_INACTIVE, 0xF3F6F8),
        (TEXT, 0x1B2733),
        (TEXT_MUTED, 0x62727D),
        (TEXT_FAINT, 0xA3AFB7),
        (ACCENT, 0x2C6CB0),
        (ACCENT_MARK, 0x2C6CB0),
        (ON_ACCENT, 0xFFFFFF),
        (ON_DISABLED, 0xFFFFFF),
        (KNOB, 0xFFFFFF),
        (SELECTION, 0xD2E3F5),
        (HOVER, 0xEDF3F7),
        (HOVER_CHROME, 0xDDE7EC),
        (PRESSED, 0xCDDAE1),
        (DANGER, 0xD6494A),
        (DANGER_GROUND, 0xD6494A),
        (GOOD, 0x2E8B6A),
        (BORDER, 0xBAC7CE),
        (DIVIDER, 0xDCE4E8),
        (SHADE, 0x1B2733),
        (ICON_SLATE, 0x2F3E4B),
        (ICON_STEEL, 0x5B7083),
        (ICON_BLUE, 0x2C6CB0),
    ] {
        assert_eq!(colour(color, (Theme::Light, Accent::Blue)), was, "{color:?}");
    }
    assert_eq!(COLOURS.len(), 29);
    // Before anybody has chosen, that is what is in use.
    assert!((0..COLOURS.len()).all(|place| in_use(place) == colour_of(place, Theme::default(), Accent::default())));
}

#[test]
fn the_accent_of_a_theme_is_in_both_lists() {
    for theme in Theme::ALL {
        for (role, colour) in [Role::Accent, Role::AccentMark, Role::Selection].into_iter().zip(of_accent(theme, Accent::Blue)) {
            let (light, dark) = COLOURS[role as usize];
            assert_eq!(if theme == Theme::Light { light } else { dark }, colour, "{role:?}");
        }
    }
}

#[test]
fn text_can_be_read() {
    at_least(
        4.5,
        named![TEXT],
        named![
            SURFACE,
            CHROME,
            CHROME_INACTIVE,
            SELECTION,
            HOVER,
            HOVER_CHROME,
            PRESSED,
            DESKTOP,
            SAND,
            SAGE,
            LILAC,
            SLATE
        ],
    );
    // The light theme had less than 4.5 on the bars before there was a dark
    // one, and stays as it is.
    at_least(4.3, named![TEXT_MUTED], named![SURFACE, CHROME, CHROME_INACTIVE, HOVER]);
    at_least(3.4, named![TEXT_MUTED], named![SELECTION, HOVER_CHROME, PRESSED]);
    at_least(4.5, named![ON_ACCENT], named![ACCENT]);
    at_least(4.1, named![DANGER, GOOD], named![SURFACE]);
}

#[test]
fn what_cannot_be_used_is_faint_and_still_there() {
    for look in looks() {
        for (off, on, ground) in [
            (TEXT_FAINT, TEXT_MUTED, SURFACE),
            (TEXT_FAINT, TEXT_MUTED, CHROME),
            (ON_DISABLED, TEXT, BORDER),
        ] {
            let found = contrast(colour(off, look), colour(ground, look));
            let usable = contrast(colour(on, look), colour(ground, look));
            assert!((1.7..3.3).contains(&found), "{off:?} on {ground:?}, {look:?}: {found:.2}");
            assert!(usable > found * 1.5, "{off:?} on {ground:?}, {look:?}: {found:.2} beside {usable:.2}");
        }
    }
}

#[test]
fn marks_and_signs_can_be_seen() {
    at_least(
        3.0,
        named![ACCENT_MARK],
        named![SURFACE, CHROME, CHROME_INACTIVE, SELECTION, HOVER, HOVER_CHROME, BORDER, DESKTOP, SAND, SAGE, LILAC, SLATE],
    );
    at_least(3.0, named![ACCENT], named![SURFACE]);
    at_least(3.0, named![KNOB], named![ACCENT]);
    at_least(3.0, named![ON_ACCENT], named![DANGER_GROUND]);
    at_least(1.7, named![BORDER], named![SURFACE]);
    at_least(1.7, named![KNOB], named![BORDER]);
    at_least(2.7, named![ICON_SLATE, ICON_STEEL, ICON_BLUE], named![SURFACE, CHROME, DESKTOP, SAND, SAGE, LILAC, SLATE]);
}

#[test]
fn a_colour_that_is_no_role_stays_what_it_is() {
    for look in looks() {
        assert_eq!(colour(Color::hex(0x123456), look), 0x123456);
    }
    for color in BACKDROPS {
        assert_eq!(color.now().now(), color.now());
        assert_eq!(color.now(), shown_in(color, Theme::Light, Accent::Blue));
    }
}
