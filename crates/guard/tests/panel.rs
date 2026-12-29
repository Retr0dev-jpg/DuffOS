//! The panel as it is drawn: every question, in every language there is, on
//! the smallest screen and on a usual one.
//!
//! It is one test, because the language and the theme are there once for the
//! whole program.

use std::fs;
use std::path::{Path, PathBuf};

use duffos_gfx::canvas::{Canvas, Rect};
use duffos_gfx::font::text_width;
use duffos_gfx::icons::{Icon, PEOPLE};
use duffos_gfx::painter::Painter;
use duffos_gfx::theme;
use duffos_guard::asks::Asks;
use duffos_guard::panel::{Asking, MOST_SERVERS, Other, Panel, PanelUser, Part, Press, Question, What, Whose};
use duffos_guard::reach::{Asked, Host, IpAddress, Protocol, Reaches};
use duffos_kcore::display::Size;
use duffos_kcore::keyboard::{Key, KeyEvent, Modifiers};
use duffos_kcore::settings::{Accent, Theme};
use duffos_lang::{Catalogue, ENGLISH, Locale};

const SCREENS: [(i32, i32); 3] = [(640, 480), (800, 600), (1280, 800)];
/// The languages in the repository.
const LANGUAGES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../languages");

fn users(count: usize) -> Vec<PanelUser> {
    let names = ["Anna", "Bruno", "Maria Grazia Bianchi-Rossi", "Zoë", "Jean-François", "Ole", "Sofia", "Bo"];
    let user = |index: usize| PanelUser {
        number: index as u16 + 1,
        name: names[index % names.len()].into(),
        picture: PEOPLE[index % PEOPLE.len()],
        has_password: index % names.len() != 1,
    };
    (0..count).map(user).collect()
}

/// As long as the name of a server can be, all but the last few letters of it chosen to look like another one.
const LONG_NAME: &str = "api.chat.com.a-very-long-part-of-the-name-of-a-server-that-nobody-reads.and-one-more-like-it-with-many-letters.\
    and-a-third-one-which-is-there-to-make-it-longer.and-a-fourth-one-for-the-same.a-fifth-one.and-a-sixth-one.evil.example";

fn chat(other: Option<Other>) -> Box<Asking> {
    Box::new(Asking { program: "Chat".into(), icon: Icon::Program, file: "/Apps/Chat/chat.app".into(), maker: None, other })
}

/// Two programs whose names, files and makers are as long as there is room for.
fn at_most() -> Box<Asking> {
    Box::new(Asking {
        program: "Settings of the whole computer and of everything that is in it".into(),
        icon: Icon::Program,
        file: format!("/Home/{}/x.app", "a very long name of a folder/".repeat(40)),
        maker: Some("a name of a maker that is as long as the longest one there can be, and longer than that ".repeat(2)),
        other: Some(Other::Started("Another program with a name that takes more than a line".into())),
    })
}

fn server(by: Box<Asking>, host: &str, address: Option<&str>, port: Option<u16>, is_local: bool) -> Question {
    let address = address.map(|address| IpAddress::parse(address).unwrap());
    let to = Asked::new(Host::read(host).unwrap(), address, port, &[]);
    assert_eq!(to.is_local, is_local);
    Question::Server { by, to }
}

fn type_in(panel: &mut Panel, text: &str) {
    for ch in text.chars() {
        let modifiers = Modifiers { shift: false, ctrl: false, alt: false };
        panel.key(&KeyEvent { key: Key::Character(ch), pressed: true, modifiers, character: Some(ch) }, 5000);
    }
}

