use std::format;
use std::string::String;
use std::vec;
use std::vec::Vec;

use duffos_kcore::keyboard::Modifiers;

use super::*;
use crate::reach::{Host, IpAddress, Ipv4, Subnet};
use crate::testing::Chance;
use crate::users::{Kind, New, Password};

const SCREEN: Rect = Rect { x: 0, y: 0, w: 800, h: 600 };
/// Late enough for every question.
const LATER: u64 = 10_000;

fn person(number: u16, name: &str, has_password: bool) -> PanelUser {
    PanelUser { number, name: name.into(), picture: PEOPLE[0], has_password }
}

fn anna() -> PanelUser {
    person(1, "Anna", true)
}

fn sign_in() -> Panel {
    let users = vec![anna(), person(2, "Bruno", false), person(5, "Eve", true)];
    asked(Question::SignIn { users, chosen: 0 })
}

fn permission() -> Question {
    Question::Permission {
        program: "knock".into(),
        icon: Icon::Program,
        file: "/samples/knock.app".into(),
        maker: None,
        asks: Asks::read("network"),
        servers: Reaches::default(),
    }
}

fn chat(other: Option<Other>) -> Box<Asking> {
    Box::new(Asking { program: "Chat".into(), icon: Icon::Program, file: "/Apps/Chat/chat.app".into(), maker: None, other })
}

/// Where Chat wants to go, on a computer at home.
fn to(host: &str, address: Option<&str>, port: Option<u16>) -> Question {
    let home = Subnet { address: Ipv4::new(192, 168, 1, 10).into(), prefix: 24 };
    let address = address.map(|address| IpAddress::parse(address).unwrap());
    Question::Server { by: chat(None), to: Asked::new(Host::read(host).unwrap(), address, port, &[home]) }
}

fn server(host: &str, port: Option<u16>) -> Question {
    to(host, None, port)
}

fn entrance() -> Question {
    Question::Entrance { by: chat(None), port: 5000, protocol: Protocol::Tcp }
}

fn network() -> Question {
    Question::Network { network: "10.0.2.0/24".into() }
}

/// So long the screen has another size before it goes back.
const TRIAL: u64 = 15_000;

fn screen_size(until_ms: u64) -> Question {
    Question::ScreenSize { size: Size::new(1920, 1080), until_ms }
}

fn reach(choice: Choice, for_now: bool) -> Step {
    Step::Answered(Answer::Reach { choice, for_now })
}

fn elevate(who: Vec<PanelUser>) -> Question {
    let (program, reason) = ("Settings".into(), "Change the size of the screen".into());
    Question::Elevate { program, reason, who, own: true, holds: true }
}

fn volume(by_key: bool) -> Question {
    Question::Volume { name: "STICK".into(), by_key }
}

/// A question that has been on the screen for a while.
fn asked(question: Question) -> Panel {
    let mut panel = Panel::new(question, SCREEN, 0);
    panel.tick(LATER);
    panel
}

fn event(key: Key, shift: bool) -> KeyEvent {
    let character = if let Key::Character(ch) = key { Some(ch) } else { None };
    KeyEvent { key, pressed: true, modifiers: Modifiers { shift, ctrl: false, alt: false }, character }
}

fn press(panel: &mut Panel, key: Key) -> Step {
    panel.key(&event(key, false), LATER)
}

fn type_in(panel: &mut Panel, text: &str) {
    for ch in text.chars() {
        press(panel, Key::Character(ch));
    }
}

/// Types something and answers with it.
fn enter(panel: &mut Panel, text: &str) -> Step {
    type_in(panel, text);
    press(panel, Key::Enter)
}

fn password(user: u16, text: &str) -> Step {
    Step::Answered(Answer::Password { user, text: Secret(Zeroizing::new(text.into())) })
}

/// The place of a part on the screen.
fn place(panel: &Panel, part: Part) -> (i32, i32) {
    let item = panel.layout().iter().find(|item| item.part == Some(part));
    let area = item.unwrap_or_else(|| panic!("no {part:?}")).area;
    (area.x + area.w / 2, area.y + area.h / 2)
}

fn click(panel: &mut Panel, part: Part) -> Step {
    let at = place(panel, part);
    panel.mouse(at, Press::Down { clicks: 1 }, LATER);
    panel.mouse(at, Press::Up, LATER)
}

fn texts(panel: &Panel) -> Vec<&str> {
    let mut texts = Vec::new();
    for item in panel.layout() {
        if let What::Text { text, .. } = &item.what {
            texts.push(text.as_str());
        }
    }
    texts
}

#[test]
fn a_password_is_typed_and_handed_over() {
    let mut panel = sign_in();
    assert_eq!(panel.state(), "sign in: Anna, field empty");
    assert_eq!(enter(&mut panel, "a B1"), password(1, "a B1"));
    assert_eq!(panel.state(), "sign in: Anna, field filled");
    // The kernel looks it up. Nothing happens meanwhile, and nothing is typed.
    assert_eq!(panel.busy(true), Step::Redraw);
    assert_eq!(panel.busy(true), Step::Nothing);
    for key in [Key::Enter, Key::Character('x'), Key::Escape, Key::Tab, Key::Down] {
        assert_eq!(press(&mut panel, key), Step::Nothing);
    }
    for part in [Part::Button(Button::SignIn), Part::Button(Button::Restart), Part::Person(1), Part::Layout] {
        assert!(!matches!(click(&mut panel, part), Step::Answered(_) | Step::NextLayout), "{part:?}");
    }
    assert!(texts(&panel).contains(&"Checking..."));
    assert_eq!(panel.state(), "sign in: Anna, field filled, busy");
    // It was the wrong one: the field is empty, and it can be tried again.
    panel.wrong(0);
    assert_eq!(panel.state(), "sign in: Anna, field empty; \"That is not the password.\"");
    assert_eq!(enter(&mut panel, "right"), password(1, "right"));
}

#[test]
fn a_key_that_goes_up_does_nothing() {
    let mut panel = sign_in();
    type_in(&mut panel, "a");
    let up = KeyEvent { pressed: false, ..event(Key::Enter, false) };
    assert_eq!(panel.key(&up, LATER), Step::Nothing);
}

/// An Enter too many is no wrong password.
#[test]
fn nothing_typed_is_not_looked_up() {
    let mut panel = sign_in();
    assert_eq!(press(&mut panel, Key::Enter), Step::Redraw);
    assert_eq!(panel.state(), "sign in: Anna, field empty; \"Type the password first.\"");
    assert_eq!(click(&mut panel, Part::Button(Button::SignIn)), Step::Redraw);
    // The next letter takes the words away.
    type_in(&mut panel, "a");
    assert_eq!(panel.state(), "sign in: Anna, field filled");
    let mut panel = asked(Question::RecoveryKey);
    press(&mut panel, Key::Enter);
    assert_eq!(panel.state(), "recovery key, field empty; \"Type the recovery key first.\"");
}

