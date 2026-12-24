//! `date`: the date and the time.

use alloc::format;
use alloc::string::String;

use duffos_fs::Timestamp;
use duffos_lang::{Plain, Word, locale, said, t};
use duffos_net::time::{Date, Zone};

use super::{Command, More, ended};
use crate::Shell;
use crate::input::PIECE_BYTES;
use crate::options::{Options, Told, failed, unexpected, wrong};
use crate::output::Output;

pub(super) const DATE: Command = Command {
    name: "date",
    arguments: t!("[-u] [-r <file>] [+<form>]"),
    summary: t!("print the date and the time: date +%Y-%m-%d"),
    more: &[
        More::Option("-u", t!("in universal time")),
        More::Option(t!("-r <file>"), t!("when the file was changed")),
        More::Text(t!(
            "In the form: %Y %m %d year, month, day; %H %M %S hour, minute, second; %F and %T the two together; %y \
             the last two digits of the year; %j the day of the year, %V the week; %a %A %b %B names of day and \
             month, short and long; %e and %k day and hour with a blank in front; %I %p hours up to 12, AM or PM; \
             %s seconds since 1970; %z the zone; %n a new line; %% a %."
        )),
        More::Text(t!("A - behind the % leaves out zeros: %-d.")),
    ],
    run: |shell, arguments, output| ended(date(shell, arguments, output)),
};

/// How the date is printed if nobody says how.
const FORM: &str = "%F %T";
const DAY_SECONDS: i64 = 24 * 60 * 60;

/// A moment, as a clock on the wall shows it.
struct Moment {
    date: Date,
    zone: Zone,
    /// Seconds from 1970 to what the clock shows.
    seconds: i64,
}

impl Moment {
    fn new(date: Date, zone: Zone) -> Option<Self> {
        Some(Self {
            date,
            zone,
            seconds: date.to_seconds()?,
        })
    }

    /// The day of the week, from Sunday on.
    fn day_of_week(&self) -> i64 {
        // The first day of 1970 was a Thursday.
        (self.seconds.div_euclid(DAY_SECONDS) + 4).rem_euclid(7)
    }

    /// The day of the year, from zero on.
    fn day_of_year(&self) -> i64 {
        (self.seconds - first_day(self.date.year).unwrap_or(self.seconds)).div_euclid(DAY_SECONDS)
    }

    /// The year and the number of the week by the rule of ISO 8601: a week
    /// begins on Monday, and belongs to the year that has its Thursday.
    fn week(&self) -> (i64, i64) {
        let thursday = self.day_of_year() - (self.day_of_week() + 6) % 7 + 3;
        let year = self.date.year;
        let length = |year: u16| match (first_day(year), year.checked_add(1).and_then(first_day)) {
            (Some(start), Some(end)) => (end - start) / DAY_SECONDS,
            _ => 365,
        };
        if thursday < 0 {
            (year as i64 - 1, (thursday + length(year - 1)) / 7 + 1)
        } else if thursday >= length(year) {
            (year as i64 + 1, 1)
        } else {
            (year as i64, thursday / 7 + 1)
        }
    }

    /// The zone as `+0100`, or with `between` as `+01:00`.
    fn zone(&self, between: &str) -> String {
        let minutes = self.zone.0.unsigned_abs();
        let sign = if self.zone.0 < 0 { '-' } else { '+' };
        format!("{sign}{:02}{between}{:02}", minutes / 60, minutes % 60)
    }

    /// Prints the text for a form, which can be many times as long.
    fn print(&self, form: &str, output: &mut Output<'_>) {
        let mut text = String::new();
        self.write(form, &mut text, &mut |text| {
            if text.len() >= PIECE_BYTES {
                output.text(&core::mem::take(text));
            }
        });
        text.push('\n');
        output.text(&text);
    }

