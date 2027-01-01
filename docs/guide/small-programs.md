# Small programs

**Notepad**

![Notepad with a text file that has unsaved changes](../pictures/notepad.png)

A simple editor for text files, with line numbers at the left. The title of
the window shows the name of the file, with a star in front of it while
there are changes that are not saved.

| Menu | Items |
|------|-------|
| File | New (Ctrl+N), Open (Ctrl+O), Save (Ctrl+S), Save as (Ctrl+Shift+S), Print (Ctrl+P; see **Printing** below), Close (Alt+F4) |
| Edit | Undo (Ctrl+Z), Redo (Ctrl+Y), Cut (Ctrl+X), Copy (Ctrl+C), Paste (Ctrl+V), Select all (Ctrl+A), Find (Ctrl+F), Find next (F3), Find previous (Shift+F3) |

*Open* and *Save as* show the folders and files to choose from, in the
same window. *Find* opens a bar at the bottom: Enter goes on to the next
place, Shift+Enter to the one before, Escape puts the bar away.

With the mouse: a click puts the caret there, a double click selects a
word, a triple click a line, dragging selects from here to there, a click
on a line number selects that line, the wheel scrolls. With the keyboard:
the arrow keys, Home, End, Page Up and Page Down move the caret; with Ctrl
they go by words and to the start or the end of the text; with Shift they
select.

Notepad opens plain text files of up to 1 MB. For anything else (a
picture, a file that is too large) it says in a sentence why it cannot
show the file, and leaves the file alone.

If the disk goes that the file is on, the text stays in the window. Saving says
"The disk STICK is not in the computer any more, or it was closed. Put it back,
or save the text on another disk.", and offers **Save as...**.


**Pictures**

Shows a picture as large as there is room, and never larger than it is; the
bar below says what the file is called, how many pixels it has, in how many
percent it is shown and which one of its folder it is.

| Key | What it does |
|-----|--------------|
| Left, Right | the picture before and the next one in the folder, by name |
| +, -, or the wheel | larger and smaller, from 5 to 1600 %; the wheel does it at the place under the pointer |
| 0, F | one pixel of the picture is one of the screen; as large as there is room |
| R | turns it to the right, for the eye alone: the file stays what it is |
| Shift and an arrow, or the mouse | moves a picture that is larger than the window |
| Space | stops a picture that moves, or lets it go on |
| F11, Escape | the whole screen, with nothing on it but the picture, and back to the window; the pointer goes after three seconds and comes back when it is moved |
| Ctrl+P | prints it on one page, turned if it is wide, or saves it as a PDF |
| Ctrl+O, Ctrl+C, Delete, Alt+Enter | opens another one; copies the file; puts it into the Recycle Bin and goes on with the next; its properties |

A photograph is turned as the camera was held. Where a picture has holes,
squares in two colours show through. A picture is unpacked in memory, four
bytes for each pixel. A photograph (JPEG) for which the computer has not as much is
read at a half, a quarter or an eighth of its size, and the bar says so, once more when it is
made larger than what was read. Any other picture that is too large is refused
with a sentence that says so. So is a file of a kind it does not know, by the
name of the kind: WebP, HEIC, AVIF, TIFF and SVG among them.

**PDF Viewer**

Shows a PDF document, its pages one below the other. The bar at the top has
the outline, the number of the page, which can be typed, and the size; the
line at the bottom says where a link leads, and whether something on the page
could not be shown.

| Key | What it does |
|-----|--------------|
| Up, Down; Page Up, Page Down, Space | a few lines; nearly a window |
| Left, Right | the page before, the next one. A page that is wider than the window is moved to the side instead, and Ctrl+Page Up and Ctrl+Page Down change the page |
| Home, End, Ctrl+G | the beginning, the end; type the number of a page |
| Alt+Left | back to where one was before a link, or a heading of the outline |
| +, -, 0, F, W | larger, smaller, from 10 to 400 %; the actual size; as wide as the window; the whole page |
| O | the outline: the arrow keys choose, Enter goes there |
| Ctrl+F, F3, Shift+F3 | find words; the next place, the one before |
| Ctrl+A, Ctrl+C | mark the page; copy what is marked |
| Ctrl+O, Ctrl+P, F10 | another document; print it, or some of its pages; the menu |