#[test]
fn a_user_is_chosen_by_keys() {
    let mut panel = sign_in();
    type_in(&mut panel, "annas");
    assert_eq!(press(&mut panel, Key::Down), Step::Redraw);
    // Bruno has no password, and nobody asks him for one. What was typed is not
    // his either.
    assert_eq!(panel.state(), "sign in: Bruno");
    assert_eq!(press(&mut panel, Key::Enter), password(2, ""));
    press(&mut panel, Key::Down);
    assert_eq!(panel.state(), "sign in: Eve, field empty");
    assert_eq!(enter(&mut panel, "x"), password(5, "x"));
    // Round, in both directions.
    press(&mut panel, Key::Down);
    assert_eq!(panel.state(), "sign in: Anna, field empty");
    press(&mut panel, Key::Up);
    assert_eq!(panel.state(), "sign in: Eve, field empty");
    // Left and right belong to the field, until the users have the keyboard.
    press(&mut panel, Key::Left);
    assert_eq!(panel.state(), "sign in: Eve, field empty");
    panel.key(&event(Key::Tab, true), LATER);
    assert_eq!(panel.focus, Some(Part::Person(2)));
    press(&mut panel, Key::Left);
    assert_eq!((panel.focus, panel.state().as_str()), (Some(Part::Person(1)), "sign in: Bruno"));
    assert_eq!(press(&mut panel, Key::Enter), password(2, ""));
}

#[test]
fn the_keyboard_reaches_everything() {
    let mut panel = sign_in();
    let mut stops = vec![panel.focus.unwrap()];
    for _ in 0..5 {
        assert_eq!(press(&mut panel, Key::Tab), Step::Redraw);
        stops.push(panel.focus.unwrap());
    }
    let expected = [
        Part::Field(0),
        Part::Layout,
        Part::Button(Button::SignIn),
        Part::Button(Button::Restart),
        Part::Button(Button::ShutDown),
        Part::Person(0),
    ];
    assert_eq!(stops, expected);
    press(&mut panel, Key::Tab);
    assert_eq!(panel.focus, Some(Part::Field(0)));
    for expected in expected.iter().rev() {
        panel.key(&event(Key::Tab, true), LATER);
        assert_eq!(panel.focus.as_ref(), Some(expected));
    }
    // Enter and the space bar are the button that has the keyboard, and so are
    // they on the layout.
    for (steps, key, step) in [
        (1, Key::Enter, Step::NextLayout),
        (1, Key::Character(' '), Step::NextLayout),
        (3, Key::Character(' '), Step::Answered(Answer::Restart)),
        (4, Key::Enter, Step::Answered(Answer::ShutDown)),
    ] {
        let mut panel = sign_in();
        for _ in 0..steps {
            press(&mut panel, Key::Tab);
        }
        assert_eq!(press(&mut panel, key), step);
    }
    // In the field a blank is a letter of the password.
    let mut panel = sign_in();
    assert_eq!(enter(&mut panel, " "), password(1, " "));
    // Of several fields one comes after the other, and the layout behind them.
    let mut panel = Panel::new(Question::NewPassword { whose: Whose::Disk, old: true }, SCREEN, 0);
    for expected in [Part::Field(1), Part::Field(2), Part::Layout, Part::Button(Button::Ok)] {
        press(&mut panel, Key::Tab);
        assert_eq!(panel.focus, Some(expected));
    }
}

#[test]
fn a_click_is_one_where_it_began() {
    let mut panel = sign_in();
    type_in(&mut panel, "x");
    let (sign_in, elsewhere) = (place(&panel, Part::Button(Button::SignIn)), (5, 5));
    assert_eq!(panel.mouse(sign_in, Press::Move, LATER), Step::Redraw);
    assert_eq!(panel.mouse(sign_in, Press::Move, LATER), Step::Nothing);
    assert_eq!(panel.mouse(sign_in, Press::Down { clicks: 1 }, LATER), Step::Redraw);
    assert_eq!(panel.mouse(elsewhere, Press::Move, LATER), Step::Redraw);
    assert_eq!(panel.mouse(elsewhere, Press::Up, LATER), Step::Redraw);
    assert_eq!(panel.mouse(elsewhere, Press::Down { clicks: 1 }, LATER), Step::Nothing);
    assert_eq!(panel.mouse(sign_in, Press::Move, LATER), Step::Redraw);
    assert_eq!(panel.mouse(sign_in, Press::Up, LATER), Step::Nothing);
    assert_eq!(click(&mut panel, Part::Button(Button::SignIn)), password(1, "x"));
    assert_eq!(click(&mut panel, Part::Button(Button::Restart)), Step::Answered(Answer::Restart));
    assert_eq!(click(&mut panel, Part::Button(Button::ShutDown)), Step::Answered(Answer::ShutDown));
    assert_eq!(click(&mut panel, Part::Layout), Step::NextLayout);
}

#[test]
fn a_click_on_a_user_chooses_him() {
    let mut panel = sign_in();
    type_in(&mut panel, "annas");
    assert_eq!(click(&mut panel, Part::Person(2)), Step::Redraw);
    assert_eq!((panel.state().as_str(), panel.focus), ("sign in: Eve, field empty", Some(Part::Field(0))));
    // One without a password is in at once.
    assert_eq!(click(&mut panel, Part::Person(1)), password(2, ""));
    // A click on who is chosen already does not take away what was typed.
    let mut panel = sign_in();
    type_in(&mut panel, "annas");
    press(&mut panel, Key::Tab);
    click(&mut panel, Part::Person(0));
    assert_eq!(panel.focus, Some(Part::Field(0)));
    assert_eq!(press(&mut panel, Key::Enter), password(1, "annas"));
}

/// The field that the mouse was holding is gone, because somebody without a
/// password was chosen with the keyboard in the meantime.
#[test]
fn the_mouse_holds_nothing_that_is_gone() {
    let mut panel = sign_in();
    let at = place(&panel, Part::Field(0));
    panel.mouse(at, Press::Down { clicks: 1 }, LATER);
    press(&mut panel, Key::Down);
    assert_eq!(panel.state(), "sign in: Bruno");
    panel.mouse((at.0 + 30, at.1), Press::Move, LATER);
    panel.mouse(at, Press::Up, LATER);
    assert_eq!(panel.state(), "sign in: Bruno");
}

/// With the mouse a part of what was typed can be marked, and typed anew.
#[test]
fn the_field_is_one_like_any_other() {
    let mut panel = sign_in();
    type_in(&mut panel, "abc");
    let area = panel.layout().iter().find(|item| item.part == Some(Part::Field(0))).unwrap().area;
    let y = area.y + 5;
    panel.mouse((area.right() - 2, y), Press::Down { clicks: 1 }, LATER);
    panel.mouse((area.x + 1, y), Press::Move, LATER);
    panel.mouse((area.x + 1, y), Press::Up, LATER);
    assert_eq!(enter(&mut panel, "x"), password(1, "x"));
}

