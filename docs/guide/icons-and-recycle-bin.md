# Desktop icons, shortcuts and the Recycle Bin

**Code:** `DuffOS-Apps/desktop/`, `DuffOS-Apps/files/`, `crates/desk/`

The icons on the desktop are the files and folders in `/Home/Desktop`. Whatever you or a program puts there appears at once.
What you delete on the desktop or in the File Explorer goes to the Recycle Bin, from where you can bring it back.

## The icons

A new desktop has seven shortcuts: Computer (the disks), Home, Documents, Notepad, Command Prompt, Settings and Recycle
Bin. A system started from the ISO image also has *Install DuffOS*.

| To | Do this |
|----|---------|
| choose one | click it; or use the arrow keys or the first letter of its name |
| choose several | Ctrl+click adds or removes one, Shift+click takes all up to it, and dragging over the background draws a frame. With the keys: Shift+arrows, or Ctrl+arrows and the space bar; Ctrl+A takes all |
| open | double-click, or Enter; up to eight things at once |
| move | drag it to another cell, or Alt+arrow. Dropped onto a folder it moves into that folder |
| rename | F2: type the name; Enter takes it, Escape keeps the old one |
| copy, cut, paste | Ctrl+C, Ctrl+X, Ctrl+V; also between the desktop and the File Explorer |
| delete | Delete, or drag it onto the Recycle Bin. Shift+Delete deletes for good, after a question |
| make a folder or a text file | *New* in the menu of the desktop; Ctrl+Shift+N makes a folder |
| put the icons in order | *Sort by*, *Name* or *Kind*, in the menu of the desktop |
| see size and dates | Alt+Enter, or *Properties* |
| open the menu with the keys | Shift+F10 |
| give the keyboard to the desktop | click the background, or Ctrl+Alt+D |
| read the folder again | F5 |
| hide or show the icons | *View*, *Show the icons*, in the menu of the desktop, or the switch in Settings |

An icon stays where you put it, also after a restart; the registry keeps its place under `apps/desktop/places`. On a smaller
screen an icon may stand elsewhere, and it goes back when the screen is large again. If there are more icons than room, the
menu of the desktop says how many are missing, and *Open the folder Desktop* shows them all.

![Two folders and two text files made on the desktop, three of them chosen with a frame](../pictures/desktop-icons.png)

To get back standard icons that are gone, press **Put the standard icons back** on the page *Desktop* of
[Settings](settings.md). It adds only the missing ones, and one that you renamed is not missing.

## Shortcuts

A shortcut opens something that lies elsewhere. On the desktop it has a small arrow in its corner. You can make one in four
places:

| Where | How |
|-------|-----|
| File Explorer | *Shortcut on the desktop* in the menu of a file, folder or program |
| the desktop | copy things, then *Paste shortcut* in the menu of the desktop |
| Installer | leave *Put a shortcut on the desktop* ticked when you install a program |
| Settings, *Apps* | mark a program, then **Put on the desktop** |

If the program or file is gone, the shortcut shows a warning in place of the arrow. Open it, and it says what is missing and
offers to delete the shortcut. You can also keep it: it works again when the thing is back.

A shortcut is a text file whose name ends with `.link`. The second line has either a program, by its name in the registry, or
a path:

```
/Home/Desktop> cat Notepad.link
DuffOS shortcut 1
program = notepad
/Home/Desktop> echo DuffOS shortcut 1 > Photos.link
/Home/Desktop> echo target = /Home/Pictures >> Photos.link
```

Because a program is named and not its file, the shortcut goes on working after an update.

## The Recycle Bin

![The Recycle Bin with three deleted things, and the menu of one of them](../pictures/recycle-bin.png)

| To | Do this |
|----|---------|
| see what you deleted | open the Recycle Bin on the desktop or in the File Explorer: it lists where each thing was, its size and when it was deleted |
| bring a thing back | *Restore* in its menu. It goes back to its folder, which is made again if it is gone. If the name is taken, you are asked whether to keep both |
| delete a thing for good | Delete, in the bin; it asks first |
| empty the bin | *Empty the Recycle Bin...* in the menu of its icon, or of the empty part of its list; it asks first |

You cannot open, rename or copy a thing in the bin: restore it first. The system never empties the bin by itself. What is in
it takes as much room on the disk as before.

**These do not go to the bin and are deleted for good:**

* what `rm` at the prompt or a program itself deletes, without a question;
* what lies under `/System` and `/Apps`, after a question;
* what lies on another disk, such as a stick, after a question;
* anything on a disk so full that the bin cannot write its record, after a question.

*Delete...* with dots in a menu tells you beforehand that it asks and then deletes for good.

### How the bin is stored

The bin is the folder `/System/Recycle`. Each thing lies in a numbered folder, with a record beside it:

```
/System/Recycle> ls
       <DIR>  7
          69  7.txt
/System/Recycle> cat 7.txt
DuffOS recycle 1
from = /Home/Documents/letter.txt
when = 2026-12-08 14:03:22
```

A power cut in the middle of deleting or restoring loses nothing. When the desktop starts, it removes records and folders
with nothing in them, and logs `Tidied the Recycle Bin (...)`. A thing whose record cannot be read is kept and listed as "Not
known"; *Restore* puts it into `/Home`.
