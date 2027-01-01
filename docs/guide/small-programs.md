# Small programs

**Code:** `DuffOS-Apps/notepad/`, `DuffOS-Apps/pictures/`, `DuffOS-Apps/pdf-viewer/`, `DuffOS-Apps/pdf/`, `DuffOS-Apps/player/`, `DuffOS-Apps/calc/`, `DuffOS-Apps/archive/`, `crates/picture/`, `crates/player/`, `crates/text/`, `crates/media/`, `crates/calc/`, `crates/archive/`

These programs come with DuffOS: Notepad, Pictures, PDF Viewer, Player, Calculator and Archive. Open a file of their kind in the
[File Explorer](file-explorer.md). Notepad, Player and Calculator are also in the Menu.

In all but the Calculator, Ctrl+O opens another file, and so does a file that you drop on the window. In Archive a dropped file goes
into the archive. Ctrl+P [prints](printing.md) in Notepad, Pictures and the PDF Viewer. `/docs` on your system has a text for each
program with all its keys.

## Notepad

![Notepad with a text file that has unsaved changes](../pictures/notepad.png)

Notepad edits plain text files of up to 1 MB. A star in the title means that there are changes you have not saved.

| Key | What it does |
|-----|--------------|
| Ctrl+N | new text |
| Ctrl+S, Ctrl+Shift+S | save; save under another name |
| Ctrl+Z, Ctrl+Y | undo, redo |
| Ctrl+X, Ctrl+C, Ctrl+V, Ctrl+A | cut, copy, paste, select all |
| Ctrl+F | find: Enter goes to the next place, Shift+Enter to the one before, Escape closes the bar |
| F3, Shift+F3 | find the next, the previous |

Double-click selects a word, a triple click a line, and a click on a line number that line.

If the disk with the file is taken out, the text stays in the window, and you can save it on another disk.

## Pictures

Pictures shows `.jpg`, `.jpeg`, `.png`, `.gif` and `.bmp`. The bar below has the name, the size and the place in the folder.

| Key | What it does |
|-----|--------------|
| Left, Right | the previous, the next picture in the folder |
| + and -, or the wheel | larger, smaller (5 to 1600 %) |
| 0, F | actual size; fit the window |
| R | turn to the right. The file does not change |
| Shift+arrow, or drag | move a picture that is larger than the window |
| Space | stop or go on with a picture that moves |
| F11 | the whole screen, and back |
| Ctrl+C, Delete | copy the file; move it to the Recycle Bin |
| Alt+Enter | properties |

A picture needs four bytes of memory for each pixel. If there is not enough, a JPEG is read at a half, a quarter or an eighth of
its size, and the bar says so; other kinds are refused. WebP, HEIC, AVIF, TIFF and SVG cannot be shown.

## PDF Viewer

The bar at the top has the outline, the page number, which you can type, and the size.

| Key | What it does |
|-----|--------------|
| Up and Down; Page Up, Page Down, Space | a few lines; nearly a window |
| Left, Right | the previous, the next page. If the page is wider than the window, they move it, and Ctrl+Page Up and Ctrl+Page Down change the page |
| Home, End, Ctrl+G | the beginning, the end, a page by its number |
| Alt+Left | back to where you were before a link |
| +, -, 0 | larger, smaller (10 to 400 %); actual size |
| F, W | as wide as the window; the whole page |
| O | the outline |
| Ctrl+F, F3, Shift+F3 | find; the next place, the previous |
| Ctrl+A, Ctrl+C | select the page; copy |

Drag over text to select it, up to 64 pages. A link to the web only shows its address, which you can copy: DuffOS has no
browser. The password of a document is asked for each time and never kept.

**Damaged or hostile documents:** the viewer shows what it can read. It leaves out a page that takes longer than a minute or
needs too much memory, and says so. A file larger than half of the memory a program may have (a quarter of the computer's) is
refused.

It cannot fill in forms, add notes, check signatures, or play films and sound, and it never runs the programs inside a document.
It does not remember the page you were at.

## Player

Player plays `.mp3`, `.flac`, `.ogg`, `.oga` (Ogg Vorbis) and `.wav`. After the file you open come the others of its folder,
without a gap. Files and folders that you drop on it replace the list.

| Key | What it does |
|-----|--------------|
| Space | pause, go on |
| Left, Right | five seconds back, forward |
| Ctrl+Left, Ctrl+Right | the previous, the next song |
| Up, Down, Enter | choose a song in the list, and play it |
| +, - | louder, softer: only Player, not the whole computer |
| R | repeat all, this song, or nothing |

The media keys of a keyboard work whichever window is in front. Closing the window ends the music. Player remembers its volume
and what it repeats.

A file that cannot be played is marked in the list and skipped. Without a sound device the time runs on, and Player says that
nothing is heard; see [Sound](sound.md). It cannot play `.m4a`, `.aac`, `.wma` and `.opus`, and has no saved playlists and no
equalizer.

## Calculator

The button at the upper left, or Alt+1, Alt+2 and Alt+3, changes the calculator:

| | For |
|---|---|
| Standard | percent, squares, square roots |
| Scientific | functions, pi and e, angles in degrees (F3) or radians (F4) |
| Programmer | whole numbers of 64 bits, in four bases at once (F5 to F8) |

Type a term, with brackets if you like, and press Enter. Results are decimal numbers of up to 34 digits, so `0.1 + 0.2` is
exactly 0.3, and `200 + 10%` is 220.

A point and a comma both are the decimal sign. Put a semicolon between two values of a function: `root(27; 3)`.

Ctrl+H shows the earlier terms. The memory has the keys MS, MR, M+, M- and MC. At the prompt, `calc` does the same.

## Archive

Archive opens `.zip`, `.tar`, `.tar.gz`, `.tgz` and `.gz` and shows what is in them, folder by folder. To only unpack or pack, use
the menu of the [File Explorer](file-explorer.md#archives).

| To | Do this |
|----|---------|
| unpack | **Extract all...**, or select files and **Extract...** (Ctrl+E) |
| add files | **Add...** (Insert), drop them on the window, or paste them |
| make an archive | *New...* in the menu (Ctrl+N); the ending of the name says which kind |
| look at a file | double-click it. This opens a copy: **your changes to it do not go into the archive** |

* A program has to be unpacked before you can start it.
* An archive with a password or in several parts can be looked at, but not unpacked. A `.gz` holds one file, and you cannot add
  another.
* Archive checks first that there is enough room. Cancelling, or a power cut, leaves an archive that you change as it was.
* **Nothing lands outside the folder you chose**, or in `/System` or `/Apps`. Files with such names are left out and listed.
* If a file is already there, it asks. Enter alone never replaces a file that is newer or as old.

At the prompt use `zip` and `unzip`. For all kinds there is `/System/Apps/archive.app`, which asks nothing and replaces no file
when it unpacks: `-l photos.zip` lists, `-c photos.zip a.bmp` makes or adds, `-x photos.zip Pictures` unpacks into a folder, and
`-e photos.zip` unpacks here.