#[test]
fn whoever_is_typing_when_a_question_comes_answers_nothing() {
    // One key is the answer here, so not a single one may be too fast.
    let mut panel = Panel::new(permission(), SCREEN, 1000);
    let blank = Key::Character(' ');
    for (at, key) in [(1010, Key::Enter), (1200, blank), (1400, Key::Tab), (1800, Key::Escape), (2200, Key::Enter)] {
        assert_eq!(panel.key(&event(key, false), at), Step::Nothing, "{at}");
    }
    assert_eq!(panel.focus, Some(Part::Button(Button::Refuse)));
    assert_eq!(panel.key(&event(Key::Enter, false), 2700), Step::Answered(Answer::No));

    let mut panel = Panel::new(permission(), SCREEN, 1000);
    let allow = place(&panel, Part::Button(Button::Allow));
    panel.mouse(allow, Press::Down { clicks: 1 }, 1499);
    assert_eq!(panel.mouse(allow, Press::Up, 1600), Step::Nothing);
    panel.mouse(allow, Press::Down { clicks: 1 }, 1700);
    assert_eq!(panel.mouse(allow, Press::Up, 1701), Step::Answered(Answer::Yes));

    // Where there is a field, only a password is an answer. It can be typed at
    // once.
    let mut panel = Panel::new(elevate(vec![anna()]), SCREEN, 1000);
    assert_eq!(panel.key(&event(Key::Escape, false), 1100), Step::Nothing);
    assert_eq!(panel.key(&event(Key::Character('x'), false), 1200), Step::Redraw);
    assert_eq!(panel.key(&event(Key::Enter, false), 1300), Step::Nothing);
    assert_eq!(panel.key(&event(Key::Enter, false), 1800), password(1, "x"));

    // On a full panel the Enter behind a password is meant, however fast it was typed. Without a field Enter is the
    // button alone.
    let mut panel = Panel::new(Question::Unlock { user: anna() }, SCREEN, 1000);
    assert_eq!(panel.key(&event(Key::Character('x'), false), 1001), Step::Redraw);
    assert_eq!(panel.key(&event(Key::Enter, false), 1002), password(1, "x"));
    let mut panel = Panel::new(Question::SignIn { users: vec![person(2, "Bruno", false)], chosen: 0 }, SCREEN, 1000);
    assert_eq!(panel.key(&event(Key::Enter, false), 1001), Step::Nothing);
    assert_eq!(panel.key(&event(Key::Enter, false), 1501), password(2, ""));
}

/// The panel comes by itself over whatever somebody is doing: the computer is locked after a while, and a program asks
/// when it likes. A click that was on its way is for no button of it, wherever that is.
#[test]
fn no_button_takes_a_click_in_the_first_moment() {
    let without_password = person(2, "Bruno", false);
    for question in [
        Question::SignIn { users: vec![anna(), without_password.clone()], chosen: 0 },
        Question::SignIn { users: vec![without_password.clone()], chosen: 0 },
        Question::Unlock { user: anna() },
        Question::Unlock { user: without_password },
        elevate(vec![anna()]),
        permission(),
        Question::NewPassword { whose: Whose::User("Bruno".into()), old: true },
        Question::Disk { label: "DuffOS".into(), bluetooth_waits: false },
        Question::RecoveryKey,
        Question::users_damaged(),
    ] {
        let parts: Vec<Part> = Panel::new(question.clone(), SCREEN, 1000).layout().iter().filter_map(|item| item.part).collect();
        assert!(!parts.is_empty());
        for part in parts {
            // It went down in that moment, and is let go later: that is no click either.
            for up in [1003, 1000 + MOMENT_MS + 100] {
                let mut panel = Panel::new(question.clone(), SCREEN, 1000);
                let at = place(&panel, part);
                panel.mouse(at, Press::Down { clicks: 1 }, 1000 + MOMENT_MS - 1);
                let step = panel.mouse(at, Press::Up, up);
                assert!(!matches!(step, Step::Answered(_) | Step::NextLayout), "{part:?} of {question:?}: {step:?}");
            }
            // The next one is.
            let mut panel = Panel::new(question.clone(), SCREEN, 1000);
            let at = place(&panel, part);
            panel.mouse(at, Press::Down { clicks: 1 }, 1000 + MOMENT_MS);
            let step = panel.mouse(at, Press::Up, 1001 + MOMENT_MS);
            if matches!(part, Part::Button(Button::Restart | Button::ShutDown)) {
                assert!(matches!(step, Step::Answered(Answer::Restart | Answer::ShutDown)), "{part:?}: {step:?}");
            }
        }
    }
    // Into the field somebody can go at once: that is no answer.
    let mut panel = Panel::new(Question::NewPassword { whose: Whose::User("Bruno".into()), old: true }, SCREEN, 1000);
    panel.mouse(place(&panel, Part::Field(1)), Press::Down { clicks: 1 }, 1001);
    assert_eq!(panel.focus, Some(Part::Field(1)));
}

/// Nor is a key that was on its way for a button, on a panel where a button has the keyboard.
#[test]
fn a_key_that_was_on_its_way_shuts_nothing_down() {
    let mut panel = Panel::new(Question::users_damaged(), SCREEN, 1000);
    assert_eq!(panel.focus, Some(Part::Button(Button::Restart)));
    for (at, key) in [(1001, Key::Enter), (1400, Key::Character(' ')), (1800, Key::Tab), (2200, Key::Enter)] {
        assert_eq!(panel.key(&event(key, false), at), Step::Nothing, "{at}");
    }
    assert_eq!(panel.key(&event(Key::Enter, false), 2700), Step::Answered(Answer::Restart));
    // The Tab key goes from the field to what is beside it at once, and nothing happens there.
    let mut panel = Panel::new(Question::Unlock { user: anna() }, SCREEN, 1000);
    assert_eq!(panel.key(&event(Key::Tab, false), 1001), Step::Redraw);
    assert!(!matches!(panel.focus, Some(Part::Field(_))));
    assert_eq!(panel.key(&event(Key::Enter, false), 1002), Step::Nothing);
}

#[test]
fn a_question_is_refused_by_escape_and_a_full_panel_never() {
    let new = |whose| Question::NewPassword { whose, old: false };
    for question in [permission(), elevate(vec![anna()]), elevate(vec![person(1, "Anna", false)]), new(Whose::Disk)] {
        assert!(!question.is_full());
        let mut panel = asked(question);
        type_in(&mut panel, "x");
        assert_eq!(press(&mut panel, Key::Escape), Step::Answered(Answer::No));
    }
    for question in [
        Question::Unlock { user: anna() },
        Question::Unlock { user: person(1, "Anna", false) },
        Question::Disk { label: "DuffOS".into(), bluetooth_waits: false },
        Question::RecoveryKey,
        Question::users_damaged(),
    ] {
        assert!(question.is_full());
        let mut panel = asked(question);
        type_in(&mut panel, "x");
        assert!(!matches!(press(&mut panel, Key::Escape), Step::Answered(_)));
        assert!(!panel.state().contains("filled"), "it empties the field");
    }
}

/// What has the keyboard first is what changes nothing, and Enter on it does
/// not allow anything.
#[test]
fn the_first_answer_is_no() {
    for question in [permission(), elevate(vec![person(1, "Anna", false)])] {
        assert_eq!(press(&mut asked(question.clone()), Key::Enter), Step::Answered(Answer::No));
        let mut panel = asked(question.clone());
        panel.key(&event(Key::Tab, true), LATER);
        let yes = press(&mut panel, Key::Enter);
        let expected = if question == permission() { Step::Answered(Answer::Yes) } else { password(1, "") };
        assert_eq!(yes, expected);
        assert_eq!(click(&mut asked(question), Part::Button(Button::Allow)), expected);
    }
    assert_eq!(click(&mut asked(permission()), Part::Button(Button::Refuse)), Step::Answered(Answer::No));
    assert_eq!(click(&mut asked(elevate(vec![anna()])), Part::Button(Button::Cancel)), Step::Answered(Answer::No));
}

