# The ISO image

**Code:** `xtask/src/iso.rs`, `xtask/src/image.rs`, `kernel/src/boot/mod.rs`

`cargo xtask iso` builds `build/duffos.iso`, a live medium of 64 MiB. DuffOS starts from it on a machine without a disk,
with the same desktop and programs. Its files are in memory: you can change them, and **the changes are gone after a
restart**.

## Using it

* Attach it as the CD of a UEFI machine with **192 MiB of memory or more**, or start it with
  `cargo xtask run --iso`. To write it to a stick, see [Real hardware](../guide/real-hardware.md).
* The desktop has one icon more: [*Install DuffOS*](../guide/installing.md).
* A disk of the machine with DuffOS on it is left alone as long as you install nothing there. The log lists it and says
  that its partition `DuffOS` is not used.

## How it starts

The kernel is the same as on the disk image. It has no driver for optical drives and does not read ISO 9660. The
firmware reads the medium for it:

1. The image carries a **boot volume**, FAT32 of 64 MiB, which the firmware finds through the El Torito boot catalogue.
   On it are the kernel, `\EFI\BOOT\BOOTX64.EFI`, and the file `\DUFFOS\LIVE.IMG`.
2. `LIVE.IMG` is a disk image of 54 MiB with one partition, named `DuffOS`: 52 MiB with FAT32.
3. Before the kernel ends the boot services of the firmware, it asks for that file on the volume it was started from. If
   it is there, the kernel reads it into memory. The ordinary disk image has no such file, and the kernel looks for a
   disk.
4. The memory becomes **disk 0**, a RAM disk. From there on everything goes as with a real disk.

## Memory

The image is read in pieces of 1 MiB, because a small machine has no single free block for all of it. A piece that is
empty takes no memory until something is written there. Some 10 MiB of the volume are free for what you save, but on a
small machine the memory can run out first; the write is refused then, and no program is ended for it.

Beside the image the kernel keeps 16 MiB free. If that is not possible, it does not load the image, says so in the log
and starts without a file system. With the firmware of QEMU the limit is at 112 MiB, which is enough to start and not to
work: with 128 MiB and several processors the icons of the desktop may find no room.

## What is in the file

In sectors of 2048 bytes:

| Sector | Contents |
|---|---|
| 0 | a partition table (MBR) with the boot volume as an EFI system partition. Sectors 1 to 15 are empty |
| 16 to 18 | the ISO 9660 descriptors: primary, El Torito boot record, terminator |
| 19, 20 | path tables |
| 21 | the root folder: `BOOT.CAT`, `EFIBOOT.IMG`, `README.TXT` |
| 22 | the El Torito boot catalogue, with one entry for UEFI |
| 23 | `README.TXT`, a few lines for whoever opens the disc on another system |
| 24 to the end | `EFIBOOT.IMG`, the boot volume |

The partition table is there so that the same file works on a USB stick: on sticks and disks the firmware looks for an
EFI system partition and not for a boot catalogue. The build tool writes all of this itself, without an ISO program.
