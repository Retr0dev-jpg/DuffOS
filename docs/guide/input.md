# Keyboard, mouse, touchpad and dragging

**Code:** `crates/kcore/src/keyboard/`, `crates/kcore/src/drag.rs`, `crates/hid/src/touchpad.rs`, `kernel/src/input.rs`, `kernel/src/touchpad.rs`, `kernel/src/clipboard.rs`, `kernel/src/gui/`

How to choose what the keys type, what the mouse and the touchpad do, and how to copy, paste and drag from one program to
another. The keys for windows are in [The desktop](desktop.md).

## Keyboard layouts

On the page *Keyboard* of [Settings](settings.md) you make a list of up to five layouts. The top one is in use. The Windows
key with the space bar, or a click on the sign in the taskbar, changes between the first two. All keyboards of the computer
use the same layout.

| Layout | In the registry | Sign |
|--------|-----------------|------|
| US (the default) | `us` | US |
| US International | `us-intl` | INT |
| UK | `uk` | UK |
| Italian | `it` | IT |
| German | `de` | DE |
| French | `fr` | FR |
| Spanish | `es` | ES |

The keys are those of the Windows layouts of the same names, with one addition: on the Italian one AltGr+`ì` types `~`
and AltGr+`'` types `` ` ``, which the Command Prompt needs. On US International the keys `'`, `"`, `` ` ``, `~` and `^` wait for a
letter to put an accent on.

An accent that waits shows nothing until you type its letter; the space bar types the accent alone. Caps Lock makes accented
letters large too.

The registry has the layout at `system/keyboard/layout` and the others at `system/keyboard/other layouts`.

## The mouse

Double-click to open, drag to move or select, and turn the wheel to scroll what is under the pointer. The "back" button at
the side does what Alt+Left does: in the File Explorer it goes back.

**The right button opens a menu** for what you press it on: an icon, a file, a folder, a disk, the empty part of a folder, a
title bar, a taskbar button, the taskbar, selected text, a row of the Task Manager. Some of these are easy to miss:

| Press on | For |
|------------|-----------------|
| the empty desktop | new files, sorting, *Paste shortcut*, hiding the icons |
| a taskbar button for several windows | *New window*, *Close all windows* |
| the empty part of the taskbar | *Task Manager*, *Show the desktop* |
| an archive | *Extract here*, *Extract to "name"* |
| any other file or a folder | *Compress to ZIP*, *Shortcut on the desktop* |
| a place at the left of the File Explorer | *Open in a new window* |
| a program in the Task Manager | *Low priority*, *Normal priority* |

Pale items cannot be used at the moment. Escape or a click elsewhere closes a menu. An item with an arrow has a menu of its
own: rest on it, click it, or press Right. Up, Down, Home, End, the page keys and first letters move the mark, and Enter chooses.

Beside an item stand the keys that do the same. To hide them in every menu, use the switch on the page *Keyboard*.

## The touchpad

| With the fingers | What it does |
|---|---|
| move one | moves the pointer; a faster finger moves it further |
| tap | a click; with two fingers the right button, with three the middle one |
| tap, and put the finger down again at once | drags until you lift the finger |
| move two | scrolls; the contents go with your fingers |
| press the pad | the left button; in the lower right corner, or with two fingers side by side, the right one |

The pad ignores the ball of the hand, a resting thumb, and touches while you type and for 0.4 seconds after. On the page *Mouse
and touchpad* of Settings you change the speed, tapping, the direction of scrolling and whether the pad listens during typing.

This works with *precision touchpads*, which most laptops have had since about 2015, over USB or I2C. Any other pad works as
the mouse it pretends to be. **Nobody has tried any of this with a real touchpad**: the speeds and times were chosen on paper.

## Copy and paste

Ctrl+C, Ctrl+X and Ctrl+V work in every program and text field, and between programs: a line from the Command Prompt into
Notepad, for example.

With files, Ctrl+X moves them where you paste, on the same disk or another. In the File Explorer and on the desktop,
Ctrl+Shift+V moves files you copied with Ctrl+C.

Anything that takes longer than a moment (copying, moving, deleting, emptying the bin) shows a small window with **Cancel**.
On the desktop you can go on working, with up to four of these at once; a File Explorer window does one after the other. If you
cancel a copy, the file that was on its way is removed. If you cancel a move to another disk, what had not arrived is still
in its old place. At the end, while the originals are being removed, you cannot cancel any more.

## Dragging files

Press on a file or folder, or on one of several you have chosen, and move the pointer with the button held. The place that
would take it lights up, and a sign beside the pointer says what letting go does: no sign is a move, a plus a copy, a crossed
circle nothing.

![A file dragged out of a File Explorer onto the desktop: its name goes with the pointer, and the cell that would take it is lit](../pictures/drag.png)

**On the same disk, dragging moves. To another disk, it copies.** Hold Ctrl when you let go to copy in any case, or Shift to
move in any case. Escape stops the drag.

| Let go on | What happens |
|--------|-----|
| a File Explorer, the desktop, a folder, a shortcut to a folder, a disk, a place at the left of the File Explorer | the things go there |
| the Recycle Bin | they are [deleted](icons-and-recycle-bin.md#the-recycle-bin); from another disk for good, after a question |
| the icon of a program or its shortcut | the program opens them, up to eight files and no folder |
| Notepad, Pictures, PDF Viewer | the file is opened in that window; one file and no folder |
| Player | the files, and those in the folders, replace its list |
| Archive | they are added to the archive, in the folder that is shown |
| Programs and Updates | a new version of DuffOS (`.dsu`) is looked at |
| Command Prompt | the path is written at the prompt: type `cat `, let the file go, press Enter |

To reach a covered window, rest on its taskbar button while you drag; for a button with several windows, then rest on a
picture. Rest at the top or bottom edge of a file list to scroll it.

You cannot drag text, things out of the Recycle Bin, or anything with the right button. Use Cut, Copy and Paste or
*Restore* for these.
