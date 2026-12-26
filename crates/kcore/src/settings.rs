//! The settings of DuffOS, in the form the kernel acts on.
//!
//! Where the settings are kept and how they are written is the business of
//! the registry (`duffos-registry`): each of them is a value under the
//! branch `system`. This module is what the desktop, the taskbar and the
//! boot code work with once the values were read: one structure, and the
//! names of the colours, of the themes and of the languages.
//!
//! How things are to look (how large, light or dark, with which accent, in
//! which language) is told to every program as well. What crosses the border
//! for that are plain numbers (`Appearance` in `duffos-abi`); the types here
//! turn themselves into those numbers and back, so that the kernel and the
//! programs mean the same by them.

use crate::display::Size;
use crate::keyboard::layout::Choice;
use crate::mouse::Speed;

/// The colours the desktop can have behind the windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Backdrop {
    #[default]
    Mist,
    Sand,
    Sage,
    Lilac,
    Slate,
}

impl Backdrop {
    pub const ALL: [Backdrop; 5] = [Backdrop::Mist, Backdrop::Sand, Backdrop::Sage, Backdrop::Lilac, Backdrop::Slate];

    /// What the colour is called, in the registry and on the screen.
    pub const fn name(self) -> &'static str {
        match self {
            Backdrop::Mist => "Mist",
            Backdrop::Sand => "Sand",
            Backdrop::Sage => "Sage",
            Backdrop::Lilac => "Lilac",
            Backdrop::Slate => "Slate",
        }
    }

    /// The colour with this name, written with large or small letters.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|backdrop| backdrop.name().eq_ignore_ascii_case(text))
    }
}

/// Whether the surfaces are light and the text is dark, or the other way
/// round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Light,
    Dark,
}

impl Theme {
    pub const ALL: [Theme; 2] = [Theme::Light, Theme::Dark];

    /// What the theme is called in the registry.
    pub const fn name(self) -> &'static str {
        match self {
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }

    /// The theme with this name, written with large or small letters.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|theme| theme.name().eq_ignore_ascii_case(text))
    }
}

/// The one colour that stands out: what is selected, what has the keyboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Accent {
    #[default]
    Blue,
    Teal,
    Green,
    Violet,
    Rose,
    Amber,
    Graphite,
}

impl Accent {
    /// Every accent. A program is told the place in this list, so an accent
    /// that is added later goes to its end.
    pub const ALL: [Accent; 7] = [
        Accent::Blue,
        Accent::Teal,
        Accent::Green,
        Accent::Violet,
        Accent::Rose,
        Accent::Amber,
        Accent::Graphite,
    ];

    /// What the accent is called, in the registry and on the screen.
    pub const fn name(self) -> &'static str {
        match self {
            Accent::Blue => "Blue",
            Accent::Teal => "Teal",
            Accent::Green => "Green",
            Accent::Violet => "Violet",
            Accent::Rose => "Rose",
            Accent::Amber => "Amber",
            Accent::Graphite => "Graphite",
        }
    }

    /// The accent with this name, written with large or small letters.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|accent| accent.name().eq_ignore_ascii_case(text))
    }

    /// The place of the accent in [`Self::ALL`].
    pub const fn place(self) -> u32 {
        self as u32
    }

    /// The accent at a place of [`Self::ALL`].
    pub fn at(place: u32) -> Option<Self> {
        Self::ALL.get(place as usize).copied()
    }
}

/// How large everything on the screen is to be drawn. Kept in quarters,
/// which is what every size there is comes out even in, and what the
/// characters of the font exist for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scale(u8);

impl Scale {
    /// The sizes there are: 100, 125, 150 and 200 percent.
    pub const ALL: [Scale; 4] = [Scale(4), Scale(5), Scale(6), Scale(8)];

    /// The size in quarters: 4 for 100 percent.
    pub const fn quarters(self) -> u32 {
        self.0 as u32
    }

