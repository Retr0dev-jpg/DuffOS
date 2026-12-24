//! `curl`: fetches what an address names, to the screen or into a file.
//!
//! All of the command that needs no system is here, and [`run`] is the whole
//! of it. The program `curl.app` runs it; so does the Command Prompt itself
//! where that program is not there, as after a start with a volume that cannot
//! be read.

use alloc::format;
use alloc::string::{String, ToString};

use duffos_lang::{shown, t, tf, tr};
use duffos_net::http::Url;
use duffos_net::words;

use crate::{About, Begun, Done, FetchError, Sink, Stop, Store, Trouble, Wanted, Wire, begun, fetch, to_file};

/// What is typed behind the name of the command. The Command Prompt has the
/// same text in its help.
const ARGUMENTS: &str = t!("[-I] [-C] [-o <file>] <address>");

/// How the command ends: all is well, it could not be done, or it was called
/// in a way it does not know.
const DONE: i32 = 0;
const FAILED: i32 = 1;
const WRONG: i32 = 2;

/// Nothing is said on the way of a file that is no longer than this.
const LONG_BYTES: u64 = 1024 * 1024;
/// It is said at the most every so many milliseconds.
const SAID_MS: u64 = 2_000;

/// Where the command shows something, and who runs it.
pub trait Place {
    /// Bytes for the output of the command.
    fn output(&mut self, bytes: &[u8]);
    /// A line about what the command has done, for its output as well.
    fn say(&mut self, line: &str);
    /// A line about what went wrong. It stands on a line of its own, with the
    /// name of the command in front.
    fn complain(&mut self, line: &str);
    /// Whether the command is to stop: the user has asked for it, or nobody
    /// takes the output any more.
    fn stopped(&mut self) -> bool;
    /// Milliseconds since some moment in the past.
    fn now_ms(&mut self) -> u64;
}

/// What the command was called with.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Asked<'a> {
    address: &'a str,
    /// The file it goes into, as it was typed.
    file: Option<&'a str>,
    /// Go on with what there is of the file.
    go_on: bool,
    /// Show what the server says about the thing, and not the thing.
    only_head: bool,
}

impl<'a> Asked<'a> {
    /// Reads the words behind the name of the command. An error says what is
    /// wrong with them.
    fn read(arguments: &[&'a str]) -> Result<Self, String> {
        let (mut address, mut file, mut go_on, mut only_head) = (None, None, false, false);
        let mut rest = arguments.iter().copied().peekable();
        while let Some(word) = rest.next() {
            match word {
                "-o" => match rest.next() {
                    Some(path) if file.is_none() => file = Some(path),
                    _ => return Err(tr("-o takes the name of a file, once").into()),
                },
                "-C" => {
                    go_on = true;
                    // Elsewhere `-C` wants to know where to go on, and `-` says
                    // that it can see that for itself.
                    let _ = rest.next_if_eq(&"-");
                }
                "-I" => only_head = true,
                // Elsewhere this says that the server may send on to another
                // address. Here it always may.
                "-L" => {}
                word if address.is_none() && !word.starts_with('-') => address = Some(word),
                word => return Err(tf!("unexpected argument \"{word}\"", word = word)),
            }
        }
        if only_head && (go_on || file.is_some()) {
            return Err(tr("-I shows the head of the answer, and nothing for a file comes with it").into());
        }
        if go_on && file.is_none() {
            return Err(tr("-C goes on with a file, which -o names").into());
        }
        let address = address.ok_or(tr("missing address"))?;
        Ok(Self { address, file, go_on, only_head })
    }
}

/// Runs the command with these words behind its name. `agent` is who it says
/// it is. Answers the code it ends with: zero if all went well.
pub fn run(
    wire: &mut dyn Wire,
    store: &mut dyn Store,
    place: &mut dyn Place,
    arguments: &[&str],
    agent: &str,
) -> i32 {
    let asked = match Asked::read(arguments) {
        Ok(asked) => asked,
        Err(problem) => {
            place.complain(&tf!("{problem} (usage: {usage})", problem = problem, usage = format!("curl {}", tr(ARGUMENTS))));
            return WRONG;
        }
    };
    let wanted = Wanted { only_head: asked.only_head, ..Wanted::new(asked.address, agent) };
    let failure = match asked.file {
        None => fetch(wire, &mut ToOutput { place: &mut *place, heads: asked.only_head }, &wanted).err().map(|error| Failure { error, begun: None }),
        Some(file) => into_file(wire, store, place, &wanted, file, asked.go_on),
    };
    match failure {
        None => return DONE,
        Some(Failure { error, begun: Some(begun) }) => place.complain(&tf!(
            "{error}; {part} holds the first {bytes}, and curl -C goes on from there",
            error = shown(&error),
            part = begun.part,
            bytes = shown(&words::Amount(begun.bytes))
        )),
        // Whoever stopped it knows that.
        Some(Failure { error: FetchError::Stopped, begun: None }) => {}
        Some(Failure { error, begun: None }) => place.complain(&shown(&error).to_string()),
    }
    FAILED
}

/// Why nothing was fetched, or not all of it.
struct Failure {
    error: FetchError,
    /// What there is of the file to go on with.
    begun: Option<Begun>,
}

/// Hands the bytes to the output of the command.
struct ToOutput<'a> {
    place: &'a mut dyn Place,
    /// The heads of the answers go there too, each with an empty line behind
    /// it.
    heads: bool,
}

