# Decisions: Disks, file systems, swap and backup

* **AHCI as the storage driver.** It is what VMware offers as "SATA", what
  QEMU's `q35` machine has built in, and what nearly every PC of the last
  fifteen years has. One command at a time: there is little to gain from
  command queuing with a few programs, and a lot less to get wrong. Up to
  0.6 it was driven by looking, not by interrupts; since phase 7 the task
  that waits sleeps, and phase 7 also brought the driver for NVMe, which
  newer computers have in the place of SATA.
* **Own FAT32 driver.** The file system is at the heart of all programs, so
  it is written here rather than taken from a crate, with long file names
  and an explicit ordering of writes. The existing `fatfs` crate is used on
  the host only, as an independent implementation to build the image and to
  test the driver against.
* **Cluster size of the image.** 512 bytes where it has FAT32, because such a
  volume needs at least 65525 clusters and the image should stay small. (Since
  phase 7 that is the partition the firmware starts from and the image of a live
  system; the volume of the system has DuffFS.)
* **One command at a time for NVMe too**, though its controllers take
  thousands. One command is easy to be right about, and to take back when a
  controller falls silent. It is a place where speed can be gained later,
  and the speed was not measured yet.
* **A disk is what it says it is, and the file system does not know.** All of
  the system counts in units of 512 bytes, and one piece of code in front of
  the disk makes whole sectors of them. A disk that was filled through an
  adapter with sectors of another size is still read: the partition table is
  looked for in both.
* **A disk is written to by the piece.** A program claims what it will write
  to, and nothing it does afterwards reaches further, not even by a wrong
  number. What a mounted volume has cannot be claimed.
* **DuffFS is held against its description.** The format was written down
  first, to the last byte, and the numbers in the text come from another
  program than the driver. A repair believes the nodes, of which each has a
  checksum, and makes folders and maps anew from them. It came as a library with
  tests; the fourth wave has the kernel run from it.

The first part of the fourth wave brought the Calculator, Archive and Pictures,
the interpreter for the tables of the firmware and the interrupts that only they
can name, programs that are at another place each time, DuffFS under a running
system, a boot manager, and the Command Prompt and the Task Manager in Italian.
What was decided in it:
* **DuffFS is there, and FAT32 stays the usual one**, until something can
  install it: the firmware cannot read it, so two settings have no effect on
  it, and nobody could put a file on a stick from another computer. A system
  has shown on it that nothing gets lost in 303 of the scenarios of that time,
  and with the power cut at every single write of several of them. (Since the
  sixth wave it is the usual one; see below.)
* **A start repairs what it stumbles over itself.** DuffFS finds damage where
  somebody looks. If it is in the way to the desktop there would be no desktop
  to say so on. So the start looks into the folders it needs, and repairs at
  once; everything else waits for the next start, and the user is told.
* **The format has a second reader, by somebody who saw only the document.** The
  first one and its tests have one author, who can be wrong the same way twice.
  Twenty-five places in the document were not clear enough, and four in the
  driver were not right.
* **A slow stick makes nobody wait.** Each volume has a lock of its own, and
  that of the system stands in no table with the others. So a disk that takes
  ten seconds to say that it is broken holds up whoever wanted something of it,
  and not the Menu.
* **What is plugged in is opened, what was there is not.** Somebody who plugs a
  stick in wants what is on it. The other partitions of the computer belong to
  other systems more often than not, and a start that looks at all of them
  reads every disk for somebody who may never ask.
* **The disks are not a folder.** `/Volumes` is where the kernel has the
  volumes, and it is a path for whoever types one. Whoever looks at a window
  sees disks, which have a size, can be closed, can be damaged and can go; a
  folder has none of that. So *Computer* is a list of its own in the File
  Explorer and in the panels for files, and nobody comes across `/Volumes`
  there.
* **To another disk a drag copies.** Within a disk nothing changes about a file
  but its place. A stick is taken away, and what was moved to it is gone with
  it; so moving there is what one has to ask for, with Shift.
* **No window waits for the list of the disks, or for one to be opened or
  closed.** A disk that does not answer can take many seconds to be given up. A
  thread asks, the window waits for as long as nobody notices, and says after
  that what it is doing.
* **Closing a disk closes all of it.** What is taken out is the stick and not
  one of its volumes, so *Safely remove* closes every one of them, and tells
  the user only when the last is closed.
* **The Recycle Bin takes nothing from another disk.** It would have to copy
  all of what somebody wants to be rid of, and the room on the disk of the
  system is not there for what was deleted on a stick. So deleting there is for
  good, and asks first.
* **Damage on somebody's stick is told and not repaired.** The volume of the
  system is repaired at the start, because there is no system otherwise. A
  stick may be the only copy of something, and a repair gives up what it cannot
  save.
* **DuffFS is what one gets, and FAT32 what one asks for.** A power cut is what
  happens to everybody, and reading the disk of DuffOS from another system is what
  some want. The question is a box on the page with the plan, which says what each
  costs. What the firmware reads stays FAT32, for it reads nothing else.
* **Nothing is converted.** An update and a repair leave a volume of the kind it
  is. To change it would be to write every file anew without a copy, on a disk
  about which somebody has just found out that he needs it.
* **A repair decides everything before it writes anything.** It goes through the
  volume twice, by the same code: once to say what would become of what, whether
  there is room for it, and to ask if it is somebody's stick, and once to do it.
  Until it is through, the volume says that it is under repair, and whoever finds
  that begins at the beginning.
* **Two files that share a piece are told apart by their sizes**, not by which one
  comes first, which is as often the damaged one. And a folder that has lost its
  place stays together: as single pieces its files would have no names.
* **Swap is encrypted, and there is no switch for that.** What a program had in
  memory would otherwise be readable on the disk years later, and nobody would
  have been told. The key is made at the start and never written, so there is
  nothing to wipe when the computer goes off.
* **Swap is a partition and not a file**, so that no file system stands between the
  memory and the disk. It is on a disk that stays in the computer, for what is
  pulled out takes the programs along.
* **What divides a disk shares its rules with what installs on one.** Disks refuses
  what *Install DuffOS* refuses, with the same words, and writes through the same
  guard, which lets nothing pass that is outside of what was agreed to.
* **Whoever erases a whole disk types a word.** A button is pressed out of habit.
* **No image is made of the disk DuffOS runs from.** It would have the first half
  from before a write and the second from after it.

The seventh wave brought the camera, the guide of the first start with places for
the clock, Backup, and a desktop that paints less:
* **Each backup is complete, and nothing is stored twice.** There is no first one that
  all others hang on. A piece is called by the sum of what is in it, so what has not
  changed is there already, a damaged piece is noticed, and `gzip` and `sha256sum` of
  another system are enough to put a file together. The tests do it that way.
* **A backup is not encrypted, and says so.** A stick with files that only a password
  opens is what many would like, and what loses everything with the password. The
  window says it for every disk that is not encrypted itself.
* **Whose a backup is, its folder says and not the rights of the disk.** On a stick
  owners do not count. So nobody gets at the backups of somebody else by the names of
  the folders, whatever format the disk has, and those folders cannot be renamed.
* **Nothing is restored over something else without a question**, and nothing is thrown
  away to make room for the next backup.
