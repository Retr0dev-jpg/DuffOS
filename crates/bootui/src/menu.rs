//! A list of which one line is chosen, with the keys of any keyboard.

use duffos_lang::t;

use crate::words::Words;

/// How long the list waits for somebody who has asked for it, before a start like any
/// other goes on, in seconds.
pub const PATIENCE_SECONDS: u32 = 30;
/// The widest a line gets, in letters. The firmware may have more columns, but a line
/// from one end of a wide screen to the other is hard to read.
const WIDEST: usize = 110;
/// The row the title is in. The first one is left free: some screens do not show it.
const TITLE_ROW: usize = 1;
/// The row of the first entry.
const FIRST_ENTRY_ROW: usize = 3;

/// One line of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry<'a> {
    pub name: &'a str,
    /// What choosing it does; can be empty.
    pub about: &'a str,
}

/// A key, as far as the list knows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    /// Home and End.
    First,
    Last,
    Enter,
    /// Any other. It does nothing, but somebody is there.
    Other,
}

/// How a line stands out from the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Plain,
    Bright,
    /// The line that Enter chooses.
    Marked,
}

/// Where the list is shown and the keys come from.
pub trait Console {
    /// How many letters fit into a line.
    fn columns(&self) -> usize;
    fn clear(&mut self);
    /// Writes a line, or the beginning of one, at the left edge of a row.
    fn line(&mut self, row: usize, text: &str, look: Look);
    /// The next key. Waits a second for one at most.
    fn key(&mut self) -> Option<Key>;
}

/// What the list says above and below its entries.
#[derive(Clone, Copy)]
pub struct Frame<'a> {
    pub title: &'a str,
    /// Something the user has to know; can be empty.
    pub notice: &'a str,
    /// Which entry is marked at first.
    pub marked: usize,
    /// How long the list waits for somebody, up to 99 seconds. `None` if nothing goes on
    /// without an answer.
    pub seconds: Option<u32>,
    pub words: Words,
}

/// A line that is put together without a heap.
struct Line {
    bytes: [u8; 4 * WIDEST],
    used: usize,
    letters: usize,
    /// How many letters there is room for.
    room: usize,
}

impl Line {
    fn new(room: usize) -> Self {
        Self {
            bytes: [0; 4 * WIDEST],
            used: 0,
            letters: 0,
            room: room.min(WIDEST),
        }
    }

    /// Adds a text, as much of it as there is room for.
    fn add(mut self, text: &str) -> Self {
        for ch in text.chars().take(self.room - self.letters) {
            self.used += ch.encode_utf8(&mut self.bytes[self.used..]).len();
            self.letters += 1;
        }
        self
    }

    /// Adds blanks up to a column.
    fn fill(mut self, column: usize) -> Self {
        while self.letters < column.min(self.room) {
            self = self.add(" ");
        }
        self
    }

    fn text(&self) -> &str {
        // Whole letters are all that was put there.
        str::from_utf8(&self.bytes[..self.used]).unwrap_or_default()
    }
}

/// Where the parts of the list are.
struct Layout {
    /// How many letters a line has.
    width: usize,
    /// The column where the entries say what they do. `None` if that does not fit
    /// beside the names: then only the marked entry says it, below the list.
    about_column: Option<usize>,
    about_row: usize,
    notice_row: usize,
    keys_row: usize,
    time_row: usize,
}

/// What stands in front of the name of an entry, and of the marked one.
const PLAIN: &str = "   ";
const MARKED: &str = " > ";
/// Blanks between a name and what the entry does.
const GAP: usize = 3;

impl Layout {
    fn new(columns: usize, frame: Frame<'_>, entries: &[Entry<'_>]) -> Self {
        let (mut name, mut about) = (0, 0);
        for entry in entries {
            name = name.max(entry.name.chars().count());
            about = about.max(entry.about.chars().count());
        }
        // The last column stays free: writing there makes some firmware begin a new line.
        let width = columns.saturating_sub(1).min(WIDEST);
        let column = PLAIN.len() + name + GAP;
        let about_column = (column + about < width).then_some(column);
        let below = FIRST_ENTRY_ROW + entries.len() + 1;
        let notice_row = if about_column.is_some() { below } else { below + 2 };
        let keys_row = if frame.notice.is_empty() { notice_row } else { notice_row + 2 };
        Self {
            width,
            about_column,
            about_row: below,
            notice_row,
            keys_row,
            time_row: keys_row + 1,
        }
    }
}

/// What came of showing the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// This entry was chosen.
    Chosen(usize),
    /// Nobody has pressed a key.
    NobodyThere,
}

