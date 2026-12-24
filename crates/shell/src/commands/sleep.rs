//! `sleep`: waits.

use alloc::string::String;

use duffos_lang::{Plain, Word, said, t};

use super::{Command, More, ended};
use crate::decimal::Decimal;
use crate::options::{Options, Told, wrong};
use crate::output::Output;

pub(super) const SLEEP: Command = Command {
    name: "sleep",
    arguments: t!("<seconds>"),
    summary: t!("wait, until Ctrl+C at the longest"),
    more: &[
        More::Text(t!(
            "0.5 is half a second, 5m are five minutes, 2h two hours, 1d is a day. Several times are added up."
        )),
    ],
    run: |_, arguments, output| ended(sleep(arguments, output)),
};

/// How long the command waits before it looks at the keyboard again.
const STEP_MS: u64 = 100;

/// Reads a time, in milliseconds.
fn milliseconds(text: &str) -> Option<u64> {
    let (number, seconds) = match text.char_indices().next_back()? {
        (at, 's') => (&text[..at], 1),
        (at, 'm') => (&text[..at], 60),
        (at, 'h') => (&text[..at], 60 * 60),
        (at, 'd') => (&text[..at], 24 * 60 * 60),
        _ => (text, 1),
    };
    let number = Decimal::parse(number)?;
    let whole = Decimal {
        digits: number.digits.checked_mul(seconds * 1000)?,
        ..number
    };
    whole.with_places(0)?.digits.try_into().ok()
}

fn sleep(arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let mut options = Options::new(arguments, "");
    while options.next(output)?.is_some() {}
    if options.words.is_empty() {
        return Err(wrong(output, &Word(t!("missing time"))));
    }
    let mut total = 0u64;
    for word in options.words {
        let time = milliseconds(word).ok_or_else(|| wrong(output, &said!("\"{word}\" is no time", word = Plain(word))))?;
        total = total.saturating_add(time);
    }
    let start = output.env().now_ms();
    let mut waited = 0;
    while waited < total && !output.stopped() {
        let step = STEP_MS.min(total - waited);
        output.env().wait_ms(step);
        // Every wait can take a little longer than it was to.
        waited = (waited + step).max(output.env().now_ms().saturating_sub(start));
    }
    Ok(())
}
