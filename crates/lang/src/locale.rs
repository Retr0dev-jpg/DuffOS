//! How a language writes dates, times and numbers.

use alloc::borrow::Cow;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::fill::{fill, fits, names};
use crate::lines::{BadLine, Problem, quoted, said};

const KB: u64 = 1024;
const MB: u64 = 1024 * KB;
const GB: u64 = 1024 * MB;

/// What is shown for a day or a month there is not, on a clock that is wrong.
const NONE: &str = "?";

/// What a date can have, in braces.
const PARTS: [&str; 4] = ["day", "month", "year", "weekday"];

/// What a language says: in the program for English, from a file for others.
type Words = Cow<'static, str>;

/// A date and a time, as a clock shows them or a file has them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    pub year: u16,
    /// From 1.
    pub month: u8,
    /// From 1.
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
}

impl Moment {
    /// Number of the day, counted from a Monday long ago.
    fn day_number(&self) -> i64 {
        // Years begin in March here, which puts the leap day at their end.
        let (year, month) = (i64::from(self.year), i64::from(self.month));
        let year = if month <= 2 { year - 1 } else { year };
        let month = (month + 9) % 12;
        let days = year * 365 + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400);
        // The one more makes the number of every Monday a multiple of seven.
        days + (month * 153 + 2) / 5 + i64::from(self.day) + 1
    }

    /// The day of the week, 0 for Monday.
    pub fn weekday(&self) -> usize {
        self.day_number().rem_euclid(7) as usize
    }
}

/// How a language writes dates, times and numbers, and what it is called.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Locale {
    name: Words,
    /// Twelve names, with blanks between them.
    months: Words,
    short_months: Words,
    /// Seven names, from Monday on, as days are counted here.
    days: Words,
    short_days: Words,
    date: Words,
    short_date: Words,
    date_without_year: Words,
    date_with_weekday: Words,
    today: Words,
    yesterday: Words,
    decimal: Words,
    thousands: Words,
    /// 0 for Monday.
    first_day: usize,
    layout: Words,
}

/// English: what the system speaks as long as nobody has chosen anything
/// else, and what a language leaves out.
pub static ENGLISH: Locale = Locale {
    name: Cow::Borrowed("English"),
    months: Cow::Borrowed(
        "January February March April May June July August September October November December",
    ),
    short_months: Cow::Borrowed("Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec"),
    days: Cow::Borrowed("Monday Tuesday Wednesday Thursday Friday Saturday Sunday"),
    short_days: Cow::Borrowed("Mon Tue Wed Thu Fri Sat Sun"),
    date: Cow::Borrowed("{day} {month} {year}"),
    short_date: Cow::Borrowed("{day} {month} {year}"),
    date_without_year: Cow::Borrowed("{day} {month}"),
    date_with_weekday: Cow::Borrowed("{weekday}, {day} {month} {year}"),
    today: Cow::Borrowed("Today"),
    yesterday: Cow::Borrowed("Yesterday"),
    decimal: Cow::Borrowed("."),
    thousands: Cow::Borrowed(","),
    first_day: 0,
    layout: Cow::Borrowed("us"),
};

/// The names of a `language.txt`, which has a line for each.
#[cfg(any(test, feature = "std"))]
pub(crate) const NAMES: [&str; 15] = [
    "name",
    "months",
    "short months",
    "days",
    "short days",
    "date",
    "short date",
    "date without year",
    "date with weekday",
    "today",
    "yesterday",
    "decimal",
    "thousands",
    "first day",
    "layout",
];

/// The names of the months or of the days, if there are as many as there have
/// to be.
fn list(value: String, count: usize) -> Result<Words, Problem> {
    if value.split_whitespace().count() == count { Ok(value.into()) } else { Err(Problem::WordCount) }
}

/// One of them, counted from 0.
fn nth(list: &str, index: usize) -> &str {
    list.split_whitespace().nth(index).unwrap_or(NONE)
}

/// A date in which only parts are asked for that a date has, and every brace
/// belongs to one of them.
fn date(value: String) -> Result<Words, Problem> {
    let asked: Vec<&str> = names(&value).collect();
    let good = asked.iter().all(|name| PARTS.contains(name)) && fits(&value, &asked);
    if good { Ok(value.into()) } else { Err(Problem::UnknownPart) }
}