    /// The size of so many quarters.
    pub fn from_quarters(quarters: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|scale| scale.quarters() == quarters)
    }

    /// The size in percent.
    pub const fn percent(self) -> u32 {
        self.quarters() * 25
    }

    /// The size of so many percent.
    pub fn from_percent(percent: i64) -> Option<Self> {
        Self::ALL.into_iter().find(|scale| i64::from(scale.percent()) == percent)
    }
}

/// 100 percent: a pixel of a program is one of the screen.
impl Default for Scale {
    fn default() -> Self {
        Self::ALL[0]
    }
}

/// What the computer does when its power button is pressed, or its lid is closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerAction {
    /// The same as "Shut down" in the Menu: whoever has work that is not saved is
    /// asked about it first.
    ShutDown,
    Nothing,
}

impl PowerAction {
    pub const ALL: [PowerAction; 2] = [PowerAction::ShutDown, PowerAction::Nothing];

    /// What it is called in the registry.
    pub const fn name(self) -> &'static str {
        match self {
            PowerAction::ShutDown => "shut down",
            PowerAction::Nothing => "nothing",
        }
    }

    /// The one with this name, written with large or small letters.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|action| action.name().eq_ignore_ascii_case(text))
    }
}

/// What matters more in the processors: that work is done soon, or that it costs little.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pace {
    Saving,
    #[default]
    Balanced,
    Fast,
}

impl Pace {
    pub const ALL: [Pace; 3] = [Pace::Saving, Pace::Balanced, Pace::Fast];

    /// What it is called in the registry.
    pub const fn name(self) -> &'static str {
        match self {
            Pace::Saving => "saving",
            Pace::Balanced => "balanced",
            Pace::Fast => "fast",
        }
    }

    /// The one with this name, written with large or small letters.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|pace| pace.name().eq_ignore_ascii_case(text))
    }
}

/// The bytes a language takes in what programs are told, zeros included.
pub const LANGUAGE_BYTES: usize = 16;

/// The language people are spoken to in, by its tag: `en`, `it`, `pt-br`.
/// The tag is a name of small letters, digits and `-`, because it names
/// files as well.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Language([u8; LANGUAGE_BYTES]);

impl Language {
    /// The language the texts of the system are written in.
    pub const ENGLISH: Language = {
        let mut bytes = [0; LANGUAGE_BYTES];
        (bytes[0], bytes[1]) = (b'e', b'n');
        Language(bytes)
    };

    /// The language with this tag, written with large or small letters.
    /// `None` if the text cannot be a tag; whether there are texts in the
    /// language is not known here.
    pub fn parse(tag: &str) -> Option<Self> {
        let mut bytes = [0; LANGUAGE_BYTES];
        // The last byte stays zero, so that the tag ends for those too who
        // read it up to the first zero.
        let place = bytes[..LANGUAGE_BYTES - 1].get_mut(..tag.len())?;
        place.copy_from_slice(tag.as_bytes());
        place.make_ascii_lowercase();
        let of_letters = |part: &[u8]| !part.is_empty() && part.iter().all(u8::is_ascii_alphanumeric);
        let is_tag = tag.len() >= 2 && place[0].is_ascii_alphabetic() && place.split(|&byte| byte == b'-').all(of_letters);
        is_tag.then_some(Self(bytes))
    }

    /// The tag of the language.
    pub fn tag(&self) -> &str {
        let end = self.0.iter().position(|&byte| byte == 0).unwrap_or(LANGUAGE_BYTES);
        // Letters, digits and dashes, or it would not have become one.
        core::str::from_utf8(&self.0[..end]).unwrap_or("en")
    }

    /// The tag as bytes, filled up with zeros.
    pub const fn to_bytes(self) -> [u8; LANGUAGE_BYTES] {
        self.0
    }

    /// The language [`Self::to_bytes`] made these bytes of.
    pub fn from_bytes(bytes: &[u8; LANGUAGE_BYTES]) -> Option<Self> {
        let end = bytes.iter().position(|&byte| byte == 0)?;
        Self::parse(core::str::from_utf8(&bytes[..end]).ok()?)
    }
}

