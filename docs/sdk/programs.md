# The parts of a program

**Code:** `sdk/src/`, `crates/exe/src/manifest.rs`, `DuffOS-Apps/hello/`, `DuffOS-Apps/peek/`

A program has a note that says what it is, a function it begins with, and the modules of the SDK for the rest. There is
no standard library, but `core` and `alloc` are there: `Box`, `Vec`, `String` and `format!` work.

```rust
#![no_std]
#![no_main]

use duffos_sdk::{env, fs, println};

duffos_sdk::program! {
    main: main,
    id: "show",
    name: "Show",
    version: env!("CARGO_PKG_VERSION"),
}

fn main() -> i32 {
    for path in env::arguments() {
        match fs::read_to_string(path) {
            Ok(text) => println!("{text}"),
            Err(error) => {
                println!("{path}: {}", fs::describe(error));
                return 1;
            }
        }
    }
    0
}
```

## The note

The lines of `program!` go into the file. The Menu, the File Explorer and the Installer read them without starting the
program. The first four must be there, in this order.

| Line | What it says |
|---|---|
| `main` | The function the program begins with. It returns nothing, or the code the program ends with |
| `id` | The name the system knows the program by: small letters, digits and `-`, beginning with a letter, 32 characters at most. Its registry keys are under `apps/<id>/` |
| `name` | What people read in the Menu, on the title bar and in the Task Manager |
| `version` | Usually `env!("CARGO_PKG_VERSION")` |
| `about` | A sentence about the program, which the Installer shows |
| `icon` | One of the system's pictures by name (`"gear"`), or a drawing of your own, see below |
| `window: "640x400"` | The program has a window, of this size at first. Without it the program writes to whoever started it, and has no window unless it opens one with `Window::open_new` |
| `window_min: "320x200"` | The smallest size of the window |
| `window_when_read: "no"` | No window when the program that starts it reads its output, as the Command Prompt does. `Window::open()` is `None` then. Example: `archive/` |
| `window_unless: "-c"` | No window when this is the first argument and the program is given something to read, or is read from. Example: `prompt/` |
| `prompt: "yes"` | A program without a window for the Command Prompt. It can be packed and installed, and is started there by its `id`; opened elsewhere, it gets a prompt to run in |
| `single: "yes"` | One window at a time: starting it again brings that window to the front |
| `opens: "txt, md"` | The endings of the files it opens, `"*"` for all. "Open with" offers it for them, and the path is its first argument |
| `needs: "clock >= 2.1.0, system >= 0.7.0"` | What must be there to install it, 32 at most ([packages](packages.md)) |
| `asks: "network, files-read"` | The [permissions](permissions.md) it asks for |
| `reaches: "api.example.com"` | The [servers](permissions.md#which-servers-a-program-uses) it uses, 16 at most |
| `share: "no"` | Shares no memory with a copy of itself. For a program that is told secrets: another copy could otherwise measure which part of the code was used last |

A drawing stands on a grid of 64 by 64, in layers of one colour (`#RRGGBB`, or `tint` for the colour of text). The
shapes are `disc x y r`, `ring x y r w`, `line x1 y1 x2 y2 w`, `block x y w h r` and `outline`; `clock/` and `peek/`
have examples. **Use no emoji and no other character as an icon**, neither here nor inside your window: the font of the
system has none of them. `gui::icons` has pictures by name.

## The modules of the SDK

A feature is switched on in the `Cargo.toml` of the program:
`duffos-sdk = { workspace = true, features = ["gui"] }`.

| Feature | Modules |
|---|---|
| none | `env`, `io`, `stream`, `fs`, `time`, `random`, `mem`, `process`, `thread`, `sync`, `poll`, `registry`, `programs`, `packages`, `system`, `cpu`, `power`, `net`, `sound`, `notify`, `appearance`, `lang`, `drag`, `library`, `usb` |
| `gui` | `gui::window`, `gui::canvas`, `gui::painter`, `gui::font`, `gui::theme`, `gui::icons`, `gui::widgets` (buttons, fields, scroll bars, sliders, dialogs, the file picker), `gui::text`, `gui::keyboard`, `gui::view`, `gui::resize`, `clipboard`, `files` (copying, moving, deleting), `volumes`, `print` |
| `float` | `float::math`. The program also needs the word `float` in [`programs.txt`](building.md#the-list-of-programs) |
| `web` | `web`, which fetches over HTTP and HTTPS |
| `signatures` | Checking in `packages` who has signed one |

For [programs of the system](system-programs.md) there are more: `boot`, `disk` and `update` (with `gui`), `users`,
`rights`, `bluetooth`, `firewall`, and the features `permissions`, `disk-lock` and `catalogue`.

## Files

* A path that does not begin with `/` starts in the current folder of the program, which is the folder the prompt was
  in.
* What you write is on the disk some seconds later. Call `fs::sync` before you tell the user that something is safe.
* `fs::replace` puts a file in the place of another in one step: a power cut leaves the old one or the new one whole.
* On DuffFS a file has an owner and rights. A file that you make belongs to whoever is signed in. `fs::access` and
  `fs::set_access` read and change that; on FAT32 and on other volumes they answer `Error::Unsupported`.

## Users

A computer can have users, and a program need not know. `/Home` is always the home of whoever is signed in, and the
keys under `apps/<id>/` are that user's. Never store the real path (`/Users/anna`): it changes when the first user comes
and when the last one goes. There is no place yet for what belongs to all users of a program. Signing out asks every
program to end, as a shutdown does.

## Keys

A program is told what the layout of the user makes of a key: `Key::Character` is the letter that came out, and Ctrl+Z
is the key that says Z. The right Alt key is no Alt for a program where it brings the third sign of a key.

## How a program ends

| What happens | What follows |
|---|---|
| `main` comes back | The program ends with its code, whatever its other threads do |
| It panics | It prints where and why, and ends with code 101 |
| It does what it may not, such as touching memory that is not its own | The system ends it, writes the reason to the log and tells whoever started it. If it had a window, a notification says so |
| **The memory of the computer runs out** | The system may end it without asking, and what is not saved is lost |

Before the last one happens, programs that want more memory get none, and memory that was not used for a while goes to
the [swap partition](../guide/swap.md), if there is one. Programs from elsewhere are ended before those of the system,
those without unsaved work before those with some, those in the background before the one in use, and then the largest.
So call `set_unsaved` on your window when there is something to lose. `system::memory()` says how full the computer is.

If nobody waits for what your program is doing, say so with `process::set_level`.
