# Storage

* **Sectors of a disk**: 512, 1024, 2048 or 4096 bytes. The file system
  counts in units of 512 bytes on every disk; `crates/fs/src/block.rs` stands
  between the two, reads and writes whole sectors, and reads one first of
  which only a part is to change. A disk with others, such as 520, is named in
  the log and not used.
* **AHCI**: SATA disks, 48-bit LBA, DMA, one command at a time for each
  port, through a 64 KiB bounce buffer. The task that waits for a disk
  sleeps until the controller interrupts, and looks for itself after a
  hundredth of a second, so a lost interrupt costs that much and never the
  request. The write cache is flushed whenever somebody has to know that a
  change is on the medium, and at shutdown, before the standby; recovery of
  the port after a failed command, with a reset of the link to the disk
  after a command that got no answer within 10 seconds.
* **NVMe**: disks that are a controller themselves. One pair of queues for
  setting it up and one for reads and writes, one command at a time, through
  a buffer of 128 KiB; it waits like the AHCI driver. Each namespace of a
  controller is a disk. A controller that does not answer within 10 seconds,
  or says that it has broken down, is reset and set up again; if the next
  request ends in the same way, the disk is not used any more. At the
  shutdown the disk is told to put everything away before the power goes.
* **RAM disk**: the disk image of a live system, in the memory the firmware
  read it into (see [The ISO image](../building/iso-image.md)). It is a disk like any
  other to everything above it; stopping it at shutdown does nothing, and
  the log says that its contents are not kept.

* **USB disks**: the mass-storage class with the bulk-only transport and SCSI
  commands: INQUIRY, TEST UNIT READY, READ CAPACITY, READ and WRITE (the
  10-byte forms, the 16-byte forms beyond 2 TiB), SYNCHRONIZE CACHE when the
  write cache has to be emptied, START STOP UNIT at shutdown, REQUEST SENSE
  after a command that failed. One command at a time, through a bounce buffer
  of 1 MiB for a disk at the speed of USB 3 and of 64 KiB for others, since
  some older sticks take no longer ones. A command without an answer within 10
  seconds is given up, and the device is reset with the reset of the transport.
  A disk that is plugged in while the system runs is asked what it is by a task
  of its own, so that the USB task does not wait for it. One whose device is
  pulled out fails every request from then on, with that reason, and a request
  that is under way at that moment ends at once; the memory it had is used
  again when the controller has let go of the device.
* **The list of disks**: the RAM disk of a live system first, then the SATA
  disks in the order of their ports, then the NVMe disks, then the USB disks
  in the order of their ports. The root file system is on a partition named
  `DuffOS`; if several disks have one, the kernel takes the one on the disk
  it was started from (see "Which disk is the root" in [Design
  decisions](../decisions/README.md)), and the log says which was taken and names
  the others as not used. Each disk has a lock of its own, so that one that
  does not answer keeps nobody from the others. The list lets go of a disk that
  is gone, and its number is given to the next one when nobody has the old one
  in his hands any more.

* **File system**: a driver of `crates/fs` on the partition named `DuffOS`.
  What is on it decides which: FAT32, or DuffFS where the image was made with
  it (see [DuffFS](../guide/file-system.md)). With FAT32 every change is ordered so that an
  interruption at any point leaves a consistent volume that at worst has lost
  clusters; a volume that was not unmounted cleanly, or whose disk failed a
  request, is checked at the next boot and the clusters are given back. A file
  can be put in the place of another one in one step, so that there is no
  moment without either. A disk may bring what waits in its cache to the medium
  in any order, so whatever gets another name or another folder on FAT32 is
  flushed between the new entry and the end of the old one: at no power cut are
  both gone.