/// Every question, with something said where there is something to say.
fn panels(screen: Rect) -> Vec<(&'static str, Panel)> {
    let ask = |question| {
        let mut panel = Panel::new(question, screen, 0);
        panel.set_layout("US");
        panel.set_time("14:05");
        panel.tick(5000);
        panel
    };
    let elevate = |who: Vec<PanelUser>, own| Question::Elevate {
        program: "Settings".into(),
        reason: "Change the size of the screen".into(),
        who,
        own,
        holds: true,
    };
    let mut panels = vec![
        ("sign-in", ask(Question::SignIn { users: users(4), chosen: 2 })),
        ("sign-in-one", ask(Question::SignIn { users: users(1), chosen: 0 })),
        ("sign-in-open", ask(Question::SignIn { users: users(3), chosen: 1 })),
        ("sign-in-all", ask(Question::SignIn { users: users(16), chosen: 4 })),
        ("locked", ask(Question::Unlock { user: users(1).remove(0) })),
        ("elevate-own", ask(elevate(users(1), true))),
        ("elevate-other", ask(elevate(users(6), false))),
        (
            "elevate-all",
            ask(Question::Elevate {
                program: "The Settings of the whole computer it is".into(),
                reason: "Change something that takes many words to say, because it is about more than one thing. ".repeat(5),
                who: users(16),
                own: false,
                holds: true,
            }),
        ),
        ("elevate-open", ask(elevate(vec![users(2).remove(1)], true))),
        (
            "permission",
            ask(Question::Permission {
                program: "knock".into(),
                icon: Icon::Program,
                file: "/samples/knock.app".into(),
                maker: None,
                asks: Asks::BEFORE_PERMISSIONS,
                servers: Reaches::default(),
            }),
        ),
        (
            "permission-signed",
            ask(Question::Permission {
                program: "Clock".into(),
                icon: Icon::Program,
                file: "/Apps/Clock/clock.app".into(),
                maker: Some("somebody unknown (7f3a 91c2 04de 55b0)".into()),
                asks: Asks::read("documents, network, usb"),
                servers: Reaches::parse("api.chat.com:443, *.chat.com:web").unwrap(),
            }),
        ),
        (
            "permission-long",
            ask(Question::Permission {
                program: "Settings of the whole computer and of everything that is in it".into(),
                icon: Icon::Program,
                file: format!("/Home/{}/x.app", "a very long name of a folder/".repeat(40)),
                maker: Some("a name of a maker that is as long as the longest one there can be, and longer than that ".repeat(2)),
                asks: Asks::read(
                    "files-read, documents, pictures, network, network-listen, programs, printer, camera, usb, microphone",
                ),
                servers: Reaches::read(Some(&[LONG_NAME; MOST_SERVERS].iter().enumerate().map(|(at, name)| format!("a{at}.{name}:443,")).collect::<String>())),
            }),
        ),
        ("server", ask(server(chat(None), "api.chat.com", None, Some(443), false))),
        ("server-long", ask(server(at_most(), LONG_NAME, None, Some(50_505), false))),
        ("server-no-port", ask(server(chat(Some(Other::Started("curl".into()))), "api.chat.com", None, None, false))),
        ("server-address", ask(server(chat(None), "203.0.113.7", None, Some(25), false))),
        ("server-address-long", ask(server(chat(None), "2001:db8:1111:2222:3333:4444:5555:6666", None, Some(443), false))),
        ("device", ask(server(chat(None), "192.168.1.20", None, Some(631), true))),
        ("device-by-name", ask(server(chat(Some(Other::Starter("Notepad".into()))), "tracker.example", Some("192.168.1.1"), Some(80), true))),
        ("device-long", ask(server(at_most(), LONG_NAME, Some("fe80:1111:2222:3333:4444:5555:6666:7777"), None, true))),
        ("devices", ask(server(chat(None), "255.255.255.255", None, Some(1900), true))),
        ("entrance", ask(Question::Entrance { by: chat(None), port: 5000, protocol: Protocol::Tcp })),
        ("entrance-long", ask(Question::Entrance { by: at_most(), port: 53, protocol: Protocol::Udp })),
        ("network", ask(Question::Network { network: "192.168.178.0/24".into() })),
        ("screen-size", ask(Question::ScreenSize { size: Size::new(1920, 1080), until_ms: 20_000 })),
        ("new-password", ask(Question::NewPassword { whose: Whose::User("Anna".into()), old: true })),
        ("new-password-first", ask(Question::NewPassword { whose: Whose::User("Bruno".into()), old: false })),
        ("new-password-disk", ask(Question::NewPassword { whose: Whose::Disk, old: false })),
        ("disk", ask(Question::Disk { label: "DuffOS".into(), bluetooth_waits: false })),
        ("disk-bluetooth", ask(Question::Disk { label: "DuffOS".into(), bluetooth_waits: true })),
        ("recovery-key", ask(Question::RecoveryKey)),
        ("damaged", ask(Question::users_damaged())),
    ];
    for (name, panel) in &mut panels {
        match *name {
            "sign-in" | "elevate-all" => {
                panel.set_caps_lock(true);
                panel.wrong(13_000);
            }
            "sign-in-all" => {
                panel.set_caps_lock(true);
                panel.wrong(65_000);
            }
            "new-password" => {
                panel.set_caps_lock(true);
                type_in(panel, "secret");
            }
            "locked" => {
                panel.say_unsaved("Command Prompt");
            }
            "elevate-own" => {
                type_in(panel, "secret");
                panel.busy(true);
            }
            "server-no-port" | "device-long" => {
                let tick = panel.layout().iter().find(|item| item.part == Some(Part::Tick)).unwrap().area;
                for (at, press) in [(tick.x + 4, Press::Down { clicks: 1 }), (tick.x + 4, Press::Up), (0, Press::Move)] {
                    panel.mouse((at, tick.y + 4), press, 5000);
                }
            }
            "recovery-key" => type_in(panel, "7h2kq-m4x9t bcdef 01234 5"),
            "disk" => {
                panel.wrong(6000);
            }
            _ => {}
        }
    }
    panels
}

