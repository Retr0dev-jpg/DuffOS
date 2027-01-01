# Real hardware

DuffOS has **not been run on a physical machine**: none can be reached from
where it is written, and no USB stick can be written there. Everything
below about PCs is what the code was written for, not what was seen. The
hardware layer was written so that it can run on one:

* Nothing in the kernel is specific to VMware or QEMU. Devices are found
  through ACPI and PCI, not assumed; the AHCI, NVMe and xHCI drivers follow
  their specifications rather than one controller; timer frequencies are
  measured; and an interrupt that does not arrive is noticed and done
  without.
* It boots through UEFI from a GPT disk, powers off and restarts through
  ACPI with fallbacks, and copes with more than 4 GiB of RAM, with
  processors that do not start and with missing legacy devices (no PIT, no
  PS/2 controller).
* The disk, the keyboard and the mouse can all be USB devices, which is what
  a PC without PS/2 ports that is started from a USB stick needs.

## What a machine needs

* A 64-bit x86 processor, 128 MiB of memory or more (192 for the live medium), and UEFI firmware
  that starts the stick or disk in UEFI mode (not "legacy" or "CSM"), with
  Secure Boot off (or a DuffOS signed with a key that the firmware knows, see
  [docs/SECURE-BOOT.md](../SECURE-BOOT.md)) and a display the firmware
  drives through the Graphics Output Protocol.
* The system, in one of four places:
  * a **USB stick** that `build/duffos.img` was written to (see below);
    DuffOS then keeps its files on the stick;
  * a **SATA disk** on a controller in AHCI mode, that *Install DuffOS* has put
    it on (see [Installing DuffOS](installing.md)) or that the image was
    written to;
  * an **NVMe disk**, which is what most computers of the last years have, in
    the same two ways. The image is for sectors of 512 bytes, which such a disk
    nearly always has when it comes from the shop. On one with 4096 no computer
    starts from the image; *Install DuffOS* makes the volumes for the sectors
    the disk has;
  * **memory**: the ISO image on a CD, or written to a USB stick as it is.
    The firmware reads the file system into memory, and what is changed is
    lost at a restart.
* A **keyboard and a mouse**, USB or PS/2, in any combination. USB ones
  need not offer the boot protocol any more. The keyboard of a laptop usually
  is a PS/2 device and needs nothing. Its touchpad hangs on a bus of its own, I2C,
  in most that were made since about 2015; there is a driver for those of the kind
  "precision touchpad" behind the controllers of Intel and AMD. If the log has a
  line `I2C input device ...` with a warning, a USB mouse is needed. A keyboard by
  Bluetooth is no help before DuffOS runs, so one with a cable should be there.
* For anything USB, an **xHCI controller**, the one behind USB 3 sockets,
  which PCs have had since about 2013. Stick, keyboard and mouse may be
  behind a hub since phase 7: one that is plugged in, a docking station, the
  sockets of a monitor or a keyboard, or one inside the computer, which
  nobody sees. That was run with the hub of QEMU only, which is an old and
  slow kind; if something is not found behind a hub, a socket of the
  computer itself is the thing to try first, and the log of both tries is
  worth sending.
* For the network, which a computer can do without: a **cable**, and an
  adapter of Intel's or of Realtek's that DuffOS has a driver for. That is
  what most PCs have on the board: Intel I217, I218, I219, I210, I211, I225
  or I226, or Realtek RTL8111, RTL8168 or RTL8125; the table in
  [The network](network.md) has them all. **None of these has ever been
  run with DuffOS.** The drivers were written for them from documents, and
  what has been seen to work are the adapters of the virtual machines. The
  log says so of such an adapter, and says what it did with it, step by
  step. An adapter of another maker is named and not used, and so is one
  for Wi-Fi.

Settings of the firmware that can matter: Secure Boot off (or in its *setup
mode*, without keys, or with your own); SATA mode "AHCI" (not "RAID", which on
computers of Intel's hides NVMe disks as well: the log says so then); and on
Intel boards from about 2012 to 2014 the setting "xHCI Mode", which has to be
"Enabled". With "Auto" or "Smart Auto" such a board gives its sockets to the
older EHCI controller until an operating system moves them over, and DuffOS has
no code for that one chipset.

## Writing the image to a USB stick

The image is written to the stick as it is, from its first sector on, the way
an image to install from is. **Everything on the stick is lost.** Whoever wants
DuffOS on the disk of the computer needs a stick only to begin with: the icon
*Install DuffOS* is on the desktop of the ISO image, and the program in the
Menu of both. A stick of 128 MiB is enough; on a larger one the rest stays
unused. It has to be one with sectors of 512 bytes, as nearly all are: a
computer does not start from the image on one with 4096.

```
cargo xtask image          # builds build/duffos.img
```

* **Linux**: `lsblk` shows which device the stick is (`/dev/sdX` here; a
  wrong name destroys another disk). Then
  `sudo dd if=build/duffos.img of=/dev/sdX bs=4M conv=fsync`.
* **macOS**: `diskutil list` shows the stick (`/dev/diskN` here). Then
  `diskutil unmountDisk /dev/diskN` and
  `sudo dd if=build/duffos.img of=/dev/rdiskN bs=4m`.
* **Windows** has no command for this. A program that writes raw images
  does it, for example Rufus or Win32 Disk Imager; where such a program
  offers a choice, it is the one that writes the image as it is ("DD
  image").

The ISO image of a release is written the same way, for a system that keeps
nothing. These are the usual ways of writing a raw image; none of them was
run for DuffOS, because no stick could be written. What was run instead: the
same image as the contents of an emulated USB stick in QEMU, also of a stick
that is larger than the image and of one behind a hub, started by the
firmware and used by DuffOS for its files (see [Testing](../testing/README.md)).

Then put the stick into a socket of the computer, open the boot menu of the
firmware (often F12, F11, F8 or Esc right after power-on) and choose the
stick, in its "UEFI" entry if there are two. If the desktop does not come,
hold F8 down after that, while the stick is being read, for the [choices of a
start](safe-mode-and-recovery.md). If that shows nothing, write the word `safe` into the file
`\DUFFOS\OPTIONS.TXT` on the first partition of the stick, on another
computer: DuffOS starts in safe mode then, without a list and without a key,
until the word is taken out. A short list for the first try, and what to note
down if something fails, is in
[TESTING.md](../testing/README.md).

**Another computer sees only the first partition of the stick**, the one the
firmware reads. The second one, with the system and everybody's files, has
[DuffFS](file-system.md) since version 0.7, which no other system reads. The log, for
one, is there. There are three ways to what is on it: a DuffOS that copies it
to another stick, with FAT32; `cargo xtask volume read` and `write`, which take
the stick like an image; or an image that was made with
`cargo xtask image --file-system fat32`, whose second partition shows as a drive
elsewhere.

**A DuffOS that runs writes a stick as well**: [Disks](sticks-and-disks.md#disks) writes an image,
of DuffOS or of another system, compares what is on the stick with the file
afterwards, and formats sticks for other systems.

If the computer has DuffOS on its disk already, the one that was chosen in
the boot menu runs, with its own files: the stick when it was started from
the stick. (Up to 0.6 the files of the disk were used then; see "Which disk
is the root" in [Design decisions](../decisions/README.md).)
