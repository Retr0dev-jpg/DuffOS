# The SDK: writing programs for DuffOS

**Code:** `sdk/`, `crates/abi/`, `DuffOS-Apps/hello/`, `DuffOS-Apps/xtask/`, `DuffOS-Apps/programs.txt`

A program is a Rust crate without the standard library that is built into one file, a `.app`. The system loads it into
an address space of its own and runs it outside the kernel. What it is built against is the crate `duffos-sdk` in
`sdk/`: the entry point, memory for `Box`, `Vec` and `String`, and the system calls as Rust functions. The same calls
serve [programs in C](c-programs.md).

A program that ran on DuffOS 0.7 runs on every later version, as the file it is. One that was built for a newer system
than the one at hand is refused, with words that say so.

## The smallest program

```rust
#![no_std]
#![no_main]

use duffos_sdk::{env, println};

duffos_sdk::program! {
    main: main,
    id: "greeting",
    name: "Greeting",
    version: env!("CARGO_PKG_VERSION"),
}

fn main() {
    println!("Hello from {}", env::path());
}
```

`program!` names the function the program begins with and puts a note into the file that says what the program is. The
system starts no file without that note. This program has no window; its output goes to whoever started it.
[The parts of a program](programs.md) lists all that the note can say.

## Start your own

You need Rust, both repositories side by side, and QEMU to try the program ([building](building.md) has the details).

1. Fetch them into one folder. The second gets a name with a blank:

   ```
   git clone https://github.com/Retr0dev-jpg/DuffOS.git
   git clone https://github.com/Retr0dev-jpg/DuffOS-Apps.git "DuffOS Apps"
   ```

2. In `DuffOS Apps`, make a program from the template. It opens a window and says hello in it:

   ```
   cargo xtask new stopwatch
   ```

3. Write your program in `stopwatch/src/main.rs`.
4. In `DuffOS`, build an image that carries it and start it in QEMU:

   ```
   cargo xtask run
   ```

5. Open `/samples/stopwatch.duff` with a double click in the File Explorer. The Installer installs it, and the Menu
   lists it.

`cargo xtask pack stopwatch` in `DuffOS Apps` makes the package alone.

## Examples

These programs are there to be read. All are in `DuffOS-Apps`, under the MIT licence.

| Folder | What it shows |
|---|---|
| `hello/` | Arguments, files, the registry, and several windows (`--windows`) |
| `peek/` | A window, files that the user chooses, drops or pastes, one permission |
| `clock/` | A program that comes as a package: notifications, an icon of its own, a folder with files |
| `threads/` | What threads can do |
| `knock/` | The network, TCP and UDP, and fetching from the web. No window |
| `curves/` | Floating-point numbers and drawing that moves |
| `beep/` | Playing sound. No window |
| `faults/` | What a program may not do, and that the system ends only that program |

## The pages

| Page | What is in it |
|---|---|
| [Building and trying a program](building.md) | Targets, commands, `programs.txt` |
| [The parts of a program](programs.md) | The note, the modules of the SDK, what to expect of the system |
| [Permissions, servers and files](permissions.md) | What a program may do, what it has to ask for, files the user chooses, other disks |
| [Threads and windows](threads-and-windows.md) | Several things at once, several windows |
| [Services of the system](services.md) | Themes, languages, notifications, sound, battery, random numbers, floating point |
| [Printing and dragging](printing-and-dragging.md) | The panel to print, things carried between windows |
| [The network](network.md) | Connections, pipes, waiting for several things, the web |
| [Packages](packages.md) | Packing, signing, what a program needs |
| [Programs in C](c-programs.md) | Bringing a C program to DuffOS |
| [Programs of the system](system-programs.md) | A new page in Settings, administrators, how a program is linked |
| [Releasing a program](releases.md) | Versions, tags, the workflow |

What each function does stands in the comments of `sdk/src/`. The programs that exist, with their versions, are in the
[README of DuffOS-Apps](https://github.com/Retr0dev-jpg/DuffOS-Apps#readme).

## Licence

The SDK, the C library and the samples are under the MIT licence. A program that only uses DuffOS is no part of it:
you choose its licence, and you may sell it and keep its source ([licence](../building/licence.md)).
