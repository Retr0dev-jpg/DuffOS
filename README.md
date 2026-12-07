# DuffOS

DuffOS is a minimal x86_64 desktop operating system written in Rust, from
scratch. It boots through UEFI, shows a complete log of its boot, and starts
a windowed desktop with a taskbar and five programs: a text editor
(Notepad), a file explorer, a command prompt, a task manager and a program
for the settings. Nothing else.

![The DuffOS desktop](docs/desktop.png)

* Kernel: Rust, `no_std`, no C. Assembly only where the CPU leaves no choice.
* Boot: the kernel is itself the UEFI application; there is no separate
  boot loader.
* Storage: a SATA disk on an AHCI controller, or a USB disk or stick; GPT,
  FAT32 with long file names, reading and writing.
* Input: keyboard (US layout) and mouse, USB or PS/2.
* USB: a driver for xHCI controllers, written here like everything else,
  for exactly those devices: keyboards, mice and disks.
* Graphics: the UEFI linear framebuffer, drawn by the CPU: a font with
  smooth edges, rounded corners, soft shadows, icons made of simple shapes.
  The size of the screen is chosen at boot: the screen's own where the
  firmware knows it, or the one set in Settings.
* Desktop: windows that move, resize, minimize and maximize; a taskbar
  with a menu of the programs, one button per program that shows small
  pictures of its windows, and a clock; icons on the desktop; a menu of
  the right mouse button on everything; one clipboard for all programs.
* Runs in QEMU (with OVMF) and in VMware Workstation or Player: installed
  on a disk image, or as a live system from an ISO image.

