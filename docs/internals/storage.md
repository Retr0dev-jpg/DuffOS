# Disks and volumes

**Code:** `kernel/src/drivers/disk.rs`, `kernel/src/drivers/ahci.rs`, `kernel/src/drivers/nvme.rs`, `kernel/src/drivers/ramdisk.rs`, `kernel/src/drivers/usb/storage.rs`, `kernel/src/drivers/usb/storage/`, `kernel/src/fs.rs`, `kernel/src/fs/`, `kernel/src/volumes.rs`, `kernel/src/volumes/`, `kernel/src/disklock.rs`, `kernel/src/disklock/`, `kernel/src/start/storage.rs`, `kernel/src/start/root.rs`, `crates/fs/`, `crates/crypt/`, `crates/secrets/`

How a file gets to a disk, and what holds when the power goes or a disk fails. What the user sees is in
[Sticks and disks](../guide/sticks-and-disks.md) and [An encrypted disk](../guide/encrypted-disk.md), the format of DuffFS
in [DuffFS](../DUFFFS.md).

## From a file to the disk

| Layer | Where |
|---|---|
| The service for files: finds the volume of a path | `kernel/src/fs.rs` |
| The file system, FAT32 or DuffFS | `crates/fs/` |
| If the volume is encrypted: encrypts and decrypts | `crates/crypt/` |
| Whole sectors: 512, 1024, 2048 or 4096 bytes | `crates/fs/src/block.rs` |
| The list of disks, with a lock for each | `kernel/src/drivers/disk.rs` |
| The driver | below |

Everything above the driver counts in units of 512 bytes. A disk with other sectors, such as 520, is named in the log and
not used.

## The drivers

| | SATA (AHCI) | NVMe | USB |
|---|---|---|---|
| At a time | one command for each port | one command | one command |
| Buffer | 64 KiB | 128 KiB | 1 MiB with USB 3, else 64 KiB |
| No answer in 10 seconds | the link is reset | the controller is set up again; the second time in a row the disk is given up | the device is reset |

* To empty the cache a disk has 30 seconds.
* The task that waits sleeps until the interrupt and looks for itself after 10 ms, so a lost interrupt costs no request.
* USB disks are those with the bulk-only transport and SCSI commands.
* The disk of a live system is a RAM disk. The log says at the shutdown that nothing on it is kept.
* **When a disk is pulled out**, every request fails from then on, also the one under way. Its number is given to another
  disk once nobody uses the old one any more. So who keeps a number for long compares the serial number too.

Disks are numbered in this order: RAM disk, SATA, NVMe, USB. The system runs from a partition named `DuffOS`. If several
disks have one, the kernel takes that on the disk it was started from, and the log names the others
([why](../decisions/start-and-updates.md)).

## The other volumes

Volumes beside that of the system are at `/Volumes/<name>`.

* A disk that is there at the start is only looked at when a program asks. One that is plugged in is opened at once.
* Partition tables are GPT or MBR (its four partitions, no logical ones), or none at all.
* The table of volumes is let go of before a disk is asked for anything. So who uses a slow stick waits alone.
* **Believe nothing that a volume says.** It may come from a stranger: chains in a circle, tables with thousands of
  entries, sizes that cannot be. Nothing in it may take time or memory without an end.
* While a volume is checked, nobody else can use it, and who tries is told so at once.

## What a power cut costs

A change is with the disk when the call returns, and may still be in the disk's own cache. When that is emptied:

| When | What |
|---|---|
| 2 seconds after the last change, at most 10 after the first | the volume is written out |
| 30 seconds after the last change | it is marked as clean. Volumes that can be taken out are marked after 2 seconds |
| At once | a change of the registry; an installation at the places where the order counts; `sync` at the prompt; `fs::sync` in a program, as Notepad does before it says *Saved* |

So a computer in use loses the last seconds at most, and one that nobody uses loses nothing. The times are in
`crates/fs/src/upkeep.rs`.

* **FAT32** orders its changes so that a cut leaves a consistent volume that has lost clusters at worst. What gets another
  name is flushed in between, so a file never has neither name. After a cut the volume is checked at the next start.
* **DuffFS** has a journal. Opening it completes what was under way.

**This holds as far as a disk tells the truth about its cache. It was tested with virtual machines and made-up disks, not
with a real one.**

## Repairs

The partition table, and the boot sector and the allocation table of FAT32, have a second copy on the disk. If the first is
damaged and the rest of the volume agrees with the second, the first is written again. The log has a `[ WARN ]` line and the
user is told.

* After a failed read nothing is written: a dying disk should be copied, not written to.
* What has no good copy is not guessed. Such a volume is not mounted, or can only be read.
* A repair of the system's volume leaves a report in `/Recovered`.

The desktop says once that a volume is nearly full: less than a twentieth and less than 2 GiB free.

## Encrypted volumes

Between the file system and its partition stands a layer that encrypts pieces of 4096 bytes. FAT32 and DuffFS know nothing
of it.

* The **key area** is in the first 4096 bytes of the partition and again in the last. It holds the key of the volume, wrapped
  once for each password and for the recovery key, in up to eight places.
* A sum in each place covers the whole description, so nobody can change where the data begin and still open it.
* The two copies are written one after the other, so a power cut leaves one that is good.
* **No program sees the password of a disk.** The kernel asks itself: at the start in
  `kernel/src/disklock/at_start.rs`, later in the panel that also asks for users' passwords.
* The key is in memory as long as the volume is open, and is wiped then. Only *Install DuffOS* gets a key, that of the
  new volume it writes.

Encryption hides what is on a disk. It does not prove that nobody changed it.
