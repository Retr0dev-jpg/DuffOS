# Real hardware

**Code:** `kernel/src/drivers/`, `kernel/src/acpi/`, `kernel/src/boot/`, `xtask/src/image.rs`

What a real computer needs to start DuffOS, and how you put it on a USB stick.

**DuffOS was never run on a real computer.** This page says what the code was written for, not what was seen. Do not
try it on a computer with data you need. [A first try on a PC](../testing/first-pc.md) says in which order to try
things and what to note down if something fails;
[Untested hardware](../testing/untested-hardware.md) lists the code that has met an emulator only.

## What a computer needs

| Part | What works with DuffOS |
|---|---|
| Processor | 64-bit x86 |
| Memory | 128 MiB or more; 192 MiB for the live system from the ISO image |
| Firmware | UEFI, not "legacy" or "CSM"; Secure Boot off, or DuffOS [signed with your own key](../SECURE-BOOT.md) |
| Screen | any that the firmware drives (Graphics Output Protocol) |
| Disk | SATA in AHCI mode, NVMe, or a USB disk or stick |
| USB | an xHCI controller, the one behind USB 3 sockets, which PCs have had since about 2013 |
| Keyboard and mouse | USB or PS/2 |
| Touchpad | "precision touchpad" on I2C behind a controller of Intel or AMD, or on USB |
| Network | a cable, and an adapter of Intel or Realtek from the table in [The network](network.md). No Wi-Fi. Not needed to start |

* **Have a USB mouse and a keyboard with a cable at hand.** If the log has a warning that begins with
  `I2C input device`, the touchpad may not work. A Bluetooth keyboard is no help before DuffOS runs.
* **Use sockets of the computer itself** for the first try. Hubs are supported, but were tried only with the one
  of QEMU.

## Settings of the firmware

* **Secure Boot**: off.
* **SATA mode**: "AHCI", not "RAID". On Intel computers "RAID" can hide NVMe disks as well; the log says so.
* **xHCI Mode**, on Intel boards from about 2012 to 2014: "Enabled", not "Auto" or "Smart Auto". Otherwise the sockets
  belong to the older EHCI controller, which DuffOS does not use.

## Which image to write

| Image | From a release | Built by you | What it does |
|---|---|---|---|
| Live system | `DuffOS-<version>.iso` | `cargo xtask iso`, `build/duffos.iso` | Runs from memory; what you change is lost at a restart |
| Disk image | `duffos.img` in `DuffOS-<version>-qemu.zip` | `cargo xtask image`, `build/duffos.img` | Keeps its files on the stick |

To [install DuffOS](installing.md) on a disk, either will do: both have *Install DuffOS* in the Menu. The stick needs
128 MiB or more; the rest of a larger one stays unused. It has to have sectors of 512 bytes, as nearly all have: no computer starts from
these images on sectors of 4096 bytes. That holds for a disk you write the disk image to as well; *Install DuffOS*
makes the volumes to fit.

## Writing the stick

**Everything on the stick is lost, and a wrong device name destroys another disk.** None of these ways was tried with a
real stick.

* **Linux:** `lsblk` shows the name of the stick, here `/dev/sdX`.
  ```
  sudo dd if=duffos.img of=/dev/sdX bs=4M conv=fsync
  ```
* **macOS:** `diskutil list` shows the stick, here `/dev/diskN`.
  ```
  diskutil unmountDisk /dev/diskN
  sudo dd if=duffos.img of=/dev/rdiskN bs=4m
  ```
* **Windows:** use a program that writes raw images, for example Rufus or Win32 Disk Imager. If it offers a choice,
  take the "DD image".
* **DuffOS:** the program [Disks](sticks-and-disks.md) writes an image and compares it afterwards.

## Starting from the stick

1. Put the stick into a socket of the computer and open the boot menu of the firmware, often with F12, F11, F8 or Esc
   right after you switch it on.
2. Choose the stick, in its "UEFI" entry if there are two.
3. If the desktop does not come, try again and hold F8 down while the stick is being read. That shows the
   [choices of a start](safe-mode-and-recovery.md), safe mode among them.
4. If that shows nothing, write the word `safe` into the file `\DUFFOS\OPTIONS.TXT` on the first partition of the
   stick, on another computer. DuffOS then starts in safe mode until you take the word out.

If the computer has a DuffOS on its disk as well, the one you chose in the boot menu runs, with its own files.

## Reading the stick on another computer

Another system sees only the first partition of a stick with the disk image. The second one, with the system, your
files and the log, has [DuffFS](file-system.md), which no other system reads. To get at it:

* copy the files to a FAT32 stick in a DuffOS that runs;
* on Linux, use `cargo xtask volume read` and `cargo xtask volume write` on the partition (`cargo xtask help` has the
  details);
* or make the image with `cargo xtask image --file-system fat32` in the first place.
