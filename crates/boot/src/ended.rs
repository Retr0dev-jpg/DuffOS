//! What the firmware was being asked for when a start ended.
//!
//! The services of the firmware are code that nobody here has seen. So before the kernel
//! asks for one of its variables it writes down on the disk what that is, and takes the note
//! away again when the firmware has come back. A start that finds the note knows that the
//! last one ended in between. That can have been the firmware, which has crashed or stands
//! still, and then every start in which somebody asks it for the same ends there. And it can
//! have been the power, which went in these two seconds by chance.
//!
//! Nobody can tell the one from the other by a single note. So the first time only this list
//! remembers it, and the firmware goes on being used. If it comes back from the same question
//! the next time, it was the power, and the question leaves the list ([`Ended::came_back`]).
//! If a start ends with it once more, the firmware is left alone.
//!
//! The list is a text, so that whoever looks at the disk can read it: a question in each
//! line, then an empty line and a word about what this is.

use alloc::string::String;
use alloc::vec::Vec;

/// The questions that a start has ended with, and that nobody has asked since.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ended(Vec<String>);

/// More are not kept, and there are not so many different questions.
const MOST: usize = 32;

impl Ended {
    pub const fn new() -> Self {
        Self(Vec::new())
    }

    /// Reads the list. Whatever is no text ends it: then something is remembered no more, and
    /// the firmware has one attempt more.
    pub fn parse(bytes: &[u8]) -> Self {
        let text = match str::from_utf8(bytes) {
            Ok(text) => text,
            Err(error) => str::from_utf8(&bytes[..error.valid_up_to()]).unwrap_or_default(),
        };
        let questions = text.lines().map(str::trim).take_while(|line| !line.is_empty()).take(MOST);
        Self(questions.map(String::from).collect())
    }

    /// The list for the disk. `None` if there is nothing on it, and no file is needed.
    pub fn text(&self) -> Option<String> {
        if self.0.is_empty() {
            return None;
        }
        let mut text = String::new();
        for question in &self.0 {
            text.push_str(question);
            text.push('\n');
        }
        text.push_str(
            "\nA start of DuffOS has ended while the firmware of this computer was asked for this. That\n\
             can have been the power. If it happens once more with the same, DuffOS leaves the\n\
             variables of the firmware alone. If the firmware answers, this file goes.\n",
        );
        Some(text)
    }

    /// A start has ended with this question. `true` if that is not the first time, and the
    /// firmware is to be left alone. Without any words it is a note that was cut off itself, and
    /// says nothing: the firmware is asked once the note is on the disk.
    pub fn add(&mut self, question: &str) -> bool {
        if question.is_empty() {
            return false;
        }
        if self.0.iter().any(|known| known == question) {
            return true;
        }
        if self.0.len() == MOST {
            self.0.remove(0);
        }
        self.0.push(question.into());
        false
    }

    /// The firmware has come back from this question. `true` if that is news, and the list is
    /// another one now.
    pub fn came_back(&mut self, question: &str) -> bool {
        let before = self.0.len();
        self.0.retain(|known| known != question);
        self.0.len() != before
    }
}

#[cfg(test)]
mod tests {
    use alloc::format;

    use super::*;

    const BOOT_NEXT: &str = "SetVariable BootNext";
    const READ: &str = "GetVariable";

    /// What the next start reads of it.
    fn again(ended: &Ended) -> Ended {
        ended.text().map_or(Ended::default(), |text| Ended::parse(text.as_bytes()))
    }

    #[test]
    fn the_second_time_counts() {
        let mut ended = Ended::default();
        assert!(!ended.add(BOOT_NEXT));
        assert!(again(&ended).add(BOOT_NEXT));
    }

    #[test]
    fn who_comes_back_has_not_crashed() {
        let mut ended = Ended::default();
        assert!(!ended.add(BOOT_NEXT));
        let mut ended = again(&ended);
        // Another question says nothing about this one: a variable is read before it is
        // written, and that goes well each time.
        assert!(!ended.came_back(READ));
        assert!(ended.clone().add(BOOT_NEXT));
        assert!(ended.came_back(BOOT_NEXT) && !ended.came_back(BOOT_NEXT));
        assert_eq!(ended.text(), None);
        assert!(!again(&ended).add(BOOT_NEXT));
    }

    #[test]
    fn each_question_counts_for_itself() {
        let mut ended = Ended::default();
        assert!(!ended.add(BOOT_NEXT) && !ended.add(READ));
        let mut ended = again(&ended);
        assert!(ended.clone().add(BOOT_NEXT) && ended.clone().add(READ));
        assert!(ended.came_back(READ));
        assert!(again(&ended).add(BOOT_NEXT) && !again(&ended).add(READ));
    }

    #[test]
    fn a_note_without_words_is_not_remembered() {
        let mut ended = Ended::default();
        assert!(!ended.add("") && !ended.add(""));
        assert_eq!(ended.text(), None);
        // Nor does it hide what is remembered already.
        assert!(!ended.add(BOOT_NEXT) && !ended.add("") && !ended.add(READ));
        assert!(again(&ended).add(BOOT_NEXT) && again(&ended).add(READ));
    }

    #[test]
    fn what_is_no_list_remembers_nothing_and_breaks_nothing() {
        for bytes in [&b""[..], b"\n", b"\r\n\r\n", b"\xFF\xFE", b" \nSetVariable BootNext\n"] {
            assert_eq!(Ended::parse(bytes), Ended::default(), "{bytes:?}");
        }
        assert!(Ended::parse(b"SetVariable BootNext\r\n\r\nWhatever\r\n").add(BOOT_NEXT));
        assert!(Ended::parse(b"SetVariable BootNext\n\xFF\n").add(BOOT_NEXT));
        let mut many = Ended::default();
        for number in 0..100 {
            assert!(!many.add(&format!("SetVariable Boot{number:04X}")));
        }
        let many = again(&many);
        assert_eq!(many.0.len(), MOST);
        assert!(many.clone().add("SetVariable Boot0063") && !many.clone().add("SetVariable Boot0000"));
    }
}
