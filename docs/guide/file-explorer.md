# File explorer

**File Explorer**

![The File Explorer showing the folder Documents](../pictures/file-explorer.png)

* At the left, the places: **Home**, **Documents**, **Pictures**, **Computer**
  (the disks: each with a bar that shows how full it is and with the room that
  is left on it, to be opened with a click; see **Sticks and other disks**
  above) and **Recycle Bin** (what was deleted, to be brought back or deleted
  for good). The folder whose files are the icons of the desktop is *Desktop*
  in Home.
* At the top: the arrow back to where you were before, the arrow up to the
  folder this one is in, the way to the folder that is shown (Computer,
  the disk, and the folders down to it; a click on a step of the way
  goes there), the button
  **New** (a folder or an empty text file) and the search box, which
  shows only the names that contain what is typed. Typing anywhere in the
  window starts a search too; Escape shows everything again.
* The list: name, kind, size and date modified, said the way people say
  them ("Text file", "20 KB", "Today 12:50"). A click on a heading puts
  the list in that order, a second click turns the order around; folders
  always come first. A narrow window leaves out the kind, a narrower one
  the date too.
* At the bottom: how many items there are.

A double click (or Enter) opens a folder. A file is opened by the program
for files of its kind, and the kind is what the ending of the name says:

| The file | What opening it does |
|----------|----------------------|
| a text file (`.txt`, `.md`, `.log`, ...) | opens in Notepad, or in the program that was chosen for the ending |
| a program (`.app`) | starts it. It has the picture the program asks for |
| a picture (`.bmp`, `.png`, `.jpg`, `.jpeg`, `.gif`) | shows it, in Pictures |
| a PDF document (`.pdf`) | shows it, in the PDF Viewer |
| music (`.mp3`, `.flac`, `.ogg`, `.oga`, `.wav`) | plays it, in Player, and the rest of its folder behind it |
| an archive (`.zip`, `.tar`, `.tar.gz`, `.tgz`, `.gz`) | shows what is in it, in Archive |
| a package (`.duff`) | starts the Installer with it; see [Programs](programs.md) |
| a new version of DuffOS (`.dsu`) | shows it in Programs and Updates, which can take it; see [Programs and Updates](updates.md) |
| a shortcut (`.link`) | opens what it leads to: a folder in this window, a file in its program, a program by starting it. Properties say where it leads |
| a kind no program is set for | shows the programs that open files, to choose one |

**Open with**, in the menu of a file, lists the programs that open such a
file, with the usual one marked. With the box *Always open ... files with
this program* ticked, the one that is chosen is the program for that
ending from then on.

![The chooser of "Open with" for a text file](../pictures/open-with.png)

