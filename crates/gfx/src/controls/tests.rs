extern crate std;

use alloc::string::String;
use alloc::vec::Vec;
use std::sync::Mutex;

use duffos_kcore::keyboard::{Key, KeyEvent, Modifiers};

use super::secret::Secret;
use super::*;
use crate::canvas::Canvas;
use crate::font::{CELL_H, CELL_W};
use crate::menu::MenuItem;

const PLAIN: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
const SHIFT: Modifiers = Modifiers { shift: true, ..PLAIN };
const CTRL: Modifiers = Modifiers { ctrl: true, ..PLAIN };

fn key(key: Key, modifiers: Modifiers) -> KeyEvent {
    let character = match key {
        Key::Character(ch) => Some(ch),
        _ => None,
    };
    KeyEvent { key, pressed: true, modifiers, character }
}

/// Types a text, character by character.
fn type_text(field: &mut TextField, text: &str) {
    for ch in text.chars() {
        assert_eq!(field.key(&key(Key::Character(ch), PLAIN)), Edited::Text);
    }
}

/// The clipboard of the tests. There is one for all of them, as there is in
/// a program, so a test that needs it holds `TURN` meanwhile.
static HELD: Mutex<Option<String>> = Mutex::new(None);
static TURN: Mutex<()> = Mutex::new(());
/// The clipboard takes no more than this many bytes.
const HOLDS: usize = 40;

fn with_clipboard(holding: Option<&str>, test: impl FnOnce()) {
    use_clipboard(Clipboard {
        text: || HELD.lock().unwrap().clone(),
        set_text: |text| {
            let fits = text.len() <= HOLDS;
            if fits {
                *HELD.lock().unwrap() = Some(String::from(text));
            }
            fits
        },
        has_text: || HELD.lock().unwrap().as_ref().is_some_and(|text| !text.is_empty()),
    });
    let _turn = TURN.lock().unwrap_or_else(|broken| broken.into_inner());
    *HELD.lock().unwrap() = holding.map(String::from);
    test();
}

/// Draws on a sheet of 200 by 100 pixels that is one colour, and gives back
/// its pixels.
fn drawn(paint: impl FnOnce(&mut Painter<'_, '_>)) -> Vec<u32> {
    let mut pixels = alloc::vec![theme::CHROME.to_native(); 200 * 100];
    paint(&mut Painter::new(&mut Canvas::from_slice(&mut pixels, 200, 100, 200)));
    pixels
}

fn at(pixels: &[u32], x: i32, y: i32) -> u32 {
    pixels[y as usize * 200 + x as usize]
}

#[test]
fn a_button_shows_what_is_done_with_it() {
    let rect = Rect::new(20, 20, 100, theme::CONTROL_HEIGHT);
    let touches = [
        Touch::default(),
        Touch::new(true, false),
        Touch::new(true, true),
        Touch::default().disabled(true),
        Touch::default().focused(true),
    ];
    for look in [Look::Plain, Look::Primary, Look::Quiet] {
        let faces = touches.map(|touch| drawn(|painter| button(painter, rect, "Set", look, touch)));
        for (index, face) in faces.iter().enumerate() {
            assert!(!faces[..index].contains(face), "{look:?} {:?}", touches[index]);
        }
        // A button that cannot be used does not follow the pointer.
        let over = Touch::new(true, true).disabled(true);
        assert_eq!(drawn(|painter| button(painter, rect, "Set", look, over)), faces[3]);
    }
    // A press that has left the button is none.
    assert_eq!(Touch::new(false, true), Touch::default());
}

#[test]
fn the_buttons_of_a_panel_end_at_its_right_edge() {
    let rects = button_rects(&["Save", "Do not save", "Cancel"], 300, 50);
    assert_eq!(rects.len(), 3);
    assert_eq!(rects[2].right(), 300);
    for pair in rects.windows(2) {
        assert_eq!(pair[0].right() + 8, pair[1].x);
    }
    assert_eq!(rects[1].w, button_width("Do not save"));
    // A short word does not make a small button.
    assert_eq!(button_width("OK"), 84);
}

