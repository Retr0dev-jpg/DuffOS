# DuffOS phase 5 plan: a desktop to arrange, and a start without windows

Written on 2026-12-07, after phase 4 (version 0.4.0; commit `f6247e1` on
`main`, made and pushed the same day, after this plan was first written, so
everything `git diff` shows from here on is this phase alone; the programs
of 0.4.0 are commit `f9c4372` of a repository of their own, `DuffOS-Apps`
on GitHub, in the folder `DuffOS Apps`). **This is a proposal: nothing of
it is built until the user has agreed to it.** `PLAN.md` stays as the
record of phase 4; `PROGRESS.md`
is the working log and gets a section for this phase when the work begins.
Where a decision here turns out to be wrong, change it here, say why in
`PROGRESS.md`, and note it in the README.

On 2026-12-09, with milestones 1 to 5 built and checked, the user asked
for one thing more: files dragged from one window to another, as a thing
of the system. It is "Milestone 6" below, which stands by itself: what
was asked, what was agreed, the design, the order of the work and what
it is done by.

## What was asked

Request of 2026-12-07, in Italian. In short:

- the desktop is to be arranged like the desktop of any system: icons can
  be made, moved and deleted;
- operations on several things at once;
- a recycle bin;
- shortcuts, so that an installed program can have one on the desktop that
  starts it;
- the system starts with programs already open, and that is wrong: "when I
  switch Windows on I do not find programs open";
- "this may bear on the tests too".

The word was "design", and "we": this file comes first, to be read and
corrected.

## Rules that still hold

Everything under "Rules that still hold" in `PLAN.md`: Rust only, x86_64,
English everywhere, every new part in the boot and shutdown logs, steps
that are run before they are called done, `PROGRESS.md` kept up, integer
arithmetic, one calm look. And about the machine: no commit, push or tag
unless the user says so; nothing downloaded or installed without a yes;
never two `cargo` commands at once; no edits to sources or `rootfs/` while
scenarios run.

New for this phase:

- **Whatever the mouse can do on the desktop, keys can do too.** VMware is
  driven by keyboard only on this machine, so a thing without a key would
  be tested in QEMU alone. The table under "Choosing several" is part of
  the design, not an extra.
- **Deleting is the same everywhere.** The File Explorer and the desktop
  call the same code, ask the same questions and write the same records.

## Starting point (read in the code on 2026-12-07)

- **The icons are kernel code and a fixed table.** `kernel/src/gui/
  desktop.rs` (2558 lines: window manager, taskbar, Menu, icons) has
  `const SHORTCUTS: [Shortcut; 6]`: Computer, Home, Documents, Notepad,
  Command Prompt, Settings, in two columns at the right edge. A click
  marks one, a double click opens it, the right button offers "Open".
  They have no keys at all. Settings can switch all of them off
  (`system/desktop/icons`).
- **The menu of the right button on the desktop** offers the first three
  programs of the Menu and "Show the desktop". It does not follow the
  registry.
- **Two programs are open after every start.** `start_desktop` in
  `kernel/src/main.rs` starts a File Explorer on `/Home` at the top left
  and a Command Prompt at the bottom right, each at a place and a size it
  works out from the screen, before the desktop shows. The log then says
  "Started window manager (2 windows ...)" and "Started desktop (1280x800,
  2 windows)".
- **Keys go to the window in front.** With no window they go nowhere,
  apart from the desktop's own (Alt+Tab, Alt+F4, the System key and
  Ctrl+Esc for the Menu, Ctrl+Shift+Esc).
- **The File Explorer** (`DuffOS Apps/explorer`, 1904 lines, and
  `crates/explorer`) copies, cuts, pastes, renames, deletes, makes folders
  and text files, shows properties, opens a file by its kind and follows
  the volume when it changes. It marks **one** entry at a time. Its
  clipboard and `ops::paste` already take several paths. **Delete is
  final**: "It cannot be brought back."
- **No kind of file is a shortcut.** `duffos_registry::types` knows text,
  programs (`.app`), packages (`.duff`), pictures, and "a file".
- **A move inside the volume is one call** (`rename` takes another folder
  too), so putting a thing aside costs no copying.
- **A program has one window**, which the system makes from the note of
  the program's file before the program runs. Questions are painted
  inside that window (`sdk/src/gui/widgets.rs`: `Dialog`).
- **Only programs from `/System/Apps` may change `/System` and `/Apps`**
  (`may_change` in `kernel/src/user/syscall.rs`).
- **A name in a key of the registry** is letters, digits, blanks and
  `-_.`, 48 bytes at most: the name of a file cannot be part of a key.
- **Tests.** 104 scenarios, 34 minutes for all. 88 of them begin with
  `wait-serial "shell? /> "`: they type at the Command Prompt that is
  open and in front. 62 wait for `explorer| /Home: 2 items`, the line of
  the File Explorer that is open. 35 use the mouse (399 lines), 34 of
  them on the two windows where the start puts them. 18 name `focus 2`,
  17 "2 windows". 434 + 5 tests on the build machine.

## Decisions

Who decided what. On 2026-12-07 the user read the proposal with its open
points and answered "Sì, procedi" to the question whether the design was
right with the choices proposed: everything marked "agreed" below was
proposed here and accepted then.

| Decision | Whose |
|---|---|
| Icons can be made, moved, deleted; several at once; a recycle bin; shortcuts; no program open after the start | the user |
| The things on the desktop are the files of a folder, `/Home/Desktop` | agreed |
| A shortcut is a small text file with the ending `.link` | agreed |
| The bin is a folder, `/System/Recycle`, with one record for each thing | agreed |
| Delete puts a thing into the bin without a question; Shift+Delete asks and is final | agreed |
| **The icons are drawn by a program, not by the kernel** (open point 1) | agreed |
| **The 88 scenarios of before keep their two windows through a feature of test builds; every new scenario starts as the user's system does** (open point 2) | agreed |
| The seven icons of a new volume, and that they stand at the right edge | agreed |
| The order of the milestones, and everything under "How" | Claude's, written before the work: change it where the code shows a simpler way, and say so |

## The design

### Where the things on the desktop live

The desktop shows the folder **`/Home/Desktop`**. Every file and folder in
it is an icon; nothing else is. The File Explorer shows the same folder
("Desktop" becomes one of its places), and what one of the two changes
the other shows at once, the way two File Explorer windows already do.
A text saved to `/Home/Desktop` from Notepad appears on the desktop.

A new volume carries seven shortcuts there: **Computer, Home, Documents,
Recycle Bin, Notepad, Command Prompt, Settings**: the six icons of 0.4
and the bin. A volume of 0.4, which has no such folder, gets it with the
same seven at the first start. They are files like any others: they can
be renamed, moved into the bin and brought back. Settings, page
"Desktop", gets a button that puts the missing ones back.

