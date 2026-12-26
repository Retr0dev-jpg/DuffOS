//! Telling the user something in a corner of the screen, for when the window of
//! the program is not in front, or when it has none.
//!
//! What is told stays on the screen for a few seconds, with the name and the
//! picture of the program, and then in a list above the clock until the user
//! clears it. A click on it brings the window of the program to the front; if
//! the program has ended meanwhile, it is started again. What a program without
//! a window has told is only put away by a click, unless the program has said
//! what it is to be started with ([`Notification::argument`]). Somebody who does
//! not want to be disturbed finds it in the list only. So it is for what the user would want
//! to know at that moment or later, and for nothing else: a program that tells
//! too much at once is refused.

use alloc::string::String;

use duffos_abi::{Error, call, notify as abi};

use crate::sys;

/// How much it matters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// Good to know.
    #[default]
    Info,
    /// Something needs attention.
    Warning,
    /// Something is wrong: it stays on the screen until the user has clicked on
    /// it or put it away.
    Problem,
}

/// What the user is told.
#[derive(Clone, Copy, Debug, Default)]
pub struct Notification<'a> {
    /// What happened, in one line, without a full stop.
    pub title: &'a str,
    /// What there is to say about it, in whole sentences: a few lines at most.
    /// It may be empty.
    pub text: &'a str,
    pub kind: Kind,
    /// What the program wants to be told when the user clicks on it: a program
    /// that runs finds it with `Window::asked` after the event `Again`, one that
    /// is started for it has it as its first argument.
    pub argument: Option<&'a str>,
}

/// Tells the user something. Answers the number it can be taken back by.
///
/// [`Error::Busy`] says that this program has told too much of late; it can be
/// tried again some seconds later. Nothing has to be done about it: what is to
/// be known for certain belongs into the window.
pub fn show(notification: &Notification<'_>) -> Result<u32, Error> {
    let words = words(notification.title, notification.text);
    let kind = match notification.kind {
        Kind::Info => abi::INFO,
        Kind::Warning => abi::WARNING,
        Kind::Problem => abi::PROBLEM,
    };
    let (text, text_len) = sys::span(words.as_bytes());
    let (argument, argument_len) = sys::span(notification.argument.unwrap_or("").as_bytes());
    // SAFETY: the kernel only reads the two texts.
    unsafe { sys::ask(call::NOTIFY, [text, text_len, kind, argument, argument_len, 0]) }.map(|number| number as u32)
}

/// Takes back what was told, because it is over or the user has seen it in the
/// window: it goes from the screen and from the list. [`Error::NotFound`] if the
/// user has thrown it away already.
pub fn withdraw(number: u32) -> Result<(), Error> {
    sys::ask_plain(call::NOTIFY_WITHDRAW, [u64::from(number), 0, 0, 0, 0, 0]).map(|_| ())
}

/// Title and text the way they are handed over: the title is the first line.
/// What is too long is cut at the end.
pub(crate) fn words(title: &str, text: &str) -> String {
    let mut words = title.replace('\n', " ");
    if !text.is_empty() {
        words.push('\n');
        words.push_str(text);
    }
    let mut end = words.len().min(abi::MAX_BYTES);
    while !words.is_char_boundary(end) {
        end -= 1;
    }
    words.truncate(end);
    words
}
