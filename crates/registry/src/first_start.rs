//! What a system that was installed has still to ask the person who uses it.
//!
//! Install DuffOS leaves the wish behind at [`KEY`], in the registry of the new
//! system. As long as it is there, each start opens the guide (`welcome.app`)
//! before it shows the desktop, and the guide takes it away when it has been gone
//! through to its end. A system that nobody has installed, from an image or on a
//! stick, never has it, and an update of an installed one does not bring it back.
//!
//! Install DuffOS has written something at that key before there was a guide: the word
//! `pending`, on every disk. Whoever has worked with such a system since then has nothing to be
//! asked when an update brings the guide, so that word says nothing, like any other that is
//! not known here.

use crate::Value;

/// Where the wish is.
pub const KEY: &str = "system/first start";

/// What the guide asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirstStart {
    /// Everything: the system is as new.
    Everything,
    /// Only who uses the computer: the settings came along from the system it was
    /// installed from, and the users did not.
    User,
}

impl FirstStart {
    /// What a value of the registry asks for, if it is one of the two.
    pub fn read(value: Option<&Value>) -> Option<Self> {
        let value = value?.as_text()?;
        [Self::Everything, Self::User].into_iter().find(|wish| value.eq_ignore_ascii_case(wish.word()))
    }

    /// What of it is left to ask on a computer that has accounts, or none. Who uses the computer
    /// is known as soon as there is an account, also if the computer was switched off right
    /// after it was made.
    pub fn left(self, has_accounts: bool) -> Option<Self> {
        (self != Self::User || !has_accounts).then_some(self)
    }

    /// The word that stands for it in the registry.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Everything => "everything",
            Self::User => "user",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read_back() {
        for wish in [FirstStart::Everything, FirstStart::User] {
            assert_eq!(FirstStart::read(Some(&Value::from(wish.word()))), Some(wish));
        }
        assert_eq!(FirstStart::read(None), None);
        assert_eq!(FirstStart::read(Some(&Value::from("User"))), Some(FirstStart::User));
        // The first is what a system has that was installed before there was a guide.
        for word in ["pending", "soon", ""] {
            assert_eq!(FirstStart::read(Some(&Value::from(word))), None, "{word:?}");
        }
        assert_eq!(FirstStart::read(Some(&Value::YesNo(false))), None);
        assert_eq!(crate::key::normalize(KEY).as_deref(), Ok(KEY));
    }

    #[test]
    fn who_uses_the_computer_is_asked_as_long_as_nobody_knows() {
        for wish in [FirstStart::Everything, FirstStart::User] {
            assert_eq!(wish.left(false), Some(wish));
        }
        // There is more to ask than that.
        assert_eq!(FirstStart::Everything.left(true), Some(FirstStart::Everything));
        assert_eq!(FirstStart::User.left(true), None);
    }
}
