//! What a layout of the keyboard is: which characters stand on which key.
//!
//! A key is named by its usage, the number a USB keyboard has for it, whatever
//! is printed on it. 48 keys of a keyboard have other characters in other
//! countries. Each of them has up to four: alone, with Shift, with AltGr, and
//! with both. The layouts themselves are in [`super::layouts`], as texts that
//! look like the keyboard.
//!
//! Some characters are *dead*: pressed alone the key does nothing that shows, and
//! the accent goes onto the next letter. Which letters there are with an accent is
//! the same for every layout ([`compose`]).
//!
//! One layout is in use for all keyboards ([`in_use`]). Whoever types with a
//! layout of its own (a test, a field that is filled in before the system runs)
//! makes its [`super::Keyboard`] with that one.

use core::fmt;
use core::iter;
use core::sync::atomic::{AtomicUsize, Ordering};

pub use super::layouts::ALL;

/// The rows of the keys that have characters, from the top: how many keys each
/// has.
const ROWS: [usize; 4] = [13, 12, 12, 11];
/// The keys that have characters, by usage, row by row and from the left. The
/// first of the last row is the one between the left Shift and Z that American
/// keyboards do not have.
const KEYS: [u8; 48] = [
    0x35, 0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2D, 0x2E,
    0x14, 0x1A, 0x08, 0x15, 0x17, 0x1C, 0x18, 0x0C, 0x12, 0x13, 0x2F, 0x30,
    0x04, 0x16, 0x07, 0x09, 0x0A, 0x0B, 0x0D, 0x0E, 0x0F, 0x33, 0x34, 0x31,
    0x64, 0x1D, 0x1B, 0x06, 0x19, 0x05, 0x11, 0x10, 0x36, 0x37, 0x38,
];
/// The key that has the place of 0x31 on keyboards with a high Enter key.
const OTHER_BACKSLASH: u8 = 0x32;
const BACKSLASH: u8 = 0x31;
/// The space bar, which is the same everywhere.
pub(super) const SPACE: u8 = 0x2C;

/// The bits of a level: which characters of a key are meant.
pub(super) const SHIFT: u8 = 1;
pub(super) const ALT_GR: u8 = 2;
const LEVELS: usize = 4;

/// A layout of the keyboard.
pub struct Layout {
    /// What the registry and the files of the languages call it.
    pub id: &'static str,
    /// What the log calls it, and, translated, the user: "Italian".
    pub name: &'static str,
    /// The two or three letters that stand for it in the taskbar.
    pub sign: &'static str,
    /// The characters of each level, in four texts for the four rows. A blank is
    /// a key without a character.
    pub(super) levels: [[&'static str; ROWS.len()]; LEVELS],
    /// The characters that are dead, with their level.
    pub(super) dead: &'static [(u8, char)],
    /// The key beside the zero of the number pad.
    pub(super) decimal: char,
}

/// Two layouts are the same if they have the same name.
impl PartialEq for Layout {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for Layout {}

impl fmt::Debug for Layout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Layout({})", self.id)
    }
}

/// A key and what is held with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stroke {
    pub usage: u8,
    pub shift: bool,
    pub alt_gr: bool,
}

impl Stroke {
    fn new(usage: u8, level: u8) -> Self {
        Self { usage, shift: level & SHIFT != 0, alt_gr: level & ALT_GR != 0 }
    }
}

/// What has to be pressed for a character: one key, or two if an accent is put
/// onto a letter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Strokes {
    pub accent: Option<Stroke>,
    pub key: Stroke,
}

impl Layout {
    /// The character of a key at a level. `None` if the key has none there, or
    /// is none of those that differ from layout to layout.
    pub(super) fn character(&self, usage: u8, level: u8) -> Option<char> {
        let usage = if usage == OTHER_BACKSLASH { BACKSLASH } else { usage };
        let mut place = KEYS.iter().position(|&key| key == usage)?;
        let mut row = 0;
        while place >= ROWS[row] {
            place -= ROWS[row];
            row += 1;
        }
        self.levels[level as usize][row].chars().nth(place).filter(|&character| character != ' ')
    }

    /// Whether a character at a level is an accent that waits for its letter.
    pub(super) fn is_dead(&self, level: u8, character: char) -> bool {
        self.dead.contains(&(level, character))
    }

    /// Whether the keys have a third character, so that the right Alt key is
    /// AltGr.
    pub fn has_alt_gr(&self) -> bool {
        self.levels[ALT_GR as usize].iter().any(|row| row.chars().any(|character| character != ' '))
    }