#[test]
fn whoever_waits_is_told_for_how_long() {
    let mut panel = sign_in();
    type_in(&mut panel, "wrong");
    panel.wrong(LATER + 8000);
    assert!(texts(&panel).contains(&"That is not the password. Wait 8 seconds."), "{:?}", texts(&panel));
    // Typing is no answer, and nothing is looked up before the time.
    assert_eq!(enter(&mut panel, "right"), Step::Nothing);
    assert_eq!(click(&mut panel, Part::Button(Button::SignIn)), Step::Nothing);
    // It is counted down, once a second.
    assert_eq!(panel.tick(LATER + 500), Step::Nothing);
    assert_eq!(panel.tick(LATER + 1000), Step::Redraw);
    assert_eq!(panel.state(), "sign in: Anna, field filled, 7 s to wait");
    panel.tick(LATER + 7001);
    assert!(texts(&panel).contains(&"Wait 1 second."));
    assert_eq!(panel.key(&event(Key::Enter, false), LATER + 7999), Step::Nothing);
    assert_eq!(panel.tick(LATER + 8000), Step::Redraw);
    assert_eq!(panel.key(&event(Key::Enter, false), LATER + 8000), password(1, "right"));
}

#[test]
fn everybody_waits_for_himself() {
    let mut panel = sign_in();
    panel.wait(5, LATER + 60_000);
    assert_eq!(enter(&mut panel, "x"), password(1, "x"));
    press(&mut panel, Key::Up);
    assert_eq!(panel.state(), "sign in: Eve, field empty, 60 s to wait");
    assert_eq!(enter(&mut panel, "x"), Step::Nothing);
    // Nobody is locked in: the computer can be switched off, and others get in.
    assert_eq!(click(&mut panel, Part::Button(Button::ShutDown)), Step::Answered(Answer::ShutDown));
    assert_eq!(click(&mut panel, Part::Person(1)), password(2, ""));
    // For a disk it is the same.
    let mut panel = asked(Question::Disk { label: String::new(), bluetooth_waits: false });
    panel.wait(0, LATER + 4000);
    assert_eq!(enter(&mut panel, "x"), Step::Nothing);
    assert_eq!(click(&mut panel, Part::Button(Button::RecoveryKey)), Step::Answered(Answer::UseRecoveryKey));
}

#[test]
fn a_locked_computer_can_be_given_to_somebody_else() {
    let mut panel = asked(Question::Unlock { user: anna() });
    assert_eq!(panel.state(), "locked: Anna, field empty");
    assert_eq!(click(&mut panel, Part::Button(Button::ChangeUser)), Step::Answered(Answer::OtherUser));
    panel.say_unsaved("Notepad");
    assert_eq!(panel.state(), "locked: Anna, field empty; \"Anna has unsaved work in Notepad. Only Anna can unlock.\"");
    assert_eq!(enter(&mut panel, "x"), password(1, "x"));
    // Also where there is no field to say it under.
    let mut panel = asked(Question::Unlock { user: person(1, "Anna", false) });
    assert!(texts(&panel).iter().all(|text| !text.contains("unsaved")));
    panel.say_unsaved("Notepad");
    assert!(texts(&panel).iter().any(|text| text.contains("unsaved work in Notepad")));
    assert_eq!(press(&mut panel, Key::Enter), password(1, ""));
}

fn new_password(whose: Whose, old: bool) -> Panel {
    asked(Question::NewPassword { whose, old })
}

fn answer(old: Option<&str>, new: &str) -> Step {
    let secret = |text: &str| Secret(Zeroizing::new(text.into()));
    Step::Answered(Answer::NewPassword { old: old.map(secret), new: secret(new) })
}

#[test]
fn a_new_password_is_typed_twice() {
    let mut panel = new_password(Whose::User("Anna".into()), true);
    assert!(texts(&panel).contains(&"Without a password, everybody can sign in as Anna."));
    type_in(&mut panel, "old");
    assert_eq!(press(&mut panel, Key::Enter), Step::Redraw);
    type_in(&mut panel, "secret");
    assert!(texts(&panel).contains(&"Short passwords are easy to guess."));
    type_in(&mut panel, " x");
    assert!(!texts(&panel).contains(&"Short passwords are easy to guess."));
    press(&mut panel, Key::Enter);
    assert_eq!(enter(&mut panel, "secret y"), Step::Redraw);
    assert_eq!(
        panel.state(),
        "new password: Anna, field filled, field filled, field empty; \"The two passwords are not the same.\""
    );
    assert_eq!(enter(&mut panel, "secret x"), answer(Some("old"), "secret x"));
    // The present one was wrong: that is the one to type again.
    panel.wrong(0);
    assert_eq!((panel.focus, panel.fields[0].is_empty()), (Some(Part::Field(0)), true));

    // The present one is asked for before anything else.
    let mut panel = new_password(Whose::User("Anna".into()), true);
    assert_eq!(click(&mut panel, Part::Button(Button::Ok)), Step::Redraw);
    assert!(panel.state().ends_with("\"Type the present password first.\""));
    // Whoever has none has nothing to type there.
    let mut panel = new_password(Whose::User("Bruno".into()), false);
    type_in(&mut panel, "a");
    press(&mut panel, Key::Tab);
    assert_eq!(enter(&mut panel, "a"), answer(None, "a"));
}

#[test]
fn a_user_can_do_without_a_password_and_a_disk_cannot() {
    let mut panel = new_password(Whose::User("Bruno".into()), false);
    assert_eq!(click(&mut panel, Part::Button(Button::Ok)), answer(None, ""));
    let mut panel = new_password(Whose::Disk, false);
    assert!(texts(&panel).iter().all(|text| !text.contains("Without a password")));
    assert_eq!(click(&mut panel, Part::Button(Button::Ok)), Step::Redraw);
    assert!(panel.state().ends_with("\"An encrypted disk needs a password.\""));
}

#[test]
fn a_recovery_key_is_shown_as_it_is_written_down() {
    assert_eq!(arrange::in_groups("").as_str(), "");
    assert_eq!(arrange::in_groups("7h2kq").as_str(), "7H2KQ");
    assert_eq!(arrange::in_groups(" 7h2kq-m4x 9tb-").as_str(), "7H2KQ-M4X9T-B");
    let mut panel = asked(Question::RecoveryKey);
    assert!(panel.layout().iter().any(|item| item.what == What::Typed));
    assert_eq!(enter(&mut panel, "7h2kq m4x9t"), password(0, "7h2kq m4x9t"));
    panel.wrong(0);
    assert_eq!(panel.state(), "recovery key, field empty; \"That is not the recovery key.\"");
    assert_eq!(click(&mut panel, Part::Button(Button::Password)), Step::Answered(Answer::UsePassword));
}