impl Default for Language {
    fn default() -> Self {
        Self::ENGLISH
    }
}

/// The most bytes of the name of a device for sound that are kept.
const DEVICE_BYTES: usize = 64;

/// The name of a device for sound. Of one that is very long only the beginning counts.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DeviceName([u8; DEVICE_BYTES]);

impl DeviceName {
    /// `None` if the text cannot be the name of a device: nothing is in it, or a sign that
    /// cannot be shown.
    pub fn new(name: &str) -> Option<Self> {
        let end = name.floor_char_boundary(DEVICE_BYTES);
        let name = name[..end].trim();
        if name.is_empty() || name.chars().any(char::is_control) {
            return None;
        }
        let mut bytes = [0; DEVICE_BYTES];
        bytes[..name.len()].copy_from_slice(name.as_bytes());
        Some(Self(bytes))
    }

    pub fn as_str(&self) -> &str {
        let end = self.0.iter().position(|&byte| byte == 0).unwrap_or(DEVICE_BYTES);
        // It was made of a text, which was cut between two characters.
        core::str::from_utf8(&self.0[..end]).unwrap_or("")
    }

    /// Whether this is the name of the device that is called so.
    pub fn is_of(&self, device: &str) -> bool {
        Self::new(device).as_ref() == Some(self)
    }
}

impl core::fmt::Debug for DeviceName {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Debug::fmt(self.as_str(), f)
    }
}

/// How loud everything together is, and what it comes out of.
///
/// Headphones have a volume of their own: what is right for a loudspeaker across the room
/// is not right for the ear, and whoever plugs them in should not find that out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sound {
    /// 0 to 100, for everything but headphones.
    pub volume: u8,
    /// The same for headphones.
    pub headphones: u8,
    /// Nothing is heard, whatever the volume is.
    pub muted: bool,
    /// What the user has chosen that it comes out of; `None` leaves the choice to the
    /// system.
    pub output: Option<DeviceName>,
}

impl Sound {
    /// How far one step of a key or of the wheel goes, in per cent.
    pub const STEP: u8 = 5;

    /// How loud it is, with headphones or without.
    pub const fn level(&self, with_headphones: bool) -> u8 {
        if with_headphones { self.headphones } else { self.volume }
    }

    /// Makes it as loud as this. Whoever does that wants to hear it: it is not muted any more.
    pub fn set_level(&mut self, with_headphones: bool, percent: u8) {
        let level = if with_headphones { &mut self.headphones } else { &mut self.volume };
        *level = percent.min(100);
        self.muted = false;
    }

    /// Makes it louder by so many steps, or quieter if that is a negative number: to a
    /// whole number of steps. What is muted stays so when it is made quieter.
    pub fn turn(&mut self, with_headphones: bool, steps: i32) {
        let (level, step) = (i32::from(self.level(with_headphones)), i32::from(Self::STEP));
        let at = if steps < 0 { (level + step - 1) / step } else { level / step };
        let turned = at.saturating_add(steps).saturating_mul(step).clamp(0, 100);
        let stays_muted = self.muted && steps < 0;
        self.set_level(with_headphones, turned as u8);
        self.muted = stays_muted;
    }

    /// What holds if two change something at the same time: the user this, in the taskbar,
    /// and Settings or the prompt what was `before` to what is `now`. What they have changed
    /// is as they want it, and the rest as it is here.
    pub fn joined(self, before: Self, now: Self) -> Self {
        fn one<T: PartialEq>(here: T, before: T, now: T) -> T {
            if now == before { here } else { now }
        }
        Self {
            volume: one(self.volume, before.volume, now.volume),
            headphones: one(self.headphones, before.headphones, now.headphones),
            muted: one(self.muted, before.muted, now.muted),
            output: one(self.output, before.output, now.output),
        }
    }
}

