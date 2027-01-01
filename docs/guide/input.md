# Input

**The keyboard.** A layout says what the keys type. There are seven, and they
are those that Windows has under the same names:

| Name | In the registry | Sign | What to know |
|------|-----------------|------|--------------|
| US | `us` | US | in use while nothing else was chosen |
| US International | `us-intl` | INT | the American keys; `'`, `"`, `` ` ``, `~` and `^` wait for a letter to put an accent on |
| UK | `uk` | UK | |
| Italian | `it` | IT | AltGr with `ì` types `~`, and AltGr with `'` types `` ` ``: on Windows these two cannot be typed, and the Command Prompt needs them |
| German | `de` | DE | |
| French | `fr` | FR | |
| Spanish | `es` | ES | |

*Settings* has the list of those one wants, on its page *Keyboard*: the one
at the top is in use, and the Windows key with the space bar changes between
the first two. All keyboards of the computer have the same one. An accent
that waits for its letter shows nothing until that comes; a blank types the
accent alone. With Caps Lock the letters with an accent are large ones too:
`È`, `É`, `Ò`, `À` and `Ù` on an Italian keyboard.

**The mouse.** A double click opens things, dragging moves, resizes and
selects, the wheel scrolls what is under the pointer. The button "back" at
the side of a mouse does what Alt and the arrow to the left do: in the File
Explorer it goes back. The right button opens a menu that belongs to what it
is pressed on:

| Pressed on | The menu offers |
|------------|-----------------|
| the desktop | View (Show the icons), Sort by (Name, Kind), Refresh, New (Folder, Text file), Paste, Paste shortcut, Open the folder Desktop, Settings. With the icons hidden: View, Refresh, Open the folder Desktop, Settings |
| an icon on the desktop | Open, Cut, Copy, Rename, Delete, Properties |
| the icon of the Recycle Bin | the same, and Empty the Recycle Bin |
| one of several icons that are chosen | the same for all of them, without Rename |
| a title bar, the taskbar button of a single window, or the small picture of a window | Restore, Minimize, Maximize, Close |
| a taskbar button that stands for several windows | New window (not for a program that can only be open once, or that opens its windows itself), Close all windows |
| the empty part of the taskbar | Task Manager, Show the desktop |
| a file or a folder | Open, Open with (a file), Cut, Copy, Shortcut on the desktop, Compress to ZIP, Rename, Delete, Properties; for an archive *Extract here* and *Extract to "name"* in place of *Compress to ZIP* |
| several things in a folder | Open, Cut, Copy, Compress to ZIP, Delete, Properties, for all of them |
| the empty part of a folder | New folder, New text file, Paste, Refresh, Properties |
| a disk, under *Computer* | Open, Safely remove (one that can be taken out), Check, Properties |
| the empty part beside the disks | Refresh, Manage disks |
| a thing in the Recycle Bin | Restore, Delete for good, Properties |
| the empty part of the list of the Recycle Bin | Empty the Recycle Bin, Refresh, Properties |
| a heading of the file list | the order of the list |
| a place in the sidebar of the File Explorer | Open, Open in a new window; for *Computer* also Manage disks |
| text in Notepad or in a text field | Undo, Redo, Cut, Copy, Paste, Select all |
| the Command Prompt | Copy, Paste, Select all |
| a row of the Task Manager (also Shift+F10) | Switch to, End task; for a program also Low priority and Normal priority, with a mark beside the one it has |
| a question or a message | its answers: *Save*, *Don't save*, *Cancel*, ... |
| the panel that chooses a file | Open or Save, Go up one folder, Cancel |

What cannot be done at the moment is shown pale. Escape, or a click
somewhere else, closes a menu. The keys that do the same as an item stand
at its right (*Ctrl+V* beside *Paste*); the switch on the page *Keyboard*
of *Settings* takes them out of every menu, and the keys go on working.

An item with an arrow at its right has a menu of its own, which opens
beside it when the pointer rests on the item, or at a click: *New* in the
menu of the desktop holds *Folder* and *Text file*. With the keys, the
arrow to the right or Enter opens it, and the arrow to the left or Escape
puts it away again.

**The touchpad.** One that says where the fingers are is more than a mouse:

| With the fingers | What it does |
|---|---|
| move one | the pointer goes with it, the further for the same way the faster the finger is |
| tap | a click; with two fingers the right button, with three the middle one |
| tap, and put the finger down again at once | drags, a window or across a text, until the finger is lifted |
| move two | scrolls, and what is in the window goes the way the fingers go |
| press the pad | the left button for as long as it is pressed; in the lower right corner, or with two fingers side by side, the right one. Buttons beside a pad are the left and the right one |

The ball of the hand and a thumb that rests on the pad do nothing, and neither does
a touch while somebody types and for 0.4 seconds after. On the page *Mouse and
touchpad* of Settings the speed is chosen, tapping is switched off, the contents are
made to go the other way, and the pad is made to listen during typing. That is each
user's own. *Left-handed* there is for the mouse alone.

