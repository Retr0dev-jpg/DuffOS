//! How urgent a program is, by what was said about it.

use super::Level;

/// What the user and a program itself have said about how urgent it is.
///
/// Whoever of the two says that it is not is right: a program may know that nobody waits
/// for what it does, and the user may not want to wait for it whatever it thinks of
/// itself. Otherwise the higher level holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Program {
    /// What the user has said, or whoever has started it.
    pub by_user: Level,
    /// What the program has said.
    pub by_itself: Level,
}

impl Program {
    /// A program that nobody has said anything about.
    pub const NEW: Self = Self { by_user: Level::Normal, by_itself: Level::Normal };

    /// A program that `parent` starts, or the system. Those that a program in the
    /// background starts belong there as well.
    pub fn child_of(parent: Option<Self>) -> Self {
        match parent {
            Some(parent) if parent.is_low() => Self { by_user: Level::Background, ..Self::NEW },
            _ => Self::NEW,
        }
    }

    /// Whether it is to have only what the others leave.
    pub fn is_low(self) -> bool {
        self.by_user.min(self.by_itself) == Level::Background
    }

    /// Whether it says so itself. Then the user cannot give it another level.
    pub fn has_lowered_itself(self) -> bool {
        self.by_itself == Level::Background
    }

    /// The level at which it is to run.
    ///
    /// The one whose window the user works in goes before its equals: it is to answer
    /// although others compute, and also if it has a low priority. One that is to end
    /// goes before all others, so that the user need not wait for that.
    pub fn level(self, is_in_front: bool, is_to_end: bool) -> Level {
        let own = if self.is_low() { Level::Background } else { self.by_user.max(self.by_itself) };
        match own {
            _ if is_to_end => own.max(Level::System),
            Level::Background if is_in_front => Level::Normal,
            Level::Normal if is_in_front => Level::Front,
            _ => own,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(by_user: Level, by_itself: Level) -> Program {
        Program { by_user, by_itself }
    }

    #[test]
    fn whoever_says_low_is_right() {
        for (by_user, by_itself, level) in [
            (Level::Normal, Level::Normal, Level::Normal),
            (Level::Background, Level::Normal, Level::Background),
            (Level::Normal, Level::Background, Level::Background),
            (Level::Background, Level::Urgent, Level::Background),
            (Level::Normal, Level::Urgent, Level::Urgent),
            (Level::System, Level::Normal, Level::System),
        ] {
            assert_eq!(said(by_user, by_itself).level(false, false), level, "{by_user:?} and {by_itself:?}");
        }
    }

    #[test]
    fn what_a_program_says_of_itself_the_user_cannot_take_back() {
        let low = said(Level::Normal, Level::Background);
        assert!(low.is_low() && low.has_lowered_itself());
        assert!(Program { by_user: Level::Normal, ..low }.is_low());
        // What he has said himself he can.
        let low = said(Level::Background, Level::Normal);
        assert!(low.is_low() && !low.has_lowered_itself());
        assert!(!Program { by_user: Level::Normal, ..low }.is_low());
    }

    #[test]
    fn the_one_in_front_goes_before_its_equals_and_never_before_the_system() {
        assert_eq!(Program::NEW.level(true, false), Level::Front);
        assert_eq!(said(Level::Background, Level::Normal).level(true, false), Level::Normal);
        assert_eq!(said(Level::Normal, Level::System).level(true, false), Level::System);
        assert_eq!(said(Level::Front, Level::Normal).level(true, false), Level::Front);
    }

    #[test]
    fn whoever_is_to_end_does_not_wait_for_it() {
        assert_eq!(said(Level::Background, Level::Background).level(false, true), Level::System);
        assert_eq!(Program::NEW.level(true, true), Level::System);
        assert_eq!(said(Level::Normal, Level::Urgent).level(false, true), Level::Urgent);
    }

    #[test]
    fn the_children_of_a_low_one_are_low_as_well() {
        assert_eq!(Program::child_of(None), Program::NEW);
        assert_eq!(Program::child_of(Some(said(Level::Normal, Level::System))), Program::NEW);
        let low = Program::child_of(Some(said(Level::Normal, Level::Background)));
        assert!(low.is_low());
        assert!(Program::child_of(Some(low)).is_low());
        // The user can say otherwise about the child.
        assert!(!Program { by_user: Level::Normal, ..low }.is_low());
    }
}
