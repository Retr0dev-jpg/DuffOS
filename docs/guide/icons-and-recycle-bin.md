# Icons and recycle bin

**The icons on the desktop.** What is on the desktop is what is in the folder
`/Home/Desktop`: every file and every folder there is an icon, and a file that
any program puts there appears at once. A new desktop has seven, all of them
shortcuts: Computer (the disks), Home, Documents, Notepad, Command Prompt,
Settings and Recycle Bin. A live system, from the ISO image, has an eighth,
*Install DuffOS*. The icons stand in the cells of a grid, from the upper right
corner down, and they are arranged as on any desktop: chosen one or several at
a time, dragged to other places, named, copied, moved and deleted. An icon that
is dragged goes with the pointer, faint, and stands in the cell nearest to
where it is let go; the columns of the grid reach from the right edge of the
screen to the left one, whatever size the screen has.

| To | Do this |
|----|---------|
| choose an icon | click it; or, with the keyboard on the desktop, the arrow keys, or the first letter of its name |
| choose several | Ctrl and a click takes one more in, or out; Shift and a click takes everything from the last one to this; dragging across the background draws a frame, and what it touches is chosen. With the keys: Shift and the arrow keys; Ctrl and the arrow keys move the mark, and the space bar takes the marked icon in, or out; Ctrl+A is all of them |
| open what is chosen | double-click it, or press Enter, or *Open* in its menu; up to eight things at once |
| move what is chosen | drag it to other cells, or press Alt and an arrow key. Dropped onto a folder, or onto a shortcut to a folder, it is moved into that folder; dragged into a window, it goes where it is let go (see **Dragging** below) |
| give an icon another name | F2, or *Rename* in its menu: the name is typed under the icon. Enter takes it, Escape leaves the old one |
| copy, cut, paste | Ctrl+C, Ctrl+X, Ctrl+V, or the menus; the File Explorer and the desktop paste what the other has copied |
| put a shortcut to something on the desktop | in the File Explorer, *Shortcut on the desktop* in the menu of a file, a folder or a program; or copy the things, and choose *Paste shortcut* in the menu of the desktop: one shortcut for each, and the things stay where they are |
| delete what is chosen | Delete, *Delete* in the menu, or drag it onto the Recycle Bin: it goes to the bin, without a question. Shift and Delete delete for good, after one question for all of it |
| make a folder or a text file | *New* in the menu of the desktop, then *Folder* or *Text file*; or Ctrl+Shift+N for a folder: the new thing stands where the menu was asked for, with its name ready to be typed over |
| put the icons in order | *Sort by* in the menu of the desktop, then *Name* or *Kind* |
| see what there is to know about what is chosen | Alt+Enter, or *Properties*: of one thing, or of several counted together |
| open the menu with the keys | Shift+F10: the menu of what is chosen, or of the desktop |
| give the keyboard to the desktop | click on the background, or press Ctrl+Alt+D |
| choose nothing | click on the background, or press Escape |
| read the folder again | F5, or *Refresh* in the menu of the desktop; the desktop follows what happens in the folder by itself |
| take the icons away, or bring them back | *View* in the menu of the desktop, then *Show the icons*, which has a mark beside it while they show; or the switch in *Settings* |

An icon stays where it was put, also after a restart: the registry holds
the cell of each (`apps/desktop/places`). A file that any program puts
into the folder takes the next free cell and moves nothing. On a smaller
screen an icon whose cell is not there stands in the nearest free one, and
is back in its own when the screen is large again. Should there be more
icons than cells, the menu of the desktop says how many are not shown
(*Open the folder Desktop (3 more there)*), and the File Explorer shows
them all.

![Two folders and two text files made on the desktop, three of them chosen with a frame](../pictures/desktop-icons.png)

**Shortcuts.** A shortcut is a small text file whose name ends with
`.link`. Its first line says that it is one, and the second where it
leads: to a program, by the name the registry knows it by, or to a file
or a folder, by its path.

```
/Home/Desktop> cat Notepad.link
DuffOS shortcut 1
program = notepad
/Home/Desktop> echo DuffOS shortcut 1 > Photos.link
/Home/Desktop> echo target = /Home/Pictures >> Photos.link
```

Opening a shortcut opens what it leads to, on the desktop and in the File
Explorer alike. It has the picture of that thing, on the desktop with a
small arrow in the corner and without the ending in its name. A shortcut
whose program or target is not there is shown with a warning in place of
the arrow. Opened, it says what is missing and offers to delete the
shortcut, which then goes to the Recycle Bin; kept, it is a good shortcut
again the moment the thing is there.