/// Looks for what a user would see at once: something beside the panel or on
/// something else, and words that are cut off.
fn check(name: &str, panel: &Panel, screen: Rect) {
    let area = panel.area();
    assert_eq!(area.intersect(&screen), area, "{name}: the panel is not on the screen");
    for (index, item) in panel.layout().iter().enumerate() {
        let of_strip = item.area.y >= area.bottom();
        let room = if of_strip { screen } else { area.inset(8) };
        assert_eq!(item.area.intersect(&room), item.area, "{name}: {item:?} is not in {room:?}");
        for other in &panel.layout()[..index] {
            assert!(item.area.intersect(&other.area).is_empty(), "{name}: {item:?} lies on {other:?}");
        }
        let words = match &item.what {
            What::Text { text, .. } => text.clone(),
            _ => continue,
        };
        assert!(text_width(&words) <= item.area.w, "{name}: \"{words}\" does not fit");
    }
    let has = |part| panel.layout().iter().any(|item| item.part == Some(part));
    assert!(has(Part::Field(0)) == has(Part::Layout), "{name}: a password needs to know its layout");
}

/// Draws a panel over something that is not one colour.
fn draw(panel: &Panel, screen: Rect) -> Vec<u32> {
    let mut pixels = vec![0; (screen.w * screen.h) as usize];
    let mut canvas = Canvas::from_slice(&mut pixels, screen.w as usize, screen.h as usize, screen.w as usize);
    let mut painter = Painter::new(&mut canvas);
    painter.fill(screen, theme::DESKTOP);
    painter.fill(Rect::new(40, 30, screen.w / 2, screen.h / 2), theme::SURFACE);
    for line in 0..8 {
        painter.text(60, 50 + 24 * line, "what was on the screen before the question came", theme::TEXT);
    }
    panel.paint(&mut painter, theme::DESKTOP);
    pixels
}

