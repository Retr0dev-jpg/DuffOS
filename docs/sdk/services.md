# Floating-point numbers

Every program may calculate with `f64` and `f32`. Usually each sum and each
product is then a call of a function that puts it together out of whole
numbers, because the target the programs are built for has no registers for
such numbers. A program that draws curves or works on pictures or sound asks
for the registers, in two places:

```
stopwatch float /samples/stopwatch.duff       in programs.txt
```

```toml
duffos-sdk = { workspace = true, features = ["gui", "float"] }    # in its Cargo.toml
```

```rust
use duffos_sdk::cpu::{self, Feature};
use duffos_sdk::float::math;

let height = math::sin(angle) * math::sqrt(size);
if cpu::has(Feature::Avx2) { /* a function with #[target_feature(enable = "avx2")] */ }
```

* `float::math` is the crate `libm` of the Rust project: `core` has no sine
  and no square root.
* The registers of SSE and SSE2 are on every processor DuffOS runs on, and the
  compiler uses them by itself. Wider ones are there where `cpu::has` says so.
  The system keeps all of them apart for each program.
* The program is built for the Rust target `x86_64-unknown-linux-musl`, the one
  of the ready-made targets with these registers that fits. Nothing of Linux
  gets into it, and there is no standard library: the crates it uses have to be
  `no_std`, like those of every program here. `.cargo/config.toml` says more.
* `curves/` is the example, and the PDF Viewer and Player are the programs of
  the system that are built like this.

# Themes

The user chooses a light or a dark theme and one of seven accents (Settings,
*Appearance*; in the registry, `system/appearance/theme` and `accent`). A
program with a window has nothing to do for it but draw with the colours of
`gui::theme`:

* `theme::TEXT`, `theme::SURFACE`, `theme::ACCENT` and the others are not
  colours but what a colour is for. What they look like is looked up when
  something is drawn. A colour written as a number stays what it is, also on
  a dark ground.
* When the user changes one of them, the window gets `WindowEvent::Resized`,
  although its size is the same, and draws everything again. Whoever keeps
  something that was made with the old look (a picture, a row of coloured
  letters) compares `appearance::changes()`.
* `appearance::look()` says what is chosen: `theme`, `accent`, `language`,
  and also `scale`, which is kept and told already and changes nothing yet.
  A program without a window calls `appearance::refresh()` first. `hello.app
  --look` is the example.
* A program that was built before there were themes gets a light window in
  either theme.
* The font shows the letters of Western and Central Europe, of Turkish and of
  the Baltic languages, and signs such as `€`, `–` and `…`. A program needs
  nothing for it: where a letter is not built in, the SDK reads the font file
  of the system. What the font does not have (Greek, Cyrillic) is a `?`.

# Texts in other languages

**Every text is written in English in the source, and marked**:
`tr("Close")` for one that is shown as it stands, `tf!("{name} is full.",
name = ...)` for one with values, both of `duffos_sdk::lang`. A marked text
is looked up among the translations when it is drawn, so a program that
draws when it is told to follows a change of the language by itself. What
the system or the SDK has to say about an error is there in the language of
the user with `shown(&error)`; `{error}` alone is English, for the log and
for the tests, which stay English in every language.

A text that is written down in one place and shown in another (in a table, in
a `const`, as an argument) is marked with `t!("...")` where it is written, and
looked up with `tr` where it is drawn. So is what a program hands to a library
in the middle of a sentence: `files::act::paste` wants `t!("on the desktop")`,
in English, and puts the translation into its own sentence.

The translations of the programs here are kept in `languages/<language>/<id
of the program>.txt`; what several of them say is in `common.txt` beside those.
On the volume they are in `/System/Languages`. **A program that is installed
from a package brings its own**, as `languages/<language>.txt` in its folder:
`cargo xtask pack` takes the file with its id along, and Clock is the example.
Its name is in `common.txt` of the system all the same, for the Menu shows it
and does not look into the packages.

