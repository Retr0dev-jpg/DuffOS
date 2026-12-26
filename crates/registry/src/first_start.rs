//! What a system that was installed has still to ask the person who uses it.
//!
//! Install DuffOS leaves the wish behind at [`KEY`], in the registry of the new
//! system. As long as it is there, each start opens the guide (`welcome.app`)
//! before it shows the desktop, and the guide takes it away when it has been gone
//! through to its end. A system that nobody has installed, from an image or on a
//! stick, never has it, and an update of an installed one does not bring it back.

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
    /// What a value of the registry asks for. One that is not known asks for
    /// everything: somebody has written it for a purpose.
    pub fn read(value: Option<&Value>) -> Option<Self> {
        let value = value?.as_text()?;
        Some(if value.eq_ignore_ascii_case(Self::User.word()) { Self::User } else { Self::Everything })
    }

    /// The word that stands for it in the registry.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Everything => "pending",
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
        assert_eq!(FirstStart::read(Some(&Value::from("soon"))), Some(FirstStart::Everything));
        assert_eq!(FirstStart::read(Some(&Value::YesNo(false))), None);
        assert_eq!(crate::key::normalize(KEY).as_deref(), Ok(KEY));
    }
}