impl Locale {
    /// Reads a `language.txt`. A line that is wrong or missing leaves what
    /// English has.
    ///
    /// ```text
    /// name = Italiano
    /// # January to December, and Monday to Sunday.
    /// months = gennaio febbraio marzo aprile maggio giugno luglio agosto settembre ottobre novembre dicembre
    /// short months = gen feb mar apr mag giu lug ago set ott nov dic
    /// days = lunedì martedì mercoledì giovedì venerdì sabato domenica
    /// short days = lun mar mer gio ven sab dom
    /// date = {day} {month} {year}
    /// # The same with the short name of the month.
    /// short date = {day} {month} {year}
    /// date without year = {day} {month}
    /// # The long names again.
    /// date with weekday = {weekday} {day} {month} {year}
    /// today = Oggi
    /// yesterday = Ieri
    /// # In quotes, as every value may be.
    /// decimal = ","
    /// thousands = "."
    /// # The first day of a week, 1 for Monday to 7 for Sunday.
    /// first day = 1
    /// # The keyboard that goes with the language.
    /// layout = it
    /// ```
    pub fn parse(text: &str) -> (Self, Vec<BadLine>) {
        let mut bad = Vec::new();
        let locale = Self::read(text, &mut |line| bad.push(line));
        (locale, bad)
    }

    /// The same, with `bad` told of each line that is passed over.
    pub(crate) fn read(text: &str, bad: &mut dyn FnMut(BadLine)) -> Self {
        let mut locale = ENGLISH.clone();
        for (line, said) in said(text) {
            if let Err(problem) = locale.take(said) {
                bad(BadLine { line, problem });
            }
        }
        locale
    }

    /// Takes over what one line says.
    fn take(&mut self, line: &str) -> Result<(), Problem> {
        let (name, value) = line.split_once('=').ok_or(Problem::NoEqualsSign)?;
        let value = value.trim();
        let value = if value.starts_with('"') {
            match quoted(value)? {
                (value, "") => value,
                _ => return Err(Problem::Trailing),
            }
        } else {
            String::from(value)
        };
        if value.is_empty() {
            return Err(Problem::Empty);
        }
        match name.trim() {
            "name" => self.name = value.into(),
            "months" => self.months = list(value, 12)?,
            "short months" => self.short_months = list(value, 12)?,
            "days" => self.days = list(value, 7)?,
            "short days" => self.short_days = list(value, 7)?,
            "date" => self.date = date(value)?,
            "short date" => self.short_date = date(value)?,
            "date without year" => self.date_without_year = date(value)?,
            "date with weekday" => self.date_with_weekday = date(value)?,
            "today" => self.today = value.into(),
            "yesterday" => self.yesterday = value.into(),
            "decimal" => self.decimal = value.into(),
            "thousands" => self.thousands = value.into(),
            "first day" => match value.parse() {
                Ok(day @ 1..=7) => self.first_day = day - 1,
                _ => return Err(Problem::NotADay),
            },
            "layout" => self.layout = value.into(),
            _ => return Err(Problem::UnknownName),
        }
        Ok(())
    }

    /// What the language calls itself: "Italiano".
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The id of the keyboard layout that goes with the language.
    pub fn layout(&self) -> &str {
        &self.layout
    }

    /// The day a week begins with, 0 for Monday.
    pub fn first_day(&self) -> usize {
        self.first_day
    }

    /// The name of a day of the week, 0 for Monday.
    pub fn day_name(&self, weekday: usize) -> &str {
        nth(&self.days, weekday)
    }

    /// Its short name: "Mon".
    pub fn short_day_name(&self, weekday: usize) -> &str {
        nth(&self.short_days, weekday)
    }

    /// The name of a month, 0 for January.
    pub fn month_name(&self, month: usize) -> &str {
        nth(&self.months, month)
    }

    /// Its short name: "Jan".
    pub fn short_month_name(&self, month: usize) -> &str {
        nth(&self.short_months, month)
    }