The user chooses the language in Settings, on the page *Language* (in the
registry, `system/language = it`), and every window that is open follows.
Italian is the only other language so far. These programs speak it: the File
Explorer, Notepad, the Command Prompt, the Calculator, Settings, the Task
Manager, the Registry Editor, the Desktop, the Installer, Message, Archive,
Pictures, the PDF Viewer, Player, Print, Install DuffOS, Update, Clock, and
`curl` in what it says about an address or a server: all programs of the system. At the
prompt that goes for what a command tells the user; what it finds is the same
in every language, so that a script can go by it. Hello greets in Italian and
has its windows in Italian, which shows how it is done, and Beep says in
Italian what a user reads of it; Peek, Curves, Knock, Threads and Faults stay
English, for they are there to be read and to be tested with.

The names of the keys beside the items of a menu are given in English
(`"Ctrl+Shift+S"`, `"Delete"`), and the system shows them as the keyboard of the
language calls them.

Italian is mostly longer than English. A text that is painted into a place of a
fixed width wants a second look at 640x480: what does not fit is cut, and
mostly nothing but an eye notices.

```
cargo xtask words
```

says which marked texts of the programs and of the system have no
translation, and what is wrong in the files of a language; `cargo test`
fails for the same reasons. (It does not look at files that lie in the folder
`files/` of a package.) `../DuffOS/languages/README.md` explains the files.

# Notifications

```rust
use duffos_sdk::notify::{self, Kind, Notification};

let told = notify::show(&Notification {
    title: "The copy is done",
    text: "All 24 files are in /Home/Backup.",
    kind: Kind::Info,
    argument: Some("/Home/Backup"),
});
// Later, if the user has seen it in the window: notify::withdraw(number).
```

* What is told stands at the lower right of the screen for eight seconds,
  with the name and the picture of the program, and then in the list above
  the clock. One of `Kind::Problem` stays until the user has answered it, so
  it is for what must not be overlooked.
* A click brings the window of the program to the front. If there is an
  `argument`, the window gets the event `Again`, and `Window::asked` gives the
  program that text. If the program has ended meanwhile it is started again,
  with the `argument` as its first one. An `argument` that is a path gives the
  program no permission for that file: the program has written it, and not the
  user. A program without a window is started that way as well, if it has given
  an `argument`; without one, what it has told only goes away.
* A program can tell five things in ten seconds; what is more is refused
  with `Error::Busy`. The user can want not to be disturbed, and finds
  everything in the list only. So what has to be known for certain belongs
  into the window.
* Clock and the Installer are the examples, and `faults.app notify` does
  everything that is refused.

# Sound

```rust
use duffos_sdk::sound::{Output, RATE};
use duffos_sdk::{Error, println};

fn play(samples: &[i16]) -> Result<(), Error> {
    // 44,100 numbers a second for each of two channels, left and right in turn.
    let mut output = Output::open(44_100, 2)?;
    output.write(samples)?;
    // Waits until the last of it was heard.
    output.finish()?;
    let state = output.state()?;
    println!("{} ms were heard.", state.heard * 1000 / u64::from(RATE));
    Ok(())
}
```

* An `Output` is one sound. A program can have eight at once, and what other
  programs play is heard with them. The next one is refused with
  `Error::TooManyOpen`.
* It takes what a file has: any number of numbers a second from 4,000 to
  384,000, one channel to eight, whole numbers (`write`, or `write_bytes` with
  the form they have in the file) and floating-point ones (`write_floats`). The
  system plays 48,000 frames a second with two channels, and `write_frames`
  takes those as they are.
* `write` waits while there is a third of a second still to be heard, so a
  program can write as fast as it likes. It is heard as soon as 40 ms are
  there. **Whoever comes too late is silent until a tenth of a second is
  ready**, one gap instead of many, and `State::missed` counts what was
  lacking. A program that has other things to do as well plays in a thread of
  its own.