#[test]
fn a_volume_is_opened_or_left_alone() {
    let mut panel = asked(volume(false));
    assert_eq!(panel.state(), "volume: STICK, field empty");
    // It is no panel of its own: whoever does not want this has his windows behind it.
    assert_eq!((panel.question().is_full(), press(&mut panel, Key::Escape)), (false, Step::Answered(Answer::No)));
    assert_eq!(click(&mut panel, Part::Button(Button::Cancel)), Step::Answered(Answer::No));
    assert_eq!(enter(&mut panel, "secret"), password(0, "secret"));
    panel.wrong(LATER + 2000);
    assert_eq!(panel.state(), "volume: STICK, field empty, 2 s to wait; \"That is not the password.\"");
    assert_eq!(click(&mut panel, Part::Button(Button::RecoveryKey)), Step::Answered(Answer::UseRecoveryKey));

    let mut panel = asked(volume(true));
    assert!(panel.layout().iter().any(|item| item.what == What::Typed));
    assert_eq!(press(&mut panel, Key::Enter), Step::Redraw);
    assert_eq!(panel.state(), "volume: STICK, recovery key, field empty; \"Type the recovery key first.\"");
    assert_eq!(enter(&mut panel, "7h2kq m4x9t"), password(0, "7h2kq m4x9t"));
    assert_eq!(click(&mut panel, Part::Button(Button::Password)), Step::Answered(Answer::UsePassword));
}

/// What opens the disk is changed over the desktop, by somebody who knows what opens it now.
#[test]
fn what_opens_a_disk_is_changed_with_what_opens_it_now() {
    let mut panel = new_password(Whose::Disk, true);
    assert_eq!(panel.state(), "new password: the disk, field empty, field empty, field empty");
    // The sentences are longer than a line.
    let says = |panel: &Panel, words: &str| texts(panel).join(" ").contains(words);
    assert!(says(&panel, "The disk asks for it whenever the computer is switched on."));
    assert!(says(&panel, "Present password, or the recovery key"));
    // Of a user the same field is only about his password.
    let of_anna = new_password(Whose::User("Anna".into()), true);
    assert!(says(&of_anna, "Present password") && !says(&of_anna, "recovery key"));
    type_in(&mut panel, "7h2kq m4x9t");
    press(&mut panel, Key::Tab);
    type_in(&mut panel, "secret x");
    press(&mut panel, Key::Tab);
    assert_eq!(enter(&mut panel, "secret x"), answer(Some("7h2kq m4x9t"), "secret x"));

    let mut panel = asked(Question::NewRecoveryKey);
    assert_eq!(panel.state(), "new recovery key, field empty");
    assert!(!panel.question().is_full());
    assert!(says(&panel, "From then on the recovery key there was opens the disk no more."));
    assert_eq!(enter(&mut panel, "secret"), password(0, "secret"));
    panel.wrong(LATER + 2000);
    assert_eq!(panel.state(), "new recovery key, field empty, 2 s to wait; \"That is not the password.\"");
    // Whoever has to wait can leave it, and then nothing is changed.
    assert_eq!(press(&mut panel, Key::Escape), Step::Answered(Answer::No));
    assert_eq!(click(&mut panel, Part::Button(Button::Cancel)), Step::Answered(Answer::No));
}

/// The names of the buttons are longest in Italian. All of them are inside the panel, and none
/// is over another one.
#[test]
fn three_buttons_have_room_beside_each_other() {
    use duffos_gfx::controls::button_rects;
    let panel = asked(volume(false));
    let room = panel.area().w - 40;
    for labels in [["Sblocca", "Usa la chiave di recupero", "Annulla"], ["Sblocca", "Usa la password", "Annulla"]] {
        assert!(button_rects(&labels, room, 0)[0].x >= 0, "{labels:?}");
    }
}

#[test]
fn what_the_keyboard_does_is_told() {
    let mut panel = sign_in();
    assert_eq!((panel.set_layout("IT"), panel.set_layout("IT")), (Step::Redraw, Step::Nothing));
    assert_eq!((panel.set_time("14:05"), panel.set_time("14:05")), (Step::Redraw, Step::Nothing));
    assert!(texts(&panel).contains(&"14:05"));
    assert_eq!((panel.set_caps_lock(true), panel.set_caps_lock(true)), (Step::Redraw, Step::Nothing));
    assert!(texts(&panel).contains(&"Caps Lock is on."));
    // It matters to nobody who types nothing.
    press(&mut panel, Key::Down);
    assert!(!texts(&panel).contains(&"Caps Lock is on."));
}

/// A panel with something said is as large as one without, so nothing jumps
/// away from under the pointer.
#[test]
fn the_buttons_stay_where_they_are() {
    let mut panel = sign_in();
    let before = panel.layout().iter().filter(|item| item.part.is_some()).cloned().collect::<Vec<_>>();
    let same = |panel: &Panel| {
        let now = panel.layout().iter().filter(|item| item.part.is_some()).cloned().collect::<Vec<_>>();
        assert_eq!(now, before);
    };
    panel.set_caps_lock(true);
    same(&panel);
    type_in(&mut panel, "a");
    panel.wrong(LATER + 60_000);
    same(&panel);
    panel.busy(true);
    same(&panel);
}

#[test]
fn a_screen_of_another_size_loses_nothing() {
    let mut panel = sign_in();
    type_in(&mut panel, "ab");
    assert_eq!(panel.fit(Rect::new(0, 0, 640, 480)), Step::Redraw);
    assert!(panel.area().right() <= 640);
    assert_eq!(enter(&mut panel, "c"), password(1, "abc"));
}

#[test]
fn the_users_of_the_list_are_the_ones_on_the_panel() {
    let mut users = Users::default();
    for (name, kind, password) in [
        ("Anna", Kind::Administrator, Password::Hash("$a".into())),
        ("Bruno", Kind::Standard, Password::None),
        ("Eve", Kind::Administrator, Password::Lost),
    ] {
        users.add(New { name: name.into(), kind, picture: 200, password }, |_| false).unwrap();
    }
    let Question::SignIn { users: shown, chosen } = Question::sign_in(&users, Some(2)) else { panic!() };
    let found: Vec<_> = shown.iter().map(|user| (user.number, user.name.as_str(), user.has_password)).collect();
    // A password that was lost is still asked for. Nothing fits it.
    assert_eq!(found, [(1, "Anna", true), (2, "Bruno", false), (3, "Eve", true)]);
    assert_eq!((chosen, shown[0].picture), (1, PEOPLE[0]));
    assert!(matches!(Question::sign_in(&users, Some(9)), Question::SignIn { chosen: 0, .. }));

    let who = |signed_in| match Question::elevate(&users, signed_in, "Settings", "a reason", true) {
        Question::Elevate { who, own, .. } => (who.iter().map(|user| user.number).collect::<Vec<_>>(), own),
        _ => panic!(),
    };
    // An administrator answers for himself, anybody else has to ask one.
    assert_eq!(who(1), (vec![1], true));
    assert_eq!(who(3), (vec![3], true));
    assert_eq!(who(2), (vec![1, 3], false));
}

#[test]
fn no_password_gets_into_a_line_for_the_log() {
    let mut panel = new_password(Whose::User("Anna".into()), true);
    for _ in 0..3 {
        type_in(&mut panel, "topsecret");
        let step = press(&mut panel, Key::Enter);
        assert!(!format!("{step:?} {}", panel.state()).contains("topsecret"));
    }
    let Step::Answered(Answer::NewPassword { new, .. }) = press(&mut panel, Key::Enter) else { panic!() };
    assert_eq!((new.text(), format!("{new:?}")), ("topsecret", "Secret(..)".into()));
    assert!(!format!("{:?}", panel.layout()).contains("topsecret"));
}

