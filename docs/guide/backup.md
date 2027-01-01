# Backup

A program of the Menu that copies the files of a user to another disk, a second one
in the computer or a stick, and brings them back. One chooses the disk behind
*Disk* and presses **Back up now**; from then on a backup is made by itself every
day. Each is complete, and takes only the room of what has changed since the one
before: contents that are there already are not written again.

| What | How it is |
|---|---|
| what is backed up | all of the home folder, or the folders that are chosen behind *Folders*, on any disk. The settings and the list of the programs that were installed always go with them. The Recycle Bin, the caches of the programs and the system itself never do |
| what is left out on purpose | everything that is a password or a key, by its place in the registry and by the word in its name, and what the user has allowed to programs: they ask again |
| when | every day, every week, every month, or only when one starts it. One that is due begins a few seconds after somebody has signed in, as soon as its disk is plugged in, or when a new day begins, and takes the time that the other programs leave. A notice says what has come of it; if the disk is not there it says so, once |
| what is kept | every backup of the last seven days, the last one of each week for eight weeks, and the last one of each month before that |
| where | in the folder `DuffOS Backup` of the disk, one below it for each computer, by its name, and with [users](users.md) one below that for each of them. Any disk that DuffOS can write to will do. The one the system runs from can be chosen after a question: that helps when a file was deleted by mistake, and not when the disk breaks. There a user has the folder in his home folder |

**To get something back**, a backup in the list is opened with Enter or two clicks
and looked at like a folder. *Restore...* puts the marked file or folder back where
it was, or into a folder that one chooses; *Restore everything...* does it with
all of it, and with the settings if one wants that. A file that is there with other
contents is never replaced without a question: *Replace*, *Skip*, *Keep both* or
*Cancel*, with the size and the time of both. It begins with *Keep both* if the one
that is there is newer or as old, so that Enter alone loses nothing. One with the
same contents stays as it is and gets its rights back.
What is put back has the time of now as that of its last change, because a program
cannot set another one. Where the files have owners and rights (see
[Users](users.md)), a file gets its rights back, also from a stick with FAT32, and
belongs to the user whose folder it is put into, whoever does it.

**Check...** reads every backup from its beginning to its end and says which file of
which backup is damaged. The next one copies anew what is still there on the
computer.

* **Whoever holds the disk can read the backups**, and the window says so: they are
  encrypted only if the disk is (see [An encrypted disk](encrypted-disk.md)). One
  that is locked has to be opened first, with `F5` or by choosing it anew; the
  backup of the day does not ask and says that the disk is locked. The files are in
  the folder `objects`, in pieces of 16 MiB at most, each called by the sum of what
  is in it; one that gets smaller by it is packed with gzip, and its name ends with
  `.gz`. The text files in `snapshots` say which piece belongs to which file. So
  they can be put together on any computer, without DuffOS.
* On a computer with [users](users.md) each backs up his own files, and **nobody gets
  at the backups of somebody else through DuffOS**, on a stick with FAT32 neither;
  on another computer they are open to everybody. An administrator can choose *The
  files of all users* behind *Whose*: all home folders and the settings of the
  computer. Such a backup is made when he starts it, and not by itself, because
  nobody would be there to be asked.
* **If the power goes or the stick is pulled out in the middle**, the older backups
  are as they were, and the next one goes on from there. If the disk is full, the
  window says so; it does not delete older backups to make room. For a disk that
  only DuffOS has to read DuffFS is the better choice: a power cut can cost the end
  of a folder on FAT32.
* A damaged disk is backed up as far as it can be read. The result says that files
  can be missing, and no older backup is thinned out then.
* The first backup of thousands of small files takes long: 4,000 took some five
  minutes in an emulator, where the next one, with nothing changed, took four
  seconds.
* At the prompt it is `/System/Apps/backup.app`, with `--now`, `--list`, `--check`
  and `--restore <backup or last> <path> [<folder>]`. It asks nothing there, and
  leaves a file as it is that is there already.

What it does not do: encrypt by itself; bring back the time of a file; show all
older states of one file together, for the backups are opened one after the other;
keep a copy of the system or of a whole disk, for which there is *Make an image of
this disk...* in [Disks](sticks-and-disks.md#disks). In [safe mode](safe-mode-and-recovery.md) none begins by itself.
**It has never run on a real computer or a real stick.** `/docs/backup.txt` says the
same for the user.