impl Sink for ToOutput<'_> {
    fn head(&mut self, text: &str) -> Result<(), Stop> {
        if self.heads {
            self.place.output(format!("{text}\n\n").as_bytes());
        }
        Ok(())
    }

    fn start(&mut self, _: &About<'_>) -> Result<(), Stop> {
        Ok(())
    }

    fn data(&mut self, bytes: &[u8]) -> Result<(), Stop> {
        self.place.output(bytes);
        Ok(())
    }

    fn progress(&mut self, _: u64, _: Option<u64>) -> Result<(), Stop> {
        if self.place.stopped() { Err(Stop::ByUser) } else { Ok(()) }
    }
}

/// Fetches into a file and says so when it is whole. `None`: it is.
fn into_file(
    wire: &mut dyn Wire,
    store: &mut dyn Store,
    place: &mut dyn Place,
    wanted: &Wanted<'_>,
    file: &str,
    go_on: bool,
) -> Option<Failure> {
    let started_ms = place.now_ms();
    let mut meter = Meter { said_ms: started_ms, said: None };
    let fetched = to_file(wire, store, wanted, file, go_on, &mut |done, total| {
        let now_ms = place.now_ms();
        if let Some(line) = meter.look(now_ms, done, total) {
            place.say(&line);
        }
        !place.stopped()
    });
    match fetched {
        Ok(done) => {
            let passed_ms = place.now_ms().saturating_sub(started_ms).max(1);
            place.say(&wrote(&done, file, passed_ms));
            None
        }
        Err(error) => {
            let begun = begun(store, file).filter(|begun| is_worth_going_on(&error, begun, wanted.url));
            Some(Failure { error, begun })
        }
    }
}

/// Whether what is there of a file is a beginning of what the address names,
/// and the same command could get the rest at another time.
fn is_worth_going_on(error: &FetchError, begun: &Begun, address: &str) -> bool {
    let same = Url::parse(address).is_ok_and(|url| url.to_string() == begun.address);
    let at_another_time = match error {
        FetchError::Address { .. } | FetchError::NoSecure { .. } => false,
        FetchError::Server { trouble, .. } => !matches!(trouble, Trouble::Status { .. }),
        FetchError::Offline(_) | FetchError::Stopped | FetchError::Taker(_) => true,
    };
    same && at_another_time
}

/// The line about a file that is whole.
fn wrote(done: &Done, file: &str, passed_ms: u64) -> String {
    let time = if passed_ms < 1000 { format!("{passed_ms} ms") } else { words::span_shown((passed_ms / 1000) as u32) };
    let came = done.bytes.saturating_sub(done.from);
    let rate = words::Rate(came.saturating_mul(1000) / passed_ms);
    let bytes = words::Amount(done.bytes);
    if done.from == 0 {
        tf!(
            "Wrote {bytes} to {file} in {time} ({rate}).",
            bytes = shown(&bytes),
            file = file,
            time = time,
            rate = shown(&rate)
        )
    } else {
        tf!(
            "Wrote {bytes} to {file} in {time} ({rate}); the first {before} were there already.",
            bytes = shown(&bytes),
            file = file,
            time = time,
            rate = shown(&rate),
            before = shown(&words::Amount(done.from))
        )
    }
}

/// Decides when a line says how far a long file has come: at each tenth of it,
/// or, where nobody knows how long it is, whenever it has become twice as
/// long. A terminal keeps every line, so there are few.
struct Meter {
    /// When the last line was said, and how many bytes were there then; before
    /// the first line, those that were there when it all began.
    said_ms: u64,
    said: Option<u64>,
}