/// Whoever allows something reads for how long, if it is for more than this once.
#[test]
fn a_yes_for_one_thing_does_not_say_that_it_holds() {
    let mut users = Users::default();
    let anna = New { name: "Anna".into(), kind: Kind::Administrator, picture: 0, password: Password::None };
    users.add(anna, |_| false).unwrap();
    for holds in [true, false] {
        let panel = asked(Question::elevate(&users, 1, "Settings", "Change the user Bruno", holds));
        let texts = texts(&panel);
        assert!(texts.contains(&"Change the user Bruno"), "{texts:?}");
        assert_eq!(texts.contains(&"Holds until Settings is closed."), holds, "{texts:?}");
    }
}

/// Without anybody who could allow it, nobody does. There is no such list, but a
/// panel that says yes by itself would be the worst answer to one.
#[test]
fn nobody_to_ask_is_no_yes() {
    let nobody = Question::Elevate {
        program: "Settings".into(),
        reason: String::new(),
        who: Vec::new(),
        own: false,
        holds: true,
    };
    for question in [nobody, Question::SignIn { users: Vec::new(), chosen: 0 }] {
        let mut panel = asked(question);
        for button in [Button::Allow, Button::SignIn] {
            if panel.layout().iter().any(|item| item.part == Some(Part::Button(button))) {
                assert!(!matches!(click(&mut panel, Part::Button(button)), Step::Answered(_)), "{button:?}");
            }
        }
    }
}

/// Somebody holds the key down that has opened the question. As long as he does,
/// it answers nothing: a new user would have no password by it.
#[test]
fn a_key_that_is_held_answers_nothing() {
    let mut panel = Panel::new(Question::NewPassword { whose: Whose::User("Bruno".into()), old: false }, SCREEN, 1000);
    for at in (1000..4000).step_by(33) {
        assert_eq!(panel.key(&event(Key::Enter, false), at), Step::Nothing, "{at}");
    }
    assert_eq!(panel.focus, Some(Part::Field(0)));
}

/// Everything that can happen, in an order that chance makes: keys, the mouse and
/// what the kernel says. The keyboard is always somewhere, what is held is there,
/// and only what is on the panel is answered.
#[test]
fn whatever_happens_there_is_an_order_in_it() {
    let users = |count: usize| (0..count).map(|index| person(index as u16 + 1, "Anna", index % 3 != 1)).collect::<Vec<_>>();
    let questions = |chance: &mut Chance| match chance.below(17) {
        0 => Question::SignIn { users: users(1 + chance.below(16)), chosen: chance.below(20) },
        1 => Question::Unlock { user: users(2).remove(chance.below(2)) },
        2 => Question::Elevate {
            program: "a".into(),
            reason: "b".into(),
            who: users(1 + chance.below(16)),
            own: false,
            holds: chance.below(2) == 0,
        },
        3 => elevate(users(2).split_off(chance.below(2)).into_iter().take(1).collect()),
        4 => permission(),
        5 => Question::NewPassword { whose: Whose::User("Anna".into()), old: chance.below(2) == 0 },
        6 => Question::Disk { label: "DuffOS".into(), bluetooth_waits: chance.below(2) == 0 },
        7 => Question::RecoveryKey,
        8 => volume(chance.below(2) == 0),
        9 => Question::NewRecoveryKey,
        10 => Question::NewPassword { whose: Whose::Disk, old: chance.below(2) == 0 },
        11 => to("api.chat.com", [None, Some("192.168.1.1")][chance.below(2)], Some(443)),
        12 => server("255.255.255.255", None),
        13 => entrance(),
        14 => network(),
        15 => screen_size(1_000_000),
        _ => Question::users_damaged(),
    };
    const KEYS: [Key; 14] = [
        Key::Enter, Key::Escape, Key::Tab, Key::Up, Key::Down, Key::Left, Key::Right, Key::Home, Key::End, Key::Backspace,
        Key::Delete, Key::Character(' '), Key::Character('a'), Key::Character('\u{e9}'),
    ];
    let mut chance = Chance::new(97);
    let mut answers = 0;
    for _ in 0..400 {
        let question = questions(&mut chance);
        let mut now = chance.below(5000) as u64;
        let mut panel = Panel::new(question, SCREEN, now);
        for _ in 0..80 {
            now += chance.below(400) as u64;
            let at = match chance.below(3) {
                0 => (chance.below(900) as i32 - 50, chance.below(700) as i32 - 50),
                _ => {
                    let area = panel.layout()[chance.below(panel.layout().len())].area;
                    (area.x + chance.below(area.w.max(1) as usize) as i32, area.y + chance.below(area.h.max(1) as usize) as i32)
                }
            };
            let step = match chance.below(16) {
                0..=6 => panel.key(&event(*chance.one_of(&KEYS), chance.below(4) == 0), now),
                7 | 8 => panel.mouse(at, Press::Move, now),
                9 | 10 => panel.mouse(at, Press::Down { clicks: 1 + chance.below(3) as u8 }, now),
                11 | 12 => panel.mouse(at, Press::Up, now),
                13 => {
                    panel.set_caps_lock(chance.below(2) == 0);
                    panel.set_layout(if chance.below(2) == 0 { "IT" } else { "" });
                    panel.tick(now)
                }
                14 => panel.busy(chance.below(3) == 0),
                _ => match chance.below(3) {
                    0 => panel.wrong(now + chance.below(3000) as u64),
                    1 => panel.fit(Rect::new(0, 0, 640 + chance.below(600) as i32, 480 + chance.below(400) as i32)),
                    _ => panel.say_unsaved("Notepad"),
                },
            };
            let focus = panel.focus.unwrap();
            assert!(panel.stops().contains(&focus), "{focus:?} in {:?}", panel.question);
            for (index, field) in panel.fields.iter().enumerate() {
                assert_eq!(field.is_focused(), focus == Part::Field(index));
            }
            let has = |button| panel.layout().iter().any(|item| item.part == Some(Part::Button(button)));
            let Step::Answered(answer) = step else { continue };
            answers += 1;
            let can_answer = !panel.busy && panel.wait_left() == 0;
            assert!(match &answer {
                Answer::Password { user, text } => {
                    let person = panel.person();
                    let has_password = person.is_none_or(|person| person.has_password);
                    can_answer && *user == person.map_or(0, |person| person.number) && text.text().is_empty() != has_password
                }
                Answer::NewPassword { old, .. } => can_answer && old.is_some() == (panel.fields.len() == 3),
                Answer::Yes => matches!(panel.question, Question::Permission { .. } | Question::Network { .. } | Question::ScreenSize { .. }),
                Answer::No => !panel.question.is_full() && !panel.question.is_about_reach(),
                Answer::Reach { for_now, .. } => panel.question.is_about_reach() && *for_now == panel.for_now,
                Answer::Restart => has(Button::Restart),
                Answer::ShutDown => has(Button::ShutDown),
                Answer::UseRecoveryKey => has(Button::RecoveryKey),
                Answer::UsePassword => has(Button::Password),
                Answer::OtherUser => has(Button::ChangeUser),
            }, "{answer:?} to {:?}", panel.question);
        }
    }
    assert!(answers > 1000, "{answers}");
}