#[test]
fn a_panel_darkens_what_is_behind_it() {
    let panel = Rect::new(60, 30, 80, 40);
    let pixels = drawn(|painter| panel_over(painter, Rect::new(0, 0, 200, 100), panel));
    let luma = |pixel: u32| (pixel & 0xFF) + (pixel >> 8 & 0xFF) + (pixel >> 16 & 0xFF);
    assert!(luma(at(&pixels, 2, 2)) < luma(theme::CHROME.to_native()));
    assert_eq!(at(&pixels, 100, 50), theme::SURFACE.to_native());
    assert_eq!(at(&pixels, 100, 30), theme::BORDER.to_native());
}

#[test]
fn a_scroll_bar_follows_its_handle() {
    let mut bar = Scrollbar::new(true);
    bar.set(Rect::new(0, 0, 12, 100), 10, 10, 0);
    assert!(!bar.needed() && !bar.contains(5, 5));
    bar.set(Rect::new(0, 0, 12, 100), 40, 10, 0);
    assert!(bar.needed() && bar.contains(5, 5));
    // Below the handle: a page down. On it: it is held, and nothing moves.
    assert_eq!(bar.press(5, 90), Some(10));
    assert!(!bar.dragging());
    assert_eq!(bar.press(5, 10), None);
    assert!(bar.dragging());
    assert_eq!(bar.drag(5, 10), None);
    assert_eq!(bar.drag(5, 1000), Some(30));
    bar.release();
    assert_eq!(bar.drag(5, 50), None);
    // Past the end there is nothing to see.
    bar.set(Rect::new(0, 0, 12, 100), 40, 10, 99);
    assert_eq!(bar.press(5, 2), Some(20));
}

#[test]
fn text_is_broken_at_blanks() {
    assert_eq!(wrap("one two  three", 9), ["one two", "three"]);
    assert_eq!(wrap("one\n\ntwo", 20), ["one", "", "two"]);
    assert_eq!(wrap("abcdefghijkl mn", 8), ["abcdefgh", "ijkl mn"]);
}

#[test]
fn a_letter_and_its_accent_are_never_parted() {
    // As a Mac writes "perché così".
    let mac = "perche\u{301} cosi\u{300}";
    assert_eq!(wrap(mac, 11), ["perché così"]);
    assert_eq!(wrap(mac, 10), ["perché", "così"]);
    assert_eq!(wrap("aaaaaaae\u{301}e\u{301}", 8), ["aaaaaaaé", "é"]);
    assert_eq!(shortened(mac, 11), "perché così");
    assert_eq!(shortened(mac, 9), "pe...così");
    // From any cell on, with a tab in between.
    let line: Vec<char> = "e\u{301}\ta\u{300}bc".chars().collect();
    assert_eq!(cells_of(&line, 0, 20), "é   àbc");
    assert_eq!(cells_of(&line, 3, 2), " à");

    // In a field the pointer and the keys go over them as one, and the text stays as it is.
    let mut field = TextField::new("Name");
    field.place(Rect::new(0, 0, 200, theme::CONTROL_HEIGHT));
    field.set_text(mac);
    let x = |cell: i32| 8 + cell * CELL_W as i32;
    field.press(x(5), 1, false);
    field.drag(x(6));
    assert_eq!(&field.text()[field.selected()], "e\u{301}");
    field.release();
    field.key(&key(Key::Right, PLAIN));
    field.key(&key(Key::Backspace, PLAIN));
    assert_eq!(field.text(), "perch cosi\u{300}");
}