/// What a touchpad makes of the fingers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Touchpad {
    /// How far the pointer goes when a finger moves.
    pub speed: Speed,
    /// Touching the pad for a moment is a click.
    pub tap: bool,
    /// What is in a window goes the way two fingers go; if not, the view does.
    pub natural: bool,
    /// It does nothing while somebody types.
    pub ignore_while_typing: bool,
}

/// Everything the user can set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The size of the screen to ask the firmware for at the next start;
    /// `None` leaves the choice to the system.
    pub screen: Option<Size>,
    /// How large everything is to be drawn; `None` leaves the choice to the
    /// system.
    pub scale: Option<Scale>,
    /// One button on the taskbar for all windows of a program.
    pub group_windows: bool,
    /// The date beside the clock on the taskbar.
    pub show_date: bool,
    /// The icons on the desktop.
    pub desktop_icons: bool,
    /// The colour of the desktop.
    pub backdrop: Backdrop,
    /// The layout of the keyboards, and those to change to.
    pub keyboard: Choice,
    /// The keys that do the same as an item of a menu, named beside it:
    /// "Ctrl+V" beside "Paste". For every menu of the system and of every
    /// program; a program that names such keys anywhere else follows it
    /// too.
    pub shortcut_hints: bool,
    /// A window that is dragged to an edge of the screen takes that half of
    /// it, a quarter or all of it. (The keys for these places do so in any
    /// case: nobody presses them by mistake.)
    pub snap_windows: bool,
    /// What happens is told at the edge of the screen. If not, it is only in
    /// the list of the notices: the user does not want to be disturbed.
    pub show_notices: bool,
    /// How far the pointer goes when the mouse is moved.
    pub mouse_speed: Speed,
    /// The mouse lies in the left hand: its two buttons change places.
    pub left_handed: bool,
    pub touchpad: Touchpad,
    /// Light or dark.
    pub theme: Theme,
    /// The colour that stands out.
    pub accent: Accent,
    /// The language people are spoken to in. What has no texts in it speaks
    /// English.
    pub language: Language,
    /// How many processors are used from the next start on; 0 for all there
    /// are.
    pub processors: u32,
    /// Memory that programs do not use for a while is moved to the disk, from the next start on.
    pub swap: bool,
    /// What the power button does.
    pub power_button: PowerAction,
    /// What closing the lid does.
    pub lid: PowerAction,
    /// How full the battery is stands in per cent beside its sign in the
    /// taskbar.
    pub battery_percentage: bool,
    /// How bright the screen is to be, in per cent of the brightest; `None`
    /// leaves it as the firmware has made it.
    pub brightness: Option<u8>,
    /// How fast the processors are to be, where that can be chosen.
    pub pace: Pace,
    /// How loud it is, and what it comes out of.
    pub sound: Sound,
    /// The volumes on a disk that is plugged in are opened at once.
    pub open_removable_disks: bool,
    /// An adapter for Bluetooth is used, if there is one.
    pub bluetooth: bool,
}

impl Settings {
    /// The settings of a system on which nothing was ever set.
    pub const DEFAULT: Settings = Settings {
        screen: None,
        scale: None,
        group_windows: true,
        show_date: true,
        desktop_icons: true,
        backdrop: Backdrop::Mist,
        keyboard: Choice::DEFAULT,
        shortcut_hints: true,
        snap_windows: true,
        show_notices: true,
        mouse_speed: Speed::AS_IT_COMES,
        left_handed: false,
        touchpad: Touchpad { speed: Speed::AS_IT_COMES, tap: true, natural: true, ignore_while_typing: true },
        theme: Theme::Light,
        accent: Accent::Blue,
        language: Language::ENGLISH,
        processors: 0,
        swap: true,
        power_button: PowerAction::ShutDown,
        lid: PowerAction::Nothing,
        battery_percentage: false,
        brightness: None,
        pace: Pace::Balanced,
        sound: Sound { volume: 60, headphones: 60, muted: false, output: None },
        open_removable_disks: true,
        bluetooth: true,
    };
}

