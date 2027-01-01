# The desktop

**Code:** `kernel/src/gui/`, `kernel/src/apps.rs`, `kernel/src/clipboard.rs`, `kernel/src/registry.rs`, `kernel/src/settings.rs`, `kernel/src/lang.rs`, `crates/gfx/`, `crates/desk/`, `crates/registry/`, `crates/lang/`, `crates/pack/`, `crates/kcore/src/places.rs`, `crates/kcore/src/drag.rs`, `DuffOS-Apps/desktop/`

One task of the kernel, `desktop`, has the screen, the windows, the taskbar, the menus and the pointer. Programs draw the
inside of their windows. The user's side is in [The desktop](../guide/desktop.md).

## Where things are

The head of `kernel/src/gui/desktop/mod.rs` lists all its parts. The ones you look for most:

| Part | Where |
|---|---|
| Windows, their order and places | `windows.rs`, `snap.rs`; the rules in `crates/kcore/src/places.rs` |
| Keys and mouse | `keys.rs`, `mouse.rs` |
| Taskbar: signs on the right | `tray.rs`, a type with the trait `TraySign` for each |
| Notifications | `notices.rs`, `history.rs`; the rules in `crates/desk/src/notices.rs`. The last fifty are kept |
| The panel for passwords and permissions | `guard.rs` |
| Painting | `paint.rs`; the rules in `crates/gfx/src/scene.rs` |
| Starting programs, the list of programs | `kernel/src/apps.rs` |

What can be decided without a screen is in a crate and has tests there.

Every line that the desktop writes for the tests begins with `desktop| `, in builds with the feature `test-mirror`.

## Windows

A window is a surface of pixels that the kernel keeps for a program, and a queue of 64 events. A program draws in its own
memory and hands over what changed. The kernel compares, copies, and paints only what is different. No memory is shared.

* 32 further places in the queue are for values that threads of the program put there. Who finds them full is told so.
* A new size gives the window a new surface, and the program draws it again.
* **The icons on the desktop** are drawn by a program, `/System/Apps/desktop.app`, which has the background of the screen
  in place of a window. If it ends, the kernel starts it again, three times a minute at most.

## Menus, clipboard and dragging

* **Menus** are all shown by the desktop. A program names the items and gets the choice as an event.
* **The clipboard** is one for the system. It holds text or the names of files, never both.
* **Dragging:** the program hands over paths, a picture and a line of text. The desktop carries them, asks the window under
  the pointer what letting go would do, and tells both how it ended. The window they are let go on does the work. Who is
  told what is in `crates/kcore/src/drag.rs`.

## Painting

The desktop paints into a copy of the screen in memory and copies the rectangles that changed. It does not wait for the
screen, so a picture that moves can be torn for a moment.

* What can be seen is a list of layers from back to front. Each says how far it reaches and what it hides.
* Up to 32 parts that do not overlap are painted anew, each from the topmost layer that covers it.
* The pointer is laid on the finished picture, so nothing is painted because it moves.
* **How fast this is on a real screen is not known.**

**If you change painting**, build with the feature `check-painting` (scenarios `d8-painting-...`). It paints every picture a
second time as a whole and stops at the first pixel that differs. `crates/gfx/tests/scene.rs` does the same without a kernel.

## Drawing and fonts

`crates/gfx` draws for the kernel and the programs, with the processor and with whole numbers only.

* **Colours** are roles in `crates/gfx/src/theme.rs`, such as the ground of content, with a light and a dark colour. A test
  checks the contrast of all pairs, in both themes and with every accent. Do not write a colour into a program.
* **Icons** are described by lines, circles and rectangles and turned into pixels when they are first needed.
* **The font** is Noto Sans Mono. The characters of Western Europe at 16 pixels are built in. Those of Central Europe,
  Turkish and others are read from `/System/Fonts` when they are needed. What no file has is shown as `?`; the text stays
  as it is.

## The registry

`kernel/src/registry.rs` holds every value in memory and writes the file of a branch at each change: the new text beside the
old file, then in its place in one step.

* A value counts at once. The call that sets it returns when the disk has it.
* A program that follows a key is told that something at or below it changed, not what.
* The branches of a user are read when he signs in and forgotten when he signs out.
* `kernel/src/settings.rs` is what the kernel itself acts on.

[The registry](../guide/registry.md) lists the keys.

## Packages and new versions

`crates/pack` checks packages, installs them and removes them. The Installer, Settings and `uninstall` use it through the
SDK. The kernel uses it at the start, to undo an installation that was cut off.

* An installation writes a journal, puts the new files beside their place, moves the old version aside and renames once.
* `install::check` is the one way to an installation and the one place that refuses: a wrong signature, another maker,
  something missing. The kernel itself has no code for signatures.
* The file of a new version of DuffOS is made alike but begins with another word. Only the key of DuffOS may sign it
  (`crates/pack/src/system.rs`). It is written to `/System/Versions/<version>.new`, read again, and gets its name last.

[Packages](../sdk/packages.md) says how you make one, [Starting](../guide/starting.md) how a new version is started.
