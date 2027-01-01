# File Explorer

**Code:** `DuffOS-Apps/explorer/`, `DuffOS-Apps/files/`, `crates/explorer/`, `crates/registry/src/types.rs`

The File Explorer shows your files and folders, and opens, copies, moves, renames and deletes them. Open it from the Menu, or
with the icons *Computer*, *Home* and *Documents* on the desktop.

![The File Explorer showing the folder Documents](../pictures/file-explorer.png)

(The picture is from an older version. *Desktop* is now only a folder in Home, and not a place at the left.)

## The window

* **At the left, the places:** Home, Documents, Pictures, Computer and Recycle Bin. *Computer* shows the disks, with the room
  that is left on each; see [Sticks and disks](sticks-and-disks.md). The bin is in
  [Desktop icons and the Recycle Bin](icons-and-recycle-bin.md).
* **At the top:** back, up, the way to the folder (click a step to go there), **New** for a folder or a text file, and the
  search box.
* **The list:** click a heading to sort by it, and again to turn the order around. Folders always come first. A narrow window
  leaves out the kind, then the date.

Just type to search: the list then shows only the names in this folder that contain what you typed. Escape shows all again.
The list follows by itself what other programs do in the folder.

## Opening a file

Double-click it, or press Enter. The ending of the name says what happens:

| File | What opening it does |
|------|----------------------|
| text (`.txt`, `.md`, `.log` and others) | opens in Notepad |
| picture (`.bmp`, `.png`, `.jpg`, `.jpeg`, `.gif`) | opens in Pictures |
| PDF document (`.pdf`) | opens in the PDF Viewer |
| music (`.mp3`, `.flac`, `.ogg`, `.oga`, `.wav`) | plays in Player, and the rest of its folder after it |
| archive (`.zip`, `.tar`, `.tar.gz`, `.tgz`, `.gz`) | opens in Archive |
| program (`.app`) | starts |
| package (`.duff`) | opens in the Installer; see [Programs](programs.md) |
| new version of DuffOS (`.dsu`) | opens in [Programs and Updates](updates.md) |
| shortcut (`.link`) | opens what it leads to; *Properties* say where that is |
| anything else | lets you choose a program |

To use another program, choose **Open with...** in the menu of the file. Tick *Always open ... files with this program* to keep
the choice for this ending.

![The chooser of "Open with" for a text file](../pictures/open-with.png)

DuffOS also looks at what is in a text file, a program, a package or a shortcut. If that does not fit the name, it does not open
the file and says what it found. A text called `letter.app` is not started, and *Open with* does not change that.

## Keys

| Key | What it does |
|-----|--------------|
| arrows, Page Up, Page Down, Home, End | move the selection |
| Enter | open |
| Backspace or Alt+Up; Alt+Left | the folder above; back |
| F2 | rename |
| Delete | move to the Recycle Bin, without a question |
| Shift+Delete | delete for good, after a question |
| Ctrl+C, Ctrl+X, Ctrl+V | copy, cut, paste |
| Ctrl+Shift+V | paste, and move what was copied on another disk |
| Ctrl+Shift+N | new folder |
| Ctrl+F | the search box |
| Alt+Enter | properties: kind, size, dates, owner and rights |
| Shift+F10 | the menu of what is selected |
| F5 | read the folder again |
| Escape | stop a long copy, move or deletion. What is done stays; of the file it was at, no half is left |

The menu of the right mouse button has the same, and *Shortcut on the desktop*. You can also
[drag](input.md) files to folders, to the desktop and to other programs.

**On a stick or a second disk there is no Recycle Bin:** Delete asks, and then the files are gone.

## Several files at once

| To | Do this |
|----|---------|
| add or remove one | Ctrl+click; or Ctrl+Up and Ctrl+Down, then the space bar |
| take everything up to one | Shift+click, or Shift+Up and Shift+Down |
| take everything, or nothing | Ctrl+A, Escape |

Open, Cut, Copy, *Compress to ZIP*, Delete and *Properties* then work on all of them. You can rename only one at a time and open
eight at most.

## Archives

The menu of the right mouse button packs and unpacks:

* **Extract here** unpacks an archive where it lies. If it holds more than one thing, they get a folder of their own.
* **Extract to "..."** always makes the folder.
* **Compress to ZIP** makes an archive of what is selected, beside it.

A small window shows how far it is, and you can go on working. If a name is taken, it asks: *Replace*, *Skip*, *Keep both* or
*Cancel*; *For all that follow* gives the same answer to the rest. To look into an archive, double-click it; see
[Archive](small-programs.md#archive).

## Rights

Each file on a DuffFS disk belongs to somebody. *Properties*, **Rights...** has these switches:

| Switch | What it means |
|--------|---------------|
| You can change it | without it, you cannot change the file by mistake |
| Others can read it, Others can change it | only on a computer with several [users](users.md) |
| The same for everything in it | on a folder |

Deleting and renaming need the right to change the *folder*, not the file. To keep a file from being deleted, protect the folder
it is in.

Disks with FAT32 have no owners and rights, and on a stick or a second disk DuffOS does not apply them. At the prompt the
command is `rights`; see [Command Prompt](command-prompt.md).

## What is where on the disk

| Folder | What it holds |
|--------|---------------|
| `/Home` | your files, with `Desktop`, `Documents` and `Pictures`. With [users](users.md), each has a folder in `/Users`, and `/Home` is your own |
| `/Home/AppData` | what each installed program keeps; see [Permissions](permissions.md) |
| `/Apps` | the programs you installed |
| `/Volumes` | the open sticks and other disks, a folder for each |
| `/docs`, `/samples` | the texts about the system; files and programs to try |
| `/System/Apps`, `Libraries`, `Languages`, `Fonts` | the programs of the system and what they need |
| `/System/Registry` | [the registry](registry.md) |
| `/System/Logs` | [the log](log.md), and the reports of failures and of checks of the disk |
| `/System/Certificates`, `/System/Keys` | your certificates for the [network](network.md); the makers of [programs](programs.md) you trust |
| `/System/Versions` | the versions of DuffOS that the computer can [start](starting.md) |
| `/Recovered` | files that a repair found without their folder |

These folders have the same names in every language. The places at the left are translated, so *Documenti* leads to `Documents`.

## See also

`/docs/explorer.txt` on your system describes every part of the window.