/// The languages: English, and what is in the repository of the texts of the
/// desktop.
fn languages() -> Vec<(String, Option<&'static Catalogue>, &'static Locale)> {
    let mut found = vec![("en".to_string(), None, &ENGLISH)];
    let mut folders: Vec<PathBuf> = fs::read_dir(LANGUAGES).unwrap().map(|entry| entry.unwrap().path()).collect();
    folders.sort();
    for folder in folders.iter().filter(|folder| folder.is_dir()) {
        let read = |name: &str| fs::read_to_string(folder.join(name)).unwrap_or_default();
        let texts = [read("common.txt"), read("system.txt")].iter().flat_map(|text| duffos_lang::parse(text).0).collect();
        let texts: &'static Catalogue = Box::leak(Box::new(Catalogue::new(texts)));
        let locale: &'static Locale = Box::leak(Box::new(Locale::parse(&read("language.txt")).0));
        found.push((folder.file_name().unwrap().to_string_lossy().into_owned(), Some(texts), locale));
    }
    found
}

/// Writes a picture where whoever wants to look at it finds it.
fn write(file: &Path, pixels: &[u32], width: i32) {
    let mut bytes = format!("P6 {width} {} 255\n", pixels.len() as i32 / width).into_bytes();
    bytes.extend(pixels.iter().flat_map(|pixel| [(pixel >> 16) as u8, (pixel >> 8) as u8, *pixel as u8]));
    fs::write(file, bytes).unwrap();
}

/// A panel that is there when the language changes looks as if it had come with the
/// new one.
fn change_language(tag: &str, use_it: &dyn Fn()) {
    let screen = Rect::new(0, 0, 640, 480);
    let questions = || {
        [
            Question::Unlock { user: users(1).remove(0) },
            Question::NewPassword { whose: Whose::User("Anna".into()), old: true },
            Question::Disk { label: "DuffOS".into(), bluetooth_waits: true },
            Question::RecoveryKey,
        ]
    };
    duffos_lang::set(None, &ENGLISH);
    let mut before = questions().map(|question| Panel::new(question, screen, 0));
    use_it();
    let with_it = questions().map(|question| Panel::new(question, screen, 0));
    for (changed, new) in before.iter_mut().zip(&with_it) {
        changed.fit(screen);
        assert!(draw(changed, screen) == draw(new, screen), "{tag}: {} has something of the language before", new.state());
    }
}

/// With `DUFFOS_PICTURES` set to a folder, every picture is written there.
#[test]
fn every_question_is_drawn_whole() {
    let pictures = std::env::var_os("DUFFOS_PICTURES").map(PathBuf::from);
    for (tag, texts, locale) in languages() {
        change_language(&tag, &|| duffos_lang::set(texts, locale));
        for (width, height) in SCREENS {
            let screen = Rect::new(0, 0, width, height);
            for (name, mut panel) in panels(screen) {
                let full = format!("{tag}-{width}-{name}");
                check(&full, &panel, screen);
                for look in [Theme::Light, Theme::Dark] {
                    theme::use_palette(look, Accent::Blue);
                    let pixels = draw(&panel, screen);
                    // The corners of the panel are on the ground of the panel.
                    let area = panel.area();
                    let inside = pixels[((area.y + 9) * width + area.x + 9) as usize];
                    assert_eq!(inside, theme::SURFACE.to_native(), "{full}");
                    if let Some(folder) = &pictures {
                        write(&folder.join(format!("{full}-{look:?}.ppm")), &pixels, width);
                    }
                }
                theme::use_palette(Theme::Light, Accent::Blue);
                // The pointer is on each part once. That changes how the part
                // looks, and nothing else.
                let before = panel.layout().to_vec();
                let without = draw(&panel, screen);
                for item in before.iter().filter(|item| item.part.is_some()) {
                    panel.mouse((item.area.x + 3, item.area.y + 3), Press::Move, 5000);
                    assert_eq!(panel.layout(), before, "{full}");
                    let with = draw(&panel, screen);
                    let changed = (0..with.len()).filter(|&place| with[place] != without[place]);
                    let around = item.area.inset(-3);
                    for place in changed {
                        let at = (place as i32 % width, place as i32 / width);
                        assert!(around.contains(at.0, at.1), "{full}: {item:?} changes {at:?}");
                    }
                }
            }
        }
    }
}