    fn write(&self, date: &str, months: &str, moment: &Moment) -> String {
        let month = nth(months, usize::from(moment.month).wrapping_sub(1));
        fill(
            date,
            &[
                ("day", &moment.day),
                ("month", &month),
                ("year", &moment.year),
                ("weekday", &self.day_name(moment.weekday())),
            ],
        )
    }

    /// "6 December 2026"
    pub fn date_long(&self, moment: &Moment) -> String {
        self.write(&self.date, &self.months, moment)
    }

    /// "Sunday, 6 December 2026"
    pub fn date_with_weekday(&self, moment: &Moment) -> String {
        self.write(&self.date_with_weekday, &self.months, moment)
    }

    /// "6 Dec 2026"
    pub fn date_short(&self, moment: &Moment) -> String {
        self.write(&self.short_date, &self.short_months, moment)
    }

    /// "12:50"
    pub fn time(&self, moment: &Moment) -> String {
        format!("{:02}:{:02}", moment.hour, moment.minute)
    }

    /// When something was, seen from `now`: "Today 12:50", "Yesterday 08:15",
    /// "6 Dec 12:50", or "6 Dec 2025" for other years.
    pub fn when(&self, moment: &Moment, now: &Moment) -> String {
        let day = match now.day_number() - moment.day_number() {
            0 => String::from(&*self.today),
            1 => String::from(&*self.yesterday),
            _ if moment.year == now.year => self.write(&self.date_without_year, &self.short_months, moment),
            _ => return self.date_short(moment),
        };
        format!("{day} {}", self.time(moment))
    }

    /// A number with one digit behind the point, from its tenths: "1.4".
    pub fn decimal(&self, tenths: u64) -> String {
        format!("{}{}{}", tenths / 10, self.decimal, tenths % 10)
    }

    /// A whole number, its digits in groups of three: "57,654".
    pub fn grouped(&self, number: u64) -> String {
        let digits = format!("{number}");
        let mut grouped = String::new();
        for (index, digit) in digits.chars().enumerate() {
            if index > 0 && (digits.len() - index).is_multiple_of(3) {
                grouped.push_str(&self.thousands);
            }
            grouped.push(digit);
        }
        grouped
    }

    /// The size of a file: "20 KB", "1.4 MB". Parts of a KB count as a whole
    /// one, so that only an empty file is shown as nothing; from a hundred MB
    /// on there is no digit behind the point.
    pub fn size(&self, bytes: u64) -> String {
        self.size_rounded(bytes, Rounded::ToTheNearest)
    }

    /// The room that something needs: written like [`Self::size`], and never less than it is.
    /// Beside [`Self::size_free`] the larger number always reads as the larger one.
    pub fn size_needed(&self, bytes: u64) -> String {
        self.size_rounded(bytes, Rounded::Up)
    }

    /// The room that there is: never more than it is.
    pub fn size_free(&self, bytes: u64) -> String {
        self.size_rounded(bytes, Rounded::Down)
    }

    fn size_rounded(&self, bytes: u64, rounded: Rounded) -> String {
        let (unit, name) = match bytes {
            0..MB => {
                let count = if rounded == Rounded::Down { bytes / KB } else { bytes.div_ceil(KB) };
                return format!("{count} KB");
            }
            MB..GB => (MB, "MB"),
            GB.. => (GB, "GB"),
        };
        let tenths = (bytes / unit) * 10 + rounded.divide(bytes % unit * 10, unit);
        if tenths >= 1000 {
            format!("{} {name}", rounded.divide(tenths, 10))
        } else {
            format!("{} {name}", self.decimal(tenths))
        }
    }
}

/// Where the digits go that a size is not written with.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Rounded {
    ToTheNearest,
    Up,
    Down,
}