/// Shows a list, which has an entry at least, and waits until somebody has chosen one of
/// them, or until nobody has pressed a key for as long as `frame` says. With the first key
/// there is somebody, who has all the time in the world.
pub fn choose(console: &mut dyn Console, frame: Frame<'_>, entries: &[Entry<'_>]) -> Answer {
    let layout = Layout::new(console.columns(), frame, entries);
    let line = || Line::new(layout.width);
    console.clear();
    console.line(TITLE_ROW, line().add(" ").add(frame.title).text(), Look::Bright);
    let mut marked = frame.marked.min(entries.len() - 1);
    for row in 0..entries.len() {
        show(console, &layout, entries, row, row == marked);
    }
    show_about(console, &layout, entries[marked]);
    console.line(layout.notice_row, line().add(" ").add(frame.notice).text(), Look::Bright);
    let keys = frame.words.say(t!("Up and Down choose, Enter starts."));
    console.line(layout.keys_row, line().add(" ").add(keys).text(), Look::Plain);

    let mut left = frame.seconds;
    loop {
        if let Some(seconds) = left {
            let text = match seconds {
                0 => return Answer::NobodyThere,
                1 => t!("DuffOS starts by itself in 1 second."),
                _ => t!("DuffOS starts by itself in {seconds} seconds."),
            };
            // The line before it may have been longer by a digit.
            let line = with_seconds(line().add(" "), frame.words.say(text), seconds).fill(layout.width);
            console.line(layout.time_row, line.text(), Look::Plain);
        }
        let Some(key) = console.key() else {
            left = left.map(|seconds| seconds - 1);
            continue;
        };
        if left.take().is_some() {
            console.line(layout.time_row, line().fill(layout.width).text(), Look::Plain);
        }
        let last = entries.len() - 1;
        let now = match key {
            Key::Up => marked.checked_sub(1).unwrap_or(last),
            Key::Down => if marked == last { 0 } else { marked + 1 },
            Key::First => 0,
            Key::Last => last,
            Key::Enter => return Answer::Chosen(marked),
            Key::Other => marked,
        };
        if now != marked {
            show(console, &layout, entries, marked, false);
            show(console, &layout, entries, now, true);
            show_about(console, &layout, entries[now]);
            marked = now;
        }
    }
}

