# The ISO image

`cargo xtask iso` builds `build/duffos.iso`, a live medium of 64 MiB:
DuffOS starts from it on a machine without any disk, with the same desktop
and the same files. The files are kept in memory. They can be changed like
those on a disk, and the changes are gone when the machine is switched off
or restarted.

The kernel is the same file as on the disk image. It has no driver for
optical drives and does not read ISO 9660; it does not need to, because the
firmware can read the medium it started the kernel from:

1. The ISO image carries a **boot volume**: a FAT32 file system of 64 MiB
   that the firmware finds through the El Torito boot catalog. On it are the
   kernel, as `\EFI\BOOT\BOOTX64.EFI`, and one more file,
   `\DUFFOS\LIVE.IMG`.
2. `LIVE.IMG` is a small **disk image** (54 MiB) of the kind DuffOS always
   uses: a GUID partition table with one partition named `DuffOS` (52 MiB,
   FAT32, filled from `rootfs/`). Some 10 MiB of it are free for what somebody
   saves there.
3. Before the kernel ends the firmware's boot services, it asks the
   firmware for that file on the volume it was started from. If the file is
   there, it is read into memory. A disk image built by `cargo xtask image`
   has no such file, and the kernel goes on to look for a disk.
4. The memory becomes **disk 0**, a RAM disk, ahead of whatever the drivers
   for SATA, NVMe and USB find. From there on nothing is special: the
   partition table is read, the partition named `DuffOS` is mounted as `/`.

The image is read into pieces of 1 MiB rather than into one block: on a
machine with 128 MiB of RAM there are 78 MiB free, but no single free block of
that size. A piece with nothing in it takes no memory, neither then nor later, until
something is written there: 44 MiB of the 54 are taken at the start. So the room for
what somebody saves costs nothing before he does, and on a small computer the memory
can be used up before the disk is full. What was to be written is refused then, and
no program has to go for it.

Next to the image the kernel wants 16 MiB left for itself and refuses
to load it otherwise, with a log line that says how much there is and how much
it takes; the system then starts without a file system. With QEMU's firmware,
which leaves all but some 50 MiB, that puts the limit at 112 MiB of RAM: 110
are too few. That is only enough to start. At 120 the File Explorer and the
Command Prompt have room. The icons of the desktop had room at 128 up to 0.6.0; since 0.7.0
that is not certain any more with several processors. **192 MiB or more** is what the text file on the
ISO asks for.

What is in the file, in sectors of 2048 bytes:

| Sector | Contents |
|--------|----------|
| 0 | a partition table (MBR) with one entry, the boot volume as an EFI system partition; the rest of the first 16 sectors is empty |
| 16 to 18 | ISO 9660 volume descriptors: primary, El Torito boot record, terminator |
| 19, 20 | path tables |
| 21 | root directory: `BOOT.CAT`, `EFIBOOT.IMG`, `README.TXT` |
| 22 | El Torito boot catalog: one entry for UEFI, pointing at the boot volume |
| 23 | `README.TXT`, a few lines for whoever opens the disc on another system |
| 24 to the end | `EFIBOOT.IMG`, the boot volume |

The partition table is there so that the same file works when it is written
to a USB stick or a disk as it is: firmware looks for an EFI system
partition on those, not for a boot catalog. The build tool writes all of
this itself (`xtask/src/iso.rs`); no ISO authoring program is involved.

If the machine also has a disk with DuffOS on it, the system from the ISO
leaves that disk alone as long as nobody installs anything on it: it is listed
in the log, and its `DuffOS` partition is reported as not used. A USB stick the
ISO image was written to is listed too, as a disk without anything DuffOS uses.

The desktop of the live system has one icon more than any other: *Install
DuffOS* (see [Installing DuffOS](../guide/installing.md)).