#[test]
fn what_came_of_an_answer_is_told() {
    let mut panel = sign_in();
    panel.set_layout("IT");
    panel.set_time("14:05");
    panel.set_caps_lock(true);
    enter(&mut panel, "password");
    panel.busy(true);
    assert_eq!(panel.judged(Verdict::Wrong { until_ms: LATER + 3000 }), Step::Redraw);
    assert_eq!(panel.state(), "sign in: Anna, field empty, 3 s to wait; \"That is not the password.\"");
    panel.judged(Verdict::Say("Try again.".into()));
    assert!(panel.state().ends_with("\"Try again.\""));
    assert_eq!(panel.judged(Verdict::Taken), Step::Nothing);

    let mut panel = asked(Question::Unlock { user: anna() });
    panel.judged(Verdict::Unsaved("Notepad".into()));
    assert!(panel.state().ends_with("\"Anna has unsaved work in Notepad. Only Anna can unlock.\""));
}

/// Whoever has only a keyboard by Bluetooth types, and nothing comes: he is told why, and nobody else is
/// bothered with it.
#[test]
fn the_disk_says_which_keyboard_works() {
    for bluetooth_waits in [true, false] {
        let panel = asked(Question::Disk { label: "DuffOS".into(), bluetooth_waits });
        let words = texts(&panel).join(" ");
        assert_eq!(words.contains("A Bluetooth keyboard does not work here yet."), bluetooth_waits, "{words}");
        assert_eq!(panel.state(), "disk: DuffOS, field empty");
    }
}

#[test]
fn another_question_takes_the_place_of_the_one_before() {
    let mut panel = asked(Question::Disk { label: "DuffOS".into(), bluetooth_waits: false });
    panel.set_layout("IT");
    panel.set_time("14:05");
    panel.wait(0, LATER + 5000);
    type_in(&mut panel, "something");
    panel.busy(true);
    assert_eq!(panel.judged(Verdict::Ask(Question::RecoveryKey)), Step::Redraw);
    // Nothing is left of what was typed, and whoever has to wait still has to.
    assert_eq!(panel.state(), "recovery key, field empty, 5 s to wait");
    let words = texts(&panel).join(" ");
    assert!(words.contains("14:05"), "{words}");
    assert_eq!(panel.layout, "IT");
    // Somebody who is typing when a question comes in the place of a full panel has not
    // answered it.
    panel.judged(Verdict::Ask(permission()));
    assert_eq!(press(&mut panel, Key::Escape), Step::Nothing);
}

#[test]
fn a_command_of_the_desktop_is_none_of_the_panel() {
    let with = |key: Key, ctrl: bool, alt: bool| KeyEvent {
        modifiers: Modifiers { shift: false, ctrl, alt },
        ..event(key, false)
    };
    let mut panel = asked(elevate(vec![anna()]));
    type_in(&mut panel, "password");
    // Ctrl+Esc, Ctrl+Shift+Esc, Alt+Esc, Alt+Tab, Alt+F4, Ctrl+Enter, Alt+A, Ctrl+Alt+D.
    for (key, ctrl, alt) in [
        (Key::Escape, true, false),
        (Key::Escape, false, true),
        (Key::Tab, false, true),
        (Key::Function(4), false, true),
        (Key::Enter, true, false),
        (Key::Character('a'), false, true),
        (Key::Character('d'), true, true),
    ] {
        assert_eq!(panel.key(&with(key, ctrl, alt), LATER), Step::Nothing, "{key:?}");
    }
    // What a field has of its own: everything is chosen, and what is typed takes its place.
    assert_eq!(panel.key(&with(Key::Character('a'), true, false), LATER), Step::Redraw);
    type_in(&mut panel, "x");
    assert_eq!(press(&mut panel, Key::Enter), password(1, "x"));
}

/// What the user is asked about a server, and what each button and each key says to it.
#[test]
fn a_server_is_allowed_as_far_as_the_user_says() {
    for (question, this, all) in [
        (server("api.chat.com", Some(443)), Button::ThisServer, Button::AllServers),
        (server("203.0.113.7", None), Button::ThisServer, Button::AllServers),
        (to("printer.example", Some("192.168.1.20"), Some(631)), Button::ThisDevice, Button::AllDevices),
        (server("192.168.1.20", Some(631)), Button::ThisDevice, Button::AllDevices),
        (server("255.255.255.255", Some(1900)), Button::ThisAddress, Button::AllDevices),
        (server("192.168.1.255", Some(137)), Button::ThisAddress, Button::AllDevices),
        (entrance(), Button::FromHome, Button::FromAnywhere),
    ] {
        assert!(!question.is_full());
        let new = || asked(question.clone());
        for (button, choice) in [(this, Choice::This), (all, Choice::All), (Button::No, Choice::No)] {
            assert_eq!(click(&mut new(), Part::Button(button)), reach(choice, false), "{button:?}");
        }
        // Enter and Escape are a no, as long as the user has gone nowhere else.
        for key in [Key::Enter, Key::Escape, Key::Character(' ')] {
            assert_eq!(press(&mut new(), key), reach(Choice::No, false), "{key:?}");
        }
        // The box comes before the buttons. The blank ticks it, and it is part of whatever is answered then.
        let mut panel = new();
        press(&mut panel, Key::Tab);
        assert_eq!(panel.focus, Some(Part::Tick));
        assert_eq!(press(&mut panel, Key::Enter), reach(Choice::No, false));
        for ticked in [true, false, true] {
            assert_eq!(press(&mut panel, Key::Character(' ')), Step::Redraw);
            assert_eq!((panel.for_now, panel.state().ends_with(", until it ends")), (ticked, ticked));
        }
        assert_eq!(press(&mut panel, Key::Enter), reach(Choice::No, true));
        assert_eq!(press(&mut panel, Key::Escape), reach(Choice::No, true));
        press(&mut panel, Key::Right);
        assert_eq!(press(&mut panel, Key::Enter), reach(Choice::This, true));
        press(&mut panel, Key::Down);
        assert_eq!(press(&mut panel, Key::Enter), reach(Choice::All, true));
        press(&mut panel, Key::Left);
        press(&mut panel, Key::Up);
        assert_eq!(panel.focus, Some(Part::Tick));
        assert_eq!(click(&mut panel, Part::Tick), Step::Redraw);
        assert_eq!(click(&mut panel, Part::Button(this)), reach(Choice::This, false));
    }
}

/// Somebody types, or clicks, when the question comes: he has neither answered it nor ticked anything.
#[test]
fn a_question_about_a_server_takes_nothing_at_once() {
    let mut panel = Panel::new(server("api.chat.com", Some(443)), SCREEN, 1000);
    for part in [Part::Tick, Part::Button(Button::AllServers)] {
        let at = place(&panel, part);
        panel.mouse(at, Press::Down { clicks: 1 }, 1000 + MOMENT_MS - 1);
        assert_eq!(panel.mouse(at, Press::Up, 1000 + MOMENT_MS), Step::Nothing);
    }
    assert!(!panel.for_now);
    for key in [Key::Escape, Key::Enter, Key::Character(' '), Key::Tab] {
        assert_eq!(panel.key(&event(key, false), 1100), Step::Nothing);
    }
    assert_eq!(panel.focus, Some(Part::Button(Button::No)));
}