impl Meter {
    /// The line that is to be said now, if there is one.
    fn look(&mut self, now_ms: u64, done: u64, total: Option<u64>) -> Option<String> {
        let said = *self.said.get_or_insert(done);
        let due = match total {
            Some(total) if total <= LONG_BYTES || done >= total => false,
            Some(total) => done / (total / 10) > said / (total / 10),
            None => done > LONG_BYTES && done / 2 >= said,
        };
        if !due || now_ms.saturating_sub(self.said_ms) < SAID_MS {
            return None;
        }
        (self.said_ms, self.said) = (now_ms, Some(done));
        Some(match total {
            Some(total) => tf!(
                "{done} of {total} ({percent}%)",
                done = shown(&words::Amount(done)),
                total = shown(&words::Amount(total)),
                percent = u128::from(done) * 100 / u128::from(total)
            ),
            None => tf!("{done} so far", done = shown(&words::Amount(done))),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_of_the_command() {
        let read = |line: &'static str| Asked::read(&line.split_whitespace().collect::<Vec<_>>());
        let asked = |address, file, go_on| Ok(Asked { address, file, go_on, only_head: false });
        assert_eq!(read("http://a.lab/"), asked("http://a.lab/", None, false));
        assert_eq!(read("-o x a.lab"), asked("a.lab", Some("x"), false));
        assert_eq!(read("a.lab -o x"), asked("a.lab", Some("x"), false));
        assert_eq!(read("-L a.lab"), asked("a.lab", None, false));
        for line in ["-C -o x a.lab", "-C - -o x a.lab", "a.lab -o x -C", "a.lab -o x -C -", "-L -C - a.lab -o x"] {
            assert_eq!(read(line), asked("a.lab", Some("x"), true), "{line}");
        }
        let head = Ok(Asked { address: "a.lab", file: None, go_on: false, only_head: true });
        assert_eq!((read("-I a.lab"), read("a.lab -L -I")), (head.clone(), head));
        // A file may have the name of an option.
        assert_eq!(read("-o -C a.lab"), asked("a.lab", Some("-C"), false));
        for (line, problem) in [
            ("", "missing address"),
            ("-o x", "missing address"),
            ("-o", "-o takes the name of a file, once"),
            ("-o x -o y a.lab", "-o takes the name of a file, once"),
            ("-C a.lab", "-C goes on with a file, which -o names"),
            ("-I -o x a.lab", "-I shows the head of the answer, and nothing for a file comes with it"),
            ("-C -I a.lab", "-I shows the head of the answer, and nothing for a file comes with it"),
            ("a.lab b.lab", "unexpected argument \"b.lab\""),
            ("-k a.lab", "unexpected argument \"-k\""),
            ("- a.lab", "unexpected argument \"-\""),
        ] {
            assert_eq!(read(line), Err(problem.into()), "{line:?}");
        }
    }

    /// What is said while a file comes with this many bytes in each step of
    /// half a second.
    fn said(step: u64, total: u64, known: bool) -> Vec<String> {
        let mut meter = Meter { said_ms: 0, said: None };
        (0..=total / step).filter_map(|at| meter.look(at * 500, at * step, known.then_some(total))).collect()
    }

    #[test]
    fn a_long_file_says_how_far_it_has_come() {
        const MB: u64 = 1024 * 1024;
        // Two minutes, and a line at each tenth.
        assert_eq!(
            said(MB / 2, 120 * MB, true),
            [
                "12.0 MB of 120 MB (10%)", "24.0 MB of 120 MB (20%)", "36.0 MB of 120 MB (30%)", "48.0 MB of 120 MB (40%)",
                "60.0 MB of 120 MB (50%)", "72.0 MB of 120 MB (60%)", "84.0 MB of 120 MB (70%)", "96.0 MB of 120 MB (80%)",
                "108 MB of 120 MB (90%)",
            ]
        );
        // One that is there at once, or is short, needs no words.
        assert_eq!(said(8 * MB, 24 * MB, true), [""; 0]);
        assert_eq!(said(1000, MB, true), [""; 0]);
        // Never two lines within two seconds.
        assert_eq!(said(20 * MB, 200 * MB, true), ["80.0 MB of 200 MB (40%)", "160 MB of 200 MB (80%)"]);
        // Nobody knows how long it is.
        assert_eq!(said(MB / 2, 40 * MB, false), ["2.0 MB so far", "4.0 MB so far", "8.0 MB so far", "16.0 MB so far", "32.0 MB so far"]);
        // Numbers a server can make up.
        assert!(said(u64::MAX / 100, u64::MAX, true).iter().all(|line| line.ends_with("0%)")));
        assert_eq!(Meter { said_ms: 0, said: Some(0) }.look(9000, 5, Some(0)), None);
    }
}