**Places.** Icons stand in the cells of a grid (96 by 88 pixels, as
today), counted from the top right corner, where the icons are today.
The place of an icon is kept in the registry, in the branch of the
program that draws them: `apps/desktop/places/<column>.<row> = <name>`.
One key for a cell, so no two icons can have the same place, and a name
is a value, which may hold any character. An icon that has no place yet
takes the first free cell and keeps it. `reg apps/desktop` shows the
lot, which is also how a scenario checks it.

**Another size of the screen.** A cell that the screen does not have is
not forgotten: the icon is shown in the nearest free cell, and its key
stays, so that going back to the larger screen puts everything where it
was. A place is rewritten only when the user moves the icon. If there are
more icons than cells (the smallest screen has 24), the rest is not
shown; the menu of the desktop says how many there are and opens the
folder in the File Explorer.

**Icons switched off** (`system/desktop/icons = no`): nothing is drawn
and nothing is lost; the menu of the desktop is still there and can
switch them on again.

### Shortcuts

A shortcut is a file whose name ends with **`.link`** and which holds a
few lines of text:

```
DuffOS shortcut 1
program = clock
```

```
DuffOS shortcut 1
target = /Home/Documents
icon = documents-folder
```

- `program` names a program by the id the registry knows it by. That is
  what a shortcut to an installed program holds: it still works after a
  newer version was installed over the old one.
- `target` names a file or a folder by its path. Opening the shortcut is
  opening the target: a folder in the File Explorer, a text in the
  program for texts, a program by starting it.
- `icon` is optional: a picture of the system by its name, or a drawing,
  as in the note of a program. Without it the shortcut shows the picture
  of what it points to. Every shortcut has a small arrow in a corner of
  its picture.