/// Draws the entry number `index`, over the whole width.
fn show(console: &mut dyn Console, layout: &Layout, entries: &[Entry<'_>], index: usize, is_marked: bool) {
    let entry = entries[index];
    let (front, look) = if is_marked { (MARKED, Look::Marked) } else { (PLAIN, Look::Plain) };
    let mut line = Line::new(layout.width).add(front).add(entry.name);
    if let Some(column) = layout.about_column {
        line = line.fill(column).add(entry.about);
    }
    console.line(FIRST_ENTRY_ROW + index, line.fill(layout.width).text(), look);
}

/// Says below the list what the marked entry does, if it does not say so itself.
fn show_about(console: &mut dyn Console, layout: &Layout, entry: Entry<'_>) {
    if layout.about_column.is_none() {
        let line = Line::new(layout.width).add(PLAIN).add(entry.about).fill(layout.width);
        console.line(layout.about_row, line.text(), Look::Plain);
    }
}

/// Adds a text with the number of seconds where it says `{seconds}`, which can be
/// anywhere: another language may have it at the end.
fn with_seconds(line: Line, text: &str, seconds: u32) -> Line {
    match text.split_once("{seconds}") {
        Some((before, after)) => line.add(before).add(in_digits(seconds, &mut [0; 2])).add(after),
        None => line.add(text),
    }
}

/// A number below 100.
fn in_digits(number: u32, digits: &mut [u8; 2]) -> &str {
    *digits = [b'0' + (number / 10 % 10) as u8, b'0' + (number % 10) as u8];
    let from = usize::from(number < 10);
    str::from_utf8(&digits[from..]).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::choices::{self, Choice};
    use crate::notices;

    /// A console that keeps what is written, and has its keys from a list.
    struct Paper {
        columns: usize,
        rows: Vec<(String, Look)>,
        keys: Vec<Option<Key>>,
        /// The rows as they were when each key was asked for.
        seen: Vec<Vec<(String, Look)>>,
    }

    impl Paper {
        fn new(columns: usize, keys: &[Option<Key>]) -> Self {
            let blank = (" ".repeat(columns), Look::Plain);
            Self {
                columns,
                rows: vec![blank; 25],
                keys: keys.iter().rev().copied().collect(),
                seen: Vec::new(),
            }
        }

        fn shows(&self, at: usize) -> String {
            self.seen[at].iter().map(|(text, _)| text.trim_end()).collect::<Vec<_>>().join("\n").trim_end().into()
        }
    }

    impl Console for Paper {
        fn columns(&self) -> usize {
            self.columns
        }

        fn clear(&mut self) {
            self.rows.fill((" ".repeat(self.columns), Look::Plain));
        }

        fn line(&mut self, row: usize, text: &str, look: Look) {
            let length = text.chars().count();
            assert!(length < self.columns, "{text:?} is too long");
            let rest: String = self.rows[row].0.chars().skip(length).collect();
            self.rows[row] = (format!("{text}{rest}"), look);
        }

        fn key(&mut self) -> Option<Key> {
            self.seen.push(self.rows.clone());
            self.keys.pop().unwrap()
        }
    }

    const ALL: [Choice; 5] = [Choice::Start, Choice::Safe, Choice::Recovery, Choice::Firmware, Choice::TurnOff];

    fn asked(paper: &mut Paper, tag: &str, notice: &str) -> Answer {
        let words = Words::of(tag);
        choose(paper, frame(words, notice), &ALL.map(|choice| choice.entry(words)))
    }

    fn frame(words: Words, notice: &str) -> Frame<'_> {
        Frame { title: "DuffOS 0.7.0", notice, marked: 0, seconds: Some(PATIENCE_SECONDS), words }
    }

    #[test]
    fn the_list_on_a_wide_console() {
        let mut paper = Paper::new(100, &[Some(Key::Down), Some(Key::Enter)]);
        assert_eq!(asked(&mut paper, "en", "The last 2 starts did not get to the desktop."), Answer::Chosen(1));
        assert_eq!(
            paper.shows(0),
            "\n DuffOS 0.7.0\n\
             \n > Start DuffOS\
             \n   Safe mode                  no network, a basic screen, only the programs of the system\
             \n   Recovery                   go back to the version before, check the disk, put the settings back\
             \n   Settings of the computer   the setup of the firmware\
             \n   Turn off\
             \n\n The last 2 starts did not get to the desktop.\
             \n\n Up and Down choose, Enter starts.\
             \n DuffOS starts by itself in 30 seconds."
        );
        // Somebody is there: it does not start by itself any more.
        assert_eq!(
            paper.shows(1),
            "\n DuffOS 0.7.0\n\
             \n   Start DuffOS\
             \n > Safe mode                  no network, a basic screen, only the programs of the system\
             \n   Recovery                   go back to the version before, check the disk, put the settings back\
             \n   Settings of the computer   the setup of the firmware\
             \n   Turn off\
             \n\n The last 2 starts did not get to the desktop.\
             \n\n Up and Down choose, Enter starts."
        );
        let looks = |at: usize| paper.seen[at][3..8].iter().map(|(_, look)| *look).collect::<Vec<_>>();
        assert_eq!(looks(0), [Look::Marked, Look::Plain, Look::Plain, Look::Plain, Look::Plain]);
        assert_eq!(looks(1), [Look::Plain, Look::Marked, Look::Plain, Look::Plain, Look::Plain]);
    }

    #[test]
    fn on_a_narrow_one_the_marked_entry_says_below_what_it_does() {
        let mut paper = Paper::new(80, &[Some(Key::Down), Some(Key::Down), Some(Key::Down), Some(Key::Enter)]);
        assert_eq!(asked(&mut paper, "it", ""), Answer::Chosen(3));
        assert_eq!(
            paper.shows(0),
            "\n DuffOS 0.7.0\n\
             \n > Avvia DuffOS\
             \n   Modalità provvisoria\
             \n   Ripristino\
             \n   Impostazioni del computer\
             \n   Spegni\
             \n\n\n\n Su e Giù per scegliere, Invio per avviare.\
             \n DuffOS si avvia da solo tra 30 secondi."
        );
        assert!(paper.shows(1).contains("\n > Modalità provvisoria\n"));
        assert!(paper.shows(1).contains("\n\n   senza rete, con uno schermo di base e solo i programmi del sistema\n"));
        assert!(paper.shows(2).contains("\n\n   versione precedente, controllo del disco, impostazioni iniziali\n"));
        assert!(paper.shows(3).contains("\n\n   il setup del firmware\n"));
    }

    #[test]
    fn the_keys_go_round() {
        for (keys, chosen) in [
            (&[Key::Up][..], 4),
            (&[Key::Up, Key::Down], 0),
            (&[Key::Down, Key::Down, Key::Down], 3),
            (&[Key::Last], 4),
            (&[Key::Last, Key::First], 0),
            (&[Key::Other, Key::Down, Key::Other], 1),
        ] {
            let keys: Vec<_> = keys.iter().copied().chain([Key::Enter]).map(Some).collect();
            assert_eq!(asked(&mut Paper::new(80, &keys), "en", ""), Answer::Chosen(chosen), "{keys:?}");
        }
    }

    #[test]
    fn it_starts_by_itself_unless_somebody_is_there() {
        let mut paper = Paper::new(80, &[None; PATIENCE_SECONDS as usize]);
        assert_eq!(asked(&mut paper, "en", ""), Answer::NobodyThere);
        assert!(paper.shows(20).ends_with("\n DuffOS starts by itself in 10 seconds."));
        assert!(paper.shows(21).ends_with("\n DuffOS starts by itself in 9 seconds."));
        assert!(paper.shows(29).ends_with("\n DuffOS starts by itself in 1 second."));

        // Any key is enough, and then it waits for as long as it takes.
        let keys = [None, Some(Key::Other)].into_iter().chain([None; 500]).chain([Some(Key::Enter)]);
        let mut paper = Paper::new(80, &keys.collect::<Vec<_>>());
        assert_eq!(asked(&mut paper, "en", ""), Answer::Chosen(0));
        assert!(paper.shows(2).ends_with("\n Up and Down choose, Enter starts."));
    }

    #[test]
    fn the_list_of_the_boot_manager() {
        // Safe mode is marked, but it does not start by itself.
        let words = Words::of("en");
        let entries = [
            Choice::Start.entry(words),
            Choice::Safe.entry(words),
            Choice::Recovery.entry(words),
            Entry { name: words.say(choices::BEFORE), about: "0.6.0" },
            Entry { name: words.say(choices::OTHERS), about: "Windows Boot Manager, ubuntu" },
            Choice::Firmware.entry(words),
            Choice::TurnOff.entry(words),
        ];
        let mut paper = Paper::new(100, &[None, Some(Key::Enter)]);
        let shown = Frame { marked: 1, seconds: Some(5), ..frame(words, "The last 2 starts did not get to the desktop.") };
        assert_eq!(choose(&mut paper, shown, &entries), Answer::Chosen(1));
        assert_eq!(
            paper.shows(1),
            "\n DuffOS 0.7.0\n\
             \n   Start DuffOS\
             \n > Safe mode                  no network, a basic screen, only the programs of the system\
             \n   Recovery                   go back to the version before, check the disk, put the settings back\
             \n   Start the version before   0.6.0\
             \n   Another system             Windows Boot Manager, ubuntu\
             \n   Settings of the computer   the setup of the firmware\
             \n   Turn off\
             \n\n The last 2 starts did not get to the desktop.\
             \n\n Up and Down choose, Enter starts.\
             \n DuffOS starts by itself in 4 seconds."
        );
        // It waits for as long as it takes where nothing can start by itself.
        let mut paper = Paper::new(80, &[[None; 200].as_slice(), &[Some(Key::Enter)]].concat());
        let shown = Frame { seconds: None, ..frame(words, "") };
        assert_eq!(choose(&mut paper, shown, &entries[5..]), Answer::Chosen(0));
        assert!(paper.shows(100).ends_with("\n Up and Down choose, Enter starts."));
    }

    #[test]
    fn the_seconds_can_be_anywhere_in_the_line() {
        for (text, seconds, line) in [
            ("in {seconds} seconds.", 30, "in 30 seconds."),
            ("{seconds} seconds left", 9, "9 seconds left"),
            ("seconds left: {seconds}", 10, "seconds left: 10"),
            ("in 1 second.", 1, "in 1 second."),
        ] {
            assert_eq!(with_seconds(Line::new(80), text, seconds).text(), line);
        }
    }

    #[test]
    fn everything_fits_the_smallest_console_in_every_language() {
        for tag in ["en", "it"] {
            let mut paper = Paper::new(80, &[None, Some(Key::Down), Some(Key::Down), Some(Key::Down), Some(Key::Down), Some(Key::Enter)]);
            asked(&mut paper, tag, "");
            // A text that was cut would end in the last column but one.
            for (text, _) in paper.seen.iter().flatten() {
                assert!(text.trim_end().chars().count() < 79, "{text:?}");
            }
        }
        // What is said about it, with a version as long as they get, and the longest word
        // of the firmware.
        for tag in ["en", "it"] {
            for notice in [
                notices::UNFINISHED,
                notices::NO_RECORD,
                notices::CANNOT_START,
                notices::NOT_SIGNED,
                notices::REFUSED,
                notices::CAME_BACK,
                notices::NOT_TRIED,
                notices::NO_VERSION,
                notices::NO_SETTINGS,
                notices::NO_OTHER,
            ] {
                let text = Words::of(tag).say(notice);
                let text = text.replace("{count}", "255").replace("{version}", "0.10.0-beta").replace("{why}", "LOAD_ERROR");
                assert!(!text.contains('{') && text.chars().count() < 79, "{text:?}");
            }
        }
        // And nothing breaks where not even that is there.
        for columns in 1..80 {
            assert_eq!(asked(&mut Paper::new(columns, &[None, Some(Key::Enter)]), "it", "x"), Answer::Chosen(0));
        }
    }
}
