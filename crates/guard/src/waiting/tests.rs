use std::format;
use std::vec::Vec;

use duffos_gfx::icons::{Icon, PEOPLE};

use super::*;
use crate::asks::Asks;
use crate::panel::PanelUser;
use crate::testing::Chance;

fn permission(program: &str) -> Question {
    Question::Permission {
        program: program.into(),
        icon: Icon::Program,
        file: format!("/samples/{program}.app"),
        asks: Asks::read("network"),
    }
}

fn unlock() -> Question {
    Question::Unlock { user: PanelUser { number: 1, name: "Anna".into(), picture: PEOPLE[0], has_password: true } }
}

/// The number of the one that is shown.
fn shown(waiting: &Waiting) -> Option<u32> {
    waiting.shown().map(|(number, ..)| number)
}

#[test]
fn one_is_shown_after_the_other() {
    let mut waiting = Waiting::new();
    assert_eq!(shown(&waiting), None);
    let first = waiting.ask(permission("first")).unwrap();
    let second = waiting.ask(permission("second")).unwrap();
    assert_ne!(first, second);
    assert_eq!(waiting.shown(), Some((first, &permission("first"), false)));
    waiting.withdraw(first);
    assert_eq!(waiting.shown(), Some((second, &permission("second"), false)));
    // Taken back while it is not the one that is shown.
    let third = waiting.ask(permission("third")).unwrap();
    waiting.withdraw(third);
    assert!(!waiting.is_asked(third) && waiting.is_asked(second));
    waiting.withdraw(second);
    assert_eq!(shown(&waiting), None);
}

#[test]
fn a_lock_goes_before_what_is_asked_already() {
    let mut waiting = Waiting::new();
    let question = waiting.ask(permission("knock")).unwrap();
    assert!(!waiting.is_full());
    let lock = waiting.ask(unlock()).unwrap();
    assert!(waiting.is_full());
    assert_eq!(shown(&waiting), Some(lock));
    // What comes while the computer is locked waits as well.
    let later = waiting.ask(permission("curl")).unwrap();
    waiting.withdraw(lock);
    assert_eq!(shown(&waiting), Some(question));
    waiting.withdraw(question);
    assert_eq!(shown(&waiting), Some(later));
}

#[test]
fn no_more_than_eight_wait_and_a_lock_always_has_a_place() {
    let mut waiting = Waiting::new();
    let numbers: Vec<u32> = (0..AT_ONCE).map(|_| waiting.ask(permission("knock")).unwrap()).collect();
    assert_eq!(waiting.ask(permission("one more")), None);
    let lock = waiting.ask(unlock()).unwrap();
    assert_eq!(shown(&waiting), Some(lock));
    // The lock takes the place of none.
    assert_eq!(waiting.ask(permission("one more")), None);
    waiting.withdraw(numbers[3]);
    assert!(waiting.ask(permission("one more")).is_some());
}

#[test]
fn an_answer_is_taken_once_and_judged() {
    let mut waiting = Waiting::new();
    let number = waiting.ask(unlock()).unwrap();
    assert_eq!(waiting.take_answer(number), None);
    waiting.answer(number, Answer::OtherUser);
    assert!(waiting.shown().unwrap().2, "nobody is to answer twice");
    assert_eq!(waiting.take_answer(number), Some(Answer::OtherUser));
    assert_eq!(waiting.take_answer(number), None);
    assert!(waiting.shown().unwrap().2);
    assert_eq!(waiting.take_verdict(number), None);
    waiting.judge(number, Verdict::Say("no".into()));
    assert!(!waiting.shown().unwrap().2);
    assert_eq!(waiting.take_verdict(number), Some(Verdict::Say("no".into())));
    assert_eq!(waiting.take_verdict(number), None);
}

#[test]
fn another_question_can_take_the_place_of_the_first() {
    let mut waiting = Waiting::new();
    let number = waiting.ask(Question::Disk { label: "DuffOS".into() }).unwrap();
    waiting.answer(number, Answer::UseRecoveryKey);
    waiting.take_answer(number);
    waiting.judge(number, Verdict::Ask(Question::RecoveryKey));
    // Whoever looks now is shown the new one, and the panel that is there is told.
    assert_eq!(waiting.shown(), Some((number, &Question::RecoveryKey, false)));
    assert_eq!(waiting.take_verdict(number), Some(Verdict::Ask(Question::RecoveryKey)));
    // One that takes the whole screen can give way to one that does not.
    waiting.judge(number, Verdict::Ask(permission("knock")));
    assert!(!waiting.is_full());
}

#[test]
fn a_shutdown_takes_the_questions_and_not_the_lock() {
    let mut waiting = Waiting::new();
    let question = waiting.ask(permission("knock")).unwrap();
    let lock = waiting.ask(unlock()).unwrap();
    assert!(waiting.withdraw_questions());
    assert!(!waiting.withdraw_questions());
    assert!(!waiting.is_asked(question) && waiting.is_asked(lock));
    waiting.withdraw_all();
    assert!(!waiting.is_asked(lock));
    assert_eq!(shown(&waiting), None);
}

#[test]
fn who_is_gone_gets_and_says_nothing() {
    let mut waiting = Waiting::new();
    let gone = waiting.ask(permission("knock")).unwrap();
    waiting.answer(gone, Answer::Yes);
    waiting.withdraw(gone);
    let next = waiting.ask(permission("curl")).unwrap();
    waiting.answer(gone, Answer::Yes);
    waiting.judge(gone, Verdict::Taken);
    assert_eq!(waiting.take_answer(gone), None);
    assert_eq!((waiting.take_answer(next), waiting.take_verdict(next)), (None, None));
}

/// Whatever comes in whatever order: what is shown is the oldest that takes the whole
/// screen, or else the oldest of all, and every answer gets to the one who asked.
#[test]
fn whatever_happens_the_answers_find_the_one_who_asked() {
    const ANSWERS: [Answer; 6] =
        [Answer::Yes, Answer::No, Answer::Restart, Answer::ShutDown, Answer::UseRecoveryKey, Answer::OtherUser];
    let mut chance = Chance::new(7);
    for _ in 0..200 {
        let mut waiting = Waiting::new();
        // The number, whether it is full, and the answer that it was given.
        let mut asked: Vec<(u32, bool, Option<Answer>)> = Vec::new();
        for step in 0..100 {
            let at = chance.below(asked.len().max(1));
            match chance.below(6) {
                0 | 1 => {
                    let full = chance.below(4) == 0;
                    let question = if full { Question::Disk { label: format!("{step}") } } else { permission("knock") };
                    let others = asked.iter().filter(|(_, full, _)| !full).count();
                    let number = waiting.ask(question);
                    assert_eq!(number.is_some(), full || others < AT_ONCE);
                    asked.extend(number.map(|number| (number, full, None)));
                }
                2 if !asked.is_empty() => {
                    let (number, _, answer) = &mut asked[at];
                    let said = &ANSWERS[step % ANSWERS.len()];
                    *answer = Some(said.clone());
                    waiting.answer(*number, said.clone());
                }
                3 if !asked.is_empty() => {
                    let (number, _, answer) = &mut asked[at];
                    assert_eq!(waiting.take_answer(*number), answer.take());
                }
                4 if !asked.is_empty() => waiting.withdraw(asked.remove(at).0),
                _ => {}
            }
            let wanted = asked.iter().find(|(_, full, _)| *full).or(asked.first()).map(|(number, ..)| *number);
            assert_eq!(shown(&waiting), wanted);
            assert_eq!(waiting.is_full(), asked.iter().any(|(_, full, _)| *full));
        }
    }
}
