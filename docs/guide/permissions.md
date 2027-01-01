# Permissions of programs

**Code:** `crates/permits/`, `crates/guard/`, `kernel/src/rights.rs`, `kernel/src/rights/`, `DuffOS-Apps/settings/src/pages/permissions.rs`

A program that did not come with DuffOS can only do what it asks for and you allow. You allow it when you install the
program, or when it asks; you can take it back at any time in Settings.

## What a program may do without asking

* show its window, play sound, read the time, send notifications,
* keep settings of its own, and files in `/Home/AppData/<its id>`,
* read its own file and its own folder,
* read `/docs`, `/samples`, `/readme.txt`, and what is in `/Apps` and `/System`, but not the registry, the list of
  users or the secrets of the system,
* read and change `/tmp`,
* use [every file that you give it](#giving-a-program-a-file).

## What you can allow

| Permission | What the program may do |
|---|---|
| `files` | read and change all your files |
| `files-read` | read all your files |
| `documents`, `pictures` | read and change what is in Documents, or in Pictures |
| `network` | use the network. The [firewall](firewall.md) also asks which servers |
| `network-listen` | accept connections from the network |
| `programs` | start other programs |
| `printer` | use a printer on the USB directly. Printing through the system needs no permission |
| `camera` | use a camera. Meanwhile the taskbar shows a red sign; see [Camera](camera.md) |
| `usb` | use another device on the USB |
| `microphone` | hear what is said in the room. DuffOS does not record sound yet |

**A program that may read your files and use the network can send them away.** If you do not want that, refuse one of the
two.

No permission leads to the folders of the system, to the home folder of another user or to the settings of other programs.

## When you are asked

* **When you install a package**, the Installer shows what the program wants. *Install* allows it.
* **When you install from a catalogue**, [Programs and Updates](updates.md) shows it in its question, if the catalogue has
  it. For programs that come along with another one, and with *Update all*, you are asked later.
* **Any other program** asks the first time it needs something. The screen goes dark, and the system shows what the program
  wants, its file and its maker. The program waits. *Allow* holds from now on. *Refuse*, which is what Enter and Escape
  do, is told to the program.

You are asked once, and a no is remembered like a yes. After you start a program there are three such questions at most.
If the file of a program changes, it counts as another program and asks again; only a new version of a signed program from
the same maker, or one installed over the old one, keeps your answers.

A few special cases:

* A program from before DuffOS 0.7.0 does not say what it needs. It is asked about with `files`, `network`,
  `network-listen` and `programs`.
* A program that another one starts may not do more than that one.
* In safe mode nobody is asked: nothing new is allowed, and nothing is remembered.
* The samples in `/samples` are not asked about.
* Programs of the system may do what you may do. Only `curl` and Camera are held to less: `curl` to the network, Camera to
  cameras and the folder Pictures.

## Giving a program a file

A file that you point at needs no permission. The program gets this file, or a folder with what is in it, until the
program ends, and nothing beside it. You give a file to a program when you

* open the file with it in the File Explorer,
* write the name of the file behind the program at the prompt,
* drag the file to its window and drop it there,
* paste the file in its window,
* choose the file in the panel for *Open* or *Save as*. That panel belongs to the system and says so; the program does not
  see what else you look at there.

A file that you only drag across a window stays closed to the program.

## Changing your mind

Open **Settings**, page **Permissions**. Choose a program to see a switch for everything it asks for. *Show the
permissions* turns the page round: choose a permission to see the programs that ask for it.

* What you switch off is gone at once, also while the program runs. A camera is switched off when the program asks for its
  next picture.
* *Forget* takes back all your answers about a program, so that it asks again.
* On a computer with [users](users.md) everybody has their own switches. *For everybody on this computer* shows those that
  hold for all; an administrator has to agree to a change there, and nobody can switch on for themselves what is refused there.

[The log](log.md) has a line for each answer, for each file that a program is given, and for each kind of thing that it is
refused.

To make a program that asks for something, see [What a program may do](../sdk/permissions.md).
