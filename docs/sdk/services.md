# Services of the system

**Code:** `sdk/src/appearance.rs`, `sdk/src/lang.rs`, `sdk/src/notify.rs`, `sdk/src/sound.rs`, `sdk/src/power.rs`, `sdk/src/random.rs`, `sdk/src/time.rs`, `sdk/src/float.rs`, `sdk/src/cpu.rs`, `crates/lang/`, `DuffOS-Apps/languages/`, `DuffOS-Apps/beep/`, `DuffOS-Apps/curves/`

What the system offers every program beside files, windows and the network. Nothing on this page needs a
[permission](permissions.md).

## Themes

The user chooses a light or a dark theme and one of seven accents. A window follows by itself if it draws with the
colours of `gui::theme`: `theme::TEXT`, `theme::SURFACE`, `theme::ACCENT` and the others say what a colour is for, and
are looked up when something is drawn. A colour that you write as a number stays as it is, also on a dark ground.

* After a change the window gets `WindowEvent::Resized`, with the same size. Draw everything again.
* If you keep something that was drawn with the old look, compare `appearance::changes()`.
* `appearance::look()` says what is chosen: `theme`, `accent`, `language`, and `scale`, which has no effect yet. A
  program without a window calls `appearance::refresh()` to learn of a change. Example: `hello.app --look`.
* The font has the letters of the European languages that are written in Latin letters. Any other letter, such as a
  Greek or Cyrillic one, becomes a `?`.

## Texts in other languages

Write every text in English and mark it (`duffos_sdk::lang`):

| Mark | For |
|---|---|
| `tr("Close")` | A text that is shown as it stands |
| `tf!("{name} is full.", name = ...)` | One with values |
| `t!("Open")` | One in a table, a `const` or an argument. Use `tr` where it is drawn |
| `shown(&error)` | What the system or the SDK says about an error. `{error}` alone is English, for the log |

A marked text is translated when it is drawn, so an open window follows a change of the language. Names of keys in a
menu are written in English (`"Ctrl+Shift+S"`), and the system shows them as the keyboard of the user calls them.

English and Italian exist. The translations are in `DuffOS-Apps/languages/it/`: one file for each program, `<id>.txt`,
and `common.txt` for what several of them say. A package takes the file of its program along. Only the translated name
of the program belongs in `languages/it/common.txt` of `DuffOS`, because the Menu shows it.
`languages/README.md` explains the files and how to add a language.

`cargo xtask words` lists what has no translation and what is wrong in the files; `cargo test` fails for the same
reasons. Look at your windows in Italian at 640x480 too: its words are longer, and what does not fit is cut.

## Notifications

```rust
use duffos_sdk::notify::{self, Kind, Notification};

let told = notify::show(&Notification {
    title: "The copy is done",
    text: "All 24 files are in /Home/Backup.",
    kind: Kind::Info,
    argument: Some("/Home/Backup"),
});
// `told` has its number. Once the user has seen it in the window: notify::withdraw(number).
```

* It stands at the lower right for eight seconds, and then in the list above the clock. One of `Kind::Problem` stays
  until the user answers it.
* A click brings your window to the front. With an `argument`, the window gets the event `Again`, and `Window::asked`
  gives you the text. If the program has ended, it is started with the `argument` as its first one; without one, a
  program that has no window is not started.
* A path as the `argument` gives no permission for that file.
* A program can tell five things in ten seconds. More is refused with `Error::Busy`. The user can also turn off what
  pops up, so show in the window what must be known for certain.

`clock/` is the example.

## Sound

```rust
use duffos_sdk::sound::Output;

fn play(samples: &[i16]) -> Result<(), duffos_sdk::Error> {
    // 44,100 numbers a second for each of two channels, left and right in turn.
    let mut output = Output::open(44_100, 2)?;
    output.write(samples)?;
    // Waits until the last of it was heard.
    output.finish()
}
```

* **What it takes:** 4,000 to 384,000 numbers a second, one to eight channels, whole numbers (`write`, `write_bytes`) or
  floating-point ones (`write_floats`). The system plays 48,000 frames a second in two channels; `write_frames` takes
  those as they are.