#[test]
fn a_field_takes_what_is_typed() {
    let mut field = TextField::new("Name");
    field.place(Rect::new(0, 0, 8 * 2 + 5 * CELL_W as i32, theme::CONTROL_HEIGHT));
    assert!(field.is_empty() && field.secret().is_none());
    type_text(&mut field, "one two");
    assert_eq!(field.text(), "one two");
    assert_eq!(field.key(&key(Key::Backspace, CTRL)), Edited::Text);
    assert_eq!(field.text(), "one ");
    assert_eq!(field.key(&key(Key::Character('z'), CTRL)), Edited::Text);
    assert_eq!(field.text(), "one two");
    // Enter and Tab are for whoever shows the field.
    assert_eq!(field.key(&key(Key::Enter, PLAIN)), Edited::No);
    assert_eq!(field.key(&key(Key::Tab, PLAIN)), Edited::No);
    // The field shows the end of the text, and two clicks take the word
    // under the pointer there.
    field.key(&key(Key::End, PLAIN));
    field.press(20, 2, false);
    field.release();
    type_text(&mut field, "3");
    assert_eq!(field.text(), "one 3");
    // What it says while it is empty changes with the language, and nothing
    // else does: the caret stays where it is, and so does what can be undone.
    field.key(&key(Key::Home, PLAIN));
    field.set_hint("Nome");
    type_text(&mut field, "x");
    assert_eq!(field.text(), "xone 3");
    field.key(&key(Key::Character('z'), CTRL));
    assert_eq!(field.text(), "one 3");
}

#[test]
fn a_field_copies_and_pastes() {
    with_clipboard(Some("two\nthree"), || {
        let mut field = TextField::new("");
        type_text(&mut field, "one ");
        assert_eq!(field.key(&key(Key::Character('v'), CTRL)), Edited::Text);
        assert_eq!(field.text(), "one two three");
        field.select_first(3);
        assert_eq!(field.menu(MENU_CUT), Edited::Text);
        assert_eq!(field.text(), " two three");
        assert_eq!(HELD.lock().unwrap().as_deref(), Some("one"));
        // What the clipboard does not take stays where it is.
        field.set_text(&"x".repeat(HOLDS + 1));
        field.select_all();
        assert!(matches!(field.menu(MENU_CUT), Edited::Refused(_)));
        assert_eq!(field.text().len(), HOLDS + 1);
    });
}

fn masked(text: &str) -> TextField {
    let mut field = TextField::new("Password").masked(true);
    field.place(Rect::new(0, 0, 160, theme::CONTROL_HEIGHT));
    type_text(&mut field, text);
    field
}

#[test]
fn a_masked_field_can_be_edited() {
    let mut field = masked("pässword");
    assert_eq!(field.secret(), Some("pässword"));
    for (pressed, modifiers, edited, left) in [
        (Key::Backspace, PLAIN, Edited::Text, "pässwor"),
        (Key::Home, PLAIN, Edited::Caret, "pässwor"),
        (Key::Backspace, PLAIN, Edited::No, "pässwor"),
        (Key::Right, PLAIN, Edited::Caret, "pässwor"),
        (Key::Delete, PLAIN, Edited::Text, "psswor"),
        (Key::Character('é'), PLAIN, Edited::Text, "pésswor"),
        (Key::Right, SHIFT, Edited::Caret, "pésswor"),
        (Key::Right, SHIFT, Edited::Caret, "pésswor"),
        (Key::Character('-'), PLAIN, Edited::Text, "pé-wor"),
        (Key::Character('z'), CTRL, Edited::No, "pé-wor"),
        (Key::Delete, CTRL, Edited::Text, "pé-"),
        (Key::Delete, PLAIN, Edited::No, "pé-"),
        (Key::Left, PLAIN, Edited::Caret, "pé-"),
        (Key::Backspace, CTRL, Edited::Text, "-"),
        (Key::Character('a'), CTRL, Edited::Caret, "-"),
        (Key::Enter, PLAIN, Edited::No, "-"),
        (Key::Character('x'), PLAIN, Edited::Text, "x"),
    ] {
        assert_eq!(field.key(&key(pressed, modifiers)), edited, "{pressed:?}");
        assert_eq!(field.secret(), Some(left), "{pressed:?}");
    }
    // The mouse takes a part of it, and two clicks take all of it: where a
    // word ends is not told.
    let mut field = masked("one two");
    field.press(8 + 3 * CELL_W as i32, 1, false);
    field.drag(8);
    type_text(&mut field, "1");
    assert_eq!(field.secret(), Some("1 two"));
    field.press(8, 2, false);
    type_text(&mut field, "2");
    assert_eq!(field.secret(), Some("2"));
    field.set_text("");
    assert!(field.is_empty());
}

