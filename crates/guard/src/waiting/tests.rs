use std::format;
use std::vec::Vec;

use duffos_gfx::canvas::Rect;
use duffos_gfx::icons::{Icon, PEOPLE};
use duffos_kcore::display::Size;
use duffos_kcore::keyboard::{Key, KeyEvent, Modifiers};

use super::*;
use crate::asks::Asks;
use crate::panel::{Panel, PanelUser, Secret, Step};
use crate::reach::Reaches;
use crate::testing::Chance;

const ENTER: KeyEvent = KeyEvent {
    key: Key::Enter,
    pressed: true,
    modifiers: Modifiers { shift: false, ctrl: false, alt: false },
    character: None,
};

fn permission(program: &str) -> Question {
    Question::Permission {
        program: program.into(),
        icon: Icon::Program,
        file: format!("/samples/{program}.app"),
        maker: None,
        asks: Asks::read("network"),
        servers: Reaches::default(),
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
fn the_size_of_the_screen_goes_first_and_is_never_asked_behind_a_lock() {
    let size = || Question::ScreenSize { size: Size::new(1920, 1080), until_ms: 15_000 };
    let mut waiting = Waiting::new();
    let other = waiting.ask(permission("knock")).unwrap();
    let screen = waiting.ask(size()).unwrap();
    assert_eq!(shown(&waiting), Some(screen));
    waiting.withdraw(screen);
    assert_eq!(shown(&waiting), Some(other));
    // The computer is locked while it stands: whoever asked hears that it is over.
    let screen = waiting.ask(size()).unwrap();
    let lock = waiting.ask(unlock()).unwrap();
    assert!(!waiting.is_asked(screen) && waiting.is_asked(other));
    assert_eq!(waiting.ask(size()), None);
    waiting.withdraw(lock);
    assert_eq!(shown(&waiting), Some(other));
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
    let number = waiting.ask(Question::Disk { label: "DuffOS".into(), bluetooth_waits: false }).unwrap();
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

fn wrong(waiting: &mut Waiting, number: u32, answer: Answer, until_ms: u64) {
    waiting.answer(number, answer);
    waiting.take_answer(number);
    waiting.judge(number, Verdict::Wrong { until_ms });
}

fn password_of(user: u16) -> Answer {
    // Somebody without a password answers with an empty one. Here it only matters who.
    let person = PanelUser { number: user, name: "Anna".into(), picture: PEOPLE[0], has_password: false };
    let mut panel = Panel::new(Question::Unlock { user: person }, Rect::new(0, 0, 800, 600), 0);
    match panel.key(&ENTER, 1000) {
        Step::Answered(answer) => answer,
        step => panic!("{step:?}"),
    }
}

/// The answer of somebody who has typed the present password and twice a new one.
fn new_password(old: &str, new: &str) -> Answer {
    Answer::NewPassword { old: Some(Secret::from_text(old)), new: Secret::from_text(new) }
}

#[test]
fn who_has_to_wait_waits_on_when_the_question_comes_back_or_is_asked_anew() {
    let mut waiting = Waiting::new();
    let first = waiting.ask(unlock()).unwrap();
    assert_eq!(waiting.waits(first), []);
    wrong(&mut waiting, first, password_of(1), 5000);
    wrong(&mut waiting, first, password_of(3), 7000);
    wrong(&mut waiting, first, password_of(1), 9000);
    assert_eq!(waiting.waits(first), [(3, 7000), (1, 9000)]);
    // Called off, and asked again.
    waiting.withdraw(first);
    assert_eq!(waiting.waits(first), []);
    let second = waiting.ask(unlock()).unwrap();
    assert_eq!(waiting.waits(second), [(3, 7000), (1, 9000)]);
    // Known from before the start of the computer.
    waiting.wait(3, 100);
    assert_eq!(waiting.waits(second), [(1, 9000), (3, 100)]);
}

#[test]
fn a_wrong_present_password_is_a_matter_of_its_own_question() {
    let mut waiting = Waiting::new();
    waiting.wait(0, 4000);
    let new = |name: &str| Question::NewPassword { whose: Whose::User(name.into()), old: true };
    let number = waiting.ask(new("Anna")).unwrap();
    // What the disk has to wait for is nothing to Anna.
    assert_eq!(waiting.waits(number), [(0, 0)]);
    wrong(&mut waiting, number, Answer::OtherUser, 6000);
    assert_eq!(waiting.waits(number), [(0, 6000)]);
    // And hers is nothing to the disk, nor to Eve.
    let disk = waiting.ask(Question::Disk { label: "DuffOS".into(), bluetooth_waits: false }).unwrap();
    assert_eq!(waiting.waits(disk), [(0, 4000)]);
    let other = waiting.ask(new("Eve")).unwrap();
    assert_eq!(waiting.waits(other), [(0, 0)]);
}

/// What opens the disk is asked for by several questions, and whoever leaves one of them and
/// comes back by another one does not have to find out that it is too early.
#[test]
fn the_wait_for_the_disk_goes_on_whatever_is_asked_about_it() {
    let mut waiting = Waiting::new();
    let new = |old| Question::NewPassword { whose: Whose::Disk, old };
    let first = waiting.ask(new(true)).unwrap();
    wrong(&mut waiting, first, new_password("Quark-7-Zebr", "marble-stairs"), 8000);
    assert_eq!(waiting.waits(first), [(0, 8000)]);
    waiting.withdraw(first);
    for question in [new(true), Question::NewRecoveryKey, Question::Volume { name: "SAFE".into(), by_key: false }] {
        let number = waiting.ask(question).unwrap();
        assert_eq!(waiting.waits(number), [(0, 8000)]);
        waiting.withdraw(number);
    }
    // The first wrong password for a stick costs nothing, and takes nothing off that wait.
    let stick = waiting.ask(Question::Volume { name: "SAFE".into(), by_key: false }).unwrap();
    wrong(&mut waiting, stick, password_of(0), 3000);
    assert_eq!(waiting.waits(stick), [(0, 8000)]);
    wrong(&mut waiting, stick, password_of(0), 9000);
    assert_eq!(waiting.waits(stick), [(0, 9000)]);
}

#[test]
fn unsaved_work_is_told_unless_there_is_something_else_to_tell() {
    let mut waiting = Waiting::new();
    waiting.say_unsaved("Notepad");
    let question = waiting.ask(permission("knock")).unwrap();
    let lock = waiting.ask(unlock()).unwrap();
    let unsaved = Some(Verdict::Unsaved("Notepad".into()));
    waiting.say_unsaved("Notepad");
    assert_eq!(waiting.take_verdict(lock), unsaved);
    // It is for the panel that is shown.
    assert_eq!(waiting.take_verdict(question), None);

    // Somebody looks at an answer: he goes on with it, and nobody can answer twice.
    waiting.answer(lock, Answer::OtherUser);
    waiting.say_unsaved("Notepad");
    assert_eq!((waiting.take_verdict(lock), waiting.shown().unwrap().2), (None, true));
    waiting.take_answer(lock);
    waiting.say_unsaved("Notepad");
    assert_eq!((waiting.take_verdict(lock), waiting.shown().unwrap().2), (None, true));
    // The panel has not been told yet that it is to ask something else.
    waiting.judge(lock, Verdict::Ask(Question::RecoveryKey));
    waiting.say_unsaved("Notepad");
    assert_eq!(waiting.take_verdict(lock), Some(Verdict::Ask(Question::RecoveryKey)));
    waiting.say_unsaved("Notepad");
    assert_eq!(waiting.take_verdict(lock), unsaved);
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
                    let disk = || Question::Disk { label: format!("{step}"), bluetooth_waits: false };
                    let question = if full { disk() } else { permission("knock") };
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