It is a kind of file like the three the system already checks: the first
line is its signature, and a text that is merely called `.link` is
refused with the message that names both ("... is called a shortcut ...
What it holds is text"). The desktop shows the name without the ending;
the list of the File Explorer shows it whole, with the kind "Shortcut".
Properties say what it points to.

**When the target is gone** (a program that was uninstalled, a file that
was deleted) the shortcut shows a picture with a warning mark, and
opening it says what is missing and offers to delete the shortcut.
Uninstalling a program takes away the shortcuts **on the desktop** that
name it; one that the user copied elsewhere stays and is shown as broken.

**Where a shortcut to an installed program is made:**

1. the Installer's question has a box "Put a shortcut on the desktop",
   ticked;
2. Settings, page "Apps": a button beside "Uninstall";
3. the File Explorer: "Shortcut on the desktop" in the menu of every file
   and folder (for a program the registry knows, the shortcut names the
   id; for anything else, the path);
4. the desktop: "Paste shortcut", for what was copied.

The Menu itself is not one of the places in this phase (see "Not in this
phase").

### The Recycle Bin

**Where.** `/System/Recycle`, made when it is first needed. Each thing
that is deleted gets the next free number `n`:

```
/System/Recycle/<n>.txt          the record: where it was, when it went
/System/Recycle/<n>/<its name>   the thing itself, moved, not copied
```

A folder for each thing: two things with the same name never meet, and a
person who looks into the folder with the prompt finds every file under
its own name. Under `/System`: only programs of the system can put a
thing there, bring it back or empty the bin; what any other program
deletes is gone, as it is in every system. So is `rm` at the prompt.

**The steps, each of which can be the last before the power goes:**

| | Steps | A cut leaves |
|---|---|---|
| Delete | make folder `n`; write the record; move the thing in | the thing still at its place; a record and an empty folder |
| Bring back | make the folders of the old place where they are gone; move the thing back; remove the record; remove folder `n` | the thing at its old place; a record and an empty folder |
| Delete for good, empty | remove what the folder holds; remove the folder; remove the record | a thing that is partly gone and still listed |

Whoever reads the bin tidies it by three rules: a record with nothing in
its folder is removed with the folder; a folder that holds something but
has no record that can be read is kept and listed without a past (it
comes back to `/Home`); an empty folder without a record is removed.
Nothing a user deleted is ever removed for want of a record. This needs
no journal: every state says by itself what it is. The code is one crate,
tested on the build machine with the power going after every single step,
the way `crates/pack` tests an installation.

**What the user sees.**

- Delete (the key, the menu, dropping on the bin) moves what is chosen to
  the bin and says so in a line ("Moved 3 things to the Recycle Bin."),
  without a question. Shift+Delete asks and is final.
- The Recycle Bin is an icon on the desktop (empty or full) and a place
  in the File Explorer. Its list shows each thing by its name, where it
  was, when it was deleted and how large it is. "Restore", "Delete for
  good", "Empty the Recycle Bin" (the last two ask, with how many things
  and how much they hold). A thing in the bin is not opened: it is
  brought back first.
- **The same name at the old place:** a question, "Keep both" (the one
  that comes back gets "... - restored" in its name) or "Cancel".
- **A full volume:** moving needs no room for the thing, but one piece of
  the volume each for the folder and the record. If there is not even
  that: "The volume is full: ... cannot go to the Recycle Bin. Delete it
  for good?"
- **Never in the bin:** what lies under `/System` and `/Apps`, and what
  lies in the bin itself. Deleting there asks and is final, as today.
- There is no limit to what the bin holds, and it is never emptied by
  the system.

### Choosing several, and acting on them

One model for both views (`crates/explorer`): a set of chosen entries, a
mark that the keys move, and the entry a Shift starts from. What is
chosen stays chosen across a reading of the folder, by name.

| With the mouse | With the keys |
|---|---|
| a click on an icon: it alone is chosen | the arrow keys; a letter goes to the next icon whose name begins with it |
| Ctrl+click: one more, or one less | Ctrl+arrows move the mark and leave what is chosen; Space takes the marked one in or out |
| Shift+click: everything from the last one to this | Shift+arrows |
| a frame drawn on the empty desktop | Shift+arrows; Ctrl+A for all; Esc for none |
| a double click | Enter |
| the right button | the menu key, or Shift+F10 |
| dragging what is chosen to other cells | Alt+arrows: one cell at a time |
| dragging onto a folder, onto a shortcut to a folder, onto the bin | Ctrl+X, Enter on the folder, Ctrl+V; Delete |
| a click on the empty desktop gives it the keyboard | Ctrl+Alt+D shows the desktop and gives it the keyboard; again brings the windows back |

Open, Cut, Copy, Paste, Delete and Properties act on everything that is
chosen (Properties of several: how many, and what they hold together);
Rename (F2) on one. On the desktop a name is typed in place, under the
icon, and a new folder or text file appears with its name ready to be
typed over. The list of the File Explorer gets the same choosing by
click, Ctrl, Shift, Ctrl+A and Space; the frame and the dragging are the
desktop's only.

The menu of the empty desktop: New (Folder, Text file), Paste, Paste
shortcut, Arrange (by name, by kind), Refresh, Show the icons, Settings.
The three programs it offers today go: they are icons and in the Menu.

### Who draws the icons

The largest choice. Two ways.

**A. The kernel goes on drawing them.** `desktop.rs` learns to read a
folder, to know kinds and pictures, to choose several, to draw a frame,
to move icons. But it would also need what it gave away in phase 4: a
field to type a name into, questions with buttons, a panel for
properties, and the copying and removing of whole folders with a way to
stop them. That is a second File Explorer inside the kernel, about two
thousand lines, where a mistake stops the whole system and a slow disk
stops the pointer. It costs no new kind of window and no memory, and
icons would show even when no program can be started.

**B. A program draws them** (proposed). A seventh program of the system,
**Desktop** (`DuffOS Apps/desktop`, `/System/Apps/desktop.app`, not in
the Menu). Its note asks for the desktop in place of a window of a size
(`window: "desktop"`), and the system gives that to a program from
`/System/Apps` only, and to one at a time. The kernel keeps what it has:
windows and their frames, the taskbar, the Menu, notices, the pointer.

What B costs:

- *In the kernel:* a window that is the background: as large as the
  desktop, without a frame, behind every other, with no button on the
  taskbar, not in Alt+Tab, not counted, not closed by Alt+F4. It has the
  number 0, so that the windows of programs are numbered as before. It
  gets the keyboard when no window is in front, after a click on it, and
  with Ctrl+Alt+D. The right button on the background goes to the
  program. About 230 lines of icon code leave `desktop.rs`, about as many
  come for this.
- *Memory:* the kernel holds the picture of that window like that of any
  other: 3.7 MiB at 1280x800, 7.6 MiB at 1920x1080, 1.1 MiB at 640x480.
  The program does not keep a second one: it draws the cells that
  changed and hands each over (a second form of the drawing call, for a
  picture that is only as large as the rectangle). Two programs fewer
  at the start give back more than that at the usual size. Measured in
  milestone 2 and written down; the scenarios about too little memory
  are rewritten from what is measured, as in every phase.
- *One code for files:* what the File Explorer does with files, with its
  questions and messages, moves into a library of `DuffOS Apps` that both
  programs use. That is where "deleting is the same everywhere" comes
  from.
- *Questions:* the Desktop has no window to ask in, and a question
  painted on the background could lie behind an open window. A small
  eighth program of the system, **Message** (`message.app`), shows a
  question or a list of facts in a window of its own and ends with the
  number of the button. The Desktop starts it and waits. Names are typed
  in place and need none.
- *When it falls:* a Desktop that the system had to end is started again,
  three times in a minute at most; after that the log and a notice say
  that the icons are gone until the next start. Without it the desktop
  is the plain colour, and the Menu and the windows work.
- *Without a volume* there is no file to start it from: the plain
  colour, and the Command Prompt the kernel carries, as today.

B is proposed because phase 4 ended with "no program is kernel code",
because everything the icons need already exists as code of programs,
and because a fault in it then costs the icons for a second and not the
system.

### A start without windows, and the tests

**The system.** `start_desktop` starts no File Explorer and no Command
Prompt. The log says so in the same lines as before ("... no window is
open"). The user opens what they want from the icons or the Menu. One
case stays: without a volume the kernel starts the Command Prompt it
carries, because there is nothing else to work with.

**The tests.** Two ways to give a scenario its prompt.

*Way 1: every scenario opens what it needs, as a user would.* Ctrl+Esc,
three times Down, Enter opens a prompt. But the windows then stand where
the desktop puts new windows, not where the start put them: the 34
scenarios that use the mouse on those two windows have about 400 lines
with places in them, each to be worked out again and proved by a run. The
other 54 need their first lines and every `focus 2`, `window 1`, "2
windows" changed by hand.

*Way 2 (proposed): a feature of test builds, `start-windows`.* It keeps
the forty lines that open the two windows as 0.4 did, behind a switch
that only a test build has, like `test-mirror` and `crash-test`. The 88
scenarios get the word added to their line of features, by one command,
and stay as they are. **The reason for the difference:** those scenarios
test the programs, the disks, the faults and the shutdown, not the
start; writing them again would buy nothing they do not already show and
would put 400 hand-measured places at risk. What a user's system does at
its start is tested by scenarios of its own, which have no such feature:
every scenario written from this phase on (they are named `p5-*`), and
the ones about the start itself. The release never has the feature; the
build tool refuses to make a release with it.

What the tests cost under way 2:

| What | Scenarios | How |
|---|---|---|
| `start-windows` in the line of features | 88 | one command; nothing else in them changes for it |
| `/Home` holds three folders, not two: `explorer| /Home: 2 items` | 62 | one command |
| the rows of `/Home` below "Desktop" are one further down | about 10 | by hand, from the failing run |
| the icons, the menu of the desktop, a click on the background | `p3-desktop-icons`, `p2-desktop`, and one line each in `p4-registry-damaged` and `p4-registry-desktop` | rewritten as `p5-*`, or corrected |
| a program more is started before the others | 6 (29 lines name a program by number) | by hand |
| the numbers of the volume (free space, count of files) | about 14 | from the log of the failing run, as in phase 4 |
| too little memory | `m7-memory-*`, 3 or 4 | measured, rewritten |
| a number that comes from the size of a program ("takes 103 KB", "1 file, 71 KB", "376 KiB", 72632 bytes) | 10 (14 lines) | from the log of the failing run; they move with a change to a program and may move with one to the SDK, which every program holds |
| new scenarios | about 14 | written with the milestones |

A new scenario waits for no size of a program: the size changes with
every change to the program, and says nothing about the desktop. (Until
commit `0693d78` it changed with the folder the system was built in as
well; that is mended.)

A full run goes from 34 to about 40 minutes. Each milestone ends with
one, in the background, plus the runs of what failed.

**In VMware** the prompt is opened by keys (Ctrl+Esc, Down, Down, Down,
Enter) once "Started desktop" is in the log; nothing there needs the
feature.

## Where things live

```
DuffOS/
  crates/desk (new)       the shortcut as a text, the bin (records, steps,
                          tidying), the grid of the desktop (cells, places,
                          another size of the screen): tested on the build
                          machine
  crates/explorer         choosing several
  crates/registry         the kind "Shortcut"; Desktop and Message among
                          the programs of the system
  kernel/src/gui          the background as a window; the icons go
  tests/scenarios/p5-*    the scenarios of this phase

DuffOS Apps/
  files/ (new)            what both programs do with files: a library
  desktop/ (new)          the Desktop
  message/ (new)          Message
  explorer/               several chosen; the bin as a place; shortcuts
  installer/, settings/   the box and the button for a shortcut
```

On the volume: `/Home/Desktop` (the icons), `/System/Recycle` (the bin),
`/System/Apps/desktop.app` and `message.app`,
`/System/Registry/apps/desktop.txt` (the places).

## Milestone 1: a start without windows

**Goal.** The system comes up with the desktop, its icons and the
taskbar, and nothing else. All scenarios pass.

**How.**

- The feature `start-windows` of the kernel; without it `start_desktop`
  opens nothing. The lines of the log for both cases. Without a volume:
  the Command Prompt the kernel carries, in every build.
- The 88 scenarios get the feature. `cargo xtask dist` refuses it.
- The icons are still the kernel's six in this milestone.
- `README.md` and `TESTING.md` where they quote the start; the texts on
  the volume and in `packaging/` that tell a new user what they see.

**Done when:**

- `p5-empty-start`, without the feature: no window after the start, the
  lines of the log; the prompt opened from the Menu by keys takes a
  command; an icon opened by double click; shutdown from the Menu with
  no program running, and with one;
- the five scenarios without a volume pass, and say which prompt runs;
- the scenarios about too little memory say what is true now (a system
  that starts no program needs less to come up);
- all scenarios pass;
- in VMware, by keyboard: the start, a prompt from the Menu, a command,
  shutdown.

## Milestone 2: the desktop is a program, and its icons are files

**Goal.** What is on the desktop is what is in `/Home/Desktop`, shown by
the Desktop; a shortcut is a kind of file. (Under way A of "Who draws the
icons" this milestone is the same folder and the same files, read by the
kernel.)

**How.**

- `crates/desk`: the shortcut (read, written, what is wrong with a text
  that is none), the grid (cells of a screen, the first free cell, the
  nearest free cell), the seven of a new volume.
- `crates/registry`: the ending `link`, its kind, its content;
  `desktop` and `message` in the list of the system's programs.
- Kernel: `window: "desktop"` in a note; the background window (number
  0, place, focus, Ctrl+Alt+D, the right button); starting the Desktop
  and starting it again; the drawing call for a part; the kernel's
  table of icons and its menu of three programs are removed.
- `DuffOS Apps/files`: the library, taken out of the File Explorer,
  which then uses it. Nothing the File Explorer does changes.
- The Desktop: reads the folder and follows it, draws the icons with
  their names in two lines at most, one icon marked, opened by double
  click and by Enter, moved to by the arrow keys; the menu with "Open";
  the colour and the switch from the registry. Message.
- File Explorer: "Desktop" among the places (behind the four that are
  there, so that those keep their rows); a shortcut opens what it points
  to; Properties; the refusal for a text called `.link`.
- The build tool puts the seven shortcuts on the volume and holds the
  notes of the two new programs against the list.

**Done when:**

- `p5-desktop-icons` (in place of `p3-desktop-icons`): the seven; marked
  by click and by arrow keys; opened by double click, by Enter and from
  the menu; a file made at the prompt in `/Home/Desktop` appears, and
  goes when it is removed; switched off and on in Settings; another
  colour; a click on the background takes the keyboard from a window,
  Ctrl+Alt+D too, and gives the windows back;
- `p5-shortcuts`: a shortcut to a program, to a folder, to a text; one
  whose target is gone; a text called `.link`, and a shortcut called
  `.txt`; in the File Explorer and on the desktop;
- `p5-desktop-old-volume`: a volume without `/Home/Desktop` gets the
  folder and the seven, with a line in the log, once;
- `p5-desktop-fault`: the Desktop ended by the Task Manager and by a
  fault comes back; after the third time it does not, and the log and a
  notice say so; everything else goes on;
- `p5-desktop-640x480`: the smallest screen, by keyboard;
- the 88 scenarios pass with the Desktop running behind their windows;
- memory and the time of a start with the Desktop, written down beside
  those of 0.4;
- in VMware, by keyboard: the arrow keys on the icons, Enter on three of
  them, Ctrl+Alt+D with windows open.

## Milestone 3: several at once, and the desktop arranged

**Goal.** Icons are made, renamed, moved and removed, one or many, with
the mouse and with the keys; they stay where they were put.

**How.**

- `crates/explorer`: the set, the mark, the start of a Shift; what the
  list and the grid ask of it.
- File Explorer: choosing by click, Ctrl, Shift, Ctrl+A, Space; Open,
  Cut, Copy, Delete and Properties for several (Delete is still final
  here, with one question for all).
- Desktop: the whole table of "Choosing several"; the frame; dragging to
  other cells, onto a folder and onto a shortcut to a folder; Alt+arrows;
  names typed in place; New, Paste, Arrange, Refresh; the places in the
  registry; another size of the screen; more icons than cells.

**Done when:**

- `p5-select-mouse` and `p5-select-keys`: every row of the table, each
  with the line that says what is chosen;
- `p5-desktop-files`: a folder and a text file made and named in place;
  renamed; three things copied and pasted, cut and pasted into a folder;
  dragged into a folder; a name that is taken or cannot be used;
- `p5-desktop-places` and `-2`: icons moved by dragging and by keys; a
  restart, and they are where they were; a start at 800x600, where the
  ones without a cell stand in the nearest free one, and back at
  1280x800, where all stand as before; `reg apps/desktop`; Arrange;
- `p5-explorer-several`: in the list: three chosen with Ctrl, a run with
  Shift, all; copied, moved, deleted after one question, their
  properties together;
- the tests of `crates/explorer` and `crates/desk` for all of it;
- in VMware, by keyboard: choose three icons, move them, restart, find
  them there; a folder made and named.

## Milestone 4: the Recycle Bin

**Goal.** What is deleted can be brought back, from the File Explorer
and from the desktop alike.

**How.**

- `crates/desk`: the bin behind a trait for the volume, as `crates/pack`
  has one: put in, list, bring back, remove, empty, tidy.
- `DuffOS Apps/files`: Delete goes through it; the questions for "for
  good"; the full volume.
- File Explorer: the bin as a place with its own columns and menu.
- Desktop: the picture of the bin, empty and full; dropping on it; its
  menu ("Open", "Empty the Recycle Bin"); the bin is tidied when the
  Desktop starts, with a line in the log for what it found.

**Done when:**

- the tests on the build machine: every operation cut off after every
  step, each ending in one of the states of the table and none in
  another; the three rules of tidying; the same name twice; a thing put
  in by two programs at once;
- `p5-bin`: a file and a folder with contents deleted in the File
  Explorer, another on the desktop: the same line, the same record; two
  files of one name from two folders; brought back to the old place; to
  a place whose folder is gone; to a place where the name is taken (both
  answers); deleted for good; emptied; Shift+Delete; a file under
  `/System` (final, after the question); the picture of the bin; three
  icons dragged onto it; the disk image afterwards;
- `p5-bin-full`: on a volume without room the question, and both
  answers;
- `p5-bin-leftovers` and `-2`: the states a cut leaves, made by hand at
  the prompt as `p4-registry-damaged` does; a restart; each tidied with
  its line, and a folder without a record still there to bring back;
- the scenarios that delete in the File Explorer (`p2-explorer`,
  `p2-explorer-more`, `p2-screen-640x480`) say what is true now;
- in VMware, by keyboard: delete on the desktop and in the File
  Explorer, bring back, empty.

## Milestone 5: shortcuts for programs, and the end of the phase

**Goal.** An installed program gets its icon on the desktop in one step,
and loses it when it is taken off.

**How.**

- Installer: the box. Settings, "Apps": the button; uninstalling removes
  the desktop's shortcuts to the program (`duffos_pack::install`).
  Settings, "Desktop": "Put the standard icons back".
- File Explorer: "Shortcut on the desktop". Desktop: "Paste shortcut".
  A name that is taken gets a number.
- At the end: `README.md` with pictures (all pictures of the desktop are
  made again), `TESTING.md` (the scenarios, the feature, the checklist by
  hand), `PROGRESS.md`, `rootfs/docs/desktop.txt`, `explorer.txt`,
  `programs.txt`, `readme.txt`, `packaging/`, the README of `DuffOS
  Apps`, and the version raised to 0.5.0 in both folders (no tag: that is
  the user's).

**Done when:**

- `p5-shortcut-install`: Clock installed with the box ticked: its icon
  on the desktop, with the picture the program draws; a double click
  starts it; the newer version installed over it, and the icon still
  starts it; uninstalled: the icon is gone, a copy of the shortcut in
  `/Home/Documents` is shown as broken and says so when opened;
  installed with the box cleared: no icon;
- `p5-shortcut-make`: from the File Explorer for a text, a folder and a
  program; from Settings for an installed program; "Paste shortcut";
  the standard icons put back after three of them were deleted;
- all scenarios pass; the full run with the version at 0.5.0 and the
  texts as they are handed over is the one that stands for the phase;
- in VMware, by keyboard: install Clock, start it from its icon,
  uninstall it.

## Milestone 6: dragging from one window to another

Added on 2026-12-09, after the five milestones above were built and
checked (version 0.5.0, in the working trees of both folders, nothing
committed). The user asked for it that day, read the proposal in the
session that wrote this plan, and answered "Procedi in una nuova
sessione": it is built by a session of its own, from this section.

**Goal.** A file, a folder, or several of them are taken with the mouse
in one window and let go in another, or on the desktop, and are there.
The system carries them; every program takes part through the same few
calls.

### What was asked

In Italian, in short: dragging files is missing in the File Explorer; it
is a thing every program should support, so it has to be a thing of the
system that the programs use; one milestone, which another session
builds. And with the go-ahead: **the tests are run only when all the
code is written**, because a run of all scenarios takes 40 to 50
minutes ("almeno ottimizziamo i tempi").

What he agreed to with that answer. All of it was proposed to him and
none of it objected to:

| Decision | Whose |
|---|---|
| Dragging is a thing of the system, the same for every program | the user |
| One milestone, built by another session; tests only when all the code is written | the user |
| Letting go moves the things; with Ctrl held it copies them | agreed |
| What each program does with what is dropped on it (the table below) | agreed |
| It is milestone 6 of this phase: the version stays 0.5.0, the scenarios are called `p5-drag-*` | agreed |
| Text is not dragged yet; no drag with the right button; no folder that opens under a resting pointer; nothing is dragged out of the Recycle Bin | agreed |
| Everything under "What the system gives a program" and "How": the names and numbers of calls, events and lines | Claude's, written before the work: change it where the code shows a simpler way, and say so in `PROGRESS.md` |

A commit of phase 5 before this work was proposed as well. The user did
not ask for one, so there is none: the work begins on the uncommitted
trees of the two folders, and the rule about commits holds as before.

### Starting point (read in the code on 2026-12-09)

- **The File Explorer drags nothing.** In `DuffOS Apps/explorer/src/
  main.rs` the left button, while it is held, moves the scroll bar,
  selects in the search box or holds a button (`Drag::Scroll`, `Search`,
  `Button`). A press on a row chooses it at once, also one of several
  that are chosen.
- **The Desktop drags its icons, inside itself.** `DuffOS Apps/desktop/
  src/main.rs`: `Drag::Icons` begins when the pointer has gone
  `DRAG_START` (6) pixels; `drop_at` says where letting go would put
  them: into the folder of an icon that takes things (`takes`: a folder,
  a shortcut to one, the Recycle Bin) or into other cells; `move_into`
  and `move_to` do it. The lines `icons| dragging ...`, `icons| moved
  ... into ...`, `icons| dropped where they were` are what the scenarios
  of milestones 3 and 4 wait for.
- **The kernel gives the mouse to one window.** `kernel/src/gui/
  desktop.rs`: after a press in a client area, `Drag::Client(id)` sends
  every move and the release to that window, wherever the pointer is.
  No other window hears of it. Alt+Tab and Ctrl+Alt+D set `drag` to
  `Drag::None` without a word to the window. `PREVIEW_DELAY_TICKS` (0.4
  seconds) is how long the pointer rests on a button of the taskbar
  before the pictures of its windows show.
- **An event is six numbers** (`crates/gfx/src/window.rs`, kinds 1 to
  11). The SDK passes over a kind it does not know (`Window::ask_event`
  in `sdk/src/gui/window.rs`), so a program built before this milestone
  goes on working with a kernel that sends more kinds. A window queues
  64 events; a `MouseMove` takes the place of the one before it; a few
  kinds are never lost (`Window::send` in `kernel/src/gui/window.rs`).
- **The clipboard carries files already**: text, or paths each ended by
  a zero byte, 1 MiB at most (calls 72 to 74, `kernel/src/clipboard.rs`,
  `sdk/src/clipboard.rs`). The numbers 75 to 79 are free.
- **Copying and moving is one piece of code.** `DuffOS Apps/files/src/
  act.rs`: `put` copies or moves paths into a folder and has the words
  for what went wrong; `move_into` is `put` for a move; `paste` is `put`
  from the clipboard. Below it, `duffos_explorer::ops::paste` refuses a
  move onto a name that is taken, gives a copy another name ("... -
  copy"), and does nothing for a move to where the thing is.
- **A question is painted inside the window** by the SDK (`Dialog`,
  `Chooser`, `FilePicker` in `sdk/src/gui/widgets.rs`), which takes the
  events of the window while it is up.
- **One volume.** Nothing is ever dragged from one volume to another.
- **The scripts can drag**: `mouse-down`, `mouse-to`, `mouse-up`,
  `key-down ctrl`. Fourteen scenarios hold a button while the pointer
  moves (listed under "The order of the work"). In VMware no script can
  move the mouse.

### What the user sees

- A press on a file or a folder, or on one of several that are chosen,
  in the list of the File Explorer or on the desktop, and a move of six
  pixels with the button held: the things go with the pointer. Beside
  the pointer the system shows the picture of the thing and its name,
  or "3 things".
- Over a place that would take them, that place lights up: the row of a
  folder, a place at the left of the File Explorer, an icon; on the
  empty desktop, the cells the icons would stand in. A sign beside the
  pointer says what letting go would do: nothing more for a move, a
  plus for a copy, a crossed circle where nothing takes them.
- Letting go moves the things there. With Ctrl held at that moment they
  are copied. The window they were dropped on comes to the front.
- Escape, or letting go where nothing takes them, leaves everything as
  it was, and what was chosen is still chosen.
- A window that is covered or minimized is reached by resting on its
  button on the taskbar: it comes to the front.
- The list of the File Explorer moves by itself while the pointer rests
  at its upper or lower edge with something carried, so that a folder
  out of sight can be reached.
- What goes wrong is said with the words Paste has for it, where Paste
  says it: a name that is taken, a volume that is full.

| Where the things are let go | What happens |
|---|---|
| File Explorer: the list, a row of a file, the headings | into the folder that is shown |
| File Explorer: the row of a folder, or of a shortcut to one | into that folder |
| File Explorer: a place at the left | into that place; into the Recycle Bin if it is the bin |
| File Explorer that shows the Recycle Bin: its list | into the Recycle Bin |
| Desktop: where no icon is, or on the icon of a file | into `/Home/Desktop`; the icons stand in the cell under the pointer and the free ones after it |
| Desktop: the icon of a folder, of a shortcut to one, of the Recycle Bin | into it |
| Desktop: the icon of a program, or of a shortcut to one | the files are opened with that program |
| Notepad | the file is opened, after the question about changes that are not saved |
| Command Prompt | the path is written at the prompt, in quotes if it holds a blank |
| Settings, Task Manager, Installer, Message, Clock, Peek | nothing: the crossed circle |
| A title bar, the edge of a window, the taskbar, the Menu, a notice | nothing: the crossed circle |

"Into" a place is a move, and a copy with Ctrl. "Into the Recycle Bin"
is what Delete does, with the same record. Nothing is taken, and the
crossed circle shows:

- where the thing is already (a move into the folder it lies in);
- for a folder, on itself or on anything inside it; for any thing, on
  one of the things that are carried with it;
- on the icon of a program: a folder among the things, or more than
  `files::act::MAX_OPENED` of them;
- in Notepad: more than one thing, or a folder;
- in the Command Prompt while a command runs;
- in any program while it has a question on its screen;
- in the list of the Recycle Bin as a place to begin: nothing is
  dragged out of it.

Things under `/System` and `/Apps` are treated as Paste and Delete
treat them today.

**Keys.** The rule of this phase, that whatever the mouse can do the
keys can do too, holds without a new key: Cut or Copy and Paste put
things where a drag puts them, Delete does what a drop on the bin does,
"Open with" what a drop on a program does, Ctrl+O and typing a path the
rest. The one key of a drag is Escape.

### What the system gives a program

Three calls, one thing a window can say, four events. `ABI_VERSION`
stays 1: nothing a program of version 1 relies on changes.

```text
call::DRAG_BEGIN = 75   (kind, bytes, icon, text label)
call::DRAG_KIND  = 76   ()
call::DRAG_READ  = 77   (bytes buffer)
window::DROP     = 5    for call::WINDOW_SET; the value is one of
                        drag::NOTHING, MOVE, COPY, USE
drag::TEXT, drag::FILES what is carried: text, or paths each ended by
                        a zero byte, as on the clipboard
drag::NONE              what DRAG_KIND answers a program to which
                        nothing is carried
drag::MAX_BYTES         64 KiB
drag::MAX_LABEL         96 bytes of label; the SDK shortens a longer
                        one
```

- **`DRAG_BEGIN`** begins to carry something: its kind and its bytes,
  the number of an `Icon` of `duffos-gfx`, and a label of one line. The
  kernel takes it only from the program whose window holds the mouse at
  that moment with the left button down (`Drag::Client` of that
  window): a drag is begun by the user's hand, never by a program
  alone. From then on that window gets no `MouseMove` and no `MouseUp`
  for this hold; `DragEnd` stands for the release.

  As built: the call hands the things over and returns at once (the
  kernel keeps which window holds the mouse where the call can look it
  up), and the desktop takes them up at its next turn. A move or the
  release that was on its way before then may still reach the window:
  a program passes over both once `begin` has said yes. A `begin` that
  said yes is followed by exactly one `DragEnd`, also when the button
  was let go in between or the drag could not begin after all.
- **While something is carried**, the kernel
  - draws beside the pointer a small panel with the icon and the label,
    and the sign for the answer of the window under the pointer. The
    look is the system's, as with menus: no program draws it;
  - finds the window under the pointer the way a press does. Only a
    client area takes things;
  - sends that window `DragOver { x, y, modifiers, own }` when the
    pointer comes over it, when it moves there, and when Ctrl, Shift or
    Alt change. `own` says that the drag began in this very window.
    Like `MouseMove`, only the newest matters;
  - takes the window's answer, `WINDOW_SET(DROP, effect)`. When the
    pointer comes over a window its answer is `NOTHING` until it says
    otherwise: a program that never answers (one built before this
    milestone, one that is busy, one with a question on its screen)
    takes nothing;
  - sends `DragLeave` to the window the pointer leaves;
  - calls the drag off at Escape, and at everything that takes the
    mouse from a hold today: Alt+Tab, Ctrl+Alt+D, the window it began
    in closing or its program ending, a shutdown. A window under the
    pointer that closes is a window the pointer has left;
  - brings a window to the front when the pointer has rested on its
    button on the taskbar for as long as the pictures wait
    (`PREVIEW_DELAY_TICKS`), back from being minimized if it was. A
    button that stands for several windows shows their pictures, and
    resting on one of them brings that one. (Both halves are built.)
  - leaves the wheel to the window under the pointer, as it is without
    a drag;
- **When the button is let go** over a window whose answer is not
  `NOTHING`, the window comes to the front as by a click and gets
  `Drop { x, y, modifiers, own }`; the window the drag began in gets
  `DragEnd { taken: true }`. Anywhere else, and when the drag is called
  off, the window under the pointer gets `DragLeave` and the one it
  began in `DragEnd { taken: false }`.

  As built: `Drop` is sent first and `DragEnd` after it. The window the
  drag began in gets `Drop { own: true }` whatever it answered: what a
  drag that ends where it began does is that window's own matter (the
  Desktop puts its icons into other cells with it, and into the same
  ones). With that `Drop` its drag is over; the `DragEnd` that follows
  tells it nothing new.
- **The window that was dropped on does the work**, with its own rights
  and its own questions. It decides again from the point and the keys of
  `Drop`: its last answer may be older than the last move of the
  pointer. What became of the things the other window sees on the
  volume, as it sees every change (`FS_GENERATION`).
- **`DRAG_KIND` and `DRAG_READ`** say what is carried, as
  `CLIPBOARD_KIND` and `CLIPBOARD_READ` say what was copied, but only
  to the program whose window the pointer is over, and after a `Drop`
  to the program that got it, until something else is carried. To
  everybody else nothing is carried (`drag::NONE`): a program cannot watch
  what is dragged elsewhere.
- `Drop`, `DragEnd` and `DragLeave` are among the events a full queue
  never loses.
- **Every stage writes a line** for the scenarios (`mirror!`): what
  began to be carried and from which window; the window the pointer is
  over and its answer, whenever either changes; where it was dropped;
  that it was called off, or let go on nothing; a window brought to the
  front by resting on its button.

**In the SDK** (`sdk/src/drag.rs`, and the four events in `duffos_gfx::
window::WindowEvent`):

- `drag::Carried`: `Files(Vec<String>)` or `Text(String)`;
  `drag::begin(&carried, icon, label)`; `drag::carried()`, what is over
  this window or was dropped on it; `drag::Effect`; `Window::
  answer_drop(effect)`.
- The six pixels a pointer goes before things follow it leave the
  Desktop for the SDK, so that every program begins a drag the same
  way: something that remembers where the button went down and says
  when the pointer has gone far enough (`drag::Start`, `drag::
  START_DISTANCE`).
- As built: the module is not behind the feature `gui`; only `begin`
  is, which names a picture. `drag::Effect` is the `Effect` of
  the rules in `duffos_kcore::drag`, passed on, so that the kernel, the
  SDK and the programs name the four answers with one type.
- `Dialog`, `Chooser` and `FilePicker` pass over the four events: a
  program with a question on its screen takes nothing, by doing nothing.

**In `DuffOS Apps/files`**, beside what Paste uses: what a drop of
these paths into this folder would be (a move, a copy, nothing, by the
rules above), and the drop itself, a `put` that copies or moves. The
File Explorer and the Desktop call the same code, ask the same
questions and say the same words: a drop is the same everywhere, as
deleting is.

### How

- **The rules of a drag** are code without a screen, in a crate the
  tests of the build machine reach (`crates/kcore`, as the keyboard and
  the mouse are): which window the pointer is over, the answer that
  counts, what is sent to whom when the pointer moves, a key changes,
  the button is let go, a window closes, Escape is pressed. The kernel's
  desktop asks it and does what it says.
- **Kernel**: a `Drag` for carrying beside `Client`; the panel beside
  the pointer and its damage; the three calls and the answer; every
  place that sets `drag` to `Drag::None` today ends a carrying through
  the one way that tells both windows; the taskbar.
- **`crates/gfx`**: the four events and their records, with the tests
  that every event has; the `Icon` and the label as they cross the
  border.
- **File Explorer**: a press on one of several chosen rows keeps them
  chosen until the button is let go without a drag (as the Desktop does
  with `alone`); the drag begins from the rows that are chosen; what is
  under the pointer of a drag lights up; the list moves at its edges
  (the wait for events is shorter while something is carried over the
  window); a drop goes through `files`, and its outcome is shown and
  selected as that of Paste is. As built: a drag begins from a press
  without Ctrl and without Shift, which choose; several things show the
  picture of a file and "3 things"; the list moves one row every 120
  milliseconds while the pointer is within 16 pixels of its upper or
  lower edge.
- **Desktop**: `Drag::Icons` becomes a drag of the system once the
  icons move. With `own`, the Desktop does what it did: the cells the
  icons would stand in, into a folder, onto the bin, and the same lines.
  Things from another window: the table. What comes to `/Home/Desktop`
  stands in the cell under the pointer (`wanted`, `keep_place`). A
  thing dragged out of a File Explorer that shows the folder Desktop is
  on the desktop already: its icon goes to that cell if that comes
  cheaply, and else the answer is `NOTHING`; `PROGRESS.md` says which.
  The frame drawn on the empty desktop stays the program's own. As
  built: it came cheaply, the icon goes to that cell. An icon of the
  desktop that is let go on the icon of a program goes to the nearest
  free cell, as it did, and opens nothing: "opened with that program"
  is for things from another window, and for icons of the desktop with
  Ctrl held. While the icons are hidden the desktop takes nothing. If
  the system refuses to carry the icons, the Desktop moves them by
  itself as it did before.
- **Notepad** and the **Command Prompt**: the two rows of the table.
  Notepad asks with `may_discard` and opens with `open`; the prompt
  takes the paths as it takes pasted text.
- **Settings, the Task Manager, the Installer, Message, Clock, Peek**:
  no line of theirs changes. They are built with the new SDK and take
  nothing. As built: Settings and the Task Manager got one line each,
  because they name every kind of event in a `match`, and the line
  says that the four new ones do nothing.

### The order of the work, and when the tests run

The user's instruction, and it goes before "At the end of every
milestone" below: **no scenario is run until all the code of the
milestone is written.** A run of all scenarios took 50 minutes at the
end of milestone 5; running it, or parts of it, step by step is the
time he wants saved.

1. **Everything is written first**: the contract and the records, the
   rules of a drag and their tests, the kernel, the SDK, `files`, the
   four programs, the four new scenarios, the texts on the volume. While
   that goes on, the only things run are builds (`cargo xtask build`,
   Clippy) and the tests of the build machine for the crate in hand
   (`cargo test -p <crate>`: seconds). Nothing is started in QEMU or in
   VMware, not one scenario.
2. **Then the new scenarios** (`cargo xtask test p5-drag`), until they
   pass. What they show to be wrong is put right, and only the scenario
   concerned is run again.
3. **Then the scenarios this milestone can break**, in one run with
   their names:
   - the fourteen that hold a button while the pointer moves:
     `m4-input`, `m7-mouse`, `m9-usb-input`, `m9-usb-plug-and-unplug`,
     `p2-clipboard`, `p2-command-prompt`, `p2-desktop`,
     `p2-explorer-more`, `p2-notepad-mouse`, `p5-bin`,
     `p5-desktop-files`, `p5-desktop-places`, `p5-desktop-places-2`,
     `p5-select-mouse`;
   - those whose numbers come from the size of what was built, which
     this milestone changes: the room that is free on a new volume
     ("81.9 MiB free" in `m7-disk-full` and three of `m9-usb-*`, "36.6
     MiB free" in five of `m8-iso-*` and `m9-usb-live`), what Clock
     takes (three of `p4-install*`, `p5-shortcut-install`,
     `p5-shortcut-make`), and the memory the system gets by with
     (`m7-memory-*`, `m8-iso-memory-*`).
   An expectation that changes because a size changed is changed, with
   a line in `PROGRESS.md`. One that changes because the system behaves
   differently is changed only where this section says the behaviour
   changes.
4. **Then, once, everything**: `cargo test` in both folders, Clippy the
   ways the CI runs it and on the SDK, the programs and the tool of
   `DuffOS Apps`, and `cargo xtask test` in the background. A scenario
   that fails there is put right and run alone. All scenarios are run a
   second time only if code changed after the first run began, and then
   everything there is to put right is put right before it, so that
   there is one more at most. A change to the file of a scenario or to
   a document alone needs none.
5. `scripts/check-images.sh` under Linux, as at the end of milestone 5
   (`PROGRESS.md` says how it is run on this machine).
6. In VMware, by keyboard, because no script can move the mouse there:
   the system starts, a file is cut in the File Explorer and pasted on
   the desktop, the system is turned off. That shows that the kernel's
   new code for the mouse does no harm there, and nothing more.
7. The documents and the pictures, and `PROGRESS.md`.

### Done when

- the tests on the build machine: the rules of a drag (over a window
  and off it again; an answer that counts only while the pointer is
  over its window; let go with an answer and without; Ctrl pressed and
  let go on the way; Escape; the window it began in closing; the window
  under the pointer closing; the taskbar); the records of the four
  events; what a drop of given paths into a given folder would be;
- `p5-drag-explorer`: two File Explorers. A file from one list to the
  other: moved, both lists, the disk image afterwards. With Ctrl:
  copied. Three chosen with Ctrl and dragged together. Onto the row of
  a folder in the same window; onto a place at the left; onto the
  Recycle Bin at the left: in the bin with its record. Let go where it
  came from: nothing. A name that is taken: the words of Paste, and
  nothing moved. A folder onto itself and into a folder inside it: the
  answer is nothing. Escape on the way: nothing happened, and the rows
  are still chosen. A folder with more entries than the list shows: the
  list moves at its edge, and the drop lands in a folder that was out
  of sight;
- `p5-drag-desktop`: from a File Explorer onto the empty desktop: the
  file is in `/Home/Desktop` and its icon in the cell under the pointer,
  also after a restart. From the desktop into a File Explorer. Onto the
  icon of a folder; onto the Recycle Bin; onto the icon of Notepad:
  Notepad starts with the file. The scenarios of milestones 3 and 4
  that drag icons within the desktop pass with the lines they always
  waited for;
- `p5-drag-programs`: onto Notepad: opened; with changes that are not
  saved: the question, and each of its answers; two files, and a
  folder: nothing. Onto the Command Prompt: the path stands at the
  prompt, one with a blank in quotes, and with `cat ` typed in front of
  it Enter shows the file. Onto Settings: nothing, and Settings goes on
  working;
- `p5-drag-windows`: a window that is covered and one that is minimized
  are reached by resting on their buttons, and the drop lands in them;
  Alt+Tab on the way calls the drag off, and the next click does what a
  click does; a picture of the panel beside the pointer with each of
  the three signs;
- every older scenario passes; the run of everything that stands for
  the phase is the one of step 4;
- `README.md` (a part on dragging with a picture, `docs/drag.png`, made
  by a script of the session's own from a start without windows; the
  numbers of scenarios and tests), `TESTING.md` (the four scenarios,
  and that dragging needs a mouse, so that in VMware it is the user's
  hand or nothing), `rootfs/docs/desktop.txt`, `explorer.txt`,
  `notepad.txt`, `shell.txt`, `packaging/release-notes.md`, the README
  of `DuffOS Apps` (how a program of one's own begins a drag and takes
  a drop), "Not in this phase" below, and `PROGRESS.md`: the decisions
  that depart from this section, the steps, the final checks with the
  scenario that runs each "Done when", what was found, what was never
  run, where the work stands.

### Not in this milestone

- Dragging text: the system can carry it (`drag::TEXT`), and no program
  begins such a drag or takes one.
- A drag with the right button and the menu "Move here / Copy here".
- A shortcut made by a drag.
- A folder that opens while the pointer rests on it.
- Anything dragged out of the list of the Recycle Bin.
- A drop into a text field, into a question, into the windows that
  choose a file.
- Peek and the template of `cargo xtask new` taking a drop: the README
  of `DuffOS Apps` shows how.
- The frame in the list of the File Explorer.

## At the end of every milestone

1. `cargo test` in both folders.
2. Clippy the three ways the CI runs it, and on the SDK, the programs
   and the tool of `DuffOS Apps`.
3. All scenarios (`cargo xtask test`), in the background; the time goes
   into `PROGRESS.md` beside the 34 minutes of phase 4.
4. In VMware, by keyboard: what the milestone names.
5. `PROGRESS.md`: what was done, the scenario that runs each "Done
   when", the decisions that depart from "How", what was found, what was
   not run.

Within a milestone, run only what the step touches. A milestone is not
left with a failing scenario.

## Open points for the user

All four are settled: the user answered "Sì, procedi" on 2026-12-07 to
the design with the choices proposed. They stay here as the record of
what was asked.

1. **Who draws the icons:** a program (B, proposed) or the kernel (A).
   See "Who draws the icons" for what each costs. **Settled: a program.**
2. **The tests:** the feature `start-windows` for the 88 scenarios of
   before (way 2, proposed), or every scenario written again to open
   what it needs (way 1). **Settled: the feature.**
3. ~~A commit of phase 4 before this work begins.~~ **Settled on
   2026-12-07:** the user asked for it ("commit e push") and phase 4 is
   commit `f6247e1` on `main`, level with `origin/main`. Later the same
   day the programs got a repository of their own ("repo separato
   pubblico chiamato DuffOS Apps"): commit `f9c4372`, the programs of
   0.4.0. The two phases are apart in the history of both.
4. Smaller, each easy to turn round: Delete without a question when the
   thing goes to the bin; the seven icons of a new volume; icons at the
   right edge, as today, or at the left, as in Windows. **Settled: as
   proposed** (no question; the seven; the right edge).

Still open from phase 4, and not touched by this plan: the tag `v0.4.0`.
The CI was brought up to the two repositories on 2026-12-07 (commit
`bd41ed7`): it fetches the programs, builds and lints them. Which commit
of the programs belongs to a commit of the system is said by names: a
branch here is built with the branch of the same name in `DuffOS-Apps`,
else with its `main`; a tag only with the tag of the same name there.

What that means for this phase, which changes both sides in every
milestone but the first: a change is two commits in two repositories,
and on `main` the CI of one side fails until the other side is pushed
too. Nothing of this phase is committed or pushed unless the user asks;
when he does, the programs go first, or both sides go to a branch of one
name. This phase adds three packages to `DuffOS Apps` and one crate
here and changes no workflow; until something is pushed, every check is
one that ran on this machine, and `PROGRESS.md` says so.

## Not in this phase

- ~~Dragging between two windows, or between a window and the desktop:
  it needs a drag that the kernel carries from one program to another.
  Cut and paste does it.~~ Asked for on 2026-12-09: milestone 6.
- More than one window for a program; that is why Message exists.
- Taking back what was done (Ctrl+Z) for files.
- A limit to the bin, emptying it by itself, a bin for `rm` and for what
  other programs delete.
- A picture as the background; icons of other sizes; places that are not
  cells; an order that keeps itself.
- Shortcuts with arguments or with a key of their own; a shortcut made
  from the Menu (the right button on one of its items), and the Menu
  arranged by the user.
- Programs that start with the system; windows that open where they were
  closed.
- The frame in the list of the File Explorer. (Dragging in that list
  was here too; it is part of milestone 6.)
- The window manager, the taskbar and the Menu outside the kernel.
- The CI, commits, tags: the user's.