Nobody has to write that text by hand. There are four ways to a shortcut
on the desktop:

| Where | How |
|-------|-----|
| the File Explorer | *Shortcut on the desktop*, in the menu of a file, a folder or a program |
| the desktop | *Paste shortcut*, in the menu of the desktop: a shortcut to each thing that was copied or cut, where the menu was asked for. The things themselves stay where they are |
| the Installer | the box *Put a shortcut on the desktop* at the lower left of its window, when it asks about a program that is new. It is ticked |
| Settings, *Apps* | **Put on the desktop**, for the program that is marked in the list of what was installed |

A shortcut to a program names the program, not its file, and is called as
the program calls itself (*Notepad*, not `notepad.app`): it goes on
working when a newer version is installed. A shortcut to a shortcut leads
where that one leads. Where a name is taken on the desktop, the new
shortcut gets a number: *Notepad 2*.

Should one of the seven icons of a new desktop be gone, **Put the standard
icons back**, at the foot of the page *Desktop* of Settings, writes it
again: those that are missing, and no other. What counts is where a
shortcut leads, not what it is called, so an icon that was given another
name is not written a second time.

**The Recycle Bin.** What is deleted on the desktop or in the File
Explorer is not gone: it goes to the Recycle Bin, without a question. In
the File Explorer the line at the bottom says so ("Moved 3 things to the
Recycle Bin."), and the icon of the bin on the desktop shows whether
something is in it.

![The Recycle Bin with the three things that were deleted on the desktop, and the menu of one of them](../pictures/recycle-bin.png)

| To | Do this |
|----|---------|
| delete what is chosen | Delete, *Delete* in the menu, or drag it onto the icon of the Recycle Bin |
| see what was deleted | open the Recycle Bin: the icon on the desktop, or the place in the File Explorer. The list says what each thing is called, where it was, how large it is and when it was deleted; two things of one name lie in it side by side |
| bring a thing back | *Restore* in its menu: it goes back to the folder it was in, and the folder is made again if it is gone. If something with its name is there by now, the question is whether to keep both; the one that comes back is then called "letter - restored.txt" |
| delete a thing for good | in the bin: Delete, or *Delete for good...*; anywhere else: Shift and Delete. Both ask first, and say how much goes |
| empty the bin | *Empty the Recycle Bin...* in the menu of its icon, or in the menu of the empty part of its list. It asks first, with how many things there are and what they hold |

A thing in the bin is not opened, named or copied: it is brought back
first ("This is in the Recycle Bin. Restore it first."). Nothing is ever
taken out of the bin by the system, and there is no limit to what it holds
beside the room on the volume; a thing in the bin takes the room it took
before.

The bin takes what is deleted on the desktop and in the File Explorer, and
nothing else: `rm` at the prompt deletes for good, as it always did, and
so does a program that removes a file by itself. Three things are deleted
for good from the desktop and the File Explorer too, after the question,
because the bin cannot take them:

* what lies under `/System` and `/Apps`, the system and the programs that were
  installed, the bin itself among them;
* what lies on another disk than that of the system, a stick for example, for
  the bin is a folder of the system's: "Do you want to delete plan.txt? It
  cannot be brought back. Things on STICK do not go to the Recycle Bin.";
* anything at all on a volume that is full to the last piece, where the bin has
  no room for the two small things it writes for each thing it takes; then the
  question is "The volume is full: letter.txt cannot go to the Recycle Bin.
  Delete it for good?".

In the first two places the menu says *Delete...*, with the dots of something
that asks first. What is dragged onto the bin from another disk is asked about
in the same words.

The bin is the folder `/System/Recycle`. Each thing in it has a number, a
folder of that number in which it lies under its own name, and a record of
three lines beside it:

```
/System/Recycle> ls
       <DIR>  7
          69  7.txt
/System/Recycle> cat 7.txt
DuffOS recycle 1
from = /Home/Documents/letter.txt
when = 2026-12-08 14:03:22
/System/Recycle> ls 7
           9  letter.txt
```

Every step of deleting, bringing back and emptying can be the last one
before the power goes, and what it leaves says by itself what it is. The
Desktop tidies the bin when it starts, by three rules, and writes a line
in the log if it found something ("Tidied the Recycle Bin (1 record with
nothing to it removed)"): a record with nothing in its folder is removed
with the folder; an empty folder without a record is removed; a folder
that holds something and has no record that can be read is kept, and what
it holds is listed without a past ("Not known") and comes back to `Home`.
Nothing that was deleted is lost for want of a record.
