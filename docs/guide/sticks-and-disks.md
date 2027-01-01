# Sticks and disks

**Code:** `DuffOS-Apps/explorer/`, `DuffOS-Apps/disks/`, `DuffOS-Apps/drives/`, `kernel/src/volumes/`, `crates/disks/`, `crates/fs/`

How you open a stick, a memory card or another disk, take it out again, check it and repair it, and how you divide and format
disks with the program Disks. **No real stick was ever in DuffOS and no real disk was ever divided with it**, only those of an
emulator.

## Opening and taking out

A stick that you plug in while the computer runs is opened by itself, and a notice says so. What was there when the computer
started, and every other partition or disk, stays closed until you open it.

*Computer*, at the left of the File Explorer, has a card for each disk: its name, a bar, and the room that is left. The bar is
red when less than a tenth is free.

| To | With the mouse | At the prompt |
|----|----------------|---------------|
| see what there is | *Computer* in the File Explorer | `disks`; `disks -a` also lists what is not for files or cannot be read |
| open one | click its card | `disks -o STICK` |
| take one out | the sign at the right edge of its card, or *Safely remove* in its menu; wait for "STICK can be taken out now." | `eject STICK` |
| check one | *Check...* in its menu | `check STICK` |
| repair one | **Repair...** beside what the check has found | `check --repair STICK` |
| know more about one | *Properties* in its menu, or Alt+Enter | `disks` |
| divide or format one | *Manage disks...* in the menu beside the cards opens [Disks](#disks) | |
| have nothing opened by itself | *Settings*, *System*, *Open disks that are plugged in* | `reg set system/storage/open removable disks = no` |

With the keyboard, the arrow keys go from card to card, Enter opens one, Backspace leads back, and Shift+F10 opens the menu.

* **Files** that you drag to another disk are copied; hold Shift to move them. What you delete on another disk does not go to
  the [Recycle Bin](icons-and-recycle-bin.md): it is gone.
* **For programs and commands** the files of an open disk are in `/Volumes/<name>`. A disk without a name is called "Disk 1" or
  "Disk 1 partition 2"; of two with the same name the second is "STICK 2".
* ***Safely remove* closes every volume of that disk.** If a program still works with something on it, or it is being checked, a
  message says so and it stays open. To use the stick again, pull it out and plug it in.
* **If you pull a stick out without that**, what was written in the last seconds may be missing. When it comes back it is checked
  first. Notepad keeps your text and offers **Save as...**.
* **Nothing on a stick is started by itself.**

## Which disks can be used

DuffOS reads and writes FAT32, which most sticks have, and its own [DuffFS](file-system.md). It leaves everything else alone
(NTFS, exFAT, the file systems of Linux) and names the format. [Disks](#disks) can format such a stick, which erases it.

* **Memory cards** work in a reader, and each slot is a disk of its own.
* **Write-protected**: a stick or card whose switch is on can be read. Move the switch, and it is opened again.
* **Locked**: the volume is an [encrypted DuffOS](encrypted-disk.md). Open it, and the system asks for its password or its
  recovery key. It is locked again when you eject it, pull it out or sign out; locking the screen closes nothing. BitLocker and
  LUKS cannot be read.
* **Two partition tables that contradict each other**: the disk is not opened, because writing to it could destroy something.
* **The partition the computer was started from** is never opened. A live system opens no disk of the computer by itself, but you
  can: that is how you copy the files of a DuffOS that does not start any more to a stick.

## When a disk is damaged

A damaged volume can be read, but not written to until it is repaired.

1. Copy what you need. A copy takes what can be read and names at the end what is missing.
2. Choose *Check...*. Nothing on the disk can be opened meanwhile. It then says what a repair would do: which files would lose
   their end, and what has no folder any more.
3. Choose **Repair...**. What has lost its folder goes to `/Recovered` on that volume, with a report in words, `report.txt`. With
   [users](users.md) only an administrator can repair a disk or read that report. At the prompt, type `admin` first.

* **What cannot be saved is lost**, so no other disk is repaired without your yes. If a full disk has no room for the repair,
  damaged files are deleted to make some; the check names them first.
* **If part of a folder cannot be read**, the File Explorer shows a line above it that says so. DuffOS then refuses to move or
  delete the folder, because what nobody sees would be gone. [Backup](backup.md) deletes no older backup then.
* **The disk DuffOS runs from** is checked when the computer starts: if it has to be, or if you ask for it
  (see [The next start](starting.md#the-next-start)).

## Disks

The program *Disks* in the Menu shows the disks at the left. For the marked one it has a bar, in which every partition has its
share, and a table.

| To | Do this |
|---|---|
| format a partition | **Format...**: FAT32, which every computer reads and where a file has 4 GB at most, or DuffFS, which only DuffOS reads |
| make one in free room | mark the room, **New...**, choose how large |
| delete one | **Delete...** |
| check and repair one | **Check...**. For the one DuffOS runs from it offers to do so at the next start |
| take a stick out | **Safely remove** |
| begin anew with a disk | **Whole disk**, *New partition table...*, with one partition or none |
| write an image to a stick, such as the ISO image of DuffOS | **Whole disk**, *Write an image to this disk...*. It is read back and compared |
| keep a whole disk as a file | **Whole disk**, *Make an image of this disk...* |
| mend a table whose first copy is damaged | **Repair the table...**, which is there only then. Nothing is lost |

**If a disk is dying, make an image of it before you try anything else.** The program first takes what can be read quickly, then
tries the bad places again. What is missing is zeros in the image and is listed in `<name>.missing.txt` beside it.

* **You are told what will be lost**, with the name of the partition, the disk and its size. Before a whole disk is erased you
  have to type a word that the question names ("erase" in English). With [users](users.md) an administrator is asked before the first change.
* **It does not touch** the disk DuffOS runs from, the one the computer was started from, disks that Windows uses together, and
  what another program holds. Partitions of Windows and Linux can be deleted, but not formatted. A disk with the older kind of
  table (MBR) can only get a new table or an image. A grey button says why.
* **If the power goes in the middle**, all other partitions are as they were. A disk that was to get a new table or an image may
  have nothing on it; do it again.
* **It cannot** make a partition larger or smaller, say how healthy a disk is, encrypt one, or make an image of the disk DuffOS
  runs from.

`/docs/disks.txt` in DuffOS has the same, with the keys.
