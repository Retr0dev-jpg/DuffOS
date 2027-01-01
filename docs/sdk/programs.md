# A program

```rust
#![no_std]
#![no_main]

use duffos_sdk::{env, fs, println};

duffos_sdk::program! {
    main: main,
    id: "hello",
    name: "Hello",
    version: env!("CARGO_PKG_VERSION"),
}

fn main() -> i32 {
    println!("Hello from {}", env::path());
    for path in env::arguments() {
        match fs::read_to_string(path) {
            Ok(text) => println!("{text}"),
            Err(error) => {
                println!("{path}: {error}");
                return 1;
            }
        }
    }
    0
}
```

* There is no standard library. `core` and `alloc` are there: `Box`,
  `Vec`, `String` and `format!` work, on memory the SDK asks the system
  for.
* `program!` names the function the program begins with and says what the
  program is. All of it goes into a note inside the file, and the system
  starts no file without that note; the Menu, the File Explorer and the
  Installer read the note without starting the program. The macro adds the
  version of the system calls the program was built against. A program goes
  on running when the system gets newer, as the file it is (the promise of
  DuffOS 0.7, in `crates/abi/src/lib.rs` of its repository); one that was
  built for a newer system than the one at hand is refused, by the system
  and by the Installer, and the words say so.

  | Line | What it says |
  |---|---|
  | `main` | The function the program begins with. It returns nothing, or the code the program ends with. |
  | `id` | The name the system knows the program by: small letters, digits and `-`. Its keys in the registry are under `apps/<id>/`. |
  | `name` | What people read: in the Menu, on the title bar, in the Task Manager. |
  | `version` | Usually `env!("CARGO_PKG_VERSION")`, the version in `Cargo.toml`. |
  | `window: "640x400"` | The program has a window, of this size at first. Without this line it writes to whoever started it and has no window, unless it opens one while it runs ([Several windows](threads-and-windows.md#several-windows)). |
  | `window_min: "320x200"` | The window cannot be made smaller than this. |
  | `window_when_read: "no"` | No window when the program is started by one that reads its output, as the Command Prompt does. `Window::open()` is `None` then. `archive` is the example: a window from the File Explorer, lines at the prompt. |
  | `window_unless: "-c"` | No window when the first argument is this word and the program is started with something to read, or by one that reads what it writes. `Window::open()` is `None` then. `prompt` is the example: `prompt.app -c "..."` is what `sh -c` is elsewhere. |
  | `prompt: "yes"` | A program without a window that belongs into the Command Prompt. It can be packed and installed, and is started at the prompt by its `id`; chosen in the Menu, on the desktop or in the File Explorer it opens a prompt in which it runs. |
  | `icon` | The picture of the program, in the Menu, on its button of the taskbar, in the File Explorer and on a shortcut to it on the desktop: the name of one of the system's pictures (`"gear"`, `"notepad"`, `"package"` ...), or a drawing on a grid of 64 by 64, as in `clock`, `peek` and `pictures`: layers of one colour (`#RRGGBB`, or `tint` for the colour of text) made of `disc x y r`, `ring x y r w`, `line x1 y1 x2 y2 w`, `block x y w h r` and `outline`. Never an emoji: see the rule below the table. |
  | `single: "yes"` | There is one window of the program at a time: starting it again brings that window to the front. |
  | `opens: "txt, md"` | The endings of the files the program opens; `"*"` for every file. The File Explorer offers the program under "Open with" for them, and hands it the path of the file as its first argument. |
  | `needs: "clock >= 2.1.0, system >= 0.7.0"` | What has to be there before the program can be installed: other programs by their id, each with the first version that will do or without one, and `system` for DuffOS itself; 32 at most. See [What a program needs](packages.md#what-a-program-needs). |
  | `asks: "network, files-read"` | What the program may do beyond its window, its settings and its own folders. The user is asked once whether he allows it, and a call that needs a word he has not allowed, or that is not named here, answers `Error::NotAllowed`. The words: `files`, `files-read`, `documents`, `pictures`, `network`, `network-listen`, `programs`, `printer`, `camera`, `usb`, `microphone`. Without the line the program asks for nothing. See [What a program may do](permissions.md). |
  | `reaches: "api.example.com, *.example.com:443"` | Which servers the program uses, 16 at most. The user allows them when he installs it; about any other one he is asked. See [Which servers a program uses](permissions.md#which-servers-a-program-uses). |
  | `share: "no"` | The program shares nothing with a copy of itself. Without this line its code and its constants are in memory once, however often it runs, and every run is at a place of its own all the same. For a program that is told secrets, such as a password: a copy that somebody else has started could find out otherwise, by measuring how fast its own code is there, which part of it was used last. |
  | `about` | A sentence about the program. It goes into the package, and the Installer shows it, translated if the program has it in the language of the user. |

  **No emoji as icons** (a rule of the project). The picture of a program
  and every picture inside its window (on a button, in a list, beside an
  item of a menu) is one of the system's pictures (`gui::icons`, by name)
  or a drawing of the program's own, made of the shapes above. No emoji,
  and no other character, stands in for an icon; the font of the system
  has none of them. A picture the system lacks is drawn: as the program's
  own, or, for a program of the system, as a new picture in
  `crates/gfx/src/icons.rs` of the DuffOS repository.

* What the SDK offers: `env` (arguments, the path of the program, its current
  folder), `io` and the macros `print!` and `println!` (the output goes to
  whoever started the program: the window of the prompt, or the file after
  `>`), `fs` (whole files and parts of them, folders, the volume; `replace`
  puts a file in the place of another one in one step, so that a power cut
  leaves the old one or the new one whole; `sync` waits until everything is on
  the disk), `time`, `random` (see "Random numbers and universal time" below),
  `appearance` (how the user wants things to look) and `lang` (the texts in the
  language of the user; see "Themes" and "Texts in other languages" below),
  `notify` (telling the user something when the window is not in front; see
  "Notifications" below), `sound` (playing; see "Sound" below), `power` (the
  battery, the plug, the temperature and the brightness; see "The battery and
  the brightness" below), `mem`, `system` (the computer: its version, its
  processors, how its memory is used, `system::memory()`, how many touchpads
  there are), `cpu` (what the processor can do that not every one can),
  `process` (ending, starting another program, reading what it writes, waiting
  for it, and `set_level`, by which a program says that nobody waits for its
  work), `thread` and `sync` (several things at the same time; see "Threads"
  below), `registry` (the program's own keys, `apps/<id>/...`, and reading the
  settings of the system), `programs` (what a file says about its program, the
  programs the system knows, the kind of a file), `packages` (reading,
  installing and removing packages, who has signed one, and which programs need
  another: only a program of the system may write where they go; checking a
  signature takes the feature `signatures`), `library` (opening a library of the
  system; `web` does it by itself), `net` (the network; see "The network"
  below). With the feature `float` also `float::math`, and with the feature
  `web` also `web`, which fetches from the web (see "From the web" below). With
  the feature `catalogue` also `catalogue`, which fetches the list of what there
  is on the network, checks who has signed it and says what is newer than what
  is installed; `update/src/programs.rs` is the example.
* With the feature `gui` of the SDK: `gui::window` (the windows, their events,
  drawing into them, menus; see "Several windows" below), `gui::canvas`,
  `painter`, `font`, `theme` and `icons` (the drawing code the desktop itself
  draws with), `gui::resize` and `gui::view` (a picture made larger and
  smaller, and how it lies in a part of a window), `gui::widgets` (buttons,
  text fields, scroll bars, dialogs, which can carry a box to tick under their
  text, ask for a password (`Dialog::masked`) or stay with a bar for as long as
  something goes on (`Dialog::run_while`), the file picker, which reaches every
  disk and opens one that is closed, the chooser of "Open with", the panel to
  print, and `Slider`, a knob on a line for how loud, how bright or how far
  something is), `print` (see "Printing" below), `gui::text` (text that is
  being edited), `gui::keyboard` (the layouts the keyboard can have),
  `clipboard`, `drag` (things carried from one window to another with the
  mouse; see "Dragging" below), `files` (copying, moving and deleting with a
  report of what was done), `volumes` (sticks and other disks; see "Other
  volumes" below), and some that are for the programs of the system only:
  `boot` (how this system was started, in safe mode for instance, whether
  Secure Boot is on and who has signed the kernel, which version one could go
  back to, what the next start can be asked for and `set_next_start`, which
  asks for it once, and what the computer starts, as its firmware has it),
  `disk` (the disks as such: a program can read any sector, and write to the
  part it has claimed; Install DuffOS works with it), `usb` (devices on the USB
  that no driver of the system wants: a program takes an interface for itself
  and moves bytes over it, or takes the packets of a stream as they come
  (`Interface::stream`), each with its length and whether something was lost before
  it; the list is for every program, and one that is not of
  the system takes a device with the word `printer`, `camera` or `usb`;
  `prompt/src/usb.rs`, `print/src/usb.rs` and `camera/src/eye.rs` are the examples), `users` (who uses
  the computer, making and changing them, locking the screen, signing out; whoever is needed
  for it is asked by the system, and no password comes by the program),
  `bluetooth` (how the adapter stands, the devices that are paired and those
  that are near, looking for some, pairing, connecting and forgetting one;
  `settings/src/pages/bluetooth.rs` is the example, and it needs no `gui`),
  `rights` (having an administrator asked; see below), `update` (reading,
  checking and writing a new version of the system, `prepare`, which says
  whether the next start can try one that lies in `/System/Versions` and what
  it would cost, `enter`, which has it do so, `versions` and `go_back`, which
  name the ones that are there and return to the one before; `update/` is the
  example), with the feature `permissions`, `permissions` (what each
  program asks for and what was said to that; Settings and the Installer work
  with it), and, with the feature `disk-lock`, `disklock` (whether the disk of
  the system is encrypted, having its password or its recovery key changed, and
  the lock of a new encrypted volume; a recovery key as it is written down and
  typed back. The passwords are asked for by the system; Settings and Install
  DuffOS work with it).
* The keys a program is told of are those of the layout the user has chosen:
  `Key::Character` is the letter that came out, whatever key it is on, and
  Ctrl+Z is the key that says Z. The right Alt key, where it brings the third
  sign of a key, is no Alt for a program.
* A path that does not begin with `/` is read from the current folder of
  the program, which is the folder the prompt was in when it started it.
* A program begins with one thread and can start more, which run on as many
  processors as the computer has. Each may use the floating-point and vector
  registers, and finds in them what it left there, whatever other threads and
  programs do and whichever processor it goes on with; the scenarios of the
  system show that. The compiler does without them unless the program asks for
  them; see "Floating-point numbers" below.
* What a program writes to a file is on the disk some seconds later by
  itself. One that tells the user that something is safe calls `fs::sync`
  first, as Notepad does before it says "Saved".
* A program that panics, in whichever thread, prints where and why and ends
  with code 101, but for a thread that was begun to end alone (see "Threads"
  below). A program that does what it may not (touches memory that is not its
  own, runs an instruction that is the kernel's) is ended by the system, which
  writes the reason to the log and hands it to whoever started the program. If
  the program had a window, the desktop says so in a notification.
* **A program can be ended without having done anything wrong**, when the memory
  of the whole computer runs out. It is not asked, and what is not saved is
  lost. One of others goes before one of the system; among those one without
  unsaved work (`set_unsaved`) before one that has some, one that is behind
  before the one the user works in, and then the one that has the most memory.
  Before it comes to that, programs that want more memory get none, and what
  programs have not used for a while is moved to the disk, encrypted, if the
  computer has a partition for it (`system::memory()` says how much room there
  is and how much is taken). A program need not know of that; its memory comes
  back when it touches it, only later than usual.
* A program that is not of the system may do little without being allowed to:
  see [What a program may do](permissions.md).
* **A computer can have users**, and a program need not know. `/Home` is the
  home of whoever is signed in, in every path that a program names or is told,
  and `/System/Recycle` the bin of that one; the keys under `apps/<its id>/`
  are that user's too. So nothing of one user is found under these names by a
  program that another one has started, and what belongs to all users of a
  program has no place yet. Where the files really are (`/Users/anna`) is not
  worth writing down anywhere: it changes when the first user comes and when
  the last one goes. When a user signs out every program is asked to end as at
  a shutdown.
* **Files have an owner and rights** on a volume with DuffFS, which is what the
  system runs from unless it was installed with FAT32. A file that a program
  makes belongs to whoever is signed in, and in most programs that is all there
  is to it. `fs::access` says whose a file is and who else may read or change
  it, and `fs::set_access` changes that, for its owner or an administrator;
  both answer `Error::Unsupported` where nothing of the kind is kept, on FAT32
  and on every volume but the one of the system. `files/src/owners.rs`, with
  the boxes in *Properties*, is the example.
* **A program of the system that changes something for everybody**, or a file
  outside the home and `/tmp`, gets `Error::NotAllowed` on a computer with
  users. `rights::with_administrator(&said!("Change the size of the screen"),
  || ...)` does it, and if an administrator is what is missing has the system
  ask for one, with that reason, and does it again. The password goes to the
  system and to no program, a yes holds until the program ends, and what comes
  back after a no is `Error::Cancelled`, about which nothing is to be said. On
  a computer without users nobody is asked. A program from elsewhere cannot ask
  at all, and one that opens files of others for the user, as Notepad does,
  should not. A setting that is a matter of taste belongs to the user:
  `registry::settings_key(system::THEME)` says where it is to be written, and
  `system::read` looks in both places.