A file is what its name says *and* what it holds. Where the two do not
agree, the file is not opened, and the message names both: a text that is
called `letter.app` is no program ("What it holds is text, not a program.
It was not started."), a program that is called `tool.txt` is not handed
to Notepad, and a text that is called `note.link` is no shortcut. "Open
with" is no way around that.

The menu of the right mouse button, or the keyboard, does the rest:

| Key | What it does |
|-----|--------------|
| Up, Down, Page Up, Page Down, Home, End | move the selection; among the disks also Left and Right |
| Enter | open |
| Backspace, Alt+Up | the folder this one is in |
| Alt+Left | back |
| F2 | rename |
| Delete | delete: to the Recycle Bin, without a question |
| Shift+Delete | delete for good; it asks first, because what is deleted that way cannot be brought back |
| Ctrl+C, Ctrl+X, Ctrl+V | copy, cut, paste: *Copy* puts a copy where it is pasted, *Cut* moves the thing there |
| Ctrl+Shift+V | paste, and move what was copied on another disk |
| Ctrl+Shift+N | new folder |
| Ctrl+F | the search box |
| Alt+Enter | properties: kind, the program that opens it (for a program: its name and version), location, size, what a folder contains, date modified, whose it is and who can do what with it; for a disk, its name and format, where it is, what it contains, its size and the free space |
| Shift+F10 | the menu of what is selected |
| F5 | read the folder again |

Several things are selected at once as on the desktop: Ctrl and a click takes
one more in, or out; Shift and a click, or Shift and Up or Down, everything
from the last one to this; Ctrl and Up or Down move the mark, and the space bar
takes the marked entry in, or out; Ctrl+A selects everything in the folder and
Escape nothing. Open, Cut, Copy, Compress to ZIP, Delete and Properties then
work on all of it: Delete sends all of it to the Recycle Bin ("Moved 5 things
to the Recycle Bin."), Shift and Delete ask once ("Do you want to delete sub,
a.txt, b.txt and 2 more, and what the folders among them hold (1 file)?"),
Properties count the things and what they hold together, the menu of the right
button on one of them is for all of them, and the line at the bottom says how
many are selected. A name is given to one thing at a time, and no more than
eight things are opened at once.

The list follows what other programs do to the folder by itself: a file
saved in Notepad or made at the Command Prompt appears without a refresh.
When something goes wrong the window says so in plain words ("There is
already something with this name.", "There is no room left on the
disk.").

**Rights.** On a volume with DuffFS each file and folder belongs to somebody, and
says what its owner and what all others can do with it. *Properties* show that,
and **Rights...** there changes it: *You can change it*, *Others can read it*,
*Others can change it*, and for a folder *The same for everything in it*. Without
the tick at the first one nothing that one does changes the file by mistake, until
it is put back. On a computer without [users](users.md) only this one is there. A
file that is protected is not written, and in a folder that is protected nothing
is made, renamed or deleted; the window says so ("It is protected, or its folder
is. The rights can be changed in Properties."). So a file that is to stay needs a
folder that is protected: its own protection keeps what is in it. FAT32 has no
place for owners and rights, and on a stick or a second disk they do not count,
for a user there may be somebody else on every computer: *Properties* do not speak
of them. What the rights mean for several users is in [Users](users.md).

**Archives** are unpacked and made from the menu of the right mouse button.
*Extract here* unpacks one where it lies, and gives what comes out of it a
folder of its own if it is more than one thing; *Extract to "photos"* always
makes the folder; *Compress to ZIP* makes an archive of what is selected,
beside it. The work is done by the program Archive in a small window of its
own, with a bar, the name of the file it is at, and *Cancel*, so that the File
Explorer goes on meanwhile. Where a name is taken, that window asks: *Replace*,
*Skip*, *Keep both* or *Cancel*, and *For all that follow* answers it for the
rest as well.

**Archive**

A double click on an archive opens a window with what is in it, folder by
folder, as the File Explorer shows the disk; the column *Packed* is what a
file takes up in there. *Extract all...* and *Extract...* unpack everything or
what is selected, into a folder one chooses. *Add...* puts a file into the
folder that is shown, and so do files that are dropped on the window or pasted
into it. A double click on a file in it opens a copy: what is changed there
does not go into the archive, and a program has to be unpacked before it is
started. *New...* in its menu makes an archive.

It reads and writes ZIP (with the sizes and the names of today, but without a
password), tar, and tar packed with gzip; a `.gz` holds one file, and nothing is
added to it. An archive made here says that it comes from Unix: the `unzip` of
Ubuntu spoils the accents in the names of one from MS-DOS. Before Archive
unpacks anything it knows how much room that takes and says if there is not as
much. **No name in an archive leads out of the folder that was chosen**, and
nothing is unpacked into `/System` or `/Apps`: a file with such a name, or with
one that a volume cannot have, is left out and named. In a ZIP from a Mac an accent is a character
of its own; Archive puts it together with its letter, so that the name can be typed. A file that is there
already and only looks the same is never replaced: the new one gets a number. The new archive is written
beside the old one and takes its place at the end, so that a power cut or
*Cancel* leaves the old one whole. Where a file is there already it asks as the File
Explorer does, and begins with *Keep both* if the one that is there is newer or as
old, so that Enter alone loses nothing.

At the Command Prompt it works without a window and asks nothing: `zip` and
`unzip`, or `/System/Apps/archive.app` with `-l`, `-c`, `-x` and `-e` for the
other kinds. `/docs/archive.txt` has all of it.