With the mouse text is marked by drawing over it, a word with a double click,
a line with a third one, and with Shift everything up to the click, over 64
pages at most. Beside the text the page itself is held and moved. A link goes
to where it leads in the document; if that is the web, its address is shown and
can be copied, for DuffOS has no browser. A document with a password asks for
it, and does not keep it.

**A document can be damaged, or made to do harm**, and what can be read of it
is shown all the same. A page that takes longer than a minute, or more memory
than there is, is left out with a sentence in its place, and the others can be
read; that holds too when the drawing of it goes wrong altogether, for the
pages are drawn in a thread that can end without the program (see
[Tasks](../internals/tasks.md)). A program may use a quarter of the memory of the computer,
and a file that is larger than half of that is refused, with a sentence that
says how much it would need. Where there is too little for a page at the size
that was chosen, it is drawn with fewer dots, and the line at the bottom says
so.

What it does not do: fill in forms, write notes, check signatures, play films or
sound, or run the programs that some documents carry. It does not remember the
place for the next time. Its fonts and the program code of others in it have
licences of their own, which *Licences...* in its menu shows.
`/docs/pdf.txt` has all of its keys.

**Player**

Plays the music of a folder: the file that was opened, and behind it the others
of its folder in the order of the File Explorer, without a gap between two. It
reads WAV, FLAC, MP3 and Ogg Vorbis (`.wav`, `.flac`, `.mp3`, `.ogg`, `.oga`).
A double click on such a file starts it, and so do the Menu and the command
`/System/Apps/player.app <file>...`; files and folders that are dropped on it
take the place of what is in its list.

At the top is what the file says about itself, the title, who plays it, the
album and the cover, or else its name. Below that are the knob for the place in
the song, the list, and at the bottom how loud Player is beside whatever else is
heard, what is played again, and the buttons.

| Key | What it does |
|-----|--------------|
| Space | stop for a while, go on |
| Left, Right | five seconds back, five seconds forward |
| Ctrl+Left, Ctrl+Right | the song before, the next one |
| Up, Down, Enter | go through the list; play the song that is marked there |
| +, - | louder, softer: Player alone, and not everything |
| R | play again: all of them, this one, nothing |
| Ctrl+O, F10 | open another file; the menu |

The keys for music of a keyboard work whichever window is in front. Player
remembers how loud it was and what was to be played again (`apps/player`).
Closing its window ends the music.

A file that cannot be played has a sign in the list and a sentence that says
why, and is passed over in the middle of others. One that was cut off is played
as far as it goes. On a computer without a device for sound the time goes on,
and Player says that nobody hears it.

What it does not do: `.m4a`, `.aac`, `.wma` and `.opus`; lists that are kept in
a file; changing what a file says about itself; an equalizer. It has one window,
and it does not keep a computer awake, which nothing sends to sleep.
`/docs/player.txt` has its keys.

**Calculator**

Three calculators in one window, which the button at the upper left or Alt
with 1, 2 and 3 changes between: *Standard*, with percent, squares and square
roots; *Scientific*, with functions, pi and e, and angles in degrees or
radians; *Programmer*, with whole numbers of 64 bits that are shown in four
bases at once. One types a term, with brackets, or presses the keys of the
window. What it comes to shows while it is typed, and Enter works it out.

It does not calculate with the binary numbers of the processor but with
decimal ones of fifty digits, 34 of which are shown: `0.1 + 0.2` is 0.3.
`200 + 10%` is 220. The decimal sign is that of the language, and a point and
a comma are both read as one, so the two values of a function have a semicolon
between them: `root(27; 3)`. There is a memory (MS, MR, M+, M-, MC), and
Ctrl+H opens a list of the terms before, at the right. `/docs/calculator.txt`
has every key.
