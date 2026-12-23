//! The names of devices.

use alloc::string::String;

/// The longest name that is kept, in characters. The specification allows 248
/// bytes, and nobody has room for them. In UTF-8 it fits into one line of
/// [`crate::Bond::to_lines`].
const MAX_CHARACTERS: usize = 60;

/// A name as it can be shown, made from the bytes a device has sent. Whoever is
/// near can choose the name of his device: it is not to break a line of the log,
/// to turn round the text beside it, or to look empty. `None` if nothing is left
/// of it.
pub(crate) fn clean(bytes: &[u8]) -> Option<String> {
    let end = bytes.iter().position(|&byte| byte == 0).unwrap_or(bytes.len());
    let text = String::from_utf8_lossy(&bytes[..end]);
    let mut name = String::new();
    let characters = text.chars().filter(|&character| !is_unseen(character));
    for character in characters.take(MAX_CHARACTERS) {
        // One blank between two words, whatever kind and however many there are.
        if !character.is_whitespace() {
            name.push(character);
        } else if !name.is_empty() && !name.ends_with(' ') {
            name.push(' ');
        }
    }
    name.truncate(name.trim_end().len());
    (!name.is_empty()).then_some(name)
}

/// Characters that are not seen and change how others are shown: control
/// characters other than blanks, marks for the direction of writing, joiners and
/// blanks without a width. And the one that stands for bytes that are no text.
fn is_unseen(character: char) -> bool {
    (character.is_control() && !character.is_whitespace())
        || matches!(
            character,
            '\u{AD}' | '\u{61C}' | '\u{115F}' | '\u{1160}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}' | '\u{3164}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}' | '\u{FFA0}' | '\u{FFF0}'..='\u{FFFD}'
            | '\u{E0000}'..='\u{E0FFF}'
        )
}
