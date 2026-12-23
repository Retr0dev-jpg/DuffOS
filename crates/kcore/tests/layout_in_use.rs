//! The layout that all keyboards share. It is one for the whole program, so this
//! has a program of its own: a test beside it would type with the wrong one.

use duffos_kcore::keyboard::Keyboard;
use duffos_kcore::keyboard::layout::{self, by_id};

/// What the key at the right of L types.
fn typed(keyboard: &mut Keyboard) -> Option<char> {
    let event = keyboard.key_by_usage(0x33, true).next();
    keyboard.key_by_usage(0x33, false);
    event.and_then(|event| event.character)
}

#[test]
fn every_keyboard_follows_the_layout_in_use() {
    let mut keyboard = Keyboard::new();
    let mut german = Keyboard::with_layout(by_id("de").unwrap());
    assert_eq!(layout::in_use(), by_id("us").unwrap());
    assert_eq!(typed(&mut keyboard), Some(';'));
    layout::use_layout(by_id("it").unwrap());
    assert_eq!(layout::in_use().name, "Italian");
    assert_eq!(typed(&mut keyboard), Some('ò'));
    assert_eq!(typed(&mut Keyboard::new()), Some('ò'));
    // One with a layout of its own keeps it.
    assert_eq!(typed(&mut german), Some('ö'));
    layout::use_layout(by_id("us").unwrap());
    assert_eq!(typed(&mut keyboard), Some(';'));
}