This is for touchpads that follow Microsoft's description of a *precision touchpad*,
as nearly all laptops have them since about 2015, over USB or over I2C, a bus inside
the computer. Every other one is the mouse that it plays, and does what it does by
itself. **No hand has ever tried it**: how fast the pointer is, how long a touch is a
tap, how far two fingers go for a line, all of that was chosen on paper.

**What takes longer than a moment** (copying, moving, deleting, emptying the bin) gets a small window with a bar, the name of
the file and **Cancel**, in the File Explorer and on the desktop. On the desktop one can go on meanwhile, and up to four such
things go on at once; the File Explorer does one after the other. Cancel, Escape and the X stop it, and what was stopped is said: a copy
leaves nothing half there, and what was to be moved to another disk is still where it was. Once everything has arrived and is
only being taken away from where it was, Cancel is grey: stopping then would leave it in both places.

**Accents.** A letter and an accent behind it, as a Mac writes them, are drawn as one sign, and the caret goes
over both: all letters of Latin-1 and Latin Extended-A. Names and texts stay on the disk as they are.

**Copy and paste.** Ctrl+C, Ctrl+X and Ctrl+V work in every program and in
every text field, and what is copied in one program can be pasted in
another: a line from the Command Prompt into Notepad, a path from Notepad
onto the command line, a file name into the search box. Files that were copied
are copied where they are pasted, and files that were cut are moved there, on
the same disk or on another one. Ctrl+Shift+V moves what was copied on another
disk. In the File Explorer, Escape breaks off what takes too long: what was
done until then stays, and nothing is left of the file or folder that was on
its way. If it was a move, pasting once more moves the rest.

**Dragging.** Files and folders are carried from one window to another
with the mouse: out of the list of a File Explorer and off the desktop,
into either, and onto a program. Press on a thing, or on one of several
that are chosen, and move the pointer with the button held: the things go
with the pointer, and beside it are the picture of the thing and its name,
or "3 things". The system carries them and every program takes part in
the same way, so that what is said here holds wherever the things come
from and wherever they go.

![A file dragged out of a File Explorer onto the desktop: its name goes with the pointer, and the cell that would take it is lit](../pictures/drag.png)

The place that would take the things lights up, and a sign beside the
pointer says what letting go would do: nothing more for a move, a plus for
a copy, a crossed circle where nothing takes them.

| Let go | And |
|--------|-----|
| in the list of a File Explorer, on a file there, or on a heading | the things are moved into the folder that is shown, and are what is selected there; if they come from another disk, they are copied |
| on a folder, or on a shortcut to one, in a list or on the desktop | the same, into that folder |
| on a disk, under *Computer* | they are put at the top of that disk, if it is open |
| on a place at the left of the File Explorer | into that place |
| on the Recycle Bin, at the left of the File Explorer or on the desktop | what Delete does: they go to the bin, with the record that brings them back; what comes from another disk is deleted for good, after a question |
| on the desktop, where no icon is | into `/Home/Desktop`; the icon stands in the cell it was let go over, also after a restart |
| on the icon of a program, or of a shortcut to one | the files are opened with that program; up to eight, and no folder |
| on Notepad | the file is opened, after the question about changes that are not saved; one file, and no folder |
| on Pictures | the picture is shown; one file, and no folder |
| on Player | the files, and what is in the folders, are played in the place of what is in its list |
| on the PDF Viewer | the document is opened in place of the one that is shown; one file, and no folder |
| on Archive | the things are put into the archive, into the folder of it that is shown |
| on Programs and Updates | a file with a new version of DuffOS (`.dsu`) is looked at |
| on the Command Prompt | the path is written at the prompt, in quotes if it holds a blank or a sign that would mean something there: type `cat `, let a file go, press Enter |
| on Settings, the Task Manager, the Calculator, a title bar, the taskbar | nothing: the crossed circle |

**On one disk letting go moves, and to another disk it copies**, so that a
stick that is taken along does not take the only copy with it. With Ctrl held
when the button is let go the things are copied in any case, and with Shift
held they are moved to another disk as well: they are taken away from the first
only when they are safe on the second. The sign beside the pointer says which
it is. Escape carries them no further, and so does letting go where nothing
takes them: everything is as it was, and what was chosen is still chosen.
Nothing is taken where the thing already is, and a folder goes neither into
itself nor into a folder inside it. A name that is taken, or a volume that is
full, is said with the words Paste has for it. The window the things went to
comes to the front.

A window that is covered, or was put away, is reached on the way: rest on
its button on the taskbar, and it comes to the front. A button that stands
for several windows shows their pictures, and resting on one of them
brings that window. The list of the File Explorer moves by itself while
the pointer rests at its upper or lower edge with something carried, so
that a folder out of sight can be reached. An icon of the desktop that is
dragged on the desktop goes to another cell, as before.

Nothing is dragged out of the Recycle Bin, text is not dragged yet, and
the right button drags nothing. Whatever a drag does, the keys do too:
Cut or Copy and Paste, Delete, *Open with*.
