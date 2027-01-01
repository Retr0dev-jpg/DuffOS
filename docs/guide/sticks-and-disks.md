# Sticks and disks

**Sticks and other disks.** A stick that is plugged in while the computer runs
is opened by itself, and a notice says so: "STICK was opened. Click here to see
what is on it." What was there when the computer started, another partition of
the disk or a second one, stays closed until somebody opens it.

*Computer* in the File Explorer has a card for each: first the disk DuffOS runs
from, then the others that stay in the computer, and under *Removable disks*
those that are plugged in. A disk with several partitions has a card for each
that can hold files; what only a system wants to know of, such as the partition
a computer starts from, is not shown. A card has the name of the disk, a bar
and the room that is left on it, and the bar is red when less than a tenth is
free. Where files cannot be opened and saved as usual, words stand there
instead: *Not opened*, *Locked*, *Format NTFS, cannot be read*, *Unknown format,
cannot be read* or *Not formatted*; *Can only be read* or *Damaged: can only be
read* on one that is open; and *Being checked: 41%*, with a bar for the check.

| To | With the mouse | At the prompt |
|----|----------------|---------------|
| see what there is | *Computer*, at the left of the File Explorer | `disks`: the volumes with their names, formats, sizes and folders; with `-a` also what is for a system only, what is empty and what DuffOS does not know |
| open one | one click on its card | `disks -o STICK` |
| take a stick out | the picture at the right edge of its card, or *Safely remove* in its menu; then wait for "STICK can be taken out now." | `eject STICK` |
| see whether one is damaged | *Check...* in its menu. It says how far it is, and can be hidden meanwhile; nothing on the disk can be opened until it is done, and then what was found is said | `check STICK` |
| repair one that is | **Repair...**, which stands beside what the check has found | `check --repair STICK` |
| divide one, or format it | *Manage disks...* in the menu beside the cards opens [Disks](#disks) | |
| know more about one | *Properties*, or Alt+Enter: the name, the format, where it is, how it stands, what it contains (unless there are files of other users on it), its size and the room on it | `disks` |
| have nothing opened by itself | *Settings*, *System*, the switch *Open disks that are plugged in* | `reg set system/storage/open removable disks = no` |

With the keyboard the arrow keys go from card to card, Enter opens one,
Backspace leads back to them, and Shift+F10 opens the menu. From one disk to
another files are carried like everywhere else, and then they are **copied**;
with Shift held they are moved (see **Dragging** and **Copy and paste** below).
The panels in which a program opens or saves a file have *Computer* above the
top of a disk as well.

* **Nothing on a stick is ever started by itself**, and no program on it comes
  into the Menu.
* DuffOS reads and writes FAT32, as most sticks have it, and its own DuffFS. A
  stick with something else (NTFS, exFAT, the file systems of Linux) is left
  alone, and a notice names the format. [Disks](#disks) can format it, which
  erases what is on it.
* A volume has the name it was given, or that of its disk: "Disk 1", or "Disk 1
  partition 2". Where two are called the same, the second is "STICK 2".
* Whatever is open has its files in the folder `/Volumes/<name>`, for every
  program and for every command. That folder is for whoever types: the File
  Explorer shows the disks instead, and the way to a file on a stick is
  *Computer*, *STICK* and the folders below it.
* ***Safely remove* closes every volume of that disk.** The stick is gone from
  the list then, whether it is still plugged in or not; to have it back, pull
  it out and plug it in again. If a program is still at work with something on
  it, or if it is being checked, a message says so, and it stays open.
* **Cards.** A card is opened when it is put into a reader, and is gone when it is taken
  out; a reader with several slots shows each card as a disk of its own. A card that is
  changed for another one, also in the middle of a copy, is a new disk: nothing that
  was meant for the first one gets to it.
* **A stick or a card whose switch against writing is on** can be read, and the
  File Explorer, *Properties* and Disks say that it is write-protected. What would have
  to be put in order on it is so in memory alone. After the switch was moved it is
  opened anew. DuffOS itself starts from such a stick too, and says that nothing can be
  saved.
* **A disk with two partition tables that contradict each other** is not opened, and a
  notice says why: whichever of the two one believes, the other may be in the way of
  what is written. Such a disk was divided anew by a system that left the old table.
* **A stick can be pulled out at any moment.** Whoever is copying to it is told
  that the device is no longer connected, and a notice says so if something may
  be missing. What was written in the last seconds may not be on it. When it
  comes back it is checked first. *Safely remove* avoids all of that.
* A window that shows a stick goes back to the disks when the stick goes, and
  the line at its bottom says "The disk STICK was taken out." Notepad keeps the
  text, and saving says that the disk is not there and offers **Save as...**;
  Pictures keeps the picture, and Archive its list. Player plays to its end what it has read already, names one
  song and stops, and plays the same list again when the same stick is back. A shortcut to a file on the stick says
  that the disk is not open, and works again when it is.
* **If a part of a folder cannot be read you are told.** The File Explorer shows what is left, with a line above it:
  *Something in this folder cannot be read and is missing here.* A copy takes what can be read and names at the end
  what is missing. To move such a folder to another disk, or to delete it, is refused: what cannot be seen would
  be gone. Copy it, then have the disk repaired. At the prompt `ls`, `find`, `grep -r` and `cp -r` say it on a line of its own and end with an error
  code; and [Backup](backup.md) says that files can be missing, and deletes no older backup then.
* A volume that is damaged can be read and not written to, until it is repaired.
  A check says beforehand what a repair would do: which files would lose their
  end, and what has no folder any more. That goes to `/Recovered` on that volume, with a report in words,
  `report.txt`: what was damaged, what is gone, and what has another name or place now. With users only an administrator can
  read it, for it has the names of everybody's files. **A full disk can be repaired too**: DuffFS keeps 32 KB aside
  for that. Where that is not enough damaged files are deleted to make room, but only if somebody has agreed to it, by *Repair...*
  after a check that has named them, or by asking for a check of the disk of the system. What cannot be saved is lost:
  so nothing is repaired without being asked for, and with [users](users.md) an
  administrator is asked as well (at the prompt after `admin`). To open a disk,
  to check it, to copy from it and to it and to take it out takes none; that
  nothing is opened by itself is a setting of the whole computer, and does. The
  disk of the system is not checked while it is in use, but when the computer
  starts, if it has to be or if somebody has asked for it (see [The next
  start](starting.md#the-next-start)).
* What is deleted on another disk does not go to the Recycle Bin (see above).
* The partition that a computer was started from is never opened, and a live
  system leaves the disks of the computer alone until somebody opens one. So
  the files of a DuffOS that does not start any more can be copied to a stick
  from the ISO image.
* *Locked* is for a volume that DuffOS has encrypted: a stick or another disk that
  *Install DuffOS* has put an [encrypted DuffOS](encrypted-disk.md) on. **Open** has
  the system ask for its password or its recovery key; no program hears what is
  typed. Then it is like any other volume, until it is ejected, pulled out, or
  **until somebody signs out**: the next user has to know the password himself.
  Locking the screen closes nothing. What Windows or Linux has encrypted has a format
  that cannot be read (BitLocker, LUKS).
* **No stick from a shop has been in DuffOS yet**, only those of an emulator.


## Disks

A program of the Menu that shows the disks of the computer and what is on them,
and changes it: the disks at the left, and for the marked one a bar in which every
partition has its share, and a table with its number, its name, its format, its
size, how much of it is free, and how it is doing. It is also behind *Manage
disks...* in the menu of *Computer* in the File Explorer and on the page *System*
of Settings.

| To | Do this |
|---|---|
| format a partition | **Format...**: FAT32, which every computer reads and where a file has 4 GB at most, or DuffFS, which DuffOS alone reads |
| make one in free room | mark the room, **New...**, and choose how large |
| take one away | **Delete...** |
| look whether one is damaged, and repair it | **Check...**; for the one DuffOS runs from it offers to do it at the next start |
| take a stick out | **Safely remove** |
| begin anew with a disk | **Whole disk**, *New partition table...*, with one partition or none |
| write the image of a disk to a stick, the ISO image of DuffOS for example | **Whole disk**, *Write an image to this disk...*. It is read back and compared |
| keep a disk as a file | **Whole disk**, *Make an image of this disk...*, every byte of it. From a disk that is dying it takes first what can be read quickly, then the bad places once more in small pieces; what is missing is zeros in the image and stands in a list beside it, `<name>.missing.txt` |
| put a table in order whose first copy is damaged | **Repair the table...**, which stands there only then. Nothing is lost |

* **Everything that is lost is said before**, with the name of the partition, the
  disk and its size, and the answer that changes nothing is marked. Before a whole
  disk is erased the word "erase" has to be typed.
* **Some things are not touched at all**: the disk DuffOS runs from and the one the
  computer was started from, disks that Windows uses together, and what another
  program holds, which is named. Partitions of Windows and Linux are shown and can
  be deleted, but not formatted. A disk with an older table (MBR) gets a new table
  or an image, and nothing else. A grey button says why.
* **If the power goes in the middle**, all other partitions are as they were. A disk
  that was to get a new table or an image can have nothing on it then; it is done
  once more.
* On a computer with [users](users.md) everybody can look, and an administrator is
  asked before the first change.

What it does not do: make a partition larger or smaller, say how healthy a disk is,
or make an image of the disk DuffOS runs from, which changes while it is read. **No
real disk was ever divided with it.** `/docs/disks.txt` says the same for the user.
