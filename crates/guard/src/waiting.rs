//! What is to be asked with the panel, by whom, and in which order.
//!
//! Any part of the kernel can have something to ask, and several at the same
//! time; there is one screen. So what is asked waits here, and one of them is
//! shown: first whatever takes the whole screen, because nobody is to see what
//! is behind it, then the one about the size of the screen, whose time runs, and then one
//! after the other, in the order in which they came.
//!
//! Whoever asks gets a number, waits for the [`Answer`], and says what came of it
//! ([`Verdict`]). It goes by the number until it has withdrawn the question. The
//! kernel wakes the two sides; here is only what each of them finds.
//!
//! Who has to wait after wrong passwords is kept here and not with the question. A
//! question can leave the screen and come back, because the computer was locked
//! meanwhile, or be called off and asked anew: the wait goes on all the same.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::panel::{Answer, Question, Verdict, Whose};

/// So many questions wait at the most, the one that is shown included. What takes
/// the whole screen always has a place: a computer that is to be locked is locked.
pub const AT_ONCE: usize = 8;
/// What stands for a disk among the numbers of the users.
const DISK: u16 = 0;

/// Something that somebody asks.
struct Asked {
    number: u32,
    question: Question,
    /// What the user said, until whoever asked has taken it.
    answer: Option<Answer>,
    /// The answer was taken, and nobody has said yet what came of it.
    is_looked_at: bool,
    /// What came of it, until the panel has been told.
    verdict: Option<Verdict>,
    /// Whose password the last answer was, if the panel had a number for him.
    whose: Option<u16>,
    /// Until when nobody can type a password whose owner has no number here: the
    /// present one of a user, when a new one is asked for.
    until_ms: u64,
}

impl Asked {
    fn is_about_the_screen(&self) -> bool {
        matches!(self.question, Question::ScreenSize { .. })
    }
}

/// Everything that somebody asks.
#[derive(Default)]
pub struct Waiting {
    /// The oldest first.
    asked: Vec<Asked>,
    /// The number of the last one.
    last: u32,
    /// Until when each user has to wait before the next password, by his number; 0 for
    /// a disk.
    waits: Vec<(u16, u64)>,
}

impl Waiting {
    pub const fn new() -> Self {
        Self { asked: Vec::new(), last: 0, waits: Vec::new() }
    }

    /// Takes in a question. The answer is its number, which no other one has had,
    /// or `None` if as many wait as there may be.
    ///
    /// Nobody sees the one about the size of the screen while the whole screen is taken: it is not
    /// taken in then, and it goes when the screen is taken.
    pub fn ask(&mut self, question: Question) -> Option<u32> {
        if question.is_full() {
            self.asked.retain(|asked| !asked.is_about_the_screen());
        } else if matches!(question, Question::ScreenSize { .. }) && self.is_full() {
            return None;
        }
        let others = self.asked.iter().filter(|asked| !asked.question.is_full()).count();
        if !question.is_full() && others >= AT_ONCE {
            return None;
        }
        self.last = self.last.wrapping_add(1);
        let number = self.last;
        self.asked.push(Asked {
            number,
            question,
            answer: None,
            is_looked_at: false,
            verdict: None,
            whose: None,
            until_ms: 0,
        });
        Some(number)
    }

    /// The question that is to be on the screen, with its number, and whether an
    /// answer to it is being looked at.
    pub fn shown(&self) -> Option<(u32, &Question, bool)> {
        let full = self.asked.iter().find(|asked| asked.question.is_full());
        let screen = || self.asked.iter().find(|asked| asked.is_about_the_screen());
        let asked = full.or_else(screen).or_else(|| self.asked.first())?;
        Some((asked.number, &asked.question, asked.answer.is_some() || asked.is_looked_at))
    }

    /// Whether nobody is to see what is on the screen besides.
    pub fn is_full(&self) -> bool {
        self.asked.iter().any(|asked| asked.question.is_full())
    }

    fn find(&mut self, number: u32) -> Option<&mut Asked> {
        self.asked.iter_mut().find(|asked| asked.number == number)
    }