impl Rounded {
    fn divide(self, number: u64, by: u64) -> u64 {
        match self {
            Rounded::ToTheNearest => (number + by / 2) / by,
            Rounded::Up => number.div_ceil(by),
            Rounded::Down => number / by,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn at(year: u16, month: u8, day: u8, hour: u8, minute: u8) -> Moment {
        Moment { year, month, day, hour, minute }
    }

    fn italian() -> Locale {
        let (locale, bad) = Locale::parse(include_str!("../../../languages/it/language.txt"));
        assert_eq!(bad, []);
        locale
    }

    /// What the File Explorer, the Clock and the taskbar wrote before there
    /// were languages. The same lines are in the tests of `explorer::words`.
    #[test]
    fn english_is_what_it_was() {
        let english = &ENGLISH;
        for (bytes, shown) in [
            (0, "0 KB"),
            (1, "1 KB"),
            (1024, "1 KB"),
            (1025, "2 KB"),
            (20 * 1024, "20 KB"),
            (57_654, "57 KB"),
            (1024 * 1024 - 1, "1024 KB"),
            (1024 * 1024, "1.0 MB"),
            (1_500_000, "1.4 MB"),
            (99 * 1024 * 1024 + 990_000, "99.9 MB"),
            (250 * 1024 * 1024, "250 MB"),
            (1024 * 1024 * 1024, "1.0 GB"),
            (u64::from(u32::MAX), "4.0 GB"),
            (u64::MAX, "17179869184 GB"),
        ] {
            assert_eq!(english.size(bytes), shown);
        }
        // What is needed is never said to be less than it is, and what is free never to be more.
        for (bytes, needed, free) in [
            (0, "0 KB", "0 KB"),
            (1, "1 KB", "0 KB"),
            (1025, "2 KB", "1 KB"),
            (22_160 * 1024, "21.7 MB", "21.6 MB"),
            (8_984 * 1024, "8.8 MB", "8.7 MB"),
            (100 * 1024 * 1024 + 1, "101 MB", "100 MB"),
            (1536 * 1024 * 1024, "1.5 GB", "1.5 GB"),
        ] {
            assert_eq!((english.size_needed(bytes).as_str(), english.size_free(bytes).as_str()), (needed, free));
        }
        for (number, shown) in [(0, "0"), (999, "999"), (1000, "1,000"), (1_234_567_890, "1,234,567,890")] {
            assert_eq!(english.grouped(number), shown);
        }

        let now = at(2026, 12, 6, 18, 30);
        let when = |moment| english.when(&moment, &now);
        assert_eq!(when(at(2026, 12, 6, 12, 50)), "Today 12:50");
        assert_eq!(when(at(2026, 12, 6, 0, 5)), "Today 00:05");
        assert_eq!(when(at(2026, 12, 5, 23, 59)), "Yesterday 23:59");
        assert_eq!(when(at(2026, 12, 4, 8, 15)), "4 Dec 08:15");
        assert_eq!(when(at(2026, 1, 31, 8, 15)), "31 Jan 08:15");
        assert_eq!(when(at(2025, 12, 6, 12, 50)), "6 Dec 2025");
        assert_eq!(when(at(1980, 1, 1, 0, 0)), "1 Jan 1980");
        // A clock that was ahead once.
        assert_eq!(when(at(2026, 12, 7, 9, 0)), "7 Dec 09:00");
        // Yesterday across the ends of months and years, and a leap day.
        for (moment, now, shown) in [
            (at(2026, 11, 30, 7, 0), at(2026, 12, 1, 7, 0), "Yesterday 07:00"),
            (at(2026, 12, 31, 7, 0), at(2027, 1, 1, 7, 0), "Yesterday 07:00"),
            (at(2028, 2, 29, 7, 0), at(2028, 3, 1, 7, 0), "Yesterday 07:00"),
            (at(2027, 2, 28, 7, 0), at(2027, 3, 1, 7, 0), "Yesterday 07:00"),
            (at(2028, 2, 28, 7, 0), at(2028, 3, 1, 7, 0), "28 Feb 07:00"),
        ] {
            assert_eq!(english.when(&moment, &now), shown);
        }

        let moment = at(2026, 12, 6, 12, 5);
        assert_eq!(english.date_long(&moment), "6 December 2026");
        assert_eq!(english.date_with_weekday(&moment), "Sunday, 6 December 2026");
        assert_eq!(english.date_short(&moment), "6 Dec 2026");
        assert_eq!(english.time(&moment), "12:05");
        assert_eq!(english.date_short(&at(2026, 13, 1, 0, 0)), "1 ? 2026");
        assert_eq!((english.day_name(0), english.short_day_name(6), english.day_name(7)), ("Monday", "Sun", "?"));
        assert_eq!((english.name(), english.layout(), english.first_day()), ("English", "us", 0));
    }

    #[test]
    fn italian_is_read_from_its_file() {
        let italian = italian();
        assert_eq!((italian.name(), italian.layout(), italian.first_day()), ("Italiano", "it", 0));
        let now = at(2026, 12, 22, 9, 5);
        assert_eq!(italian.date_long(&now), "22 dicembre 2026");
        assert_eq!(italian.date_with_weekday(&now), "martedì 22 dicembre 2026");
        assert_eq!(italian.date_short(&now), "22 dic 2026");
        assert_eq!(italian.when(&now, &now), "Oggi 09:05");
        assert_eq!(italian.when(&at(2026, 12, 21, 23, 0), &now), "Ieri 23:00");
        assert_eq!(italian.when(&at(2026, 5, 1, 7, 30), &now), "1 mag 07:30");
        assert_eq!(italian.when(&at(2025, 8, 15, 7, 30), &now), "15 ago 2025");
        assert_eq!((italian.size(1_500_000).as_str(), italian.grouped(57_654).as_str()), ("1,4 MB", "57.654"));
        assert_eq!((italian.day_name(1), italian.short_day_name(3)), ("martedì", "gio"));
    }

    #[test]
    fn every_day_has_the_name_it_has() {
        // Mondays, in years with and without a leap day.
        for (year, month, day) in [(1980, 1, 7), (2000, 2, 28), (2024, 2, 26), (2024, 3, 4), (2026, 12, 21), (2100, 3, 1)] {
            assert_eq!(at(year, month, day, 0, 0).weekday(), 0, "{year}-{month}-{day}");
        }
        // The days that follow each other, over the end of a century.
        let mut before = at(1999, 12, 31, 0, 0).weekday();
        for month in 1..=12 {
            for day in 1..=[31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][month - 1] {
                let weekday = at(2000, month as u8, day, 0, 0).weekday();
                assert_eq!(weekday, (before + 1) % 7, "2000-{month}-{day}");
                before = weekday;
            }
        }
        // Not a date at all.
        assert!(at(0, 0, 0, 0, 0).weekday() < 7);
    }

    #[test]
    fn what_a_language_leaves_out_is_english() {
        let (locale, bad) = Locale::parse("# nothing but a name\nname = \"Deutsch\"\n");
        assert_eq!(bad, []);
        assert_eq!(locale, Locale { name: "Deutsch".into(), ..ENGLISH.clone() });
        assert_eq!(Locale::parse(""), (ENGLISH.clone(), Vec::new()));
    }

    #[test]
    fn a_wrong_line_leaves_what_english_has() {
        for (line, problem) in [
            ("name Italiano", Problem::NoEqualsSign),
            ("name =", Problem::Empty),
            ("name = \"\"", Problem::Empty),
            ("name = \"Italiano", Problem::Unfinished),
            ("decimal = \",\" .", Problem::Trailing),
            ("Name = Italiano", Problem::UnknownName),
            ("short months = gen feb mar", Problem::WordCount),
            ("days = a b c d e f g h", Problem::WordCount),
            ("date = {day}.{number}.{year}", Problem::UnknownPart),
            ("date = {day}. {month {year}", Problem::UnknownPart),
            ("short date = {day }. {month} {year}", Problem::UnknownPart),
            ("first day = 0", Problem::NotADay),
            ("first day = Monday", Problem::NotADay),
        ] {
            assert_eq!(Locale::parse(line), (ENGLISH.clone(), Vec::from([BadLine { line: 1, problem }])), "{line}");
        }
    }

    #[test]
    fn the_names_are_those_a_line_can_have() {
        for name in NAMES {
            let bad = Locale::parse(&format!("{name} = {{else}}")).1;
            assert!(!bad.iter().any(|bad| bad.problem == Problem::UnknownName), "{name}");
        }
    }
}
