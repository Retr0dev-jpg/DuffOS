# What a program may do

The programs in `/System/Apps` may do what the user may do. Every other
program, whether it was installed or is started from its file, has this without
asking:

* its window, sound that it plays, the time, notices, and having the system
  print or show something;
* the clipboard, while the keyboard is with one of its windows;
* its keys in the registry, `apps/<its id>/`, and a folder for its data,
  `/Home/AppData/<its id>`, which is made when it first writes something there.
  Of the registry it can read `system/...` and `types/...` besides; the keys of
  another program it does not even see;
* its own file, and the folder it was installed in;
* `/docs`, `/samples` and most of `/System` and `/Apps` to read, and `/tmp` to
  read and to change;
* the files that the user has given it ([Files that the user
  chooses](#files-that-the-user-chooses)).

For anything else the line `asks` has to name one of these words:

| Word | What it is for |
|---|---|
| `files` | To read and to change all files of the user, those on a stick and on other volumes too. |
| `files-read` | To read them, and no more. |
| `documents`, `pictures` | To read and to change what is in this folder of the user. |
| `network` | To connect to other computers. |
| `network-listen` | To have others connect to this one. |
| `programs` | To start other programs. |
| `printer` | To use a printer on the USB directly. Printing over the system takes no permission. |
| `camera`, `usb` | To use a camera, or another device on the USB. |
| `microphone` | To hear what is said in the room. The system does not record sound yet. |

The user reads your `asks` line in the Installer before he installs the program,
as sentences, and again when a new version asks for more. A program that is
started from its file, or that *Programs and Updates* has installed from a
catalogue, asks when it first does something of the kind: the panel of the system
names all its words at once, and the call waits until there is an answer. Ask
for as little as you can: files that the user opens, drops, pastes or chooses
need no permission at all. Whatever you ask for can be switched off in Settings
while the program runs. So treat `Error::NotAllowed` like any other error, at
every call and not only at the first: say what does not work without it, and go
on with the rest. `fs::describe` puts the reason behind it, in the language of
the user.

* A word that does not exist is found when the program is built: `cargo xtask`
  says which ones there are. A program that was built before there were
  permissions counts as one that asks for `files`, `network`, `network-listen`
  and `programs`.
* A program that another one has started has at most the permissions of the one
  that started it. If a script or the Command Prompt stands between the two,
  that changes nothing.
* The answer belongs to the program and not to its name. What was allowed to a
  signed program holds for its next version, if that has the same key. One that
  nobody has signed is another program as soon as its file has changed, unless
  the Installer puts it in the place of the one before.
* Where nobody can answer, in safe mode for instance, nothing is allowed, and
  nothing is remembered.
* No permission lets a program change `/System`, `/Apps`, the settings of the
  system or the keys of another program, or leads it to the files of another
  user. Those are for the programs of the system.

# Which servers a program uses

The firewall of DuffOS asks the user about every server that a program wants to reach for the first time. If your
program uses the network, say in its note which ones it needs, below `asks`:

```rust
asks: "network",
reaches: "api.example.com, *.example.com:443",
```

Whoever installs the program sees these servers and allows them with it, and is not asked while it runs. About any other
server he is asked the first time. Without the line he is asked about each.

* At most 16, with commas between them: a name, an address, or `*.` before a name with at least two parts, for all that is
  below it. Behind it, if you want to be that precise, a port, a range (`5000-5010`) or `web` (80 and 443).
* `*` alone cannot be asked for, nor can a device in the network of the user, such as `192.168.1.20`: nobody
  can know that one beforehand, so he is asked.
* A version that names more servers shows the new ones when it is installed.
* `cargo xtask pack`, `cargo xtask release` and `cargo xtask port` say what is wrong with the line. In a `port.txt` it is
  `reaches = ...`.
* Treat `Error::Blocked` like `Error::NotAllowed`: the user has said no, or takes back what he had allowed while the
  connection stands. A program that listens is not told that nobody may come in.

# Files that the user chooses

Most programs need no permission for files. The user gives a program the files
he points at: those that are named behind it when it is started
(`env::arguments()`), those he lets go over its window (`drag`), those he
pastes into it (`clipboard::files()` after Ctrl+V, Shift+Insert or an item of
its menu), and what he chooses in the panel of the system:

```rust
use duffos_sdk::gui::widgets::{pick_file, pick_folder};

// "Open". With `true` and a name it is "Save as". The closure paints the
// window behind the panel.
if let Some(path) = pick_file(&window, &mut |canvas| app.paint(canvas), false, "/Home/Documents", "") {
    app.open(&path);
}
// All that is in the folder comes with it.
if let Some(folder) = pick_folder(&window, &mut |canvas| app.paint(canvas), "/Home") {
    app.show(&folder);
}
```

The program may read and write such a file for as long as it runs, if the user
himself may. Write to exactly the path that you were given, or to that path with
`.part` behind it, and then rename it: any other name beside it is closed.
While files are only carried over the window, you can read their names, and
open them after they were let go. If you keep a path for the next start
("Recent files"), ask for `files-read` or have the user choose the file again.
A name that the user has given in "Save as" can become a folder as well, with
all that the program puts into it.

The panel is a program of the system and no part of yours: nobody but the user
can choose something in it. `peek` is the example.

# Other volumes

A stick, or another disk, has its files in `/Volumes/<name>` as long as its
volume is open, and `fs` works with them as with all others. A stick that is
plugged in is opened by the system; the program need not know. What it may want
to know is in `volumes`, with the feature `gui`:

```rust
use duffos_sdk::{println, volumes};

for volume in volumes::list()? {
    if volume.can_be_opened() {
        volumes::open(volume.id)?;
    }
}
println!("{}", volumes::of("/Volumes/STICK/notes.txt")?.name);
```

* **One that DuffOS has encrypted needs its password** (`needs_password`). A
  program does nothing about that: `open` has the system ask the user, however
  long he takes, and answers `Error::Cancelled` if he leaves the question. So a
  program does not open such a one when nobody is there who has asked for it. It
  is closed when it is ejected and when the user signs out.
* **A file cannot be renamed from one volume to another**: `fs::rename` and
  `fs::replace` answer `Error::OtherVolume`. Whoever moves something copies it,
  waits with `fs::sync` until the copy is on its disk, and removes the first
  one only then; the library `files` and `mv` at the prompt do that.
* **A stick can be gone at any moment.** Every call says so with an error, and
  the path is not there any more later on. A program that has read a file whole
  notices nothing.
* A program that is not of the system sees the files there only with the
  permission `files` or `files-read`, or where the user has pointed at one of
  them ([What a program may do](#what-a-program-may-do)).
* `volumes::eject` closes one and has its disk ready to be taken out, if no
  other volume of it is in use, and is refused while somebody uses it;
  `take_out` closes all of them. `check` looks for damage and comes back at
  once; `Volume::progress` says how far it is, `report` what was found.
  `repair` and `look_again` are for the programs of the system, and a repair
  takes an administrator where there are users (`rights::with_administrator`).
  `close` closes a volume and leaves its disk where it is, for one that writes
  to the disk itself.
* **People see disks and not `/Volumes`.** `for_people` gives the volumes to be
  shown, in the order of the File Explorer; `title` says what one is called,
  `remark` in a few words why it cannot be opened or written to, `place` on
  which disk it is, and `can_be_taken_out` whether *Safely remove* makes sense.
  A program that shows folders takes that one out of the top with
  `hide_their_folder`. One that only opens and saves files needs none of this:
  the file picker does all of it.
* **A disk can take many seconds to answer**, and a window should not stand
  still meanwhile. `Asked::send` has a thread ask, `list` or `open` for
  instance, and call something when the answer is there, which wakes the window
  (`Window::poster`); `answer` waits for it for as many milliseconds as one
  says. The File Explorer waits for 150, so that nothing flickers with a disk
  that is quick.
* The Recycle Bin is on the volume of the system, and nothing from another one
  goes into it: `files` asks whether it is to be deleted for good.
* `explorer/src/disks.rs` is the example with a window; the commands `disks`,
  `eject` and `check` (`crates/shell` of the system) are those without.
