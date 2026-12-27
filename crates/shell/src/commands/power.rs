//! `power`: the battery, the plug, the temperature, what the processors go by, and the
//! brightness of the screen.

use alloc::format;
use alloc::string::String;

use duffos_lang::{Plain, Say, Word, said, shown, t, tr};
use duffos_power::{Battery, Contents, Degrees, Level, MadeBy, Status};

use super::Command;
use crate::output::Output;
use crate::{Outcome, Shell};

/// The width of the first column.
const LABEL: usize = 18;

/// The option that changes the brightness.
const BRIGHTNESS: &str = "brightness";

pub(super) const POWER: Command = Command {
    name: "power",
    arguments: t!("[/brightness <0 to 100>]"),
    summary: t!("show the battery; change the screen's brightness"),
    more: &[],
    run: power,
};

/// Shows one line: `label`, a text that is marked for translation, and what
/// there is to say about it.
fn row(output: &mut Output<'_>, label: &str, value: &dyn Say) {
    output.line(&format!("{label:<LABEL$}{}", shown(value)));
}

fn show(status: &Status, batteries: &[Battery], output: &mut Output<'_>) {
    let source = if status.is_plugged_in || !status.has_battery { t!("the plug") } else { t!("the battery") };
    row(output, tr("Runs from"), &Word(source));
    if status.has_battery {
        row(output, tr("Battery"), &Level(*status));
    }
    for battery in batteries {
        row(output, &battery.name, &said!("{made}: {contents}", made = MadeBy(battery), contents = Contents(battery)));
    }
    if let Some(percent) = status.brightness.filter(|_| status.has_brightness) {
        row(output, tr("Brightness"), &Plain(format!("{percent} %")));
    }
    if let Some(is_closed) = status.lid_closed {
        row(output, tr("Lid"), &Word(if is_closed { t!("closed|lid") } else { t!("open|lid") }));
    }
    match (status.temperature.map(Degrees), status.critical.map(Degrees)) {
        (Some(now), Some(critical)) => row(
            output,
            tr("Temperature"),
            &said!("{now}, too hot from {critical} on", now = now, critical = Plain(critical.whole())),
        ),
        (Some(now), None) => row(output, tr("Temperature"), &now),
        (None, _) => {}
    }
    if let Some(speed) = status.speed {
        row(output, tr("Processor"), &Word(speed.word()));
    }
}

fn power(_: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Outcome {
    let option = |word: &String| word.strip_prefix(['/', '-']).is_some_and(|word| word.eq_ignore_ascii_case(BRIGHTNESS));
    match arguments {
        [] => {
            let (status, batteries) = output.env().power();
            show(&status, &batteries, output);
        }
        [word, percent] if option(word) => match percent.parse().ok().filter(|&percent: &u8| percent <= 100) {
            Some(percent) => match output.env().set_brightness(percent) {
                Ok(()) => {
                    // The screen has a few levels, and is at the nearest of them.
                    let (status, _) = output.env().power();
                    row(output, tr("Brightness"), &Plain(format!("{} %", status.brightness.unwrap_or(percent))));
                }
                Err(reason) => output.failure(&Plain(reason)),
            },
            None => output.usage_error(&said!("\"{text}\" is no number from 0 to 100", text = Plain(percent))),
        },
        [word] if option(word) => output.usage_error(&said!("a number from 0 to 100 is missing")),
        [word, ..] => output.unexpected(word),
    }
    Outcome::Continue
}