#[test]
fn a_network_is_public_unless_somebody_says_otherwise() {
    assert_eq!(press(&mut asked(network()), Key::Enter), Step::Answered(Answer::No));
    assert_eq!(press(&mut asked(network()), Key::Escape), Step::Answered(Answer::No));
    assert_eq!(click(&mut asked(network()), Part::Button(Button::Public)), Step::Answered(Answer::No));
    assert_eq!(click(&mut asked(network()), Part::Button(Button::AtHome)), Step::Answered(Answer::Yes));
    assert_eq!(asked(network()).state(), "network: 10.0.2.0/24");
}

/// The user reads where it goes, and by which name it was called.
#[test]
fn the_panel_says_whose_server_it_is() {
    let words = |question| texts(&asked(question)).join(" ");
    let shown = words(server("API.Chat.com.", Some(443)));
    assert!(shown.starts_with("Chat wants to connect to api.chat.com Port 443 (web, encrypted) It was started from"), "{shown}");
    let shown = words(to("api.chat.com", Some("203.0.113.7"), Some(80)));
    assert!(!shown.contains("203.0.113.7"), "{shown}");
    let shown = words(to("evil.example", Some("192.168.1.1"), Some(80)));
    assert!(shown.contains("evil.example Port 80 (web) This name leads to a device in your own network: 192.168.1.1."), "{shown}");
    let shown = words(to("203.0.113.7", Some("203.0.113.7"), Some(80)));
    assert!(shown.contains("The program has not said the name of the server."), "{shown}");
    // One address that is that of everybody at home, by its number and by a name.
    for question in [server("192.168.1.255", Some(137)), to("all.example", Some("192.168.1.255"), Some(137))] {
        let shown = words(question);
        assert!(shown.contains("All devices in your own network hear what is sent there.") && !shown.contains("a device in"), "{shown}");
    }
    // Whatever stands in front, the end of the name is there, which says whose it is.
    let long = format!("api.chat.com.{}evil.example", "a-long-part.".repeat(18));
    let panel = asked(server(&long, Some(443)));
    let name = texts(&panel).into_iter().find(|text| text.starts_with("api.chat.com")).unwrap();
    assert!(name.ends_with("a-long-part.evil.example") && name.contains("..."), "{name}");
    assert_eq!(texts(&panel).iter().filter(|text| text.contains("evil")).count(), 1);
}

/// Two programs can have to do with it. The question names both, and says whom the answer is for.
#[test]
fn the_panel_names_the_one_who_has_started_it() {
    for (other, names, state) in [
        (None, "Chat wants to", "way in: Chat at 5000/TCP"),
        (Some(Other::Started("curl".into())), "curl, started by Chat, wants to", "way in: curl started by Chat at 5000/TCP"),
        (Some(Other::Starter("Notepad".into())), "Chat, started by Notepad, wants to", "way in: Chat started by Notepad at 5000/TCP"),
    ] {
        let is_two = other.is_some();
        let panel = asked(Question::Entrance { by: chat(other), port: 5000, protocol: Protocol::Tcp });
        assert_eq!(panel.state(), state);
        let words = texts(&panel).join(" ");
        assert!(words.starts_with(names), "{words}");
        assert_eq!(words.contains("The answer is for Chat."), is_two, "{words}");
    }
    let panel = asked(to("nas.example", Some("192.168.1.20"), None));
    assert_eq!(panel.state(), "server: Chat to nas.example = 192.168.1.20, any port, at home");
}

/// A program can name its servers. They stand below the network, and none of them is allowed that does not.
#[test]
fn the_servers_of_a_note_are_part_of_the_question() {
    let with = |line: &str, asks: &str| {
        let Question::Permission { program, icon, file, maker, .. } = permission() else { unreachable!() };
        let servers = Reaches::read(Some(line)).first(MOST_SERVERS);
        asked(Question::Permission { program, icon, file, maker, asks: Asks::read(asks), servers })
    };
    let panel = with("api.chat.com:443, *.chat.com", "network, usb");
    assert_eq!(panel.state(), "permission: knock (network, usb; api.chat.com:443, *.chat.com)");
    let texts = texts(&panel);
    let at = texts.iter().position(|text| *text == "use the network").unwrap();
    assert_eq!(texts[at + 1], "and to connect to api.chat.com:443, *.chat.com");
    let many = (0..10).map(|number| format!("a{number}.example")).collect::<Vec<_>>().join(", ");
    let panel = with(&many, "network");
    let words = self::texts(&panel).join(" ");
    let count = (0..10).filter(|number| words.contains(&format!("a{number}.example"))).count();
    assert_eq!(count, MOST_SERVERS, "{words}");
}

#[test]
fn a_size_of_the_screen_stays_only_if_somebody_says_so() {
    let panel = || asked(screen_size(LATER + TRIAL));
    assert!(!panel().question().is_full());
    assert_eq!(panel().state(), "screen size: 1920x1080");
    // The keyboard is on the answer with which nothing has changed.
    assert_eq!(press(&mut panel(), Key::Enter), Step::Answered(Answer::No));
    assert_eq!(press(&mut panel(), Key::Escape), Step::Answered(Answer::No));
    assert_eq!(click(&mut panel(), Part::Button(Button::GoBack)), Step::Answered(Answer::No));
    assert_eq!(click(&mut panel(), Part::Button(Button::Keep)), Step::Answered(Answer::Yes));
    let mut by_keys = panel();
    assert_eq!(press(&mut by_keys, Key::Tab), Step::Redraw);
    assert_eq!(press(&mut by_keys, Key::Enter), Step::Answered(Answer::Yes));
}

#[test]
fn without_an_answer_the_old_size_comes_back() {
    let mut panel = Panel::new(screen_size(TRIAL), SCREEN, 0);
    let left = |panel: &Panel| texts(panel).into_iter().find(|text| text.starts_with("In ")).unwrap().to_string();
    assert!(left(&panel).starts_with("In 15 seconds"));
    assert_eq!(panel.tick(900), Step::Nothing);
    assert_eq!(panel.tick(1000), Step::Redraw);
    assert!(left(&panel).starts_with("In 14 seconds"));
    assert_eq!(panel.tick(1500), Step::Nothing);
    assert_eq!(panel.tick(14_000), Step::Redraw);
    assert!(left(&panel).starts_with("In 1 second it"));
    assert_eq!(panel.tick(14_999), Step::Nothing);
    assert_eq!(panel.tick(15_000), Step::Answered(Answer::No));
    // Also if nobody has asked for the time for long.
    assert_eq!(Panel::new(screen_size(TRIAL), SCREEN, 0).tick(60_000), Step::Answered(Answer::No));
    // What was typed when the panel came has kept no size.
    let mut early = Panel::new(screen_size(TRIAL), SCREEN, 0);
    for key in [Key::Tab, Key::Enter, Key::Character(' ')] {
        assert_eq!(early.key(&event(key, false), 100), Step::Nothing);
    }
}
