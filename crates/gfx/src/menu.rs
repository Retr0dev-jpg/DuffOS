//! The items of a menu.
//!
//! A program only says which items it wants and where; the desktop shows
//! the menu, follows the pointer and the keyboard, and tells the program
//! what was chosen. That keeps every menu of the system looking and behaving
//! the same, and lets a menu reach beyond the window it belongs to.
//!
//! The items cross the border between a program and the kernel as bytes:
//! [`encode`] and [`decode`].

use alloc::string::String;
use alloc::vec::Vec;

use crate::icons::Icon;

/// Items a menu has at most.
pub const MAX_ITEMS: usize = 64;
/// Bytes the label of an item, or the keys named beside it, have at most.
pub const MAX_TEXT_BYTES: usize = 120;
/// Bytes the items of one menu take at most when they cross the border.
pub const MAX_ENCODED_BYTES: usize = MAX_ITEMS * (6 + 2 * MAX_TEXT_BYTES);

/// One line of a menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuItem {
    /// What the program is told when the item is chosen.
    pub id: u16,
    pub label: String,
    /// The keys that do the same, shown at the right.
    pub shortcut: String,
    pub enabled: bool,
    /// Not an item at all, but the line between two groups of items.
    pub separator: bool,
    pub icon: Option<Icon>,
}

impl MenuItem {
    pub fn new(id: u16, label: &str) -> Self {
        Self {
            id,
            label: String::from(label),
            shortcut: String::new(),
            enabled: true,
            separator: false,
            icon: None,
        }
    }

    /// The line between two groups of items.
    pub fn separator() -> Self {
        Self {
            separator: true,
            enabled: false,
            ..Self::new(0, "")
        }
    }

    pub fn shortcut(mut self, shortcut: &str) -> Self {
        self.shortcut = String::from(shortcut);
        self
    }

    /// An item that cannot be chosen right now is shown faintly.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Whether the user can choose the item.
    pub fn selectable(&self) -> bool {
        self.enabled && !self.separator
    }
}

const FLAG_ENABLED: u8 = 1;
const FLAG_SEPARATOR: u8 = 1 << 1;
const FLAG_ICON: u8 = 1 << 2;

