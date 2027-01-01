# Permissions, servers and files

**Code:** `crates/permits/`, `crates/guard/src/rules.rs`, `crates/guard/src/grants.rs`, `sdk/src/volumes.rs`, `sdk/src/gui/widgets/picker.rs`, `DuffOS-Apps/peek/`

A program that is not of the system may do little without the user's word. This page says what it always may, how it
asks for more, and how it works with files that the user has chosen and with other disks. What the user sees of it is in
[permissions of programs](../guide/permissions.md).

## What needs no permission

* Its window, playing sound, the time, notifications, and having the system print or show something.
* The clipboard, while the keyboard is with one of its windows.
* Its registry keys, `apps/<id>/`. It can also read `types/...` and most of `system/...`.
* A folder for its data, `/Home/AppData/<id>`, which is made when it first writes there.
* Its own file, and the folder it was installed in.
* Reading `/docs`, `/samples` and most of `/System` and `/Apps`; reading and changing `/tmp`.
* Files the user has given it ([below](#files-that-the-user-chooses)).

## Asking for more

Name the words in the note of the program: `asks: "network, files-read"`.

| Word | What it is for |
|---|---|
| `files` | To read and change all files of the user, also on other volumes |
| `files-read` | To read them |
| `documents`, `pictures` | To read and change what is in this folder of the user |
| `network` | To connect to other computers |
| `network-listen` | To have others connect to this one |
| `programs` | To start other programs |
| `printer` | To use a printer on the USB directly. Printing through the system needs nothing |
| `camera`, `usb` | To use a camera, or another device on the USB |
| `microphone` | To record sound. The system does not record yet |

The Installer shows these as sentences before the program is installed, and again when a new version asks for more. A
program that is started from its file, or was installed from a catalogue, asks when it first does something of the kind:
the panel names all its words at once, and the call waits for the answer.

* **Treat `Error::NotAllowed` as an ordinary error, at every call.** The user can take a permission away while the
  program runs. Say what does not work, and go on with the rest. `fs::describe` gives the reason in the user's language.
* Ask for as little as you can. Files that the user chooses need nothing.
* `cargo xtask` refuses a word that does not exist. A program from before there were permissions counts as asking for
  `files`, `network`, `network-listen` and `programs`.
* A program that another one starts has at most the permissions of that one, also through a script or the prompt.
* The answer belongs to the program, not to its name. A signed program keeps it in its next version with the same key.
  An unsigned one counts as another program once its file has changed, unless the Installer replaced it.
* Where nobody can answer, as in safe mode, nothing is allowed and nothing is remembered.
* Only programs of the system can write `.profile` in the home folder (the first commands of the prompt) and shortcuts
  (`.link`), whatever the user has allowed or chosen: the system starts what stands in them.
* No permission opens `/System`, `/Apps`, the settings of the system or the keys of another program for changes, or the
  files of another user.

## Which servers a program uses

The firewall asks the user about each server a program wants to reach for the first time. Name yours, and they are
allowed when the program is installed:

```rust
asks: "network",
reaches: "api.example.com, *.example.com:443",
```

* At most 16: a name, an address, or `*.` before a name with at least two parts. Behind it may stand a port, a range
  (`5000-5010`) or `web` (80 and 443).
* `*` alone and devices in the user's own network, such as `192.168.1.20`, cannot be named. The user is asked about
  them.
* Treat `Error::Blocked` like `Error::NotAllowed`. It can come while a connection stands. A program that listens is not
  told that the firewall lets nobody in.

## Files that the user chooses

A program may use the files its user points at: those named behind it when it is started (`env::arguments()`), dropped
on its window (`drag`), pasted into it (`clipboard::files()`), or chosen in the panel of the system:

```rust
use duffos_sdk::gui::widgets::{pick_file, pick_folder};

// "Open". With `true` and a name it is "Save as". The closure paints the window behind the panel.
if let Some(path) = pick_file(&window, &mut |canvas| app.paint(canvas), false, "/Home/Documents", "") {
    app.open(&path);
}
// All that is in the folder comes with it.
if let Some(folder) = pick_folder(&window, &mut |canvas| app.paint(canvas), "/Home") {
    app.show(&folder);
}
```

* The program may read and write such a file as long as it runs, if the user may.
* Write to exactly that path, or to that path with `.part` behind it and then rename it. Any other name beside it is
  closed.
* While files are only carried over the window, you can read their names. You can open them once they are dropped.
* A path kept for the next start ("Recent files") is closed then. Ask for `files-read`, or have the file chosen again.
* A name from "Save as" can become a folder, with all that the program puts into it.

`peek/` is the example.

## Sticks and other disks

The files of an open volume are in `/Volumes/<name>`, and `fs` works there as everywhere. Your program needs `files` or
`files-read` for them, or a file that the user has chosen; the file picker reaches every disk. A stick that is plugged
in is opened by the system. For more there is `volumes` (feature `gui`):

```rust
for volume in volumes::list()? {
    if volume.can_be_opened() {
        volumes::open(volume.id)?;
    }
}
```

* **Any call can fail because the stick is gone.**
* **A disk can take seconds to answer.** Do not let the window wait: `volumes::Asked::send` has a thread ask and then
  calls you.
* `fs::rename` and `fs::replace` do not work between volumes (`Error::OtherVolume`). Copy, call `fs::sync`, then remove
  the first file.
* If a volume is encrypted (`needs_password`), `open` has the system ask the user, and answers `Error::Cancelled` if he
  does not want to. Open one only when somebody is there who asked for it.
* The Recycle Bin is on the volume of the system. What is deleted from another one is gone.
* Show people disks, not the folder `/Volumes`: `for_people` gives the volumes to show, `title`, `place` and `remark`
  the words, and `hide_their_folder` takes the folder out of a list.
* `eject` closes one volume and makes its disk ready to be taken out, `take_out` closes all volumes of a disk. Both are
  refused while something is in use. `check` looks for damage, and `report` says what was found. `repair` and
  `look_again` are for programs of the system.

`explorer/src/disks.rs` is the example with a window, the commands `disks`, `eject` and `check` in `crates/shell/` those
without.