    /// The character of a key at a level while Caps Lock is on.
    ///
    /// Where the small and the large form of a letter are on one key, the two
    /// change places. A letter whose large form is on no key (the è of the
    /// Italian layout, with é above it) becomes large, whichever of the two it
    /// is: there is no other way to type it.
    pub(super) fn with_caps_lock(&self, usage: u8, level: u8) -> Option<char> {
        let small = self.character(usage, level & !SHIFT);
        let large = self.character(usage, level | SHIFT);
        if large.is_some() && small.and_then(large_form) == large {
            return self.character(usage, level ^ SHIFT);
        }
        let character = self.character(usage, level)?;
        Some(large_form(character).unwrap_or(character))
    }

    /// How a character is typed: the way back from what a keyboard makes of its
    /// keys. `None` if this layout has no way to type it.
    pub fn key_for(&self, character: char) -> Option<Strokes> {
        if character == ' ' {
            return Some(Strokes { accent: None, key: Stroke::new(SPACE, 0) });
        }
        if let Some(key) = self.stroke_of(character, false) {
            return Some(Strokes { accent: None, key });
        }
        // An accent alone is the accent and a blank; a letter with one is the
        // accent and the letter.
        self.dead.iter().find_map(|&(_, accent)| {
            let key = if accent == character {
                Stroke::new(SPACE, 0)
            } else {
                self.stroke_of(letter_under(accent, character)?, false)?
            };
            Some(Strokes { accent: Some(self.stroke_of(accent, true)?), key })
        })
    }

    /// The first key with a character that is dead, or that is not.
    fn stroke_of(&self, character: char, dead: bool) -> Option<Stroke> {
        (0..LEVELS as u8).find_map(|level| {
            let usage = KEYS.into_iter().find(|&usage| self.character(usage, level) == Some(character))?;
            (self.is_dead(level, character) == dead).then(|| Stroke::new(usage, level))
        })
    }
}

/// The large form of a small letter, of those that the font can show.
fn large_form(small: char) -> Option<char> {
    // In Latin-1 the large letters stand 32 places in front of the small ones.
    // What is left out between them is the division sign; the last one, ÿ, has
    // its large form elsewhere.
    matches!(small, 'a'..='z' | 'à'..='ö' | 'ø'..='þ').then(|| (small as u8 - 0x20) as char)
}

/// The letters that take an accent, and what they are with it. US International
/// has the accents on the keys of the quotes, with the quotes as their signs; the
/// first of them makes the cedilla as well.
const ACCENTS: [(char, &str, &str); 7] = [
    ('`', "aeiouAEIOU", "àèìòùÀÈÌÒÙ"),
    ('´', "aeiouyAEIOUY", "áéíóúýÁÉÍÓÚÝ"),
    ('\'', "aeiouycAEIOUYC", "áéíóúýçÁÉÍÓÚÝÇ"),
    ('^', "aeiouAEIOU", "âêîôûÂÊÎÔÛ"),
    ('¨', "aeiouyAEIOU", "äëïöüÿÄËÏÖÜ"),
    ('"', "aeiouyAEIOU", "äëïöüÿÄËÏÖÜ"),
    ('~', "anoANO", "ãñõÃÑÕ"),
];

/// The letter with this accent, if there is one.
pub fn compose(accent: char, letter: char) -> Option<char> {
    let (_, letters, composed) = ACCENTS.iter().find(|(sign, ..)| *sign == accent)?;
    letters.chars().zip(composed.chars()).find(|&(plain, _)| plain == letter).map(|(_, composed)| composed)
}

/// The letter that becomes `composed` with this accent.
fn letter_under(accent: char, composed: char) -> Option<char> {
    let (_, letters, all) = ACCENTS.iter().find(|(sign, ..)| *sign == accent)?;
    letters.chars().zip(all.chars()).find(|&(_, with_it)| with_it == composed).map(|(letter, _)| letter)
}

/// The layout with this name, written with large or small letters.
pub fn by_id(id: &str) -> Option<&'static Layout> {
    ALL.iter().find(|layout| layout.id.eq_ignore_ascii_case(id))
}

/// The layout that comes after this one where all of them are gone through.
pub fn after(layout: &Layout) -> &'static Layout {
    let place = ALL.iter().position(|other| other == layout).unwrap_or(0);
    &ALL[(place + 1) % ALL.len()]
}