#[test]
fn nothing_gets_out_of_a_masked_field() {
    with_clipboard(Some("before"), || {
        let mut field = masked("secret");
        field.select_all();
        for (pressed, modifiers) in [
            (Key::Character('c'), CTRL),
            (Key::Character('x'), CTRL),
            (Key::Insert, CTRL),
            (Key::Delete, SHIFT),
        ] {
            assert_eq!(field.key(&key(pressed, modifiers)), Edited::No, "{pressed:?}");
        }
        for id in [MENU_CUT, MENU_COPY, MENU_UNDO, MENU_REDO] {
            assert_eq!(field.menu(id), Edited::No);
        }
        assert_eq!(field.secret(), Some("secret"));
        assert_eq!(HELD.lock().unwrap().as_deref(), Some("before"));
        assert_eq!(field.text(), "");
        // The menu says so: only pasting and selecting are offered.
        let offered: Vec<u16> = field.menu_items().iter().filter(|item| item.selectable()).map(|item: &MenuItem| item.id).collect();
        assert_eq!(offered, [MENU_PASTE, MENU_SELECT_ALL]);

        // A password can come from the clipboard, without the line break
        // that was copied with it.
        *HELD.lock().unwrap() = Some(String::from("from elsewhere\r\n"));
        assert_eq!(field.menu(MENU_PASTE), Edited::Text);
        assert_eq!(field.secret(), Some("from elsewhere"));
    });
}

#[test]
fn a_masked_field_takes_so_much_and_no_more() {
    let mut field = masked("");
    field.set_text(&"é".repeat(MAX_SECRET_BYTES / 2));
    assert_eq!(field.secret().map(str::len), Some(MAX_SECRET_BYTES));
    assert!(matches!(field.key(&key(Key::Character('x'), PLAIN)), Edited::Refused(_)));
    assert_eq!(field.secret().map(str::len), Some(MAX_SECRET_BYTES));
    // In place of a character there is room for one that is as long.
    field.key(&key(Key::Left, SHIFT));
    assert_eq!(field.key(&key(Key::Character('ü'), PLAIN)), Edited::Text);
    assert!(field.secret().is_some_and(|text| text.ends_with("éü")));
    field.key(&key(Key::Backspace, PLAIN));
    type_text(&mut field, "xy");
    assert!(matches!(field.key(&key(Key::Character('z'), PLAIN)), Edited::Refused(_)));
}

#[test]
fn what_is_taken_out_of_a_secret_is_wiped() {
    let mut secret = Secret::new();
    assert!(secret.insert("abcdef"));
    secret.move_to(2, false);
    secret.move_to(5, true);
    assert_eq!(secret.key(&key(Key::Backspace, PLAIN)), Edited::Text);
    assert_eq!(secret.kept()[..8], *b"abf\0\0\0\0\0");
    assert!(secret.insert("XY"));
    assert_eq!(secret.kept()[..8], *b"abXYf\0\0\0");
    secret.clear();
    assert!(secret.kept().iter().all(|&byte| byte == 0));
}