/// The longest beginning of `text` that has `max` bytes at most.
fn cut(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Writes the items of a menu as bytes. For each item: its number (two
/// bytes, the low one first), what it is (one byte of flags), its icon (one
/// byte), the length of its label and the label, the length of its shortcut
/// and the shortcut. More than [`MAX_ITEMS`] items and texts of more than
/// [`MAX_TEXT_BYTES`] bytes are cut. A picture that a program drew itself
/// means nothing on the other side and stays behind: its item crosses
/// without an icon.
pub fn encode(items: &[MenuItem]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for item in items.iter().take(MAX_ITEMS) {
        let (label, shortcut) = (cut(&item.label, MAX_TEXT_BYTES), cut(&item.shortcut, MAX_TEXT_BYTES));
        let icon = item.icon.filter(|icon| !matches!(icon, Icon::Drawn(_)));
        bytes.extend_from_slice(&item.id.to_le_bytes());
        bytes.push(
            (if item.enabled { FLAG_ENABLED } else { 0 })
                | (if item.separator { FLAG_SEPARATOR } else { 0 })
                | (if icon.is_some() { FLAG_ICON } else { 0 }),
        );
        bytes.push(icon.map_or(0, Icon::number));
        bytes.push(label.len() as u8);
        bytes.extend_from_slice(label.as_bytes());
        bytes.push(shortcut.len() as u8);
        bytes.extend_from_slice(shortcut.as_bytes());
    }
    bytes
}

/// Reads the items [`encode`] wrote. `None` if the bytes are not that: cut
/// short, more items than a menu has, a text that is none, an icon there is
/// none of.
pub fn decode(mut bytes: &[u8]) -> Option<Vec<MenuItem>> {
    fn take<'a>(bytes: &mut &'a [u8], count: usize) -> Option<&'a [u8]> {
        if bytes.len() < count {
            return None;
        }
        let (head, rest) = bytes.split_at(count);
        *bytes = rest;
        Some(head)
    }
    fn text(bytes: &mut &[u8]) -> Option<String> {
        let length = take(bytes, 1)?[0] as usize;
        if length > MAX_TEXT_BYTES {
            return None;
        }
        core::str::from_utf8(take(bytes, length)?).ok().map(String::from)
    }

    let mut items = Vec::new();
    while !bytes.is_empty() {
        if items.len() >= MAX_ITEMS {
            return None;
        }
        let head = take(&mut bytes, 4)?;
        let (id, flags, icon) = (u16::from_le_bytes([head[0], head[1]]), head[2], head[3]);
        if flags & !(FLAG_ENABLED | FLAG_SEPARATOR | FLAG_ICON) != 0 {
            return None;
        }
        let icon = if flags & FLAG_ICON != 0 { Some(Icon::from_number(icon)?) } else { None };
        let label = text(&mut bytes)?;
        let shortcut = text(&mut bytes)?;
        items.push(MenuItem {
            id,
            label,
            shortcut,
            enabled: flags & FLAG_ENABLED != 0,
            separator: flags & FLAG_SEPARATOR != 0,
            icon,
        });
    }
    Some(items)
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    fn menu() -> Vec<MenuItem> {
        vec![
            MenuItem::new(1, "New").shortcut("Ctrl+N").icon(Icon::Plus),
            MenuItem::new(2, "Open...").shortcut("Ctrl+O"),
            MenuItem::separator(),
            MenuItem::new(0xFF04, "Paste").enabled(false),
            MenuItem::new(7, "Gr\u{fc}\u{df}e \u{20ac}"),
            MenuItem::new(u16::MAX, ""),
        ]
    }

    #[test]
    fn items_come_back_from_their_bytes() {
        let items = menu();
        assert_eq!(decode(&encode(&items)), Some(items));
        assert_eq!(decode(&[]), Some(Vec::new()));
        assert_eq!(encode(&[]), Vec::<u8>::new());
    }

    #[test]
    fn every_icon_crosses_as_its_number() {
        for number in 0..=u8::MAX {
            if let Some(icon) = Icon::from_number(number) {
                assert_eq!(icon.number(), number);
                let items = vec![MenuItem::new(3, "x").icon(icon)];
                assert_eq!(decode(&encode(&items)), Some(items));
            }
        }
        assert!(Icon::from_number(0).is_some());
        assert!(Icon::from_number(u8::MAX).is_none());
    }

    #[test]
    fn bytes_that_are_cut_short_are_no_menu() {
        let bytes = encode(&menu());
        for length in 1..bytes.len() {
            // Where one item ends the bytes so far are a shorter menu;
            // anywhere else they are none.
            if let Some(items) = decode(&bytes[..length]) {
                assert_eq!(encode(&items), &bytes[..length]);
            }
        }
        assert_eq!(decode(&bytes[..3]), None);
        assert_eq!(decode(&bytes[..bytes.len() - 1]), None);
    }

    #[test]
    fn what_is_no_item_is_refused() {
        // Flags nobody knows.
        assert_eq!(decode(&[1, 0, 0x80, 0, 0, 0]), None);
        // An icon there is none of.
        assert_eq!(decode(&[1, 0, FLAG_ICON, u8::MAX, 0, 0]), None);
        // A picture a program drew itself does not cross; its item does.
        let drawn = vec![MenuItem::new(7, "Own").icon(Icon::Drawn(0))];
        assert_eq!(decode(&encode(&drawn)), Some(vec![MenuItem::new(7, "Own")]));
        // A label that is no text.
        assert_eq!(decode(&[1, 0, FLAG_ENABLED, 0, 2, 0xFF, 0xFE, 0]), None);
        // A label that is longer than a label is.
        let mut long = vec![1, 0, FLAG_ENABLED, 0, (MAX_TEXT_BYTES + 1) as u8];
        long.extend(core::iter::repeat_n(b'a', MAX_TEXT_BYTES + 1));
        long.push(0);
        assert_eq!(decode(&long), None);
        // More items than a menu has.
        let many: Vec<MenuItem> = (0..MAX_ITEMS as u16 + 1).map(|id| MenuItem::new(id, "x")).collect();
        let mut bytes = encode(&many);
        assert_eq!(decode(&bytes).map(|items| items.len()), Some(MAX_ITEMS));
        bytes.extend_from_slice(&[1, 0, FLAG_ENABLED, 0, 0, 0]);
        assert_eq!(decode(&bytes), None);
    }

    #[test]
    fn long_texts_are_cut_at_a_character() {
        let label = "\u{20ac}".repeat(100);
        let bytes = encode(&[MenuItem::new(1, &label)]);
        let items = decode(&bytes).unwrap();
        assert_eq!(items[0].label.len(), MAX_TEXT_BYTES);
        assert_eq!(items[0].label, "\u{20ac}".repeat(40));
        assert!(bytes.len() <= MAX_ENCODED_BYTES);
    }
}