    /// Adds the text for a form. `now_and_then` can take away what is there.
    fn write(&self, form: &str, to: &mut String, now_and_then: &mut dyn FnMut(&mut String)) {
        let date = &self.date;
        let mut signs = form.chars();
        while let Some(sign) = signs.next() {
            now_and_then(to);
            if sign != '%' {
                to.push(sign);
                continue;
            }
            let rest = signs.as_str();
            // What a number is filled up with, if somebody says so.
            let mut fill = None;
            let mut capitals = false;
            let kind = loop {
                match signs.next() {
                    Some('-') => fill = Some(""),
                    Some('_') => fill = Some(" "),
                    Some('0') => fill = Some("0"),
                    Some('^') => capitals = true,
                    kind => break kind,
                }
            };
            let number = |number: i64, width: usize, usual: &str| match fill.unwrap_or(usual) {
                "" => format!("{number}"),
                " " => format!("{number:>width$}"),
                _ => format!("{number:0width$}"),
            };
            let hour = date.hour as i64;
            let hour_of_12 = if hour % 12 == 0 { 12 } else { hour % 12 };
            // Only the names are in the language of the user. A script that
            // looks at the date asks for the numbers.
            let names = locale();
            let day = (self.day_of_week() as usize + 6) % 7;
            let month = date.month as usize - 1;
            let half = if hour < 12 { "AM" } else { "PM" };
            let whole = |form: &str| {
                let mut text = String::new();
                self.write(form, &mut text, &mut |_| {});
                text
            };
            let text = match kind {
                Some('Y') => number(date.year as i64, 4, "0"),
                Some('C') => number(date.year as i64 / 100, 2, "0"),
                Some('y') => number(date.year as i64 % 100, 2, "0"),
                Some('m') => number(date.month as i64, 2, "0"),
                Some('d') => number(date.day as i64, 2, "0"),
                Some('e') => number(date.day as i64, 2, " "),
                Some('H') => number(hour, 2, "0"),
                Some('k') => number(hour, 2, " "),
                Some('I') => number(hour_of_12, 2, "0"),
                Some('l') => number(hour_of_12, 2, " "),
                Some('M') => number(date.minute as i64, 2, "0"),
                Some('S') => number(date.second as i64, 2, "0"),
                Some('j') => number(self.day_of_year() + 1, 3, "0"),
                Some('u') => number((self.day_of_week() + 6) % 7 + 1, 1, "0"),
                Some('w') => number(self.day_of_week(), 1, "0"),
                Some('V') => number(self.week().1, 2, "0"),
                Some('G') => number(self.week().0, 4, "0"),
                Some('g') => number(self.week().0 % 100, 2, "0"),
                Some('U') => number((self.day_of_year() + 7 - self.day_of_week()) / 7, 2, "0"),
                Some('W') => number((self.day_of_year() + 7 - (self.day_of_week() + 6) % 7) / 7, 2, "0"),
                Some('s') => number(self.seconds - self.zone.seconds(), 1, "0"),
                Some('a') => names.short_day_name(day).into(),
                Some('A') => names.day_name(day).into(),
                Some('b' | 'h') => names.short_month_name(month).into(),
                Some('B') => names.month_name(month).into(),
                Some('p') => half.into(),
                Some('P') => half.to_lowercase(),
                Some('F') => whole("%Y-%m-%d"),
                Some('T' | 'X') => whole("%H:%M:%S"),
                Some('R') => whole("%H:%M"),
                Some('D' | 'x') => whole("%m/%d/%y"),
                Some('r') => whole("%I:%M:%S %p"),
                Some('c') => whole("%a %b %e %H:%M:%S %Y"),
                Some('z') => self.zone(""),
                Some('Z') if self.zone == Zone::UTC => "UTC".into(),
                Some('Z') => self.zone(""),
                Some(':') if signs.as_str().starts_with('z') => {
                    signs.next();
                    self.zone(":")
                }
                Some('n') => "\n".into(),
                Some('t') => "\t".into(),
                Some('%') => "%".into(),
                // What means nothing is left as it is.
                _ => {
                    to.push('%');
                    signs = rest.chars();
                    continue;
                }
            };
            if capitals {
                to.push_str(&text.to_uppercase());
            } else {
                to.push_str(&text);
            }
        }
    }
}

/// The seconds from 1970 to the beginning of a year.
fn first_day(year: u16) -> Option<i64> {
    let date = Date {
        year,
        month: 1,
        day: 1,
        ..Date::default()
    };
    date.to_seconds()
}

fn date_of(time: Timestamp) -> Date {
    Date {
        year: time.year,
        month: time.month,
        day: time.day,
        hour: time.hour,
        minute: time.minute,
        second: time.second,
    }
}

fn date(shell: &mut Shell, arguments: &[String], output: &mut Output<'_>) -> Result<(), Told> {
    let mut options = Options::new(arguments, "ur:");
    let mut universal = false;
    let mut file = None;
    while let Some((letter, value)) = options.next(output)? {
        match letter {
            'u' => universal = true,
            _ => file = Some(value),
        }
    }
    let form = match options.words[..] {
        [] => FORM,
        [word] if word.starts_with('+') => &word[1..],
        [word] => return Err(wrong(output, &said!("\"{word}\" is no form: one begins with a \"+\"", word = Plain(word)))),
        [_, extra, ..] => return Err(unexpected(output, extra)),
    };

    let clock = output.env().clock().map(date_of);
    let utc = output.env().utc().and_then(|seconds| i64::try_from(seconds).ok());
    // The zone is what the clock on the wall is ahead of universal time.
    let zone = clock.and_then(|clock| clock.to_seconds()).zip(utc).and_then(|(clock, utc)| Zone::between(clock, utc));
    let zone = zone.unwrap_or_default();
    let time = match file {
        None => clock,
        Some(name) => {
            let entry = shell.resolve(name).and_then(|path| output.env().metadata(&path));
            let entry = entry.map_err(|error| failed(output, name, &error))?;
            Some(entry.modified.map(date_of).ok_or_else(|| failed(output, name, &Word(t!("nobody knows when it was changed"))))?)
        }
    };
    let moment = time.and_then(|time| {
        if !universal {
            return Moment::new(time, zone);
        }
        let seconds = if file.is_none() { utc } else { time.to_seconds().map(|seconds| seconds - zone.seconds()) };
        Moment::new(Date::from_seconds(seconds?)?, Zone::UTC)
    });
    let Some(moment) = moment else {
        output.failure(&Word(t!("the clock of the computer cannot be read")));
        return Err(Told);
    };
    moment.print(form, output);
    Ok(())
}