#[test]
fn a_masked_field_shows_a_dot_for_each_character() {
    let place = Rect::new(10, 10, 100, theme::CONTROL_HEIGHT);
    let shown = |text: &str| {
        let mut field = TextField::new("").masked(true);
        field.place(place);
        field.set_text(text);
        drawn(|painter| field.paint(painter))
    };
    // Other characters, the same picture.
    assert_eq!(shown("iiii"), shown("W€é—"));
    let pixels = shown("four");
    let ink = theme::TEXT.to_native();
    let middle = place.y + theme::CONTROL_HEIGHT / 2;
    let cells = (0..10).filter(|cell| at(&pixels, place.x + 8 + cell * CELL_W as i32 + 3, middle) == ink);
    assert_eq!(cells.count(), 4);
    // The dots stay inside the line of text, and long ones inside the field.
    let top = place.y + (theme::CONTROL_HEIGHT - CELL_H as i32) / 2;
    let long = shown(&"x".repeat(100));
    for (index, &pixel) in long.iter().enumerate() {
        let (x, y) = (index as i32 % 200, index as i32 / 200);
        if pixel == ink {
            assert!(x >= place.x + 8 && x < place.right() - 8 && y >= top && y < top + CELL_H as i32, "{x} {y}");
        }
    }
}

#[test]
fn a_masked_field_can_show_what_it_holds() {
    let place = Rect::new(10, 10, 100, theme::CONTROL_HEIGHT);
    for text in ["HPTMP-X9ZA6", "HPTMP-X9ZA6-J1VSY-MQJ0C"] {
        let mut secret = TextField::new("").masked(true).readable();
        let mut open = TextField::new("");
        for field in [&mut secret, &mut open] {
            field.place(place);
            field.set_text(text);
        }
        // It looks like any other field, and is still one that nothing gets out of.
        assert_eq!(drawn(|painter| secret.paint(painter)), drawn(|painter| open.paint(painter)));
        assert_eq!((secret.text().as_str(), secret.secret()), ("", Some(text)));
    }
}

#[test]
fn keys_on_the_screen_write_into_a_field() {
    let mut field = TextField::new("");
    field.place(Rect::new(0, 0, 200, 28));
    type_text(&mut field, "2\u{d7}pi");
    assert_eq!(field.selected(), 5..5);
    // In front of the name, which begins behind a character of two bytes.
    field.replace(3..3, "3\u{d7}");
    assert_eq!((field.text().as_str(), field.selected()), ("2\u{d7}3\u{d7}pi", 6..6));
    field.replace(1..6, "");
    assert_eq!((field.text().as_str(), field.selected()), ("2pi", 1..1));
    // Only the caret.
    field.replace(3..3, "");
    assert_eq!((field.text().as_str(), field.selected()), ("2pi", 3..3));
    // What was done can be undone.
    field.key(&key(Key::Character('z'), CTRL));
    assert_eq!(field.text(), "2\u{d7}3\u{d7}pi");
    field.key(&key(Key::Home, PLAIN));
    field.key(&key(Key::Right, SHIFT));
    field.key(&key(Key::Right, SHIFT));
    assert_eq!(field.selected(), 0..3);

    let mut secret = TextField::new("").masked(true);
    type_text(&mut secret, "abc");
    secret.replace(0..1, "x");
    assert_eq!((secret.secret(), secret.selected()), (Some("abc"), 0..0));
}

