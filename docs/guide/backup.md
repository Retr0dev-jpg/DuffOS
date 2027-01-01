# Backup

**Code:** `DuffOS-Apps/backup/`, `crates/backup/`

*Backup*, in the Menu, copies your files to another disk or a stick, and brings them back. **It has never run on a real computer
or with a real stick.**

## Making a backup

1. Choose the disk behind *Disk*.
2. If you do not want all of your home folder, choose behind *Folders* what you want. They can be on any disk.
3. Press **Back up now**.

From then on a backup is made by itself every day; *How often* changes that. Each backup is complete, and takes only the room of
what has changed. The first one with thousands of small files takes long, above all on FAT32.

| What | How it is |
|---|---|
| always in it | your settings, and the list of the programs you installed |
| never in it | passwords and keys, what you have allowed to programs (they ask again), the Recycle Bin, the caches of programs, the system itself |
| how often | every day, every week, every month, or only when you start it. One that is due begins after you sign in, when its disk is plugged in, or when a new day begins. A notice says what came of it |
| what is kept | every backup of the last seven days, the last one of each week for eight weeks, and the last one of each month before that |
| where | in the folder `DuffOS Backup` of the disk, with a folder for each computer and, below it, each [user](users.md) |

* **Choose another disk than the one DuffOS runs from.** You can choose that one after a question, but it helps only when you
  deleted a file by mistake, not when the disk breaks.
* For a disk that only DuffOS reads, [DuffFS](file-system.md) is the better format: on FAT32 a power cut can cost the end of a folder.
* If the disk is full, the window says so; older backups are not deleted to make room.
* If the power goes or the stick is pulled out, the older backups are as they were, and the next one goes on from there.
* If a folder cannot be read completely, the result says that files can be missing, and no older backup is removed then.
* If the computer has a new DuffOS, or the disk has backups of another computer, **Back up now** asks once whether they are yours.

## Getting something back

1. Open a backup in the list with Enter or a double-click, and look through it like a folder.
2. Mark a file or a folder and press *Restore...*. It goes back where it was, or into a folder that you choose. *Restore
   everything...* takes all of it, with your settings if you want them.

If a file with other contents is there already, you are asked: *Replace*, *Skip*, *Keep both* or *Cancel*. *Keep both* is marked if
yours is newer or as old, so Enter alone loses nothing.

A restored file has the time of now as that of its last change. It gets its rights back, and belongs to the user whose folder it is
put into.

**Check...** reads every backup and says which files are damaged. The next backup copies anew what is still on the computer.

## Who can read the backups

**Whoever has the disk can read them, unless the disk is [encrypted](encrypted-disk.md).** Backup does not encrypt anything itself.
If the disk is locked, press F5 or choose it again to type the password; a daily backup does not ask, and says that the disk is locked.

With [users](users.md) you back up your own files, and nobody gets at yours through DuffOS. An administrator can choose *The files of
all users* behind *Whose*, which also takes the settings of the computer. Such a backup is made only when the administrator starts it.

**Without DuffOS** you can still put the files together on any computer: the text files in `snapshots` say which pieces in `objects`
belong to which file. A piece has 16 MiB at most; one whose name ends with `.gz` is packed with gzip.

## At the prompt

```
/System/Apps/backup.app --now
/System/Apps/backup.app --list
/System/Apps/backup.app --check
/System/Apps/backup.app --restore last /Home/Documents/letter.txt [<folder>]
```

Instead of `last` you can give a name from the list. This asks nothing, and leaves a file as it is if it is there already. Choose what
is backed up, and where to, in the window.

## What it does not do

* It does not show all older versions of one file together: you open one backup after the other.
* It keeps no copy of the system. For a whole disk there is *Make an image of this disk...* in [Disks](sticks-and-disks.md#disks).
* It sends nothing to another computer.
* In [safe mode](safe-mode-and-recovery.md) none begins by itself.

`/docs/backup.txt` in DuffOS has the same, with the keys.