/// How many layouts there can be to change to.
pub const MOST_OTHERS: usize = 4;
/// How many the user can choose: those, and the one that is in use.
pub const MOST: usize = MOST_OTHERS + 1;

/// The layouts to change to, in the order the user wants them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Others([Option<&'static Layout>; MOST_OTHERS]);

impl Others {
    pub const NONE: Self = Self([None; MOST_OTHERS]);

    /// These layouts. `None` if they are more than [`MOST_OTHERS`].
    pub fn new(layouts: impl IntoIterator<Item = &'static Layout>) -> Option<Self> {
        let mut others = Self::NONE;
        for (place, layout) in layouts.into_iter().enumerate() {
            *others.0.get_mut(place)? = Some(layout);
        }
        Some(others)
    }

    pub fn iter(&self) -> impl Iterator<Item = &'static Layout> + use<> {
        self.0.into_iter().flatten()
    }
}

/// The layouts the user has chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    /// The one that the keyboards have.
    pub layout: &'static Layout,
    pub others: Others,
}

impl Choice {
    /// The choice of a system on which nothing was chosen.
    pub const DEFAULT: Self = Self { layout: &ALL[0], others: Others::NONE };

    /// The layout to change to: the first of the others that is another one.
    pub fn next(&self) -> Option<&'static Layout> {
        self.others.iter().find(|other| *other != self.layout)
    }

    /// The choice after a change to the next layout, which gives its place to the
    /// one that was in use. `None` if there is no other.
    pub fn changed_over(&self) -> Option<Self> {
        let next = self.next()?;
        let others = self.others.0.map(|other| if other == Some(next) { Some(self.layout) } else { other });
        Some(Self { layout: next, others: Others(others) })
    }

    /// The choice with the default layout to change to as well, if it is not among them.
    /// Where there is no room for it, the last one gives way.
    pub fn with_default(self) -> Self {
        let default = Self::DEFAULT.layout;
        if self.all().any(|layout| layout == default) {
            return self;
        }
        let others = self.all().skip(1).take(MOST_OTHERS - 1).chain([default]);
        Others::new(others).map_or(self, |others| Self { others, ..self })
    }

    /// All of them as one list: the one in use first, and each of them once.
    pub fn all(self) -> impl Iterator<Item = &'static Layout> {
        let Self { layout, others } = self;
        let is_new = move |&(place, other): &(usize, &Layout)| {
            other != layout && !others.iter().take(place).any(|before| before == other)
        };
        iter::once(layout).chain(others.iter().enumerate().filter(is_new).map(|(_, other)| other))
    }

    /// The choice that such a list stands for. `None` for an empty one, and for one
    /// of more than [`MOST`].
    pub fn of(layouts: impl IntoIterator<Item = &'static Layout>) -> Option<Self> {
        let mut layouts = layouts.into_iter();
        Some(Self { layout: layouts.next()?, others: Others::new(layouts)? })
    }

    /// The choice after `layout` was put to use. If it is one of them it goes to the
    /// top of the list; otherwise it takes the place of the one that was in use.
    pub fn with(self, layout: &'static Layout) -> Self {
        let has_it = self.all().any(|other| other == layout);
        let others = self.all().skip(usize::from(!has_it)).filter(|&other| other != layout);
        // One is left out in either case, so there is room for the others.
        Others::new(others).map_or(self, |others| Self { layout, others })
    }
}

