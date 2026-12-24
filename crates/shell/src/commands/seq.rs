//! `seq`: numbers, one after the other.

use alloc::format;
use alloc::string::String;

use duffos_lang::{Plain, Word, said, t};

use super::{Command, More, LINES_PER_CHECK, ended};
use crate::decimal::Decimal;
use crate::options::{Numbers, Options, Told, unexpected, wrong};
use crate::output::Output;

pub(super) const SEQ: Command = Command {
    name: "seq",
    arguments: t!("[-w] [-s <text>] [first [step]] <last>"),
    summary: t!("print the numbers up to the last one"),
    more: &[
        More::Option("-w", t!("all with the same number of digits: 08, 09, 10")),
        More::Option(t!("-s <text>"), t!("put this between them instead of a new line")),
    ],
    run: |_, arguments, output| ended(seq(arguments, output)),
};

fn seq(arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let mut options = Options::with_numbers(arguments, "ws:", Numbers::Words);
    let mut same_width = false;
    let mut between = "\n";
    while let Some((letter, value)) = options.next(output)? {
        match letter {
            'w' => same_width = true,
            _ => between = value,
        }
    }
    let (first, step, last) = match options.words[..] {
        [] => return Err(wrong(output, &Word(t!("missing number")))),
        [last] => ("1", "1", last),
        [first, last] => (first, "1", last),
        [first, step, last] => (first, step, last),
        [_, _, _, extra, ..] => return Err(unexpected(output, extra)),
    };
    let mut numbers = [Decimal { digits: 0, places: 0 }; 3];
    for (number, text) in numbers.iter_mut().zip([first, step, last]) {
        *number = Decimal::parse(text).ok_or_else(|| wrong(output, &said!("\"{text}\" is no number", text = Plain(text))))?;
    }
    // Everything is counted in the smallest unit that stands anywhere.
    let shown = numbers[0].places.max(numbers[1].places);
    let places = shown.max(numbers[2].places);
    let mut digits = [0; 3];
    for (digits, number) in digits.iter_mut().zip(numbers) {
        let scaled = number.with_places(places);
        *digits = scaled.ok_or_else(|| wrong(output, &Word(t!("the numbers are too long"))))?.digits;
    }
    let [first, step, last] = digits;
    if step == 0 {
        return Err(wrong(output, &Word(t!("the step cannot be zero"))));
    }

    let text = |digits: i128| {
        // No digit gets lost: neither the first one nor the step has more.
        let number = Decimal { digits, places }.with_places(shown).unwrap_or(Decimal { digits, places });
        (if digits < 0 { "-" } else { "" }, number.text())
    };
    let length = |digits: i128| {
        let (sign, number) = text(digits);
        sign.len() + number.len()
    };
    let width = if same_width { length(first).max(length(last)) } else { 0 };
    let mut number = first;
    let mut printed = 0;
    while if step > 0 { number <= last } else { number >= last } {
        if printed % LINES_PER_CHECK == 0 && output.stopped() {
            return Ok(());
        }
        let (sign, digits) = text(number);
        let digits_wide = width.saturating_sub(sign.len());
        let before = if printed > 0 { between } else { "" };
        output.text(&format!("{before}{sign}{digits:0>digits_wide$}"));
        printed += 1;
        let Some(next) = number.checked_add(step) else {
            break;
        };
        number = next;
    }
    if printed > 0 {
        output.text("\n");
    }
    Ok(())
}