    /// Whether the question is still asked: neither has the one who asks it taken it
    /// back, nor has anybody else.
    pub fn is_asked(&self, number: u32) -> bool {
        self.asked.iter().any(|asked| asked.number == number)
    }

    /// The user has answered.
    pub fn answer(&mut self, number: u32, answer: Answer) {
        if let Some(asked) = self.find(number) {
            asked.whose = match (&answer, &asked.question) {
                (Answer::Password { user, .. }, _) => Some(*user),
                (Answer::NewPassword { .. }, Question::NewPassword { whose: Whose::Disk, .. }) => Some(DISK),
                _ => None,
            };
            asked.answer = Some(answer);
        }
    }

    /// Takes the answer, for whoever has asked.
    pub fn take_answer(&mut self, number: u32) -> Option<Answer> {
        let asked = self.find(number)?;
        let answer = asked.answer.take()?;
        asked.is_looked_at = true;
        Some(answer)
    }

    /// Says what came of the answer.
    pub fn judge(&mut self, number: u32, verdict: Verdict) {
        let Some(asked) = self.find(number) else {
            return;
        };
        let mut waits = None;
        match (&verdict, asked.whose) {
            (Verdict::Ask(question), _) => asked.question = question.clone(),
            (Verdict::Wrong { until_ms }, Some(user)) => waits = Some((user, *until_ms)),
            (Verdict::Wrong { until_ms }, None) => asked.until_ms = *until_ms,
            _ => {}
        }
        asked.is_looked_at = false;
        asked.verdict = Some(verdict);
        if let Some((user, until_ms)) = waits {
            self.wait(user, until_ms);
        }
    }

    /// Says until when a user has to wait before he can type a password. 0 stands for
    /// the disk. It holds for every question from now on.
    pub fn wait(&mut self, user: u16, until_ms: u64) {
        let before = self.waits.iter().position(|(other, _)| *other == user).map(|at| self.waits.remove(at).1);
        // There can be several disks, and the wrong password of one does not cut the wait of
        // another short.
        let least = before.filter(|_| user == DISK).unwrap_or(0);
        self.waits.push((user, until_ms.max(least)));
    }

    /// Who has to wait before he can type a password as an answer to this question, and
    /// until when: for the panel that is about to show it ([`crate::panel::Panel::wait`]).
    pub fn waits(&self, number: u32) -> Vec<(u16, u64)> {
        match self.asked.iter().find(|asked| asked.number == number) {
            Some(Asked { question: Question::NewPassword { whose: Whose::User(_), .. }, until_ms, .. }) => vec![(0, *until_ms)],
            Some(_) => self.waits.clone(),
            None => Vec::new(),
        }
    }

    /// Tells whoever stands before the panel that something in `program` is not saved,
    /// although he has not answered. If somebody looks at an answer this moment, or the
    /// panel is about to be told something else, that goes first, and this is not said.
    pub fn say_unsaved(&mut self, program: &str) {
        let Some((number, _, false)) = self.shown() else {
            return;
        };
        if let Some(asked) = self.find(number).filter(|asked| asked.verdict.is_none()) {
            asked.verdict = Some(Verdict::Unsaved(String::from(program)));
        }
    }

    /// Takes what came of the answer, for the panel that shows the question.
    pub fn take_verdict(&mut self, number: u32) -> Option<Verdict> {
        self.find(number)?.verdict.take()
    }

    /// The question is asked no more.
    pub fn withdraw(&mut self, number: u32) {
        self.asked.retain(|asked| asked.number != number);
    }

    /// Withdraws all questions but those that take the whole screen. Returns
    /// whether there were any.
    pub fn withdraw_questions(&mut self) -> bool {
        let before = self.asked.len();
        self.asked.retain(|asked| asked.question.is_full());
        self.asked.len() != before
    }

    /// Withdraws whatever is asked.
    pub fn withdraw_all(&mut self) {
        self.asked.clear();
    }
}

#[cfg(test)]
mod tests;