impl Default for Choice {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Which of [`ALL`] the keyboards have.
static IN_USE: AtomicUsize = AtomicUsize::new(0);

/// Gives every keyboard this layout, from the next key on.
pub fn use_layout(layout: &'static Layout) {
    let place = ALL.iter().position(|other| other == layout).unwrap_or(0);
    IN_USE.store(place, Ordering::Relaxed);
}

/// The layout that the keyboards have.
pub fn in_use() -> &'static Layout {
    &ALL[IN_USE.load(Ordering::Relaxed)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_has_its_place_in_every_layout() {
        for layout in &ALL {
            for (level, rows) in layout.levels.iter().enumerate() {
                let keys = rows.map(|row| row.chars().count());
                // A level that no key has is not written out.
                assert!(keys == ROWS || (level > 1 && keys == [0; 4]), "{}, level {level}: {keys:?}", layout.id);
            }
            // Every key types something, and most something else with Shift.
            for usage in KEYS {
                let plain = layout.character(usage, 0);
                assert!(plain.is_some(), "{}: {usage:#04x}", layout.id);
                assert_ne!(plain, layout.character(usage, SHIFT), "{}: {usage:#04x}", layout.id);
            }
            assert_eq!(layout.character(0x31, 0), layout.character(0x32, 0));
            for nothing in [0x00, SPACE, 0x28, 0x63, 0x65, 0xE0, 0xFF] {
                assert_eq!(layout.character(nothing, 0), None);
            }
            for &(level, accent) in layout.dead {
                assert!(layout.stroke_of(accent, true).is_some(), "{}: {accent} at level {level}", layout.id);
                assert_eq!(layout.is_dead(level, accent), layout.levels[level as usize].concat().contains(accent));
            }
        }
    }

    #[test]
    fn the_letters_are_in_every_layout_in_both_sizes() {
        for layout in &ALL {
            for letter in 'a'..='z' {
                let key = layout.key_for(letter).unwrap().key;
                assert_eq!((key.shift, key.alt_gr), (false, false));
                assert_eq!(layout.key_for(letter.to_ascii_uppercase()).unwrap().key, Stroke { shift: true, ..key });
            }
        }
    }

    #[test]
    fn whatever_the_command_prompt_needs_can_be_typed() {
        for layout in &ALL {
            for character in ' '..='~' {
                assert!(layout.key_for(character).is_some(), "{}: {character}", layout.id);
            }
        }
    }

    #[test]
    fn how_something_is_typed() {
        let typed = |id: &str, character| by_id(id).unwrap().key_for(character);
        let key = |usage, shift, alt_gr| Stroke { usage, shift, alt_gr };
        let alone = |key| Some(Strokes { accent: None, key });
        assert_eq!(typed("us", '\\'), alone(key(0x31, false, false)));
        assert_eq!(typed("us", 'é'), None);
        assert_eq!(typed("it", '\\'), alone(key(0x35, false, false)));
        assert_eq!(typed("it", '{'), alone(key(0x2F, true, true)));
        assert_eq!(typed("it", 'È'), None);
        // An accent of its own, where there are only dead ones, and a letter that
        // no key has.
        assert_eq!(typed("de", '^'), Some(Strokes { accent: Some(key(0x35, false, false)), key: key(SPACE, false, false) }));
        assert_eq!(typed("es", 'á'), Some(Strokes { accent: Some(key(0x34, false, false)), key: key(0x04, false, false) }));
        assert_eq!(typed("fr", 'Ê'), Some(Strokes { accent: Some(key(0x2F, false, false)), key: key(0x08, true, false) }));
        // A key that has it is better than two.
        assert_eq!(typed("fr", 'é'), alone(key(0x1F, false, false)));
        assert_eq!(typed("us-intl", 'é'), alone(key(0x08, false, true)));
    }

    #[test]
    fn alt_gr_is_there_where_a_key_has_a_third_character() {
        let with: Vec<&str> = ALL.iter().filter(|layout| layout.has_alt_gr()).map(|layout| layout.id).collect();
        assert_eq!(with, ["us-intl", "uk", "it", "de", "fr", "es"]);
    }

    #[test]
    fn an_accent_and_a_letter() {
        assert_eq!(compose('`', 'e'), Some('è'));
        assert_eq!(compose('´', 'E'), Some('É'));
        assert_eq!(compose('\'', 'c'), Some('ç'));
        assert_eq!(compose('´', 'c'), None);
        assert_eq!(compose('"', 'u'), compose('¨', 'u'));
        assert_eq!(compose('~', 'n'), Some('ñ'));
        for (accent, letters, composed) in ACCENTS {
            assert_eq!(letters.chars().count(), composed.chars().count(), "{accent}");
        }
        for (accent, letter) in [('^', 'x'), ('¨', 'Y'), ('x', 'a'), ('`', 'è'), (' ', ' ')] {
            assert_eq!(compose(accent, letter), None);
        }
        // Every accent of a layout goes onto something.
        for (_, accent) in ALL.iter().flat_map(|layout| layout.dead) {
            assert!(ACCENTS.iter().any(|(sign, ..)| sign == accent), "{accent}");
        }
    }

    #[test]
    fn small_and_large_letters_beyond_the_alphabet() {
        for small in ('a'..='z').chain('\u{80}'..='\u{FF}') {
            let large = small.to_uppercase().collect::<Vec<_>>();
            let one = (large.len() == 1 && large[0] != small && large[0] < '\u{FF}').then(|| large[0]);
            assert_eq!(large_form(small), one, "{small}");
        }
    }

    fn layout(id: &str) -> &'static Layout {
        by_id(id).unwrap()
    }

