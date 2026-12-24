//! What is to be asked with the panel, by whom, and in which order.
//!
//! Any part of the kernel can have something to ask, and several at the same
//! time; there is one screen. So what is asked waits here, and one of them is
//! shown: first whatever takes the whole screen, because nobody is to see what
//! is behind it, and then one after the other, in the order in which they came.
//!
//! Whoever asks gets a number, waits for the [`Answer`], and says what came of it
//! ([`Verdict`]). It goes by the number until it has withdrawn the question. The
//! kernel wakes the two sides; here is only what each of them finds.

use alloc::vec::Vec;

use crate::panel::{Answer, Question, Verdict};

/// So many questions wait at the most, the one that is shown included. What takes
/// the whole screen always has a place: a computer that is to be locked is locked.
pub const AT_ONCE: usize = 8;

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
}

/// Everything that somebody asks.
#[derive(Default)]
pub struct Waiting {
    /// The oldest first.
    asked: Vec<Asked>,
    /// The number of the last one.
    last: u32,
}

impl Waiting {
    pub const fn new() -> Self {
        Self { asked: Vec::new(), last: 0 }
    }

    /// Takes in a question. The answer is its number, which no other one has had,
    /// or `None` if as many wait as there may be.
    pub fn ask(&mut self, question: Question) -> Option<u32> {
        let others = self.asked.iter().filter(|asked| !asked.question.is_full()).count();
        if !question.is_full() && others >= AT_ONCE {
            return None;
        }
        self.last = self.last.wrapping_add(1);
        self.asked.push(Asked { number: self.last, question, answer: None, is_looked_at: false, verdict: None });
        Some(self.last)
    }

    /// The question that is to be on the screen, with its number, and whether an
    /// answer to it is being looked at.
    pub fn shown(&self) -> Option<(u32, &Question, bool)> {
        let full = self.asked.iter().find(|asked| asked.question.is_full());
        let asked = full.or_else(|| self.asked.first())?;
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
        if let Some(asked) = self.find(number) {
            if let Verdict::Ask(question) = &verdict {
                asked.question = question.clone();
            }
            asked.is_looked_at = false;
            asked.verdict = Some(verdict);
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
