//! What the kernel and a program with a window tell each other, as the
//! programs of DuffOS 0.6.0 were built: the numbers of an event, of a key
//! and of an icon, and the bytes of a menu.
//!
//! The contract promises that a program goes on running on every later
//! system (the top of `duffos-abi` says how), and these numbers are part of
//! what is promised. A test that fails here says that programs which are out
//! there would take one thing for another: what is written here is never
//! changed. An event, a key or an icon that is new gets a number that nothing
//! had before, and a line of its own.

use duffos_gfx::icons::Icon;
use duffos_gfx::menu::{self, MenuItem};
use duffos_gfx::window::{Cursor, MouseButton, WindowEvent};
use duffos_kcore::keyboard::{Key, KeyEvent, Modifiers};

const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
const SHIFT: Modifiers = Modifiers { shift: true, ..NONE };
const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };
const ALT: Modifiers = Modifiers { alt: true, ..NONE };

/// A place left of the client area and below its top, and how it is written.
const X: i32 = -7;
const Y: i32 = 9;
const X_WRITTEN: u32 = 0xFFFF_FFF9;

#[test]
fn an_event_is_written_as_it_was() {
    let (x, y) = (X, Y);
    let key = |pressed, modifiers, character| {
        WindowEvent::Key(KeyEvent { key: Key::Character('a'), pressed, modifiers, character })
    };
    for (event, record) in [
        // The flags: pressed, Shift, Ctrl, Alt, and that a character follows.
        (key(true, SHIFT, Some('A')), [1, 0x0100_0061, 0, 0, 0b1_0011, 0x41]),
        (key(false, CTRL, None), [1, 0x0100_0061, 0, 0, 0b0_0100, 0]),
        (key(true, ALT, None), [1, 0x0100_0061, 0, 0, 0b0_1001, 0]),
        (
            WindowEvent::MouseDown { x, y, button: MouseButton::Left, clicks: 2, modifiers: CTRL },
            [2, 0, X_WRITTEN, 9, 0b0_0100, 2],
        ),
        (WindowEvent::MouseUp { x, y, button: MouseButton::Right }, [3, 1, X_WRITTEN, 9, 0, 0]),
        (WindowEvent::MouseUp { x, y, button: MouseButton::Middle }, [3, 2, X_WRITTEN, 9, 0, 0]),
        (WindowEvent::MouseMove { x, y }, [4, 0, X_WRITTEN, 9, 0, 0]),
        (WindowEvent::MouseLeave, [5, 0, 0, 0, 0, 0]),
        (WindowEvent::Wheel { x, y, delta: -1 }, [6, u32::MAX, X_WRITTEN, 9, 0, 0]),
        (WindowEvent::Resized, [7, 0, 0, 0, 0, 0]),
        (WindowEvent::Focus(true), [8, 1, 0, 0, 0, 0]),
        (WindowEvent::Focus(false), [8, 0, 0, 0, 0, 0]),
        (WindowEvent::Menu(Some(300)), [9, 1, 0, 0, 0, 300]),
        (WindowEvent::Menu(None), [9, 0, 0, 0, 0, 0]),
        (WindowEvent::CloseRequest, [10, 0, 0, 0, 0, 0]),
        (WindowEvent::Close, [11, 0, 0, 0, 0, 0]),
        (WindowEvent::DragOver { x, y, modifiers: SHIFT, own: true }, [12, 1, X_WRITTEN, 9, 0b0_0010, 0]),
        (WindowEvent::DragLeave, [13, 0, 0, 0, 0, 0]),
        (WindowEvent::Drop { x, y, modifiers: ALT, own: false }, [14, 0, X_WRITTEN, 9, 0b0_1000, 0]),
        (WindowEvent::DragEnd { taken: true }, [15, 1, 0, 0, 0, 0]),
        (WindowEvent::Again, [16, 0, 0, 0, 0, 0]),
    ] {
        assert_eq!(event.to_record(), record, "{event:?}");
        assert_eq!(WindowEvent::from_record(&record), Some(event));
    }
}

#[test]
fn a_key_has_the_number_it_had() {
    let mut keys = vec![
        (Key::Character('a'), 0x0100_0061),
        (Key::Character('\u{20ac}'), 0x0100_20AC),
        (Key::Function(1), 0x0200_0001),
        (Key::Function(12), 0x0200_000C),
    ];
    // The keys with a name count from zero.
    let named = [
        Key::Enter, Key::Backspace, Key::Tab, Key::Escape, Key::Insert, Key::Delete, Key::Home, Key::End, Key::PageUp,
        Key::PageDown, Key::Up, Key::Down, Key::Left, Key::Right, Key::Shift, Key::Ctrl, Key::Alt, Key::CapsLock,
        Key::NumLock, Key::ScrollLock, Key::PrintScreen, Key::Pause, Key::System,
    ];
    keys.extend(named.into_iter().zip(0x0300_0000..));
    for (key, number) in keys {
        let event = WindowEvent::Key(KeyEvent { key, pressed: true, modifiers: NONE, character: None });
        assert_eq!(event.to_record(), [1, number, 0, 0, 1, 0], "{key:?}");
    }
}

#[test]
fn an_icon_has_the_number_and_the_name_it_had() {
    let names = [
        "folder", "file", "text-file", "home", "documents", "pictures", "computer", "search", "close", "maximize",
        "restore", "minimize", "notepad", "terminal", "power", "restart", "back", "up", "plus", "chevron-right",
        "chevron-down", "chevron-up", "info", "warning", "logo", "monitor", "home-folder", "documents-folder", "gear",
        "activity", "taskbar", "check", "program", "package", "bin", "shortcut", "desktop", "bin-full", "grid", "sort",
        "clipboard", "link", "folder-outline", "settings", "network", "network-no-cable", "network-waiting",
        "network-none", "registry",
    ];
    for (number, name) in (0u8..).zip(names) {
        assert_eq!(Icon::from_number(number).and_then(Icon::name), Some(name), "icon {number}");
        assert_eq!(Icon::from_name(name).map(Icon::number), Some(number), "{name}");
    }
}

#[test]
fn a_menu_is_written_as_it_was() {
    let items = [
        MenuItem::new(0x0102, "Open").shortcut("Ctrl+O").icon(Icon::Folder),
        MenuItem::separator(),
        MenuItem::new(3, "New").submenu(vec![MenuItem::new(4, "File").enabled(false)]),
    ];
    let mut bytes = Vec::new();
    // Its number, its flags (it can be chosen, is a line between two others,
    // has an icon, has a menu of its own), its icon, its two texts.
    bytes.extend([0x02, 0x01, 0b0101, 0, 4]);
    bytes.extend(b"Open\x06Ctrl+O");
    bytes.extend([0, 0, 0b0010, 0, 0, 0]);
    bytes.extend([3, 0, 0b1001, 0, 3]);
    bytes.extend(b"New\0");
    // How many items the menu of the last one has, and those.
    bytes.push(1);
    bytes.extend([4, 0, 0b0000, 0, 4]);
    bytes.extend(b"File\0");
    assert_eq!(menu::encode(&items), bytes);
    assert_eq!(menu::decode(&bytes).as_deref(), Some(&items[..]));
}

#[test]
fn a_pointer_has_the_number_it_had() {
    assert_eq!((Cursor::Arrow.number(), Cursor::Text.number()), (0, 1));
}