    fn choice(id: &str, others: &[&str]) -> Choice {
        Choice { layout: layout(id), others: Others::new(others.iter().map(|id| layout(id))).unwrap() }
    }

    #[test]
    fn all_layouts_are_gone_through_one_after_the_other() {
        let mut seen = vec![layout("it")];
        while after(seen[seen.len() - 1]) != seen[0] {
            seen.push(after(seen[seen.len() - 1]));
        }
        assert_eq!(seen.len(), ALL.len());
        assert!(ALL.iter().all(|layout| seen.contains(&layout)));
    }

    #[test]
    fn two_layouts_change_places() {
        assert_eq!(Choice::default(), choice("us", &[]));
        assert_eq!((Choice::default().next(), Choice::default().changed_over()), (None, None));

        let italian = choice("us", &["it", "de"]).changed_over().unwrap();
        assert_eq!(italian, choice("it", &["us", "de"]));
        assert_eq!(italian.changed_over(), Some(choice("us", &["it", "de"])));
        // Somebody has written the layout in use among the others as well.
        assert_eq!(choice("it", &["it", "us"]).changed_over(), Some(choice("us", &["it", "it"])));
        assert_eq!(choice("us", &["it", "it"]).next(), Some(layout("it")));
        assert_eq!(choice("it", &["it"]).changed_over(), None);

        assert_eq!(Others::new([layout("it"); MOST_OTHERS]).unwrap().iter().count(), MOST_OTHERS);
        assert_eq!(Others::new([layout("it"); MOST_OTHERS + 1]), None);
    }

    #[test]
    fn a_choice_is_a_list_with_the_one_in_use_at_its_top() {
        let ids = |choice: Choice| choice.all().map(|layout| layout.id).collect::<Vec<_>>();
        assert_eq!(ids(Choice::DEFAULT), ["us"]);
        assert_eq!(ids(choice("it", &["us", "de"])), ["it", "us", "de"]);
        // The registry may have the same one several times.
        assert_eq!(ids(choice("it", &["us", "it", "us", "de"])), ["it", "us", "de"]);
        assert_eq!(ids(choice("it", &["it"])), ["it"]);

        for ids in [&["fr"][..], &["it", "us"], &["us", "it", "de", "fr", "es"]] {
            assert_eq!(Choice::of(ids.iter().map(|id| layout(id))), Some(choice(ids[0], &ids[1..])));
        }
        assert_eq!(Choice::of([]), None);
        assert_eq!(Choice::of(&ALL[..MOST]).map(|choice| choice.all().count()), Some(MOST));
        assert_eq!(Choice::of(&ALL[..MOST + 1]), None);
    }

    #[test]
    fn a_layout_is_put_to_use() {
        // One that the user has goes to the top, and none is lost.
        let three = choice("us", &["it", "de"]);
        assert_eq!(three.with(layout("de")), choice("de", &["us", "it"]));
        assert_eq!(three.with(layout("it")), choice("it", &["us", "de"]));
        assert_eq!(three.with(layout("us")), three);
        // Another one replaces the one that was in use, so there are never more.
        assert_eq!(three.with(layout("fr")), choice("fr", &["it", "de"]));
        assert_eq!(Choice::DEFAULT.with(layout("it")), choice("it", &[]));
        let most = choice("us", &["us-intl", "uk", "it", "de"]);
        assert_eq!(most.with(layout("fr")), choice("fr", &["us-intl", "uk", "it", "de"]));
        assert_eq!(most.with(layout("de")), choice("de", &["us", "us-intl", "uk", "it"]));
        assert_eq!(choice("us", &["it", "us", "it"]).with(layout("it")), choice("it", &["us"]));
    }

    #[test]
    fn a_layout_is_found_by_its_name() {
        for layout in &ALL {
            assert_eq!(by_id(layout.id), Some(layout));
            assert_eq!(by_id(&layout.id.to_ascii_uppercase()), Some(layout));
            let alike = |other: &&Layout| other.id == layout.id || other.name == layout.name || other.sign == layout.sign;
            assert_eq!(ALL.iter().filter(alike).count(), 1);
        }
        assert_eq!(ALL[0].id, "us");
        for nothing in ["", "us ", "italian", "ru"] {
            assert_eq!(by_id(nothing), None);
        }
    }
}