#[test]
fn a_slider_goes_with_the_pointer_that_holds_it() {
    let mut slider = Slider::new();
    assert!(!slider.contains(5, 5));
    // The knob is 16 wide, so its middle goes from 18 to 118.
    slider.set(Rect::new(10, 40, 116, Slider::HEIGHT), 60, 100);
    assert!(slider.contains(10, 40) && !slider.contains(9, 40));
    // On the knob, a little beside its middle: it is held there and stays.
    assert_eq!((slider.press(81), slider.value(), slider.is_held()), (None, 60, true));
    assert_eq!((slider.drag(81), slider.drag(82), slider.drag(71)), (None, Some(61), Some(50)));
    // What is set meanwhile does not take it out of the hand.
    slider.set(Rect::new(10, 40, 116, Slider::HEIGHT), 10, 100);
    assert_eq!((slider.value(), slider.drag(-5000), slider.drag(5000)), (50, Some(0), Some(100)));
    assert!(slider.release() && !slider.release());
    assert_eq!((slider.drag(30), slider.value()), (None, 100));
    slider.set(Rect::new(10, 40, 116, Slider::HEIGHT), 10, 100);
    // Beside the knob: it comes to the pointer.
    assert_eq!((slider.press(98), slider.drag(99)), (Some(80), Some(81)));
}

#[test]
fn a_slider_for_much_or_for_nothing() {
    let mut slider = Slider::new();
    let rect = Rect::new(0, 0, 516, Slider::HEIGHT);
    for max in [1, 3, 500, 10_000_000_000, u64::MAX] {
        slider.set(rect, 0, max);
        assert_eq!((slider.press(508), slider.value()), (Some(max), max));
        slider.release();
        assert_eq!((slider.press(8), slider.value()), (Some(0), 0));
        slider.release();
    }
    // A value there cannot be, a slider without room, and one that stands for nothing.
    slider.set(rect, 7, 5);
    assert_eq!(slider.value(), 5);
    slider.set(Rect::default(), 7, 50);
    assert_eq!((slider.contains(0, 0), slider.press(1000)), (false, Some(50)));
    slider.release();
    slider.set(rect, 7, 0);
    assert_eq!((slider.contains(8, 8), slider.press(300), slider.value()), (false, None, 0));
}

#[test]
fn the_keys_of_a_slider_go_in_steps() {
    assert_eq!([1, 2, 30].map(|steps| stepped(63, 100, 5, steps)), [65, 70, 100]);
    assert_eq!([-1, -2, -30].map(|steps| stepped(63, 100, 5, steps)), [60, 55, 0]);
    assert_eq!([-1, 0, 1].map(|steps| stepped(65, 100, 5, steps)), [60, 65, 70]);
    assert_eq!((stepped(98, 98, 5, 1), stepped(1, 9, 0, 1), stepped(u64::MAX, u64::MAX, 5, i64::MAX)), (98, 2, u64::MAX));
    let mut slider = Slider::new();
    slider.set(Rect::new(0, 0, 100, Slider::HEIGHT), 63, 100);
    let keys = [Key::Right, Key::Up, Key::Left, Key::Down, Key::PageUp, Key::PageDown, Key::Home, Key::End, Key::Enter];
    let values = keys.map(|pressed| slider.key(&key(pressed, PLAIN), 5));
    assert_eq!(values, [Some(65), Some(70), Some(65), Some(60), Some(80), Some(60), Some(0), Some(100), None]);
    assert_eq!(slider.value(), 100, "it stands where the last key has brought it");
}

#[test]
fn a_slider_shows_how_far_it_is() {
    let rect = Rect::new(20, 20, 116, Slider::HEIGHT);
    let shown = |value, touch| {
        let mut slider = Slider::new();
        slider.set(rect, value, 100);
        drawn(|painter| slider.paint(painter, touch))
    };
    let half = shown(50, Touch::default());
    // The line up to the knob, the knob, and the line behind it.
    assert_eq!(at(&half, 40, 31), theme::ACCENT.to_native());
    assert_eq!(at(&half, 78, 31), theme::KNOB.to_native());
    assert_eq!(at(&half, 120, 31), theme::BORDER.to_native());
    let touches = [Touch::default(), Touch::new(true, false), Touch::default().focused(true), Touch::default().disabled(true)];
    let faces = touches.map(|touch| shown(50, touch));
    for (index, face) in faces.iter().enumerate() {
        assert!(!faces[..index].contains(face), "{:?}", touches[index]);
    }
}
