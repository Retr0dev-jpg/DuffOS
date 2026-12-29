//! Test builds only: every question there is, with an answer that is known, so that the
//! guard can be tried without users, without rights and without an encrypted disk.
//!
//! `crash guard <which>` of the Command Prompt asks for one of them ([`show`]). In place of
//! somebody who knows a password there is one that is always the right one, and looking at it
//! takes a moment, as it does with a real one.

use alloc::string::String;
use alloc::vec;

use duffos_guard::panel::{Answer, PanelUser, Question, Verdict};

use crate::gui::icons::PEOPLE;
use crate::{apps, task, time};

/// The right password and the right recovery key, written backwards: a scenario looks through
/// the memory for what was typed, and is not to find it here.
const PASSWORD_BACKWARDS: &str = "arbeZ-7-krauQ";
const KEY_BACKWARDS: &str = "9R8Q7P6N5M4K3J2H9G8F7E6D5C4B3A2Z9Y8X7W6V";
/// How long it takes to look at a password.
const LOOKS_MS: u64 = 700;
/// How long somebody waits after a wrong one.
const WAITS_MS: u64 = 5000;

/// The one in the list who has no password.
const WITHOUT_PASSWORD: u16 = 2;

fn anna() -> PanelUser {
    person(1, "Anna")
}

fn person(number: u16, name: &str) -> PanelUser {
    let picture = PEOPLE[usize::from(number) % PEOPLE.len()];
    PanelUser { number, name: String::from(name), picture, has_password: number != WITHOUT_PASSWORD }
}

fn sign_in() -> Question {
    Question::SignIn { users: vec![anna(), person(WITHOUT_PASSWORD, "Bruno"), person(3, "Eve")], chosen: 0 }
}

fn disk() -> Question {
    Question::Disk { label: String::from("DuffOS"), bluetooth_waits: false }
}

/// The question with this number: the order in which the command of the prompt has their
/// names.
#[cfg(feature = "crash-test")]
fn question(which: u64) -> Option<Question> {
    use crate::gui::icons::Icon;
    use duffos_guard::{asks::Asks, panel::Whose, reach::Reaches};
    use duffos_lang::tr;
    let elevate = |who, own| Question::Elevate {
        program: String::from(tr("Settings")),
        reason: String::from("Change the size of the screen"),
        who,
        own,
        holds: true,
    };
    let of_anna = || Whose::User(anna().name);
    Some(match which {
        0 => sign_in(),
        1 => Question::Unlock { user: anna() },
        2 => elevate(vec![anna()], true),
        3 => elevate(vec![anna(), person(3, "Eve")], false),
        4 => Question::Permission {
            program: String::from("knock"),
            icon: Icon::Program,
            file: String::from("/samples/knock.app"),
            maker: None,
            asks: Asks::read("network, network-listen"),
            servers: Reaches::default(),
        },
        5 => Question::NewPassword { whose: of_anna(), old: true },
        6 => Question::NewPassword { whose: of_anna(), old: false },
        7 => Question::NewPassword { whose: Whose::Disk, old: false },
        8 => disk(),
        9 => Question::RecoveryKey,
        10 => Question::users_damaged(),
        _ => return None,
    })
}

/// Whether `typed` is the password.
fn is_password(typed: &str) -> bool {
    typed.chars().rev().eq(PASSWORD_BACKWARDS.chars())
}

/// Whether `typed` is the recovery key, in whatever way it was written.
fn is_key(typed: &str) -> bool {
    let letters = typed.chars().rev().filter(|ch| *ch != '-' && !ch.is_whitespace());
    letters.map(|ch| ch.to_ascii_uppercase()).eq(KEY_BACKWARDS.chars())
}

/// What a kernel would do that knows the passwords. `asks_for_key` says whether it is the recovery key
/// that is asked for at first.
fn judge(mut asks_for_key: bool) -> impl FnMut(&Answer) -> Verdict + Send + 'static {
    move |answer| match answer {
        Answer::UseRecoveryKey => {
            asks_for_key = true;
            Verdict::Ask(Question::RecoveryKey)
        }
        Answer::UsePassword => {
            asks_for_key = false;
            Verdict::Ask(disk())
        }
        Answer::Password { user: WITHOUT_PASSWORD, .. } => Verdict::Taken,
        Answer::Password { text, .. } | Answer::NewPassword { old: Some(text), .. } => {
            task::sleep_ms(LOOKS_MS);
            let is_right = if asks_for_key { is_key(text.text()) } else { is_password(text.text()) };
            if is_right {
                Verdict::Taken
            } else {
                Verdict::Wrong { until_ms: time::uptime_ms() + WAITS_MS }
            }
        }
        Answer::OtherUser => match apps::with_unsaved_work() {
            Some(program) => Verdict::Unsaved(program),
            None => Verdict::Ask(sign_in()),
        },
        _ => Verdict::Taken,
    }
}

/// Asks the question with the number `which`, and returns whether the answer was yes, or a
/// password that is right. The lock is there when this returns, and the answer is yes.
#[cfg(feature = "crash-test")]
pub fn show(process: &crate::user::Process, which: u64) -> Result<u64, duffos_abi::Error> {
    use super::asking::{ask, stand};
    let question = question(which).ok_or(duffos_abi::Error::BadArgument)?;
    let judge = judge(question == Question::RecoveryKey);
    if matches!(question, Question::Unlock { .. }) {
        return if stand("lock", question, judge) { Ok(1) } else { Err(duffos_abi::Error::NoMemory) };
    }
    let is_yes = ask(question, &|| process.is_killed(), judge) != Answer::No;
    super::tell(format_args!("the answer is {}", if is_yes { "yes" } else { "no" }));
    Ok(is_yes.into())
}

/// Asks for the password of a disk before there is a desktop.
#[cfg(feature = "ask-alone")]
pub fn ask_alone(fb: crate::drivers::framebuffer::FramebufferInfo) {
    use crate::klog::log_info;
    use crate::power::{self, Action};
    log_info!("This is a test build that asks for the password of a disk before the desktop starts (feature ask-alone)");
    match super::asking::run_alone(fb, disk(), judge(false)) {
        Answer::Restart => drop(power::request(Action::Reboot)),
        Answer::ShutDown => drop(power::request(Action::PowerOff)),
        _ => log_info!("The question before the desktop has its answer"),
    }
}