* **How many:** eight outputs for each program. The next one is `Error::TooManyOpen`. All programs are heard together.
* **Timing:** `write` waits while a third of a second is still to be heard. If you write too late, there is silence until
  a tenth of a second is ready, and `State::missed` counts it. So play in a [thread](threads-and-windows.md) of its own if
  the program does other things too.
* **No device is no error.** The sound takes as long as it would be heard. `State::is_heard` says the truth.
* **Control:** `pause`, `go_on`, `throw_away` for a jump, `set_level` (0 to 100, below the volume of the user). Show the
  place by `State::heard`.
* **The end:** an `Output` that is dropped plays to its end. One that is open when the program is ended fades out.
* **Keys for music** come as `WindowEvent::Media` (`PlayPause`, `Next`, `Previous`, `Stop`) to the program that played
  last, whichever window is in front.
* `sound::tone` makes tones. `sound::list` names the devices and what your program plays; a program of the system sees
  what all play. Only those may write the volume and the device in use (`system/sound/...`).

Nothing can be recorded yet. `beep/` is the small example, `player/` plays files in a thread.

## Battery and brightness

```rust
use duffos_sdk::lang::shown;
use duffos_sdk::power::{self, Level};

let status = power::status();
if status.has_battery {
    println!("Battery: {}", shown(&Level(status)));     // 87 %, 2 h 55 min left
}
```

* The system reads the battery twice a minute, and at once when something changes. Asking costs nothing. What a computer
  does not say is missing in the answer, so show only what is there.
* `power::batteries()` has the maker and the model of each. `Level`, `Contents` and `Degrees` are the words for the
  values.
* Only programs of the system may call `set_brightness`, `step_brightness` and `read_now`. `Error::NotOffered` means that
  DuffOS cannot change the brightness of this computer.
* The system warns the user and shuts down when the battery is empty. Call `set_unsaved` on your window when there is
  something to save.

## Random numbers and time

```rust
use duffos_sdk::time::{self, Date};
use duffos_sdk::{println, random};

let mut key = [0u8; 32];
if let Err(error) = random::fill(&mut key) {
    println!("no random numbers: {}", error.message());
    return 1;
}
if let Some(date) = time::utc().and_then(|seconds| Date::from_seconds(seconds as i64)) {
    println!("it is {date} in universal time");
}
```

`random::fill` gives numbers that nobody can guess. On a computer without a generator of its own it can answer
`Error::TimedOut` after three seconds, soon after the start. **Then do not use the buffer, and do not make a key from
the clock.** Tell the user.

| Call | What it is for |
|---|---|
| `time::now` | The time as the user reads it. It jumps with summer time |
| `time::utc` | Seconds since the start of 1970 in universal time. Keep moments as this. Without a time server it is as good as the clock and the zone that is set |
| `time::uptime_ms` | Measuring how long something takes |

`knock.app random` and `knock.app time` show both.

## Floating-point numbers

Every program can calculate with `f64` and `f32`. Usually each sum is then a function call, because the ordinary target
has no registers for them. That is enough for a percentage. If you draw curves or work on pictures or sound, ask for the
registers:

1. Write `float` behind the name in [`programs.txt`](building.md#the-list-of-programs):
   `stopwatch float /samples/stopwatch.duff`.
2. Add the feature in `Cargo.toml`: `duffos-sdk = { workspace = true, features = ["gui", "float"] }`.

```rust
use duffos_sdk::cpu::{self, Feature};
use duffos_sdk::float::math;

let height = math::sin(angle) * math::sqrt(size);
if cpu::has(Feature::Avx2) { /* a function with #[target_feature(enable = "avx2")] */ }
```

* `float::math` is the crate `libm`, because `core` has no sine and no square root.
* The compiler uses SSE and SSE2 by itself. Ask `cpu::has` once before you use more, and keep the answer: in a virtual
  machine the question is slow.
* The target is called `x86_64-unknown-linux-musl`, but there is no Linux and no standard library underneath. The crates
  you use have to be `no_std`.

`curves/` is the example.