impl Settings {
    /// The settings that count in safe mode: how things look is as if nothing had ever
    /// been chosen, because that may be what makes the screen unreadable. The language
    /// stays, and so does what the user is used to in the taskbar and with the windows.
    /// The keyboards have the layout that was chosen, and can change to the default one:
    /// it may be the wrong layout that brought somebody here. The registry is not changed
    /// by it.
    pub fn in_safe_mode(self) -> Settings {
        Settings {
            screen: Self::DEFAULT.screen,
            scale: Self::DEFAULT.scale,
            backdrop: Self::DEFAULT.backdrop,
            theme: Self::DEFAULT.theme,
            accent: Self::DEFAULT.accent,
            keyboard: self.keyboard.with_default(),
            ..self
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// What the registry says where the system is to choose the size of the
/// screen, or how large everything on it is drawn, or how bright it is.
pub const AUTOMATIC: &str = "automatic";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyboard::layout::by_id;

    #[test]
    fn a_volume_goes_in_steps_and_ends_the_silence_when_it_grows() {
        let turned = |volume, muted, steps| {
            let mut sound = Sound { volume, muted, ..Settings::DEFAULT.sound };
            sound.turn(false, steps);
            assert_eq!(sound.headphones, 60);
            (sound.volume, sound.muted)
        };
        assert_eq!([1, 2, 99].map(|steps| turned(62, false, steps).0), [65, 70, 100]);
        assert_eq!([-1, -2, -99].map(|steps| turned(62, false, steps).0), [60, 55, 0]);
        assert_eq!((turned(98, false, 1), turned(60, false, i32::MIN)), ((100, false), (0, false)));
        // Louder is heard, quieter stays silent. At the ends nothing changes but that.
        assert_eq!((turned(60, true, 1), turned(60, true, -1)), ((65, false), (55, true)));
        assert_eq!((turned(100, true, 1), turned(0, false, -1)), ((100, false), (0, false)));
        // Headphones have their own.
        let mut sound = Sound { volume: 80, headphones: 20, ..Settings::DEFAULT.sound };
        sound.turn(true, 1);
        sound.muted = true;
        sound.set_level(false, 200);
        assert_eq!((sound.level(false), sound.level(true), sound.muted), (100, 25, false));
    }

    #[test]
    fn two_who_change_the_sound_at_the_same_time_lose_nothing() {
        let before = Settings::DEFAULT.sound;
        let speaker = DeviceName::new("Speaker of Intel HD Audio");
        let here = Sound { volume: 80, ..before };
        // Silent there, louder here: both.
        assert_eq!(here.joined(before, Sound { muted: true, ..before }), Sound { volume: 80, muted: true, ..before });
        let there = Sound { headphones: 30, output: speaker, ..before };
        assert_eq!(here.joined(before, there), Sound { volume: 80, ..there });
        // The same number there and here: what came last.
        assert_eq!(here.joined(before, Sound { volume: 20, ..before }), Sound { volume: 20, ..before });
        assert_eq!(here.joined(before, before), here);
    }

    #[test]
    fn the_name_of_a_device_is_kept_and_found_again() {
        let long = "Lautsprecher ".repeat(5) + "über alles";
        for name in ["Speaker of Intel HD Audio", "Haut-parleur (café)", &long, &long[..64]] {
            let kept = DeviceName::new(name).unwrap();
            assert!(kept.is_of(name), "{name}");
            assert!(!kept.is_of("Headphones of Intel HD Audio"));
        }
        assert_eq!(DeviceName::new(" Speaker ").unwrap().as_str(), "Speaker");
        // The cut is between two characters, and never in the middle of one.
        let cut = "é".repeat(40);
        assert_eq!(DeviceName::new(&("a".to_owned() + &cut)).unwrap().as_str().len(), 63);
        for nothing in ["", "   ", "Spea\nker", "a\0b"] {
            assert_eq!(DeviceName::new(nothing), None);
        }
    }

    #[test]
    fn safe_mode_looks_as_if_nothing_had_been_chosen() {
        let chosen = Settings {
            screen: Some(Size::new(1920, 1080)),
            scale: Scale::from_percent(200),
            backdrop: Backdrop::Slate,
            theme: Theme::Dark,
            accent: Accent::Graphite,
            language: Language::parse("it").unwrap(),
            show_date: false,
            snap_windows: false,
            ..Settings::DEFAULT
        };
        let safe = chosen.in_safe_mode();
        assert_eq!(safe, Settings { language: chosen.language, show_date: false, snap_windows: false, ..Settings::DEFAULT });
        assert_eq!(Settings::DEFAULT.in_safe_mode(), Settings::DEFAULT);
        let italian = Settings { keyboard: Choice::of(by_id("it")).unwrap(), ..Settings::DEFAULT };
        let keyboard = italian.in_safe_mode().keyboard;
        assert_eq!((keyboard.layout.id, keyboard.next().map(|next| next.id)), ("it", Some("us")));
    }

    #[test]
    fn nothing_set_gives_the_defaults() {
        let defaults = Settings::default();
        assert_eq!(defaults, Settings::DEFAULT);
        assert!(defaults.screen.is_none() && defaults.group_windows && defaults.desktop_icons && defaults.show_date);
        assert!(defaults.shortcut_hints && defaults.snap_windows && defaults.show_notices);
        assert_eq!(defaults.backdrop, Backdrop::Mist);
        assert_eq!(Backdrop::default(), Backdrop::Mist);
        assert_eq!((defaults.theme, defaults.accent), (Theme::default(), Accent::default()));
        assert_eq!(defaults.scale.unwrap_or_default().percent(), 100);
        assert_eq!(defaults.language, Language::default());
        assert_eq!(defaults.language.tag(), "en");
        assert_eq!((defaults.processors, defaults.swap), (0, true));
        assert_eq!((defaults.power_button, defaults.lid), (PowerAction::ShutDown, PowerAction::Nothing));
        assert_eq!((defaults.battery_percentage, defaults.brightness, defaults.pace), (false, None, Pace::default()));
        let Sound { volume, headphones, muted, output } = defaults.sound;
        assert_eq!((volume, headphones, muted, output), (60, 60, false, None));
        assert!(defaults.open_removable_disks);
        assert_eq!((defaults.keyboard.layout.id, defaults.keyboard.next()), ("us", None));
        assert_eq!((defaults.mouse_speed, defaults.left_handed), (Speed::default(), false));
        let Touchpad { speed, tap, natural, ignore_while_typing } = defaults.touchpad;
        assert_eq!((speed, tap, natural, ignore_while_typing), (Speed::default(), true, true, true));
    }

    #[test]
    fn a_colour_is_found_by_its_name() {
        for backdrop in Backdrop::ALL {
            assert_eq!(Backdrop::parse(backdrop.name()), Some(backdrop));
            assert_eq!(Backdrop::parse(&backdrop.name().to_ascii_uppercase()), Some(backdrop));
            assert_eq!(Backdrop::parse(&backdrop.name().to_ascii_lowercase()), Some(backdrop));
        }
        for nothing in ["", "black", "Mist ", " Sage", "Mist\n"] {
            assert_eq!(Backdrop::parse(nothing), None, "{nothing:?}");
        }
    }

    #[test]
    fn a_theme_and_an_accent_are_found_by_their_names() {
        for theme in Theme::ALL {
            assert_eq!(Theme::parse(theme.name()), Some(theme));
            assert_eq!(Theme::parse(&theme.name().to_ascii_uppercase()), Some(theme));
        }
        for accent in Accent::ALL {
            assert_eq!(Accent::parse(accent.name()), Some(accent));
            assert_eq!(Accent::parse(&accent.name().to_ascii_lowercase()), Some(accent));
        }
        assert_eq!(Theme::parse("black"), None);
        assert_eq!(Accent::parse("Red"), None);
        assert_eq!(Accent::parse(""), None);
    }

    #[test]
    fn what_the_power_button_does_is_found_by_its_name() {
        for action in PowerAction::ALL {
            assert_eq!(PowerAction::parse(action.name()), Some(action));
            assert_eq!(PowerAction::parse(&action.name().to_ascii_uppercase()), Some(action));
        }
        for nothing in ["", "shutdown", "sleep", "no"] {
            assert_eq!(PowerAction::parse(nothing), None, "{nothing:?}");
        }
    }

    #[test]
    fn a_pace_is_found_by_its_name() {
        for pace in Pace::ALL {
            assert_eq!(Pace::parse(pace.name()), Some(pace));
            assert_eq!(Pace::parse(&pace.name().to_ascii_uppercase()), Some(pace));
        }
        for nothing in ["", "slow", "balance", "fast "] {
            assert_eq!(Pace::parse(nothing), None, "{nothing:?}");
        }
    }

    #[test]
    fn a_program_that_is_told_a_number_finds_the_same_accent() {
        // The numbers are part of the contract with programs that were
        // built long ago: they never change.
        let names = ["Blue", "Teal", "Green", "Violet", "Rose", "Amber", "Graphite"];
        for (place, name) in (0..).zip(names) {
            let accent = Accent::parse(name).unwrap();
            assert_eq!(accent.place(), place);
            assert_eq!(Accent::at(place), Some(accent));
        }
        assert_eq!(Accent::at(Accent::ALL.len() as u32), None);
        assert_eq!(Accent::at(u32::MAX), None);
    }

    #[test]
    fn a_scale_is_the_same_in_quarters_and_in_percent() {
        let there_are = [(4, 100), (5, 125), (6, 150), (8, 200)];
        for (scale, (quarters, percent)) in Scale::ALL.into_iter().zip(there_are) {
            assert_eq!((scale.quarters(), scale.percent()), (quarters, percent));
            assert_eq!(Scale::from_quarters(quarters), Some(scale));
            assert_eq!(Scale::from_percent(percent.into()), Some(scale));
        }
        for nothing in [0, 7, 100, u32::MAX] {
            assert_eq!(Scale::from_quarters(nothing), None);
        }
        for nothing in [0, 4, 175, -100, i64::MAX] {
            assert_eq!(Scale::from_percent(nothing), None);
        }
    }

    #[test]
    fn a_language_is_a_tag_that_can_name_a_file() {
        for (written, tag) in [("en", "en"), ("it", "it"), ("IT", "it"), ("pt-BR", "pt-br"), ("de-1996", "de-1996")] {
            let language = Language::parse(written).unwrap();
            assert_eq!(language.tag(), tag);
            assert_eq!(Language::from_bytes(&language.to_bytes()), Some(language));
        }
        // As long as fits in front of a zero, and one letter more.
        let longest = "a23456789012345";
        assert_eq!(Language::parse(longest).unwrap().tag(), longest);
        assert_eq!(Language::parse(longest).unwrap().to_bytes()[LANGUAGE_BYTES - 1], 0);
        assert_eq!(Language::parse("a234567890123456"), None);
        for nothing in ["", "e", "../it", "it/", "it ", "it-", "-it", "pt--br", "1a", "it\0", "português"] {
            assert_eq!(Language::parse(nothing), None, "{nothing:?}");
        }
    }

    #[test]
    fn bytes_that_are_no_tag_are_no_language() {
        let mut bytes = Language::ENGLISH.to_bytes();
        assert_eq!(&bytes[..3], b"en\0");
        assert_eq!(Language::from_bytes(&[0; LANGUAGE_BYTES]), None);
        assert_eq!(Language::from_bytes(&[b'a'; LANGUAGE_BYTES]), None);
        bytes[1] = 0xFF;
        assert_eq!(Language::from_bytes(&bytes), None);
    }
}
