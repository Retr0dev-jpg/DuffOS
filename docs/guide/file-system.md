# DuffFS, the file system of DuffOS

**Code:** `crates/fs/src/duff/`, `crates/fs/src/fat32/`, `kernel/src/fs/`, `docs/DUFFFS.md`

DuffFS is how DuffOS keeps files on a disk. Every new installation and every disk image has it. This page says what it gives you,
what happens after a power cut, and when FAT32 is the better choice.

## DuffFS or FAT32

| | DuffFS | FAT32 |
|---|---|---|
| Who reads it | only DuffOS, from 0.7.0 on | every computer |
| After a power cut | the next start completes what was noted down, and is done | the next start searches the whole volume for damage |
| Owners and rights of files ([Users](users.md)) | yes | no |
| Encryption ([An encrypted disk](encrypted-disk.md)) | possible | no |
| Largest file | as large as the room | 4 GB |

* **Take FAT32 for a stick** that goes to other computers.
* **Take DuffFS for a disk** that only DuffOS uses, such as one for [backups](backup.md).
* *Install DuffOS* has a box for FAT32, and an image gets it with `--file-system fat32`. Nothing is converted: to change, you
  install or format again.
* The partition that the firmware starts from is always FAT32, because the firmware reads nothing else.

## After a power cut, and with damage

DuffFS writes each change into a journal first and to its place later. Everything that says where something is carries a checksum,
so damage is noticed. The start writes what it found into [the log](log.md), and a notification tells you.

| What was found | What DuffOS does |
|---|---|
| the power went | completes the changes in the journal |
| one of the two superblocks is damaged | writes it again from the other one |
| other damage that the start comes across | repairs the volume at once |
| damage that shows while the system runs | changes nothing on the volume any more and asks you to restart; that start repairs it |
| you asked for a check (see [The next start](starting.md#the-next-start)) | looks at everything and repairs what is wrong |
| the volume was made by a newer DuffOS | only reads it, or not even that, and changes nothing |

Files that have lost their folder are put into `/Recovered`. A file whose entry is gone is lost. Where users have files on the
volume, the log does not name them.

**FAT32 is repaired at the start too.** A file that leads nowhere ends before that, one of two that share a piece gets a copy, and
folders that nothing leads to are in `/Recovered`, or `/Recovered 2` if there is one already. `report.txt` in that folder says what
became of what. If the power goes during the repair, the next start begins it again.

Other disks are repaired only if you ask for it: see [When a disk is damaged](sticks-and-disks.md#when-a-disk-is-damaged).

## Limits

* **Other systems cannot read DuffFS.** On Linux, `cargo xtask volume` can (see [Building](../building/building.md)). Otherwise
  carry files on a second stick with FAT32.
* **No way back to a DuffOS before 0.7.0**, because none of those reads it.
* **The number of files is limited**, and is settled when the volume is made: one for each 16 KiB of the first GiB, and one for each
  256 KiB behind that. *Properties* of the disk in the File Explorer shows how many there are and how many there can be.
* **The contents of files have no checksum**: a damaged block in the middle of a picture is not noticed.
* A repair at the start does not say how far it is. Nobody has seen one on a large disk.

The format is described in [DuffFS](../DUFFFS.md), so that you can write another reader from that document alone.