A release has the files to run it without building anything: the ISO image,
a virtual machine for VMware, and the disk image with start scripts for
QEMU. See [Releases and CI](#releases-and-ci).

Contents:
[Quick start](#quick-start) ·
[Building](#building) ·
[The ISO image](#the-iso-image) ·
[Running in QEMU](#running-in-qemu) ·
[Running in VMware](#running-in-vmware) ·
[Releases and CI](#releases-and-ci) ·
[Using DuffOS](#using-duffos) ·
[The log](#the-log) ·
[Architecture](#architecture) ·
[Memory layout](#memory-layout) ·
[Boot sequence](#boot-sequence) ·
[Shutdown sequence](#shutdown-sequence) ·
[Design decisions](#design-decisions) ·
[Dependencies](#dependencies) ·
[Real hardware](#real-hardware) ·
[Testing](#testing) ·
[Known limitations](#known-limitations)

## Quick start

You need:

* Rust, installed with [rustup](https://rustup.rs). The file
  `rust-toolchain.toml` selects the stable toolchain and adds the
  `x86_64-unknown-uefi` target by itself.
* QEMU (`qemu-system-x86_64`) with its UEFI firmware (OVMF). The Windows
  installer of QEMU brings the firmware along; on Linux it usually is the
  package `ovmf` or `edk2-ovmf`. Everything here was run with QEMU 11.1.
* Optionally VMware Workstation or VMware Player. The generated machine
  uses virtual hardware version 14, which Workstation 14 and everything
  newer opens; it was run with VMware Workstation 26.0.1.

All of this was done on Windows 11. The CI builds and boots DuffOS on Linux
as well (Ubuntu 24.04 with the QEMU and the OVMF of the distribution; see
[Releases and CI](#releases-and-ci)), where the `.sh` scripts belong. macOS
has not been tried: the build tool looks for QEMU and its firmware where
Homebrew keeps them, and that is all that can be said.

Then, from the root of the repository:

```
cargo xtask run             # build everything and boot it in a QEMU window
cargo xtask run --headless  # the same without a window; the log goes to build/serial.log
cargo xtask run --iso       # boot the ISO image instead of the disk image
cargo xtask run --usb       # a machine whose disk, keyboard and mouse are USB devices
cargo xtask vmware          # build everything and write a VMware machine to build/vmware
cargo xtask dist            # build everything and collect the files of a release in build/dist
cargo test                  # tests that run on the build machine
cargo xtask test            # tests that boot the system in QEMU
```

`cargo xtask help` lists every command and option. The `scripts` folder has
thin wrappers for the same commands, each as `.ps1` for PowerShell and as
`.sh` for a POSIX shell; they can be started from any folder:

| Script | What it runs |
|--------|--------------|
| `scripts/build` | `cargo xtask build`: the kernel |
| `scripts/image` | `cargo xtask image`: the kernel and the disk image |
| `scripts/iso` | `cargo xtask iso`: the kernel and the ISO image |
| `scripts/run-qemu` | `cargo xtask run`: QEMU with a window |
| `scripts/run-qemu-headless` | `cargo xtask run --headless`: QEMU without a window, serial log in `build/serial.log` |
| `scripts/vmware` | `cargo xtask vmware`: the VMware machine |
| `scripts/dist` | `cargo xtask dist`: the files of a release |
| `scripts/test` | `cargo test`, then `cargo xtask test` |

One more script has no `.ps1` twin, because it needs Linux and root:
`scripts/check-images.sh` has Linux and `fsck.vfat` look at the images, as
a second opinion on what the build tool and DuffOS write (see
[TESTING.md](TESTING.md)).

## Building

`cargo xtask` is the build tool; it is a small Rust program in `xtask/`, so
nothing but Cargo is needed to build.

| Command | Result |
|---------|--------|
| `cargo xtask build` | the kernel: `target/x86_64-unknown-uefi/release/duffos-kernel.efi`, and a link map in `build/duffos-kernel.map` |
| `cargo xtask image` | the kernel and the disk image `build/duffos.img` |
| `cargo xtask iso` | the kernel and the ISO image `build/duffos.iso` |
| `cargo xtask run` | the disk image (or, with `--iso`, the ISO image), booted in QEMU |
| `cargo xtask vmware` | the disk image as a VMware virtual machine in `build/vmware/` |
| `cargo xtask dist` | the files of a release in `build/dist/`: the ISO image, a folder for VMware, a folder for QEMU |

The disk image is a raw 128 MiB disk with a GUID partition table:

| Partition | Start | Size | Contents |
|-----------|-------|------|----------|
| 1, EFI system partition | sector 2048 | 40 MiB | FAT32 with the kernel as `\EFI\BOOT\BOOTX64.EFI` |
| 2, basic data partition named `DuffOS` | sector 83968 | 86 MiB | FAT32, mounted by DuffOS as `/`, filled from the folder `rootfs/` |

Both file systems are made by the build tool with the `fatfs` crate (and
one correction, see [Dependencies](#dependencies)). The kernel never
formats anything; it finds its root volume by the partition name `DuffOS`.

The image can be written to a USB stick or a disk as it is (see
[Real hardware](#real-hardware)).

## The ISO image

`cargo xtask iso` builds `build/duffos.iso`, a live medium of 48 MiB:
DuffOS starts from it on a machine without any disk, with the same desktop
and the same files. The files are kept in memory. They can be changed like
those on a disk, and the changes are gone when the machine is switched off
or restarted.

The kernel is the same file as on the disk image. It has no driver for
optical drives and does not read ISO 9660; it does not need to, because the
firmware can read the medium it started the kernel from:

1. The ISO image carries a **boot volume**: a FAT32 file system of 48 MiB
   that the firmware finds through the El Torito boot catalog. On it are the
   kernel, as `\EFI\BOOT\BOOTX64.EFI`, and one more file,
   `\DUFFOS\LIVE.IMG`.
2. `LIVE.IMG` is a small **disk image** (42 MiB) of the kind DuffOS always
   uses: a GUID partition table with one partition named `DuffOS` (40 MiB,
   FAT32, filled from `rootfs/`).
3. Before the kernel ends the firmware's boot services, it asks the
   firmware for that file on the volume it was started from. If the file is
   there, it is read into memory. A disk image built by `cargo xtask image`
   has no such file, and the kernel goes on to look for a disk.
4. The memory becomes **disk 0**, a RAM disk, ahead of whatever the AHCI
   and USB drivers find. From there on nothing is special: the partition
   table is read, the partition named `DuffOS` is mounted as `/`.

The image is read into pieces of 1 MiB rather than into one block: on a
machine with 128 MiB of RAM the firmware has 80 MiB free, but no single
free block of 42 MiB. Next to the image the kernel wants 16 MiB left for
itself and refuses to load it otherwise, with a log line that says how much
is missing; the system then starts without a file system. With QEMU's
firmware, which keeps about 47 MiB for itself, that puts the limit at
106 MiB of RAM. **128 MiB or more** is what the text file on the ISO asks
for.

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
leaves that disk alone: it is listed in the log, and its `DuffOS` partition
is reported as not used. A USB stick the ISO image was written to is
listed too, as a disk without anything DuffOS uses.

## Running in QEMU

```
cargo xtask run                        # window; the serial log also appears in the terminal
cargo xtask run --headless             # no window; serial log in build/serial.log
cargo xtask run --iso                  # the ISO image in a CD drive, no disk
cargo xtask run --usb                  # disk, keyboard and mouse on a USB controller
cargo xtask run --memory 256           # guest RAM in MiB (default 512)
cargo xtask run --accel whpx           # hardware virtualization on Windows (default: tcg)
cargo xtask run --cpu Nehalem          # another CPU model
cargo xtask run --no-reboot            # leave QEMU when the guest restarts
```

The build tool looks for QEMU in the environment variable `QEMU`, in `PATH`
and in `C:\Program Files\qemu`, and for the firmware in `OVMF_CODE` and
`OVMF_VARS`, next to QEMU, and in the usual places of Linux distributions.

What it starts is equivalent to this, run inside `build/`:

```
qemu-system-x86_64 -machine q35 -accel tcg -cpu max -m 512M -rtc base=localtime \
    -drive if=pflash,format=raw,unit=0,readonly=on,file=<edk2-x86_64-code.fd> \
    -drive if=pflash,format=raw,unit=1,file=ovmf-vars.fd \
    -drive id=disk0,if=none,format=raw,file=duffos.img \
    -device ide-hd,drive=disk0,bus=ide.0 \
    -net none -serial file:serial.log
```

The machine type has to be `q35`: its chipset has the AHCI controller the
disk is attached to (`bus=ide.0` is the first port of that controller, not
an IDE bus). The older default machine type `pc` has an IDE controller only,
for which DuffOS has no driver.

With `--iso` the two lines for the disk are replaced by a CD drive:

```
    -drive id=cd0,if=none,format=raw,media=cdrom,readonly=on,file=duffos.iso \
    -device ide-cd,drive=cd0,bus=ide.1 \
```

Here the kind of drive does not matter to DuffOS, only to the firmware,
which does the reading: the same file was also started as the contents of a
USB stick (`-device qemu-xhci -device usb-storage,drive=...`) and of a SATA
disk.

With `--usb` the machine is the one a current PC started from a USB stick
comes closest to: no SATA disk and no PS/2 controller, and everything on
one xHCI controller. The line with `ide-hd` is replaced by these:

```
    -machine i8042=off \
    -device qemu-xhci,id=xhci \
    -device usb-storage,id=usb-disk,drive=disk0,bus=xhci.0 \
    -device usb-kbd,usb_version=1,id=usb-keyboard,bus=xhci.0 \
    -device usb-mouse,usb_version=1,id=usb-mouse,bus=xhci.0 \
```

(`usb_version=1` makes keyboard and mouse full-speed devices; left to
itself QEMU makes them high-speed ones, which hardly any real keyboard or
mouse is.) Together with `--iso` the ISO image stays in its CD drive, and
keyboard and mouse are the USB devices.

Click into the window to give it the mouse; Ctrl+Alt+G gives it back.

## Running in VMware

### The quick way

```
cargo xtask vmware
```

writes a complete virtual machine to `build/vmware/`:

| File | What it is |
|------|------------|
| `DuffOS.vmx` | the machine |
| `DuffOS.vmdk` | the description of the disk |
| `DuffOS-flat.vmdk` | the contents of the disk, a copy of `build/duffos.img` |

Open `DuffOS.vmx` in VMware Workstation or Player (File > Open) and power it
on. The serial port of the machine is written to `build/vmware/serial.log`.
The machine must be powered off when `cargo xtask vmware` runs again.

That machine has a SATA disk and no USB controller, so that its keyboard
and mouse are PS/2 devices. A second one, for the USB drivers, is written
by

```
cargo xtask vmware --usb
```

to `build/vmware-usb/`, with the same three files: it has no SATA
controller but a USB 3 controller, the disk is a USB disk on it, and the
keyboard is a USB keyboard (see [With a USB controller](#with-a-usb-controller)).

### The settings, for a machine made by hand

| Setting | Value |
|---------|-------|
| Guest operating system | Other > Other 64-bit |
| Firmware type | **UEFI** (not BIOS), Secure Boot **off** |
| Processors | 1 (more are detected and left unused) |
| Memory | 512 MB (128 MB works too; below 96 MB VMware does not start a UEFI machine at all) |
| Hard disk controller | **SATA** |
| Hard disk | "Use an existing virtual disk": `build/vmware/DuffOS.vmdk` |
| USB controller | remove it (keyboard and mouse are then PS/2 devices), or see [With a USB controller](#with-a-usb-controller) |
| Network adapter, sound card, printer | not used; remove them or leave them |
| Serial port (optional) | "Use output file", to keep the log |

Step by step in the New Virtual Machine wizard: choose *Custom (advanced)*;
hardware compatibility *Workstation 14.x* or later; *I will install the
operating system later*; guest *Other*, version *Other 64-bit*; firmware
*UEFI* without Secure Boot; one processor; 512 MB; any network choice; SCSI
controller as proposed (it stays unused); disk type **SATA**; *Use an
existing virtual disk* and pick `DuffOS.vmdk` (keep its format if asked).
Afterwards remove the USB controller in the settings of the machine.

The same settings as lines of a `.vmx` file:

```
guestOS = "other-64"
firmware = "efi"
uefi.secureBoot.enabled = "FALSE"
memsize = "512"
sata0.present = "TRUE"
sata0:0.present = "TRUE"
sata0:0.fileName = "DuffOS.vmdk"
usb.present = "FALSE"
serial0.present = "TRUE"
serial0.fileType = "file"
serial0.fileName = "serial.log"
```

Why these matter: DuffOS boots only through UEFI; a disk has to be on an
AHCI controller, which is what VMware's SATA controller is (not IDE, SCSI
or NVMe), or be a USB disk; and without a USB controller VMware makes the
keyboard and the mouse PS/2 devices, which is the simplest machine and the
one that was tried most.

### With a USB controller

`cargo xtask vmware --usb` writes a machine with these lines in place of
the three `sata0` lines:

```
usb.present = "FALSE"
usb_xhci.present = "TRUE"
usb_xhci:0.present = "TRUE"
usb_xhci:0.deviceType = "disk"
usb_xhci:0.fileName = "DuffOS.vmdk"
usb_xhci:0.readonly = "FALSE"
keyboard.vusb.enable = "TRUE"
```

`usb_xhci` is the controller VMware's settings call "USB 3.1" (xHCI);
`usb.present = "FALSE"` leaves out the two older ones. The `usb_xhci:0`
lines make the virtual disk a USB disk on its first port; VMware's settings
dialog has no place for that, so it has to be written into the file. The
last line gives the machine a USB keyboard, through which VMware then sends
everything that is typed.

What DuffOS finds on that controller, from the log of such a machine:

```
[  OK  ] Initialized USB controller at 03:00.0 (xHCI 1.0, 8 ports, 64 of 127 device slots, 64-bit addresses, 32-byte contexts)
[  OK  ] Detected USB device on port 1: Virtual USB Mass Storage [0e0f:0005], SuperSpeed, mass storage
[ INFO ] USB device on port 5 is not used: VMware Virtual USB Mouse [0e0f:0003], full-speed, input device without the boot protocol
[  OK  ] Detected USB device on port 6: VMware Virtual USB Keyboard [0e0f:0006], full-speed, keyboard
[ WARN ] USB hub on port 7 (VMware Virtual USB Hub [0e0f:0002], full-speed) — hubs are not supported; the devices behind it are not reached
[ WARN ] USB hub on port 8 (VMware Virtual USB Hub [0e0f:0002], high-speed) — hubs are not supported; the devices behind it are not reached
[  OK  ] Enumerated USB devices (5 connected, 2 in use, 8 ports)
[  OK  ] Detected USB disk on port 1 as disk 0 (VMware Virtual Storage, 128.0 MiB, 262144 sectors)
```

* The disk and the keyboard are used. This is the machine the USB drivers
  were checked with in VMware; see [Testing](#testing).
* VMware's USB mouse reports positions on the screen instead of movement
  and has no boot protocol, so DuffOS leaves it alone. The machine still
  has its PS/2 mouse, and VMware is expected to go on sending the pointer
  there; that was **not checked**, because nothing that can be scripted
  moves the pointer in VMware.
* The two hubs are VMware's place for devices of the host computer that
  are handed to the machine (Removable Devices). DuffOS does not look
  behind hubs, so a real stick or keyboard handed over that way is not
  found, and the two warnings are the honest result. The hubs were there
  in every machine that had the USB keyboard, and not in the one without
  it.

A USB controller added in VMware's settings dialog brings all three kinds
along (`usb.present`, `ehci.present` and `usb_xhci.present` for "USB
3.1"). That was tried with the SATA disk: the two older controllers are
named in the log as not used, the third is started and finds VMware's USB
mouse, and the keyboard goes on working as a PS/2 device.

### From the ISO image

A machine for the ISO image is made the same way, with these differences:
no hard disk; a CD/DVD drive with "Use ISO image file" set to
`build/duffos.iso` (or the `DuffOS-<version>.iso` of a release); 128 MB of
memory or more. Firmware UEFI, Secure Boot off and no USB controller, as
above. As lines of a `.vmx` file:

```
guestOS = "other-64"
firmware = "efi"
uefi.secureBoot.enabled = "FALSE"
memsize = "128"
sata0.present = "TRUE"
sata0:0.present = "TRUE"
sata0:0.deviceType = "cdrom-image"
sata0:0.fileName = "duffos.iso"
usb.present = "FALSE"
```

This is the machine the ISO image was tried with in VMware Workstation, the
CD drive on the SATA controller.

Notes:

* Click into the window (or press Ctrl+G) to give the machine the keyboard
  and the mouse; Ctrl+Alt gives them back.
* After a kernel panic DuffOS halts the processor for good. VMware then
  shows a dialog saying that the CPU has been disabled by the guest
  operating system. That is expected; power the machine off.
* What was verified in VMware Workstation, and what was not, is listed in
  [Testing](#testing).

## Releases and CI

### What a release contains

| File | What it is |
|------|------------|
| `DuffOS-<version>.iso` | the [ISO image](#the-iso-image) |
| `DuffOS-<version>-vmware.zip` | the virtual machine that `cargo xtask vmware` writes, with a `README.txt` |
| `DuffOS-<version>-qemu.zip` | the disk image with `run.ps1` and `run.sh`, which find QEMU and its firmware and start it the way `cargo xtask run` does, and a `README.txt` |
| `SHA256SUMS.txt` | the SHA-256 checksums of the three |

`cargo xtask dist` builds the same files in `build/dist/`, the two packages
as folders. The texts and the scripts in them come from `packaging/`.
Packing the folders is left to the CI, which uses `zip`; that way the build
tool needs no code for an archive format.

### What the CI does

`.github/workflows/ci.yml` runs on every push to `main` and on every pull
request, in two jobs:

* **Linux** (Ubuntu 24.04). Builds the kernel. Runs Clippy over everything,
  the kernel with and without its test features, with warnings counting as
  errors. Runs `cargo test`. Boots the disk image and the ISO image in the
  QEMU of the distribution (four of the scenarios). Runs four more
  scenarios that write to the disk, and has `fsck.vfat` and Linux check
  the volume each time DuffOS has shut down. Builds the release files, has
  Linux and `fsck.vfat` check the images (`scripts/check-images.sh`),
  starts the QEMU package with its own `run.sh` and the ISO image as the
  CD of a machine with 128 MiB of memory, packs everything and keeps it
  with the run.
* **Windows**. Runs `cargo test` and all scenarios of `cargo xtask test` in
  QEMU 11.1 for Windows, the build the scenarios were written against;
  some of them depend on its firmware, on how much memory it keeps for
  itself for example. The installer is checked against a fixed SHA-256
  before it is run. A scenario that asks for the Windows hypervisor is
  skipped where QEMU cannot use it, and the output says why.

Both jobs keep the serial logs and the screenshots of their scenarios with
the run. The Rust version is fixed in the workflow, to the one all of this
was last run with, so that a new release of Rust cannot fail a build that
nobody changed.

### Making a release

1. Set the version in `Cargo.toml` (`[workspace.package]`). The kernel, its
   log and the names of the release files take it from there.
2. Commit, push, and wait for the CI.
3. Tag that commit with the version and push the tag:

   ```
   git tag v0.3.0
   git push origin v0.3.0
   ```

`.github/workflows/release.yml` then checks that the tag names the version
in `Cargo.toml`, runs the whole CI for the tagged commit, and publishes a
GitHub release with the files that this run built and tested.

## Using DuffOS

After the boot log the desktop appears: a calm background with a few icons
at its right edge, a taskbar along the bottom, and two windows to start
with, a File Explorer and a Command Prompt.

![The DuffOS desktop with a File Explorer, a Notepad and a Command Prompt](docs/desktop.png)

There are five programs: **Notepad**, **File Explorer**, **Command
Prompt**, **Settings** and **Task Manager**. Each runs in a window of its
own. The first three can be open several times; Settings and Task Manager
have one window each, and opening them again brings that window to the
front. Twelve windows fit at once.

**Windows**

| To | Do this |
|----|---------|
| bring a window to the front | click anywhere on it, or its button on the taskbar, or press Alt+Tab: it goes to the window that was in front before, and with Alt held down every further Tab goes one window further back (Shift turns the direction around) |
| move it | drag the title bar |
| change its size | drag an edge or a corner |
| make it fill the screen, and go back | double-click the title bar, or the middle button at its right end |
| put it away without closing it | the left one of the three buttons, or a click on the taskbar button of the window in front |
| close it | the right one of the three buttons, or Alt+F4 |

A window that holds work that is not saved asks first: *Save*, *Don't
save* or *Cancel*.

**The taskbar**

* **Menu**, at the left end (or the Windows key, or Ctrl+Esc): opens the
  five programs, and restarts or shuts down the computer.
* One button per program that is open. While the program has one window,
  a click brings that window to the front; a click on the button of the
  window that already is in front puts it away, and another click brings
  it back.
* A button that stands for several windows shows how many there are. A
  click on it, or the pointer resting on it for a moment, opens a panel
  with a small picture of each window under its title. A click on a
  picture brings that window to the front; the cross beside its title
  closes it. After a click the panel also takes the keyboard: the arrow
  keys go from picture to picture, Enter chooses, Delete closes the
  window, Escape puts the panel away. *Settings* can give every window a
  button of its own instead.
* The clock, with the date, at the right end. *Settings* can leave the
  date out.

![Three File Explorer windows behind one button of the taskbar](docs/taskbar-preview.png)

**The icons on the desktop.** Computer (the whole disk), Home, Documents,
Notepad, Command Prompt and Settings. A click marks an icon, a double
click opens what it stands for. They have fixed places at the right edge
of the desktop, and *Settings* can take them away.

**The mouse.** A double click opens things, dragging moves, resizes and
selects, the wheel scrolls what is under the pointer. The right button
opens a menu that belongs to what it is pressed on:

| Pressed on | The menu offers |
|------------|-----------------|
| the desktop | Notepad, File Explorer, Command Prompt, Show the desktop |
| an icon on the desktop | Open |
| a title bar, the taskbar button of a single window, or the small picture of a window | Restore, Minimize, Maximize, Close |
| a taskbar button that stands for several windows | New window, Close all windows |
| the empty part of the taskbar | Task Manager, Show the desktop |
| a file or a folder | Open, Cut, Copy, Rename, Delete, Properties |
| the empty part of a folder | New folder, New text file, Paste, Refresh, Properties |
| a heading of the file list | the order of the list |
| a place in the sidebar of the File Explorer | Open, Open in a new window |
| text in Notepad or in a text field | Undo, Redo, Cut, Copy, Paste, Select all |
| the Command Prompt | Copy, Paste, Select all |
| a row of the Task Manager | Switch to, End task |
| a question or a message | its answers: *Save*, *Don't save*, *Cancel*, ... |
| the panel that chooses a file | Open or Save, Go up one folder, Cancel |

What cannot be done at the moment is shown pale. Escape, or a click
somewhere else, closes a menu.

**Copy and paste.** Ctrl+C, Ctrl+X and Ctrl+V work in every program and in
every text field, and what is copied in one program can be pasted in
another: a line from the Command Prompt into Notepad, a path from Notepad
onto the command line, a file name into the search box.

**Notepad**

![Notepad with a text file that has unsaved changes](docs/notepad.png)

A simple editor for text files, with line numbers at the left. The title of
the window shows the name of the file, with a star in front of it while
there are changes that are not saved.

| Menu | Items |
|------|-------|
| File | New (Ctrl+N), Open (Ctrl+O), Save (Ctrl+S), Save as (Ctrl+Shift+S), Close (Alt+F4) |
| Edit | Undo (Ctrl+Z), Redo (Ctrl+Y), Cut (Ctrl+X), Copy (Ctrl+C), Paste (Ctrl+V), Select all (Ctrl+A), Find (Ctrl+F), Find next (F3), Find previous (Shift+F3) |

*Open* and *Save as* show the folders and files to choose from, in the
same window. *Find* opens a bar at the bottom: Enter goes on to the next
place, Shift+Enter to the one before, Escape puts the bar away.

With the mouse: a click puts the caret there, a double click selects a
word, a triple click a line, dragging selects from here to there, a click
on a line number selects that line, the wheel scrolls. With the keyboard:
the arrow keys, Home, End, Page Up and Page Down move the caret; with Ctrl
they go by words and to the start or the end of the text; with Shift they
select.

Notepad opens plain text files of up to 1 MB. For anything else (a
picture, a file that is too large) it says in a sentence why it cannot
show the file, and leaves the file alone.

**File Explorer**

![The File Explorer showing the folder Documents](docs/file-explorer.png)

* At the left, the places: **Home**, **Documents**, **Pictures** and
  **Computer** (the whole disk).
* At the top: the arrow back to where you were before, the arrow up to the
  folder this one is in, the way to the folder that is shown, the button
  **New** (a folder or an empty text file) and the search box, which
  shows only the names that contain what is typed. Typing anywhere in the
  window starts a search too; Escape shows everything again.
* The list: name, size and date modified, said the way people say them
  ("20 KB", "Today 12:50"). A click on a heading puts the list in that
  order, a second click turns the order around; folders always come first.
* At the bottom: how many items there are.

A double click (or Enter) opens a folder, and opens a text file in
Notepad. Any other kind of file gets a message that it cannot be opened
yet. The menu of the right mouse button, or the keyboard, does the rest:

| Key | What it does |
|-----|--------------|
| Up, Down, Page Up, Page Down, Home, End | move the selection |
| Enter | open |
| Backspace, Alt+Up | the folder this one is in |
| Alt+Left | back |
| F2 | rename |
| Delete | delete; it always asks first, because what is deleted cannot be brought back |
| Ctrl+C, Ctrl+X, Ctrl+V | copy, cut, paste: *Copy* puts a copy where it is pasted, *Cut* moves the thing there |
| Ctrl+Shift+N | new folder |
| Ctrl+F | the search box |
| Alt+Enter | properties: kind, location, size, what a folder contains, date modified; for the disk, its size and the free space |
| F5 | read the folder again |

The list follows what other programs do to the folder by itself: a file
saved in Notepad or made at the Command Prompt appears without a refresh.
When something goes wrong the window says so in plain words ("There is
already something with this name.", "There is no room left on the
disk.").

**Command Prompt**

| Command | What it does |
|---------|--------------|
| `help` | lists the commands |
| `ls [path]` | lists a folder (folders first, then files with their sizes) |
| `cd [path]` | changes the current folder; alone it goes to `/` |
| `pwd` | prints the current folder |
| `cat <file>...` | prints files |
| `mkdir <folder>...` | creates folders |
| `rm [-r] <path>...` | removes files and empty folders; with `-r` whole folders |
| `echo [text]` | prints text |
| `notepad [file]` | opens Notepad, with the file if one is named |
| `clear` | clears the window |
| `dmesg` | prints the kernel log, boot messages included |
| `reboot` | shuts down and restarts the computer |
| `shutdown` | shuts down and turns the computer off |

`> file` after a command writes its output to a file, `>> file` appends it:
`echo hello > note.txt`, `dmesg > boot.log`, `cat a b > both`. Names with
blanks go in quotes. Paths use `/`; `.` and `..` work.

Keys: Up and Down recall commands; Left, Right, Home, End, Backspace and
Delete edit the line; Page Up, Page Down and the mouse wheel scroll back.
Ctrl+C copies the selected text; with nothing selected it cancels the line
or stops a running command, as before. Ctrl+V pastes onto the command
line.

Mouse: dragging selects text, a double click selects what stands between
two blanks (a word, a whole path), the right button opens the menu with
Copy, Paste and Select all. The window can be resized; the text is
wrapped again at the new width.

**Settings**

![The Settings program with the sizes of the screen](docs/settings.png)

| Page | What it sets |
|------|--------------|
| Display | the size of the screen, in pixels: *Automatic*, or one of the sizes the firmware of the computer offers |
| Desktop | the icons on the desktop, on or off; the colour of the desktop: Mist, Sand, Sage, Lilac or Slate |
| Taskbar | one button for all windows of a program, or one for each window; the date beside the clock, or the time alone |
| About | the version of DuffOS, the processor, the memory, the disk, the screen, and how long the system has been running |

Everything takes effect at once and is kept for the next start. The one
exception is the size of the screen, which can only be set while the
computer starts: the page says what the size will be and offers **Restart
now**. With *Automatic*, DuffOS takes the size the screen names as its
own, if the firmware passes that on and it is not above 1920x1200;
without that knowledge, the largest size offered up to 1280x800. A size
that was chosen and is not offered (the disk was moved to another
computer, say) is passed over with a line in the log, and the page says
so.

With the keyboard: Up and Down choose the page, Tab goes to what is on
it, Space or Enter flips a switch or takes a size, Left and Right change
the colour.

**Task Manager**

![The Task Manager with a program that does not respond](docs/task-manager.png)

(The Command Prompt in the picture was made to stall on purpose, with a
command that only test builds have.)

Ctrl+Shift+Esc opens it from anywhere; it is also in the Menu and in the
menu of the taskbar. At the top: how busy the processor is, how much
memory is in use, and how many tasks there are. Below that the list, read
again every second: the open windows first, then the tasks of the system
itself (kernel, idle, desktop, usb), each with its state and its share of
the processor over the last second.

| To | Do this |
|----|---------|
| bring a window to the front | select its row and press Enter, or double-click it, or use **Switch to** |
| end a program | select its row and press Delete, or use **End task** |

*End task* tells the program to close at once. If its window holds work
that is not saved, the Task Manager asks first, because that work is lost.
A program that has left its keys and clicks waiting for three seconds is
shown as *Not responding*. One that has not ended three seconds after it
was told to is ended by force, and the log says so. The tasks of the
system cannot be ended.

**The files on the disk.** `Home` holds what belongs to the user, with
the folders `Documents` and `Pictures` and a few files to try things on.
`/readme.txt` and the texts in `/docs` (`desktop.txt`, `notepad.txt`,
`explorer.txt`, `shell.txt`) describe the system from the inside, and
`/samples` has files for the commands of the Command Prompt. The settings
are a small text file, `/System/settings.txt`, with lines like `screen
size = 1024x768`; it appears when a setting is changed for the first
time.

## The log

Before the desktop, DuffOS shows a full-screen text console with one line
for every step of the boot, in this format:

```
[  OK  ] Started storage driver (AHCI, 1 disk)
[FAILED] Storage driver — no SATA disk found
[ WARN ] Root file system — it was not unmounted cleanly; checking it
[ INFO ] Disk 0 partition 2: basic data partition "DuffOS", 86.0 MiB, first sector 83968
```

![The first screen of a boot log](docs/boot-log.png)

The log is real. A line is written by the code that performs the step,
after the step has finished, with what it actually found; there are no
delays and no prepared text. If a step fails, the line says so and why, and
the boot goes on if it can (for example without a disk) or stops with a
line that says what is missing.

Every line goes to three places:

1. the screen, as long as the text console owns it (during boot and again
   during shutdown);
2. the serial port COM1 (115200 baud, 8N1), where QEMU and VMware write it
   to a file;
3. a ring buffer of 128 KiB in the kernel, which `dmesg` prints.

A shutdown is logged the same way, in the opposite order, down to the line
that announces the power-off or the restart. This is the screen at the end
of a shutdown; its upper half is the end of the boot log:

![The end of a boot log followed by a complete shutdown log](docs/shutdown-log.png)

A fatal error (a Rust panic or a CPU exception in the kernel) stops the
machine with a full-screen report: the reason, the source location or the
faulting address, the task that was running, all registers and the return
addresses found on the stack. The same text goes to the serial port.
`build/duffos-kernel.map` translates the "kernel image + offset" addresses
of the report into function names.

![The panic screen](docs/panic.png)

The pictures were taken in QEMU. The panic was caused on purpose, with the
`crash` command that only test builds have.

## Architecture

### Workspace

```
kernel/              the kernel: the UEFI application that is the whole system
  src/boot/            firmware handoff (GOP, memory map, ACPI pointer, ExitBootServices)
  src/arch/            x86_64: GDT, IDT and interrupt stubs, APIC, I/O APIC, PIC, PIT, ports, CPUID
  src/mm/              physical frames, page tables, heap, task stacks, MMIO and DMA memory
  src/acpi/            finding and reading the ACPI tables and registers
  src/drivers/         serial, framebuffer, PCI, AHCI, the RAM disk of a live system, PS/2,
                       real-time clock, the list of disks
  src/drivers/usb/     the xHCI controller, the devices on its ports, keyboards and mice,
                       disks
  src/gui/             font, drawing, boot console; the desktop (window frames, taskbar,
                       menus, icons, pointer), windows and the small pictures the
                       taskbar shows of them, the look (colours and measures), icons,
                       the parts windows are built from (buttons, switches, scroll
                       bars, text fields, questions, the panel for choosing a file),
                       terminal
  src/task.rs          tasks, the scheduler, the processor time of every task
  src/time.rs          system tick, calibrated delays
  src/sync.rs          spin lock and mutex
  src/klog.rs          the kernel log
  src/input.rs         the input queue
  src/fs.rs            the file system service
  src/apps.rs          the program manager: starts programs and cleans up after them
  src/clipboard.rs     the clipboard
  src/notepad.rs       the Notepad program (window, menus, files)
  src/shell.rs         the command prompt program (window, keys, files)
  src/explorer.rs      the file explorer program (window, drawing, questions)
  src/settings_app.rs  the Settings program
  src/task_manager.rs  the Task Manager program
  src/settings.rs      the settings service: keeps the settings, reads and writes their file
  src/display.rs       what is known about the screen: its size, the sizes on offer
  src/power.rs         shutdown, power-off, restart
  src/panic.rs         the panic screen
  src/main.rs          the boot sequence
crates/kcore/        hardware-independent logic: ACPI and ATA parsers, scan codes,
                     mouse packets, heap allocator, frame bitmap, log ring, the
                     arithmetic of a disk kept in pieces; for USB the requests and
                     descriptors, the registers and structures of xHCI, keyboard and
                     mouse reports, SCSI commands; the size a screen names in its
                     EDID, the choice among the sizes on offer; the settings text
crates/fs/           block devices, GPT, the FAT32 driver
crates/shell/        the shell: parser, line editor, scroll-back and selection, commands
crates/explorer/     the file explorer: what it shows of a folder, sorting and searching,
                     sizes and dates in words, copying, moving and removing whole folders
crates/text/         editing text: the document behind Notepad and every text field
                     (caret, selection, undo and redo, finding)
xtask/               build tool: kernel build, disk image, ISO image, QEMU, VMware files,
                     release files, test scenarios
rootfs/              the files of the DuffOS volume
tests/scenarios/     scripted QEMU sessions
scripts/             wrappers around the build tool
packaging/           the texts and scripts that go into the release packages
.github/workflows/   CI and release
docs/                the pictures in this file
```

The five crates under `crates/` contain everything that can be written
without touching hardware. They are `no_std` libraries that also build for
the host, which is where their unit tests run. The kernel supplies what is
left: the hardware, and the glue between it and those crates.

### Tasks

The kernel is one address space, running in ring 0. Inside it there are
kernel tasks, each with its own stack, scheduled round robin with a time
slice of 10 ms (100 Hz timer); a task that waits does not use the CPU.

| Task | What it does |
|------|--------------|
| kernel | runs the boot sequence, then starts the programs that are asked for, cleans up after those that ended, ends by force those that were told to end and did not, waits for a shutdown request and runs the shutdown sequence |
| idle | halts the CPU when nothing else is ready |
| desktop | takes input events; moves the pointer; moves, resizes and orders the windows; shows the taskbar and the menus; composes the screen |
| notepad, file explorer, command prompt, settings, task manager | one task per open window: the program with its window |
| usb | on a machine with a USB controller: sets up devices that are plugged in, takes those that are pulled out of use, sets the lights of USB keyboards |

The programs are tasks of the kernel, not processes: there is no user
mode. They reach the rest of the system through a few narrow interfaces: a
window (a pixel surface and a queue of events), menus (a program says
which items it wants, the desktop shows them and reports the choice), the
clipboard, the file system service, the program manager (to open another
program, as the File Explorer does with a text file) and the power
request.

A program is started by a request to the program manager, from the menu
of the taskbar, from an icon on the desktop, from the `notepad` command or
from the File Explorer. The
program manager creates the window and the task, and writes a log line
(`Started notepad (window 3, opening /Home/Documents/Welcome.txt)`). A
program ends by returning from its function; the kernel task then takes
the window off the screen, frees the stack and the memory of the window,
and writes the matching line (`Stopped notepad (window 3)`). At most
twelve windows are open at once; a thirteenth is refused with a `[FAILED]`
line in the log and a notice above the taskbar that says to close one
first.

At every switch from one task to another the scheduler adds the time the
leaving task has run, by the time-stamp counter, to that task's total.
The Task Manager reads the totals once a second and shows the difference
as a share of the processor. Every window notes when its program last
took an event from its queue; a program that has left events waiting for
three seconds counts as not responding.

A program that the Task Manager told to end, and that has not ended after
three seconds, is taken off the scheduler by the kernel task: its window
goes, and its stack and the pixels of its window are freed. All programs
share one heap, so the memory it had asked for is not given back; the log
says so. A task is never stopped while it holds one of the system's locks
(every task counts the ones it holds): the kernel task waits up to ten
more seconds for the lock to be let go, then gives up with a `[FAILED]`
line and leaves the program as it is.

### Drivers and services

* **Serial**: COM1, 16550, polled, used for the log only.
* **Framebuffer**: the linear framebuffer the firmware's Graphics Output
  Protocol provides, 32 bits per pixel, mapped write-combining. Its size
  is chosen once, while the firmware's services are still there.
* **Screen size**: the firmware lists the sizes its graphics protocol
  offers, and passes on the EDID of the screen if it has one, from which
  the kernel reads the size the screen names as its own. The size set in
  Settings is read from `/System/settings.txt` through the firmware's file
  system protocol, because the kernel's own file system starts much later,
  when the graphics protocol is gone. The kernel takes the size from
  Settings if it is offered; else the screen's own size, if it is at most
  1920x1200, or the largest size offered that fits into both, of the same
  shape where there is one; else, where the screen says nothing about
  itself, the largest size offered up to 1280x800. One line of the log
  says which size was taken and why, and one how many sizes Settings has
  to offer.
* **PCI**: configuration mechanism #1, all buses scanned, one log line per
  device.
* **AHCI**: SATA disks, 48-bit LBA, DMA, one command at a time, polled,
  through a 64 KiB bounce buffer; cache flush and standby at shutdown;
  recovery of the port after a failed command, with a reset of the link
  to the disk after a command that got no answer within 10 seconds.
* **RAM disk**: the disk image of a live system, in the memory the firmware
  read it into (see [The ISO image](#the-iso-image)). It is a disk like any
  other to everything above it; stopping it at shutdown does nothing, and
  the log says that its contents are not kept.
* **PS/2**: the 8042 controller, keyboard (scan code set 2 translated to
  set 1, US layout, Caps Lock, Num Lock, keypad) and mouse (the left and
  the right button, the wheel; the middle button is reported and has no
  use).
* **USB controller (xHCI)**: the controller is taken over from the
  firmware, reset and set up from nothing. It is driven without interrupts:
  the system tick looks at its event ring a hundred times a second, and a
  task that waits for a command or a transfer looks as often as it can.
  One command at a time, and one transfer at a time per endpoint. Every
  port of the controller with a device on it is reset, the device gets an
  address, and its descriptors say what it is; the log names each device
  with its vendor and product IDs, its speed and what it is used for. A
  port that changes while the system runs is dealt with by the USB task.
  After a transfer that failed or got no answer, the endpoint is stopped,
  reset and started again, and a device that had refused a transfer is
  told so. Hubs are reported and not used.
* **USB keyboards and mice**: the boot protocol of the HID class, which
  keyboards and mice offer for the sake of firmware: reports of a fixed
  layout, so that none has to be described by the device. The reports
  become the same events the PS/2 drivers produce and go into the same
  queue: US layout, Caps Lock, Num Lock, keypad; the buttons, and the
  wheel where a mouse adds it to its report as a fourth byte, as most do.
  A USB keyboard does not repeat a held key, so the driver does (after
  500 ms, then eleven times a second, as PS/2 keyboards start out), and
  it sets the lights of the lock keys.
* **USB disks**: the mass-storage class with the bulk-only transport and
  SCSI commands: INQUIRY, TEST UNIT READY, READ CAPACITY, READ and WRITE
  (the 10-byte forms, the 16-byte forms beyond 2 TiB), SYNCHRONIZE CACHE
  and START STOP UNIT at shutdown, REQUEST SENSE after a command that
  failed. One command at a time, through a 64 KiB bounce buffer, as in
  the AHCI driver. A command without an answer within 10 seconds is given
  up, and the device is reset with the reset of the transport. A disk
  whose device is pulled out fails every request from then on, with that
  reason.
* **The list of disks**: the RAM disk of a live system first, then the
  SATA disks in the order of their ports, then the USB disks in the order
  of theirs. The root file system is on the first disk of that list with
  a partition named `DuffOS`; others that have one are named in the log
  as not used.
* **ACPI**: the tables only (RSDP, XSDT or RSDT, MADT, FADT); no AML
  interpreter. The sleep type for power-off is read from the `\_S5` package
  in the DSDT by pattern, the way small kernels commonly do.
* **Interrupts and time**: local APIC and I/O APIC; the legacy PICs are
  masked. The local APIC is used in the mode the firmware left it in,
  xAPIC (mapped registers) or x2APIC (model-specific registers). Its timer
  is calibrated against the PIT, or against the ACPI PM timer on a machine
  without a working PIT, and ticks at 100 Hz; the time-stamp counter gives
  short delays.
* **File system**: the FAT32 driver of `crates/fs` on the partition named
  `DuffOS`. Every change is ordered so that an interruption at any point
  leaves a consistent volume that at worst has lost clusters; a volume that
  was not unmounted cleanly, or whose disk failed a request, is checked at
  the next boot and the clusters are given back. A volume with damaged
  structures is not mounted at all.
* **Windows**: a window is a pixel surface (its client area) owned by its
  program, and a queue of at most 64 events: keys, mouse presses, moves
  and releases with the count of clicks, the wheel, a new size, focus
  gained and lost, a menu choice, the request to close. The program draws
  whenever it likes and says which part changed. When the user changes
  the size, the desktop gives the window a new surface and the program
  draws it again.
* **Window manager** (part of the desktop task): the frame around each
  client area, with the title bar and its three buttons; the order of the
  windows from back to front; focus; moving, resizing from the eight edges
  and corners, maximizing, minimizing; Alt+Tab and Alt+F4. A new window is
  placed a step down and to the right of the one before it.
* **Taskbar**: the list of programs, a button per program (or per window,
  by a setting), the clock (read from the real-time clock, which is taken
  as local time), and the short notices of the desktop, which appear above
  it. For a button that stands for several windows the desktop makes a
  small picture of each window from the window's own pixels, every pixel
  of the picture being the mean of up to sixteen of the window's, and
  makes the pictures again once a second while they are shown.
* **Icons on the desktop**: six fixed ones, drawn by the desktop behind
  the windows, in columns from the top right corner.
* **Settings**: a service that holds the settings in use, reads
  `/System/settings.txt` at boot and writes it at every change. The
  desktop is told of a change and applies it at once.
* **Menus**: every menu on the screen (the list of programs, the menus of
  the right mouse button, the menu bar of Notepad) is shown by the
  desktop. A program only names the items; the desktop follows the pointer
  and the keys and sends the choice back as an event. That is why they all
  look and behave the same and can reach beyond the edge of their window.
* **Clipboard**: one for the whole system. It holds either text or the
  names of files and folders that were copied or cut, never both.
* **Program manager**: starts a program in a new window on request,
  cleans up after it has ended, and ends one the user wants ended (see
  [Tasks](#tasks)).
* **Composition**: the desktop draws the background, the windows with
  their shadows, the taskbar, the menus and the pointer into a copy of the
  screen in ordinary memory, and copies the rectangles that changed to the
  framebuffer, so nothing is ever seen half drawn. While a window is moved
  or resized only what the movement uncovered and covered is drawn again.
* **Drawing**: everything is drawn by the CPU with whole numbers: text
  from a font whose characters come as 8-bit coverage values, which gives
  smooth edges on any background; rounded rectangles, soft shadows and the
  icons (described by a few lines, circles and rounded rectangles, and
  turned into pixels once at start-up) with edges smoothed by sampling
  each pixel at several points. One file, `gui/theme.rs`, holds all
  colours and measures.

### Unsafe code

`unsafe` is confined to the modules that talk to the CPU or to memory the
compiler knows nothing about: `arch/` (ports, control registers, descriptor
tables, interrupt entry), `mm/` (page tables, heap growth, MMIO and DMA
windows), `boot/` (UEFI calls), the task switch, the lock primitives, the
framebuffer writes, the RAM disk (copying to and from the memory of the
live image), and the heap allocator in `crates/kcore`. Each block has
a `SAFETY` comment, and each module offers a safe interface: drivers such as
AHCI, xHCI or PS/2 are written against `MmioRegion`, `DmaBuffer` and `Port`
and contain almost no `unsafe` themselves. The whole of the USB code has
one `unsafe` block, the one that maps the registers of a controller; the
rings, the contexts and the data it shares with the controller lie in
`DmaBuffer`s. Assembly appears in six files:
`arch/port.rs` (port input and output), `arch/cpu.rs` (flags, control
registers, model-specific registers, CPUID, halting), `arch/gdt.rs` (loading
the GDT and the task register), `arch/interrupts.rs` (the interrupt entry
stubs, loading the IDT), `task.rs` (the task switch) and `panic.rs`
(capturing the registers for the report).

## Memory layout

Virtual address space. The kernel keeps the paging mode the firmware chose,
which has been 4-level paging on every machine so far (see
[Real hardware](#real-hardware) about 5-level paging):

```
0x0000_0000_0000_0000   page 0, never mapped (null pointers fault)
0x0000_0000_0000_1000   identity map: virtual address = physical address
        ...             all RAM and at least the first 4 GiB, in 2 MiB pages;
                        the kernel image is in here, wherever the firmware
                        loaded it, remapped in 4 KiB pages so that code is
                        read-only and data is not executable;
                        device registers (APIC, AHCI, xHCI) and the
                        framebuffer are in here too, the framebuffer
                        write-combining
0xFFFF_8000_0000_0000   kernel heap; 1 MiB at first, grows in steps of 1 MiB
0xFFFF_9000_0000_0000   task stacks; 128 KiB each, each above an unmapped
                        guard page
```

Physical memory:

* The frame allocator manages what the firmware reports as free
  conventional memory, with a bitmap of one bit per 4 KiB frame. Frames
  below 1 MiB are never handed out.
* Memory the firmware used for its boot services is left alone, not
  reclaimed. That costs about 50 MiB under OVMF and keeps the kernel clear
  of firmware bugs in that area.
* The disk image of a live system (42 MiB, see
  [The ISO image](#the-iso-image)) lies in memory the firmware set aside
  for the kernel at its request, in 42 pieces of 1 MiB wherever the
  firmware had room. The frame allocator never hands that memory out; the
  RAM disk driver is its only user.
* The firmware's runtime services stay mapped, because resetting through
  the firmware is one of the fallbacks of the shutdown code.
* The kernel image is about 730 KiB. After boot on a machine with 512 MiB,
  about 456 MiB are free.

The kernel is built without floating-point and vector instructions, so a
task switch saves only the callee-saved general purpose registers.

## Boot sequence

The firmware loads `\EFI\BOOT\BOOTX64.EFI` from the EFI system partition of
the disk, or from the boot volume of the ISO image. That file is the kernel.
In order, each step with its own log line:

1. **Serial port**: COM1 is set up first, so that everything after it can
   be logged.
2. **Firmware handoff**: firmware vendor and version; where the kernel image
   was loaded; the size of the screen that was chosen in Settings, if the
   volume holds one; the framebuffer from the Graphics Output Protocol,
   switched to the size that was chosen or that suits the screen, with a
   line that says why it is this size and one that says how many sizes
   there are to choose from; the boot console on that framebuffer; the
   ACPI root pointer; the live image, read from the boot volume if it
   carries one; then `ExitBootServices` and the final memory map.
3. **CPU**: vendor, model, the features the kernel cares about; GDT and TSS
   with separate stacks for double faults, NMIs and machine checks; IDT
   with all 256 vectors; exception handlers, tested with a breakpoint.
4. **Memory**: the kernel's own image sections; the physical memory manager;
   new page tables and the switch to them; the heap, tested by allocating,
   growing and freeing.
5. **Platform**: ACPI tables (one line each), MADT, FADT, the soft-off
   state; legacy PICs masked; local APIC and I/O APIC; interrupt routing;
   timer calibration; the 100 Hz tick, with a check that ticks arrive; the
   real-time clock.
6. **Scheduler**: started and tested (a busy task must be preempted).
7. **PCI**: every device, one line each.
8. **USB**: every xHCI controller is taken over, reset and started (a line
   with its version, ports and device slots); every port with a device,
   with the name, the vendor and product IDs and the speed of the device
   and what it will be used as; then a line with the totals. A machine
   without such a controller gets one line that says so.
9. **Storage**: the RAM disk of a live system, if there is a live image;
   the AHCI controller, every port with a device, the SATA disks; the USB
   disks.
10. **File system**: the partition table of every disk, every partition,
    the mount of the first partition named `DuffOS`; a check and repair if
    the volume was not unmounted cleanly; the file system service; the
    folders `Home`, `Home/Documents` and `Home/Pictures`, which are made
    if a volume lacks them; the settings service, with the number of
    values it found in `/System/settings.txt`.
11. **Input**: the USB keyboards and mice, and the USB task that watches
    the ports from here on; the PS/2 controller, its keyboard, its mouse;
    the input queue.
12. **Desktop**, part by part: the pictures of all icons are drawn; the
    clipboard; the program manager; the first two programs, a File
    Explorer and a Command Prompt, each with the number of its window; the
    window manager; the taskbar; the icons on the desktop; then the
    desktop takes the screen over from the boot console.

The screen's and the desktop's part of a boot log, on a system whose
settings were never changed:

```
[ INFO ] No settings are stored yet; the size of the screen is up to the system
[  OK  ] Configured GOP framebuffer (1280x800, 32 bpp BGRX, 30 modes offered)
[ INFO ] Screen size 1280x800: the largest size offered up to 1280x800 (the firmware passes on no EDID of the screen)
[ INFO ] 30 screen sizes can be chosen in Settings for the next start, from 640x480 to 2560x1600
...
[  OK  ] Home folders are in place (/Home, /Home/Documents, /Home/Pictures; 0 of them new)
[  OK  ] Started settings service (nothing is stored yet; the defaults are in use)
...
[  OK  ] Drew the icons of the desktop (73 pictures of 16, 20 and 32 pixels)
[  OK  ] Started clipboard (empty)
[  OK  ] Started program manager (Notepad, File Explorer, Command Prompt, Settings, Task Manager; up to 12 windows)
[  OK  ] Started file explorer (window 1, opening /Home)
[  OK  ] Started command prompt (window 2)
[ INFO ] The command prompt shows 80x25 characters
[  OK  ] Started window manager (2 windows on 1280x756 pixels)
[  OK  ] Started taskbar (list of programs, 2 buttons for 2 windows, one button for all windows of a program, clock)
[  OK  ] Started desktop icons (Computer, Home, Documents, Notepad, Command Prompt, Settings)
[  OK  ] Started desktop (1280x800, 2 windows)
```

After a size was chosen in Settings, the first lines read:

```
[  OK  ] Read the screen size chosen in Settings (1024x768, from /System/settings.txt)
[  OK  ] Configured GOP framebuffer (1024x768, 32 bpp BGRX, 30 modes offered)
[ INFO ] Screen size 1024x768: chosen in Settings (the firmware passes on no EDID of the screen)
```

The log goes on while the system runs: every program that is opened or
closed later gets its line (`Started notepad (window 3, opening
/Home/Documents/Welcome.txt)`, `Stopped notepad (window 3)`), and so does
one that could not be opened, a setting that was changed (`Changed
settings (desktop colour = Sage; saved to /System/settings.txt)`), and a
program that was ended from the Task Manager (`Ending command prompt
(window 2) at the request of the user; it has 3 seconds to end by
itself`). `dmesg` shows them.

A complete log of a boot is in `build/serial.log` after any run.

Steps that are not essential may fail: without a disk the system comes up
and the command prompt says that no file system is mounted; without a
keyboard the desktop comes up and the log says that nothing can be typed;
without a framebuffer everything up to the desktop runs, with the log on
the serial port. The same holds for USB: a controller that cannot be
started, a port that cannot be reset and a device that does not answer or
refuses a request each get a `[FAILED]` line with the reason, and the boot
goes on with what is left. A missing PS/2 controller is not a failure on a
machine whose keyboard and mouse are USB devices; the log then says so in
an `[ INFO ]` line.

This is the part of a boot log that USB adds, on a machine with a USB
disk, a USB keyboard and a USB mouse:

```
[  OK  ] Initialized USB controller at 00:02.0 (xHCI 1.0, 8 ports, 64 of 64 device slots, 64-bit addresses, 32-byte contexts)
[  OK  ] Detected USB device on port 1: QEMU USB HARDDRIVE [46f4:0001], SuperSpeed, mass storage
[  OK  ] Detected USB device on port 6: QEMU USB Keyboard [0627:0001], full-speed, keyboard
[  OK  ] Detected USB device on port 7: QEMU USB Mouse [0627:0001], full-speed, mouse
[  OK  ] Enumerated USB devices (3 connected, 3 in use, 8 ports)
[  OK  ] Detected USB disk on port 1 as disk 0 (QEMU QEMU HARDDISK, 128.0 MiB, 262144 sectors)
[  OK  ] Started storage driver (USB, 1 disk)
[  OK  ] Started USB keyboard driver for the device on port 6 (boot protocol, US layout)
[  OK  ] Started USB mouse driver for the device on port 7 (boot protocol, US layout)
[  OK  ] Started USB task (watches the ports for devices that are plugged in or removed)
[ INFO ] No PS/2 controller found; keyboard and mouse have to be USB devices
```

A port is named by its number at the controller, which is not always the
number printed next to a socket: a USB 3 socket is two ports to the
controller, one for SuperSpeed devices and one for all others. With more
than one controller the names become `0.3` and `1.3`: the first number
counts the controllers in the order of the PCI scan, from zero.

## Shutdown sequence

"Shut down" and "Restart" in the menu of the taskbar, and `shutdown` and
`reboot` at the command prompt, ask the kernel task to shut down. It
undoes the boot in reverse, with a log line per step:

1. every program that holds work that is not saved is brought to the
   front and asks what to do with it: *Save*, *Don't save* or *Cancel*.
   *Cancel* calls the shutdown off, with a line that says so, and the
   desktop goes on as if nothing had been asked;
2. the programs are told to end, the one started last first, and are
   waited for (10 seconds at most; one that does not react is reported
   and left behind); then the program manager, the clipboard (with what
   it held), the icons of the desktop, the taskbar, the window manager,
   the desktop and the settings service (with the number of changes since
   boot) stop, and the text console takes the screen back, showing the
   whole log, traced as before;
3. input: the queue, the USB and PS/2 keyboard and mouse drivers, the PS/2
   controller's interrupts;
4. the file system service; cached data is written; the volume is unmounted
   and marked clean;
5. the disks: write cache flushed, and before a power-off a SATA disk is
   put on standby and a USB disk is told that it will not be used any more
   (for the RAM disk of a live system there is nothing to do, and the line
   says that its contents are not kept); the storage driver;
6. USB: the USB task ends, and every controller is stopped, so that it
   does not go on writing into memory that whatever runs next (after a
   restart, the firmware) uses for something else;
7. the scheduler, the timer, all interrupt lines;
8. power-off or restart.

The start of a shutdown log, here with a Notepad whose text was not
saved and a user who chose *Save*:

```
[ INFO ] Power-off requested; shutting down
[ INFO ] Notepad (window 3) holds unsaved work; asking the user what to do with it
[  OK  ] Stopped notepad (window 3)
[  OK  ] Stopped command prompt (window 2)
[  OK  ] Stopped file explorer (window 1)
[  OK  ] Stopped program manager (3 programs were started since boot)
[  OK  ] Stopped clipboard (it was empty)
[  OK  ] Stopped desktop icons
[  OK  ] Stopped taskbar
[  OK  ] Stopped window manager (3 windows were opened since boot)
[  OK  ] Stopped desktop
[  OK  ] Stopped settings service (nothing was changed since boot)
[  OK  ] Returned the screen to the system console
[  OK  ] Stopped input subsystem
```

Power-off tries, in order: the ACPI sleep state S5 (enabling ACPI mode
first where the firmware has not done so); the firmware's `ResetSystem`
call; and if neither works, a line that says the machine has to be switched
off by hand. A restart tries: the ACPI reset register; the keyboard
controller's reset line; the firmware's `ResetSystem`; a triple fault.
Each attempt is logged before it is made.

## Design decisions

Where the task left a choice, the simplest option that meets it was taken.

* **UEFI, and the kernel as the UEFI application.** UEFI gives a 64-bit
  environment with paging on, a linear framebuffer without any video
  driver, the memory map and the ACPI pointer, and it is what VMware and
  current PCs provide. Making the kernel itself the `BOOTX64.EFI` file
  removes the boot loader, its protocol and a second build target: the
  whole boot path is one program, and the first log line is printed by the
  code that later runs the desktop. The price is that the kernel runs at
  whatever physical address the firmware loads it to, inside the identity
  map, which a relocatable PE image handles by itself.
* **Identity mapping.** Physical memory is mapped at its own addresses.
  Page tables, ACPI tables and device registers can be reached without a
  translation step, and the kernel can keep running where the firmware put
  it. Only the heap and the stacks live at high addresses, because they
  need to grow and need guard pages.
* **No user mode.** The task asks for a desktop with a few fixed programs
  and explicitly for no third-party programs. The programs therefore are
  tasks of the kernel. That removes system calls, address space switching
  and an executable loader. Their logic lives in separate crates with
  narrow interfaces, so the boundary is in the source code even though the
  CPU does not enforce it.
* **AHCI as the storage driver.** It is what VMware offers as "SATA", what
  QEMU's `q35` machine has built in, and what nearly every PC of the last
  fifteen years has. It is driven by polling, one command at a time: with a
  single CPU and a few programs there is nothing to gain from interrupts and
  command queuing, and a lot less to get wrong.
* **Own FAT32 driver.** The file system is at the heart of all programs, so
  it is written here rather than taken from a crate, with long file names
  and an explicit ordering of writes. The existing `fatfs` crate is used on
  the host only, as an independent implementation to build the image and to
  test the driver against.
* **The live system is a disk image in memory.** An ISO image was asked
  for as a release file. Reading it from the kernel would have taken a
  driver for optical drives (ATAPI) and an ISO 9660 reader, for a medium
  that cannot be written to, and it still would not have worked from a USB
  stick. Instead the firmware, which has to read the medium anyway to start
  the kernel, also reads one file from it into memory, and a RAM disk of
  about a hundred lines stands in for the disk. The partition table code,
  the FAT32 driver and the programs run unchanged, the kernel file is the
  same for the disk and for the ISO, and the files can be changed. The
  price is memory, 42 MiB of it, and that changes do not last.
* **The ISO image is written by the build tool.** ISO 9660 with an El
  Torito boot entry for UEFI is a few hundred lines when there are three
  files and no directories; writing it here keeps the build free of an
  external program that Windows does not have.
* **PS/2 input first, USB next to it.** VMware and QEMU emulate PS/2, and
  it needs a few hundred lines. The input queue between the drivers and the
  desktop does not know where events come from, so the USB keyboard and
  mouse drivers were added later without touching anything above it. Both
  kinds work at the same time; nothing chooses between them.
* **USB: xHCI only.** It is the controller of every PC since about 2013,
  and the only one current chipsets still have; all sockets of such a
  machine, USB 2 ones included, belong to it. The older controllers (UHCI,
  OHCI, EHCI) would be three more drivers for machines that mostly have
  PS/2 ports and SATA anyway. Such a controller is named in the log as not
  used.
* **USB without interrupts.** The controller keeps a ring of events; the
  driver reads it from the 100 Hz tick and from every wait. That is what
  the AHCI driver does too, and it avoids interrupt routing through MSI,
  which the kernel does not have. It adds at most 10 ms to the time a key
  press takes to arrive.
  The tick only moves reports into the input queue; everything that takes
  time (resetting ports, setting devices up, recovering endpoints, the
  lights of a keyboard) happens in tasks.
* **No hubs.** Only the sockets of the computer itself are used. A hub
  needs a driver of its own and a second way of resetting and addressing
  devices; a stick, a keyboard and a mouse fit into the sockets of nearly
  every PC. A hub is reported with a warning, because what hangs behind it
  silently does not work. On some machines an internal hub sits between
  the controller and certain sockets; the devices there are not reached.
* **The boot protocol for keyboards and mice.** Every USB keyboard and
  nearly every mouse can be switched to it, and it needs no parser for
  report descriptors. It gives a mouse three buttons and, with most mice,
  the wheel, which is all the desktop uses. A device that offers only the
  full protocol (QEMU's tablet, for example) is named and not used.
* **USB disks only at start-up.** The root file system is chosen once, in
  the boot sequence. A stick plugged in later is set up, named in the log
  and left alone: there is one volume and nothing to do with a second
  disk. Keyboards and mice, on the other hand, are taken into use whenever
  they are plugged in, since that is what one does when the keyboard turns
  out to be in a socket that does not work.
* **Which disk is the root.** The first disk with a partition named
  `DuffOS`, in the order RAM disk, SATA, USB (see "Drivers and services").
  SATA comes before USB so that a stick left in a socket does not take the
  place of the disk a system is installed on. To start from the stick on
  such a machine, the firmware's boot menu is not enough: the kernel on
  the stick would mount the SATA disk's volume. That case is reported
  (`Disk 1 partition 2 is not used: disk 0 already provides the root file
  system`), not solved.
* **ACPI without AML.** Power-off needs one value from the DSDT. It is
  found by pattern instead of by an interpreter, with the firmware's
  `ResetSystem` as a fallback where that fails.
* **One CPU.** Further processors are counted and left halted, as the
  firmware left them.
* **Window placement.** The two windows the desktop starts with stand
  side by side where the screen has the room, and overlap otherwise, with
  the File Explorer behind. Every further window is placed a step down
  and to the right of the last one, and is made smaller if the screen is.
  The smallest screen the desktop is meant for is 640x480.

The desktop of phase 2 (windows, taskbar, mouse, Notepad, the new File
Explorer) left more to decide. Again the simplest option that matches what
was asked for was taken:

* **Twelve windows at most.** Every window owns the pixels of its client
  area, and every program is a task with a stack. A fixed limit keeps
  both bounded and gives the taskbar a number of buttons it can show; a
  thirteenth window is refused with a notice.
* **Questions and the choice of a file are panels inside the window**, not
  windows of their own. A question belongs to one window, which waits for
  the answer while every other window goes on working. That needs no rule
  for windows that block other windows.
* **Menus are drawn by the desktop**, not by the programs, so that every
  menu looks and behaves the same and can reach beyond its window. An
  item is chosen when the button goes down on it.
* **Alt+Tab without a panel.** It brings the window that was in front
  before straight to the front; with Alt held down, further presses go
  further back. There is no list of windows to look at meanwhile: the
  taskbar shows the same thing.
* **A maximized window fills the screen above the taskbar.** The taskbar
  stays visible and usable.
* **One font, in one size.** A fixed-width font with smooth edges, regular
  and bold. Text layout stays grid arithmetic in the whole system, in the
  terminal as in a menu, and the kernel needs no font file format and no
  floating-point numbers.
* **The places.** *Home* is the folder `/Home`, *Documents* and *Pictures*
  are folders in it, *Computer* is the whole disk (`/`). The three folders
  are made at boot if they are missing, so the places always lead
  somewhere. There are no user accounts, so there is one Home.
* **One selected item at a time** in the File Explorer. Copying or
  deleting several things at once means doing it to the folder they are
  in, or one after the other.
* **Searching looks at the folder that is shown**, not at the folders
  inside it: it is a filter on the list, which is what the box says
  ("Search this folder").
* **Deleting is final.** A recycle bin is not on the list; the question
  before every deletion says that the thing cannot be brought back, and
  for a folder how much is in it.
* **Pasting never replaces anything.** A copy that would get a name that
  is taken gets " - copy" added to its name; a thing that is moved to
  where its name is taken is not moved, and the window says why.
* **What counts as a text file** is decided by what is in it, not by its
  name: the beginning must be valid UTF-8 without zero bytes. Such a file
  opens in Notepad on a double click, whatever it is called; everything
  else gets the message that it cannot be opened yet.
* **Notepad opens files of up to 1 MB.** A text is kept in memory as a
  whole, with its history of changes; a limit keeps a wrong click on a
  huge file from using up the kernel's memory. Larger files and files
  that are not text get a sentence that says so.
* **Ctrl+C at the Command Prompt** copies when text is selected, and
  cancels the line or stops the running command when nothing is, so both
  habits keep working. A double click there selects everything between
  two blanks, which takes a whole path at once.
* **The File Explorer follows changes by asking.** The file system service
  counts the calls that may have changed something; a window compares
  that number twice a second and reads its folder again when it moved. No
  program has to tell another one anything.
* **The clock shows what the real-time clock says**, taken as local time.
  There are no time zones and no way to set it; QEMU is started with
  `-rtc base=localtime` so that file dates and the clock agree with the
  host.
* **Cluster size of the image.** 512 bytes, because a FAT32 volume needs at
  least 65525 clusters and the image should stay small.
* **Fatal errors stay fatal.** A panic or an exception in the kernel halts
  the machine with a report instead of trying to carry on in an unknown
  state. That includes running out of kernel memory.

Phase 3 (a Task Manager, one taskbar button per program, a screen size
that follows the screen, Settings, icons on the desktop) was asked for in
five lines, so most of it was a choice:

* **Another screen size needs a restart.** Only the firmware can change
  the size, and it is gone once the kernel has taken the machine over; a
  video driver of DuffOS's own would be one per graphics chip. So the size
  is decided at boot, and Settings says what it will be after a restart
  and offers to restart.
* **Automatic means the screen's own size, within reason.** Text has one
  size, 8 by 16 pixels, and gets hard to read on anything finer than
  1920x1200. A screen with more pixels than that gets the largest size of
  its shape below that limit, unless a size is chosen in Settings. Where
  the firmware passes on nothing about the screen, the rule of the first
  versions stays: the largest size offered up to 1280x800.
* **The settings are one small text file**, `/System/settings.txt`, with
  lines like `screen size = 1024x768`, so that it can be read and repaired
  with Notepad or `echo`. A line that says nothing is counted and passed
  over. The file is written when a setting is changed for the first time;
  an untouched volume has no `System` folder.
* **What Settings offers** is what the other four things made adjustable
  (the size of the screen, the buttons of the taskbar, the icons on the
  desktop), and two small things that came with them: the colour of the
  desktop, five calm ones to choose from, and the date beside the clock.
  There are still no wallpapers and no themes.
* **One button per program**, as in the picture that came with the
  request: a button for several windows shows their number and opens a
  panel with a small picture of each. The pictures are what the windows
  show at that moment. The panel opens on a click and when the pointer
  rests on the button; only after a click does it take the keyboard.
* **Settings and Task Manager have one window each.** There is one set of
  settings and one list of tasks; opening either again brings its window
  to the front.
* **Processor time is measured, memory is not.** The time a task has run
  costs one reading of the time-stamp counter per task switch. Memory is
  one heap for the whole kernel, and nothing records which program asked
  for what; the Task Manager shows the total.
* **Ending a program by force** is the one place where a task is stopped
  from outside. It is done only to a task that holds no lock, since a lock
  that is never let go would stop everything else that needs it, and what
  the program had allocated stays allocated. Both are said in the log
  rather than hidden.
* **The icons on the desktop are fixed**: six of them, in two columns at
  the right edge, where the two windows of the start leave room on a
  screen of 1280x800. They cannot be moved, added or removed, only hidden
  all at once. The desktop is not a folder, so files cannot be put on it.

## Dependencies

The kernel has two dependencies outside this repository:

| Crate | Used for | Why not written here |
|-------|----------|----------------------|
| [`uefi`](https://crates.io/crates/uefi) (without default features) | the calls to the firmware before `ExitBootServices`: Graphics Output Protocol, loaded image, configuration tables, memory map, and `ResetSystem` afterwards | the UEFI structures and calling conventions are a large, exactly specified interface; a maintained binding is safer than a private copy of it, and it is used during a few milliseconds of the boot only |
| [`noto-sans-mono-bitmap`](https://crates.io/crates/noto-sans-mono-bitmap) | the font: pre-rendered bitmaps of the printable ASCII characters, 16 pixels high | a font is data, not code; drawing 95 glyphs by hand adds nothing |

Both are `no_std` and bring no further run-time code into the kernel
(`uefi` pulls in a few small helper crates for its types).

The build tool and the tests use one more, on the host only:

| Crate | Used for |
|-------|----------|
| [`fatfs`](https://crates.io/crates/fatfs) | formatting and filling the FAT32 file systems of the disk image and of the ISO image; reading the disk image back in test scenarios; cross-checking the kernel's FAT32 driver in its tests |

`fatfs` 0.3.6, the newest release, writes the start of a folder in a way
that every reader at hand accepts and `fsck.vfat` reports as damage: the
entries `.` and `..` each get a long-name entry and so are not the first
two, and `..` names the root folder by its real cluster number instead of
0. The build tool puts that right in every folder after `fatfs` has written
a volume (`xtask/src/fatfix.rs`), and the CI has `fsck.vfat` check the
result. Folders that DuffOS makes itself never had the flaw.

Everything else is written here: memory management, interrupt handling, the
scheduler, the drivers, the FAT32 and GPT code, the ACPI parsers, the
window system, the shell and the explorer; in the build tool, the partition
tables, the ISO 9660 image and the VMware files. USB support brought no
dependency with it: the xHCI driver, the handling of devices, the keyboard
and mouse drivers and the mass-storage driver with its SCSI commands are
written here, from the specifications.

The CI uses nothing but GitHub's own actions (`checkout`, `cache`,
`upload-artifact`, `download-artifact`) and programs of the runner: QEMU,
OVMF, `zip`, and `fsck.vfat` for a second opinion on the file systems.

## Real hardware

DuffOS has **not been run on a physical machine**: none can be reached from
where it is written, and no USB stick can be written there. Everything
below about PCs is what the code was written for, not what was seen. The
hardware layer was written so that it can run on one:

* Nothing in the kernel is specific to VMware or QEMU. Devices are found
  through ACPI and PCI, not assumed; the AHCI and xHCI drivers follow their
  specifications rather than one controller; timer frequencies are measured.
* It boots through UEFI from a GPT disk, powers off and restarts through
  ACPI with fallbacks, and copes with more than 4 GiB of RAM, with further
  processors and with missing legacy devices (no PIT, no PS/2 controller).
* The disk, the keyboard and the mouse can all be USB devices, which is
  what a PC without PS/2 ports that is started from a USB stick needs.

### What a machine needs

* A 64-bit x86 processor, 128 MiB of memory or more, and UEFI firmware
  that starts the stick or disk in UEFI mode (not "legacy" or "CSM"), with
  Secure Boot off (the kernel is not signed) and a display the firmware
  drives through the Graphics Output Protocol.
* The system, in one of three places:
  * a **USB stick** that `build/duffos.img` was written to (see below);
    DuffOS then keeps its files on the stick;
  * a **SATA disk** on a controller in AHCI mode that the image was
    written to;
  * **memory**: the ISO image on a CD, or written to a USB stick as it is.
    The firmware reads the file system into memory, and what is changed
    is lost at a restart.
* A **keyboard and a mouse**, USB or PS/2, in any combination. USB ones
  have to offer the boot protocol, which every keyboard and nearly every
  mouse does. The keyboard of a laptop usually is a PS/2 device and needs
  nothing; its touchpad often is not a mouse of either kind, and a USB
  mouse is needed then.
* For anything USB, an **xHCI controller**, the one behind USB 3 sockets,
  which PCs have had since about 2013. Stick, keyboard and mouse go
  **directly into sockets of the computer**: not into a hub, a docking
  station, or the sockets of a monitor or a keyboard. Where a socket is
  wired through a hub inside the computer, the log has a line that warns
  about the hub, and another socket has to be tried.

Settings of the firmware that can matter: Secure Boot off; SATA mode
"AHCI" (not "RAID") for a SATA disk; and on Intel boards from about 2012
to 2014 the setting "xHCI Mode", which has to be "Enabled". With "Auto" or
"Smart Auto" such a board gives its sockets to the older EHCI controller
until an operating system moves them over, and DuffOS has no code for that
one chipset.

### Writing the image to a USB stick

The image is written to the stick as it is, from its first sector on, the
way an installer image is. **Everything on the stick is lost.** A stick of
128 MiB is enough; on a larger one the rest stays unused.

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

The ISO image of a release is written the same way, for a system that
keeps nothing. These are the usual ways of writing a raw image; none of
them was run for DuffOS, because no stick could be written. What was run
instead: the same image as the contents of an emulated USB stick in QEMU,
also of a stick that is larger than the image, started by the firmware and
used by DuffOS for its files (see [Testing](#testing)).

Then put the stick into a socket of the computer itself, open the boot
menu of the firmware (often F12, F11, F8 or Esc right after power-on) and
choose the stick, in its "UEFI" entry if there are two. A short list for
the first try, and what to note down if something fails, is in
[TESTING.md](TESTING.md#6-a-first-try-on-a-pc).

One case is known not to work: a computer whose SATA disk already holds
DuffOS, started from a stick. The kernel on the stick then uses the volume
on the SATA disk (see "Which disk is the root" in
[Design decisions](#design-decisions)), and the log says so.

### Code that has only met an emulator, or nothing at all

Some code exists only for machines that differ from the two virtual ones.
How far each part could be run:

| Code | State |
|------|-------|
| Local APIC in x2APIC mode | run in QEMU with a test build that switches to that mode itself, since neither firmware hands the processor over in it |
| Timer calibration against the ACPI PM timer | run in QEMU on a machine without a PIT |
| Restart and power-off fallbacks (keyboard controller, firmware, triple fault, enabling ACPI mode) | run in QEMU with a test build that skips the earlier methods; partly in VMware (see [Testing](#testing)) |
| ACPI 1.0 root table (RSDT instead of XSDT) | parser tested on the build machine; never met on a machine |
| 5-level paging | written, **never run**: the page table code takes the number of levels from the CPU, but no firmware at hand turns 5-level paging on |
| Screens with red-green-blue or bit-mask pixel layouts | written, **never run**: both firmwares offer blue-green-red |
| The screen's own size, read from its EDID through the firmware | the reading of an EDID and the choice by it are tested on the build machine; on a machine **never run**: neither firmware passes an EDID on, so both get the size for a screen that says nothing |
| The size from Settings, read through the firmware's file system before the kernel has one of its own | run in QEMU and in VMware, from a SATA disk; in QEMU also where no settings exist, where the size is not offered and where the file says nothing. From a USB disk only as far as finding that no settings are stored |
| xHCI: SuperSpeed, high-speed and full-speed devices; a controller with USB 2 ports only; two controllers; devices plugged in and pulled out; a request that is refused; a disk that fails, stops answering or disappears | run in QEMU; the controller, a disk and a keyboard also in VMware, whose controller and devices are another implementation (see [Testing](#testing)) |
| xHCI: taking the controller away from firmware that still uses it ("USB legacy support") | written, **never run**: the firmware of QEMU and that of VMware have let go of the controller by the time the kernel runs, although both had used it to start DuffOS from a USB disk |
| xHCI: controllers with 64-byte contexts, and controllers that ask for memory of their own (scratchpad buffers) | written, **never run**: the controllers of QEMU and of VMware have 32-byte contexts and ask for none. Many real controllers differ in both |
| Low-speed devices, which many keyboards and mice with a cable are | written, **never run**: the emulated keyboards and mice are full-speed or high-speed. The code differs from that for full-speed devices in the packet size it starts with |
| A SuperSpeed port that needs a second, "warm" reset | written, **never run** |
| A disk that refuses a transfer on a bulk endpoint (a stall), and the recovery from it | written, **never run**: QEMU's disk reports its failures in the status of the command. The same recovery on the control endpoint was run |
| USB disks larger than 2 TiB, card readers without a card, devices with several logical units | written, **never run** |
| More than eight xHCI controllers, a controller that fails while it runs | the lines of the log exist; **never run** |

### What is still missing

* USB hubs, and with them every socket that is not one of the computer's
  own.
* The older USB controllers (UHCI, OHCI, EHCI), which a PC from before
  about 2012 would need.
* Keyboards and mice without the boot protocol; anything a touchpad or a
  touch screen needs.
* NVMe disks, and SATA controllers in RAID mode.
* Anything that needs AML: the power button, laptop lids, batteries.

## Testing

See [TESTING.md](TESTING.md) for the test layers and the manual checklist.
In short:

* `cargo test`: 291 tests of the hardware-independent crates and of the
  build tool on the build machine, among them the FAT32 driver against an
  independent implementation, with power loss and disk failures at every
  single write (renaming included); the text behind Notepad and every
  text field; what the File Explorer shows of a folder and how it copies,
  moves and removes; the size a screen names in its EDID, the choice
  among the sizes on offer, and the settings text; and everything about
  USB that can be said without a controller: requests, descriptors, the
  structures of xHCI, the reports of keyboards and mice, SCSI commands.
* `cargo xtask test`: 82 scripted sessions that boot the real images in
  QEMU and drive the system with keyboard and mouse, covering every
  milestone from the first log line to shutdown, panics, bad input, full,
  failing, silent and damaged disks, unusual machines, the live system
  from the ISO image as a CD, a USB stick and a disk, and USB: twelve
  sessions with a USB keyboard, mouse and disk, among them devices that
  are plugged in and pulled out while the system runs and a USB disk that
  fails, stops answering or disappears. Fifteen of them are about the
  desktop: windows moved, resized, maximized, minimized and closed with
  the mouse and the keyboard, the taskbar and its menu, every menu of the
  right button, Notepad and the File Explorer with both, the clipboard
  between the three programs, twelve windows at once, and a screen of
  640x480; the Task Manager with programs that stop answering, one that
  is ended by force and one that cannot be; the buttons of the taskbar
  with the small pictures of their windows; the icons on the desktop;
  Settings with the mouse; and restarts into four other sizes of the
  screen, from 800x600 to 1920x1080, with the pointer checked at the new
  size.
* `scripts/check-images.sh`: Linux reads the disk image and the ISO image
  with its own partition table, ISO 9660 and FAT code and compares what it
  finds with what was put in, and `fsck.vfat` checks every FAT file
  system: those the build tool made, and the one on the disk after DuffOS
  has written to it.
* The CI runs all of this on every push; see
  [Releases and CI](#releases-and-ci).

Verified in VMware Workstation 26 with this desktop, by keyboard: the boot
with its full log on the serial port and the desktop at 1280x800; the Menu
(Ctrl+Esc) and its items; Notepad: typing, *Save as* with the panel that
chooses a folder and a name, a second Notepad opened with `notepad <file>`
and closed with Alt+F4; Alt+Tab and Shift+Alt+Tab between three windows;
the File Explorer: a folder opened, a search by typing, a file renamed,
its properties; a line copied in Notepad and pasted onto the command line;
the question about unsaved work at shutdown, called off once and answered
with *Don't save* the second time; *Restart* from the Menu, after which
the saved file was still there; *Shut down* from the Menu, with the whole
log and the machine off at the end. The virtual machine as
`cargo xtask dist` packages it was unpacked from its zip file and run
there as well: boot, a text saved from Notepad and read back at the
Command Prompt, shutdown from the Menu.

With phase 3, in VMware Workstation 26 again and by keyboard, with a test
build: the lines of the boot log about the screen (VMware's firmware
offers 24 sizes, from 640x480 to 2048x1536, and passes on no EDID, so the
automatic size is 1280x800 there as before); the Task Manager opened with
Ctrl+Shift+Esc; a Command Prompt made to stall, shown as not responding
and ended by force with *End task*; two Notepads on one button of the
taskbar, with their number; in Settings, a button for each window and
back, the date taken off the taskbar, the icons off and on, another
colour, and 1920x1080 chosen from the list with *Restart now*. The system
came back at 1920x1080 with the other settings as they were left;
*Automatic*, chosen by keyboard, and a second restart brought 1280x800
back; *Shut down* from the Menu turned the machine off.

All of that was driven through VMware's command-line tools, which cannot
move the pointer. **With this desktop the mouse has not been tried in
VMware**: moving and resizing windows, the menus of the right button, the
wheel, double clicks and selecting were run in QEMU only, and so were the
icons on the desktop and the panel with the pictures of the windows, which
were seen in VMware and never clicked. The driver of the PS/2 mouse is
the one that was tried by hand in VMware with the desktop before this
one, and worked there.

**The size a screen names as its own has never been read from a real
EDID.** Neither QEMU's firmware nor VMware's passes one on, so *Automatic*
has given 1280x800 on every machine DuffOS ran on, and the code that
reads an EDID and chooses by it has only run in the tests on the build
machine.

Verified in VMware with the version before this desktop, and not repeated
since: the panic screen; the restart fallbacks through the keyboard
controller and the firmware, and power-off through the firmware; the ISO
image in the CD drive of a machine with 128 MB of memory and no disk
(boot, files listed, read and written, a restart after which the written
file was gone as it should be, power-off).

USB in VMware Workstation, with the machine `cargo xtask vmware --usb`
writes (a USB 3 controller, the disk as a USB disk, a USB keyboard): the
firmware starts DuffOS from the USB disk; the controller, the disk and the
keyboard are found and put to use; commands typed arrive through the USB
keyboard (seen once with a build that counted its reports), Caps Lock
included; files of up to 3.5 MB were written and read back; after a
restart they were still there; shutdown leaves the volume clean and stops
the controller. The machine without a USB controller behaves as before,
and says in one line that it has none.

What was run where, for USB:

| | QEMU 11.1 | VMware Workstation 26 | A PC |
|---|---|---|---|
| The controller: start, ports, stop | yes | yes | no |
| USB keyboard | yes: full speed and high speed | yes: full speed, VMware's own | no |
| USB mouse | yes: full speed and high speed | no: VMware's USB mouse has no boot protocol | no |
| USB disk as the root file system | yes: SuperSpeed and high speed | yes: SuperSpeed | no |
| Plugging in and pulling out | yes | no | no |
| Failing, silent and removed disk; a refused request | yes | no | no |
| Two controllers at once | yes, once by hand | no | no |
| Under hardware virtualization | yes, once by hand (WHPX), up to a restart, which does not come back there with or without USB | yes (VMware always uses it) | - |

Not tested in VMware: the triple-fault restart and the switch into ACPI
mode, which VMware's firmware never makes necessary; the pointer in a
machine with a USB controller; devices of the host handed to the machine,
which VMware puts behind a hub.

Not tested at all: a physical machine. See [Real hardware](#real-hardware).

## Known limitations

* **One CPU, no user mode, no memory protection between the programs.**
  By design; see [Design decisions](#design-decisions).
* **Desktop**: twelve windows at most. There is one font in one size.
  Of the look, the colour of the desktop can be changed and nothing else:
  no wallpapers and no themes, by design. The icons on the desktop are
  six fixed ones that cannot be moved, and files cannot be put there.
  Windows cannot be snapped to the edges of the
  screen, and a window that is moved or resized shows its contents all the
  time, which costs more on a slow machine than an outline would. The
  clipboard holds one thing, text or the names of files, and is empty
  after a restart.
* **File Explorer**: one item is selected at a time. A long copy cannot be
  stopped from the window; it stops only when the window has to close (at
  shutdown, for example), and what was copied so far is removed again.
  Searching looks at the folder that is shown, not at the ones inside it.
  What is deleted is gone: there is no recycle bin. Text files are the
  only kind it opens; a picture gets the message that it cannot be opened
  yet.
* **Notepad**: plain text in UTF-8, files of up to 1 MB. Long lines are
  not wrapped; the window scrolls sideways. A character the font does not
  have is shown as `?` (and saved unchanged). The kind of line ends a
  file has is kept. There is no printing and no choice of font.
* **Storage**: two drivers, AHCI and USB mass storage. No IDE, NVMe or
  SCSI controllers. Disks are looked for once, when the system starts: a
  USB disk that is plugged in later is named in the log and not used, and
  one that is pulled out is gone for good. What had not been written to it
  is lost, every command that needs it says that the device is no longer
  connected, and putting it back does not help before a restart. Disks
  with sectors other than 512 bytes are not used. A SATA disk that is slow
  to spin up may be missed, because a port without an established link
  counts as empty.
* **USB**: xHCI controllers only (not UHCI, OHCI or EHCI), at most eight
  of them. No hubs: only devices in the sockets of the computer itself.
  Keyboards, mice and disks only; every other device is named in the log
  and left alone. Of a disk, the first logical unit only, by the bulk-only
  transport (not UAS). The controller is polled a hundred times a second
  instead of interrupting. Nothing is ever put to sleep to save power.
* **Disk errors** are reported and logged, and the port or the device is
  recovered, but nothing is retried and bad clusters are not marked in the
  FAT.
* **Damaged volumes** are refused, not repaired. The only repair DuffOS
  makes is the one after an unclean shutdown (giving lost clusters back);
  it does not fall back to the second copy of the FAT.
* **File system**: FAT32 only (not FAT12, FAT16 or exFAT), one volume,
  found by the partition name `DuffOS` in a GPT. File names are limited to
  what a US keyboard can type when they are created here; other characters
  in existing names are shown as `?`. Time stamps are what the real-time
  clock said, taken as local time; there are no time zones.
  The write cache of the disk is flushed at shutdown, not after every
  command, so a power cut can lose the last changes; the volume itself
  stays consistent and is repaired at the next boot.
* **Live system (ISO image)**: the files are in memory, and what is written
  is lost at a restart or a power-off; there is no way to save it to the
  medium. The disk in memory has a fixed size of 40 MiB. The machine needs
  128 MiB of RAM or more; where the image does not fit, DuffOS starts
  without a file system and the log says how much memory is missing. A
  read error of the medium during the boot has the same result. Only the
  firmware reads the medium, so it must be one the firmware can start from.
* **Input**: US layout only. USB keyboards and mice in the boot protocol
  only: the keys of a plain keyboard, the left and the right mouse button
  (the middle one has no use), and the wheel if the mouse reports it in
  that protocol.
  Devices without the boot protocol (drawing tablets, touch screens, most
  touchpads) are not used. Each USB keyboard has its own Caps Lock and Num
  Lock.
* **Graphics**: the firmware's framebuffer, drawn by the CPU, in one of
  the sizes the firmware offers. No mode switch after boot (another size
  needs a restart), no acceleration, no scaling: text and icons have the
  same number of pixels on every screen, so they are small on a very fine
  one. The desktop is meant for screens from 640x480 up. One screen.
* **Settings**: a live system from the ISO image keeps its settings only
  until it is turned off, and always starts with the automatic size of
  the screen.
* **Task Manager**: memory is shown for the whole system, not per program.
  A program that is ended by force does not give back the memory it had
  asked for, and one that holds a lock at that moment cannot be ended at
  all. The tasks of the system cannot be ended.
* **Memory**: running out of kernel memory is a fatal error (panic
  screen). Under QEMU's firmware DuffOS starts its desktop with 64 MiB of
  RAM and not with 52 MiB; in VMware it was run with 128 MB and 512 MB.
  128 MiB or more is recommended. Memory used by the firmware's boot
  services is not reclaimed.
* **Shell**: no pipes, no wildcards, no variables, no copy or move command
  (`cat a > b` copies a file); output redirection only. `cat file > file`
  empties the file, as in other shells. A command line is at most 512
  characters long. While a command runs, at most 64 keys are kept.
* **File explorer**: browses only; no opening, copying, renaming or
  deleting; no scroll bar.
* **Power**: the power button is not handled (it needs AML). After a
  panic the machine has to be switched off by hand.
* **Time**: there are no time zones. Files get the date and time the
  machine's real-time clock shows.
* **Never run on physical hardware.**