* **The other volumes** (`kernel/src/volumes.rs`). What is on the other disks
  is looked at when somebody asks for the first time, and on a disk that is
  plugged in at once: the partitions of a GPT or of an MBR (the four in its
  table), or the whole disk where there is no table (`crates/fs/src/parts.rs`).
  Each volume that is open has a lock of its own, and the table of them is let
  go of before a disk is asked for anything: whoever uses a slow stick waits
  alone. The volume of the system is in no table and has nothing to do with all
  of it. The task `disks` writes the others out two seconds after a change, and
  marks one that can be taken out as clean at the same moment, because nobody
  knows when that will be. A volume may come from a stranger, so nothing in it
  is believed that would take time or memory without an end: chains and folders
  that run in a circle, tables with thousands of entries, sizes that nothing on
  the disk bears out. While one is checked nobody else can use it, and whoever
  tries is told so and does not wait; how far the check is stands in the record
  of the volume, for FAT32 and DuffFS alike, so every window can show it.
* **Encrypted volumes** (`kernel/src/disklock.rs`, `crates/crypt`,
  `crates/secrets`). Between a file system and the partition it is on stands a
  disk that encrypts what is written and decrypts what is read, in pieces of
  4096 bytes; neither DuffFS nor FAT32 knows of it. In the first 4096 bytes of
  the partition and once more in its last ones lies the key area: a number for
  the volume, the cipher, where the data begin and end, and eight places for the
  key, each wrapped with another password or with the recovery key. The sum that
  goes with each wrapped key covers all of that, so nobody can change where the
  data begin or what kind of password it is and still have it open. The two
  copies are written one after the other, so a power cut in the middle leaves
  one that counts, the older or the newer; a copy of a later format is not
  touched. **No program sees a password of a disk**: the kernel asks for it
  itself, at the start alone on the screen (`kernel/src/disklock/at_start.rs`),
  later in the panel of the guard, and what was typed is wiped after the look at
  it. *Install DuffOS* alone gets the key of a volume, that of the new one, for
  it writes all of it. The key is in the memory as long as a volume is open, in
  the form that the cipher needs, and is wiped when it is closed. A kernel that
  panics has what it takes to encrypt its report set aside.
* **What is there twice is put in order.** The partition table, the boot
  sector of a FAT32 volume and its file allocation table each have a second
  copy on the disk. Where the first one is damaged, the second is used, and
  written over the first, so that the firmware finds it as well. A copy can
  be old, or belong to a volume that was there before, so it is believed
  only if the rest of the volume agrees with it: for the allocation table
  all folders and files were walked through with it. Nothing is written
  where a read had failed, since a disk that is dying needs its contents
  copied and not one write more. The log has a `[ WARN ]` line for each, and
  a notification says that the disk was damaged and has been repaired. What
  has no good second copy is not guessed at: such a volume is not mounted,
  or, where the damage shows in the check only, stays marked as not clean
  and is not touched.
* **What a power cut costs.** A change is with the disk when the call for it
  returns, and may still be in the disk's own write cache. The system writes
  a volume out (*sync*: the cache of the disk is emptied) two seconds after
  the last change, and within ten seconds of the first one while the changes
  do not end; half a minute after the last change it marks the volume as
  clean as well. So a computer that loses its power while nobody uses it
  needs no check at the next start, and one that is in use loses the last
  seconds at most. Some things do not wait for that: a program can ask for
  it and is told when it is done, which Notepad does before it says *Saved*;
  a change of the registry is on the medium before whoever made it goes on
  (another program that looks at the key can see it a moment earlier); an
  installation waits for the medium at the three places where the order
  counts; and `sync` does it at the Command Prompt. This holds as far as a
  disk tells the truth about its cache. It was tested by cutting the power
  of virtual machines and of a disk made up for the tests, which writes in
  any order it likes until it is told to empty its cache, and not with a
  real disk.
* **When the volume is nearly full** (less than a twentieth of it is free,
  and less than 2 GiB), or full, the desktop says so once.
* **The log on the disk**: the task `kernel` writes it, between its other
  work and while it holds no lock (`kernel/src/logfile.rs`; when, is in
  `crates/kcore/src/logfile.rs`, with tests). See [The log](../guide/log.md).