* **A computer without a device is no error**: the sound takes as long as it
  would be heard, and `State::is_heard` is for whoever wants to tell the user.
* `pause` and `go_on`, `throw_away` for a jump to another place, and
  `set_level` (0 to 100) below the volume of the user, which no program changes
  with this. What is shown while something plays goes by `State::heard`.
* An `Output` that is dropped is played to its end, also when the program ends
  by itself meanwhile. One that is still open when a program ends fades out at
  once.
* **The keys for music that a keyboard has** come as `WindowEvent::Media`
  (`PlayPause`, `Next`, `Previous`, `Stop`) to the program that has played
  something last, whichever window is in front. A program that has nothing to
  stop or to go on with passes over them.
* `sound::tone` makes tones, and `sound::list` says which devices there are and
  what plays: to a program of the system what all play, to any other its own.
  Of a device it says whether it is the one in use, whether nothing is plugged
  into it (`is_empty`), and whether it has the volume for headphones
  (`is_headphones`). Its name is English; `sound::device::shown` has it in the
  language of the user. How loud everything is and which device is used are
  keys of the registry, `system/sound/...`, which only a program of the system
  may write. A headset or a loudspeaker on a USB port comes and goes while
  something plays; the program that plays hears nothing of it.
* Nothing can be recorded yet. `beep.app` is the example, and `player/` a
  program that plays files in a thread of its own.

# The battery and the brightness

```rust
use duffos_sdk::lang::shown;
use duffos_sdk::power::{self, Level};
use duffos_sdk::println;

fn main() -> i32 {
    let status = power::status();
    if status.has_battery {
        println!("Battery: {}", shown(&Level(status)));     // 87 %, 2 h 55 min left
    }
    for battery in power::batteries() {
        println!("{} by {}", battery.model, battery.maker);
    }
    0
}
```

* The system reads the battery twice a minute, and at once when the plug or the
  battery says that something is new. Whoever asks gets what was read last, and
  waits for nothing. **What a computer does not have, or does not say, is not
  there in the answer**, so a program shows what there is and has no empty
  lines.
* `Level`, `Contents` and `Degrees` are the words for it, the same ones the
  taskbar, Settings and the command `power` have.
* `power::set_brightness` (per cent) and `power::step_brightness` (one level, as
  the keys do) are for the programs of the system, and so is `power::read_now`,
  which waits until everything was read anew. `Error::NotOffered` is the answer
  of a computer whose brightness DuffOS cannot change.
* The user is warned by the system, and the computer is shut down by it when the
  battery is empty. A program has nothing to do for that but to say with
  `set_unsaved` when there is something to save.
* The command `power` (`crates/shell` of the system) and the page *Power* of
  Settings are the examples.

# Random numbers and universal time

```rust
use duffos_sdk::time::{self, Date};
use duffos_sdk::{println, random};

fn main() -> i32 {
    let mut key = [0u8; 32];
    if let Err(error) = random::fill(&mut key) {
        println!("no random numbers: {}", error.message());
        return 1;
    }
    if let Some(date) = time::utc().and_then(|seconds| Date::from_seconds(seconds as i64)) {
        println!("it is {date} in universal time");
    }
    0
}
```

* `random::fill` gives numbers nobody can guess, as many as wanted. All of
  them come from one source in the system. It can fail: on a computer that
  has no generator of its own, and has not collected enough yet, it waits
  three seconds and answers `Error::TimedOut`. What is in the buffer then
  is not random; say so, and do not make a key from the clock instead.
* `time::utc` is the seconds since the start of 1970 in universal time,
  from a time server if one has answered, else from the clock of the
  computer and the place or the zone that is set. `time::now` stays what it was: the
  time as the user reads it. **It jumps**: where there is summer time, an hour is
  missing in one night of the year and comes twice in another. So measure how long
  something takes with `time::uptime_ms`, and keep a moment as `time::utc`.
* `knock.app random` and `knock.app time` show both.
