# DuffOS

DuffOS is a minimal x86_64 desktop operating system written in Rust, from
scratch. It boots through UEFI, shows a complete log of its boot, and starts a
windowed desktop with a taskbar and its programs: a text editor (Notepad), a
file explorer, a command prompt, a calculator, a player for music, a program
for archives, one for pictures, one for PDF documents, one for a camera, a task
manager, a program for the settings, one for disks, one that keeps copies of
the files on another disk, one that installs the system on a disk, one that
brings it up to date and one that puts it right. The programs are files on the
disk. They run outside the kernel, each in an address space of its own, and more
of them can be installed from packages.

![The DuffOS desktop](docs/desktop.png)

* Kernel: Rust, `no_std`, no C. Assembly only where the CPU leaves no choice.
  Everything else that runs is Rust as well. The one place with C in it is the
  library for programs that others have written in C: its headers, and a program
  that tests it, both in the folder of the programs.
* Boot: the kernel is itself the UEFI application; an image starts without a
  boot loader. A disk that DuffOS is installed on has a small boot manager,
  which goes back to the version before by itself if a new one does not get to
  the desktop, and the programs of that version come back with it. A new
  version comes in one signed file, which *Programs and Updates* takes, or
  fetches from an address with a catalogue. **No DuffOS takes one yet**, for
  whoever publishes DuffOS has no key so far, and no such address (see
  [Programs and Updates](#programs-and-updates)).
* Installing the system: a program of the system puts DuffOS on a disk, from
  the ISO image, from a stick or from another disk: on the whole of it, beside
  Windows or Linux in the free room, or over a DuffOS that does not start any
  more. It says beforehand what it will do and writes nowhere else. The first
  time the new system starts, a guide asks for the language, the keyboard, the
  place, who uses the computer, and what it is called. **It has never run on a
  real computer** (see [Installing DuffOS](#installing-duffos)).
* Recovery: a start with one window that goes back to the version before, has
  the disk checked, puts the settings back, takes a program off, or writes anew
  what the computer starts DuffOS with (see [Recovery](#recovery)).
* Users: a computer has none until somebody makes the first one, and then each
  signs in with a password, locks the screen and signs out, and has a home,
  settings and a Recycle Bin of his own. The page *Users* of Settings makes
  them. What is everybody's needs an administrator, and the system asks for one
  in a panel of its own where a program needs him (see [Users](#users)).
* Processors: all those of the computer, up to 64, run the programs and the
  tasks of the system. Who is more urgent goes first: a program that
  computes takes nothing from the pointer, the keys and the menus. A program
  can do several things at once, in threads.
* An encrypted disk: *Install DuffOS* can encrypt the volume of DuffOS, names and all,
  and the computer asks for its password before it reads anything there. Without the
  password and without the recovery key nobody can read the files, the owner
  neither. What that keeps from whom, and what it does not, is in [An encrypted
  disk](#an-encrypted-disk).
* Storage: a SATA disk on an AHCI controller, an NVMe disk, or a USB disk or
  stick, with sectors of 512 to 4096 bytes, and GPT. DuffOS runs from a file
  system of its own, [DuffFS](#dufffs), which keeps a journal, so that a power
  cut does it no harm, and an owner for each file. FAT32, with long names, is
  what sticks have, what the ISO image has, and what a DuffOS that was installed
  before goes on with; whoever wants other systems to read the volume of DuffOS
  can choose it. Damage on either is repaired. A stick that is plugged in while
  the computer runs is opened by itself, and another disk with a click on it;
  the File Explorer shows them all, checks them, and says when one can be taken
  out (see **Sticks and other disks** in [Using DuffOS](#using-duffos)).
* Disks: a program that divides disks, formats partitions, writes an image to a
  stick and makes one of a disk (see [Disks](#disks)).
* Backup: once a day the files of a user are copied to another disk or a stick,
  with older states of them, and each state can be looked through like a folder.
  What is on that disk is **not encrypted**, unless the disk itself is (see
  [Backup](#backup)).
* Input: keyboard and mouse, USB, PS/2 or Bluetooth, tablets and touch screens on
  USB, and touchpads that say where the fingers are, on USB and on the I2C bus of
  a laptop: tapping, scrolling with two fingers, dragging. The keyboard has seven
  layouts (US, US International, UK, Italian, German, French, Spanish), and
  System+Space changes between two of them. **No real touchpad and no real
  Bluetooth device was ever connected** (see **The touchpad** in [Using
  DuffOS](#using-duffos), and [Bluetooth](#bluetooth)).
* USB: a driver for xHCI controllers, written here like everything else, for
  keyboards, mice, tablets, disks, and headsets and loudspeakers, in the
  sockets of the computer and behind hubs. A program can drive a device of
  another kind itself, if it is allowed to: the one that prints does so with a
  printer, and *Camera* with a camera. A sign in the taskbar says as long as a
  program has a camera, and which one it is. **No picture of a real camera has
  been seen yet** (see [Camera](#camera)).
* Graphics: the UEFI linear framebuffer, drawn by the CPU: a font with
  smooth edges, rounded corners, soft shadows, icons made of simple shapes,
  in a light theme or a dark one, with seven colours to choose the accent
  from. Only what looks different than before is painted, and nothing that
  something else covers. The size of the screen is chosen at boot: the screen's
  own where the firmware knows it, or the one set in Settings. In a virtual machine
  another size is there at once, and the system asks whether it stays.
* Desktop: windows that move, resize, minimize and maximize, and take halves
  and quarters of the screen; a taskbar with a menu of the programs, one
  button per program that shows small pictures of its windows, signs of the
  network, the sound and the battery, and a clock; notifications of the system
  and of programs, with a list of the last ones; icons on the desktop, which are
  the files of a folder, shortcuts among them; a menu of the right mouse button
  on everything; one clipboard for all programs, and files that are dragged from
  one window to another.
* Languages: English and Italian: the desktop, every program of the system, and
  the Command Prompt with its help and its messages. The names of the commands
  and the log are English everywhere.
* Programs: files that end with `.app`, written in Rust against the SDK
  of this repository and kept in a folder of their own, `DuffOS Apps`.
  They run in ring 3 and reach the kernel through system calls only, each at
  another address every time it is started. A program that does what it may
  not is ended, and the system goes on. One can have several windows.
* Permissions: a program that did not come with the system has its window and a
  folder of its own. It says in its file what it needs beyond that, your files
  or the network, and has it when you have allowed it; a file that you open with
  it, drop on it or choose for it, it has without that. Settings shows what each
  program may do, with a switch for each permission (see
  [Permissions of programs](#permissions-of-programs)).
* A calculator that works with fifty digits, a program that looks into ZIP,
  tar and gzip archives, unpacks and makes them, one that shows JPEG,
  PNG, GIF and BMP pictures, and one that shows PDF documents, with their
  outline, their links and a search.
* Player, which plays the WAV, FLAC, MP3 and Ogg Vorbis files of a folder one
  after the other and without a gap, with title, artist and cover.
* Printing from Notepad and from the PDF Viewer, on a printer on the network or
  on a USB cable, or into a PDF file. One on the network is added by its
  address and speaks IPP or listens at port 9100; one on a cable is there when
  it is plugged in. **No real one has printed anything yet** (see **Printing**
  in [Using DuffOS](#using-duffos)).
* A command prompt with the language of `sh`: pipes, patterns for the names of
  files, variables, decisions, loops, functions and scripts, and the usual
  commands for files and text, from `cp` and `mv` to `find`, `grep`, `sort` and
  `zip`. Programs run side by side in a pipeline, or in the background.
* Programs that others have written in C can be brought to DuffOS, with a C
  library of its own. The first is the language Lua. It is **not part of
  DuffOS**: whoever wants it makes its package, with one command (see
  [Programs](#programs)).
* Safe mode: whoever holds F8 down while the computer starts can choose a
  start with a basic screen, without the network and with the programs of the
  system alone, to put something right. While the system runs, the page *Start*
  of Settings and the command `reboot safe` ask for it, for the next start and
  no other.
* Registry: the settings of the system and of every program in one
  place, as text files on the volume.
* Kinds of files: what a file is, its name says and its content says; the
  registry knows which program opens which kind, and "Open with" changes
  it.
* Installing programs: a program comes as one file, a package (`.duff`). The
  Installer checks it, says who has signed it and what it asks for, asks, and
  puts the program into its own folder and into the Menu; Settings takes it off
  again. An installation that is cut off leaves nothing behind.
* Network: one Ethernet adapter. There are drivers for those QEMU and
  VMware give a machine, and for the ones of Intel and of Realtek that most
  PCs have; these were written from documents and **have never been run**
  (see [Real hardware](#real-hardware)). The TCP/IP stack is `smoltcp`, in
  the kernel. The address comes from a DHCP server or is set by hand, names
  are looked up, the clock is set from a time server, and the programs
  have sockets. `ipconfig`, `ping`, `nslookup`, `arp`, `netstat` and
  `curl` are commands of the prompt. A program can fetch over HTTPS, and
  `curl` does; the cryptography for it is the work of others, and **most of it
  was never audited**. Where a router offers IPv6 the computer has addresses of that kind
  too, and programs use them by themselves. No Wi-Fi.
* A firewall: a program is asked about before it reaches a server for the first time, by the name of
  the server; nobody gets in unless the user has said so, and nobody at all in a public network
  (see [Firewall](#firewall)).
* Sound: what several programs play is heard together, on computers with Intel
  HD Audio, which nearly every PC has, and on headsets and loudspeakers on a
  USB cable. **It was heard in an emulator only.** How
  loud it is stands in the taskbar and in Settings, headphones have a volume of
  their own, and the keys of a keyboard for it work (see [Sound](#sound)).
* Laptops: how full the battery is and how long it lasts, the brightness of the
  screen with the keys for it, and a shutdown in order before the battery is
  empty or when the computer is too hot. **No laptop has run any of it yet**:
  the batteries so far are those of the tests (see **The battery, the
  brightness and the heat** in [Using DuffOS](#using-duffos)).
* The power button shuts the computer down in order, the way *Shut down* in the
  Menu does; closing the lid of a laptop does it as well if the user wants that.
* When memory runs short, what programs have not used for a while is moved to
  the disk, always encrypted, if there is a partition for that; an installation
  on a disk with enough room makes one (see [Swap](#swap)). When it runs out,
  programs are refused more of it; and if the system itself needs what is left,
  it ends one program, says which one, and goes on.
* Processors that guess (Meltdown, Spectre and their relatives): the guards that
  a processor offers are switched on, and on those that are open to Meltdown a
  program runs without the kernel in its page tables. What stays open is in the
  log of every start.
* Secure Boot: DuffOS has no signature of Microsoft, so it starts with Secure
  Boot off, or with it on if somebody builds it signed with a key of their own
  and puts the certificate into the firmware
  ([docs/SECURE-BOOT.md](docs/SECURE-BOOT.md)).
* Random numbers that cannot be guessed, for the programs and the system,
  from the generators of the processor and the firmware, from timing, and
  from a seed that one run leaves for the next.
* A log of every step from the first to the last, on the screen, on the
  serial port, and in a file on the disk, where the logs of the two starts
  before it stay as well. Should the system itself fail, the report of that
  is in a file beside them after the next start.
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
[Keys of whoever publishes DuffOS](#keys-of-whoever-publishes-duffos) ·
[Installing DuffOS](#installing-duffos) ·
[Using DuffOS](#using-duffos) ·
[The network](#the-network) ·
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
  `rust-toolchain.toml` selects the stable toolchain and adds the three
  targets by itself: `x86_64-unknown-uefi` for the kernel,
  `x86_64-unknown-none` for the programs, and `x86_64-unknown-linux-musl`
  for the programs that calculate with floating-point numbers. (That one is
  only a name for a compiler that uses the registers for them: nothing of
  Linux gets into a program.) Whoever builds with another toolchain than the
  file names adds them once: `rustup target add x86_64-unknown-uefi
  x86_64-unknown-none x86_64-unknown-linux-musl`.
* The programs: the repository
  [DuffOS-Apps](https://github.com/Retr0dev-jpg/DuffOS-Apps), fetched into
  a folder called `DuffOS Apps` next to the folder of this repository,
  which has to be called `DuffOS` (see [The programs](#the-programs)):

  ```
  git clone https://github.com/Retr0dev-jpg/DuffOS.git
  git clone https://github.com/Retr0dev-jpg/DuffOS-Apps.git "DuffOS Apps"
  ```

  Every image holds the programs, so nothing that makes an image works
  without them. `--apps <folder>` or the variable `DUFFOS_APPS` names
  another place.
* QEMU (`qemu-system-x86_64`) with its UEFI firmware (OVMF). The Windows
  installer of QEMU brings the firmware along; on Linux it usually is the
  package `ovmf` or `edk2-ovmf`. Everything here was run with QEMU 11.1;
  phase 7 is run with the QEMU 8.2.2 of Ubuntu 24.04.
* Optionally VMware Workstation or VMware Player. The generated machine
  uses virtual hardware version 14, which Workstation 14 and everything
  newer opens; it was run with VMware Workstation 26.0.1.

All of this was done on Windows 11. The CI builds and boots DuffOS on
Linux as well (Ubuntu 24.04 with the QEMU and the OVMF of the
distribution; see [Releases and CI](#releases-and-ci)), where the `.sh`
scripts belong. macOS has not been tried:
the build tool looks for QEMU and its firmware where Homebrew keeps them,
and that is all that can be said.

Then, from the root of the repository:

```
cargo xtask run             # build everything and boot it in a QEMU window
cargo xtask run --headless  # the same without a window; the log goes to build/serial.log
cargo xtask run --iso       # boot the ISO image instead of the disk image
cargo xtask run --usb       # a machine whose disk, keyboard and mouse are USB devices
cargo xtask run --no-network  # a machine without a network adapter
cargo xtask vmware          # build everything and write a VMware machine to build/vmware
cargo xtask dist            # build everything and collect the files of a release in build/dist
cargo xtask update-file     # build everything and the file that an installed DuffOS is updated with
cargo xtask catalogue <folder>  # the list of the programs and updates in a folder, for a web server
cargo test                  # tests that run on the build machine
cargo xtask test            # tests that boot the system in QEMU
```

`cargo xtask help` lists every command and option. The `scripts` folder has
thin wrappers for the same commands, each as `.ps1` for PowerShell and as
`.sh` for a POSIX shell; they can be started from any folder:

| Script | What it runs |
|--------|--------------|
| `scripts/build` | `cargo xtask build`: the kernel, the boot manager and the programs |
| `scripts/image` | `cargo xtask image`: the kernel and the disk image |
| `scripts/iso` | `cargo xtask iso`: the kernel and the ISO image |
| `scripts/run-qemu` | `cargo xtask run`: QEMU with a window |
| `scripts/run-qemu-headless` | `cargo xtask run --headless`: QEMU without a window, serial log in `build/serial.log` |
| `scripts/vmware` | `cargo xtask vmware`: the VMware machine |
| `scripts/dist` | `cargo xtask dist`: the files of a release |
| `scripts/test` | `cargo test`, then `cargo xtask test` |

One more script has no `.ps1` twin, because it needs Linux and root:
`scripts/check-images.sh` has Linux, `fsck.vfat` and a second reader of DuffFS
look at the images, as a second opinion on what the build tool and DuffOS write
(see [TESTING.md](TESTING.md)).

## Building

`cargo xtask` is the build tool; it is a small Rust program in `xtask/`, so
nothing but Cargo is needed to build.

| Command | Result |
|---------|--------|
| `cargo xtask build` | the programs, and the kernel: `target/x86_64-unknown-uefi/release/duffos-kernel.efi`, and a link map in `build/duffos-kernel.map`. Beside it is the boot manager, `duffos-bootmgr.efi`. The programs come first because the kernel carries a copy of one of them, the Command Prompt |
| `cargo xtask image` | all of that and the disk image `build/duffos.img` |
| `cargo xtask iso` | the kernel and the ISO image `build/duffos.iso` |
| `cargo xtask run` | the disk image (or, with `--iso`, the ISO image), booted in QEMU |
| `cargo xtask vmware` | the disk image as a VMware virtual machine in `build/vmware/` |
| `cargo xtask update-file` | the file that an installed DuffOS is updated with, `build/DuffOS-<version>.dsu`. `--about <text>` puts a line about the version into it, and `--from <version>` says the oldest version that can take it. It is signed if `DUFFOS_SIGNING_KEY` names a key |
| `cargo xtask dist` | the files of a release in `build/dist/`: the ISO image, the file for an update, a folder for VMware, a folder for QEMU |
| `cargo xtask keygen <file>` | a key that packages, updates and a catalogue of programs are signed with: a file with the secret half, which a passphrase opens (see [Keys of whoever publishes DuffOS](#keys-of-whoever-publishes-duffos)) |
| `cargo xtask sign <file>...` | nothing new: it signs packages (`.duff`) and updates (`.dsu`), which have the signature inside, and a catalogue, which has it in a file beside it (`.sig`). `--key <file>` or `DUFFOS_SIGNING_KEY` names the key |
| `cargo xtask catalogue <folder>` | the list of the programs and of the DuffOS there are in a folder, `catalogue.txt`, for a web server that shows the folder (see [Keys of whoever publishes DuffOS](#keys-of-whoever-publishes-duffos)). It names the newest package of each program and the newest update, with their lengths and sums, and is signed (`catalogue.sig`) if `--key` or `DUFFOS_SIGNING_KEY` names a key |
| `cargo xtask volume <what> <file>` | a volume in a file, a disk image or a disk of this computer: `make` an empty one or one with a folder in it, `list` it (on DuffFS with the owner and the rights of each file), `read` a file out of it, `write` one into it, `check` or `repair` it. It knows FAT32 and DuffFS; for DuffFS there is no other program that could do this. `--partition` names another partition than `DuffOS`, by its name or its number, and `--password` opens one that is encrypted, with its password or its recovery key |
| `cargo xtask words` | nothing: it says which texts of the system and its programs have no translation in one of the languages in `languages/`, and what is wrong in the files there |
| `cargo xtask licences` | `build/licences.txt`, as it goes on the volume; and it says which crates of others are in the system and its programs, under which licences, what those want, and which crates only the build needs (see [Dependencies](#dependencies)) |
| `cargo xtask acpi-tables` | the ACPI tables of the tests, in `tests/acpi/`, made anew from their sources, and what another interpreter answers about them. It needs `iasl` and `acpiexec` of ACPICA, and nobody needs it who only runs the tests. With `--check` it changes nothing and says what is not as it would be made |

`--file-system fat32` behind `image`, `run`, `vmware`, `test` or `script` gives
the disk image a FAT32 volume instead of one with [DuffFS](#dufffs), for a
stick or a disk that other systems are to read. The ISO image has FAT32 always:
its files are in memory, where there is no power cut to survive.

`--swap <MiB>` behind `image`, `run` or `vmware` gives the disk image a third
partition, for [memory that is moved to the disk](#swap). Without it an image has
none, and only an installation makes one by itself.

`--sign-key <file>` and `--sign-cert <file>` behind `build`, `image`, `iso`,
`run`, `vmware`, `update-file` and `dist` sign the kernel and the boot manager
for Secure Boot, with a key of whoever builds them
([docs/SECURE-BOOT.md](docs/SECURE-BOOT.md)). `-` as the file of the key is the
standard input. The variables `DUFFOS_SECURE_BOOT_KEY` and
`DUFFOS_SECURE_BOOT_CERT` take the place of the two.

The disk image is a raw 128 MiB disk with a GUID partition table:

| Partition | Start | Size | Contents |
|-----------|-------|------|----------|
| 1, EFI system partition | sector 2048 | 40 MiB | FAT32 with the kernel as `\EFI\BOOT\BOOTX64.EFI`, and the certificate of whoever has signed it, if somebody has, as `\EFI\DUFFOS\duffos.cer` |
| 2, DuffOS data partition named `DuffOS` | sector 83968 | 86 MiB | [DuffFS](#dufffs), mounted by DuffOS as `/`, filled from the folder `rootfs/`, with the programs, the font files and the texts of the other languages. With `--file-system fat32` it is a basic data partition with FAT32, which other systems show as a drive |

On the second one, in `/System/Versions/0.6.0`, are the kernel once more, the
boot manager, and a list of their sums. *Install DuffOS* takes them from there:
a system that runs has no other way to them, because the first partition is not
mounted. They take a few MiB of the room on every image. (On a disk with
DuffOS installed the same folder has the versions that can be started; see
[Starting an installed system](#starting-an-installed-system).)

The first one is made by the build tool with the `fatfs` crate (and one
correction, see [Dependencies](#dependencies)), and so is the second one if it
is to have FAT32; a DuffFS volume is made with the driver of the kernel. The
kernel never formats anything: *Install DuffOS* and *Disks* do. The kernel finds
its root volume by the partition name `DuffOS`, on the disk it was started from
(see "Which disk is the root" in [Design decisions](#design-decisions)).

The image can be written to a USB stick or a disk as it is (see
[Real hardware](#real-hardware)). It is made for disks and sticks with
sectors of 512 bytes, which nearly all have. A computer does not start from
it on one with sectors of 4096 bytes: the numbers in its tables count
sectors. DuffOS itself reads and writes such a disk.

## The ISO image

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
DuffOS* (see [Installing DuffOS](#installing-duffos)).

## Running in QEMU

```
cargo xtask run                        # window; the serial log also appears in the terminal
cargo xtask run --headless             # no window; serial log in build/serial.log
cargo xtask run --iso                  # the ISO image in a CD drive, no disk
cargo xtask run --usb                  # disk, keyboard and mouse on a USB controller
cargo xtask run --memory 256           # guest RAM in MiB (default 512)
cargo xtask run --accel whpx           # hardware virtualization on Windows (default: tcg)
cargo xtask run --cpu Nehalem          # another CPU model
cargo xtask run --smp 4                # so many processors (default 1); DuffOS uses all of them
cargo xtask run --no-reboot            # leave QEMU when the guest restarts
cargo xtask run --no-network           # no network adapter
cargo xtask run --file-system fat32    # the volume of the system is FAT32 (default: duff, DuffFS)
cargo xtask run --swap 256             # a partition of 256 MiB for memory that is moved to the disk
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
    -netdev user,id=net0 \
    -device e1000e,netdev=net0,id=nic0,mac=52:54:00:12:34:56,romfile= \
    -serial file:serial.log
```

The machine type has to be `q35`: its chipset has the AHCI controller the
disk is attached to (`bus=ide.0` is the first port of that controller, not
an IDE bus). The older default machine type `pc` has an IDE controller only,
for which DuffOS has no driver. The disk can be an NVMe disk as well:
`-device nvme,drive=disk0,serial=disk0` in place of the line with `ide-hd`.
(The scenarios have an option for that, `--disk-bus nvme`; see
[TESTING.md](TESTING.md).)

The two lines before the last give the machine a network: an Intel 82574L
adapter (`e1000e`; `e1000`, `e1000-82545em`, `igb` and `rtl8139` work as
well) on QEMU's own "user" network, which needs no rights and no setup on
the computer it runs on. QEMU is the DHCP server (it gives 10.0.2.15), the
gateway (10.0.2.2) and the name server (10.0.2.3) of that network, and
passes connections on to wherever the computer itself can reach. The gateway
answers a ping; whether a machine beyond it does depends on what the
computer lets QEMU send. On the development machine (Windows 11, QEMU 11.1)
this was gone through once by hand: the address and the name server from
QEMU, the clock set from `pool.ntp.org`, `nslookup` and `ping` with
`example.com` (it answered), and its page with `curl`, on the screen and
into a file. `romfile=` leaves out a boot ROM the adapter has no use for
here. With `--no-network` the two lines are `-net none`, and the machine has
no adapter.

The machine has nothing to play sound on. Two devices and a place where QEMU
sends the sound give it that, added to the line above:

```
    -audiodev wav,id=sound,path=sound.wav,out.frequency=48000 \
    -device intel-hda -device hda-duplex,audiodev=sound \
```

This writes what is played into a file, as the scenarios do. To hear it at once,
the first line names what your QEMU has for your computer instead (`-audiodev
help` lists that; for Windows it is `dsound`). That way was not tried.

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
| Processors | 1 or more; DuffOS uses all of them. (In VMware it was only run with one) |
| Memory | 512 MB (128 MB works too; below 96 MB VMware does not start a UEFI machine at all) |
| Hard disk controller | **SATA**. (There is a driver for NVMe disks since phase 7; VMware's NVMe controller was never tried with it) |
| Hard disk | "Use an existing virtual disk": `build/vmware/DuffOS.vmdk` |
| USB controller | remove it (keyboard and mouse are then PS/2 devices), or see [With a USB controller](#with-a-usb-controller) |
| Network adapter | **NAT**, or any other choice; the adapter has to be `e1000e` or `e1000` (see below). Without an adapter DuffOS starts as well, without a network |
| Sound card | what VMware calls *HD Audio* is a device that DuffOS has a driver for since phase 7. It was never tried there; without a sound card everything else is the same |
| Printer | not used; remove it or leave it |
| Serial port (optional) | "Use output file", to keep the log |

Step by step in the New Virtual Machine wizard: choose *Custom (advanced)*;
hardware compatibility *Workstation 14.x* or later; *I will install the
operating system later*; guest *Other*, version *Other 64-bit*; firmware
*UEFI* without Secure Boot; one processor; 512 MB; network *NAT*; SCSI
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
ethernet0.present = "TRUE"
ethernet0.virtualDev = "e1000e"
ethernet0.connectionType = "nat"
ethernet0.startConnected = "TRUE"
ethernet0.addressType = "generated"
serial0.present = "TRUE"
serial0.fileType = "file"
serial0.fileName = "serial.log"
```

Why these matter: DuffOS boots only through UEFI; a disk has to be on an
AHCI controller, which is what VMware's SATA controller is, on an NVMe
controller, which was not tried in VMware, or be a USB disk, and not on an
IDE or SCSI controller; and without a USB controller VMware makes the
keyboard and the mouse PS/2 devices, which is the simplest machine and the
one that was tried most. The network adapter has to be one of Intel's, which
the line `ethernet0.virtualDev` says: `e1000e` (an 82574L) or `e1000` (an
82545EM). A machine made with the wizard for a guest *Other 64-bit* gets
`e1000` by itself. The other two (`vmxnet3`, which is VMware's own, and
`vlance`, an AMD PCnet) are named in the log and left alone. Of several
adapters DuffOS uses one, the first with a cable in it. The machine as
`cargo xtask vmware` writes it (`e1000e` on NAT) was gone through by
keyboard in VMware Workstation 26, with DuffOS 0.6.0: the address from
VMware's DHCP server, the time from the network, a ping to the gateway and
to `example.com`, `nslookup`, `curl` with a page of the internet, giving the
address back and renewing it, and the shutdown. The driver has changed since
(this adapter now interrupts, instead of being looked at 100 times a second)
and has not been run in VMware again. VMware's `e1000` was not tried; it is
the same model as QEMU's `e1000-82545em`, which a scenario starts.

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

What DuffOS 0.6.0 found on that controller, from the log of such a machine:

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
* VMware's USB mouse reports positions on the screen instead of movement and
  has no boot protocol, so DuffOS 0.6 left it alone. Since phase 7 DuffOS
  reads what a device says about its own reports, and uses mice and tablets
  like this one: the line should end in `input device` now, one that begins
  with `Started USB tablet driver` should follow it, and the pointer should
  stand where the pointer of the host is. **That was not run in VMware yet**,
  and nothing that can be scripted moves the pointer there. The machine still
  has its PS/2 mouse.
* The two hubs are VMware's place for devices of the host computer that are
  handed to the machine (Removable Devices). DuffOS 0.6 did not look behind
  hubs, and said so in the two warnings. Since phase 7 it does: in their
  place there should be two lines `Started USB hub on port 7 (... ports,
  tier 1)`, and a stick or a keyboard handed over that way should be found.
  **That was not run in VMware yet**; QEMU has no hub like the second of
  these two, which is a high-speed one. The hubs were there in every machine
  that had the USB keyboard, and not in the one without it.

A USB controller added in VMware's settings dialog brings all three kinds
along (`usb.present`, `ehci.present` and `usb_xhci.present` for "USB
3.1"). That was tried with the SATA disk and DuffOS 0.6: the two older
controllers are named in the log as not used, the third is started and
finds VMware's USB mouse, and the keyboard goes on working as a PS/2
device.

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
as folders, and one more that no release has yet: `DuffOS-<version>.dsu`, the
file that an installed DuffOS is updated with. It is worth something only when
it is signed with a key that DuffOS knows, and there is none so far (see [Keys
of whoever publishes DuffOS](#keys-of-whoever-publishes-duffos)). If the kernel
is signed for Secure Boot, the certificate is there as well, as
`DuffOS-<version>.cer`. The texts and the scripts in them come from `packaging/`.
Packing the folders is left to the CI, which uses `zip`; that way the build
tool needs no code for an archive format.

### What the CI does

Every image holds the programs, and they are in a repository of their
own. Every job fetches it first, into the folder next to this one
(`scripts/fetch-apps.sh`): a branch is built with the branch of the same
name there, or with `main` where the programs have none; a tag is built
with the commit of the programs that `scripts/apps-commit.txt` names, and
not at all if the programs have no such commit, so that a release is not
made of whatever the programs happen to be that day. The programs carry
no tags of the system: what is released there are single programs, each
with a version of its own.

`.github/workflows/ci.yml` runs on every push to `main`, on every pull
request, and when somebody starts it by hand. It has three kinds of jobs:

| Started by | Linux | Scenarios on Linux | Scenarios on Windows |
|---|---|---|---|
| a push to `main` | yes | yes | |
| a pull request | yes | yes | |
| hand (GitHub: Actions, "CI", "Run workflow") | yes | yes; all of them, or those that parts of names choose | if one ticks the box |
| a tag, by way of the release | yes | unless they have passed already (see below) | |

* **Linux**, one job (Ubuntu 24.04). Builds the programs and the kernel. Runs
  Clippy with warnings counting as errors: over everything in this
  repository, the kernel without its test features, with four and with all of them, the SDK as programs use it, without
  windows, with them, and with what fetches from the web, and over the programs and
  their tool. Runs `cargo test` here and in the folder of the programs.
  Boots the disk image and the ISO image in the QEMU of the distribution
  (four of the scenarios). Runs four more scenarios that write to the
  disk, and has the volume checked each time DuffOS has shut down by a
  program that shares nothing with its driver (`duff-read`; for a volume with
  FAT32 it is `fsck.vfat` and Linux). Builds the release files and has the
  same programs check the images (`scripts/check-images.sh`): a root file system has to
  hold what is in `rootfs/`, every program where the list of the
  programs puts it, byte for byte as it was built, and the seven
  shortcuts of a new desktop with the folder of the Recycle Bin, and
  nothing else. Starts the QEMU
  package with its own `run.sh` and the ISO image as the CD of a machine
  with 192 MiB of memory, packs everything and keeps it with the run.
* **Scenarios on Linux**, sixteen jobs side by side. Eight run all scenarios
  of `cargo xtask test` with one processor in each machine, and eight run them
  with four, in the QEMU of the distribution. Each job takes every eighth
  scenario in the order of their names, four machines at a time where they have
  one processor and two where they have four, and waits four times as long as
  usual (`--patience 4`). Each job keeps the commit of the programs it ran with, which the
  release workflow reads.
* **Scenarios on Windows**, twelve jobs side by side, and only if somebody asks for them. Between them they run all
  scenarios in QEMU 11.1 for Windows, the build the first ones were written
  against; some of them depend on its firmware, on how much
  memory it keeps for itself for example. Each job takes every twelfth
  scenario in the order of their names (`cargo xtask test --part 2/12`),
  one machine at a time; the first also runs `cargo test`, here and in
  the folder of the programs. The installer of QEMU is checked against a
  fixed SHA-256 before it is run. A scenario that asks for the Windows
  hypervisor is skipped where QEMU cannot use it, and the output says
  why.

All of them keep the serial logs and the screenshots of their scenarios with
the run. The Rust version is fixed in the workflow, to the one all of this
was last run with, so that a new release of Rust cannot fail a build that
nobody changed.

The jobs with the scenarios on Linux are there since 26 December 2026, and take about an hour with
the thousand scenarios of today: 26 to 45 minutes for a job with one processor and 45 to 65 for one with four.
What each run found is in [TESTING.md](TESTING.md#4-the-ci). The jobs on Windows have run last on 11
December 2026, with the 144 scenarios of version 0.6.0, in 10 to 17 minutes each.
Today there are seven times as many, and nobody has tried whether twelve jobs are enough for them.

### Making a release

1. Set the version in `Cargo.toml` (`[workspace.package]`). The kernel, its
   log and the names of the release files take it from there.
2. Write the commit of the programs that the version is made with into
   `scripts/apps-commit.txt`: the one it was tested with, which has to be
   pushed to their repository. This prints it:

   ```
   git -C "../DuffOS Apps" rev-parse HEAD
   ```
3. Commit, push, and wait for the CI.
4. Tag the commit here with the version and push the tag:

   ```
   git tag v0.7.0
   git push origin v0.7.0
   ```

`.github/workflows/release.yml` then checks that the tag names the version
in `Cargo.toml`, runs the CI for the tagged commit, and publishes a
GitHub release with the files that this run built and tested. The CI of a
tag fetches the programs that step 2 named and says so in its log, with a
notice if their `main` has gone on since.

The scenarios run once per commit. If the CI of step 3 passed
them for the tagged commit, with the programs that step 2 named, the
release does not run them again (`scripts/scenarios-passed.sh` looks for
that run and says what it found); the Linux job runs as always, and
builds and starts the files that are published. If there is no such run
(the tag was pushed before the CI had passed, or the programs' `main` was
another commit at the time), the release runs them too.

## Keys of whoever publishes DuffOS

This section is for the owner of the project, and for whoever publishes a
DuffOS of their own. Who only uses DuffOS, or builds it for a computer of their
own, needs none of it, but for the key for Secure Boot at the end.

**DuffOS has one key, since version 0.7.0**, in short `72ae d129 90d1 ad9f`. Its public half
is in the source, `OF_DUFFOS` in `crates/pack/src/keys.rs`; the secret one only its owner
has. A spare one is still to be made. So this is how DuffOS behaves:

* A package that is signed with it is by DuffOS. One that somebody else has signed is by "somebody unknown" until the user
  trusts its maker, and one that nobody has signed
  is said to be that. All of them can be installed. (None was signed with it so far.)
* Only an update that is signed with it is taken. A maker whom the user trusts does not count for this:
  whoever makes programs does not make DuffOS.
* The same goes for a catalogue, if somebody gives DuffOS the address of one. It has
  none of its own yet.
* A DuffOS that somebody builds with an empty list takes no update and no catalogue at all: "This DuffOS knows no
  maker of updates yet."

### Making the two keys

There are to be two, the main key and a spare. They have the same name in the source,
and are worth the same. What makes the spare a spare is that it is somewhere
else.

1. Do this on your own computer, never on one that builds for everybody, and
   with a folder that is not kept by Git. `keygen` refuses the folders of
   DuffOS and every other one that Git keeps.

   ```
   cargo xtask keygen <folder>/duffos-main.key
   cargo xtask keygen <other folder>/duffos-spare.key
   ```

   It asks for a passphrase of 12 characters or more, twice. Take another one
   for the spare. What is typed does not show on the screen; in the PowerShell of Windows
   there are stars instead.
2. For each of the two it prints a piece of source with the public half. Both
   pieces go into `OF_DUFFOS` in `crates/pack/src/keys.rs`.
3. The test `an_ordinary_build_knows_the_maker_of_duffos_and_nobody_else` in
   `crates/pack/src/keys/tests.rs` names the keys there are, so that none comes in
   unnoticed: it changes with them.
4. Commit the change of the source, and nothing else. Publish a version with it
   in the usual way. **The first one, 0.7.0, has to be installed from its image**: a
   DuffOS from before knows no key, so it takes no update. The versions
   after it can come as an update, and the spare key with one of them.

| What | Who may see it | Where it belongs |
|---|---|---|
| `duffos-main.key`, `duffos-spare.key` | nobody but you | not in a repository, not in the secrets, the logs or the files of the CI, not in a mail or a chat, not in a folder that goes to a cloud by itself. The two are not to be kept in the same place |
| the two passphrases | nobody but you | in a program for passwords or on paper, not beside the file they open |
| the public halves | everybody | in the source |

**Keep a copy of each file and each passphrase** on another medium, in another
place. Nobody can bring back a file that is gone or a passphrase that is
forgotten, not even you. Try once whether the copy can be opened: `cargo xtask
sign <some package> --key <the copy>` asks for the passphrase and says if it is
wrong.

### Signing a release

1. Have the CI build the release as always. What it builds is signed by nobody,
   and it has to stay like that: **the key never goes to the CI**, for whoever
   can change a workflow could read it there.
2. Fetch `DuffOS-<version>.dsu` to your own computer, or build it there from
   the tagged commit (`cargo xtask update-file`), and sign it:

   ```
   cargo xtask sign DuffOS-<version>.dsu --key <folder>/duffos-main.key
   ```

   It asks for the passphrase and says as whom it has signed: "as DuffOS". If it
   says that the key is none of those in the source, it is not one that a DuffOS
   believes.
3. Take the update on a computer or a virtual machine with the version before,
   and see that it comes up.
4. Publish the signed file, and a `SHA256SUMS.txt` that was made after it was
   signed. Do not publish one that nobody has signed: nobody could take it.

The same with packages: `cargo xtask sign <file>.duff --key ...`, or `cargo
xtask pack` in `DuffOS Apps`, which signs what it packs if `DUFFOS_SIGNING_KEY`
names the key. A sum beside a package (`.sha256`) is made after the signature,
which changes the file.

`.github/` does not do any of this yet. Today its workflow for a release
neither keeps nor publishes the `.dsu`.

### A catalogue on the network

*Programs and Updates* can ask one address what there is: a **catalogue**, a
signed text with the newest DuffOS and the newest version of every program.
**There is no such address yet**, so DuffOS asks nobody. When there is to be one:

1. Put the packages (`.duff`) and the signed update (`.dsu`) into one folder, or
   into folders in it, with names that have no blanks. Then

   ```
   cargo xtask catalogue <folder> --key <folder>/duffos-main.key
   ```

   writes `catalogue.txt` and `catalogue.sig` there. It takes the newest version
   of each, and refuses what no computer could use: a damaged package, two files
   of one version, a program with the id of one of DuffOS, a program that needs
   what is not there.
2. Do it anew with every change, on a computer whose clock is right: whoever has
   seen a catalogue refuses every older one, so that nobody can keep the newer
   versions from him by showing him an old list.
3. The folder goes to any web server as it is. The signature of the catalogue
   vouches for the packages in it, by their sums, so a package there need not be
   signed itself; one that is signed still only replaces a program of the same
   maker. (On GitHub the files of a release have no folders, so all of them would
   have to lie side by side. That was not tried: there is no release yet that
   has a catalogue.)
4. The address of the folder is the value `system/update/source` of the
   registry. Until a DuffOS brings one along, `reg set system/update/source =
   https://...` sets it by hand. Where a DuffOS would have it from the beginning,
   `source()` in `sdk/src/catalogue.rs`, is one line that nobody has written.

### When a key is lost or somebody else has it

* **The main key is lost, or somebody has it, or may have it**: make a new main
  key. In `OF_DUFFOS` the old entry stays and gets `kinds: &[]`, so that it
  counts for nothing any more, and the new one goes beside it with the same
  name. Sign an update of this source with the spare, and publish it.
* **Never take the old entry out.** On the computers of the users the programs
  that were signed with the old key are recorded as those of that key. Only
  because it has the name of the others may the new one replace them.
* **The spare is lost**: make a new one, put it into the source and publish
  that as an update that the main key signs.
* **Both are lost**: no DuffOS that is out there will ever take an update
  again. Everybody has to install a new version from its image.
* **Somebody has a key and its passphrase**: until a computer has taken the
  update that switches the old key off, whoever has it can make updates and
  packages for it that are believed. There is no other way to call a key back,
  so say it publicly and at once.

A signature says who made a file, not that it is good. And it does not protect
the images: whoever fetches the ISO image has only the sum on the page it comes
from.

### The key for Secure Boot

It is another key, for another thing: with it the firmware of a computer knows
the kernel and the boot manager. The project gives out nothing that is signed
like that, and need not: a certificate of the project would have to be put into
the firmware by everybody on their own, and with it everything that the project
signs could start there. Who wants Secure Boot makes a key of their own and
builds DuffOS with it. [docs/SECURE-BOOT.md](docs/SECURE-BOOT.md) goes through
all of it, from the key to the setup of the firmware; in short:

```
openssl req -x509 -newkey rsa:2048 -sha256 -days 7300 \
    -subj "/CN=Anna's key for Secure Boot" -keyout secure-boot.key -out secure-boot.crt
openssl pkey -in secure-boot.key | cargo xtask iso --sign-key - --sign-cert secure-boot.crt
```

* `secure-boot.key` is secret, like the two above, and the same is true for
  where it must not go. `cargo xtask` refuses a key that lies in a folder kept
  by Git. `secure-boot.crt` is for everybody.
* The variables `DUFFOS_SECURE_BOOT_KEY` and `DUFFOS_SECURE_BOOT_CERT` name the
  two files where the options do not. In this way the file must have no
  passphrase; the way through the standard input has the passphrase asked for
  by OpenSSL, and leaves no open key on a disk.
* If `DUFFOS_SIGNING_KEY` is set at the same time, `dist` and `update-file`
  want its passphrase from the same input, where there is none any more. Sign
  the `.dsu` afterwards, with `cargo xtask sign`.
* If this key is lost, make another one and put its certificate into the
  firmware as well; what is installed goes on starting. If somebody else has
  it, take its certificate out of the firmware.
* Whoever has Secure Boot on with a key of their own cannot use an update of
  the project: the firmware would refuse its kernel, and the computer would go
  back to the version before. Their updates are those they build themselves,
  with their own key for Secure Boot and the public half of their own signing
  key in `OF_DUFFOS`.
* The firmware checks the kernel and the boot manager with it, and nothing
  else: not the programs, not the settings, not the options of a start.

## Installing DuffOS

*Install DuffOS* is a program of the system that puts DuffOS on a disk of the
computer. What it copies is the system that runs, so it needs nothing but that:
DuffOS started from the ISO image in a CD drive or on a USB stick (see [Real
hardware](#real-hardware) for how it gets there), or a DuffOS on one disk that
is to go to another one.

**It has never run on a real computer**, and no real Windows and no real Linux
has ever stood beside it: the disks, the systems on them and the firmware were
those of the tests. Whoever tries it takes a disk that may be lost, or has a
copy of everything on it. In which order it is best tried is in
[TESTING.md](TESTING.md), section 6.

1. Start the computer from the medium. The live system has the icon *Install
   DuffOS* on its desktop; every system has the program in its Menu.
2. *Where should DuffOS go?* shows each disk with its size, how it is
   connected, and what is on it: "Windows, 2 more partitions", "empty".
3. *What should be done with this disk?* has the ways of the table below. One
   that cannot be gone is grey and says why.
4. *Ready to install* shows a picture of the disk as it will be, and below it a
   sentence for everything that will be done. What is lost comes first, in red.
   Nothing has been written until here, and *Cancel* ends the program. The boxes
   are here: *Take my files and settings along*, below it *And the accounts of all
   users, with their files* where others use the computer as well, *Use FAT32,
   so that other systems can read the files*, and *Encrypt the disk: nobody reads it
   without its password, you included* (see "What is on the new disk" below).
5. Only with that last box: *The recovery key of the disk* shows 40 letters and
   digits to be written down, *Type the recovery key* wants them back, and the
   system asks in a panel of its own for the password, twice.
6. While it works, a bar shows how far it is, and one can go on in other
   windows. *Cancel* stops it, after a question, until the files that start
   DuffOS are written; from there on it goes to its end.
7. *DuffOS is installed*: take the medium out, and *Restart now*. The new system
   asks for the password of the disk first, if it has one, and begins with a few
   questions (see [The first start](#the-first-start)).

| Way | What it does |
|---|---|
| *Use the whole disk* | Everything on it is erased. DuffOS makes an EFI partition, one for itself, and one for [swap](#swap) if the disk has 5 GB or more. The disk needs 512 MB at least |
| *Install beside what is there* | DuffOS goes into a free piece of the disk, and a slider says how much of it is taken; where there are several, *Another place* goes to the next one. Every partition stays as it is. A piece of 5 GB or more has room for swap as well. Later the computer starts DuffOS first, and at every start there are five seconds to choose the other system |
| *Repair the DuffOS that is there* | A volume that is damaged is put in order first; the plan says so, and the last page names what is gone and the folder with what has lost its place. Then the files that start it are written again. If it is the version of the medium, the files of the system are compared with those there as well, and the ones that differ are replaced. Another version stays what it is, and starts again with the files that are kept on its own volume; only if those are gone it becomes the version of the medium, and never an older one. Files, programs and settings stay, as far as the damage has left them. It cannot be stopped |
| *Repair it and bring DuffOS 0.7.0* | Is there only if the medium has a later version than the disk. The one that is there is repaired, the later one is written beside it, and the next start tries that; if it does not get to the desktop the computer goes back by itself, as after an [update](#starting-an-installed-system). It needs room for a whole version. If there is none, the DuffOS from before is repaired, and the last page says that it has not become newer, and why |

**What is on the new disk.** The volume of the system has [DuffFS](#dufffs), the
file system of DuffOS: a power cut does it no harm, and each file has an owner,
so that users can be kept apart. No other system can read it. Whoever wants that
Windows or a Linux beside it reads the files ticks *Use FAT32, so that other
systems can read the files*. Then there are no owners, and the plan says what a
power cut can cost. This is decided once: nothing changes a volume from one to the
other afterwards, neither an update nor a repair, and a DuffOS that was installed
on FAT32 before stays there.

**Encrypted or not** is decided once as well. The box *Encrypt the disk* (*Encrypt the
new partition*, where others stay on the disk, for those are not encrypted by it) goes
with DuffFS and not with FAT32: a mark in one takes that in the other away, since what
is encrypted no other system can read. It is never ticked beforehand. What it does is
in [An encrypted disk](#an-encrypted-disk).

If the room is large enough, a partition for [swap](#swap) goes behind it: as large
as the memory of the computer, with 512 MB at least and 8 GB at most, and never
more than a tenth of the room. With less than 5 GB of room there is none. The plan
says "A new partition of 2 GB is made for memory that is not in use for a while."
It cannot be left out in the program; that nothing is written there can be chosen
later, in Settings.

The box *Take my files and settings along* decides whether the new system gets
the files in `/Home`, the installed programs and the registry of the one that
runs. It is ticked when DuffOS runs from a disk, and not when it runs from the
medium. The language, the keyboard and the time zone go along in any case, so
whoever has read all this in Italian gets a system in Italian. The number by
which a computer knows its [backups](#backup) again does not: the new system asks
before it takes the backups of the old one for its own.

On a computer that has [users](#users) *my* means the one who is signed in: his
files and what he has set go along, and are those of the whole computer on the
new system, for that has no accounts yet. The plan says so ("The accounts are not
taken along: the new DuffOS asks at its first start who uses it."). If others use
the computer as well, there is a second box below the first one as long as that is
ticked: *And the accounts of all users, with their files*. It is never ticked
beforehand. With it the new system has the same users, who sign in with their
passwords as before, and each has his files, his settings and his Recycle Bin. What
the system keeps closed, keys and passwords for something else, stays behind in any
case, since a new disk that is not encrypted can be read in any computer.

**What is never touched.** Before the last "yes" nothing is written anywhere.
Then the program gets from the kernel the right to write to just those sectors
that the plan names, and every other write is refused, whatever goes wrong in
it. Beside another system these are the free piece, the partition table, and
the EFI partition: there it adds the folder `\EFI\DUFFOS`, and
`\EFI\BOOT\BOOTX64.EFI` only if there is none. No partition is moved, made
smaller or made larger, and no other file is changed. If the disk is not what
it was when the plan was made, nothing is done.

**Nobody erases a disk by mistake.** The program chooses nothing beforehand
that takes something from anybody. For a whole disk, an empty one as well, it
wants three things: a mark in the box *I understand that everything on this
disk is erased*, a click on *Erase and install*, and *Erase* in a panel that
names the disk and what is on it, where the keyboard is on *Cancel*. Pressing
Enter again and again goes no further than the plan, and two quick clicks go
one page further, not two.

**What is refused**, each with a sentence that says why:

| What | Beside what is there | The whole disk |
|---|---|---|
| the disk DuffOS is running from, and the medium the computer was started from | no | no |
| a disk that Windows uses together with others (a dynamic disk, a storage space) | no | no |
| a disk that cannot be read | no | no |
| a disk with BitLocker on it: Windows can ask for the recovery key when another system starts first | no; turn BitLocker off in Windows before | yes |
| files that go along and that the new volume cannot take: a name that is too long for DuffFS or that DuffOS allows nowhere, a file of more than 4 GB or a folder that is too full for FAT32. The sentence names the file | no | no |
| a partition table of the older kind (MBR), or one that is damaged in both its copies | no | yes |
| no free piece that is large enough: *Shrink Volume* in the Disk Management of Windows makes one, and the program for partitions of a Linux does | no | yes |
| less than 512 MB in all | no | no |

An encrypted DuffOS is not repaired from the medium: that would take its password, and
the program has no way to ask for it yet. The way *Repair the DuffOS that is there* is
grey then and says so.

**A disk that is open need not be closed before.** What is on a stick is opened
when it is plugged in. So with the plan the program has the volumes closed that
lie where it would write, and leaves the stick as it is; if somebody goes back or
closes the program, it opens them again. If another program has a part of the
disk, the plan says which one, and nothing is done.

Windows must not be asleep while DuffOS is installed beside it. With its fast
start it is, after every *Shut down*: start it once more and choose *Restart*
there. It keeps the local time in the clock of the computer and changes it twice
a year; where the program finds a Windows on any disk, the new DuffOS takes that
clock as the time of the place, in summer too (see [The network](#the-network)).
No real Windows has stood beside it, so this is reckoned and not tried.

**When something goes wrong.** Beside another system the partition table is
written after the files, so until then a power cut leaves the disk as it was,
and what is left of a try later is not in the way of the next one. A disk that
was to be erased has no way back: what was on it is gone, and the medium
installs once more. If the disk is pulled out or fails, the last page says what
became of it. If the firmware does not take the entry that starts DuffOS, the
page says that too; the boot manager makes it at its first start. What was done
is in the log, a line for each step.

**On a computer that has [users](#users)** the system asks for an administrator
as soon as the program starts, for it has to look at the disks ("Look at the
disks, and install DuffOS on one"). So whoever has come as far as the box for the
accounts of all users may read their files.

**Secure Boot.** The plan says how it stands: whether the firmware asks for
signatures, and whether what is installed has one. If it does and nobody has
signed this DuffOS, the computer will not start it until Secure Boot is off,
and the plan says that too. A certificate that the medium has goes along, as
`\EFI\DUFFOS\duffos.cer` (see [docs/SECURE-BOOT.md](docs/SECURE-BOOT.md)).

How the computer starts afterwards is in [Starting an installed
system](#starting-an-installed-system).

### The first start

A DuffOS that has just been installed knows nothing about the one who uses it, so
it asks. A window with the title *Welcome* (the program `welcome.app`) opens in the
middle of the screen **before the icons of the desktop show**, and has a page for
each question:

| Page | What it asks |
|---|---|
| *Welcome to DuffOS* | the language; the window speaks it at once, and the keyboard that goes with it is proposed |
| *Which keyboard do you have?* | the layout, with a field below the list that shows what the keys type |
| *Where are you?* | the place, or *Automatic*, with the time that the clock will show (see [The network](#the-network)) |
| *Who uses this computer?* | *I want an account*, with a name, a picture, and the password, for which the system asks in a panel of its own; or *Go on without an account*. The first user is an administrator |
| *What is this computer called?* | its name on the network; from *Anna* it makes `anna-duffos` |
| *Light or dark?* | the look of the windows |
| *DuffOS is ready.* | shows what was chosen, and has the button **Start** |

*Back*, *Next* and *Later* always stand in the same place, and dots say which page
it is. Every answer holds as soon as its page is left, and all of it can be changed
in Settings afterwards.

***Later* asks again at the next start.** So does the Escape key, so does the
button that closes the window, and so does a computer that is switched off in the
middle: what was chosen until then stays, and an account that was made is there.
Its user signs in, and the guide goes on for him without the page about the user.
Only *Start* on the last page ends the asking for good. Whatever becomes of the
guide, the icons of the desktop come when it has ended.

**Who is asked, and who is not.** *Install DuffOS* leaves a wish behind on the new
disk, and nothing else does:

| What was taken along | What the guide asks |
|---|---|
| nothing, or the files of a system that runs from the medium | everything |
| the files and settings of the one who is signed in, on a computer with users | only who uses the computer |
| the accounts of all users, or everything of a computer without accounts | nothing: whoever set that up has answered already |

Where the old system had still something to ask, because somebody had said *Later*
there, that goes along with the settings, and the new one asks it.

So an image and a live medium ask nothing, and neither does a system that was
there before and is brought up to date. On a computer with users the guide opens
for an administrator only, once he has signed in, since what it asks concerns the
whole computer; in safe mode it does not open. The wish is the key `system/first
start` of the registry. The program is no entry of the Menu. Whoever starts it
from `/System/Apps` goes through the same pages, without the one about the user if
there are accounts.

If the disk is full, the guide says on the page what could not be written down; the
answer holds until the computer is switched off, and the next start asks again.

## Using DuffOS

After the boot log the desktop appears: a calm background with a few icons
at its right edge and a taskbar along the bottom. No window is open: the
system starts no program by itself. The Menu and the icons open them.

![The desktop as the system starts: seven icons and no window](docs/desktop-start.png)

On a computer that has [users](#users) somebody signs in before that, and on one
that DuffOS was installed on a moment ago a guide asks a few questions first (see
[The first start](#the-first-start)).

(If the desktop does not come, or cannot be read, there are starts for that: see
[Safe mode](#safe-mode) and [Recovery](#recovery) below.)

A little later, with a File Explorer, a Command Prompt and Notepad open:

![The DuffOS desktop with a File Explorer, a Command Prompt and a Notepad](docs/desktop.png)

The Menu has thirteen programs of the system: **Notepad**, **File Explorer**,
**Command Prompt**, **Calculator**, **Player**, **Camera** (see
[Camera](#camera)), **Settings**, **Task Manager**, **Registry Editor**,
**Disks** (see [Disks](#disks)), **Backup** (see [Backup](#backup)), **Install
DuffOS** (see [Installing DuffOS](#installing-duffos)) and **Programs and
Updates** (see [Programs and Updates](#programs-and-updates)). Three more come
with a file: **Archive** opens when an archive is opened, **Pictures** with a
picture, and the **PDF Viewer** with a PDF document. **Recovery** comes with a
start that was asked for it, and **Welcome** with the first one. Each runs in a
window of its own. Player, Camera and those from Settings on have
one window each, and opening one again brings that window to the front, with the
file if it was opened with one; the others can be open several times. Twelve
programs with a window can be open at once. More programs
can be installed; see [Programs](#programs) below. A program can also open more
than one window, up to eight; of these only the PDF Viewer does, for the
licences of what others have written.

**Windows**

| To | Do this |
|----|---------|
| bring a window to the front | click anywhere on it, or its button on the taskbar, or press Alt+Tab: it goes to the window that was in front before, and with Alt held down every further Tab goes one window further back (Shift turns the direction around) |
| move it | drag the title bar |
| change its size | drag an edge or a corner |
| give it half of the screen, or a quarter | drag it by its title bar until the pointer is at the left or the right edge: an outline shows where it will go, and letting go puts it there. Near a corner it is a quarter, at the top all of the screen. With the keys: the Windows key with Left or Right, and then with Up or Down for a quarter |
| give it back the size it had | drag it away by its title bar, or the Windows key with Down: from a half it goes to the lower quarter first |
| make it fill the screen, and go back | double-click the title bar, or the middle button at its right end. The Windows key with Up fills the screen as well: from a half it goes to the upper quarter first |
| put it away without closing it | the left one of the three buttons, or a click on the taskbar button of the window in front, or the Windows key with Down when the window has the size of its own |
| close it | the right one of the three buttons, or Alt+F4 |
| see the desktop behind all of them | Ctrl+Alt+D, or the Windows key with D, or *Show the desktop* in the menu of the taskbar: the windows are put away and the keyboard goes to the icons; the same again brings back the windows that were put away |

A window that holds work that is not saved asks first: *Save*, *Don't
save* or *Cancel*.

Whoever moves windows to the edges and does not want them to take places
there can switch that off for the mouse: *Settings*, *Taskbar*, *Windows
snap to the edges of the screen*. The keys always do it.

**The taskbar**

* **Menu**, at the left end (or the Windows key, pressed and let go alone, or
  Ctrl+Esc): opens the programs (Notepad, File Explorer, Command Prompt,
  Calculator, Player and Camera, then the programs that were installed, then
  Settings, Task Manager, Registry Editor, Disks, Backup, Install DuffOS and
  Programs and Updates), and restarts or shuts down the computer. On a computer with [users](#users) it also locks the screen and
  signs out. If there are more programs than the screen has room for, they move: with the wheel, with a
  click on the arrow above or below them, or with the keys. In every menu the arrows, Home, End
  and the page keys move the mark, a letter goes to the next item that begins with it, and Enter chooses.
  While it is open it stays as it is when a setting changes that it
  does not show; it closes when what it lists changes, such as its programs or
  the language.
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
  window, Escape puts the panel away. The pictures stand in several rows
  if there are too many for one. *Settings* can give every window a
  button of its own instead.
* A window can be a tool of another one, if its program wants it so: it stays
  in front of that one, is put away and comes back with it, and has no button
  and no picture of its own.
* The sign of the network, left of the clock: a small picture that says how
  the network stands (connected, the cable out, no address, no adapter). The
  pointer resting on it says the same in words, with the address of the
  computer; a click opens *Settings* on its page *Network*.
* A loudspeaker, left of that, on a computer that DuffOS can play sound on: the
  more waves, the louder, and a cross while it is silent. The pointer resting on
  it says how loud and on what ("Line output: 60 %"), the wheel over it makes it
  louder and softer, and a click opens its panel (see **How loud it is** below).
* A battery, left of the loudspeaker, while there is one in the computer: how
  full it is, with a bolt while the computer is plugged in. At 10 % and below it
  has the colour of danger and, without the plug, an exclamation mark; one that
  gives no values is struck through. The pointer resting on it says how long it
  lasts ("Battery: 87 %, 2 h 55 min left"), and a click opens *Settings* on its
  page *Power*, where a switch puts the per cent beside the sign.
* The words *Safe mode* at the left of the clock, in a start that is one.
* A bell, left of those signs, only while there are notifications that left
  the screen and that nobody has seen in the list yet. The pointer resting
  on it says how many.
* The layout of the keyboard, in two or three letters (US, INT, UK, IT, DE,
  FR, ES), left of the other signs, and only while there is another layout to
  change to. A click changes to it, as the Windows key with the space bar
  does (see **The keyboard** below).
* A red camera, left of all the others, as long as any program has a camera. The
  pointer resting on it, or a click, says which one ("The camera is on: Camera").
  The system puts it there, and no program can cover it or take it away (see
  [Camera](#camera)).
* The clock, with the date, at the right end. A click on it opens the list
  of the notifications. *Settings* can leave the date out. On a network with
  a time server it shows the time of that server (see [The
  network](#the-network)); without one, *Settings* sets it by hand, on the
  page *Date and time*.

![Three File Explorer windows behind one button of the taskbar](docs/taskbar-preview.png)

**How loud it is.** A click on the loudspeaker opens a panel above it, which
closes with Escape or a click anywhere else:

| To | Do this |
|----|---------|
| make everything louder or softer | the slider, the wheel, or Left and Right, 5 % at a time; Page Up and Page Down go 20 %, Home and End to the ends |
| hear nothing, and hear it again | the small loudspeaker at the left of the slider, or `M`; the volume stays what it was |
| choose what the sound comes out of | the lines below the slider, which are there only when the computer has more than one output that something can be heard on |
| go to the page of Settings | *Sound settings...* |

The keys for louder, softer and silent, on a keyboard that has them, work in
every program, and go on while they are held. The volume shows for two seconds
then, and a short tick lets one hear it. Louder ends the silence too; softer
does not. Headphones have a volume of their own, because they are at the ear.
What is plugged in is used by itself until somebody chooses something else, and
what was chosen is used whenever it is there. All of that is there again after
the next start.

The keys for music (play and pause, the next one, the one before, stop) go to
the program that has played something last, whichever window is in front.

**Notifications.** What the system or a program has to tell while the user
is busy with something else comes up in a panel at the lower right, with the
picture and the name of the program: a timer that is over, a program that
was installed while another window was in front, a disk that is nearly full
or that was damaged and has been repaired. Up to three stand above each
other. Each goes after eight seconds, but not while the pointer is on one of
them; one about something that is wrong stays until it is answered.

| To | Do this |
|----|---------|
| go to what it is about | click it: the window of the program comes to the front, or the program is started again if it has ended. A program that has no window can say with its notification what is to be opened by a click, and is started with that. Any other notification only goes away |
| put it away | the cross that it shows under the pointer |
| see the last ones | click the clock, or press the Windows key with N: the list, with the date above it and the newest at the top. The arrow keys, Tab and the wheel go through it, Enter does what a click does, Delete throws one away, *Clear* all of them |
| not be disturbed | *Do not disturb*, the switch at the foot of the list: nothing comes up any more, and the bell and the list tell what there was |

The list holds the last fifty and is empty again after a restart. *Do not
disturb* is kept, in the registry (`system/notifications/show = no`). A
program can tell five things within ten seconds and is refused what goes
beyond that, so that one with a mistake in it does not flood the screen.

**The icons on the desktop.** What is on the desktop is what is in the folder
`/Home/Desktop`: every file and every folder there is an icon, and a file that
any program puts there appears at once. A new desktop has seven, all of them
shortcuts: Computer (the disks), Home, Documents, Notepad, Command Prompt,
Settings and Recycle Bin. A live system, from the ISO image, has an eighth,
*Install DuffOS*. The icons stand in the cells of a grid, from the upper right
corner down, and they are arranged as on any desktop: chosen one or several at
a time, dragged to other places, named, copied, moved and deleted. An icon that
is dragged goes with the pointer, faint, and stands in the cell nearest to
where it is let go; the columns of the grid reach from the right edge of the
screen to the left one, whatever size the screen has.

| To | Do this |
|----|---------|
| choose an icon | click it; or, with the keyboard on the desktop, the arrow keys, or the first letter of its name |
| choose several | Ctrl and a click takes one more in, or out; Shift and a click takes everything from the last one to this; dragging across the background draws a frame, and what it touches is chosen. With the keys: Shift and the arrow keys; Ctrl and the arrow keys move the mark, and the space bar takes the marked icon in, or out; Ctrl+A is all of them |
| open what is chosen | double-click it, or press Enter, or *Open* in its menu; up to eight things at once |
| move what is chosen | drag it to other cells, or press Alt and an arrow key. Dropped onto a folder, or onto a shortcut to a folder, it is moved into that folder; dragged into a window, it goes where it is let go (see **Dragging** below) |
| give an icon another name | F2, or *Rename* in its menu: the name is typed under the icon. Enter takes it, Escape leaves the old one |
| copy, cut, paste | Ctrl+C, Ctrl+X, Ctrl+V, or the menus; the File Explorer and the desktop paste what the other has copied |
| put a shortcut to something on the desktop | in the File Explorer, *Shortcut on the desktop* in the menu of a file, a folder or a program; or copy the things, and choose *Paste shortcut* in the menu of the desktop: one shortcut for each, and the things stay where they are |
| delete what is chosen | Delete, *Delete* in the menu, or drag it onto the Recycle Bin: it goes to the bin, without a question. Shift and Delete delete for good, after one question for all of it |
| make a folder or a text file | *New* in the menu of the desktop, then *Folder* or *Text file*; or Ctrl+Shift+N for a folder: the new thing stands where the menu was asked for, with its name ready to be typed over |
| put the icons in order | *Sort by* in the menu of the desktop, then *Name* or *Kind* |
| see what there is to know about what is chosen | Alt+Enter, or *Properties*: of one thing, or of several counted together |
| open the menu with the keys | Shift+F10: the menu of what is chosen, or of the desktop |
| give the keyboard to the desktop | click on the background, or press Ctrl+Alt+D |
| choose nothing | click on the background, or press Escape |
| read the folder again | F5, or *Refresh* in the menu of the desktop; the desktop follows what happens in the folder by itself |
| take the icons away, or bring them back | *View* in the menu of the desktop, then *Show the icons*, which has a mark beside it while they show; or the switch in *Settings* |

An icon stays where it was put, also after a restart: the registry holds
the cell of each (`apps/desktop/places`). A file that any program puts
into the folder takes the next free cell and moves nothing. On a smaller
screen an icon whose cell is not there stands in the nearest free one, and
is back in its own when the screen is large again. Should there be more
icons than cells, the menu of the desktop says how many are not shown
(*Open the folder Desktop (3 more there)*), and the File Explorer shows
them all.

![Two folders and two text files made on the desktop, three of them chosen with a frame](docs/desktop-icons.png)

**Shortcuts.** A shortcut is a small text file whose name ends with
`.link`. Its first line says that it is one, and the second where it
leads: to a program, by the name the registry knows it by, or to a file
or a folder, by its path.

```
/Home/Desktop> cat Notepad.link
DuffOS shortcut 1
program = notepad
/Home/Desktop> echo DuffOS shortcut 1 > Photos.link
/Home/Desktop> echo target = /Home/Pictures >> Photos.link
```

Opening a shortcut opens what it leads to, on the desktop and in the File
Explorer alike. It has the picture of that thing, on the desktop with a
small arrow in the corner and without the ending in its name. A shortcut
whose program or target is not there is shown with a warning in place of
the arrow. Opened, it says what is missing and offers to delete the
shortcut, which then goes to the Recycle Bin; kept, it is a good shortcut
again the moment the thing is there.

Nobody has to write that text by hand. There are four ways to a shortcut
on the desktop:

| Where | How |
|-------|-----|
| the File Explorer | *Shortcut on the desktop*, in the menu of a file, a folder or a program |
| the desktop | *Paste shortcut*, in the menu of the desktop: a shortcut to each thing that was copied or cut, where the menu was asked for. The things themselves stay where they are |
| the Installer | the box *Put a shortcut on the desktop* at the lower left of its window, when it asks about a program that is new. It is ticked |
| Settings, *Apps* | **Put on the desktop**, for the program that is marked in the list of what was installed |

A shortcut to a program names the program, not its file, and is called as
the program calls itself (*Notepad*, not `notepad.app`): it goes on
working when a newer version is installed. A shortcut to a shortcut leads
where that one leads. Where a name is taken on the desktop, the new
shortcut gets a number: *Notepad 2*.

Should one of the seven icons of a new desktop be gone, **Put the standard
icons back**, at the foot of the page *Desktop* of Settings, writes it
again: those that are missing, and no other. What counts is where a
shortcut leads, not what it is called, so an icon that was given another
name is not written a second time.

**The Recycle Bin.** What is deleted on the desktop or in the File
Explorer is not gone: it goes to the Recycle Bin, without a question. In
the File Explorer the line at the bottom says so ("Moved 3 things to the
Recycle Bin."), and the icon of the bin on the desktop shows whether
something is in it.

![The Recycle Bin with the three things that were deleted on the desktop, and the menu of one of them](docs/recycle-bin.png)

| To | Do this |
|----|---------|
| delete what is chosen | Delete, *Delete* in the menu, or drag it onto the icon of the Recycle Bin |
| see what was deleted | open the Recycle Bin: the icon on the desktop, or the place in the File Explorer. The list says what each thing is called, where it was, how large it is and when it was deleted; two things of one name lie in it side by side |
| bring a thing back | *Restore* in its menu: it goes back to the folder it was in, and the folder is made again if it is gone. If something with its name is there by now, the question is whether to keep both; the one that comes back is then called "letter - restored.txt" |
| delete a thing for good | in the bin: Delete, or *Delete for good...*; anywhere else: Shift and Delete. Both ask first, and say how much goes |
| empty the bin | *Empty the Recycle Bin...* in the menu of its icon, or in the menu of the empty part of its list. It asks first, with how many things there are and what they hold |

A thing in the bin is not opened, named or copied: it is brought back
first ("This is in the Recycle Bin. Restore it first."). Nothing is ever
taken out of the bin by the system, and there is no limit to what it holds
beside the room on the volume; a thing in the bin takes the room it took
before.

The bin takes what is deleted on the desktop and in the File Explorer, and
nothing else: `rm` at the prompt deletes for good, as it always did, and
so does a program that removes a file by itself. Three things are deleted
for good from the desktop and the File Explorer too, after the question,
because the bin cannot take them:

* what lies under `/System` and `/Apps`, the system and the programs that were
  installed, the bin itself among them;
* what lies on another disk than that of the system, a stick for example, for
  the bin is a folder of the system's: "Do you want to delete plan.txt? It
  cannot be brought back. Things on STICK do not go to the Recycle Bin.";
* anything at all on a volume that is full to the last piece, where the bin has
  no room for the two small things it writes for each thing it takes; then the
  question is "The volume is full: letter.txt cannot go to the Recycle Bin.
  Delete it for good?".

In the first two places the menu says *Delete...*, with the dots of something
that asks first. What is dragged onto the bin from another disk is asked about
in the same words.

The bin is the folder `/System/Recycle`. Each thing in it has a number, a
folder of that number in which it lies under its own name, and a record of
three lines beside it:

```
/System/Recycle> ls
       <DIR>  7
          69  7.txt
/System/Recycle> cat 7.txt
DuffOS recycle 1
from = /Home/Documents/letter.txt
when = 2026-12-08 14:03:22
/System/Recycle> ls 7
           9  letter.txt
```

Every step of deleting, bringing back and emptying can be the last one
before the power goes, and what it leaves says by itself what it is. The
Desktop tidies the bin when it starts, by three rules, and writes a line
in the log if it found something ("Tidied the Recycle Bin (1 record with
nothing to it removed)"): a record with nothing in its folder is removed
with the folder; an empty folder without a record is removed; a folder
that holds something and has no record that can be read is kept, and what
it holds is listed without a past ("Not known") and comes back to `Home`.
Nothing that was deleted is lost for want of a record.

**Sticks and other disks.** A stick that is plugged in while the computer runs
is opened by itself, and a notice says so: "STICK was opened. Click here to see
what is on it." What was there when the computer started, another partition of
the disk or a second one, stays closed until somebody opens it.

*Computer* in the File Explorer has a card for each: first the disk DuffOS runs
from, then the others that stay in the computer, and under *Removable disks*
those that are plugged in. A disk with several partitions has a card for each
that can hold files; what only a system wants to know of, such as the partition
a computer starts from, is not shown. A card has the name of the disk, a bar
and the room that is left on it, and the bar is red when less than a tenth is
free. Where files cannot be opened and saved as usual, words stand there
instead: *Not opened*, *Locked*, *Format NTFS, cannot be read*, *Unknown format,
cannot be read* or *Not formatted*; *Can only be read* or *Damaged: can only be
read* on one that is open; and *Being checked: 41%*, with a bar for the check.

| To | With the mouse | At the prompt |
|----|----------------|---------------|
| see what there is | *Computer*, at the left of the File Explorer | `disks`: the volumes with their names, formats, sizes and folders; with `-a` also what is for a system only, what is empty and what DuffOS does not know |
| open one | one click on its card | `disks -o STICK` |
| take a stick out | the picture at the right edge of its card, or *Safely remove* in its menu; then wait for "STICK can be taken out now." | `eject STICK` |
| see whether one is damaged | *Check...* in its menu. It says how far it is, and can be hidden meanwhile; nothing on the disk can be opened until it is done, and then what was found is said | `check STICK` |
| repair one that is | **Repair...**, which stands beside what the check has found | `check --repair STICK` |
| divide one, or format it | *Manage disks...* in the menu beside the cards opens [Disks](#disks) | |
| know more about one | *Properties*, or Alt+Enter: the name, the format, where it is, how it stands, what it contains (unless there are files of other users on it), its size and the room on it | `disks` |
| have nothing opened by itself | *Settings*, *System*, the switch *Open disks that are plugged in* | `reg set system/storage/open removable disks = no` |

With the keyboard the arrow keys go from card to card, Enter opens one,
Backspace leads back to them, and Shift+F10 opens the menu. From one disk to
another files are carried like everywhere else, and then they are **copied**;
with Shift held they are moved (see **Dragging** and **Copy and paste** below).
The panels in which a program opens or saves a file have *Computer* above the
top of a disk as well.

* **Nothing on a stick is ever started by itself**, and no program on it comes
  into the Menu.
* DuffOS reads and writes FAT32, as most sticks have it, and its own DuffFS. A
  stick with something else (NTFS, exFAT, the file systems of Linux) is left
  alone, and a notice names the format. [Disks](#disks) can format it, which
  erases what is on it.
* A volume has the name it was given, or that of its disk: "Disk 1", or "Disk 1
  partition 2". Where two are called the same, the second is "STICK 2".
* Whatever is open has its files in the folder `/Volumes/<name>`, for every
  program and for every command. That folder is for whoever types: the File
  Explorer shows the disks instead, and the way to a file on a stick is
  *Computer*, *STICK* and the folders below it.
* ***Safely remove* closes every volume of that disk.** The stick is gone from
  the list then, whether it is still plugged in or not; to have it back, pull
  it out and plug it in again. If a program is still at work with something on
  it, or if it is being checked, a message says so, and it stays open.
* **Cards.** A card is opened when it is put into a reader, and is gone when it is taken
  out; a reader with several slots shows each card as a disk of its own. A card that is
  changed for another one, also in the middle of a copy, is a new disk: nothing that
  was meant for the first one gets to it.
* **A stick or a card whose switch against writing is on** can be read, and the
  File Explorer, *Properties* and Disks say that it is write-protected. What would have
  to be put in order on it is so in memory alone. After the switch was moved it is
  opened anew. DuffOS itself starts from such a stick too, and says that nothing can be
  saved.
* **A disk with two partition tables that contradict each other** is not opened, and a
  notice says why: whichever of the two one believes, the other may be in the way of
  what is written. Such a disk was divided anew by a system that left the old table.
* **A stick can be pulled out at any moment.** Whoever is copying to it is told
  that the device is no longer connected, and a notice says so if something may
  be missing. What was written in the last seconds may not be on it. When it
  comes back it is checked first. *Safely remove* avoids all of that.
* A window that shows a stick goes back to the disks when the stick goes, and
  the line at its bottom says "The disk STICK was taken out." Notepad keeps the
  text, and saving says that the disk is not there and offers **Save as...**;
  Pictures keeps the picture, and Archive its list. Player plays to its end what it has read already, names one
  song and stops, and plays the same list again when the same stick is back. A shortcut to a file on the stick says
  that the disk is not open, and works again when it is.
* **If a part of a folder cannot be read you are told.** The File Explorer shows what is left, with a line above it:
  *Something in this folder cannot be read and is missing here.* A copy takes what can be read and names at the end
  what is missing. To move such a folder to another disk, or to delete it, is refused: what cannot be seen would
  be gone. Copy it, then have the disk repaired. At the prompt `ls`, `find`, `grep -r` and `cp -r` say it on a line of its own and end with an error
  code; and [Backup](#backup) says that files can be missing, and deletes no older backup then.
* A volume that is damaged can be read and not written to, until it is repaired.
  A check says beforehand what a repair would do: which files would lose their
  end, and what has no folder any more. That goes to `/Recovered` on that volume, with a report in words,
  `report.txt`: what was damaged, what is gone, and what has another name or place now. With users only an administrator can
  read it, for it has the names of everybody's files. **A full disk can be repaired too**: DuffFS keeps 32 KB aside
  for that. Where that is not enough damaged files are deleted to make room, but only if somebody has agreed to it, by *Repair...*
  after a check that has named them, or by asking for a check of the disk of the system. What cannot be saved is lost:
  so nothing is repaired without being asked for, and with [users](#users) an
  administrator is asked as well (at the prompt after `admin`). To open a disk,
  to check it, to copy from it and to it and to take it out takes none; that
  nothing is opened by itself is a setting of the whole computer, and does. The
  disk of the system is not checked while it is in use, but when the computer
  starts, if it has to be or if somebody has asked for it (see [The next
  start](#the-next-start)).
* What is deleted on another disk does not go to the Recycle Bin (see above).
* The partition that a computer was started from is never opened, and a live
  system leaves the disks of the computer alone until somebody opens one. So
  the files of a DuffOS that does not start any more can be copied to a stick
  from the ISO image.
* *Locked* is for a volume that DuffOS has encrypted: a stick or another disk that
  *Install DuffOS* has put an [encrypted DuffOS](#an-encrypted-disk) on. **Open** has
  the system ask for its password or its recovery key; no program hears what is
  typed. Then it is like any other volume, until it is ejected, pulled out, or
  **until somebody signs out**: the next user has to know the password himself.
  Locking the screen closes nothing. What Windows or Linux has encrypted has a format
  that cannot be read (BitLocker, LUKS).
* **No stick from a shop has been in DuffOS yet**, only those of an emulator.

**The keyboard.** A layout says what the keys type. There are seven, and they
are those that Windows has under the same names:

| Name | In the registry | Sign | What to know |
|------|-----------------|------|--------------|
| US | `us` | US | in use while nothing else was chosen |
| US International | `us-intl` | INT | the American keys; `'`, `"`, `` ` ``, `~` and `^` wait for a letter to put an accent on |
| UK | `uk` | UK | |
| Italian | `it` | IT | AltGr with `ì` types `~`, and AltGr with `'` types `` ` ``: on Windows these two cannot be typed, and the Command Prompt needs them |
| German | `de` | DE | |
| French | `fr` | FR | |
| Spanish | `es` | ES | |

*Settings* has the list of those one wants, on its page *Keyboard*: the one
at the top is in use, and the Windows key with the space bar changes between
the first two. All keyboards of the computer have the same one. An accent
that waits for its letter shows nothing until that comes; a blank types the
accent alone. With Caps Lock the letters with an accent are large ones too:
`È`, `É`, `Ò`, `À` and `Ù` on an Italian keyboard.

**The mouse.** A double click opens things, dragging moves, resizes and
selects, the wheel scrolls what is under the pointer. The button "back" at
the side of a mouse does what Alt and the arrow to the left do: in the File
Explorer it goes back. The right button opens a menu that belongs to what it
is pressed on:

| Pressed on | The menu offers |
|------------|-----------------|
| the desktop | View (Show the icons), Sort by (Name, Kind), Refresh, New (Folder, Text file), Paste, Paste shortcut, Open the folder Desktop, Settings. With the icons hidden: View, Refresh, Open the folder Desktop, Settings |
| an icon on the desktop | Open, Cut, Copy, Rename, Delete, Properties |
| the icon of the Recycle Bin | the same, and Empty the Recycle Bin |
| one of several icons that are chosen | the same for all of them, without Rename |
| a title bar, the taskbar button of a single window, or the small picture of a window | Restore, Minimize, Maximize, Close |
| a taskbar button that stands for several windows | New window (not for a program that can only be open once, or that opens its windows itself), Close all windows |
| the empty part of the taskbar | Task Manager, Show the desktop |
| a file or a folder | Open, Open with (a file), Cut, Copy, Shortcut on the desktop, Compress to ZIP, Rename, Delete, Properties; for an archive *Extract here* and *Extract to "name"* in place of *Compress to ZIP* |
| several things in a folder | Open, Cut, Copy, Compress to ZIP, Delete, Properties, for all of them |
| the empty part of a folder | New folder, New text file, Paste, Refresh, Properties |
| a disk, under *Computer* | Open, Safely remove (one that can be taken out), Check, Properties |
| the empty part beside the disks | Refresh, Manage disks |
| a thing in the Recycle Bin | Restore, Delete for good, Properties |
| the empty part of the list of the Recycle Bin | Empty the Recycle Bin, Refresh, Properties |
| a heading of the file list | the order of the list |
| a place in the sidebar of the File Explorer | Open, Open in a new window; for *Computer* also Manage disks |
| text in Notepad or in a text field | Undo, Redo, Cut, Copy, Paste, Select all |
| the Command Prompt | Copy, Paste, Select all |
| a row of the Task Manager (also Shift+F10) | Switch to, End task; for a program also Low priority and Normal priority, with a mark beside the one it has |
| a question or a message | its answers: *Save*, *Don't save*, *Cancel*, ... |
| the panel that chooses a file | Open or Save, Go up one folder, Cancel |

What cannot be done at the moment is shown pale. Escape, or a click
somewhere else, closes a menu. The keys that do the same as an item stand
at its right (*Ctrl+V* beside *Paste*); the switch on the page *Keyboard*
of *Settings* takes them out of every menu, and the keys go on working.

An item with an arrow at its right has a menu of its own, which opens
beside it when the pointer rests on the item, or at a click: *New* in the
menu of the desktop holds *Folder* and *Text file*. With the keys, the
arrow to the right or Enter opens it, and the arrow to the left or Escape
puts it away again.

**The touchpad.** One that says where the fingers are is more than a mouse:

| With the fingers | What it does |
|---|---|
| move one | the pointer goes with it, the further for the same way the faster the finger is |
| tap | a click; with two fingers the right button, with three the middle one |
| tap, and put the finger down again at once | drags, a window or across a text, until the finger is lifted |
| move two | scrolls, and what is in the window goes the way the fingers go |
| press the pad | the left button for as long as it is pressed; in the lower right corner, or with two fingers side by side, the right one. Buttons beside a pad are the left and the right one |

The ball of the hand and a thumb that rests on the pad do nothing, and neither does
a touch while somebody types and for 0.4 seconds after. On the page *Mouse and
touchpad* of Settings the speed is chosen, tapping is switched off, the contents are
made to go the other way, and the pad is made to listen during typing. That is each
user's own. *Left-handed* there is for the mouse alone.

This is for touchpads that follow Microsoft's description of a *precision touchpad*,
as nearly all laptops have them since about 2015, over USB or over I2C, a bus inside
the computer. Every other one is the mouse that it plays, and does what it does by
itself. **No hand has ever tried it**: how fast the pointer is, how long a touch is a
tap, how far two fingers go for a line, all of that was chosen on paper.

**What takes longer than a moment** (copying, moving, deleting, emptying the bin) gets a small window with a bar, the name of
the file and **Cancel**, in the File Explorer and on the desktop. On the desktop one can go on meanwhile, and up to four such
things go on at once; the File Explorer does one after the other. Cancel, Escape and the X stop it, and what was stopped is said: a copy
leaves nothing half there, and what was to be moved to another disk is still where it was. Once everything has arrived and is
only being taken away from where it was, Cancel is grey: stopping then would leave it in both places.

**Accents.** A letter and an accent behind it, as a Mac writes them, are drawn as one sign, and the caret goes
over both: all letters of Latin-1 and Latin Extended-A. Names and texts stay on the disk as they are.

**Copy and paste.** Ctrl+C, Ctrl+X and Ctrl+V work in every program and in
every text field, and what is copied in one program can be pasted in
another: a line from the Command Prompt into Notepad, a path from Notepad
onto the command line, a file name into the search box. Files that were copied
are copied where they are pasted, and files that were cut are moved there, on
the same disk or on another one. Ctrl+Shift+V moves what was copied on another
disk. In the File Explorer, Escape breaks off what takes too long: what was
done until then stays, and nothing is left of the file or folder that was on
its way. If it was a move, pasting once more moves the rest.

**Dragging.** Files and folders are carried from one window to another
with the mouse: out of the list of a File Explorer and off the desktop,
into either, and onto a program. Press on a thing, or on one of several
that are chosen, and move the pointer with the button held: the things go
with the pointer, and beside it are the picture of the thing and its name,
or "3 things". The system carries them and every program takes part in
the same way, so that what is said here holds wherever the things come
from and wherever they go.

![A file dragged out of a File Explorer onto the desktop: its name goes with the pointer, and the cell that would take it is lit](docs/drag.png)

The place that would take the things lights up, and a sign beside the
pointer says what letting go would do: nothing more for a move, a plus for
a copy, a crossed circle where nothing takes them.

| Let go | And |
|--------|-----|
| in the list of a File Explorer, on a file there, or on a heading | the things are moved into the folder that is shown, and are what is selected there; if they come from another disk, they are copied |
| on a folder, or on a shortcut to one, in a list or on the desktop | the same, into that folder |
| on a disk, under *Computer* | they are put at the top of that disk, if it is open |
| on a place at the left of the File Explorer | into that place |
| on the Recycle Bin, at the left of the File Explorer or on the desktop | what Delete does: they go to the bin, with the record that brings them back; what comes from another disk is deleted for good, after a question |
| on the desktop, where no icon is | into `/Home/Desktop`; the icon stands in the cell it was let go over, also after a restart |
| on the icon of a program, or of a shortcut to one | the files are opened with that program; up to eight, and no folder |
| on Notepad | the file is opened, after the question about changes that are not saved; one file, and no folder |
| on Pictures | the picture is shown; one file, and no folder |
| on Player | the files, and what is in the folders, are played in the place of what is in its list |
| on the PDF Viewer | the document is opened in place of the one that is shown; one file, and no folder |
| on Archive | the things are put into the archive, into the folder of it that is shown |
| on Programs and Updates | a file with a new version of DuffOS (`.dsu`) is looked at |
| on the Command Prompt | the path is written at the prompt, in quotes if it holds a blank or a sign that would mean something there: type `cat `, let a file go, press Enter |
| on Settings, the Task Manager, the Calculator, a title bar, the taskbar | nothing: the crossed circle |

**On one disk letting go moves, and to another disk it copies**, so that a
stick that is taken along does not take the only copy with it. With Ctrl held
when the button is let go the things are copied in any case, and with Shift
held they are moved to another disk as well: they are taken away from the first
only when they are safe on the second. The sign beside the pointer says which
it is. Escape carries them no further, and so does letting go where nothing
takes them: everything is as it was, and what was chosen is still chosen.
Nothing is taken where the thing already is, and a folder goes neither into
itself nor into a folder inside it. A name that is taken, or a volume that is
full, is said with the words Paste has for it. The window the things went to
comes to the front.

A window that is covered, or was put away, is reached on the way: rest on
its button on the taskbar, and it comes to the front. A button that stands
for several windows shows their pictures, and resting on one of them
brings that window. The list of the File Explorer moves by itself while
the pointer rests at its upper or lower edge with something carried, so
that a folder out of sight can be reached. An icon of the desktop that is
dragged on the desktop goes to another cell, as before.

Nothing is dragged out of the Recycle Bin, text is not dragged yet, and
the right button drags nothing. Whatever a drag does, the keys do too:
Cut or Copy and Paste, Delete, *Open with*.

**Switching the computer off**

*Shut down* and *Restart* are in the Menu, and `shutdown` and `reboot` do the
same at the prompt. **The power button of the computer does what *Shut down*
does**: a program with work that is not saved asks about it first, and *Cancel*
leaves the computer on. While a shutdown is on its way another press changes
nothing about it, and a press before the desktop is there is forgotten: it can
be the one that has switched the computer on. If no desktop comes, the button
is still there to shut the computer down with. Whoever holds it down for some
seconds switches the computer off without the system, and nothing is saved.

What the computer does when it comes back can be said beforehand, for one
start: with a word behind the command, `reboot safe` for example, or on the
page *Start* of Settings (see [The next start](#the-next-start)).

What the button does can be chosen on the page *Power* of Settings, and so can
what closing the lid of a laptop does; the registry has both, in
`system/power/power button` and `system/power/lid`. *Shut down* and *Nothing*
are what there is. If nothing was chosen, the button shuts the computer down and
the lid does nothing: DuffOS cannot put a computer to sleep, and whoever
closes a laptop for a moment does not want everything gone. Either way the log
says that the button was pressed or the lid was closed. A button that is there
to put the computer to sleep only has its line in the log.

On a computer with [users](#users) *Lock* and *Sign out* are above the two in
the Menu. The Windows key with L locks the screen. If the Menu has more rows
than the screen has room for, they are closer together; if that is not enough the
programs move, and these four always show.

Two things shut the computer down by themselves, a battery that is nearly empty
and too much heat: see the next section.

**Saving power**

While there is little to do the processors rest as deep as the computer allows, and
while nobody works the clock does not tick: on a quiet desktop something happens some
11 to 15 times in a second, where it was a hundred times for each processor. Nothing
has to be switched on for that. On processors that can be told how fast they should be
(those of Intel since about 2015), the page *Power* has a row *Processor*:

| Choice | What it does |
|---|---|
| *Saving* | the processor is in no hurry: less power, less heat |
| *Balanced* | what holds if nothing was chosen |
| *Fast* | the full speed is there at once |

Below 20 % on the battery, and when the computer is getting too hot, it is *Saving*
whatever was chosen, and the page says so. Where the processor cannot be told, the row
is not there. The log says what the computer can do, in the line `Started processor
power management (...)`, and at the shutdown how long the processors have rested. In
safe mode and with `acpi=off` all of it is left alone. **How much power it saves has
not been measured, and no real computer has run it yet**: the emulator has none of the
deeper ways to rest and no speed to choose.

**The battery, the brightness and the heat**

On a laptop the taskbar has the sign of the battery, the page *Power* of
Settings says all there is to know about it, and so does the command `power`:

```
/> power
Runs from         the battery
Battery           87 %, 2 h 55 min left
BAT0              TESTBAT by DUFFOS: 51.3 Wh of 57.0 Wh when new, 123 charges
Brightness        80 %
Lid               open
Temperature       40 degrees, too hot from 100 on
```

A line is there for what the computer has, and one for each battery. How long it
lasts is not said in the first minute after the plug was moved, because the
computers say anything until then. What is shown is half a minute old at most.

| At | What happens while the computer runs on its battery |
|----|-----------------------------------------------------|
| 10 % | a notice, to plug the computer in |
| 5 % | another one |
| 3 % | the computer is shut down as *Shut down* does it, with the question about work that is not saved. *Cancel* leaves it on |
| 1 % | the computer is shut down and nobody is asked any more: what is not saved is lost, and the volume is in order |

**A computer that is too hot**, by what its own firmware calls critical, is shut
down in the same way, and if it is still too hot a minute later it waits for no
answer. Fans that are the system's to switch are switched on and off; most
computers do that by themselves, and those are left alone.

**The brightness of the screen** goes with the keys for it, on the page *Power*,
and with `power /brightness 60`, and is the same after the next start. It goes
in the steps the firmware offers. It is offered on computers that have a battery
or a lid, and only if the firmware has a program for it; if the screen does not
follow twice, it is not offered any more until the next start. The darkest step
can be black on some screens: the key for more light, or the command, brings the
picture back.

All of it hangs on the programs that the firmware brings in its tables. In safe
mode and with `acpi=off` they are not run, and there is neither a battery nor a
brightness; a computer whose sensor is wrong and always says that it is too hot
can be started that way. **No laptop has run any of this yet**, only tables that
were written for the tests.

**Notepad**

![Notepad with a text file that has unsaved changes](docs/notepad.png)

A simple editor for text files, with line numbers at the left. The title of
the window shows the name of the file, with a star in front of it while
there are changes that are not saved.

| Menu | Items |
|------|-------|
| File | New (Ctrl+N), Open (Ctrl+O), Save (Ctrl+S), Save as (Ctrl+Shift+S), Print (Ctrl+P; see **Printing** below), Close (Alt+F4) |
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

If the disk goes that the file is on, the text stays in the window. Saving says
"The disk STICK is not in the computer any more, or it was closed. Put it back,
or save the text on another disk.", and offers **Save as...**.

**File Explorer**

![The File Explorer showing the folder Documents](docs/file-explorer.png)

* At the left, the places: **Home**, **Documents**, **Pictures**, **Computer**
  (the disks: each with a bar that shows how full it is and with the room that
  is left on it, to be opened with a click; see **Sticks and other disks**
  above) and **Recycle Bin** (what was deleted, to be brought back or deleted
  for good). The folder whose files are the icons of the desktop is *Desktop*
  in Home.
* At the top: the arrow back to where you were before, the arrow up to the
  folder this one is in, the way to the folder that is shown (Computer,
  the disk, and the folders down to it; a click on a step of the way
  goes there), the button
  **New** (a folder or an empty text file) and the search box, which
  shows only the names that contain what is typed. Typing anywhere in the
  window starts a search too; Escape shows everything again.
* The list: name, kind, size and date modified, said the way people say
  them ("Text file", "20 KB", "Today 12:50"). A click on a heading puts
  the list in that order, a second click turns the order around; folders
  always come first. A narrow window leaves out the kind, a narrower one
  the date too.
* At the bottom: how many items there are.

A double click (or Enter) opens a folder. A file is opened by the program
for files of its kind, and the kind is what the ending of the name says:

| The file | What opening it does |
|----------|----------------------|
| a text file (`.txt`, `.md`, `.log`, ...) | opens in Notepad, or in the program that was chosen for the ending |
| a program (`.app`) | starts it. It has the picture the program asks for |
| a picture (`.bmp`, `.png`, `.jpg`, `.jpeg`, `.gif`) | shows it, in Pictures |
| a PDF document (`.pdf`) | shows it, in the PDF Viewer |
| music (`.mp3`, `.flac`, `.ogg`, `.oga`, `.wav`) | plays it, in Player, and the rest of its folder behind it |
| an archive (`.zip`, `.tar`, `.tar.gz`, `.tgz`, `.gz`) | shows what is in it, in Archive |
| a package (`.duff`) | starts the Installer with it; see [Programs](#programs) |
| a new version of DuffOS (`.dsu`) | shows it in Programs and Updates, which can take it; see [Programs and Updates](#programs-and-updates) |
| a shortcut (`.link`) | opens what it leads to: a folder in this window, a file in its program, a program by starting it. Properties say where it leads |
| a kind no program is set for | shows the programs that open files, to choose one |

**Open with**, in the menu of a file, lists the programs that open such a
file, with the usual one marked. With the box *Always open ... files with
this program* ticked, the one that is chosen is the program for that
ending from then on.

![The chooser of "Open with" for a text file](docs/open-with.png)

A file is what its name says *and* what it holds. Where the two do not
agree, the file is not opened, and the message names both: a text that is
called `letter.app` is no program ("What it holds is text, not a program.
It was not started."), a program that is called `tool.txt` is not handed
to Notepad, and a text that is called `note.link` is no shortcut. "Open
with" is no way around that.

The menu of the right mouse button, or the keyboard, does the rest:

| Key | What it does |
|-----|--------------|
| Up, Down, Page Up, Page Down, Home, End | move the selection; among the disks also Left and Right |
| Enter | open |
| Backspace, Alt+Up | the folder this one is in |
| Alt+Left | back |
| F2 | rename |
| Delete | delete: to the Recycle Bin, without a question |
| Shift+Delete | delete for good; it asks first, because what is deleted that way cannot be brought back |
| Ctrl+C, Ctrl+X, Ctrl+V | copy, cut, paste: *Copy* puts a copy where it is pasted, *Cut* moves the thing there |
| Ctrl+Shift+V | paste, and move what was copied on another disk |
| Ctrl+Shift+N | new folder |
| Ctrl+F | the search box |
| Alt+Enter | properties: kind, the program that opens it (for a program: its name and version), location, size, what a folder contains, date modified, whose it is and who can do what with it; for a disk, its name and format, where it is, what it contains, its size and the free space |
| Shift+F10 | the menu of what is selected |
| F5 | read the folder again |

Several things are selected at once as on the desktop: Ctrl and a click takes
one more in, or out; Shift and a click, or Shift and Up or Down, everything
from the last one to this; Ctrl and Up or Down move the mark, and the space bar
takes the marked entry in, or out; Ctrl+A selects everything in the folder and
Escape nothing. Open, Cut, Copy, Compress to ZIP, Delete and Properties then
work on all of it: Delete sends all of it to the Recycle Bin ("Moved 5 things
to the Recycle Bin."), Shift and Delete ask once ("Do you want to delete sub,
a.txt, b.txt and 2 more, and what the folders among them hold (1 file)?"),
Properties count the things and what they hold together, the menu of the right
button on one of them is for all of them, and the line at the bottom says how
many are selected. A name is given to one thing at a time, and no more than
eight things are opened at once.

The list follows what other programs do to the folder by itself: a file
saved in Notepad or made at the Command Prompt appears without a refresh.
When something goes wrong the window says so in plain words ("There is
already something with this name.", "There is no room left on the
disk.").

**Rights.** On a volume with DuffFS each file and folder belongs to somebody, and
says what its owner and what all others can do with it. *Properties* show that,
and **Rights...** there changes it: *You can change it*, *Others can read it*,
*Others can change it*, and for a folder *The same for everything in it*. Without
the tick at the first one nothing that one does changes the file by mistake, until
it is put back. On a computer without [users](#users) only this one is there. A
file that is protected is not written, and in a folder that is protected nothing
is made, renamed or deleted; the window says so ("It is protected, or its folder
is. The rights can be changed in Properties."). So a file that is to stay needs a
folder that is protected: its own protection keeps what is in it. FAT32 has no
place for owners and rights, and on a stick or a second disk they do not count,
for a user there may be somebody else on every computer: *Properties* do not speak
of them. What the rights mean for several users is in [Users](#users).

**Archives** are unpacked and made from the menu of the right mouse button.
*Extract here* unpacks one where it lies, and gives what comes out of it a
folder of its own if it is more than one thing; *Extract to "photos"* always
makes the folder; *Compress to ZIP* makes an archive of what is selected,
beside it. The work is done by the program Archive in a small window of its
own, with a bar, the name of the file it is at, and *Cancel*, so that the File
Explorer goes on meanwhile. Where a name is taken, that window asks: *Replace*,
*Skip*, *Keep both* or *Cancel*, and *For all that follow* answers it for the
rest as well.

**Archive**

A double click on an archive opens a window with what is in it, folder by
folder, as the File Explorer shows the disk; the column *Packed* is what a
file takes up in there. *Extract all...* and *Extract...* unpack everything or
what is selected, into a folder one chooses. *Add...* puts a file into the
folder that is shown, and so do files that are dropped on the window or pasted
into it. A double click on a file in it opens a copy: what is changed there
does not go into the archive, and a program has to be unpacked before it is
started. *New...* in its menu makes an archive.

It reads and writes ZIP (with the sizes and the names of today, but without a
password), tar, and tar packed with gzip; a `.gz` holds one file, and nothing is
added to it. An archive made here says that it comes from Unix: the `unzip` of
Ubuntu spoils the accents in the names of one from MS-DOS. Before Archive
unpacks anything it knows how much room that takes and says if there is not as
much. **No name in an archive leads out of the folder that was chosen**, and
nothing is unpacked into `/System` or `/Apps`: a file with such a name, or with
one that a volume cannot have, is left out and named. In a ZIP from a Mac an accent is a character
of its own; Archive puts it together with its letter, so that the name can be typed. A file that is there
already and only looks the same is never replaced: the new one gets a number. The new archive is written
beside the old one and takes its place at the end, so that a power cut or
*Cancel* leaves the old one whole. Where a file is there already it asks as the File
Explorer does, and begins with *Keep both* if the one that is there is newer or as
old, so that Enter alone loses nothing.

At the Command Prompt it works without a window and asks nothing: `zip` and
`unzip`, or `/System/Apps/archive.app` with `-l`, `-c`, `-x` and `-e` for the
other kinds. `/docs/archive.txt` has all of it.

**Pictures**

Shows a picture as large as there is room, and never larger than it is; the
bar below says what the file is called, how many pixels it has, in how many
percent it is shown and which one of its folder it is.

| Key | What it does |
|-----|--------------|
| Left, Right | the picture before and the next one in the folder, by name |
| +, -, or the wheel | larger and smaller, from 5 to 1600 %; the wheel does it at the place under the pointer |
| 0, F | one pixel of the picture is one of the screen; as large as there is room |
| R | turns it to the right, for the eye alone: the file stays what it is |
| Shift and an arrow, or the mouse | moves a picture that is larger than the window |
| Space | stops a picture that moves, or lets it go on |
| F11, Escape | the whole screen, with nothing on it but the picture, and back to the window; the pointer goes after three seconds and comes back when it is moved |
| Ctrl+P | prints it on one page, turned if it is wide, or saves it as a PDF |
| Ctrl+O, Ctrl+C, Delete, Alt+Enter | opens another one; copies the file; puts it into the Recycle Bin and goes on with the next; its properties |

A photograph is turned as the camera was held. Where a picture has holes,
squares in two colours show through. A picture is unpacked in memory, four
bytes for each pixel. A photograph (JPEG) for which the computer has not as much is
read at a half, a quarter or an eighth of its size, and the bar says so, once more when it is
made larger than what was read. Any other picture that is too large is refused
with a sentence that says so. So is a file of a kind it does not know, by the
name of the kind: WebP, HEIC, AVIF, TIFF and SVG among them.

**PDF Viewer**

Shows a PDF document, its pages one below the other. The bar at the top has
the outline, the number of the page, which can be typed, and the size; the
line at the bottom says where a link leads, and whether something on the page
could not be shown.

| Key | What it does |
|-----|--------------|
| Up, Down; Page Up, Page Down, Space | a few lines; nearly a window |
| Left, Right | the page before, the next one. A page that is wider than the window is moved to the side instead, and Ctrl+Page Up and Ctrl+Page Down change the page |
| Home, End, Ctrl+G | the beginning, the end; type the number of a page |
| Alt+Left | back to where one was before a link, or a heading of the outline |
| +, -, 0, F, W | larger, smaller, from 10 to 400 %; the actual size; as wide as the window; the whole page |
| O | the outline: the arrow keys choose, Enter goes there |
| Ctrl+F, F3, Shift+F3 | find words; the next place, the one before |
| Ctrl+A, Ctrl+C | mark the page; copy what is marked |
| Ctrl+O, Ctrl+P, F10 | another document; print it, or some of its pages; the menu |

With the mouse text is marked by drawing over it, a word with a double click,
a line with a third one, and with Shift everything up to the click, over 64
pages at most. Beside the text the page itself is held and moved. A link goes
to where it leads in the document; if that is the web, its address is shown and
can be copied, for DuffOS has no browser. A document with a password asks for
it, and does not keep it.

**A document can be damaged, or made to do harm**, and what can be read of it
is shown all the same. A page that takes longer than a minute, or more memory
than there is, is left out with a sentence in its place, and the others can be
read; that holds too when the drawing of it goes wrong altogether, for the
pages are drawn in a thread that can end without the program (see
[Tasks](#tasks)). A program may use a quarter of the memory of the computer,
and a file that is larger than half of that is refused, with a sentence that
says how much it would need. Where there is too little for a page at the size
that was chosen, it is drawn with fewer dots, and the line at the bottom says
so.

What it does not do: fill in forms, write notes, check signatures, play films or
sound, or run the programs that some documents carry. It does not remember the
place for the next time. Its fonts and the program code of others in it have
licences of their own, which *Licences...* in its menu shows.
`/docs/pdf.txt` has all of its keys.

**Player**

Plays the music of a folder: the file that was opened, and behind it the others
of its folder in the order of the File Explorer, without a gap between two. It
reads WAV, FLAC, MP3 and Ogg Vorbis (`.wav`, `.flac`, `.mp3`, `.ogg`, `.oga`).
A double click on such a file starts it, and so do the Menu and the command
`/System/Apps/player.app <file>...`; files and folders that are dropped on it
take the place of what is in its list.

At the top is what the file says about itself, the title, who plays it, the
album and the cover, or else its name. Below that are the knob for the place in
the song, the list, and at the bottom how loud Player is beside whatever else is
heard, what is played again, and the buttons.

| Key | What it does |
|-----|--------------|
| Space | stop for a while, go on |
| Left, Right | five seconds back, five seconds forward |
| Ctrl+Left, Ctrl+Right | the song before, the next one |
| Up, Down, Enter | go through the list; play the song that is marked there |
| +, - | louder, softer: Player alone, and not everything |
| R | play again: all of them, this one, nothing |
| Ctrl+O, F10 | open another file; the menu |

The keys for music of a keyboard work whichever window is in front. Player
remembers how loud it was and what was to be played again (`apps/player`).
Closing its window ends the music.

A file that cannot be played has a sign in the list and a sentence that says
why, and is passed over in the middle of others. One that was cut off is played
as far as it goes. On a computer without a device for sound the time goes on,
and Player says that nobody hears it.

What it does not do: `.m4a`, `.aac`, `.wma` and `.opus`; lists that are kept in
a file; changing what a file says about itself; an equalizer. It has one window,
and it does not keep a computer awake, which nothing sends to sleep.
`/docs/player.txt` has its keys.

**Calculator**

Three calculators in one window, which the button at the upper left or Alt
with 1, 2 and 3 changes between: *Standard*, with percent, squares and square
roots; *Scientific*, with functions, pi and e, and angles in degrees or
radians; *Programmer*, with whole numbers of 64 bits that are shown in four
bases at once. One types a term, with brackets, or presses the keys of the
window. What it comes to shows while it is typed, and Enter works it out.

It does not calculate with the binary numbers of the processor but with
decimal ones of fifty digits, 34 of which are shown: `0.1 + 0.2` is 0.3.
`200 + 10%` is 220. The decimal sign is that of the language, and a point and
a comma are both read as one, so the two values of a function have a semicolon
between them: `root(27; 3)`. There is a memory (MS, MR, M+, M-, MC), and
Ctrl+H opens a list of the terms before, at the right. `/docs/calculator.txt`
has every key.

**Printing**

*Print* in Notepad, in the PDF Viewer and in Pictures (Ctrl+P) opens a panel that is the
same in all of them: on what to print, on which paper (A4, A5, Letter or Legal), and
all the pages or those from one number to another. For a printer that can do it
there are also the number of copies, both sides of the sheet, and colour.
**Save as PDF** is always the first thing in the list and needs no printer: it
asks for a folder and a name, and writes a file that other computers can open
and print. If something on a page of a PDF could not be shown, you are asked before it is printed.

**A printer on a USB cable** is in the list while it is plugged in, a moment
after somebody looks at the list: DuffOS asks it what it is, and the first
printer there is at all becomes the one that is chosen beforehand. It is known
again by its serial number, whichever port it is in. *Printers* in Settings
shows "USB cable" beside it and cannot remove it, for it would be back at once.
A printer that knows only a language of its own maker, as many cheap ones do,
is refused with a sentence that says so; if it is on the network as well, it
can often be used from there. In safe mode there are none.

**A printer on the network is added** on the page *Printers* of Settings, by
its address; its own menu says that, or a page it prints about itself. Those on
the network are not found by themselves.

| Address | What it is for |
|---|---|
| `192.168.1.20`, or a name | what one types: the printer is looked for in the ways that are usual |
| `ipp://...` | IPP, which most printers on a network speak. The printer says what it is, what it can do and what is wrong with it |
| `ipps://...` | the same over an encrypted connection. **A printer that has signed its certificate itself, as most have, is refused**, with a sentence that names the address without encryption |
| `socket://...` | port 9100, for a printer that cannot be asked and prints what comes. Its manual says whether it reads PCL or PostScript; Settings asks for that |

The page also has a test page, the printer that is chosen beforehand, and the
paper that is in the printers. A printer has no other name than the one it was
added with: for another one it is removed and added again.

What is printed goes on without the program it comes from, which can be closed.
A small window of its own stays until the paper is out. It says how far the
printer is and what is wrong there: no paper, a jam, an open cover, no toner;
when that is put right it goes on by itself, also after hours. *Cancel* takes
the document back. A printer at port 9100 tells nothing, and most on a cable do
not say when a page is out, so the window ends with *Sent* there and not with
*Printed*. A printer on a cable whose document was cut off, by *Cancel* or by
pulling the cable, is told to forget what it has, so that the next one begins
on a clean sheet. The log has a line for each document.

What a printer gets is what it can read: the PDF document itself, if it is one
and the printer reads that; otherwise pictures of the pages, as PWG raster,
URF, PCL 5 or PostScript. **None of it was ever on paper**: the printers so far
are those of the tests, and what is likeliest to go wrong with a real one is
the second side of a sheet, or a cable that brings something else than the
standard says (see [Real hardware](#real-hardware)).

Notepad prints the text as it is in the window, saved or not, with the name of
the file and the number of the page above it; a page of A4 has 63 lines of 83
characters, and a longer line goes on below. The PDF Viewer makes each page as
large as the paper has room for, and turns one that is wide if the paper is
high. While the pages are made, a panel shows how far it is, and *Cancel* or
Escape ends it. A PDF file gets its name when all of it is on the disk: a
printing that is stopped, or for which the disk has no room, leaves nothing
behind, and a file of that name stays as it was.

What is in such a file is a picture of each page, 300 dots to an inch. So a
page of text takes about 0.8 MB, one full of colours up to 26, and in the file
no text can be searched or marked.

**Command Prompt**

| Command | What it does |
|---------|--------------|
| `help [command]` | lists the commands, or says more about one. `rm` and the commands for files and text say the same themselves: `sort --help` |
| `ls [path]` | lists a folder (folders first, then files with their sizes) |
| `cd [path]` | changes the current folder; alone it goes to `/` |
| `pwd` | prints the current folder |
| `cat <file>...` | prints files |
| `mkdir <folder>...` | creates folders |
| `rm [-rf] <path>...` | removes files and empty folders; with `-r` whole folders, and then it asks at the prompt whether that is meant, unless there is an `-f`. What is removed is gone, and not in the Recycle Bin |
| `sync [path]` | waits until every change is safe on the disks, or on the one that the path leads to; without it the system sees to that by itself a moment later (see [Drivers and services](#drivers-and-services)) |
| `disks [-a] [-o <name>]` | lists the volumes there are, and opens one (see **Sticks and other disks** above) |
| `eject <name>...` | closes a volume, so that its disk can be taken out |
| `check [--repair] <name>` | reads a whole volume and says what is damaged on it, and what a repair would do; with `--repair` it is repaired |
| `rights [-r] [-o <rights>] [-a <rights>] [-u <user>] <path>...` | shows whose files are and what the owner and all others can do with them (`rw r-  Anna  plan.txt`), or changes it: `-o r` leaves the owner the right to read alone, `-a -` takes everything from the others, `-r` goes through what is in a folder, `-u` gives it to somebody else, which takes an administrator |
| `admin` | on a computer with [users](#users): has an administrator asked, and what is typed into this window may then change what is everybody's until the window is closed: `admin && rm /docs/old.txt`. Programs that are started from it ask for themselves |
| `uninstall [-f] <program>...` | takes a program off that was installed, by its name or its id. It names the programs that need it and asks first; with `-f` it does it at once |
| `echo [text]` | prints text |
| `notepad [file]` | opens Notepad, with the file if one is named |
| `clear` | clears the window |
| `dmesg` | prints the kernel log, boot messages included |
| `reg [key]` | shows what the registry holds at or below a key; `reg set key = value` stores a value, `reg rm key` takes it away (see [The registry](#the-registry)) |
| `ipconfig [/all]` | shows the network: the adapter, how it stands, the address, the mask, the gateway and the name servers; with `/all` also the address of the adapter on the cable (MAC), the speed, who gave the address and for how long, where the time comes from, and what was sent and received |
| `ipconfig /renew`, `ipconfig /release` | asks the DHCP server for the address anew; gives the address back, after which the computer has none until it is renewed |
| `ping [-n <count>] [-t] <name or address>` | asks a computer whether it answers, four times, `<count>` times, or with `-t` until Ctrl+C, and says how long each answer took |
| `nslookup <name>` | asks the name servers for the addresses of a name |
| `arp [-a]` | lists the machines that were heard on the cable, each with its MAC address |
| `netstat` | lists the sockets the programs have open: kind, both ends, state, program |
| `firewall` | who goes where on the network, and what was kept out; changes the mode, and says whether the network is at home (see [Firewall](#firewall)) |
| `curl [-I] [-C] [-o <file>] <address>` | fetches what an `http://` or `https://` address names and prints it, or writes it into the file. It goes along when the server names another address, up to five times, but never from an encrypted one to one that is not. Until all of a file is there it is called `<file>.part`; `-C` goes on with one that was cut off. `-I` shows what the server says about the thing, and not the thing. `curl` is a program of its own, `/System/Apps/curl.app` |
| `cp [-rinv] <path>... <to>`, `mv [-inv] <path>... <to>` | copies files, with `-r` folders with everything in them; gives them another name or another place. A file that takes the place of another one does so in one step, when it is whole; a folder is never replaced. `mv` to another volume copies first, and removes a thing only when the copy is safe on the other disk |
| `calc [-d] <term>` | works out a term: `calc '2 * (3 + 4)'`. It has the functions of the Calculator and its fifty digits; angles are in radians here, and with `-d` in degrees |
| `touch`, `find`, `grep`, `head`, `tail`, `sort`, `uniq`, `wc`, `tee`, `basename`, `dirname`, `printf`, `seq`, `date`, `sleep`, `which`, `type` | the usual commands for files and text, with the letters they have on other systems such as Linux; `help find` says what `find` can do |
| `zip <archive> <path>...`, `unzip [-l] <archive> [-d <folder>]` | puts files and folders into a ZIP archive, and takes all of it out, into the current folder or another one; `-l` only lists it. The program Archive does it, without a window. A file that is there already stays as it is, and is named |
| `/samples/hello.app [words]` | a first word that ends with `.app`, or that has a `/` in it, names a program: it is started in the folder of the prompt, with the words after it; what it writes appears here, or goes to the file after `>` |
| `power [/brightness <0 to 100>]` | shows the battery, what it still holds and how long it lasts, the brightness and the temperature; sets the brightness of the screen |
| `reboot [safe\|recovery\|check\|choices\|previous\|firmware]` | shuts down and restarts the computer; a word says what the start after that does, and only that one: safe mode, [Recovery](#recovery), a check of the disk, the choices, the version before, or the settings of the computer (see [The next start](#the-next-start)) |
| `shutdown` | shuts down and turns the computer off |

`> file` after a command writes its output to a file, `>> file` appends it:
`echo hello > note.txt`, `dmesg > boot.log`, `cat a b > both`. Names with
blanks go in quotes. Paths use `/`; `.` and `..` work, and `~` is `/Home`.

**The language of the prompt** is that of `sh` on other systems: several
commands in a line (`;`, `&&`, `||`, brackets), what one writes as what the
next one reads (`|`), patterns for the names of files (`*.txt`), variables,
sums, `if`, `for`, `while`, `case`, functions, and `trap` for what is to happen
at the end. A line that is not finished goes on at the prompt `>`.

```
/> sort names.txt | uniq -c | sort -rn | head -n 3
/> for file in *.log; do echo "== $file"; tail -n 2 "$file"; done
/> find /Home -name '*.txt' -size +1M
```

* **A script** is a text file with such lines. Its name ends in `.sh`, or it
  begins with `#!`, and it is started like a program: `hello.sh Anna`. What it
  changes, such as the folder and the variables, stays with it; `. hello.sh`
  runs the lines in the prompt itself. `/Home/.profile`, if there is one, runs
  whenever a prompt begins.
* `/System/Apps/prompt.app hello.sh Anna` runs a script in a window of its own,
  and `prompt.app -c "ls; pwd"` commands.
* `echo $?` says how the last command ended: 0 for well, 1 for not, 2 for a
  command that was called the wrong way, 126 and 127 for a program that could
  not be started, 130 after Ctrl+C.
* **Programs in a pipeline run at the same time**, and what one writes the next
  one reads: `first.app | second.app | sort > file`. The commands of the shell
  between them run one after the other, in their turn; what waits for one is
  kept in memory, 16 MiB at the most. `<` gives a program a file to read. One
  that writes for nobody any more is ended.
* **`&` at the end of a line leaves programs running in the background**, and the
  prompt is there again: `curl http://machine/file > file &`. `jobs` lists them,
  `fg` brings one to the front, `wait` waits for them, and `kill %1` ends one. When
  one is over a line says so before the next prompt. Ctrl+C is for what is in front
  only. Commands of the shell cannot run there.
* A program that asks something can be answered: a line is typed for it as one is for
  the prompt, and Ctrl+D says that no more comes.
* `export NAME=value` is for programs too, and `env NAME=value program.app` starts one
  with a variable that nothing else gets.
* An installed program is started by its short name, from any folder: `clock`.
* Names of files are compared without regard to large and small letters, as the
  volume does.
* **What a command tells the user is in the language of the system**: help,
  questions, reports, and what went wrong. What a command finds is the same in
  every language, so that a script does the same everywhere: the names of the
  commands and their letters, numbers with a point, and what `ls`, `cat`,
  `reg`, `set` and `wc` print, and `netstat` below its headings. A question of
  yes or no takes `y` in every language.

`/docs/shell.txt` on the volume has all of it, with examples and with what
differs from other systems.

Keys: Up and Down recall commands; Left, Right, Home, End, Backspace and
Delete edit the line; Page Up, Page Down and the mouse wheel scroll back.
Ctrl+C copies the selected text; with nothing selected it cancels the line
or ends the program that is running. Ctrl+V pastes onto the command line.
When a program ends with a code that is not zero, or is ended by the
system, the prompt says so, and why.

Mouse: dragging selects text, a double click selects what stands between
two blanks (a word, a whole path), the right button opens the menu with
Copy, Paste and Select all. The window can be resized; the text is
wrapped again at the new width.

**Settings**

![The Settings program with the sizes of the screen](docs/settings.png)

| Page | What it sets |
|------|--------------|
| Display | the size of the screen, in pixels: *Automatic*, or one of the sizes the firmware of the computer offers |
| Desktop | the icons on the desktop, on or off; the colour of the desktop: Mist, Sand, Sage, Lilac or Slate; **Put the standard icons back**, for those of the seven icons of a new desktop that are gone |
| Taskbar | one button for all windows of a program, or one for each window; the date beside the clock, or the time alone; whether windows that are dragged to an edge of the screen take a half or a quarter of it |
| Keyboard | the shortcuts beside the items of a menu (*Ctrl+V* beside *Paste*), shown or not: one switch for the menus of the system and of every program. The layouts, up to five: **Add...**, **Remove**, and **Up**, which takes one towards the top, where it is in use; and a field to try the keys in |
| Network | three groups, from the top down. *Connection*: the state with the speed of the cable, the adapter, its MAC address. *Address*: the switch "Address from a DHCP server"; the address, the mask, the gateway and the name server; the lease, with **Renew** beside it. With the switch off the four values become four fields in the same places and **Renew** becomes **Apply**. *This computer*: its name, and the time from the network, on or off. What the page did, or why it could not, is said beside the button of the address, or beside the heading *This computer*. In a window that is too low for the three groups the page scrolls, with the wheel, its bar and the Tab key |
| Apps | the programs that were installed; **Uninstall** takes one off the system, and says beforehand which others need it; **Put on the desktop** makes a shortcut to it |
| About | the version of DuffOS, the processor, how many processors there are and are in use, the memory, the disk, the screen, and how long the system has been running. Where a version of DuffOS came after another one, also the version before, and the last one that did not get to the desktop. How it stands with Secure Boot, and who has signed this kernel, if somebody has. On a computer with more than one processor, **Processors...** chooses how many of them DuffOS uses. On one with a partition for [swap](#swap) the page says how much of it is free, and **Swap...** turns it off and on |
| Appearance | light or dark, and the colour that stands out: Blue, Teal, Green, Violet, Rose, Amber or Graphite |
| Language | the languages the system has texts in, and how each of them writes a date, a time and a number. The window speaks a new language at once, and asks in it whether to take the keyboard that goes with it |
| Notifications | *Do not disturb*: what is told goes only to the list above the clock |
| Date and time | the time from the network, on or off. With it off there are fields for the date and the time, and **Set** writes what they hold into the clock of the computer. The time zone is chosen by a place, from a list of 54 lines ("Rome, Paris, Berlin, Madrid"), and the page says when the clocks are changed there next; or it is *Automatic*, which is the one the clock of the computer stands in |
| Power | what the computer has of this: the battery, with how full it is, how long it lasts and how much it still holds of what it once did; the brightness of the screen; what the power button does, and closing the lid; whether the processor is to save power or to be fast, if it can be told; the per cent beside the sign of the battery; the temperature. A computer on a desk has the line for the button only |
| Sound | how loud it is and whether anything is heard; what the sound comes out of, *Automatic* or one of the outputs, with a word about those that nothing is plugged into; and **Test**, a tone at the left and one at the right |
| Printers | the printers there are, *Save as PDF* first: **Add a printer...** by its address, **Remove**, **Use as standard**, **Print a test page**; and the paper that is in them (see **Printing** above). Those on a USB cable come and go by themselves |
| System | whether disks that are plugged in are opened (see **Sticks and other disks** above); **Manage disks...** opens [Disks](#disks) |
| Start | what the system was started from, and what the next start does, just once: *As usual*, *Safe mode*, *Recovery*, *Show the choices*, *The version before*, *The settings of the computer*, *Check the disk*, as far as this computer can do them; and **Restart now** (see [The next start](#the-next-start)) |
| Mouse and touchpad | how far the pointer goes for the hand, for a mouse and for a touchpad; the buttons of the mouse swapped for the left hand; and where there is a touchpad, *Tap to click*, *Natural scrolling* and *Ignore while typing* (see **The touchpad** above) |
| Permissions | what the programs may do that are not of the system: for each program a switch for everything it asks for, and turned round (**Show the permissions**) for each permission the programs that ask for it. **Forget** takes back all that was said about one (see [Permissions of programs](#permissions-of-programs)) |
| Users | who uses this computer: makes the first user and others, changes name, picture, password and rights, removes them; when the screen locks by itself; **Lock now** and **Sign out** (see [Users](#users)) |
| Encryption | whether the disk of the system is encrypted; if it is, **Change the password...** and **New recovery key...** (see [An encrypted disk](#an-encrypted-disk)) |
| Bluetooth | on or off; the keyboards and mice that are paired, and what is near: **Pair**, **Connect**, **Disconnect**, **Remove**, **Look again** (see [Bluetooth](#bluetooth)) |

Everything takes effect at once and is kept for the next start, in the
registry, with three exceptions. What is chosen on the page *Start* is for one
start and then gone. The number of processors, and whether there is swap, hold
from the next start on. The size of the screen depends on the display adapter.

**In a virtual machine** a size that is clicked on is there at once, and the system asks
"Keep this size?". With **Keep** it stays, and is there after a restart too. With **Go back**, Esc,
or no answer for 15 seconds the size from before is back, so a size that shows nothing on this monitor
repairs itself. Windows that fill the screen or a half of it do so in the new size as well; the
others are moved to where they can be taken hold of, and are in their old places if the old size
comes back. This works with the adapters of VMware (Workstation, Player, ESXi), of VirtualBox
(VMSVGA, VBoxSVGA, VBoxVGA), of QEMU (`VGA`, `bochs-display`, `vmware-svga`), of Bochs and of Xen; it was tried in QEMU
only so far. The screen does not follow the window of the virtual machine by itself.

**On a real computer**, and with any other adapter, only the firmware can set the size, while the computer starts: the page says
so, says what the size will be and offers **Restart now**. It is the same in safe mode. With *Automatic*, DuffOS
takes the size the screen names as its own, if the firmware passes that on and
it is not above 1920x1200; without that knowledge, the largest size offered up
to 1280x800. A size that was chosen and is not offered (the disk was moved to
another computer, say) is passed over with a line in the log, and the page says
so.

With the keyboard: Up and Down choose the page, Tab goes to what is on
it, Space or Enter flips a switch or takes a size, Left and Right change
the colour. In a field of the page *Network*, Enter puts what the fields
hold to use; what cannot be used is said in a line below the fields, and
nothing is changed then. On *Date and time* Up and Down count a field up and
down, and a date there is not is said and cannot be set. Where the window is
too low for all pages, their list scrolls.

In safe mode the title says so. The size of the screen, the colours and the
theme that are chosen then are kept, and show at the next start that is none
in safe mode; the page *Network* says that the network was not started.

On a computer with [users](#users) the pages that are a matter of taste (*Desktop*,
*Taskbar*, *Keyboard*, *Appearance*, *Language*, *Notifications*, *Sound*, *Mouse
and touchpad*, and the per cent of the battery) change only what the one who is
signed in sees and hears. The others change the computer for everybody, and but for
the brightness of the screen the system asks for an administrator the first time
that somebody changes something on them; his yes holds until Settings is closed.
*Cancel* leaves everything as it was. A change to the users is asked about every
time if whoever is signed in is no administrator, and so is one to what opens the
disk. On *Bluetooth* looking for devices, connecting and disconnecting is for
whoever sits there. On *Permissions* each user switches for himself, and with the
box *For everybody on this computer* an administrator does it for all.

**Summer time** comes and goes by itself, with a place: at the second of the
change the clock goes on by an hour, or back. The list has no search, and whoever
does not find his town takes one that has the same time. A zone that was chosen
before DuffOS knew any of this, `+01:00` for example, is left exactly as it was,
the same all year, because it can be Rome and it can be Lagos; the page says so
("Always +01:00. For summer time choose a place."). *Automatic* goes by the clock
of the computer, in summer too. More of it is in [The network](#the-network).

**Task Manager**

![The Task Manager with a program that does not respond](docs/task-manager.png)

(The Command Prompt in the picture was made to stall on purpose, with a
command that only test builds have.)

Ctrl+Shift+Esc opens it from anywhere; it is also in the Menu and in the menu
of the taskbar. At the top: how busy the computer is, how much memory is in
use, and below it how much of [swap](#swap), if there is any ("Swap 153 of 255
MiB"), how many threads all programs have together, of how many there can be, and how the network stands (*off in safe mode*),
with how much was sent and received since the start. Below that the list, read
again every second: the open windows first, then the programs that run without
a window (the Desktop, which draws the icons, is always one of them), then the
tasks of the system itself (kernel, idle, desktop, usb, network, sound, power,
memory, swap if there is a partition for it, and disks once a stick or another
disk was opened), each with its
state, the memory it has (a program) and its share of the computer over the
last second. A program has one row, however many windows and threads it has,
and the row counts what all of its threads do. With several processors all of
them together are 100 %: a program that keeps one of four busy has 25 %, and
*idle* is what all of them had nothing to do for.

| To | Do this |
|----|---------|
| bring a window to the front | select its row and press Enter, or double-click it, or use **Switch to** |
| end a program | select its row and press Delete, or use **End task** |
| let a program have only the time that the others leave | *Low priority* in the menu of its row (right button, or Shift+F10), and the list says so in the place of its state; *Normal priority* takes that back. A program that asks for a low priority itself keeps it, and *Normal priority* is grey then |

*End task* tells the program to close at once. If its window holds work
that is not saved, the Task Manager asks first, because that work is lost.
A program that has left its keys and clicks waiting for three seconds is
shown as *Not responding*. One that has not ended three seconds after it
was told to is ended by force, and the log says so. The tasks of the
system cannot be ended. The Desktop can, and comes back: the system
starts it again, up to three times within a minute; after that the
desktop stays without icons until the next start, and a notice says so.

A program that computes without a pause slows down neither the pointer nor
the typing nor a menu, also on a computer with one processor: the desktop
goes first, and the program whose window is in front goes before the others.
*Low priority* is for one that may take its time, and for whatever it
starts. It holds until the program ends.

**When memory runs out.** Programs do not get the last part of the memory: one
that asks for more is told that there is none, and says so or ends. If the
system itself has used up half of what is kept back for it, it ends a program,
and another one if that was not enough. A notice says which: "Notepad was ended
because the memory of the computer ran out". The one that is chosen is the one
whose end costs the least: one that is not of the system before one that is, one
without unsaved work before one that has some, one that is behind before the one
in front, and a large one before a small one. **The program is not asked, and
what is not saved in it is lost**; the Desktop is left alone. On a computer with
a partition for [swap](#swap) what the programs have not used for a while goes
there first.

**Registry Editor**

![The Registry Editor: the folders of the registry, the values of the network with their defaults, and the chosen value below](docs/registry-editor.png)

The registry (see [The registry](#the-registry)) in a window, so that it can be
read and changed without the Command Prompt. At the left the folders: the
branches `system`, `types` and `apps`, and `user` with what somebody has set for himself on a
computer with [users](#users), and the folders their keys name, each with the number of values in it. At the right the values of
the chosen folder, with their kind. Below them the chosen value, to change: a
switch for yes or no, a field for the others, *Cancel* and *Save*. A line below
says who uses the value, or what went wrong. At the top the way to the folder,
a field that looks for words in every key and value, *New value* and *Delete*;
at the bottom how many values show and the file they are kept in.

A setting of the system that nothing is stored for is shown all the same,
in grey and marked *default*: it is what the system uses then. Beside a setting of the computer
it says if you have one of your own that holds in its place. *Save*
stores it; *Delete* on a stored one gives the default back. `reg` at the
Command Prompt shows only what is stored.

| To | Do this |
|----|---------|
| change a value | choose it, change the field or the switch, then **Save** or Enter; **Cancel** or Escape puts back what is stored |
| make a value | **New value** asks for a line such as `width = 24`, which goes into the chosen folder; `name = value` is read as `reg set` reads it |
| take a value away | choose it and press Delete, or use **Delete**; it asks first |
| look for words | Ctrl+F, or a click on the field at the top; Escape there empties it |

The Registry Editor is a program of the system, so it may write every key;
the registry checks each value as it does for anyone, and a number that is
no number is refused before that, with a line that says so. A change to
`system/...` or `types/...` is a line in the log, as with `reg set`. What
another program changes shows half a second later; what is being typed in
the field stays.

### Programs

A program is a file whose name ends with `.app`. The thirteen in the Menu are in
`/System/Apps`, and so are ten that are not in it: Archive, Pictures, the PDF
Viewer and the Installer, which open with a file, Desktop, which draws the
icons of the desktop, Message, which shows in a window of its own what the
Desktop has to say or to ask, and the panel in which a file is chosen for
another program, Print, which brings a document to a printer,
[Recovery](#recovery), Welcome, the guide of [the first
start](#the-first-start), and one without a window, `curl.app`, the command
`curl`.
Any other program runs from wherever its file is: a double click in the File
Explorer starts it, and so does its path at the Command Prompt. It may do what
it has asked for and the user has allowed (see [Permissions of
programs](#permissions-of-programs)).

```
/> /samples/hello.app /samples/hello.txt
/> cd samples
/samples> hello.app numbers.txt > /tmp/said.txt
/samples> peek.app /readme.txt
```

`hello.app` writes to the prompt; `peek.app` has a window, and shows any
file as text or as numbers. A program that does what no program may do,
such as reading the memory of the kernel, is ended at that instruction.
The prompt (or, for a program with a window, a notice on the desktop)
says what it tried, the log has the line, and everything else goes on.
`/samples/faults.app` does every such thing on purpose, one per
argument.

`hello.app --windows` opens three windows: a main window, another one, and a
tool. What happens to them it says at the prompt; N opens another window, T
another tool, D a dialog, and with U a window has work that is not saved.
`threads.app` does several things at the same time, on as many processors as
there are, and says of each whether it came out right; `threads.app load 10`
does all of them at once for ten seconds, and with `threads.app alone` one
thread takes all the memory it gets, another one panics, and the program goes
on.

`beep.app` plays a tone (see [Sound](#sound)): `beep.app 440 1000` is the A
above the middle C, for a second. It also shows what the system does with a
program that brings its sound too late (`late`), hangs (`hang`) or crashes
(`crash`) in the middle of it.

`curves.app` shows a sine, a cosine and a wave that is made of eight sines.
They move, and every point is calculated anew for each picture, with
floating-point numbers in the registers of the processor. For each picture
it also adds up the same numbers once more, and a line at its bottom says so
if the sum is ever another one: that would mean that the system had let one
program's registers get into another's.

A program goes on running when the system gets newer, as the file it is.
The other way round it is refused: a program that was built for a later
DuffOS is not started, and the prompt or the notice says so (*it was made
for a newer DuffOS*).

**Installing.** A program is distributed as a package: one file whose
name ends with `.duff`. Two are in `/samples`, `clock-2.2.0.duff` and
`clock-2.3.0.duff`. Opening a package starts the Installer, which reads
all of it first and says what it holds. It asks in its own window, the
way the installers of other systems do: the question at the top, what
is known of the package below it, and the buttons at the lower right.
Nothing lies over what there is to decide about. Several packages can be opened at once: they come one after
the other, the window says how many wait, and the yes of an administrator is for one of them.

![The Installer asking whether to install Clock](docs/installer.png)

(The picture is older than the permissions, which stand between the facts and
the question now.)

* **Install** copies the program to a folder of its own, `/Apps/Clock`,
  and puts it into the Menu.
* **"This program will be able to:"** is followed by a line and a picture for
  each permission that the program asks for, or there stands "It asks for no
  permissions." Whoever presses *Install* allows them, for everybody who uses the
  computer, and the program does not ask any more when it runs. A newer version
  that asks for more than the one that is installed shows only that, marked
  "New:"; without a yes the older version stays, with what it had. What was
  refused before stays refused.
* The box at the lower left, *Put a shortcut on the desktop*, is ticked:
  the program gets an icon on the desktop, in the first free cell, with
  the picture it draws for itself. A click on the box, or Shift+Tab and
  the space bar, clears it, and the program is in the Menu alone. (The
  box is the last stop of Tab, behind the two buttons, so Shift+Tab
  reaches it in one step.)
* When it is done the same window says how it went ("Clock 2.2.0 is
  installed", and below the facts "It is in the Menu and on the desktop
  now."), with one button, **Close**. In safe mode it says that safe mode does
  not show the program in the Menu; the next usual start does.
* A package that is damaged (a file in it does not have the sum the
  package names), one with a file that would land outside the folder of
  its program, one that needs more room than the volume has left, and one
  whose program was made for a newer DuffOS are refused. The Installer
  says which it is, and writes nothing.
* If another window is in front when the installation is over, a
  notification says how it went.
* **Signed by** is a line among what is known of the package:

  | The line says | What it means |
  |---|---|
  | a name with a shield | this computer knows the key. A maker whom the user trusts stands there under the name the user has given, with sixteen digits behind it: "Anna's programs (fe81 2c12 f3ab 4ce6)" |
  | "somebody unknown (dbc2 9825 1c51 321b)" | the package is as its maker has signed it, and this computer does not know who that is |
  | "nobody" | it has no signature: nothing says who made it |

  All three can be installed, for whoever wants to write a program and give it
  to others needs nobody's leave. A package whose signature is wrong is
  refused: it was changed after it was signed.
* **Trust this maker from now on** is a second box, for a maker who is unknown,
  and never ticked beforehand. The Installer then asks for a name, and shows it
  with every later package of that maker. The sixteen digits are what is to be
  compared before, with those that the maker says somewhere else than where the
  package comes from. Each such maker is a small text file in `/System/Keys`;
  whoever deletes it does not trust them any more. It holds for packages only:
  nobody whom a user trusts can sign an update of DuffOS.
* A package can say that it needs another program, or a DuffOS of some version
  or later. As long as something is missing the Installer refuses it and names
  all that is; it fetches nothing. [Programs and
  Updates](#programs-and-updates) does, where the catalogue has it.
* On a computer with [users](#users) the system asks for an administrator when
  *Install* is pressed, once for the program and for a maker who is to be
  trusted.
* A program that is installed already is replaced after a question ("Replace
  Clock 2.2.0 with version 2.3.0?"). One that was signed is replaced only by a
  package of the same maker; for that of somebody else it has to be uninstalled
  first. What the program kept for itself stays, and so does the desktop: that
  question has no box, no icon is added, and the one that is there starts the
  newer version.
* If the computer goes off in the middle, the next start undoes what was
  begun, with a line in the log: the program is there whole, or nothing
  of it is.
* **A signature says who, and not that a program is good.** What an installed
  program can do is what was allowed to it, whoever has signed it. **There is no
  key of DuffOS yet**, so no package today is one of the project (see [Keys of
  whoever publishes DuffOS](#keys-of-whoever-publishes-duffos)). The two in
  `/samples` are signed by nobody.

![Clock 2.3.0, installed from its package and started from the Menu: the page Clock, and its icon on the desktop](docs/clock.png)

**Clock** is the program these packages hold. It has four pages, listed
at the left as in Settings (Ctrl+1 to Ctrl+4 go to them):

* **Clock**: the time in large digits, or on a dial, and the date below
  it. Switches choose 24 hours or twice 12 (or the key H), the seconds
  (in 2.3.0 only) and the dial.
* **Alarms**: up to six, each with a time, a name, the days of the week
  it rings on (none: once, and then it is off) and how long *Snooze*
  puts it off (5, 10 or 15 minutes). A switch on each row turns it off
  without deleting it; the line at the bottom says when the next one
  rings.
* **Timer**: counts down from up to 99 hours, set with + and - or with
  a click on 1, 3, 5, 10, 15 or 30 minutes, on a ring of sixty dots that
  empties. *Pause*, *Resume*, *Reset*, and *+1 min* while it runs.
* **Stopwatch**: counts up to the hundredth of a second, on a dial with
  a hand for the seconds and a small one for 30 minutes. *Lap* keeps the
  time of each lap and the total; the fastest and the slowest are
  marked.

An alarm, or a timer that is over, rings: with a sound, also behind other windows
and while the screen is locked, and with a panel in the window of Clock that blinks
until it is answered (*Snooze* or *Dismiss*; *Again* or *OK* for the timer; the
keys Stop and Play/Pause do as well), and brings that window to the front, also
from where it was put away. An alarm grows louder and rings for ten minutes at
most; where the sound is off or there is no device, Clock says so beforehand. A
notification says it too, and is in the list afterwards. Alarms ring while Clock
runs, so closing it asks first. After the clock was set, or in the night in which
summer time begins, what is up to an hour late rings, and what is older is told. `/Apps/Clock/clock.app
Timer` at the prompt opens it on that page, and the names of the other three
do the same. What it keeps (12 or 24 hours, the seconds, the dial, the
alarms) is in `apps/clock`.

![Clock: an alarm that rings](docs/clock-alarm.png)

**Programs in C, and Lua.** What others have written in C can be made into a package on
the computer that builds DuffOS: `cargo xtask port lua`, in the folder of the programs, fetches the
sources of Lua 5.4.7 from its authors (www.lua.org), compiles them with clang and makes
`lua-5.4.7.duff`. It is installed like any other package. `lua` at the Command Prompt then waits for lines
and `lua sums.lua` runs a script; chosen in the Menu it opens a prompt in which it runs. **Nothing
of Lua is in these repositories, nor on an image.** What a program in C finds here, and what is not like elsewhere,
is in the readme of [DuffOS Apps](https://github.com/Retr0dev-jpg/DuffOS-Apps#programs-in-c).

**Uninstalling.** Settings, on the page **Apps**, lists what was
installed, each program with its version and with what its files hold on
the volume. *Uninstall* (or Delete) asks, and then removes the folder of
the program with everything in it, its line in the Menu, its shortcuts on
the desktop (the question says that they go too), what the program
kept in the registry, and what was allowed to it. The files it has in
`/Home/AppData` stay, unless the box *Delete its files as well* is ticked. Those that stay are found again
by the same program if it is installed once more by the same maker; for a program of anybody else with
that id they are put aside, as `AppData/<its id>.old`, and the Installer says so. A window of the program that is still open stays
until it is closed. A shortcut to the program in another folder is not
looked for: it stays, is shown with a warning, and says when it is opened that
the program is not there. If another program needs this one, the question names
it; that one stays, and may not work any more. The command `uninstall clock` at
the prompt does the same, and `uninstall -d clock` deletes the files too. **Put on the desktop**, beside *Uninstall*, makes a
shortcut to the program that is marked.

![The page "Apps" of Settings with Clock on it](docs/settings-apps.png)

Writing a program, and making its package, is described in the README of
the folder `DuffOS Apps`.

### Permissions of programs

A program of the system may do what whoever uses it may do, but for two that are
held to what they need because they read what strangers send: `curl` to the
network, and *Camera* to cameras and the folder Pictures. **Any other program,
installed or simply started from its file, is held to what it asks for and the
user has allowed.** Without asking it has:

* its window, sound that it plays, the time, notifications,
* what it keeps for itself: its branch of the registry, and the folder
  `/Home/AppData/<its id>`, which is made when it first writes there,
* its own file, and the folder it was installed in,
* `/docs`, `/samples` and `/readme.txt` to read, and what is in `/Apps` and
  `/System`, the log too, but not the registry, the users and the two files with
  secrets of the system; `/tmp` to read and to change,
* and every file that the user points at (below).

For more it has to name in its file what it needs, and the user has to allow it:

| The word in the file | What it is |
|---|---|
| `files`, `files-read` | read and change all files of the user; only read them |
| `documents`, `pictures` | read and change what is in Documents, and in Pictures |
| `network` | use the network |
| `network-listen` | accept connections from the network |
| `programs` | start other programs |
| `printer` | use a printer on the USB directly. To have the system print something takes none |
| `camera`, `usb` | use a camera; another device on the USB. As long as a program has a camera, the taskbar has a red sign that says which one it is (see [Camera](#camera)) |
| `microphone` | hear what is said in the room. DuffOS does not record sound yet |

**With a package that the Installer installs this is settled by *Install*.** Any
other program, one that *Programs and Updates* has fetched as well, asks when it
needs something: the first time it does something of that kind the
screen goes dark and the system asks, "Peek wants to", with everything the program
asks for, the file it was started from, and the maker, or that nobody has checked
it. The program waits meanwhile. *Allow* holds now and whenever it is started;
*Refuse*, which is what Enter and Escape do, is told to the program, which goes on
or ends as its maker has thought of it.

* **One is asked once.** The no is remembered like the yes, so no program can ask
  until somebody gives in, and since somebody has started something there are
  three questions at most. The answer holds for that very program: if its file
  changes it is another one, and is asked about again. Only the next version of a
  signed program keeps what was said, if it comes from the same maker, and so does
  one that is installed over an older one.
* **What is taken back holds at once**, also for a device on the USB that a program
  has open: the system looks at every call. A camera is switched off when the program
  asks for its next picture; one that asks for nothing any more keeps it, with the
  sign in the taskbar, until it ends.
* A program from before 0.7.0 does not say what it needs. It is asked about, or
  shown by the Installer, with the four that it could do then: all files, the
  network, connections from it, other programs.
* No permission leads to the folders of the system, to the home folder of somebody
  else or to the settings of other programs.
* A program that is started by another one may not do more than that one.
* Where nobody can answer, in safe mode for example, nothing is allowed and
  nothing is remembered.
* The samples come with the system and are not asked about.

**A file that the user points at needs no permission.** The program gets that very
file, or a folder with what is in it, and nothing beside it: when the file is
opened with it in the File Explorer, when it is named behind the program at the
prompt, when it is dragged to a window of the program and let go there, when it is
pasted there, and when it is chosen in the panel that opens for *Open* and *Save
as*. That panel is a window of the system for such a program and says so: "Peek
may use the file that you choose here, until it ends." What else is looked at in
it the program does not see. A file that is only carried over a window, or that
lies on the clipboard for something else, stays closed. All of it ends with the
program.

**Settings has all of it on the page *Permissions***: for each program a switch
for everything it asks for, or, turned round with *Show the permissions*, for each
permission the programs that ask for it. What is switched off a program has no
more at the next thing it does, while it runs. *Forget* takes back what was said
about it: it asks again. On a computer with [users](#users) each of them switches
for himself; with *For everybody on this computer* ticked the switches are those
for all, a change takes an administrator, and what is refused there nobody can
switch on for himself.

The log has a line for each answer, one for each file that a program is given, and
one when a program is refused something, once for each kind of thing. It names the
program and the file; on a computer with [users](#users) it says only "a file of a
user" of what is in a home folder. What all of this does not protect from: a
program that may read all files and use the network can send them. That is what the
two lines say together, and whoever does not want that refuses one of them.

### Programs and Updates

The last program of the Menu looks after new versions of DuffOS, on the page
*Updates*, and after programs that one adds to it, on the page *Programs*. Ctrl+Tab
goes from one to the other.

**There is no address to ask yet, and no key**: a DuffOS of today asks for
nothing, and says so. What is described here from the network was seen in the
tests, with a key and a server that are made for them (see [A catalogue on the
network](#a-catalogue-on-the-network)).

* **Updates** names the version that runs and the one before. A file with a new
  version (`DuffOS-<version>.dsu`) is opened with *From a file...*, dropped on the
  window or opened in the File Explorer; the window says what it is, when it was
  made and by whom, and what it costs if the version before has to make room. On a
  computer with Secure Boot it also says whether the new version may be refused at the
  next start: most likely, if nobody has signed its kernel for that, and perhaps, if
  it is signed with another key than the one that runs. The keyboard is on *Cancel*
  then.
  *Install* writes it beside the one that runs. *Cancel* stops that at once, also while no server answers, and nothing of
  it stays, until the next start is being prepared. Then there are *Restart now*
  and *Later*. What the next start does with it is in [Starting an installed
  system](#starting-an-installed-system).
* **Go back...** has the version before used again from the next start on, for
  good. The one that runs stays in its place, so the same way leads back; until the
  restart *Keep this version* takes it back.
* **With a catalogue** the page says whether there is a later DuffOS, and *Install*
  fetches it, holds it against its sum and takes it.
* **Programs** is a list with a box to search in: every program of the catalogue
  with its version, what it is about, and how it stands, which is the size of what
  would be fetched, *installed*, or a newer version. *Install* and *Update now* are
  for the marked one, *Update all* for all that have a newer version. If a program
  needs others, the question names them, and they come with it. Everything is
  fetched first and installed then. What a program wants to be allowed is not said
  here, as the Installer says it of a package: the system asks when the program
  needs it (see [Permissions of programs](#permissions-of-programs)).
* **Look for new versions once a day** is a box, and it is not ticked. The computer
  looks while somebody uses it, says once for each version that it is there, and
  installs nothing by itself.

A catalogue is used only if whoever makes DuffOS has signed it, and never one that
is older than one that was there before. Every file is held against the length and
the sum that stand there. A program in it need not be signed itself, for the
catalogue answers for it; but a version of another maker does not take the place of
one that is installed. A network that shows a page of its own first, as in a
hotel, is told from a catalogue, and nothing is installed then.

On a computer with [users](#users) an administrator is asked before anything is
installed and before the box is ticked. A system that runs from an image cannot
be updated here, but programs can be installed on it. At the prompt the same is
`/System/Apps/update.app <file>`, and `update.app --check`, which says what is new.
`/docs/update.txt` has all of it.

### Users

A computer has no users at first. Whoever sits before it uses it, nobody is
asked for anything, and that is how the rest of this file describes it. The
first user who is made changes it, and when the last one is removed, everything
is as before.

**The page *Users* of Settings** makes them, changes them and removes them:

| To | Do this |
|----|---------|
| make the first user | *Create a user...*: the page asks for a name, and then the system asks for a password in a panel of its own, twice. An empty one is none |
| make another one | *Create...*: a name, and the box *Administrator, who may change the computer* |
| change one | the switch *Administrator* beside the name, *Name...*, *Picture...* (eight to choose from), *Password...* |
| remove one | *Remove...*, with *Keep files* or *Delete files*. The only administrator cannot be removed while there are others, nor somebody who is signed in, unless it is the only user |
| have the screen lock | *Lock after...*: 5, 10 or 30 minutes, or never; *Lock now* |

After an installation the guide of [the first start](#the-first-start) offers to
make the first user, with the same questions. An image and a live system have none.

**Where the files are:**

| Without users | With users |
|---|---|
| `/Home` | a folder for each: `/Users/anna`, `/Users/bruno`. Whoever is signed in sees his own as `/Home`, in every program and in every path |
| `/System/Recycle`, the Recycle Bin | `/System/Users/<number>/Recycle`; it shows as `/System/Recycle` |
| `types.txt`, `user.txt` and `apps` in `/System/Registry` | the same in `/System/Users/<number>/Registry` |
| | the list of the users, `/System/Users/users.txt`, and a copy of it, `users.old`. In place of a password it has what Argon2id makes of one |

The first user is an administrator and gets the files that are there, in one
step for each folder; an Explorer that shows them, or a prompt that stands in
one, goes on. A power cut in the middle is mended by the next start. When a
user is removed, his files are deleted, or go into the documents of the
administrator who has allowed it (of another one, if it is he who is removed);
those of the last one become `/Home` again.

**Signing in.** Before the desktop, and before any program is started, a panel
asks who uses the computer and for his password. It has *Restart* and *Shut
down* as well, and the sign of the layout, which a click or the Windows key
with the space bar changes. Up and Down choose the user. Somebody who is the
only user and has no password is let in without a question; without a password
everybody can sign in as him. Three wrong passwords cost nothing. After that
each one takes longer, 2, 4, 8, 16, 32 and then 60 seconds, for signing in, for
the lock and for an administrator together, and a restart does not make it
shorter. In the first half second of a panel none of its buttons works, *Restart* and *Shut down* among
them, so that nobody presses one that has come under his finger; and the second click of a double click on
it does not reach the window behind it.

**The lock and signing out.** The Windows key with L locks the screen, and so
does *Lock* in the Menu; after ten minutes in which nobody has touched the
keyboard or the mouse it locks by itself, but not for somebody without a
password. The key `user/security/lock after` has the minutes, and 0 is never.
Everything goes on behind the lock and nothing of it can be seen, but for the
titles of notifications. *Sign out* ends the programs, with the question about
work that is not saved, and nothing stays for the next user: no window, no
clipboard, no notification. One user is signed in at a time; *Change user* on
the lock signs the first one out, and is refused while he has work that is not
saved.

**Who asks for an administrator, and what a yes holds for.** What is
everybody's is changed by a program of the system that an administrator has
allowed it. The program does not say so beforehand: it tries, and if that is
what is missing, the system puts a panel over everything. It says who wants to
do what, "Settings wants to change this computer. Change the size of the
screen", and how long the answer holds. An administrator who is signed in gives
his own password (or only presses *Allow*, if he has none); for somebody else,
an administrator is chosen there and types his. *Cancel* changes nothing, and
the program goes on where it was.

| Who asks | When |
|---|---|
| Settings | the size of the screen, the processors, swap, the clock and the zone, the network and the name of the computer, *Uninstall*, the printers, the power button and the lid, whether sticks are opened, what the next start does, what programs may do for everybody, Bluetooth on or off, a device that is paired or removed, the password and the recovery key of the disk; and the users |
| the Installer | *Install* |
| *Install DuffOS* | at its start, to look at the disks |
| *Disks* | before the first change. Everybody can look |
| *Programs and Updates* | before something is installed, before going back, before the box *once a day* is ticked |
| *Recovery* | for everything that changes something |
| the File Explorer | when files of the system, of an installed program or of another user are to be changed, or somebody else's folder is to be opened; when the rights of such a file are to be changed; and before a disk is repaired |
| the Registry Editor | when a key of everybody's is changed |
| *Backup* | before the files of all users are backed up or put back, and before the settings of the computer are put back. One's own files take none |
| *Welcome* | before it changes something of the computer, such as its name, and only if there is a user. Whoever has just made the first one there has given his password a moment ago and is not asked again |
| the Command Prompt | for `uninstall`; for anything else only if one asks for it, with the command `admin` |

* **The yes is for this one program, until it ends**, or until whoever gave it is no administrator
  any more. It is not asked again,
  and no time runs out: whoever allows something should see that the window is
  closed afterwards. A program that is started from it asks for itself.
* **A change to the users is asked about each time** while somebody is signed
  in who is no administrator, and the yes is for that one change. Otherwise
  whoever was allowed another size of the screen could make himself an
  administrator in the same window.
* Notepad, Archive, Pictures and the desktop do not ask. They open files that
  come from others, and whoever got into them would have the rights as well. To
  change a file of the system, change a copy and move it there with the File
  Explorer.
* Nobody is asked for a stick that is plugged in or taken out, for the printer
  on a cable, for a camera in the program *Camera*, for the volume and for the
  brightness.
* A program that is not of the system cannot ask.
* **Some things nobody is asked about, for no program can do them**: to move, rename or remove a folder that the
  start looks for (`/Home`, `/Apps`, `/tmp`, `/System` and what it needs in there, `/Users` and the homes). And
  what says what is started, `/Home/.profile` and shortcuts (`.link`), is written by programs of
  the system only, whatever else a program may do with the files of the user.

**What is each one's own, and what is everybody's:**

| | |
|---|---|
| each one's own | the home folder and the Recycle Bin; which program opens which files; what the programs keep in the registry, and what they may do; and of the settings the colours and the theme, the desktop, the taskbar, the keyboard, the mouse and the touchpad, the language, the notifications, what is heard and how loud, the per cent beside the battery, and what is backed up, where to and how often. What a user has not set is as the computer has it |
| everybody's: it needs an administrator | the size of the screen, the network, the clock, the number of processors, swap, what the power button and the lid do, what the next start does, the printers, the devices that are paired by Bluetooth; the programs that are installed, and the version of the system; every file that is in no home, but for `/tmp`; disks as such, and with them *Install DuffOS*, *Disks* and the repair of a stick; the users themselves. A user can change his own name, picture and password without one |

Everybody can switch the computer off, restart it and choose the brightness of
the screen. A program that is not of the system can do no more than whoever has
started it, and of that only what it was allowed (see [Permissions of
programs](#permissions-of-programs)); it gets at nothing of another user, not by
any name of a file.

**Whose files are whose.** On a volume with [DuffFS](#dufffs), which is what a new
installation has, each file and folder has an owner, and says what he and what all
others can do with it.

* What is in a home folder belongs to its user, and nobody else gets there but an
  administrator.
* A new file belongs to whoever makes it, and is as open as the folder it is in:
  in `/tmp`, which is there for everybody, others can read and change it until its
  owner says something else, in the Properties of the File Explorer or with
  `rights`.
* An administrator can use the files of the others, once he was asked, and give
  them to somebody else (`rights -u`). What he has protected himself he does not change by
  mistake either, until he has taken the protection away.
* What is copied is a new file. What is moved keeps its owner and its rights; and
  into his own home nobody takes a file that he cannot read.
* **FAT32 has no owners.** On a system that runs from it the homes, the system and
  the programs are closed to others all the same, by the folder they are in, and so
  is what a repair has found without a folder (`/Recovered`), which may be
  anybody's. For a file anywhere else nothing can be said, and `rights` answers so.
  The log says at the start which of the two it is. On a stick or a second disk
  nobody's rights count, whatever format it has.

**What users do not protect from.** The passwords of the users keep others out of
the system that runs, and out of nothing else. Unless the [disk is
encrypted](#an-encrypted-disk), whoever starts another system on the computer, or
takes the disk out, reads and changes everything on it, the registry and what the
programs keep there included; only [swap](#swap) is encrypted in any case. Nobody
can bring back a password that is forgotten; if it is that of the only
administrator, there is no way yet to give him another one, but his files can still
be copied from the installation medium, on an encrypted disk with the password of
the disk or its recovery key. A [backup](#backup) on a stick is not encrypted,
unless the stick is: in DuffOS nobody gets at that of another user, and on another
computer everybody does. The log is one for all. It names the programs that were
started and who has allowed what, and of the files of a user it says only that they
are "a file of a user". Safe mode and [Recovery](#recovery) ask for the password
like any other start.

**If neither of the two lists of users can be read**, the computer says "The list
of users cannot be read. Nobody can sign in as long as it is so. The files on the
disk are still there.", with *Restart* and *Shut down*, and lets nobody in, Recovery
neither: whoever could damage a file would otherwise be let into all of them. The
installation medium does not repair the lists; what one can do there is to
copy the files. What it is to do is still to be decided.

### An encrypted disk

*Install DuffOS* can encrypt the partition that DuffOS and the files of its users are
on: a mark in the box *Encrypt the disk* on the page that says what will happen, or in
*Encrypt the new partition* where other systems stay on the disk. **It is done then or
not at all.** A DuffOS that is there already is not encrypted later, and nothing else
makes an encrypted volume, neither *Disks* nor the prompt. A stick is encrypted in the
same way: by installing DuffOS on it.

Before anything is written the program shows a **recovery key**, 40 letters and
digits in eight groups, and wants it typed on the next page, so that it is certain
that it was written down. It is shown this once. Then the system asks for the
**password of the disk**, twice, in its own panel, where no program hears what is
typed. Any password will do but an empty one; the panel says of a short one that it
is easy to guess.

**Whoever loses both has lost the files.** Without the password and without the recovery
key nobody can read them any more: no administrator, no installation medium, nobody
who has made DuffOS. There is no other way in. The paper with the recovery key opens
the disk like the password does, so it does not belong beside the computer.

**At every start** the computer asks before it reads anything of the system or of
the files, in the language and with the layout of the keyboard that were chosen
last. The sign in the field shows the layout, and a click on it goes to the next
one, for a password that was chosen with another. *Use the recovery key* is for the
day on which the password is forgotten; blanks and small letters make no difference
there, and a letter that is mistyped is said to be one. *Restart* and *Shut down*
are there too, and neither counts as a start that has failed. Three wrong passwords
cost nothing; from the fourth on there is a wait, of 2 seconds, then 4, 8 and so on up
to a minute, and a restart begins the count anew. **A keyboard by Bluetooth does not work
here**, for what it is paired with lies on the disk that is still closed. Safe mode,
Recovery and the version before ask in the same way.

**The password of the disk and that of a user are two.** The one of the disk is that of
the first user as far as the system is concerned: if he has taken the same for both, he
types it once, and whoever has opened the disk with it is signed in. If he
changes his own, that of the disk goes with it as long as both were the same. When he
is removed, his password still opens the disk, until an administrator gives it another.
There is one password for the disk, and all who use the computer have to know it, or
somebody has to start it for them.

**The page *Encryption* of Settings** says whether the disk is encrypted, and has
*Change the password...* and *New recovery key...*. Both take an administrator, and the
present password or the recovery key. What was there before opens the disk no more. A
new recovery key is shown first and asked back, as the first one was. If the disk fails
while that is written, the page says that the change is not complete, and that both, the
old one and the new one, have to be kept: at every moment one of the two opens it.

**A stick or another disk with such a volume** is *locked* when it is plugged in,
and a notification says so. **Open** in the File Explorer, `F5` in Backup or
`disks -o` at the prompt has the system ask for its password. It is closed when it
is ejected and when somebody signs out. (If it does not take what is still to be
written to it, it cannot be closed: then a notification tells whoever signs in next
that it is still open.) A [backup](#backup) on it is as closed as the stick is.

**What is encrypted, and how.** The whole volume, from its first byte to its last:
the contents of the files, their names, their sizes, the folders, the journal, the
registry, the logs. The cipher is AES-256 in the mode XTS, in pieces of 4096 bytes.
Its key is made of random numbers when the volume is made and never changes; it is
kept in front of the volume and once more at the end of the partition, wrapped once
with the password and once with the recovery key (XChaCha20-Poly1305). What unwraps
it is made of the password with Argon2id, which takes much memory on purpose, so
that guessing is dear: 64 MiB, three times over, where the computer in which the
password was made has 2 GiB or more, 32 MiB from 1 GiB on, and 19 MiB or less below
that. A computer that opens the disk needs as much of it free. If it has not, it
says so, and the recovery key opens the disk there, for that takes 7 MiB everywhere;
it is random, so nobody guesses it. [Swap](#swap) has a key of its own that is
forgotten with every start, and the report of a panic is written to the disk
encrypted, or not at all.

**What can be read all the same**, by whoever has the computer or its disk in his hands
while it is switched off:

* that there is an encrypted DuffOS, how large it is, how many passwords and recovery
  keys open it, and on a disk that was new, which places of it were ever written to. That
  says about how many files there have been at most at one time: DuffFS keeps what it knows
  of them in a row, at a place that follows from the size of the volume;
* everything on the small partition that the computer starts from (EFI partition): the
  kernel, the boot manager and its record of the versions, the language, the layout of
  the keyboard, the size of the screen and how many processors are used;
* where something was changed between two looks, by somebody who can copy the disk
  twice, though not what: the same text at the same place is encrypted to the same
  bytes;
* what other systems have on the same disk, and what was on it before: the
  place is not overwritten, so parts of that are found until DuffOS needs the room.

Not the files, not their names, not who uses the computer, and not which programs are
installed.

**What it does not do.**

* **It protects a computer that is switched off.** While it runs the key is in the
  memory, also behind a locked screen.
* **It does not notice a change.** The cipher hides what is written and has no sum
  over it. Somebody who can write to the disk cannot choose what a file says then,
  but he can turn a piece of 4096 bytes or a part of it into rubbish, or put back
  what was at the same place before. DuffFS notices rubbish in its own structures, which
  have checksums, and not in the contents of a file. **What was put back it takes for
  right**, for an old piece has a checksum that fits. So somebody who has copied the disk
  earlier can give a file, or the whole disk, the state it had then.
* **It does not check who asks for the password.** Somebody who has had the computer
  in his hands can put a kernel on the EFI partition that writes the password down.
  [Secure Boot with a key of one's own](docs/SECURE-BOOT.md) is against another
  kernel, and not against another system that he has put onto the disk: if the
  computer asks in another way than ever, or the files are not there, somebody was
  at it.
* **A new password does not reach old copies.** The key of the volume stays the
  same. Whoever has copied the disk earlier and knows the password it had then opens
  that copy, and with the key in it a later copy too. If a password has become
  known, the way is to install once more and to copy the files back.
* **What leaves the disk is as readable as the place it goes to**: a file on a stick, a
  backup, and what is copied from an encrypted stick to a disk that is not.
* **A short password can be guessed.** Whoever has the disk guesses on computers of
  his own, where nothing makes him wait.

If one of the two places with the wrapped key is damaged or cannot be read, the
other one is used and the first is written anew. If both are gone, the files are
lost, whatever one knows; so an encrypted disk needs a [backup](#backup) more than
another one does. An update to a version before 0.7.0 is refused on such a disk,
because that could not open it.

All of this was tried in QEMU, and nobody from outside has looked for a way around
it. **No real computer has started from an encrypted disk**, and how long the
question takes there, and how much slower a fast disk becomes, was not measured: the
cipher does about 200 MB in a second on one processor of the build machine, which is
less than a good SSD can.

### The registry

The settings of the system and of the programs are kept in one place. A
key is a path of names, a value is a text, a number, yes or no, or a list
(`[a, b, c]`).

| Branch | What it holds |
|--------|---------------|
| `system/...` | what Settings shows (`system/desktop/colour`, `system/taskbar/date`, `system/display/screen size`, `system/keyboard/shortcut hints`, `system/keyboard/layout`), the look (`system/appearance/theme`, `system/appearance/accent`), the language and the scale (`system/language`, `system/display/scale`), the mouse (`system/mouse/speed`, `system/mouse/left-handed`), whether windows take places at the edges and whether notifications come up (`system/windows/snap`, `system/notifications/show`), how many processors are used (`system/processors/use`), what the power button and the lid do and how bright the screen is (`system/power/...`), how loud everything is and what it comes out of (`system/sound/...`), the settings of the network (`system/network/...`, see [The network](#the-network)), the printers (`system/printers/...`), whether disks that are plugged in are opened (`system/storage/open removable disks`), whether there is swap (`system/memory/swap`), what is known of the clock of the computer (`system/clock/...`), what is backed up (`system/backup/...`), the touchpad (`system/touchpad/...`), whether Bluetooth is on (`system/bluetooth/on`), what the first start has still to ask (`system/first start`), where new versions come from (`system/update/...`), what programs may do for everybody (`system/permissions/...`), the programs of the Menu (`system/programs/<name> = <path of the file>`) and what was installed (`system/installed/<name>/...`, with the key of its maker and what it needs) |
| `types/...` | which program opens the files of an ending (`types/txt/program = notepad`) |
| `apps/<name>/...` | what a program keeps for itself; no other program reads or writes it but those of the system, and uninstalling the program removes it |
| `system/left/<id>` | that a program with this id was taken off and has left files in `AppData`: the key of its maker, or `nobody` |
| `user/...` | what the user has said about programs (`user/permissions/...`, see [Permissions of programs](#permissions-of-programs)); and on a computer with [users](#users) what he has set for himself, under the name it has in `system/` (`user/desktop/colour`), and after how many minutes the screen locks (`user/security/lock after`) |
| `secret/...` | what only programs of the system may read. The keys of the devices that are paired by Bluetooth are there (`secret/bluetooth`), and those not even such a program reads, only the system itself |

```
/> reg system/taskbar
system/taskbar/date = no
/> reg set system/desktop/colour = Sage
/> reg rm system/desktop/colour
/> reg set system/programs/peek = /samples/peek.app
```

A change counts at once: the desktop takes the colour while the command
returns, and the last line puts Peek into the Menu without an installation. A
key that is taken away gives back what holds when nothing is set. Every change
is on the disk before the command returns (the disk is told to empty its write
cache, too), in `/System/Registry`, one text file for each branch
(`system.txt`, `types.txt`, `secret.txt`, `apps/<name>.txt`), which can be read
and repaired by hand, but for `secret.txt`; with users the branches that are each one's
own are in his folder. They are plain text, those of `secret/` too. A line that says
nothing is passed over and a file that cannot be read is left out, each with a
line in the log, and what holds when nothing is set holds in their place. Only
the programs of the system may write there but for a program's own branch, and
only they may read the files, or the branches of other programs; `system/...`
and `types/...` everybody may read. On a computer with users a change to
`system/...` needs an administrator besides. **The file `secret.txt` no program
reads or writes at all**, an administrator's neither, and what is below
`secret/bluetooth`, the keys of the paired devices, no program can read, list, change
or remove by its name: whoever has the key of a keyboard can read what is typed on
it. An administrator can delete the file, and then every device has to be paired
again. A program that an administrator lets read the disk itself, block by block, gets
past that, and so does whoever takes the disk out: against the second an [encrypted
disk](#an-encrypted-disk) helps. The Registry Editor (see [Using
DuffOS](#using-duffos)) shows and changes the rest in a window.

What Settings shows can be set at the prompt and in the Registry Editor as well.
The keys that its pages for the mouse and the touchpad, the power, the sound, the
disks and Bluetooth have are these:

| Key | What it holds | When nothing is set |
|-----|---------------|---------------------|
| `system/mouse/speed` | how far the pointer goes when the mouse is moved: `1`, slow, to `9`, fast | `5`: as far as the mouse says |
| `system/mouse/left-handed` | whether the mouse lies in the left hand, and its two buttons change places: `yes` or `no`. It holds for mice, not for tablets, touch screens and touchpads | `no` |
| `system/touchpad/speed` | how far the pointer goes when a finger moves on a touchpad: `1`, slow, to `9`, fast | `5` |
| `system/touchpad/tap to click` | whether touching the pad for a moment is a click: `yes` or `no` | `yes` |
| `system/touchpad/natural scrolling` | whether what is in a window goes the way two fingers go (`yes`), or the view does (`no`) | `yes` |
| `system/touchpad/ignore while typing` | whether the pad does nothing while somebody types, and 0.4 seconds after: `yes` or `no` | `yes` |
| `system/bluetooth/on` | whether an adapter for [Bluetooth](#bluetooth) is used: `yes` or `no` | `yes` |
| `system/power/power button` | what a press of the power button does: `shut down` or `nothing` | `shut down` |
| `system/power/lid` | what closing the lid of a laptop does: `shut down` or `nothing` | `nothing` |
| `system/power/processor` | what matters more where a processor can be told: `saving`, `balanced` or `fast` | `balanced` |
| `system/power/brightness` | how bright the screen is, `0` to `100`, or `automatic`: as the firmware has it | `automatic` |
| `system/power/battery percentage` | whether the per cent stand beside the sign of the battery: `yes` or `no` | `no` |
| `system/sound/volume` | how loud everything together is, `0` to `100` | `60` |
| `system/sound/volume headphones` | the same while the sound comes out of headphones | `60` |
| `system/sound/muted` | whether nothing is heard at all: `yes` or `no`. The volume stays what it is, and holds again afterwards | `no` |
| `system/sound/output` | what the sound comes out of: `automatic`, or the name that Settings shows, such as `Speaker of Intel HD Audio`. While it is not there, or nothing is plugged into it, the system chooses | `automatic` |
| `system/storage/open removable disks` | whether a stick or another disk that is plugged in while the computer runs is opened: `yes` or `no` | `yes` |
| `system/memory/swap` | whether memory of programs goes to the partition for [swap](#swap), if there is one: `yes` or `no`, from the next start on | `yes` |

And these are those of [Programs and Updates](#programs-and-updates):

| Key | What it holds | When nothing is set |
|-----|---------------|---------------------|
| `system/update/source` | the address of the folder with the catalogue. No window sets it yet | nothing is asked for |
| `system/update/check` | whether the computer looks for new versions once a day: `yes` or `no` | `no` |
| `apps/update/last check`, `last catalogue`, `told` | when there was a catalogue last, in UTC; the date of the newest one, for none that is older is used; and the versions the user was told of. With users each has his own | |

What [Backup](#backup) keeps. On a computer with users each has his own, under
`user/backup/`, and those here are for the backup of all of them:

| Key | What it holds | When nothing is set |
|-----|---------------|---------------------|
| `system/backup/target` | the top of the volume that the backups are on: `/Volumes/STICK` | there is no backup |
| `system/backup/every` | how often one is made by itself: `day`, `week`, `month` or `never` | `day` |
| `system/backup/folders` | the folders that are backed up, as a list | the home folder |
| `system/backup/id`, `name` | the number by which the backups of this computer are known again, whatever the volume is called; and what the computer is called among them, if that is not its name | |
| `system/backup/last`, `told` | when the last one was made, and what the user was told of one that could not be made | |

What *Camera* keeps:

| Key | What it holds | When nothing is set |
|-----|---------------|---------------------|
| `apps/camera/camera` | the camera that was used last, by its maker, its product, its interface and its port: `1209:0020:1 5` | the first one there is |
| `apps/camera/size` | how large its picture is to be: `640x480` | one of about that size in which the picture moves |
| `apps/camera/mirror` | whether the window shows it like in a mirror: `yes` or `no`. A file never has it like that | `yes` |

And three that nobody has to set. The first is written by *Install DuffOS* alone
and says what [the first start](#the-first-start) is to ask, `everything` or `user`;
the word `pending`, which *Install DuffOS* wrote before there was a guide, asks
nothing. The other two are about the clock (see [The network](#the-network)):

| Key | What it holds |
|-----|---------------|
| `system/first start` | what the guide has still to ask. It takes the key away on its last page |
| `system/clock/hardware` | `local`, where another system looks after the clock of the computer. *Install DuffOS* writes it beside a Windows |
| `system/clock/ahead` | what the clock of the computer is ahead of universal time, as `+01:00`. The system writes it by itself |

The printers, which the page *Printers* writes, are numbered from 1 to 50:

| Key | What it holds |
|-----|---------------|
| `system/printers/default` | the number of the printer that is chosen beforehand; `0`, or nothing, is *Save as PDF* |
| `system/printers/paper` | the paper all programs begin with: `A4`, `A5`, `Letter` or `Legal` |
| `system/printers/<number>/name`, `address` | what the printer is called and where it is. Without the two it is none. One on a USB cable has an address such as `usb:03f0:1234:MXL0123456`: the maker, the model and the serial number |
| `system/printers/<number>/usb port` | where one on a cable was seen last |
| `system/printers/<number>/language` | what it reads: `pwg`, `urf`, `postscript`, `pcl` or `pdf`. One that can be asked is asked again each time |
| `system/printers/<number>/colour`, `both sides`, `pdf` | whether it can print in colour and on both sides, and whether it takes a PDF document as it is: `yes` or `no` |

And, for example, how everything looks and which layouts the keyboard has:

```
/> reg set system/appearance/theme = dark
/> reg set system/keyboard/layout = it
/> reg set system/keyboard/other layouts = [us, de]
```

The desktop, the taskbar and the windows follow at once, and so does every
program that is open. A program that was built for an older DuffOS knows only
the light theme: what it shows stays light, in a frame that follows the theme.

One more key is kept and handed to the programs, and nothing follows it:
`system/display/scale` (`100`, `125`, `150`, `200` or `automatic`), how
large everything is to be drawn.

**The language** is chosen in *Settings*, on the page *Language*, or with
`reg set system/language = it`, and everything turns to it at once. In
Italian are: the taskbar with its menus, the signs and the date; the names
of the programs and what the system tells in notifications; every program of
the system, with its menus and its questions, and the names of the keys in
them (*Canc*, *Maiusc*); the Command Prompt with its help and what its commands
tell; Clock and Hello; the choices of a start; and what every program takes
from the system's library, such as the window that chooses a file and the
reasons why something did not work.

Still in English are the samples other than Hello, the texts in `/docs`, the
log, the report of a system that has failed, and what the firmware shows. Names
stay as they are wherever they are part of a path: the folder *Documents* is
called that on the disk in every language, and only the place at the left of
the File Explorer that leads to it says *Documenti*; a new folder, and what is
added to the name of a copy, are named in the language in use. The keys of the
registry stay English, and so does the log, whatever is chosen, so that one
that is sent to somebody can be read. A text that has no translation is shown
in English.

The texts are files on the volume, in a folder for each language
(`/System/Languages/it`). They come from the folders `languages/` of the two
repositories; the README in the one of this repository says how such a file
is written, and `cargo xtask words` lists what a language lacks. Another
language needs no code, but for one line: what is shown before there is a
volume, the [choices of a start](#safe-mode), stands in a file of its own
(`boot.txt`) that is built into the kernel.

**The files on the disk.** `Home` holds what belongs to the user (with
[users](#users) it is a folder of `/Users`), with the folders `Desktop` (what is in
it is on the desktop), `Documents` and `Pictures` and a few files to try things on;
`/Home/.profile`, which is not there until somebody writes it, is for the Command
Prompt. `/readme.txt` and the texts in `/docs` (`desktop.txt`, `notepad.txt`,
`explorer.txt`, `archive.txt`, `pictures.txt`, `camera.txt`, `player.txt`,
`pdf.txt`, `calculator.txt`, `shell.txt`, `programs.txt`, `network.txt`,
`disks.txt`, `backup.txt`, `install.txt`, `update.txt`) describe the system from the
inside, and `/samples` has
files for the commands of the Command Prompt, seven programs and the two packages.
`/Volumes` is there while a stick or another disk is open, and has a folder for
each; it is on no disk itself, and nothing else can be put there. `/System/Apps`
holds the programs of the system and `licences.txt`, which says what others have
written in it (see [Dependencies](#dependencies)), `/System/Libraries` the code that several of them
share, `/System/Registry` the registry, `/System/Fonts` the font in four sizes with
its licence, `/System/Languages` the texts of the other languages,
`/System/Certificates` the certificates of this computer (see [The
network](#the-network)), `/System/Keys` (once there is one) the makers of packages
that the user trusts, `/System/Versions` the kernel and the boot manager of this
version, with their sums (and, on a disk that DuffOS is installed on, whole versions
that are not in use, see [Starting an installed
system](#starting-an-installed-system)), `/System/Logs` the log of this start and of
the two before it, the reports of a system that has failed (see [The log](#the-log))
and that of a check that was asked for (`check.txt`), and `/Apps` (once something
was installed) a folder for each installed program. `/Recovered` is there after a
repair that has found something without a folder. The next repair puts more into it on
DuffFS, and makes a `/Recovered 2` on FAT32 if the first is still there. With
[users](#users) only an administrator gets into either. `/Home/AppData` has a folder
for each program that is not of the system and keeps files for itself. What such a
program may read and change is in [Permissions of
programs](#permissions-of-programs). It counts by whatever name a file is called:
on FAT32 a folder can have a short one beside its own (`/APPS~1`), and that is the
same folder.

Some things are there for moments only, and at the latest the next start takes
them away: `/System/Installer` with what is being installed or fetched, and
`/System/Versions/<version>.new` while an update is written. What was put aside
when the settings were put back is in the folders `old`, `old 2` and so on beside
the files of the registry, until somebody deletes it.

On a computer where neither the processor nor the firmware has a generator
of random numbers there is one more file, `/System/random seed`: what the
random numbers of the next start are made from, among other things. It is
the only file no program can read, not even one of the system, and none can
put another in its place. It may be deleted; the next start does without it.

One more small file is not on this volume but on the partition that the
computer starts from: `\DUFFOS\SETTINGS.TXT` has the four settings that the
start needs before it can read the registry, which are the size of the screen,
the number of processors, the language and the layout of the keyboard. The
system writes it two seconds after one of them was changed, or at the shutdown.
The registry has the last word: if the file is missing, damaged or says
something else, the start notices, says so in the log and writes it anew, and
the next start is right. A live medium has none.

Beside it there can be `\DUFFOS\NEXT.TXT`, on a disk or a stick that an image
was written to: what the next start does, for once (see [The next
start](#the-next-start)). The start takes it out before it does it. If this
file is damaged, the start is one like any other, and the system puts it in
order.

One file is there only for moments: `/System/firmware.txt`, from just before
the firmware is asked for one of its variables (what the computer starts) until
two seconds after the last time. If it is there after a start, the computer did
not come back from such a question. The first time that is taken for a power cut, and
`/System/firmware-once.txt` remembers what was asked for until the firmware has come back from it. Only if a
second start ends with the same does DuffOS ask the firmware for no variable any more: the log says so, and the
page *Start* of Settings and *Recovery* have it tried again. It asks when
*Install DuffOS* makes the entry that starts the new system, when the next start
is to show the settings of the computer (see [The next
start](#the-next-start)), and at the Command Prompt of a test build.

### Safe mode

A start in safe mode runs only what is needed to put something right: when the
desktop does not come, when nothing on the screen can be read, or when a
program that was installed gets in the way. There are three ways to it:

* **Hold F8 down while the computer starts**, until a list appears. Pressing
  it again and again does the same; one short press does not, for the firmware
  throws away what was pressed before it looks for a system. The kernel looks
  for the key for an eighth of a second.
* **Ask for it while the system runs**: `reboot safe` at the prompt, or the
  page *Start* of Settings. Both hold for one start, and `reboot choices`
  brings the list without a key held down (see [The next
  start](#the-next-start)).
* Write the word `safe` into the file `\DUFFOS\OPTIONS.TXT` on the first
  partition of the disk or the stick, on another computer: from then on every
  start is one in safe mode, until the word is taken out. This way does not
  need the keyboard of the firmware. The word `choices` shows the list at
  every start.

The list is in the language of the system, on the text screen of the firmware:

| Choice | What it does |
|---|---|
| Start DuffOS | a start like any other |
| Safe mode | see below |
| Recovery | safe mode, with one window in place of the icons that puts things right: see [Recovery](#recovery) |
| Settings of the computer | the computer starts again and shows the setup of its firmware. The line is only there if the firmware offers that |
| Turn off | turns the computer off |

Up, Down, Home and End choose, Enter starts. Without a key for thirty seconds
DuffOS starts by itself, as it would have without the list.

In safe mode this is different, and everything else is as always:

| Part | In safe mode |
|---|---|
| Screen | the largest size up to 1024x768 |
| Look | the colours and the theme of a new system. What is chosen in Settings, the size of the screen too, stays stored and shows at the next start |
| Processors | one |
| Network | not started: no adapter is touched. The sign in the taskbar is crossed out, and `ipconfig`, `curl` and the others say *The network is not started in safe mode* |
| Sound | not started: no device for it is touched, on a USB cable neither. A program that plays goes on as if it were heard |
| Menu | the programs of the system alone. What was installed can still be started from the File Explorer and at the prompt; what it has no permission for yet it does not get, for nobody is asked |
| Swap | not used |
| USB devices for programs | none is given to a program, so no printer on a cable is in the list, and there is no camera |
| Bluetooth | not started, so a paired keyboard does nothing: one with a cable is needed |
| Backup | none is made by itself. The program can be opened, and puts back what one chooses |
| Keyboard | the layouts that were chosen, and the American one besides, in case the wrong layout is what went wrong: System+Space changes to it where no other was chosen, and otherwise it stands in the list on the page *Keyboard* of Settings. What is changed with the key is not kept |
| Taskbar | the words *Safe mode* beside the clock |
| Tables of the firmware | the programs in them are not run (see [Drivers and services](#drivers-and-services)). An adapter or a controller that can only interrupt by a line is looked at a hundred times a second instead. The power button works, and does what was chosen for it; nothing else that the firmware reports is listened to, the lid included, and there is no battery, no brightness and no temperature; the processors rest in the simplest way, and the clock ticks on. A touchpad on I2C is not found without them, so a mouse is needed then |

The disks, their check and repair, the keyboards, mice and disks on the USB,
the notifications and the log are what they always are; and on a computer with
[users](#users) one signs in as always. The start after it is a usual one,
unless the file says `safe`.

This is the list of a start without the boot manager, from an image or a stick.
The boot manager shows the same one with more in it.

### Recovery

For a computer that starts, and not as it should. Recovery is one window, alone on
the screen in place of the icons, in safe mode. Three ways lead to it: the row
*Recovery* in the list that F8 brings, `reboot recovery`, and the page *Start* of
Settings. If the kernel of the version that is used is gone, the boot manager
starts another one for it.

| Row | What it does | Grey when |
|---|---|---|
| Go back to DuffOS 0.6.0 | the version before is used again, for good; the one that runs stays, and the same way leads back | there is none; the system runs from a medium or from an image without the boot manager |
| Check the disk | the next start looks through the whole volume of the system and puts it in order; a notification says what was found, and so does `/System/Logs/check.txt`. `reboot check` is the same | the system runs from memory |
| Put the settings back | the settings of the computer, and of whoever is signed in, are those of a new one. The old files go into a folder `old` beside them. What stays: the programs that were installed, the language, the keyboard, the time zone and what is known of the clock, where the backups are, the devices that are paired by Bluetooth, and what the first start has still to ask | never |
| Take a program off | one that was installed from a package goes, with its icon | none was installed |
| Repair the start | what the computer starts DuffOS with is written again where it is missing, damaged or cannot be read: the kernels, the boot manager, the boot record and the entry in the firmware; also a damaged partition, if no other system has files there. Every good start looks whether that partition is in order: if not, a notice leads here, and no update is taken until it is repaired | the system runs from a medium or from an image without the boot manager |
| Look at the last failure | shows the report of it (see [The log](#the-log)) | there is no report |
| Command Prompt | | never |

*Restart* and *Shut down* are at the lower right. A row that is grey says why.
Everything that changes something asks first and says what stays. When the window
is closed the icons come, and the system goes on in safe mode.

**What it cannot do.** It signs in like every other start, and nothing in it gets
around a password; what changes something asks for an administrator. It writes from
the volume of the system, so it needs one that can be opened:

* If the volume cannot be used, there is only a window with the Command Prompt that
  the kernel carries, and a notice: "The disk with DuffOS cannot be used. Start
  the computer from the medium you installed it from, and choose Repair in Install
  DuffOS." If it is the disk that gives an error, the notice is "The disk with DuffOS
  cannot be read" instead, and says to have the files copied before anything is
  installed on it. If the disk is encrypted and both copies of its keys are damaged, it
  is "The disk with DuffOS cannot be opened", and nobody can read the files any more.
* If DuffOS does not start at all, or the files it would write from are damaged
  too, it is the medium as well: *Repair the DuffOS that is there* (see [Installing
  DuffOS](#installing-duffos)). An encrypted DuffOS it does not repair.
* If the list of the users cannot be read, nobody is let in (see
  [Users](#users)).

After the boot record was made anew the list of the choices is shown for five
seconds at every start, because nobody knows any more whether another system is
there. Nothing takes that back yet.

### Starting an installed system

How DuffOS gets onto a disk is in [Installing DuffOS](#installing-duffos).
A newer version comes in one file, and what takes it is below. A newer medium
brings it as well: *Repair* offers that, beside the repair that leaves the version
that is there.

On a disk that DuffOS is installed on, the firmware does not start the kernel
but a small program beside it, the boot manager
(`\EFI\DUFFOS\bootmgr.efi`). It is there for the moment in which a new kernel
does not start: whoever has changed the only one there is has a computer that
does nothing any more.

* **It keeps the version before.** The kernels stand beside each other in
  `\EFI\DUFFOS`, each with its version in its name, and a small file, the boot
  record (`start.txt`), says which one is used and how the last starts went.
* **Each version has its own programs**, libraries, texts and fonts, and they
  change places with it. Those of the version that runs are in `/System/Apps`,
  `/System/Libraries`, `/System/Languages` and `/System/Fonts`, where a file
  `version.txt` says whose they are; those of the other one lie in
  `/System/Versions/<version>`, beside its kernel and its boot manager. The
  kernel moves its own ones into place before it reads anything from there. If
  the power goes in the middle of that, the next start puts it right, whichever
  version it is.
* **A new version has one try.** It counts as good when the desktop has been
  there for ten seconds, or when the computer is shut down in an orderly way
  before that. If it panics, the report is shown and saved as always, the
  computer restarts after ten seconds, and the version before starts again. It
  does the same if nothing has moved on for three minutes, from the first moments of the kernel to a desktop that
  goes on. How long the start takes does not matter, and whoever looks for the password of the disk is not hurried. A kernel that dies without a word, before its first line even, has
  had its try as well: the record says *tried* before the kernel is loaded. One
  that does not find its own programs goes back at once.
* **The user is told.** After a good start a notice says "DuffOS 0.8.0 is used
  from now on", and that the version before can be started with F8; after a
  start that went wrong, "DuffOS 0.8.0 did not get to the desktop. The computer
  went back to DuffOS 0.7.0." The page *About* of Settings names both versions
  afterwards.
* **What nobody needs any more goes** after a good start: the kernels and the
  versions but for the one that is used and the one before it, and one that has
  failed. The boot manager of the new version takes the place of the old one.
  The copy of it with which a disk starts anywhere (`\EFI\BOOT\BOOTX64.EFI`)
  follows one start later, when the new one has shown that it can start this
  computer.
* **Two starts in a row that do not get to the desktop** bring up the list of
  the choices with a sentence that says so, and with *Safe mode* marked.
* **F8 or the space bar**, held or pressed during the first half second, brings
  the list up too. It is that of [safe mode](#safe-mode) with two rows more:
  *Start the version before*, which `reboot previous` does without the list
  (see [The next start](#the-next-start); to go back for good is in [Programs and
  Updates](#programs-and-updates) and in [Recovery](#recovery)), and *Another system* where the
  firmware has the entry of one, Windows for example. DuffOS then asks the
  firmware to start it next and restarts, so that the other system starts as if
  there were no DuffOS. On a disk that has another system as well the list
  comes at every start, for five seconds.
* It speaks the language that is chosen in Settings, and takes a damaged boot
  record, or a disk that cannot be written, for no reason not to start.

**What there is no way back from.** One can go back to the version before, and
to no other. What belongs to no version stays as the newer one has left it: the
registry, the files in `/Home`, the programs that were installed, and the
certificates. A version that cannot read the volume is not offered, and before
0.7.0 none can read DuffFS, which a new installation has. If somebody has taken the programs of a version
away that has proved itself, it runs with those that are there, and a notice
says so.

**The file a new version comes in** is called `DuffOS-<version>.dsu` and has
all of the version in it, some 30 MB: the kernel, the boot manager, the
programs and their library, the languages and the fonts. [Programs and
Updates](#programs-and-updates) takes it in a window, wherever the file came from,
and so does the same program at the Command Prompt:

```
/> /System/Apps/update.app /Home/DuffOS-0.8.0.dsu
DuffOS 0.8.0 of 2027-01-15, signed by Test maker: 57 files, 31.4 MB.
Writing it...
Reading it again...
DuffOS 0.8.0 is ready. It is used from the next start.
```

* **Only who makes DuffOS can sign it.** The
  system knows a maker of updates by a key that is part of it, since version 0.7.0
  (see [Keys of whoever publishes
  DuffOS](#keys-of-whoever-publishes-duffos)). What is above is a build for tests. A
  maker of packages whom the user trusts does not count here, and there is no
  way around it.
* It looks at the signature, whether the version is later than the one that
  runs and can be taken by it, whether there is room on the volume and on the
  partition the computer starts from, and at every byte. What is not taken gets
  one sentence, and nothing was changed then.
* The version is written beside the one that runs, and read again. One can go
  on working, and if the power goes, nothing has happened. The next start tries
  it, as above.
* If the kernel of the version before has to go so that the new one has room,
  or if Secure Boot is on and nobody has signed the kernel of the new one for it,
  it says so and does nothing without `-f`; in the window it is said before
  *Install* is pressed.
* On a computer with [users](#users) it has an administrator asked.
* A system that runs from the ISO image or from the image for a stick is
  replaced with its medium.

`/docs/update.txt` says the same for the user.

**No update between two versions that were published was ever taken**; what there
was came from the build tool, in the scenarios.

### The next start

What a computer does when it starts can be said while DuffOS still runs,
without a key that has to be held down at the right moment. It holds for **one
start**: the one after it is like any other, also if the power goes in between.

| At the prompt | On the page *Start* of Settings | What the next start does |
|---|---|---|
| `reboot` | *As usual* | what every start does. (`reboot` alone leaves standing what was asked for on the page) |
| `reboot safe` | *Safe mode* | it starts in [safe mode](#safe-mode) |
| `reboot recovery` | *Recovery* | it starts with [Recovery](#recovery) in place of the icons |
| `reboot check` | *Check the disk* | it looks through the whole volume of the system and puts it in order, and then it is a start like any other. A notification says what was found, and `/System/Logs/check.txt` has it in words |
| `reboot choices` | *Show the choices* | it shows the list that F8 brings, and waits half a minute for a choice |
| `reboot previous` | *The version before*, with its number | it starts the version of DuffOS before this one, once. The one that is used every day stays the same |
| `reboot firmware` | *The settings of the computer* | the computer shows the setup of its firmware before it starts anything |

`reboot` with a word restarts at once. On the page a click, or Enter, asks the
system for it, and **Restart now** does the rest; whoever restarts or shuts
down later gets it then. There is one wish at a time: another one takes its
place, and *As usual* takes it back. If the restart is called off, because a
program has work that is not saved, `reboot` takes its wish back too, and what
was asked for before it holds again.

**What can be asked for** depends on who starts the computer. The page lists
what there is, with the reason below it if this computer cannot do the rest.
(That there is no version before this one it does not say: most computers have
none.) The prompt says why not in one sentence, and restarts nothing.

| Started from | Safe mode, Recovery, the check, the choices | The version before |
|---|---|---|
| a disk DuffOS was installed on, by the boot manager | yes | yes, if there is one: after an update that proved itself |
| a disk or a stick that an image was written to | yes | no |
| a live medium | no: it keeps nothing | no |

The settings of the computer are there wherever its firmware offers them. With
[users](#users) it takes an administrator to say what the next start does,
because it concerns everybody who uses the computer: the page has one asked,
and at the prompt `admin` does. A plain restart is everybody's.

**Nothing is done that cannot be taken out again.** Whoever starts the computer
takes the wish out before he does it. If the disk does not let him, every start
would be the same from then on, so this one is a usual one, and a notice says
so: "This start is not the one you asked for". Only the boot manager shows the
list of the choices all the same, for there somebody chooses. When a new
version waits for its first start, the wish goes first and the new version
waits for the next usual start. If the boot record is damaged, nothing can be
asked for: the prompt and Recovery say so, and *Repair the start* there comes
first.

### DuffFS

DuffOS has a file system of its own, and **a new installation has it, and so has
every disk image**. FAT32 is what the partition has that the firmware starts from,
for the firmware reads nothing else, and the medium with *Install DuffOS*, which is
a disk in memory. Besides it is there for whoever asks for it, with the box in
*Install DuffOS* or with `--file-system fat32` when an image is built, and for a
DuffOS that was installed on it before: nothing is converted.

What it is for is what happens when the power goes. On FAT32 a change is many
writes, and what a cut leaves in between has to be looked for on the whole
volume at the next start. DuffFS writes a change into a journal first, with
one flush, and to its place later: the next start completes what is in the
journal and is done. Every block that says where something is carries a sum,
so that a damaged one is noticed and not believed. It also asks the disk for
far less: a start reads from the disk 306 times where it reads 1,621 times with
FAT32, counted by QEMU on the same image, and an idle system writes nothing on
either. And it has a place for the owner and the rights of a file, which FAT32 has
not (see [Users](#users)).

What is wrong with a volume the start says in the log, and the user hears of
it in a notification once there is a desktop:

| What was found | What is done |
|---|---|
| the power went | the changes in the journal are completed, with a line in the log. Nothing is checked |
| one of the two superblocks is damaged | it is written again from the other one |
| something else is damaged, in one of the folders the start goes into | the volume is repaired at once. Where the entry of a file is gone the file is lost; what has lost its folder is put into `/Recovered`. The log names up to ten files of each kind, unless the volume has [users](#users): then those of a user are "a file of a user" there. The notification says that there is something to read |
| damage that shows while the system runs | nothing is changed on the volume any more, a notification asks to restart the computer, and that start repairs it |
| somebody has asked for a check (see [The next start](#the-next-start)) | everything on the volume is looked at, and what is wrong is repaired |
| it was made by a newer version of DuffOS | it can only be read, or not even that, and nothing on it is changed |

**FAT32 is repaired as well.** After a power cut the start looks through the
volume, and if something on it is damaged it is put in order there and then: a
file that leads nowhere ends before that, one of two that share a piece gets a
copy, a folder that nothing leads to any more is in `/Recovered` with everything in
it, or in `/Recovered 2` if there is one from an earlier repair. A report in words,
`report.txt` in the same folder, says what became of what. If the
power goes in the middle, the next start begins the repair again. The partition the
firmware starts from is only put in order as after a power cut, for it may belong
to another system too.

What does not work on DuffFS:

* No other system can read it, so nobody can put a file on such a stick from
  another computer, or read the log from it. `cargo xtask volume` can, on Linux and
  with an image anywhere (see [Building](#building)). Another DuffOS can, too (see
  **Sticks and other disks** in [Using DuffOS](#using-duffos)); and a second stick
  with FAT32 goes to and fro between all of them.
* After an update there is no way back to the version before as long as that
  one is older than 0.7.0, for none of those can read it.
* It has room for a limited number of files, one for every 16 KiB of the volume
  (5,504 on that of the image), and nothing shows how many are left.
* The contents of files have no sums: a damaged block in the middle of a
  picture is not noticed by the file system.
* A repair at the start does not say how far it is. On the image it takes a
  moment; on a large disk nobody has seen one.

The format is written down in [docs/DUFFFS.md](docs/DUFFFS.md), so that one can
write another reader from the document alone. There is one, among the tests:
it was made that way, without a look at the driver, and the two are held
against each other. It is a program as well, `duff-read`, with which the images are
looked at that are published.

### Disks

A program of the Menu that shows the disks of the computer and what is on them,
and changes it: the disks at the left, and for the marked one a bar in which every
partition has its share, and a table with its number, its name, its format, its
size, how much of it is free, and how it is doing. It is also behind *Manage
disks...* in the menu of *Computer* in the File Explorer and on the page *System*
of Settings.

| To | Do this |
|---|---|
| format a partition | **Format...**: FAT32, which every computer reads and where a file has 4 GB at most, or DuffFS, which DuffOS alone reads |
| make one in free room | mark the room, **New...**, and choose how large |
| take one away | **Delete...** |
| look whether one is damaged, and repair it | **Check...**; for the one DuffOS runs from it offers to do it at the next start |
| take a stick out | **Safely remove** |
| begin anew with a disk | **Whole disk**, *New partition table...*, with one partition or none |
| write the image of a disk to a stick, the ISO image of DuffOS for example | **Whole disk**, *Write an image to this disk...*. It is read back and compared |
| keep a disk as a file | **Whole disk**, *Make an image of this disk...*, every byte of it. From a disk that is dying it takes first what can be read quickly, then the bad places once more in small pieces; what is missing is zeros in the image and stands in a list beside it, `<name>.missing.txt` |
| put a table in order whose first copy is damaged | **Repair the table...**, which stands there only then. Nothing is lost |

* **Everything that is lost is said before**, with the name of the partition, the
  disk and its size, and the answer that changes nothing is marked. Before a whole
  disk is erased the word "erase" has to be typed.
* **Some things are not touched at all**: the disk DuffOS runs from and the one the
  computer was started from, disks that Windows uses together, and what another
  program holds, which is named. Partitions of Windows and Linux are shown and can
  be deleted, but not formatted. A disk with an older table (MBR) gets a new table
  or an image, and nothing else. A grey button says why.
* **If the power goes in the middle**, all other partitions are as they were. A disk
  that was to get a new table or an image can have nothing on it then; it is done
  once more.
* On a computer with [users](#users) everybody can look, and an administrator is
  asked before the first change.

What it does not do: make a partition larger or smaller, say how healthy a disk is,
or make an image of the disk DuffOS runs from, which changes while it is read. **No
real disk was ever divided with it.** `/docs/disks.txt` says the same for the user.

### Backup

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
| where | in the folder `DuffOS Backup` of the disk, one below it for each computer, by its name, and with [users](#users) one below that for each of them. Any disk that DuffOS can write to will do. The one the system runs from can be chosen after a question: that helps when a file was deleted by mistake, and not when the disk breaks. There a user has the folder in his home folder |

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
[Users](#users)), a file gets its rights back, also from a stick with FAT32, and
belongs to the user whose folder it is put into, whoever does it.

**Check...** reads every backup from its beginning to its end and says which file of
which backup is damaged. The next one copies anew what is still there on the
computer.

* **Whoever holds the disk can read the backups**, and the window says so: they are
  encrypted only if the disk is (see [An encrypted disk](#an-encrypted-disk)). One
  that is locked has to be opened first, with `F5` or by choosing it anew; the
  backup of the day does not ask and says that the disk is locked. The files are in
  the folder `objects`, in pieces of 16 MiB at most, each called by the sum of what
  is in it; one that gets smaller by it is packed with gzip, and its name ends with
  `.gz`. The text files in `snapshots` say which piece belongs to which file. So
  they can be put together on any computer, without DuffOS.
* On a computer with [users](#users) each backs up his own files, and **nobody gets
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
this disk...* in [Disks](#disks). In [safe mode](#safe-mode) none begins by itself.
**It has never run on a real computer or a real stick.** `/docs/backup.txt` says the
same for the user.

### Swap

What programs have in memory and have not used for a while can go to the disk, so
that they have more memory together than the computer has. There is nothing to do
for it: *Install DuffOS* makes a partition for it where the room is large enough
(see [Installing DuffOS](#installing-duffos)), and every usual start uses it.

* **It is always encrypted**, with a key that is made at each start from random
  numbers and kept in memory alone. When the computer is off, nobody can read what
  is there any more, DuffOS neither. If the system has not collected enough chance
  for a key, there is no swap; it is never written without.
* **What goes** is memory that a program can write to and that nobody has used for
  a round; the program the user works in is asked last. What comes back does so by
  itself, when the program wants it. What windows show, the kernel and everything
  that is in it stays in memory.
* **A program may have** a quarter of the memory and the swap together, and 4 GiB at
  most.
* **It can be turned off** in Settings, on the page *About*, with **Swap...**: "Move
  memory to the disk" or "Keep all of it in memory", from the next start on. The
  page says how much there is and how much of it is free, and the Task Manager shows
  it below the memory.
* **Not used** is it in safe mode, and by a DuffOS that runs from a stick or from
  the installation medium: that is a guest on the computer and writes nothing to the
  disks it finds. A disk that can be taken out is never used for it.
* **If the disk fails**, a program whose memory cannot be read back is ended, with a
  notice that says so, and the others go on.

If everything is full, a program is ended as on a computer without swap (see **Task
Manager** in [Using DuffOS](#using-duffos)). Once, one of two
programs that exchanged their pages with the disk was ended although there was room on
it: a large file was opened just then. That is a fault, and not corrected yet. `cargo xtask image --swap 256` makes a
disk image with such a partition.

### The network

DuffOS reaches a network over a cable, through one Ethernet adapter. It
has three drivers:

| Driver | Adapters it was run with, all of them emulated | Adapters it was written for and never run with |
|--------|-------------------------|-----------------------------------------------|
| `e1000` | Intel 82540EM (the `e1000` of QEMU), 82545EM (the `e1000` of VMware, `e1000-82545em` in QEMU), 82574L (the `e1000e` of both) | Intel 82571, 82572, 82573, 82574LA and 82583V, on boards and cards; 82577, 82578, 82579, I217, I218 and I219, in the chipset of a PC |
| `igb` | Intel 82576 (the `igb` of QEMU) | Intel 82576NS, 82580, I350, I210 and I211; I225 and I226, for 2.5 Gb/s |
| `realtek` | Realtek RTL8139C+ (the `rtl8139` of QEMU) | Realtek RTL810xE, RTL8111 and RTL8168, and as Killer E2500B and E2600; RTL8125, for 2.5 Gb/s, and as Killer E3000 |

The log says so of an adapter that has never been tried, after the line that
it was found: `The driver for the Intel I219-V Gigabit Ethernet has not been
tried on a real machine yet; if it does not work, this log says how far it
came`. With several adapters all are started, and the first on the bus that
has a cable in it is used; the log names the others. An RTL8139 from before
the C+ mode (with a revision below 0x20) is not driven, and the log says why.

The TCP/IP stack is the crate [`smoltcp`](https://crates.io/crates/smoltcp),
inside the kernel, and speaks IPv4 and [IPv6](#ipv6). A computer with another adapter, or with
none, starts as before, and one line of the log says which of the two it is.
An adapter for Wi-Fi is named as one: `Wi-Fi adapter at 03:00.0 (Intel
[8086:2723]) is not used: DuffOS has no driver for Wi-Fi; it reaches a
network over a cable only`. If the computer has no other, the sign in the
taskbar, Settings and `ipconfig` say the same.

**At the start**, after the registry is read and before the desktop is
there, the adapter is found and started, and the log says what came of
it. The start waits a little for each step, so that the log on the
screen tells the whole story: three seconds for the cable, five for an
address, two for the time. What has not come by then comes later, and
has its line then.

```
[  OK  ] Found network adapter at 00:02.0 (Intel 82574L Gigabit Ethernet [8086:10d3], MAC 52:54:00:12:34:56)
[  OK  ] Routed the interrupt of the network adapter at 00:02.0 (MSI, vector 0x50)
[  OK  ] Started network adapter (64 receive and 64 transmit descriptors, interrupts by MSI)
[  OK  ] Started network (smoltcp 0.14.0; computer name duffos; address from DHCP)
[ INFO ] Network link is up (1000 Mb/s, full duplex)
[  OK  ] Got an address from DHCP (10.77.0.50/24 from 10.77.0.1, lease 2 h; gateway 10.77.0.1; DNS 10.77.0.1)
[  OK  ] Set the clock from the network (10.77.0.1: 2026-12-10 20:41:07 UTC; zone +01:00 by the clock of the computer)
```

With a place chosen the last line ends with `zone +01:00 as set for Rome`.

Every adapter interrupts when a frame has come in: those on PCI Express and
inside a chipset with a message of their own (MSI or MSI-X), and the others by
a line. These are the ones for the PCI bus (82540EM, 82545EM and the 8139C+)
and the first Realtek models for PCI Express (8168B, 8101E, 8102E and 8103E),
whose messages are not to be trusted. Where such a line ends only the tables of
the firmware say, so in safe mode, and wherever an interrupt turns out not to
arrive, the adapter is looked at 100 times a second instead, and the line says
so: `polled 100 times a second; no interrupt line`. An adapter that the
firmware, or a system that ran before, has left asleep is woken first, and so is
every controller for disks, USB, sound and I2C, and a bridge that others are behind.
An adapter that could not be started is named with the reason, in the
taskbar, in Settings and by `ipconfig`.

Without an adapter the one line is `[ INFO ] No network adapter found;
the network is not used`; an adapter DuffOS has no driver for is named with
its numbers and `it is not used`. Neither is a warning: a computer without a
network is a whole computer.

**The address** comes from a DHCP server, which is also told the name of
the computer. The lease is renewed when half of it has passed, with a
line in the log. A server that does not answer gets a warning after ten
seconds and is asked again every five; a lease that runs out, or that
the server takes back, costs the address and the connections that were
open, which the log warns about, and the asking begins anew. When the
cable is pulled the address is given up at once, and asked for again
when the cable is back.

An address can be set by hand instead, in Settings or in the registry:
the address, the mask, and, if there are any, a gateway and a name
server. It is in use a moment after it is set, without a restart, and so
is the way back to the DHCP server. What the registry holds and cannot
be an address is passed over with a warning that names it.

**Names** are looked up with the name servers the DHCP server named, or
the one set by hand. **The time** is asked from a time server (SNTP):
the one the registry names, else the one the DHCP server names, else
`pool.ntp.org`. An answer sets the clock the taskbar shows and the dates
files get; the clock of the computer itself is not written. The server is asked
again every six hours. If none answers, the log warns once, the clock goes on from
what it has, and the asking is repeated every five minutes. With the switch
in Settings off, the clock of the computer is all there is, and *Set* on the
page *Date and time* writes it.

**The zone and summer time.** What the clock shows for a time of the network is
said by the place that is chosen, in the guide of [the first
start](#the-first-start) or on the page *Date and time* of Settings:

* **A place** has its zone and the rules by which the clocks are changed there. At
  the second of a change the clock of the taskbar, the dates of files, the log and
  `date` go by the new time, and the log says so: `The clocks have changed in Rome:
  they are +02:00 from universal time now, +01:00 before`. There are 54 lines of
  places, 22 of them with such changes, by ten rules: Europe, North America, Chile,
  Egypt, Lebanon, Israel, Australia, Lord Howe Island, New Zealand and the Chatham
  Islands. Until 2040 all of them were compared with the time zone database that
  other systems have, in its version 2026f. The rules are part of the system: **if
  a country makes other ones, it takes a newer DuffOS.**
* **Automatic**, which is what the images have, takes the clock of the computer to
  show the time of the place, so the zone is what lies between it and the time of
  the network, to the quarter of an hour. There are no rules then: whoever changes
  the clock of the computer has changed the time.
* **A number**, `+01:00`, holds all year. It was all there was before there were
  places, and whoever has one keeps it until he chooses a place.

*The clock of the computer is not written for a change.* With a place the system
remembers what that clock is ahead of universal time (`system/clock/ahead`) and
reckons with it, so a computer that was off in that night is right, and one that is
switched off in the middle does not do it twice. **Windows on the same computer**
does change that clock, twice a year, and keeps it on the time of the place; where
*Install DuffOS* finds one, it notes that down (`system/clock/hardware = local`),
and DuffOS takes the clock as it is. One case is left open: a virtual machine that
sets its clock at each start to the time of the computer around it is an hour off
after a change, if a place is chosen and there is no network. *Automatic* is right
for it.

**Where the network shows:**

* the log, at the start, at the shutdown and whenever something changes:
  the cable, the address, the lease, the name, the time;
* the Command Prompt: `ipconfig`, `ping`, `nslookup`, `arp`, `netstat`
  and `curl` (see **Command Prompt** above, and `/docs/network.txt` on
  the volume);
* the taskbar: the sign beside the clock;
* Settings: the page *Network*;
* the Task Manager: the box at the top, and the task `network` in the
  list.

![The Command Prompt after nslookup, arp, netstat and four fetches with curl](docs/network-commands.png)

![The page "Network" of Settings on a machine that has its address from a DHCP server](docs/network-settings.png)

![The Task Manager after a file of 2.4 MB was fetched: the fourth box counts what was sent and received](docs/network-task-manager.png)

The three pictures were taken in QEMU, on the network the scenarios
use: its one other machine is 10.77.0.1 and knows the names that end in
`.lab` (see TESTING.md).

**The settings** are these keys of the registry. Settings writes them;
`reg set` does as well.

| Key | What it holds | When nothing is set |
|-----|---------------|---------------------|
| `system/network/address` | `automatic`, or the address of the computer | `automatic` |
| `system/network/mask` | the mask of an address set by hand | `255.255.255.0` |
| `system/network/gateway` | the gateway of an address set by hand, or `none` | `none` |
| `system/network/dns` | the name server of an address set by hand, or `none` | `none` |
| `system/network/computer name` | the name the DHCP server is told: letters, digits and `-`, 63 at most | `duffos` |
| `system/network/ipv6` | `yes` or `no`: whether the computer has addresses of [IPv6](#ipv6) too | `yes` |
| `system/network/time from the network` | `yes` or `no` | `yes` |
| `system/network/time server` | the name or the address of a time server, or `automatic` | `automatic` |
| `system/network/time zone` | `automatic`; or a place, such as `Rome`, with its summer time (other places of the same line do as well, `Berlin` for example); or what the clock is ahead of UTC all year, as `+01:00` | `automatic` |

**For programs**, the SDK has the module `duffos_sdk::net`: how the
network stands, the addresses of a name, an echo request, and sockets
for TCP (connect, or listen for one connection at a time) and for UDP.
Every call that waits takes the longest it may wait. A program has eight
sockets at most, and all programs together twenty-four. What a program
has open is closed when it ends, however it ends; the other side is
told, and the log has a line if the system had to do the closing. The
sample `/samples/knock.app` uses all of it:
`/samples/knock.app tcp <machine> <port> <words>`.

Random numbers are in the module `duffos_sdk::random`, and `time::utc` says
what time it is in universal time, as far as the computer knows (from the
time server, or from the clock of the computer and the zone). `knock.app
random` and `knock.app time` show both.

Fetching a file is in the module `duffos_sdk::web`, which a program has with
the feature `web`: one call for what an `http://` or `https://` address
names, into memory or into a file. It goes along when the server names
another address, goes on with a file that was cut off, gives up a server that
falls silent, and takes no more than the program has allowed. `knock.app page
<address>` shows it, and the command `curl` is made of it.

**HTTPS** is spoken with TLS 1.3 and 1.2. A server has to show by a certificate
that it is the one that was asked for, and there is no way around that: no
option, and no question that can be answered with *go on*. What is wrong is
said in words: that nobody who is known has signed the certificate, that it is
for another name, that it has run out. Trusted is whom the browser Firefox
trusts, about 120 in all, from a list that is part of the system; and whoever
has a certificate in `/System/Certificates`, one in each file with the ending
`.der`, for the server of a company or of one's own (`readme.txt` there says
how). Only the user and the programs of the system can put one there. Such a
certificate counts only between the two days that stand in it. The clock
of the computer has to be right to the day.

What to know before relying on it:

* The protocol is the work of the project rustls, and the cryptography that of
  the project RustCrypto. It is right in its tests and in those of DuffOS, but
  **most of it was never audited**: the two ciphers were, in 2020, and what is
  under the curve X25519, each in an older version; what checks RSA was, and
  has changed a lot since; the curves P-256 and P-384 never were, and neither
  was the piece of DuffOS that joins the two projects. The library that rustls
  usually works with is C and assembly and cannot be built for DuffOS.
* A certificate that was taken back before its time is not noticed.
* The list of those who are trusted is as old as the system. Nothing brings a
  newer one but a newer version of it.
* What encrypts is one file for all programs, the library
  `/System/Libraries/tls.dlib`. If it is missing, or older than a program
  needs, addresses without encryption work as before, and the others are
  refused with a sentence that says so.
* The command `curl` is the program `curl.app` and nothing else: where that file
  cannot be read, the Command Prompt fetches nothing and says so.

**What the network of this version does not do:** Wi-Fi; any other adapter
(those of other makers, virtio, USB adapters, VMware's own);
a proxy on the way;
shared folders in the File Explorer; a browser. The computer
answers echo requests at home (it can be pinged there), and nobody at all in a public network; what
else gets in and out is the matter of the [firewall](#firewall). Programs from the network are there as far as
[Programs and Updates](#programs-and-updates) says, once there is an address.

### IPv6

The addresses that the network has had so far, four numbers with points, have run out. IPv6 has more of them, and most
providers give both. DuffOS takes one by itself where the router offers it, beside the other one. There is nothing to
set.

* `ipconfig` shows it, if there is one, and `ipconfig /all` says also for how long it is good. Settings shows it on the
  page *Network*. **Programs use it by themselves**: where a server has an address of each kind, the new one is tried
  first, and the old one after two seconds if nobody answers. You need not know which one it is; `netstat` shows it.
* You can type such an address yourself. In front of a port, and in a web address, it stands in square
  brackets: `curl http://[2001:db8::7]/`. `ping`, `nslookup` and `arp` know both kinds. If `ping` says "this network has no way
  to an address of that kind", the router offers none; by its name the machine is reached with the address that works.
* **The firewall makes no difference.** You are asked about the name of a server once, and your answer holds for all of
  its addresses. If you block an address of four numbers, the two public ways to it through IPv6 (`64:ff9b::/96` and `2002::/16`) are blocked too.
  What you open to devices at home is open to those in your own network, and to nobody on the Internet.
* A program that was made for an older DuffOS goes on with the old addresses, and nobody gets to it over IPv6.
  A connection over IPv6 goes on when the other address changes, and the other way round.
* **Nobody on the Internet gets to the computer by it.** Such an address can be spoken to from everywhere, and the
  [firewall](#firewall) answers nobody who does, not even that a port is closed. At home, others on the same router can ping
  it, unless that is switched off; in a public network nobody can.
* **It does not say who you are.** The number of the network adapter is not in it. In your network it stays the same, and in every
  other one it is another one.
* `reg set system/network/ipv6 = no` switches it off, at once.
* A router that gives out such addresses only by a server of its own (DHCPv6) is named in the log, and the old
  addresses are used. There are no addresses that change by themselves every day.

DuffOS has never been in a real network with IPv6: it was tried with the router that the build tool plays.

### Firewall

**No program goes on the network behind your back.** The first time a program that you have brought to
the computer wants to reach a server, it waits, and DuffOS asks you: "Chat wants to connect to
`api.chat.com`, port 443 (web, encrypted)". It asks before any name server hears of it, because a name alone
can carry something out.

| Answer | What it allows |
|---|---|
| *Only this server* | this one, at this port. About the next one you are asked |
| *All of the Internet* | every server there is, but not the devices at home |
| *No*, which is what Enter and Escape do | nothing. After three times *No* the program is not asked about any more until you start it again |

With *Only until it ends* ticked, the answer is forgotten with the program; otherwise it is remembered.

* **The devices in your own network are not part of the Internet.** The router, a printer or another computer is
  asked about by itself. So it is when a name on the Internet leads to one of them, which is how a web address
  can try to get at a router, and the question says so.
* **If a program has another one do it**, both have to be allowed: `curl`, started by Chat, reaches what Chat may.
* **What belongs to DuffOS and its samples** is not asked about, but stands in the lists like any other
  program and can be blocked. The address of the computer, names and the time are the system's own.
* A program can say which servers it uses. The Installer and *Programs and Updates* show them, and you allow them
  with the program. About any other server you are asked.
* A program that was allowed the network by an earlier version of DuffOS is asked about its servers like any other.

**Nobody gets in before you say so.** When a program wants others to connect to it, a game with somebody in the
same house for example, DuffOS asks: *Only from my home network*, *From anywhere*, or *No*. After a *No* the
program goes on, and nobody can reach it. The home network is the one the computer is in, and the private ones behind the
same router; other customers of your provider are not in it.

**At home or in public.** The first time it matters, that is when a program waits for others, DuffOS asks whether the
network you are in is at home. In a public one, as in a hotel, nobody can connect to the computer, whatever
you have allowed at home, and it answers nobody who looks for it: no ping, and not even that a port is closed.
A network that nobody has said anything about counts as public. DuffOS knows a network by its router. On a computer with
several users an administrator says what it is.

**Settings, page *Firewall*,** has three lists. *Programs*: who uses the network, how much each has sent and received
since the start, and its rules, each with a switch; a server can be typed in as well (`api.example.com`, or
`*.example.com` for all that belongs to it). *Connections*: who is connected with whom at this moment; *End* cuts one
off. *Kept out*: what the firewall did not let through lately; *Allow* lets it through from then on. What is changed there
holds at once, for a program that runs too, and what it has open and may not have any more ends.

![The page "Firewall" of Settings: where a program may go, each server with a switch](docs/firewall-rules.png)

![What the firewall has kept out, with a button that allows it](docs/firewall-kept-out.png)

(The programs in the first picture are made up for the scenarios.)

**Three modes**, above the lists. *You are asked about new servers* is the usual one. *Only what was allowed gets out*
asks nothing and refuses the rest. *Nothing gets out or in* is as if the cable were pulled out; the sign
in the taskbar shows it, and a click on it leads back here.

On a computer with [users](#users) everybody has rules of his own. An administrator can write some for everybody, and
what is blocked there nobody can open for himself. The mode, too, takes an administrator.

At the prompt `firewall` shows the same lists; `firewall mode ask`, `allowed` or `blocked` changes the mode, and
`firewall network home` or `public` says what the network is.

**The rules** lie in the registry beside the permissions of a program, in the value `reaches`, one text for each. Where
two of them do not agree the more precise one counts, and between equally precise ones the one that blocks.

| Rule | What it says |
|---|---|
| `allow api.chat.com:443` | this server, at this port |
| `allow *.chat.com:web` | all below `chat.com`, at the ports 80 and 443 |
| `block tracker.example` | not this one, at no port, wherever its name leads |
| `allow internet`, `allow local` | everything on the Internet; all devices at home |
| `allow printer.example:631 local` | this name although it leads to a device at home |
| `allow in 5000 from local` | others at home may connect at this port |
| `allow in 5000-5010/udp from anywhere` | anybody may send datagrams to these ports |

What to know before relying on it:

* **It sees where a program goes, and not what it says there.** Whoever is allowed a server can send it everything that
  the program may read.
* A program that finds its servers in a way of its own shows a number in place of a name. Several names can lie on one
  address; if one of them is blocked, the address is.
* "Web, encrypted" is what a port is commonly for. Nothing keeps a program to it.
* Whoever imitates the hardware address of the router at home passes for the network at home.
* A program with the permission `usb` could drive an adapter by itself, past all of this.
* The log says that a program was refused or allowed something, and never which server that was about, because every
  program can read the log. The rules, the networks and the lists are for programs of the system alone.

### Sound

What programs play is heard on a computer with Intel HD Audio. In spite of its
name that is what makes the sound in nearly every PC since 2004, whoever has
made it: a controller in the chipset, and behind it one or more codecs, the
chips that the loudspeakers and the sockets hang on. DuffOS finds out from each
codec which way leads to what, so there is one driver for all of them. **No
real one was ever met.** Sound was heard in QEMU, whose codecs are the simplest
there can be; how a way is found through others was tried with some that were
made up for the tests.

**Headsets, headphones and loudspeakers on a USB cable** play as well, if they
speak USB audio 1.0 or 2.0, as nearly all do. One is used from the moment it is
plugged in, also while something plays, and when it is pulled out the sound
goes on where it was before; about 40 ms are lost each time. Of these, too,
**no real one was ever heard**: they were QEMU's loudspeaker and a headset that
the build tool plays.

* Several programs are heard at once, each as loud as it wants to be, below the
  volume for everything.
* **The volume** is a number from 0 to 100, 60 if nobody has said anything, and
  headphones have one of their own. It is changed at the loudspeaker in the
  taskbar, with the keys for it on a keyboard, and on the page *Sound* of
  Settings (see **How loud it is** in [Using DuffOS](#using-duffos)); the
  registry has it in `system/sound/`, so `reg set system/sound/volume = 35`
  counts at once as well. What was changed is on the disk half a second after
  the last change.
* **What is plugged in is what is heard**, what was plugged in last on a USB
  cable first, then headphones; then what is built in. When something is
  plugged in or pulled out the sound moves in the middle of a tone. Another
  output can be chosen, in the panel of the taskbar or in Settings, and is used
  from then on whenever something can be heard on it.
* **Without such a device** nothing is heard, and everything else goes on: a
  program that plays takes as long as it would otherwise, and can ask whether
  anybody hears it. The log says which it is, `Started sound (...)` or `No sound
  device found`.
* A program that is late with its sound falls silent for a moment instead of
  crackling. One that crashes or is ended in the middle of it fades out; what
  one has finished writing before it ends is played to its end.

**What there is to play with** is Player, for music in files (see [Using
DuffOS](#using-duffos)), the test on the page *Sound* of Settings, and a sample
program. Clock rings with it; the notifications are silent still.

```
/> /samples/beep.app 440 1000
Playing 440 Hz
Played 1000 ms.
/> /samples/beep.app list
Plays: Line output of Intel HD Audio (in use)
```

After its name come how high the tone is, in hertz, how long it is, in
milliseconds, and how loud, from 0 to 100. `beep.app long 440` plays until
Ctrl+C. Where nobody can hear it, it says that.

**For programs**, the SDK has the module `duffos_sdk::sound`: a program opens
an output for as many numbers a second as its sound has, writes, and waits
while there is a third of a second still to be heard. It can stop, go on, throw
away what waits, and ask how far it is. It has eight outputs at most, and all
programs together thirty-two. The keys for music (play and pause, next,
previous, stop) come to the window of the program that has opened a sound, or
gone on with one, last.

**What the sound of this version does not do:** record, so the microphone of a
headset is there and not used; more than two channels; sound over a cable to a
screen (HDMI, DisplayPort) or by a digital output; a volume for each program in
the panel of the taskbar; the second pair of loudspeakers that some laptops
have, for the low tones; a codec that stays silent until it is told something
only its maker knows; on USB, devices that want the computer to find out how
fast they are from what they record (they play, and click now and then), and
MIDI.

### Camera

*Camera*, in the Menu, shows what a camera on the USB sees, and takes pictures. The
camera is on as long as the window is there, and closing the window switches it off.

**Which cameras.** Those that follow the rules for video on the USB ("UVC", versions
1.0 to 1.5), as nearly all do that need no program from their maker, those in most
notebooks among them. DuffOS reads the pictures of three kinds that such cameras
send: YUY2, NV12 and MJPEG. One that sends nothing but H.264 or H.265 it cannot
read, and says so. **It was only ever tried with a camera that the build tool
plays**: no picture of a real one has been seen yet (see [Real
hardware](#real-hardware)).

| Key | What it does |
|-----|--------------|
| Space, Enter | takes a picture |
| M | shows it like in a mirror, or not |
| +, - | a larger picture, a smaller one, among the sizes that the camera has |
| C | the next camera, if there are several |
| F10, or the right mouse button | the menu, with the cameras, the sizes and the mirror |

A picture is a PNG file in the folder Pictures, with the date and the time in its
name (`Camera 2026-12-22 14.03.11.png`). The window shows everything like in a
mirror, because that is how most people know themselves; the file never is like
that, so a sheet of paper that is held up can be read in it. Below the picture are
the name of the camera, the size, and how many pictures it sends in a second. When
there is no picture the window says why: none is connected, it was pulled out,
another program has it, what it sends arrives damaged, it sends nothing.

**Who sees the user.** As long as any program has a camera there is **a red sign in
the taskbar**, left of all the others, and the pointer resting on it or a click says
which program that is. The system puts it there and asks no program about it. No
window lies over the taskbar, menus open above it while the sign is there, and where
one reaches it all the same the sign is painted once more on top. A program goes on
while the screen is locked: then the sign and the names are at the upper right, and so they are where a
window of the system has the whole screen, which only Pictures does so far. The
log has a line whenever a program opens a camera and when it lets go of it, and
nothing about the pictures. A camera is switched off when its program ends, however
that happens.

**Which program may have one.** Camera is one of the system and is held to cameras
and the folder Pictures. Any other program has to name the word `camera` in its
file, and the system asks the user before it gets one (see [Permissions of
programs](#permissions-of-programs)). What was allowed can be taken back in
Settings, and the program gets no picture from then on; its camera is switched off
as soon as it asks for the next one.

What it does not do: film, record what is said, change how bright or how sharp the
picture is (the camera decides that by itself), or share one camera between two
programs. In [safe mode](#safe-mode) there is none.

### Bluetooth

Keyboards and mice without a cable work on a computer that has an adapter for
Bluetooth, inside it or as a stick. The page *Bluetooth* of Settings has a switch and
one list: the devices that are paired, and behind them those that are near. It looks
for a minute after it was opened, and again with **Look again**. A device that is new
has to be told to show itself; most have a button for that, which is held down until a
light blinks.

**No real adapter, no real keyboard and no real mouse was ever connected to this.** It
was written down and compared with the published specifications, and runs with an
adapter and devices that the build tool plays (see [Real hardware](#real-hardware)).

| To | Do this |
|---|---|
| pair a keyboard | **Pair**: the page shows six digits, which are typed on the keyboard itself, and then Enter. One with a display shows a number too, and the page asks whether it is the same |
| pair a mouse | **Pair**. Nothing is asked |
| use a device again | press a key or move it: it comes back by itself. **Connect** calls it, **Disconnect** ends that |
| forget one | **Remove**: the computer does not know it any more, and the key is gone from the disk |
| switch all of it off | the switch at the top. If something is connected it asks first, for that may be all there is to type and point with |

* **Which adapters.** Those that say on the USB that they are one, by their class
  (E0, 01, 01), and need nothing from their maker. **Many need a file of their maker,
  those inside most notebooks among them, and DuffOS has none**: the page and the log
  say so, with the name of the maker where it is known. One that only knows Bluetooth
  Low Energy is refused as well. Of several, the first that works is used.
* **Which devices.** Keyboards, mice and what is both, of the classic kind of
  Bluetooth. Whatever only speaks Low Energy, as many small mice of today do, is in the
  list with these words and cannot be paired. Headphones, telephones, files and all
  the rest cannot be used.
* **A device is paired with the computer, not with a user.** A keyboard has to work for
  the name and the password, so it does on the panel for signing in and on the lock.
  Where there are [users](#users), an administrator is asked before a device is paired
  or removed and before Bluetooth is switched on or off. It is also paired with *this*
  adapter: with another one it has to be paired again.
* **Where it does not work**: before DuffOS runs, so not in the setup of the computer
  and not in the list that F8 brings; and in [safe mode](#safe-mode). **Keep a keyboard
  with a cable for that.**
* **No program gets at it.** What a program sees is a key and a pointer, as from any
  other keyboard. Only the programs of the system may ask which devices are near, and
  of those Settings does: that says something about who is, and many names have the name
  of their owner in them.

**Who can listen, and who can type.** All that is typed goes through the air, so this
is what the system insists on: a device gets in only if it was paired, if it has shown
on this very connection that it has the key, if the connection is encrypted, and if
the key has at least 7 bytes that nobody can guess. Until then nothing of it is read.
Something that calls itself like a paired device and has not its key is turned away,
with a warning in the log, and is never paired anew by itself. If the encryption ends
in the middle, what is typed from then on goes nowhere, and after ten seconds the
connection ends.

* **A keyboard that can neither show a number nor take one** proves nothing: nobody
  can tell whether it is yours or that of somebody nearby who pretends to be it, and who
  could then type on this computer. Settings asks whether you want it all the same, and
  Enter alone says no. What counts there is what a device can do, not what it calls
  itself. A mouse is paired without a question, and only what a mouse can do is read
  of it.
* **Keyboards from before 2007** (before Bluetooth 2.1) hang on six digits: whoever
  listens while such a one is paired can work its key out afterwards.
* Whoever stands nearby can disturb a pairing as often as he likes, and can pretend to
  be the computer to a keyboard that takes any. A keyboard that shows that it waits for
  a number is the better one.
* The keys are on the disk of the computer as they are, in a file that no program may
  read (see [The registry](#the-registry)). Whoever has the disk in his hands has them,
  unless it is [encrypted](#an-encrypted-disk).

The log names each device that was paired, connected, turned away or removed, and has
no key and nothing of what was typed. What does not work yet: the battery of a device
is not shown, a touchpad by Bluetooth is a mouse, and a device with a fixed code other
than `0000` cannot be paired.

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

Every line goes to four places:

1. a ring buffer of 128 KiB in the kernel, which `dmesg` prints;
2. the serial port COM1 (115200 baud, 8N1), where QEMU and VMware write it
   to a file;
3. the screen, as long as the text console owns it (during boot and again
   during shutdown);
4. the file `/System/Logs/log.txt`, on a system that runs from a disk. On a
   stick that lies on a volume with DuffFS, which other systems cannot read:
   `cargo xtask volume read <the stick> /System/Logs/log.txt` can, on Linux, and in
   DuffOS it can be copied to a second stick with FAT32. If the volume is encrypted,
   the command takes `--password <password>`.

A line is in the log once it is in the ring, and whoever wrote it goes on.
The serial port and the screen are slow, and one task at a time shows there
what has not been shown yet, in the order of the ring. The interrupts stay
on meanwhile, unless the line comes from somebody who has them off anyway (a
handler of an interrupt that has something to report). Whoever writes a line
now and then does not wait; a task that writes more than can be shown does.

**The file on the disk** is there so that somebody whose computer has no
serial port, which is nearly everybody, can say later what happened. It is
written when the volume is mounted, when the desktop shows, half a second
after a warning or an error (not more often than every 30 seconds), every
five minutes if there is something new, and at the shutdown. The next start
makes it `log-1.txt` and the one before that `log-2.txt`. It holds 256 KiB
at most; what comes after that is not in it, and its last line says so. It
is written beside everything else and nobody waits for it; a disk that has
just failed is left alone for a minute, one that refuses the log is not
asked again, and with less than 1 MiB free nothing is written. What the last
file cannot have: what comes after the volume is unmounted, and an error that
stops the kernel, which has a file of its own (see below).

A shutdown is logged the same way, in the opposite order, down to the line
that announces the power-off or the restart. This is the screen at the end
of a shutdown; its upper half is the end of the boot log:

![The end of a boot log followed by a complete shutdown log](docs/shutdown-log.png)

A fatal error (a Rust panic or a CPU exception in the kernel) stops the
machine, with all its processors, and shows a full-screen report: the
reason, the source location or the faulting address, the processor and the
task that was running, all registers and the return addresses found on the
stack. The same text goes to the serial port, after the lines of the log
that had not been shown yet. `build/duffos-kernel.map` translates the
"kernel image + offset" addresses of the report into function names; for the
kernels of the scenarios it is `build/kernels/<features>.map`.

**The report is kept** on a SATA or an NVMe disk: at the next start it is in
`/System/Logs/failure.txt`, the one before it in `failure-1.txt`, and a
notification says so. For that DuffOS keeps 64 KiB of the disk free
(`/System/Logs/failure.raw`), and a kernel that has failed writes to those
sectors and to no others, past the file system: it reads all of them first,
and writes nothing if one of them does not say that it belongs to that file.
A system that runs from a USB disk or from memory cannot do that. It says so
at the start and once more on the screen of the report, which is then the
only place besides the serial port.

![The panic screen](docs/panic.png)

The pictures were taken in QEMU. The panic was caused on purpose, with the
`crash` command that only test builds have. (Its picture is older than the
report on the disk: today the last lines say whether the report was saved.)

## Architecture

### Workspace

```
kernel/              the kernel: the UEFI application that is the system without its programs
  src/boot/            firmware handoff (GOP, memory map, ACPI pointer, ExitBootServices);
                       what the firmware started the kernel from, the options it was
                       started with, whether Secure Boot is on (origin.rs); the choices of
                       a start, if somebody asks for them (choices.rs)
  src/arch/            x86_64: GDT (with the segments of ring 3), IDT and interrupt stubs
                       (with the gate of the system calls), another way into the kernel for
                       processors that guess too much (gate.rs), APIC, I/O APIC, PIC, PIT, ports,
                       CPUID, what each processor has of its own, starting and halting the
                       further processors (smp/, and the page they begin in: trampoline.rs),
                       the registers for floating-point numbers and vectors, the guards
                       against processors that guess (speculation.rs), the processor's own
                       generator of random numbers
  src/irq/             interrupts of devices: who has which vector, by message or by a line
  src/mm/              physical frames, page tables, heap, task stacks, MMIO and DMA
                       memory, the address spaces of the programs, how every processor is
                       made to forget a page that was taken away; the second table of a
                       program, without the kernel, for processors that need that
                       (split.rs); the page tables that the services of the firmware run
                       with (firmware.rs); large pieces of the kernel's memory, which have
                       pages of their own (large.rs), the cushion for when there is no
                       memory left (cushion.rs), the memory that a password is worked
                       through in (workspace.rs), and the task that makes room then
                       (keeper.rs); the partition for swap and the task that moves pages
                       there before anybody has to wait for it (swap.rs), and what
                       happens in the tables of a program on the way (user/moving.rs);
                       requests that are refused on purpose, in test builds (refusals.rs)
  src/acpi/            finding and reading the ACPI tables and registers; the programs in
                       them: what they get at in this computer (host.rs), who asks them
                       for something (interpreter.rs), and what drivers want to know
                       (firmware.rs); the events of the firmware (events.rs) and the task
                       that does something about them, the power button and the lid among
                       them (task.rs); the embedded controller of a laptop (ec.rs); the
                       batteries and the plug, the temperatures and the fans, the brightness
                       of the screen (devices/)
  src/drivers/         serial, framebuffer, PCI, AHCI, NVMe, how the two wait for their
                       controllers (waiting.rs), the RAM disk of a live system, PS/2,
                       real-time clock, the list of disks, the network adapters: Intel in
                       two families (e1000, igb) and Realtek; sound: Intel HD Audio (hda/)
  src/audio/           sound: what the programs have open (stream.rs), the task that mixes
                       it (engine.rs), and what that needs of a device (output.rs)
  src/drivers/usb/     the xHCI controller, with its long transfers, its streams, and
                       transfers that end when their time is over (xhci/), what is
                       connected where (topology.rs), the list of the drivers for devices
                       (class.rs), hubs, everything one types or points with (hid.rs), and
                       the same for what hangs on an I2C bus or comes by Bluetooth
                       (hid/elsewhere.rs, hid/paired.rs), adapters for Bluetooth
                       (bluetooth.rs), disks, also those that come and go while the
                       system runs (storage.rs), headsets and loudspeakers (audio.rs); the devices
                       nobody has a driver for, which program has which part of them, what
                       such a device sends at a steady pace, and which programs have a
                       camera (programs.rs); the trial of the streams, which only test
                       builds have (stream_test.rs)
  src/drivers/i2c/     touchpads, and keyboards and screens of tablets, on the I2C bus of a
                       laptop: the tables of the firmware know them (hid.rs), and the
                       controllers they hang on (bus.rs); one that is played, for test
                       builds (played.rs)
  src/bluetooth.rs     Bluetooth: the task that gives `crates/bluetooth` an adapter and a
                       clock, keeps the keys of the paired devices, and has ready what
                       Settings asks for
  src/touchpad.rs      a touchpad, whatever bus it hangs on: from what the fingers do to the
                       queue of the input, as the user has chosen it
  src/gui/             boot console, which remembers its letters; windows, with what is
                       new in the picture that a program hands over, and the small pictures
                       the taskbar shows of them, what the mouse carries from one window to
                       another, the font files of the volume; how much is painted and how
                       long that and the way to the user takes, for test builds (timing.rs)
  src/gui/desktop/     the desktop, a file for each part: where things lie, the windows,
                       the places they take at the edges of the screen, the keys, the
                       mouse, the menus, the notifications and the list of them, the signs
                       of the taskbar, that of the camera among them, and the panel of the
                       volume (tray.rs, sound.rs), the list of the layers that a picture is
                       painted from (paint.rs, with the background the program Desktop
                       draws its icons into) and, in test builds, a look at whether it is
                       right (paint/check.rs), the panel in which the system asks for
                       passwords (guard.rs, guard/)
  src/user/            programs: loading a file into an address space of its own, each
                       time at other addresses, with the code of one that runs already
                       (shared.rs) and the libraries it asks for (library.rs), running it
                       in ring 3, ending it, also to
                       get its memory back when there is none (shortage.rs); which of its
                       pages go to swap (swapping.rs); having the user choose a file for
                       it (picking.rs); its threads
                       (thread.rs) and how they wait for one another (futex.rs), how
                       urgent each is (level.rs); its windows (windows.rs); the disks as
                       such, and who has claimed which part of them (disks.rs); its sound
                       (sound.rs); the USB devices it drives itself (usb.rs); the test of
                       all that at boot; the kernel's copy of the Command Prompt
  src/user/syscall/    the system calls, a file for each group of sixteen numbers
  src/users.rs         who uses this computer: their list, who is signed in, whose files
                       are `/Home`, and passwords that are looked at; signing in, the lock
                       and signing out (users/session.rs), users who come, change and go
                       (users/change.rs)
  src/rights.rs        which program may do what: every call that reaches a file, a key or
                       something that is everybody's asks here, and an administrator is
                       asked from here; who a program is that runs, what the user has
                       allowed it and who has started it (rights/standing.rs), and the
                       files that he has given it (rights/files.rs)
  src/password.rs      works through a password, in a task of its own
  src/net/             the network: what it needs from an adapter and which one is used,
                       the interrupt of the adapter, the rings the adapters share, the
                       TCP/IP stack (smoltcp) and the task that runs it, the address (from
                       DHCP or set by hand), names, the clock, the change of summer time at
                       its second (zone.rs), the sockets of the programs
  src/task/            tasks: carries out what the scheduler of `crates/kcore` decides; the
                       processor time of every task
  src/time.rs          the clock that counts up (the tick, and the time-stamp counter for
                       ticks that were lost), calibrated delays
  src/sync/            spin lock and mutex, the order they are taken in, the signal an
                       interrupt wakes a task with, and the list of those who wait for the
                       same thing (waitlist.rs)
  src/random.rs        random numbers: what they are made from, and the seed for the
                       next start
  src/room.rs          memory for what somebody else has said the size of, which can be
                       refused
  src/klog.rs          the kernel log
  src/logfile.rs       the log on the disk, and the ones of the two starts before
  src/lang.rs          the language of the desktop: reads its texts from the volume
  src/input.rs         the input queue, which keeps nothing of a key that was taken out
  src/fs.rs            the file system service: finds the volume that a path is on; what
                       the volume of the system has in common with the others once it is
                       open (fs/mounted.rs), and before that (fs/open.rs); the files as
                       somebody may use them, whom their owner lets (fs/files.rs)
  src/volumes.rs       the volumes beside that one, in `/Volumes`: which there are, opening,
                       closing, looking after and checking them, asking for the password of
                       an encrypted one, what happens when their
                       disk comes or goes, or somebody signs out, the end (volumes/)
  src/disklock.rs      encrypted volumes: what lies in front of one, what opens it, and
                       the guesses that were wrong; asking at the start (disklock/at_start.rs),
                       and making and changing what opens the disk of the system
                       (disklock/change.rs)
  src/apps.rs          the program manager: which programs there are (by what their
                       files say and what the registry names), starts them with
                       their windows and cleans up after them
  src/first_start.rs   the guide of a system that was just installed: whether it is due, for
                       whom, and that the icons of the desktop wait for its end
  src/clipboard.rs     the clipboard
  src/firmware.rs      asks the firmware for something while the system runs: its
                       variables, and to turn the computer off when nothing else does
  src/esp.rs           the EFI partition that the system was started from, mounted for a
                       moment when something is to be done there
  src/bootfile.rs      the settings that the start needs, held against the registry and
                       written to that partition
  src/next_start.rs    what the next start is to do, for once: written down where the boot
                       manager, the next kernel or the firmware finds it
  src/proof.rs         whether this start is a good one, on a disk with the boot manager
  src/versions.rs      puts the programs of the version that runs into their place, and
                       tidies up after a new one has proved itself
  src/registry.rs      the registry service: keeps the values, reads and writes their files
  src/settings.rs      the kernel's view of the settings it acts on itself
  src/installer.rs     undoes, at boot, an installation that was cut off
  src/display.rs       what is known about the screen: its size, the sizes on offer
  src/power.rs         shutdown, power-off, restart
  src/panic.rs         the panic screen
  src/crash.rs         the report of a panic on the disk, and what the next start makes of it
  src/main.rs          the boot sequence as a list of its phases
  src/start/           what each phase does: the firmware, the processor, the memory,
                       user space, the tables of the firmware, storage, the volume of the
                       system, what is wrong with it, and the check that somebody has asked
                       for (root.rs), which partition is used for swap (swap.rs), the
                       desktop
bootmgr/             what the firmware starts on a computer DuffOS is installed on: a UEFI
                     application of 150 KiB that chooses the version, and goes back to the
                     one before if a new one fails
sdk/                 what a program is built against: the place it starts at, its memory,
                     the system calls as Rust functions, threads and what they get along
                     with (locks, channels), its windows, questions, the panels for
                     choosing a file or a program, and that of the system for a program
                     that is not of it (pick.rs), printing with its panel, on a printer
                     or into a file, notifications, sound, the language, fetching from the
                     web, encrypted or not, for the programs that want it, and
                     floating-point functions for those that want the registers for them;
                     how the battery, the plug and the brightness stand, and how the
                     memory of the computer is used; the volumes, what can be done with
                     them and what a window shows of them, asked by a thread so that no
                     window waits for a slow disk (volumes.rs); USB devices that nobody has
                     a driver for (usb.rs); for the programs of the
                     system the disks as such, with the volumes that are in the way closed
                     and opened again (disk.rs), the users, asking for an
                     administrator (rights.rs), what programs were allowed
                     (permissions.rs), who has signed a package and whom the
                     user trusts (packages.rs), the devices by Bluetooth
                     (bluetooth.rs), how the system was started and what its
                     next start does (boot.rs), what there is for DuffOS on the network
                     (catalogue.rs), and the change to another version of it,
                     from the file it comes in to the next start (update.rs, update/)
crates/abi/          the contract between the kernel and the programs: the numbers of
                     the system calls, the error codes, the structures that cross, and
                     since which version of the contract each of them holds; and the
                     tables of the libraries (libraries.rs)
crates/boot/         how the system starts, as far as that needs no hardware: which disk a
                     start came from and which volume is the root, the options, the state
                     of Secure Boot; the list of systems of the firmware, which of its
                     variables a program may use, and what of its memory is code and what
                     is data; the record of how the last starts went, when a start counts
                     as good, and everything the boot manager decides (manager.rs); how a new
                     version is entered for the next start, and what is tidied up when it was
                     a good one (update.rs); the settings a start needs, as a file of one
                     sector (settings.rs, sector.rs); what a system can ask of its next
                     start, and who does it (next.rs); who has signed a program for the
                     firmware, and whose program it is (signature.rs), and whether Secure
                     Boot may refuse a new version (doubt.rs)
crates/bootui/       what is shown before there is a desktop, on the text console of the
                     firmware: the list with the choices of a start, whether F8 is held
                     down, and the words of it in each language; reading and overwriting
                     a file through the firmware; for the kernel and the boot manager
crates/exe/          the executable format: reading and checking an ELF file, the note in it
                     that makes it a DuffOS program, where in its address space it goes,
                     and putting the addresses in its data right for that; what of it is
                     the same in every run (shared.rs), and what makes a file a library
crates/gfx/          drawing, for the kernel and the programs alike: canvas, font,
                     painter, the look (what each colour is for, the light and the dark
                     palette, measures), icons, the parts windows are built from
                     (buttons, switches, sliders, scroll bars, text fields); a picture made larger
                     and smaller (resize.rs), and how it lies in a part of a window
                     (view.rs); what a window and its program tell each other, and what of
                     it waits (inbox.rs); a picture made of layers, of which nothing is
                     painted that another one covers (scene.rs), what of it has changed
                     (damage.rs), the pointer on it (pointer.rs), the frame of a window
                     (frame.rs), letters that are kept once they were drawn (glyphs.rs),
                     the memory of a screen, which is written to and never read
                     (screen.rs), and text that moves up without reading it (scroll.rs)
crates/registry/     the registry: keys, values, the text of a branch, what is each user's
                     own; the programs and the kinds of files the system knows; the
                     settings of the network, the printers, where new versions come from
                     (updates.rs), what is known of the clock (clock.rs), what the first
                     start has still to ask (first_start.rs); what stays when the settings
                     are put back (reset.rs)
crates/pack/         packages: the format, its reader and its writer, SHA-256,
                     installing, uninstalling, undoing what was cut off, and that one
                     program at a time does it (install/turn.rs); who has signed
                     what (sign.rs, sign/) and which keys count (keys.rs), what a program
                     needs besides (needs.rs); the file a new version of the system comes in,
                     and bringing it to the volume (system.rs); the list of the sums of the
                     boot files; which version of the system its folders belong to, and how
                     they change places (versions.rs)
crates/desk/         the desktop: the text of a shortcut, a shortcut put into a folder
                     and taken out again, the grid of cells the icons stand in, which
                     icon keeps which cell, the icons of a new desktop and which of
                     them are missing; the Recycle Bin: put in, list, bring back,
                     remove, empty, tidy; which notifications are on the screen, for
                     how long, and which are only in the list
crates/kcore/        hardware-independent logic: ACPI and ATA parsers, the keyboard and
                     its seven layouts, mouse packets, heap allocator, frame bitmap, log
                     ring, when the log goes to the disk, the arithmetic of a disk kept in
                     pieces; for USB the requests, the descriptors, hubs and the way to a
                     device behind them, and what is not given to programs (usb/), the
                     registers, structures, transfers and streams of xHCI (xhci/), SCSI
                     commands; the size a screen names in its EDID, the choice among the
                     sizes on offer; the settings text; the rules of a drag from one
                     window to another, the places a window can take; the registers, the
                     descriptors and the models of the network adapters; who gets which
                     interrupt, the capabilities of a PCI device; the scheduler: which
                     task runs next, on which processor, and who has a mutex after whom
                     (sched/); which threads a program has, where their stacks lie, who
                     waits at which address; how the pictures of the windows find room
                     above the taskbar; the order of locks, whose turn it is to show the
                     log; the registers of the real-time clock; how far the counters of
                     two processors are apart, ticks that were lost; what the processor
                     can save of its registers, and what it needs because it guesses;
                     which program goes when memory runs out (memory.rs), which of its
                     pages go to swap before that and how it is written down where they are
                     (swap.rs), and free
                     addresses kept without any memory (ranges.rs); the queues, commands
                     and answers of NVMe; what the programs in the tables of the firmware
                     are kept from (acpi_reach.rs), which events ACPI has and when one
                     comes too often (acpi_events.rs), how one talks to the embedded
                     controller of a laptop (ec.rs), to the I2C controllers of its chipset
                     (designware.rs) and to what hangs behind them (i2c_hid.rs), and the two
                     played for the tests (i2c_played.rs)
crates/net/          the network without an adapter and without a stack: addresses and
                     masks, how the network stands and the words for it, dates and zones,
                     the places a clock can be set to (places.rs), the rules of summer time
                     (summer.rs) and what the clock shows by them (clock.rs), the SNTP
                     packet, taking an address apart, a request of HTTP and its answer
crates/fetch/        fetching over HTTP: going along to another address, going on with a
                     file that came in part, giving up a server that falls silent; a
                     connection that waits for as long as somebody wants (patient.rs); and
                     the command `curl`
crates/tls/          encrypted connections (TLS 1.3 and 1.2) on top of that: who is
                     believed, what is wrong with a certificate in words, and the piece
                     that joins `rustls` with the cryptography of RustCrypto. All of that
                     is the library `tls` (engine.rs, table.rs); a program has the half
                     that calls it (library.rs, session.rs)
crates/fs/           block devices, partition tables (GPT, read, written and repaired from
                     the second one, and the old MBR), the FAT32 driver, on sectors of 512
                     to 4096 bytes, what is put in order from a second copy and what is
                     repaired without one (fat32/survey.rs, repair.rs, report.rs), making a
                     FAT32 file system, which parts of a disk can be a volume (parts.rs), the
                     partition for swap (swap.rs), who may do what with a file by its owner
                     and its rights (access.rs), what is
                     on a volume of another system, when a volume is
                     written out and marked as clean, the file a panic writes to past the
                     file system; DuffFS, a file system of our own with a journal,
                     checksums, a check and a repair (duff/; its format is in
                     `docs/DUFFFS.md`), and among the tests a second reader of it that was
                     made from that document alone (tests/duff_reader/)
crates/random/       random numbers: what is collected, when it is enough, and the
                     cipher that makes the numbers from it (ChaCha20)
crates/lang/         the languages: a text and its translation, how a language writes
                     dates, sizes and numbers, which one is in use; and, for the build
                     tool, the search for texts that have no translation
crates/shell/        the shell: the language (words, tree, variables, patterns, sums),
                     scripts, the commands, a file for each; line editor, scroll-back and
                     selection
crates/explorer/     the file explorer: what it shows of a folder, sorting and searching,
                     sizes and dates in words, copying, moving and removing whole folders,
                     also from disk to disk, what letting go of something does (drop.rs),
                     the rights of files and folders (rights.rs),
                     where the cards of the disks stand (cards.rs), which files are
                     archives, the next file of a kind in a folder
crates/archive/      ZIP files, tar and gzip, read and written, with names that cannot
                     lead out of the folder they are unpacked into; what the program
                     Archive does with one that lies on a volume (volume/)
crates/calc/         what a calculator works out: numbers with fifty decimal digits,
                     terms as people type them, whole numbers in four bases; what the keys
                     of the Calculator do to a term (pad.rs); the command `calc`
crates/picture/      pictures in files: PNG, JPEG, BMP, and GIF with those that move; for
                     the program Pictures. It also writes PNG files (write.rs), for Camera
crates/uvc/          cameras on the USB (UVC): what one says about itself (describe.rs), how
                     one agrees with it on a picture (agree.rs), putting the picture together
                     from what arrives and noticing what is missing (assemble.rs), and its
                     colours (draw.rs); for the program Camera
crates/backup/       copies of files as they were at different times: each is complete,
                     and what did not change is stored once; which are kept (keep.rs), what
                     is chosen and when one is due (choice.rs), and the settings that go
                     along (extras.rs); for the program Backup
crates/text/         editing text: the document behind Notepad and every text field
                     (caret, selection, undo and redo, finding)
crates/hid/          what keyboards, mice, tablets, touch screens and touchpads say about
                     their reports (the report descriptor of HID), what the fields of a
                     report make, and what is pressed, moved and touched by a report, the
                     keys for the volume, for music and for the brightness among it
                     (controls.rs); fingers on a touchpad, from the reports of the pad to what
                     they mean, pointer, clicks and wheel (frames.rs, setup.rs, touchpad.rs);
                     whether a device sends what it has described (promise.rs). The same for
                     USB, I2C and Bluetooth
crates/aml/          runs the programs that the firmware brings in its ACPI tables (AML),
                     with limits for every one of them; the kernel asks them which line a
                     device interrupts by, what is to be done before the power goes, what an
                     event means, whether the lid is closed, where a touchpad is and how it
                     gets its power, and all there is to know about
                     batteries, temperatures, fans and the brightness of a screen, with when
                     something has to be said or done about it
crates/power/        what is said about the battery, the plug and the heat: how full, how
                     long it lasts and when nobody can know that yet, in words; the same for
                     the kernel, Settings and the prompt
crates/audio/        sound without the hardware: what is heard when a program is late
                     (stream.rs), mixing what several programs play (mixer.rs), levels, other
                     rates and kinds of numbers, tones; the registers and words of Intel HD
                     Audio, the way of a sound through its codec, how far a device is that
                     goes around in its buffer (lap.rs), and what an output is called and
                     which one is taken (device.rs); what a device for sound on USB says
                     about itself (uac.rs), and how much goes into each of its packets when
                     it has a clock of its own (pace.rs)
crates/media/        sound in files: WAV, FLAC, MP3 and Ogg Vorbis, and what they say
                     about the music
crates/player/       what a player of music does behind its window: reading ahead, jumping,
                     songs without a gap (deck.rs), the list, what comes next
crates/guard/        who may do what: who the users are and their homes, and what follows
                     on the disk when one comes or goes (users.rs, homes.rs, view.rs);
                     what a program may do with which file and which key (rules.rs), what it
                     has without asking and what the user has given it (grants.rs); the
                     panel in which the system asks for passwords and for permissions, which
                     question comes first, and how long one waits after wrong passwords
                     (panel/, waiting.rs, delay.rs). It decides, and does nothing
crates/permits/      what programs ask for (asks.rs), who they are (identity.rs), and what was
                     said to that (records.rs); the rules of the firewall, which of them counts, and the
                     names a program was given addresses for (reach.rs, reach/, firewall.rs): read by
                     the kernel, written by the Installer and by Settings too
crates/print/        pages for paper: a text laid out on them, a page as a picture, as PDF
                     and in the languages printers read; where a printer on the network is
                     (address.rs), how it is spoken to, and how a document gets there
                     (ipp/, send/); a printer on a USB cable (cable.rs)
crates/secrets/      passwords: working through one with Argon2id, and what is kept of it;
                     the file in which whoever signs packages keeps the secret key
                     (signing.rs), for the build tool; the area of an encrypted disk that
                     holds its key, wrapped once for each password and once for the recovery
                     key (keyarea.rs, wrapping.rs), and that key as it is written down
                     (recovery.rs)
crates/crypt/        a disk that lies encrypted on another one (AES-256-XTS): an encrypted
                     volume, and swap
crates/setup/        installing DuffOS onto a disk, beside another system or alone: what
                     is on the disk, what can be done with it (ways.rs), what would be
                     done, in words and as a picture (plan.rs, words.rs, picture.rs),
                     doing exactly that, and repairing; the lock of a volume that is to be
                     encrypted (lock.rs); whose files and settings go along,
                     and what the first start is to ask for that (people.rs); how much room
                     there is for swap (swap.rs); which disks nothing is written to (refused.rs); putting the
                     start of the system that runs in order (mend.rs); for the programs
                     Install DuffOS, Recovery and Disks, and the build tool makes disks for
                     the scenarios with it
crates/disks/        what the program Disks does to a disk: what is on it, what can be done
                     and why not, what is lost by it in words, partitions that come and go,
                     new tables, images; and what the disk is like when it went wrong
crates/catalogue/    the list of the programs and of the newest DuffOS that can be had:
                     reading it, whether it is signed, what is newer than what is there,
                     what a program needs besides; for the SDK, and the build tool makes one
                     with it
crates/bluetooth/    Bluetooth of the classic kind for keyboards and mice, without a radio and
                     without a clock: what an adapter is told and what it says (hci.rs),
                     starting it, looking for devices, pairing, who is let in, and whom to
                     call (host/), the channels of a connection (l2cap.rs, sdp.rs, hidp.rs),
                     what is kept of a paired device (bond.rs), and the reports, which
                     `crates/hid` reads; for the tests and the build tool an adapter with
                     devices around it that is played (played/)
xtask/               build tool: the programs, the kernel, the boot manager, disk image,
                     ISO image, QEMU, VMware files, release files, the font files of the
                     volume, work with a volume in a file (`volume.rs`), the texts that
                     have no translation yet (`cargo xtask words`), the ACPI tables of the
                     tests (`acpi.rs`), keys and what is signed with them (`signing.rs`),
                     signatures for the firmware (`secure_boot.rs`), the file of a new
                     version (`update.rs`), a folder with packages made into a catalogue
                     (`catalogue.rs`), test scenarios (`src/script/`, a file for each
                     area of what they can say), and what the scenarios give a machine: a
                     network (`lab.rs`, with HTTPS in `lab_tls.rs` and printers in
                     `lab_printer.rs`), users (`accounts.rs`) and USB devices that no
                     emulator has (`src/usblab/`); listening to what a machine has played
                     (`sound.rs`)
languages/           the texts of the system in other languages, a folder for each (see its
                     README); Italian so far
rootfs/              the files of the DuffOS volume, but for the programs, the fonts, the
                     kernel with the boot manager, and what a new desktop holds
tests/scenarios/     scripted QEMU sessions
tests/files/         files that scenarios put on the volume, PDF documents and pieces of
                     music among them with the scripts that make them
tests/scripts/       scripts for the Command Prompt that scenarios run on the system
tests/acpi/          ACPI tables, some with batteries, a lid, fans, a screen and an embedded
                     controller and some that reach for what is not theirs, for the machines of the
                     scenarios and for `crates/aml`, and what another interpreter answers
                     about them
tests/certificates/  the certificates of the servers in the tests of HTTPS, good ones and
                     bad ones, and the script that made them
tests/keys/          the key that signs packages and updates in the tests. Everybody has it,
                     so only a test build believes it; and files of keys that are not to be
                     believed (lies/)
tests/secure-boot/   two keys with certificates for the firmware of the scenarios.
                     Everybody has them, so `cargo xtask` signs no image with them
tests/stand-in/      a small UEFI application that stands for another system in the scenarios
                     in which a computer has one: it says that it was started
tests/frozen/        programs as they were released with earlier versions, which go on
                     running (see "The promise" under User space)
scripts/             wrappers around the build tool
packaging/           the texts and scripts that go into the release packages
.github/workflows/   CI and release
docs/                the pictures in this file, the format of DuffFS, and how a computer is
                     set up for Secure Boot with a key of one's own
```

The thirty-eight crates under `crates/` and the SDK contain everything that can
be written without touching hardware. They are `no_std` libraries that also
build for the host, which is where their unit tests run. The kernel supplies
what is left: the hardware, and the glue between it and those crates.
(`crates/bootui` alone asks the firmware for keys and files, in two of its
files.) None of them waits any more: the last one that was written before
anything used it, `crates/bluetooth`, is in the kernel.

### The programs

No program is part of the kernel. Notepad, the File Explorer, the Command
Prompt, the Calculator, Player, Camera, Settings, the Task Manager, the Registry
Editor, Disks, Backup, Install DuffOS, Programs and Updates, Archive, Pictures,
the PDF Viewer, the Installer, the Desktop, Message, Print, Recovery, Welcome and
curl are files in `/System/Apps` on the
volume, and their sources are not in this repository: they are a Cargo
workspace of their own, the repository
[DuffOS-Apps](https://github.com/Retr0dev-jpg/DuffOS-Apps), which is expected
in a folder called `DuffOS Apps` next to the folder of this repository (`--apps
<folder>` or the variable `DUFFOS_APPS` names another place). Its README says
how a program is written, built and packed.

The two repositories belong together commit by commit. A branch of this
one is built with the branch of the same name there, or with `main` where
there is none; a version names the commit of the programs it is made with
in `scripts/apps-commit.txt`. The programs carry no tags of the system.
They have versions of their own, which the README of their repository
lists, and what is released there are single programs, each with its
package: Clock and Peek. The programs of the system come with the system
and have no package.

What both sides share is here: the contract of the system calls (`crates/abi`),
the reader of the executable format (`crates/exe`), the drawing code
(`crates/gfx`), the registry, package, desktop, network and language crates,
and the SDK (`sdk/`), which is the programs' half of every system call and
changes together with the kernel's half. `crates/shell`, `crates/calc`,
`crates/archive`, `crates/picture`, `crates/media`, `crates/player`,
`crates/print`, `crates/fetch`, `crates/tls`, `crates/setup`, `crates/disks`,
`crates/uvc`, `crates/backup` and `crates/catalogue` are used by the
programs and their library alone; the kernel does not depend on them, and
`crates/explorer` and `crates/text` it has only by way of the desktop and
drawing crates. What draws the pages of a PDF document is in the folder of the
programs (`pdf/`).

Every command of the build tool that makes an image builds the programs first,
reads each file with the checks the loader of the kernel makes, and puts it
where the file `programs.txt` of `DuffOS Apps` says: the twenty-three of the
system in `/System/Apps`, seven samples in `/samples` (`hello.app`, `peek.app`,
`faults.app`, `threads.app`, `knock.app`, `beep.app`, `curves.app`), and the
two packages of Clock beside them. The target is `x86_64-unknown-none`, or
`x86_64-unknown-linux-musl` for a program that has the word `float` in that
file (see [Design decisions](#design-decisions)). The build stops if the note
of a program of the system says something else than the list the kernel has of
them (`duffos_registry::programs::SYSTEM`).

A program does not carry the place of the sources on the machine that
built it. The compiler would write the whole path of every file of the
system that a message of a program can name, with the name of the user
and of every folder above; both build tools have it write `duffos` for
the folder of the system instead, and say so if a program names the
folder after all. Without this the size of every program changed with
the length of that path, and scenarios wait for sizes. What is left is a
sum over the place in the names of the functions: the same sources built
in another folder give programs that differ in those names and, now and
then, by a few bytes in size (8 of 72632 in the one case that was
tried).

The kernel carries a copy of one program, the Command Prompt, inside its own
file (some 1.4 MiB, without the names of its functions). It is
started when the file on the volume cannot be read, which is the case on a
machine without a usable disk: there a prompt is all the user has. It is the
same program, loaded by the same loader into ring 3, and the log says which of
the two runs.

### Tasks

The kernel runs in ring 0. It has tasks, each with its own stack; one that
waits for something does not use a processor. A thread of a program is such a
task that spends its time in ring 3, in the address space of the program, and
a program begins with one of them. The other tasks have none and need none:
the kernel's part of memory is the same in every address space, so they run in
whichever they find loaded, and the processor does not have to forget how
memory is mapped at every switch. An address space that ends is left, by every
processor, before its page tables are freed.

All processors of the computer, up to 64, run the tasks. The firmware starts
the kernel on one of them, which goes through the start of the system up to
the point where there are tasks and programs, and then starts the others:
each begins in one page below 1 MiB, in the 16-bit mode of the first PCs,
and is in the kernel a few instructions later. The tasks that can run stand
in one line for all; one that becomes ready goes to a processor with nothing
to do, or to the one whose task is the least urgent. When a page of memory is
taken away, every processor that may remember it is told to forget it, and
the page is not used again until all have. Two things stay with the first
processor: the interrupts of all devices arrive there, and it counts the
time. A processor that does not answer within five seconds, or whose
registers are not those of the first, is left out with a `[ WARN ]` line,
and the system runs without it; so it does if there is no free page below 1
MiB. `system/processors/use` in the registry says how many are used at most
(0, which is what holds when nothing is set, means all).

**Who goes first.** Every task has a level, and whoever is of a higher one
goes before the others, always:

| Level | Who has it |
|-------|------------|
| Urgent | the task that mixes the sound: one that comes too late is heard |
| System | the desktop, the drivers, the network, the memory keeper, swap, and the task that looks after the system |
| Front | the program whose window the user works in; and what looks at a password |
| Normal | every other program, and the task that listens to the firmware: what it reports is never more urgent than what the user does |
| Background | a program that the user has given a low priority in the Task Manager, and what it starts: it has what the others leave |

Within a level the tasks take turns of 10 ms of a processor. One that waits
for something in the middle of its turn, such as a disk, goes on with the
rest of it as soon as that has come, before the others of its level; so a
program that reads a file beside three that compute does not stand in line
with them after every piece. Whoever is woken and goes before the one that
runs has its processor at once, and not at the next tick of the timer. And
nobody waits for ever: a task that has stood in line for half a second has a
turn, whatever its level.

What that is worth was measured in QEMU with one processor and three
programs that compute without a pause: a key was on the screen after 1 ms
where it had taken 33 to 41, a menu after 20 to 29 ms instead of 131 to 197.
All decisions are made in `crates/kcore/src/sched.rs`, which knows no
hardware and is tested on the build machine; `kernel/src/task/` carries them
out.

What several processors use is behind a lock, and the locks have an order:
whoever holds one may only take one that stands behind it (`RULES` in
`kernel/src/sync/mod.rs`). A test build watches that at every lock and stops
at the first one that is taken the wrong way round, whether or not that
would have ended badly this time. A processor that waits for another one, for a
lock or for a page to be forgotten, stops the system with a panic after ten
seconds, because the other one must have died; what a virtual machine was
paused does not count. There are two kinds of locks. Around a few
instructions stands a spin lock, with the interrupts off. Around something
that can take long, such as the volume, stands a mutex: whoever finds it
taken rests until it is told that it is free. While it rests, whoever holds
the mutex has at least its level: otherwise the desktop could wait for a
program in the background, and that one for every program that computes. A
task that has missed a mutex three times has it handed over the next time.

**Threads of a program.** A program can start more threads, up to 32 with the
one it has begun with, and all programs together have 104 at most: there are
128 tasks, and the rest is for the kernel. The threads of a program share its
memory, its files and its windows, and run on several processors at the same
time. Each has a stack of its own (64 KiB if it does not ask for another size,
3 MiB at most), a level of its own, and its own registers. The stacks lie in
63 places of 4 MiB below the stack the program has begun with, each at the top
of its place, so that there is at least a mebibyte of nothing below it: a
thread whose stack is full ends the program with a sentence that names the
thread. The number of a thread is not given to another one as long as somebody
may still ask for what it has ended with.

A thread that has to wait for another one does so at a number in the memory of
the program (a *futex*): the system puts it to sleep if the number still is
what the thread has seen, and whoever changes the number wakes one of them, or
all. The locks, the channels and the rest of `duffos_sdk::sync` are made of
that, and ask the system only if somebody has to wait. The program is over
when its beginning comes back, when one of its threads asks for the end, and
when one of them panics or does what it may not. The others are woken from
whatever they wait for, those that run on another processor are interrupted
there, each goes at its next step over the border of the kernel, and the last
one gives back what the program had.

One kind of thread may panic without the program (`Builder::spawn_alone` of the
SDK): one that works on what comes from strangers with code that asks for
memory as if there were always enough. It gets none any more once so much is
left as the others are to keep, a panic ends it alone, and its last words tell
the others. What it had is lost to the program until that ends. The kernel knows
nothing of this; a thread that does what it may not, or whose stack is full,
still ends the program. The PDF Viewer draws its pages in such a thread, and
prints in another.

The registers for floating-point numbers and vectors (x87, SSE, AVX and
AVX-512, as far as the processor has them) belong to the programs; those
built for them are the ones that have the word `float` in `programs.txt`.
The kernel is built without the instructions that use them, so nothing is
saved on the way into a system call or an interrupt; when the processor goes
on with another task, the scheduler saves them for the thread that leaves
and loads them for the next one that runs in ring 3. A thread begins with
clean registers and never sees what another one has calculated.

| Task | What it does |
|------|--------------|
| kernel | runs the boot sequence, then, on a disk with several versions of the system, tidies up when this start has proved to be a good one; starts the programs that are asked for, reads the programs of the Menu again when the registry changed, frees the address spaces of the programs that ended, ends by force those that were told to end and did not, writes out what was changed on the volume a moment ago and marks the volume as clean when nothing changes any more, reads the font files that something drawn by the kernel needs, signs a user out, waits for a shutdown request and runs the shutdown sequence |
| idle | halts a processor when nothing else is ready; each has one of its own, and the Task Manager shows them as one |
| desktop | takes input events; moves the pointer; moves, resizes and orders the windows; shows the taskbar, the menus and the notifications; composes the screen |
| one for each thread of each program that runs | the program: its code in ring 3, and the system calls it makes, on the task's stack in the kernel |
| usb | on a machine with a USB controller: sets up devices that are plugged in, on the computer or on a hub, takes those that are pulled out of use, sets the lights of USB keyboards. A disk that comes later is asked what it is by a task of its own, `new disk`, because that can take long |
| disks | from the moment another volume than that of the system was opened: writes out what was changed on those volumes and marks them as clean, tells when one was pulled out, and starts programs that lie there, so that nobody else waits for their disks. A check has a task of its own while it lasts |
| network | on a machine with a network adapter DuffOS knows: hands the frames that came in to the TCP/IP stack and sends what the stack has to send; watches the cable; gets, renews and gives up the address; asks for the time; wakes the programs that wait for something of the network |
| sound | on a machine with a device that plays, and elsewhere while a program plays: takes 10 ms at a time from everybody who plays, makes one sound of it and hands that to the device, 30 ms ahead of what is heard; sleeps while nothing plays |
| power | on a machine whose firmware reports events, or that has a battery, a fan or a temperature: does something about the events, the power button and the lid among them; reads the batteries, the plug and the temperatures, and has the computer shut down in time; sets the brightness of the screen, and keeps it for the next start |
| touchpad | on a laptop whose firmware names something to type or point with on an I2C bus: looks for the first of them, gets its controller ready and reads what it sends, by its interrupt or by asking a hundred times a second while a finger is on it and 33 times otherwise (10 on the battery, once nobody has touched it for a minute). Each further one, eight at most, has a task of its own with the same name |
| bluetooth | once an adapter for Bluetooth was found: starts it, looks for devices, pairs them and lets them in again, passes on what they send, keeps their keys in the registry, and does what Settings asks for |
| password | only while the system looks at a password, or makes what is kept of a new one: works through it with 19 MiB of memory (12 on a computer with 128 MiB), which go back afterwards |
| memory | the memory keeper: takes the pages of large pieces of the kernel's memory away that nobody could give back in the place where they were left, fills the cushion for when there is no more memory, and ends a program if the kernel has little left (see [Memory layout](#memory-layout)) |
| swap | on a computer with a partition for it: goes round over the programs when little memory is free, and moves what nobody has used for a while there, up to 64 KiB with one request (see [Swap](#swap)) |

A program is started by a request to the program manager: from the Menu,
from an icon on the desktop, from the File Explorer, or from another
program (the Command Prompt starts what is typed as a path). The loader
reads the file, checks it (see below), builds an address space and the
task. If the note in the file says that the program has a window, the
program manager makes the window before the program has run a single
instruction, so that what is typed at once is kept for it. Two lines go
to the log, one of user space and one of the program manager:

```
[  OK  ] Started Notepad (program 9, /System/Apps/notepad.app, a program of the system; 544 KiB in 4 parts and a stack of 256 KiB)
[  OK  ] Started notepad (window 3, opening /Home/Documents/Welcome.txt)
```

When the program ends, however it ends, the window goes, the kernel's own
task frees the address space with every frame in it, and the two matching
lines say how it ended and how much memory came back. At most twelve
programs with a window are open at once; a thirteenth is refused with a
`[FAILED]` line in the log and a notice above the taskbar that says to close
one first. The windows that programs open besides their first one are counted
apart (see **Windows** under [User space](#user-space)).

At every switch from one task to another the scheduler adds the time the
leaving task has run, by the time-stamp counter, to that task's total.
(Where the counters of two processors do not say the same, the difference is
measured when the processor is started, and taken off.) The Task Manager
reads the totals once a second and shows the difference as a share of all
processors together. Every window notes when its program last took an event
from its queue; a program that has left events waiting for three seconds, and
has not come for those of another of its windows meanwhile, counts as not
responding.

### User space

* **The file.** A program is an ELF executable for `x86_64-unknown-none`, or
  for `x86_64-unknown-linux-musl` if it wants the registers for floating-point
  numbers (nothing of Linux is in it, and the loader sees no difference),
  linked to run at any address. It has up to four parts to load (constants,
  code, tables of addresses that are read-only once loaded, data), a list of
  the addresses in its data, and a note that names the program (`id`, `name`,
  `version`) and says what the system has to know before it starts it: the size
  of its window, its picture, whether there is one window of it at most, the
  endings of the files it opens, and what it asks for (see [Permissions of
  programs](#permissions-of-programs)). `crates/exe` refuses a file whose headers are
  cut short, whose parts overlap or lie outside the memory of a program, that
  asks for memory which is writable and executable at once, that wants an
  address written where it has no data, that wants to be linked with a library
  when it starts, that has no such note, or that was built for a version of the
  system calls this system does not have (see "The promise" below). The kernel
  reads the note of a file without loading it; that is where the Menu, the
  taskbar and the Task Manager have names and pictures from.
* **Its places.** The kernel chooses at each start, at random, where the image
  of a program goes, where the memory begins that it asks for, and where its
  stack ends; the stacks of its further threads hang below that. Who finds a
  mistake in a program does not know where to go with it then. The addresses in
  its data are put right in the bytes of the file before they are mapped, so
  nothing has to be writable for that. A program that is linked to its address,
  as all of them were up to 0.6, goes there and still runs. What this does not
  do: the kernel itself is always where the firmware has put it.
* **Once in memory.** What never changes in a program, its code and its
  constants, is in memory once, however often it runs: a second Notepad takes
  48 KiB for itself where the first took 472. Each still has a place of its own
  that nobody can guess, because no address stands in those pages. They are
  there as long as somebody has them, and nothing is kept for later. Two files
  are the same program if they are the same to the last byte, wherever they lie
  and whatever they are called; one that was changed on the disk while it runs
  is another program from the next start on. A shared page counts for one of
  those that have it, so that the memory of all programs together is what they
  take of the computer. Whoever shares pages can measure which of them the
  other one has just used, so a program that is told secrets, such as a
  password, puts `share: "no"` into its description and has everything for
  itself; the PDF Viewer does, for the documents that ask for one. A second
  start is not faster than the first: the file is read, summed up and compared,
  which costs about a millisecond.
* **Libraries.** The programs carry some things several times, and it was
  measured how much that is: the font is 44 KiB, the icons 28, all of the
  drawing 92. That is too little for a library each, and the shared pages save
  the same where it counts. What encrypts connections was 790 KiB in each
  program that fetches something, so that is a library:
  `/System/Libraries/tls.dlib`. With it `curl.app`, Print and `knock.app` take
  2.1 MB of the disk, the library included, where they took 4.4. A program asks
  the system for a library by name while it runs, and gets the address of a
  table of functions in its own memory; the table is promised for good, as the
  system calls are. The code of the library is in memory once, at another place
  in each program, and what it writes to is each program's own. It has the
  rights of the program it is in, so only what lies in `/System/Libraries` is
  taken, where nobody but the system can put anything. Whoever writes a program
  does not see any of this: `duffos_sdk::web` opens the library with the first
  `https://`.
* **The address space.** Every program has a top-level page table of its own.
  On most processors its upper half and the lower quarter are the kernel's,
  without the user bit; the second quarter is the program's (see [Memory
  layout](#memory-layout)): the image, memory it asks for, the stacks of its
  further threads, and a stack of 256 KiB above an unmapped page. An entry the
  kernel adds to its own part later (a larger heap) is written into every
  program's table at the same moment. On a processor that reads for a program
  what its page tables forbid a program has two such tables, and the one it
  runs with does not have the kernel (see "Processors that guess" below).
* **System calls.** `int 0x80` is the one gate a program may use: the number in
  `rax`, up to six arguments in registers, the answer in `rax`. The two instructions
  that lead into a kernel without an interrupt, `syscall` and `sysenter`, are
  switched off on every processor, whatever the firmware has left in their
  registers. There are 144 calls: files and folders, memory, time, starting and
  ending programs and reading what they write, threads, the registry, the windows
  (their events, drawing, menus), the clipboard, what the mouse carries from one
  window to another, notifications, the network (how it stands, names, echo
  requests, and nine calls for sockets), sound, the battery and the brightness, a
  few for the programs of the system (the list of tasks, the sizes of the screen,
  shutting down, what the next start does, the log, the disks as such, the lock of
  an encrypted one, the users, asking for an administrator, Bluetooth), devices on
  the USB that nobody has a driver for, the volumes beside that of the system, and
  two that only a test build answers. 72 of them came with version 1 of the
  contract. The other 72 are new and belong to the next version:

  | Calls | What for |
  |---|---|
  | 1 | random numbers |
  | 1 | universal time |
  | 2 | waiting until a file, or the whole volume that a path is on, is safe on the disk; putting a file in the place of another one in one step |
  | 3 | how things are to look; telling the user something in a notification, and taking it back |
  | 2 | how urgent a program or a thread is |
  | 2 | how many processors there are and are used, and how the memory of the computer stands; the clock set by hand |
  | 7 | threads: beginning, ending, waiting for the end of one or letting go of it, a base for what is a thread's own, and waiting at a number and waking who waits there |
  | 4 | further windows: opening and closing one, waiting for the events of all, and a value that any thread puts among the events of a window |
  | 2 | the variables of the firmware |
  | 6 | disks as such: which there are, reading, claiming a part and giving it back, writing there, emptying the cache |
  | 2 | how the system was started and what can be asked of its next start; asking for it |
  | 1 | opening a library that programs share |
  | 6 | sound: opening a stream and closing it, writing to it, stopping it and saying how loud it is, how far it is, and which devices and streams there are |
  | 1 | waiting until the other side of a connection has everything that was sent |
  | 8 | devices on the USB that no driver uses: the list, which every program may read; and, for one that has the permission for such a device, taking an interface and giving it back, the bytes that describe it, another setting, a request, moving bytes, and taking what a camera sends at a steady pace |
  | 7 | the users: the list; making, changing and removing one; a password; locking the screen and signing out; and, for the programs of the system, having an administrator asked |
  | 4 | the volumes: which there are; opening, closing, checking and repairing one; what the last check has found; and which one a path is on |
  | 1 | whose a file is and who may do what with it: asking and changing it |
  | 2 | having the user choose a file in the panel of the system; and, for the program that shows the panel, saying what he has chosen |
  | 1 | putting the settings back to those of a new computer, for the programs of the system, as administrator |
  | 3 | how the computer has its power: the plug, all batteries together, the lid, the temperature, the brightness; what each battery says of itself; and, for the programs of the system, the brightness and a new look at all of that |
  | 3 | Bluetooth, for the programs of the system alone: how the adapter stands and which pairing is under way; the devices that are paired and those that are near; and looking for some, pairing, connecting and forgetting one |
  | 3 | the lock of an encrypted disk, for the programs of the system alone: whether the disk of the system is encrypted and what opens it; making the lock of a new volume, and changing that of the system, both as administrator |

  A call about a window names it in the upper half of `rax`; zero there is the
  main window of the program, which is what every program built before there
  were several says. A number the kernel does not know is an error code. The
  numbers come in groups of sixteen, and each group is answered in a file of
  its own (`kernel/src/user/syscall/`). The numbers of the calls the next
  version will have are given out already (`crates/abi/src/call.rs`); until
  one of them is built it is answered like a number nobody knows.
* **The promise.** *A program that ran on DuffOS 0.7 runs on every later
  one*, as the file it is, without being built again. A number is never
  given a second meaning, a structure that crosses the border never
  changes, a limit may be raised and is never lowered; what has to be
  different is a new call beside the old one. `crates/abi/src/contract.rs`
  says for every call, error, number, limit and structure since which
  version of the contract it holds (`ABI_VERSION`, 1 today), and a test
  holds that against a text file for each version, which is never edited.
  The note of a program names the version it was built against, and the
  loader takes those from `ABI_OLDEST` to `ABI_VERSION`. A program built
  for a later one is refused with the reason (*it was made for a newer
  DuffOS*), by the loader and, before anything is replaced, by the
  Installer. Three programs of 0.6.0, as they were released, lie in
  `tests/frozen`, and a scenario starts them on every new system. How
  things look, the words of the log and what the registry holds are not
  part of the promise.
* **Pointers.** The kernel never reads or writes through an address a
  program gave it. It looks the address up in the program's own page
  tables (present, user, writable where it will write) and copies through
  its own map of physical memory. A bad pointer is an error code, never a
  fault in the kernel, and the CPU's guards against the kernel touching
  user memory (SMEP and SMAP, where the CPU has them) stay on all the
  time.
* **Processors that guess.** A processor goes on before it knows whether it
  may, and what it has read on the way can be found out afterwards by how
  long an access takes (Meltdown, Spectre and their relatives). What each
  kind of processor needs is decided in `crates/kcore/src/speculation.rs`,
  and what can be switched on is: the processor does not use in the kernel
  what it has learned about branches in a program, and forgets it before
  another program runs; the kernel waits after it has checked a number of a
  program that it is about to use as a place in memory; and it is built
  without tables of jumps. A program cannot read where the kernel's tables
  are either (UMIP). **On Intel processors from before about 2019 programs run
  with page tables that do not have the kernel**, so that they cannot read its
  memory that way (Meltdown). What is left in those tables are seven pages that
  lead into the kernel, and one for each further processor. A program can still
  find out what is in those: where a few parts of the kernel are, and where the
  programs on the other processors run at that moment and have their stacks. The
  numbers that these, or the kernel, calculate with are not there.

  For that there are two ways into the kernel. The *short* one is the one it
  always had, for a processor that needs nothing on the way. The *careful* one
  (`kernel/src/arch/gate.rs`) is for a processor that needs any of three
  things: the page tables are changed on the way in and on the way out; the
  processor is told on every way in not to use what it has learned about
  branches (IBRS, where it has to be told each time); or what was read last is
  wiped out of its buffers on every way out (`verw`). The first processor
  decides at the start, for all of them, and one that needs more than the first
  is not used. The careful way makes a system call and an interrupt of a
  program longer by about fifty instructions, two of which change the page
  tables. With 2 ns counted for each instruction in QEMU a call takes 614 ns
  instead of 506; a real processor pays more, because it has to look up again
  afterwards what the tables say.

  **This does not make DuffOS safe against such attacks**, and all of it was
  tried on emulated processors only. The log says at every start what this
  processor has got and, in further lines, what stays open.
* **What a program may not do ends it.** A fault in ring 3 (memory that is
  not the program's, a privileged instruction, a port, a division by zero, a
  floating-point calculation it had asked to be stopped for, a stack that
  ran out) ends the program at that instruction. The log gets a `[ WARN ]`
  line with the reason, whoever started the program is told the same
  sentence, and for a program with a window the desktop shows a notice.
  Nothing else is affected.
* **Ending a program always works.** A program is ended by its own task,
  at the border between its code and the kernel, where it holds nothing
  of the kernel's. "End it" is a mark that is looked at on the way back
  from every system call and every interrupt that arrived in ring 3, so a
  program that never calls the kernel is gone within a timer tick. The
  Task Manager tells a program to close and ends it three seconds later
  if it has not; at shutdown a program has ten seconds. A program that
  waits for the network is no exception: every such wait is a wait of
  the kernel with an end, and it is cut short when the program is ended.
  What the program had open on the network is closed by the kernel then,
  and the other side of a connection is told.
* **Who may do what** is decided in `crates/guard` (`rules.rs`), which knows
  neither a disk nor a screen and is tested rule by rule, and asked in one
  place in the kernel (`kernel/src/rights.rs`) by every call that reaches a
  file or a key, starts a program, or changes something that is not the user's
  alone. A refusal has a reason in words. There are three kinds of programs:
  any other one; one of the system, which are the files in `/System/Apps`; and
  one of the system that an administrator has said yes to, until it ends or he is none any more.
  **Without users every program of the system is of the third kind**, and
  nobody is asked for a password.
  * *Files*: the rules divide the volume into zones. A program of the system does
    everything with the files of the user and in `/tmp`, and reads the others; as
    administrator it changes those too, and gets at the text of the registry, the
    list of the users and the files of other users. The seed of the random numbers
    (`/System/random seed`) none may read, write or give another name. Under
    `/System` and `/Apps` nobody else changes anything.
  * *Permissions*: any other program is held to what it asks for in its note and
    what the user has said to that, on top of the zones: files, the network, other
    programs, devices. The kernel asks the user, in the panel in which it asks for
    passwords, while the program waits in its call (`kernel/src/rights.rs`), and
    looks again at every call, so an answer that is taken away counts at once. The
    answer is kept for the key of the maker and the id where a signed package
    brought the program, and for the sum of the file otherwise
    (`crates/permits/src/identity.rs`). A program that runs has with it what all
    those have been allowed that have started it, and has no more than each of
    them. The samples of an image are told by a list of their sums that is built
    into the kernel.
  * *Files that the user points at* (`kernel/src/rights/files.rs`) are given while a
    program runs, until it ends, and never kept. A drop gives when the button is
    let go and not before, and the clipboard when somebody has pasted. The panel for
    *Open* and *Save as* is a window of the program Message, which the kernel starts
    in front of the one that asks, and which tells the kernel alone what was chosen.
    A program that is not of the system hands on what it has, and what it hands on
    by a permission is gone with that permission.
  * *Owners*: on a volume that keeps them the file system is asked last, under the
    same lock under which the thing is done (`kernel/src/fs/files.rs`,
    `crates/fs/src/access.rs`). Zones, permissions and owners all have to say yes.
  * *Keys*: any program reads `system` and `types`, and has `apps/<its id>/`
    for itself. The programs of the system read and write all branches,
    `system` as administrator.
  * What counts is the file a path leads to and not how it was typed: the short
    names of FAT32 are looked up on the volume, and the file system is then
    asked for the path that was judged.
  * The clock of the computer, the network switched off or on, the variables of
    the firmware and the disks as such are for the programs of the system
    alone, as administrator. A USB device takes the permission that goes with
    what it is: `printer`, `camera` or `usb`, and that is looked at in every call
    about it, not only when it is opened. When the permission of a program that has
    a camera is taken back, the camera is put into the setting in which it sends
    nothing before the call is refused.
* **Users.** The kernel knows who they are and who is signed in
  (`kernel/src/users.rs`). `/Home` and `/System/Recycle` are names that it puts
  the folders of that user in the place of, at the one point where a path comes
  from a program; a program sees no other name for them. The settings of a user
  are read after those of the computer and count instead of them. Signing out
  ends every program of the session, and one that was asked for in one session
  never starts in the next. A user and his files are made and removed in steps
  that each are one change on the disk, and the list says what is still to be
  done, so the next start goes on after a power cut.
* **Passwords.** What is kept is what Argon2id makes of one with 19 MiB of
  memory, two rounds and 16 bytes at random; less memory and more rounds on a
  small computer. It is typed into a panel of the kernel, which no program can
  see or cover. Only the programs of the system may have the whole screen (`WINDOW_SET`, `FULL_SCREEN`), and that panel darkens it for them too. What it was, and the memory it was worked through in, is wiped
  afterwards. The number of wrong ones is on the disk before anybody is told.
* **An administrator** is asked by the kernel, in the same panel, when a
  program of the system asks for one (`duffos_sdk::rights`). The program gives
  the reason twice, in the language of the user for the panel and in English
  for the log. It is what a call was refused for that makes it ask, for the
  refusal says whether an administrator is what is missing; so no program has
  to know the rules. The yes belongs to the program until it ends, and is given
  to no other that it starts.
* **Disks as such.** A program of the system can read any sector of any disk,
  past the file system, and write to those it has claimed before: whole sectors
  of the disk, eight parts at a time, a mebibyte with each call. A claim is
  refused if a volume that is open lies there or another program has it, unless the program asks for the
  volumes to be closed: then the system opens them again when nobody has their places any more, except where something was written to them. A claim
  goes when the program ends, however that is. The number of a disk is given
  again when that one is gone and nobody uses it any more; so a program reaches
  only those that were there when it last asked which there are. This is what
  *Install DuffOS*, *Disks* and *Recovery* write with (`duffos_sdk::disk`). A
  claim that is refused names the program that has the place. On a computer with
  users it takes an administrator.
* **Volumes** (`duffos_sdk::volumes`). Any program may list those beside the one
  of the system, and open, check and close them if it may use all files of the
  user, for these are among them; nothing on them is `/System` or `/Apps` to the
  rules, and their owners do not count. A repair is for the
  programs of the system, as administrator. `/Volumes` itself is on no disk,
  and nothing can be made, removed or renamed there. What a window says of a
  volume, its title, why it cannot be opened, where it is, is in the SDK, so
  that the File Explorer and the panels for files say the same; and a question
  to a disk can be asked by a thread (`Asked`), which wakes the window when it
  has the answer.
* **USB devices for programs** (`duffos_sdk::usb`). A program that may use the
  device can take an interface of it for itself, up to eight at a time, and move
  bytes over it, up to a mebibyte with each call and for as long as it says.
  Not given out is what the system has a driver for, and by its kind every
  keyboard, mouse, disk, hub, sound device, network adapter and Bluetooth
  adapter; and nothing at all in safe mode. When the program ends or the device
  is pulled out, a call that waits is over at once and the interface goes back.
  Print is what uses it, for a printer on a cable.
* **Random numbers** come from one place, for the kernel and the programs
  alike (`kernel/src/random.rs`, `crates/random`). The start collects what
  nobody can know: the generator of the processor (RDSEED, or RDRAND), the
  one the firmware offers, the last bits of the moments at which things
  happen, and the seed the last run has left. Each is counted with what it is
  worth, and a source that repeats itself is worth nothing. With 256 bits
  the numbers are ready; the cipher ChaCha20 makes them, and gets a new
  key with every answer and new material every five minutes. A program that
  asks earlier waits, three seconds at most, and is told then that there are
  none: what could be guessed is never given out.
* **How things are to look**: a program asks once (`APPEARANCE`) and is told
  about every change by an event. The colours of `crates/gfx` are names of
  what a colour is for, and follow the theme by themselves. A program that
  asks about its window without having asked how things look was built
  before there were themes, and its window is kept light.
* **Languages.** A program writes its texts in English and marks those that
  are shown (`tr`, `tf!`, `t!` in `duffos_sdk::lang`). A text is looked up
  by its English words, in the file of the program below
  `/System/Languages`, in the one all programs share, or in the program's
  own folder if it was installed from a package, which brings its texts
  along. What is not found is shown in English.
* **Fetching from the web** (`duffos_sdk::web`, with the feature `web`) is code
  of the program and not of the kernel: `crates/fetch` speaks HTTP over the
  sockets, and the library `tls` (`crates/tls`) lays the encryption between the
  two. So a mistake in what reads the words of a stranger ends one program.
* **Notifications.** `notify::show` tells the user something, with a title,
  some sentences, how much it matters and a word that the program gets back
  when the user clicks on it. It can be taken back (`withdraw`). The name
  and the picture beside it are those of the program's file, not something
  the call can say. A program without a window can do it too; if it has said a
  word with it, a click starts it with that word, and otherwise the notification
  only goes away.
* **What a program writes** with `println!` goes to whoever started it,
  through a pipe of 16 KiB: the window of the prompt, or a file. Without
  a reader it is thrown away.
* **Files that stay open, and pipes.** A program has 64 handles, for files that it
  has opened, for the ends of pipes, and for what it reads and writes from its start. The
  permission is asked for when a file is opened, and what is open is right from then on:
  nobody can remove or replace it, or close its volume, and whoever tries is told which
  program has it. A pipe holds 64 KiB, which count for the program that has made it. One call
  (`POLL`) waits for pipes, connections, programs, windows and sounds together. Handles are given
  to another program only when it is started. However a program ends, all it had is closed.
* **Windows.** A program has a window from its start if its note asks for one,
  and can open more while it runs: eight at once, and all programs together 24
  besides their first ones. The first one is its main window, and the program
  ends with it. Another one is a window like all others, with its place on the
  taskbar and in Alt+Tab, or a tool, which stays in front of the main window
  and goes with it. One thread can wait for the events of all of them, in the
  order in which they happened, or each window has a thread of its own; and
  any thread can put a value among the events of a window. A program keeps a
  picture of the inside of each window in its own memory, draws into it with
  `crates/gfx`, the code the desktop draws with, and names the rectangle that
  changed; the kernel copies that rectangle into the window the desktop shows.
  No memory is shared. What happens to the window (keys, the mouse, a new
  size, focus, a menu choice, the request to close) reaches the program as
  events of six numbers each, one call at a time, with a time limit.

At boot the kernel tests all of this before any program from the volume runs:
a program of about two hundred instructions, kept inside the kernel and
wrapped as an executable file, is started six times through the same loader
(system calls, bad pointers, two copies at once, each with a second thread, a
write to kernel memory, an endless loop that is ended, the cost of a call),
and the page frames are counted before and after. At the end the CPU must have
left the page tables of the last program, whose memory is free by then. If the
test fails, user space stays closed and the log says why.

### Drivers and services

* **Serial**: COM1, 16550, polled, used for the log only.
* **Framebuffer**: the linear framebuffer the firmware's Graphics Output
  Protocol provides, 32 bits per pixel, mapped write-combining. Its size
  is chosen once, while the firmware's services are still there. It is only
  ever written to: many writes go over the bus as one, and a read goes there
  and back alone. The type that everything draws to it through
  (`duffos_gfx::Screen`) has nothing to read with, and the boot console keeps
  its letters itself, so that a full screen moves up without a look at what is
  there.
* **Screen size**: the firmware lists the sizes its graphics protocol offers,
  and passes on the EDID of the screen if it has one, from which the kernel
  reads the size the screen names as its own. The size set in Settings is read
  through the firmware's file system protocol, because the kernel's own file
  system starts much later, when the graphics protocol is gone. It stands in
  `\DUFFOS\SETTINGS.TXT` on the partition the computer starts from, which the
  firmware can read whatever file system the volume of the system has
  (`kernel/src/bootfile.rs`); if that file says nothing, in the registry's file
  `/System/Registry/system.txt`, as before, if the volume is FAT32. The kernel
  takes the size from Settings if it is offered; else the screen's own size, if
  it is at most 1920x1200, or the largest size offered that fits into both, of
  the same shape where there is one; else, where the screen says nothing about
  itself, the largest size offered up to 1280x800. One line of the log says
  which size was taken and why, and one how many sizes Settings has to offer.
* **Display adapters of virtual machines** (`drivers/screen/`; the registers in `duffos-kcore`,
  tested against models of them): the DISPI registers of Bochs, which QEMU, Xen and VirtualBox have too,
  and VMware's SVGA II, which VirtualBox and QEMU imitate. Only the adapter that has the picture of the firmware gets a driver, and only if
  its pixels are laid out the same way. The task of the desktop changes the size between two pictures. The new
  back buffer is taken first; what the adapter then says about offset, length of a line and
  memory is checked before anything is drawn, and a size that did not come about is undone. SVGA II is told of every part
  that was painted, and nobody waits for it. While a change is going on a panic draws nothing and writes to the
  serial port and to the disk only.
* **PCI**: configuration mechanism #1, all buses scanned, one log line per
  device; the capabilities of a device, among them the ways it can
  interrupt by message.
* **Interrupts of devices** (`irq/`): the vectors 0x50 to 0x7F are given out in
  one place, and all of them go to the first processor. A device on the PCI bus
  interrupts by message (MSI-X, or MSI where it has only that): it writes a
  number to an address, and needs no line. The disks on AHCI and NVMe
  controllers, the USB controllers, the network adapters on PCI Express and in
  chipsets and the controllers for sound do. The keyboard and the mouse on the
  PS/2 ports interrupt by their lines, 1 and 12, and the firmware by the one
  that it names in its tables, 9 on most computers. A PCI device that has
  nothing but a line uses that. Where it ends is known to a method in the
  tables of the firmware alone, which says it for each slot and pin (`_PRT`);
  up to four devices can share one, so each is asked whether it was the one,
  and a line that a thousand interrupts have come by without anybody having
  pulled it is masked. In a start that leaves the programs of the tables out,
  such a device is looked at instead: a hundred times a second, or all the time
  while somebody waits for it. That a device can interrupt does not mean that
  the interrupt arrives. No driver relies on it: one that does not hear from
  its device looks at it, says so with a `[ WARN ]`, and goes on without
  interrupts. At the shutdown the log says how many each device had.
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
  read it into (see [The ISO image](#the-iso-image)). It is a disk like any
  other to everything above it; stopping it at shutdown does nothing, and
  the log says that its contents are not kept.
* **PS/2**: the 8042 controller, keyboard (scan code set 2 translated to
  set 1, Caps Lock, Num Lock, keypad) and mouse (the left and
  the right button, the wheel; the middle button is reported and has no
  use).
* **Layouts of the keyboard** (`crates/kcore/src/keyboard/`): a key has one
  number for PS/2 and USB, and a layout says which characters stand on it,
  alone, with Shift, with AltGr and with both. The seven of them are drawn in
  the source as the keyboard is, four rows for each. A test holds that every
  character that can be typed has a picture in the font.
* **USB controller (xHCI)**: the controller is taken over from the firmware,
  reset and set up from nothing. It interrupts when something has happened; the
  handler empties its event ring, passes on what keyboards and mice report, and
  wakes whoever waits for a command, a transfer or a port. Should its messages
  not arrive, the system tick looks at the ring a hundred times a second, as it
  did up to 0.6. An event is read only after the bit that says it is there has
  been seen: the controller may write it while the driver looks. One command at
  a time, and one transfer at a time per endpoint, of up to 1 MiB. After a
  transfer that failed or got no answer, the endpoint is stopped, reset and
  started again, and a device that had refused a transfer is told so. For
  sound, pictures and network adapters there are *streams* as well: up to 240
  packets on their way at a time, in turns that come every millisecond or more
  often (isochronous) or as a device has something to say (bulk), and the other
  settings an interface can be put to. The driver for headsets uses the first
  kind, a program that has a camera does (see "USB devices for programs" below),
  and the trial of a test build uses both. A transfer for a program has a time
  after which it is called off, and says how much had gone by then.
* **USB devices and hubs**: every port with a device on it is reset, the device
  gets an address, and its descriptors say what it is; the log names each with
  its vendor and product IDs, its speed and what it is used for. What a device
  says about itself is checked byte by byte before anything believes it. A hub
  is a device whose driver finds more devices: ports are written with a hyphen
  for each hub on the way, so `5-3` is port 3 of the hub on port 5. Hubs behind
  hubs work, five deep, as the USB specification has it. A port that changes
  while the system runs is dealt with by the USB task, and if a hub goes, all
  that is behind it goes too. The drivers for the kinds of devices stand in a
  list (`kernel/src/drivers/usb/class.rs`); a device with several parts, such
  as a keyboard with a pointer in it, can have several of them. A device that
  no driver takes stays set up, for a program that knows what to do with it
  (`programs.rs`).
* **USB devices for programs** (`kernel/src/drivers/usb/programs.rs`): a program
  that is allowed to takes an interface of a device, one program at a time, asks
  it and moves bytes. What a camera sends at a steady pace is kept for the
  program, 240 packets, which are 240 ms at the speed of USB 1 and may be 30 at
  that of USB 2. Each packet comes with its length and with whether something was
  lost before it, for a picture with a hole in it can still be drawn, and only the
  system knows of the hole. When the program lets go of the device, ends, is ended
  or is not allowed any more, a camera is put back into the setting in which it
  sends nothing; one that sends its pictures in bulk has no such setting and is
  told to clear that way instead, as its class has it. What the pictures mean is
  code of the program (`crates/uvc`): the kernel knows nothing of them.
* **USB keyboards, mice, tablets and touch screens**: such a device
  describes its own reports, field by field, and `crates/hid` reads that
  and says what is pressed, moved and touched. So a mouse has its wheel
  and the buttons at its side, a device without the boot protocol is used
  like any other, and several things in one device (a keyboard with a
  pointer in it) are several drivers. A tablet and a touch screen say
  where on the screen they are; the pointer goes there, and a finger is
  the left button. A keyboard that has the boot protocol, the fixed
  report that firmware asks for, is used with that all the same, for it
  says everything a keyboard has to say; a mouse only if its own reports
  cannot be used, with a line in the log that says why. The reports
  become the same events the PS/2 drivers produce and go into the same
  queue. The keys for the volume, for music and for the brightness, which come
  in a report of their own, go there too, and the desktop has them before any
  window. A USB keyboard does not repeat a held key, so the driver does
  (after 500 ms, then eleven times a second, as PS/2 keyboards start out),
  and it sets the lights of the lock keys. A device that refuses to be told which
  of its two kinds of reports to send is used with those that it describes; if
  twenty of them in a row are others, the log says so and it is left alone.
* **Touchpads** (`crates/hid`, `kernel/src/touchpad.rs`): a pad that describes
  itself as one is asked to say where the fingers are, since it plays a mouse from
  the beginning. One that refuses stays the mouse, and the log says so. A pad with
  more fingers than fit into a report sends them in several, which are put together
  by the time that stands in each. What the fingers mean is counted in whole
  numbers, hundredths of a millimetre and the clock of the pad, from the size that
  the pad gives for itself; the numbers for it stand at the top of
  `crates/hid/src/touchpad.rs`, each with what it means. Whatever a pad says, a
  button that goes down is let go of once: by the finger, by the time, or when the
  pad is gone. Where the fingers are is in no log.
* **Touchpads and keyboards on I2C** (`kernel/src/drivers/i2c/`): no such bus can
  say what is on it, but the tables of the firmware know (`PNP0C50`, HID over I2C).
  They say behind which controller a device is, at which address and speed, by which
  line it interrupts, and where its descriptor is (`_DSM`), and they switch it on
  (`_PS0`). The controllers are the DesignWare ones that the chipsets of Intel and
  AMD have; a transfer is late when nothing of it has moved for a tenth of a second,
  not when the computer is busy. **In most laptops the line of a touchpad ends at a
  chip for which there is no driver**, so it is asked again and again, a hundred
  times a second as long as a finger is there. A device that answers nonsense fifty
  times in a row is started anew, five times at most. What is there and cannot be
  used has a line with the reason and the words "if it is the touchpad, a USB mouse
  is needed". A computer whose tables name none of all that has not even a task for
  it.
* **Bluetooth** (`kernel/src/drivers/usb/bluetooth.rs`, `kernel/src/bluetooth.rs`,
  `crates/bluetooth`): the driver hands on what an adapter says and what it is told,
  in a buffer of 64 KiB that is wiped as it is read, and leaves the interface for
  speech alone. The crate knows the rest, without a radio and without a clock. The
  channels of a connection (L2CAP), the questions what a device is (SDP) and the
  reports of keyboards and mice (HID) are read there, and nothing that comes from
  outside is believed: lengths, numbers and orders are held against what was asked.
  The adapter does the encryption itself, as all of the classic kind do; the
  computer decides whether it is good enough. An adapter that does not answer for
  three seconds is started anew, and given up after the third start. The reports go
  through the same readers as those from USB, so the layout, the repeating, the
  lights and the keys of the system are the same without a line of their own. The keys
  of the paired devices are kept below the address of the adapter in the branch
  `secret` of the registry, and buffers that had one, or what was typed, are wiped.
* **Sound** (`kernel/src/audio/`, `kernel/src/drivers/hda/`): the driver for
  Intel HD Audio resets the controller, asks each codec behind it what it is
  made of, and looks for a way from a converter to each loudspeaker and each
  socket (`crates/audio/src/codec.rs`); the log names all of them. A task takes
  10 ms at a time out of what every program has written, mixes it, and is 30 ms
  ahead of what is heard. The controller goes around in a buffer of 80 ms by
  itself; what has been played is wiped out at each look, so that a task that
  is late is heard as silence and not as the same 80 ms again. Nothing that a
  device says is believed: every wait has an end, and a device that stands
  still or says what cannot be is begun again, three times in a minute at the
  most, and then left alone for the next one, or for none. No program notices.
  After a panic the last thing the kernel does with the device is to stop it.
  Volume and silence are set in the codec where it has an amplifier, and by the
  mixer where it has none. The device is stopped five seconds after the last
  sound. Which output is used is decided anew whenever a plug moves or the
  setting changes: the chosen one if something can be heard on it, else
  headphones, else what is plugged in, else what is built in.
* **Sound on USB** (`kernel/src/drivers/usb/audio.rs`): the driver takes the
  form of sound that suits the mixer best from what a device says it can play
  (`crates/audio/src/uac.rs`), two channels and 48,000 frames a second before
  others, and tells it the rate and the volume. Whatever a device is asked, a task of its own asks it: the mixer never
  waits for an answer, and what plays goes on, also until another output that was chosen is ready. If the bus has no room for the best
  form at the moment, a lesser one is taken and the best one tried again the next time. The bus gives 1,000 or 8,000
  turns a second, and each packet has exactly what the device plays meanwhile.
  Many have a clock of their own and say every few milliseconds how much they
  want; that is followed (`pace.rs`). How far the sound is comes from the
  packets the controller is done with, never from the time of day, so that the
  mixer goes as fast as the device and nothing drifts. A device that does not
  answer is asked for 200 ms each time and three times at most, and for 3 s in
  all when it is plugged in.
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
  decisions](#design-decisions)), and the log says which was taken and names
  the others as not used. Each disk has a lock of its own, so that one that
  does not answer keeps nobody from the others. The list lets go of a disk that
  is gone, and its number is given to the next one when nobody has the old one
  in his hands any more.
* **ACPI**: the tables with numbers (RSDP, XSDT or RSDT, MADT, FADT, MCFG), and
  the programs that the firmware brings in others, the DSDT and the SSDTs
  (AML). `crates/aml` runs them, with a limit for how long one may take and how
  much memory it may have. The system asks them that the devices they describe
  get ready (`_INI`) at the start, by which line a PCI device interrupts
  (`_PRT`), what an event means and whether the lid is closed (see the next two
  entries), and at a power-off what the chipset wants to be told (`_S5`) and
  what is to be done before (`_PTS`). The touchpad of a laptop on its I2C bus is
  found by them, switched on by them (`_PS0`) and asked where its descriptor is
  (`_DSM`). If the tables have no `_S5`, or are not run, the kernel reads the
  package out of the DSDT by pattern, the way small kernels commonly do.
* **The events of the firmware** (`kernel/src/acpi/events.rs`, `task.rs`): the
  firmware has one interrupt for everything it reports, and registers that say
  what it was. The power button of most computers is one of the events; for the
  others there is a method in the tables that finds out what has happened and
  says about which device it was: another kind of power button, a lid, a
  battery. The interrupt handler only sees to it that the interrupt goes away,
  and the task `power` does the rest, with the level of an ordinary program.
  Mistakes in the tables must not keep the computer busy for ever: an event
  that comes a hundred times in ten seconds is switched off, and so is one
  whose method had to be cut off three times in a row; if the line is pulled
  and nobody says why, it is masked after a thousand interrupts, and the
  registers are looked at twice a second instead. Each of that is a line in the
  log. What the firmware reports and DuffOS has no use for is there once.
* **The embedded controller** (`kernel/src/acpi/ec.rs`,
  `crates/kcore/src/ec.rs`): the small computer on the board of most laptops
  that looks after the battery, the fans, the lid and the keys for the
  brightness. The programs in the tables read and write its 256 bytes, and when
  it reports something the system asks it what, and runs the method for the
  answer. Where it is, a table of its own says (ECDT), or its device in the
  tables. One that does not answer half a second, three times, is given up,
  with a line in the log; the start does not wait for it any further.
* **The rest and the speed of the processors** (`kernel/src/economy.rs`, `idle.rs` and
  `speed.rs` in `kernel/src/arch/`, `acpi/processors.rs`; what is decided stands in
  `crates/kcore`: `idle.rs`, `speed.rs`, `ticks.rs`). The firmware names the ways to
  rest (`_CST`); before each rest the deepest is taken whose way back costs at most a
  third of the time that is expected. Deeper than the first one only where the timer
  and the counter of the processor go on in it. The speed is left to the processor
  (HWP), which is only told what matters more; without HWP it stays as the firmware
  has set it. While nobody has anything to do the timer of the first processor
  is set for the next moment somebody waits for, a second at most, and the others have
  none; the time is worked out from the counter, which is measured once more
  against the ACPI timer in the first ten seconds. Where a device has to be looked
  at again and again, or while a key is held, the clock ticks on.
* **The battery, the heat and the brightness** (`kernel/src/acpi/devices/`,
  `battery.rs`, `heat.rs` and `power.rs` in `crates/aml/src/`): found before the
  desktop comes, and looked after by the task `power`. Batteries and the plug
  are read every 30 seconds, at once and again after three when the firmware
  reports something, and every second at 3 % and below; the temperatures as
  often as the tables want it. Whoever wants to know gets a copy of what was
  read last and never waits for a method. A battery that gives nothing of use
  three times in a row has a line in the log and no values, and holds warnings
  about the others up for a minute at most; whether the computer runs from its
  plug is believed before what a battery says of itself. The brightness goes to
  the nearest level of `_BCL`, by `_BCM`, and `_BQC` is asked whether it is so;
  a screen that does not follow twice is left alone. Nothing here was ever asked
  of a real computer.
* **What those programs are kept from** (`crates/kcore/src/acpi_reach.rs`). They
  run with the rights of the kernel, and nobody here has seen those of a real
  computer. So the memory of the kernel and of the programs, the controllers of
  the interrupts, the screen, and the controllers of the disks with their
  settings are closed to them, by every way there is; the memory of the
  firmware's services, the tables themselves and the date in the clock can only
  be read; and a write to one of the ports that Windows and Linux keep from them
  too is passed over. What fails is a line in the log, and the start goes on.
  The word `acpi=off` in `\DUFFOS\OPTIONS.TXT` leaves them out, and so does safe
  mode.
* **The firmware, while the system runs** (`kernel/src/firmware.rs`): its
  variables, which say which system the computer starts, and the last of the
  ways to turn the computer off. Its code runs with the rights of the kernel,
  so it has page tables of its own, with interrupts off and one call at a time;
  outside of such a call its memory can be neither written to nor run. The
  kernel asks for nothing by itself. A program of the system can read and write
  the variables about starting and no others, and what it writes has to look
  like what belongs there; 5 KiB of the memory of the firmware are left free,
  since there are computers that do not start with a full one. One more the
  kernel writes when somebody asks for the settings of the computer: a bit in
  `OsIndications` has the firmware show them at the next start. Before the
  first call `/System/firmware.txt` says on the disk what is asked for, and is
  taken away when nothing was asked for two seconds. A start that finds the
  file takes it for a power cut once; the second time it leaves the variables alone until
  somebody has them tried again (`FIRMWARE_AGAIN`).
* **What the next start does** (`kernel/src/next_start.rs`,
  `crates/boot/src/next.rs`): the wish is written down where the one looks who
  does it. The boot manager has a line for it in its record, `once`; the
  kernel, where the firmware starts it by itself, a file of one sector beside
  the settings of the start, `\DUFFOS\NEXT.TXT`; the firmware its variable.
  There is one wish at a time, so another one takes the place of the first
  wherever that stands. Whoever does it takes it out first, and does nothing
  that he cannot take out; the running system then finds it still there, takes
  it out itself if the disk is all right by then, and tells the user. The boot
  record is written by several (a start that has proved itself, an update, a
  wish), and each claims the partition from reading it to writing it.
* **The report of a panic** (`kernel/src/crash.rs`, `crates/fs/src/report.rs`):
  a file in one piece is made at the start, and the kernel notes where it
  lies. A kernel that panics writes there without the file system, without
  interrupts and without any lock, if the note still has its checksum and
  every sector of the file says that it is one. See [The log](#the-log).
* **Real-time clock**: read at the start, and written when a program of the
  system sets the clock by hand, which is refused while the time comes from
  the network. The clock is read again after that; one that does not keep the
  time gets a `[ WARN ]` line. For summer time it is never written: the system
  knows what that clock is ahead of universal time and reckons with it (see [The
  network](#the-network)). A task looks at the second in which a change is due
  (`kernel/src/net/zone.rs`); what a time server says, what somebody sets and a
  change of the place can come at that very moment, and each changes the clock as
  it is then (`Keeper` in `crates/net/src/clock.rs`, tested without a kernel).
* **Interrupts and time**: local APIC and I/O APIC; the legacy PICs are masked.
  The local APIC is used in the mode the firmware left it in, xAPIC (mapped
  registers) or x2APIC (model-specific registers). Its timer is calibrated
  against the PIT, or against the ACPI PM timer on a machine without a working
  PIT, and ticks at 100 Hz on every processor; the one of the first is the
  clock of the system, those of the others only end the turns of the tasks. A
  measurement is made again, five times at the most, until it is known to be
  right: on a busy computer a virtual machine can be held up in the middle of
  one, and used to take a processor for twice as fast as it is. A tick that the
  first processor could not take in time is lost, which happens in virtual
  machines on a busy computer; the time-stamp counter says how many there were,
  and the clock makes up for them. That counter gives short delays as well.
* **File system**: a driver of `crates/fs` on the partition named `DuffOS`.
  What is on it decides which: FAT32, or DuffFS where the image was made with
  it (see [DuffFS](#dufffs)). With FAT32 every change is ordered so that an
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
  `crates/kcore/src/logfile.rs`, with tests). See [The log](#the-log).
* **Windows**: a window is a pixel surface (its client area) that the
  kernel keeps for a program, and a queue of at most 64 events: keys,
  mouse presses, moves and releases with the count of clicks, the wheel,
  a new size, focus gained and lost, a menu choice, the request to close.
  The values that threads put there have room of their own, 32 of them, and
  none gets lost: whoever comes with one more is told that there is no room.
  The program draws whenever it likes and hands over the part that
  changed. Many hand over all of the window for one letter, so the kernel
  compares what comes with what is there while it copies it, and keeps up to
  eight parts that are different: only those are painted. When the user changes
  the size, the desktop gives the window a new surface and the program draws it
  again.
* **Window manager** (part of the desktop task): the frame around each
  client area, with the title bar and its three buttons; the order of the
  windows from back to front; focus; moving, resizing from the eight edges
  and corners, maximizing, minimizing; halves and quarters of the screen, by
  the mouse and by the keys (which place it is and what each key makes of it
  is code without a screen, `duffos_kcore::places`); Alt+Tab and Alt+F4. A
  new window is placed a step down and to the right of the one before it.
* **Taskbar**: the list of programs, a button per program (or per window, by
  a setting), the signs (the network, drawn from its snapshot and again when
  its task says that something changed, the sound, the battery, the bell, the
  layout of the keyboard, and the camera, as long as a program has an interface of
  that class), and the clock (counted on from the answer of a time server or from
  the real-time clock, and shown by the place that is chosen). For a button
  that stands for several windows the desktop makes a small picture of each
  window from the window's own pixels, every pixel of the picture being the
  mean of up to sixteen of the window's, and makes the pictures again once a
  second while they are shown. Where they do not fit side by side they stand in
  several rows, and get smaller if those would not fit on the screen.
* **Notifications**: the desktop keeps the last fifty, of the kernel and of
  the programs. Which are on the screen, for how long, which make room for a
  new one, and how many a program may tell, is code without a screen
  (`duffos_desk::notices`), with tests. One can have a folder behind it, which
  a click shows: that of a stick that was plugged in.
* **Languages**: the texts are read at the start, before anything can be
  plugged in that the user is told about, and again when `system/language`
  changes. What the desktop draws is marked in the source like the texts of the
  programs.
* **Icons on the desktop**: no service of the kernel since 0.5. The
  kernel gives the background of the screen to the program Desktop
  (`/System/Apps/desktop.app`) in place of a window, starts that program
  at boot and again if it falls, and the program draws an icon for every
  file and folder of `/Home/Desktop`, in the cells of a grid from the top
  right corner.
* **Network adapter**: three drivers, for two families of Intel's
  (`drivers/e1000.rs`, `drivers/igb.rs`) and for Realtek
  (`drivers/realtek.rs`); [The network](#the-network) lists what each knows.
  An adapter is found by its numbers on the PCI bus. The driver resets it,
  reads its address from the registers the adapter keeps it in, or else from
  its EEPROM (the older ones of Intel's) or as the firmware had left it, and
  gives it a ring of 64 descriptors for receiving and one for sending, each
  with a buffer of 2048 bytes in DMA memory (`net/rings.rs`, which all three
  share). The interrupt of the adapter wakes the task of the network
  (`net/interrupt.rs`, for all three drivers). If none arrives from it,
  the timer looks, a hundred times a second, at one byte of the receive ring
  that the adapter writes when a frame has come in. An adapter that was left
  asleep is woken, and on PCI Express it is kept from saving power on the
  way to it where the chip is known to lose frames by that. The stack sees
  the adapter through a trait of twelve functions (`net/adapter.rs`), and
  the list of the drivers there is where another one would stand beside
  these. What a driver writes into which register, and when, is code without
  a computer (`crates/kcore`: `e1000`, `igb`, `realtek`) and has tests on
  the build machine; for the adapters that no emulator has, these tests are
  all there is.
* **Network**: the crate `smoltcp` with one interface, and a task that runs it.
  The task sleeps until the stack wants to be looked at again, a frame has come
  in, or a program has asked for something, and at most a quarter of a second,
  after which it also asks the adapter about the cable. Around the stack,
  written here: the address (the DHCP client is `smoltcp`'s; its answers are
  read for the length of the lease and the time servers, which it does not pass
  on), the release of an address, the settings from the registry, the SNTP
  client and the corrected clock, the table of the sockets of the programs with
  who owns which, and the echo requests of `ping`. Everything the rest of the
  system wants to know about the network it reads from one snapshot that the
  task publishes when something changed (`net::info()`), without touching the
  stack. A connection on which the other side says nothing is given up after 30
  seconds while it is made and after 130 once it stands: a printer without
  paper has no room for more, and the stack asks it less and less often whether
  it has some again, in the end once a minute.
* **Firewall**: two places, and one judge for each, both in crates and tested there. *Which program may go where*
  (`crates/permits/src/reach.rs`) is asked in the system calls, before anything is locked or sent: `resolve` with the
  name, before a name server hears of it, then `connect`, `send` to an address and `ping` with the address and the
  names under which this program knows it (`kernel/src/rights/reach.rs`). Judged is the program and everybody who has started
  it. *Which frame gets in or out* (`crates/net/src/firewall.rs`) is asked for every frame between the adapter and the
  stack (`kernel/src/net/port.rs`): it knows the ports that are open and for whom, whom something was sent to and when, and
  whether the network is a public one. Its table has parts, so that no program can push out the answers another one, or the
  system, waits for. When a rule, the mode or the network changes, everything that is open is judged again, before the
  change is on the disk. A program that waits behind a closed port has its socket and is told nothing; the stack does not
  hear of the port. The network is known by the hardware address of the router, which the system asks for itself every
  half minute. In the mode that blocks everything the adapter says there is no cable, and the rest follows from
  that.
* **Registry**: a service that holds every value in memory, reads the files in
  `/System/Registry` at boot and writes the file of a branch at every change:
  the new text beside the file, then in its place in one step, so that an
  interruption leaves the old text or the new one. The value holds from the
  first moment; the call that sets it comes back when the medium has it. The
  branches of a user come and go with him: their files are read when he signs
  in and forgotten when he signs out, and the log says which of his keys was
  changed but not to what. It counts its changes; a program that follows a part
  of it asks whether anything at or below a key has changed since a count, and
  may hear of it before the medium has it. The desktop is told of a change to
  the settings it acts on and applies it at once, and the kernel's task makes
  the list of the programs again when a key under `system/programs` changed.
* **Packages**: `crates/pack` reads and checks a package, installs it (a
  journal, the files in a folder beside their place, the old version moved
  aside, one rename, the keys, the journal gone) and takes a program off again.
  The Installer, Settings and the command `uninstall` use it through the SDK;
  the kernel uses the same code at boot, right after the registry is read, to
  undo an installation whose journal is still there. The signatures (Ed25519)
  are checked by the programs, with the crate that HTTPS has as well; the
  kernel has none of it. `install::check` is the one way to an installation,
  and the one place that says no to a wrong signature, to another maker, and to
  a program that needs something that is not there.
* **The file of a new version** is made like a package and begins with another
  word, so that nobody takes one for the other. It may have only the files that
  belong to a version of the system, and only who has made this system may sign
  it (`crates/pack/src/system.rs`). It is written into
  `/System/Versions/<version>.new`, read again against the sums, and gets its
  name last; from there on it is what [Starting an installed
  system](#starting-an-installed-system) says. The partition the computer
  starts from is held all the time, so that two cannot do this at once.
* **Menus**: every menu on the screen (the list of programs, the menus of
  the right mouse button, the menu bar of Notepad) is shown by the
  desktop. A program only names the items; the desktop follows the pointer
  and the keys and sends the choice back as an event. That is why they all
  look and behave the same and can reach beyond the edge of their window,
  why the rows of a menu that is too long for the screen are closer together,
  and why one setting (`system/keyboard/shortcut hints`) takes the keys
  named beside the items out of the menus of every program at once.
* **Clipboard**: one for the whole system. It holds either text or the
  names of files and folders that were copied or cut, never both.
* **Dragging**: what the mouse carries from one window to another, the
  desktop carries. A program hands over paths, with a picture and one
  line, while the user holds the left button down in its window. The
  desktop shows them beside the pointer, tells the window under the
  pointer where the pointer is, shows a sign for what that window
  answers (nothing, a move, a copy), and tells both windows how it
  ended. The window the things are let go on does the work. Who is told
  what, and when, is code without a screen (`duffos_kcore::drag`), with
  tests on the build machine.
* **Program manager**: knows the programs there are (the twenty-one of the system
  that have windows by a fixed list, what was installed by a key of the
  registry, each by what the note of its file says), starts one on request and
  makes its window, cleans up after it has ended, and ends one the user wants
  ended (see [Tasks](#tasks)).
* **Composition** (`kernel/src/gui/desktop/paint.rs`, `crates/gfx/src/scene.rs`):
  the desktop draws the background, the windows with
  their shadows, the taskbar, the menus and the pointer into a copy of the
  screen in ordinary memory, and copies the rectangles that changed to the
  framebuffer, so nothing is ever seen half drawn. (It does not wait for the
  screen: while something moves, the upper part can be one picture newer than the
  lower one for a moment.) All that can be seen is a list of layers, from the back
  to the front, and each says how far it reaches and what of that hides everything
  below it.
  * What has changed are up to 32 parts that never overlap. For each of them
    painting begins at the topmost layer that covers it, and what lies behind is
    not painted at all; where a layer covers only a piece of the part, that is
    painted by itself.
  * What changes in a window that others lie over is painted as far as it can be
    seen. While a window is moved or resized only what the movement uncovered and
    covered is drawn again.
  * The pointer is laid on the finished picture, and what was below it is kept and
    put back, so nothing is painted because it moves.
  * What that saves was counted in pixels: typing in Notepad draws 4 % of what it
    took before, a moving picture of 200 by 200 half a per cent, the open Menu a
    third. **How long it takes on a real screen is not known** (see [Real
    hardware](#real-hardware)).
  * A test build with `check-painting` paints every picture once more, all of it and
    from the back to the front, and stops at the first pixel that is another one.
    The same is done without a kernel, with desks that are put together by chance
    (`crates/gfx/tests/scene.rs`).
* **Drawing**: everything is drawn by the CPU with whole numbers: text
  from a font whose characters come as 8-bit coverage values, which gives
  smooth edges on any background; rounded rectangles, soft shadows and the
  icons (described by a few lines, circles and rounded rectangles, and
  turned into pixels when they are first needed) with edges smoothed by
  sampling each pixel at several points. All of it is the crate
  `crates/gfx`, which the programs draw with as well; one file of it,
  `theme.rs`, holds all colours and measures. A letter that was drawn once in a
  colour on a plain ground is kept, 256 of them at most in 136 KiB, and copied the
  next time (`glyphs.rs`); on a computer with little memory there are fewer, or
  none. A colour there is a role
  (the ground of content, text that matters less), and a palette says what
  each of the 29 looks like in the light theme and in the dark one; a test
  holds every pair that is written on each other to the contrast it needs
  to be read, in both themes and with every accent.
* **Font**: Noto Sans Mono, regular and bold. The kernel and every program with
  a window carry the characters Western Europe writes with, at 16 pixels; the
  euro sign, dashes, quotation marks and a few more are drawn by hand
  (`crates/gfx/src/extra.rs`). The files in `/System/Fonts` have those of
  Central Europe, Turkish and the like as well, each at one of four sizes, 16,
  20, 24 and 32 pixels; whoever has to draw a character that is not built in
  reads the one for 16 pixels then. The largest is what a text is printed with;
  on the screen nothing uses the larger ones yet. What no file has either is
  shown as `?`; the text itself stays as it is, also when it is saved.

### Unsafe code

`unsafe` is confined to the modules that talk to the CPU or to memory the
compiler knows nothing about: `arch/` (ports, control registers, descriptor
tables, interrupt entry, the records of the processors, the page in which a
processor begins, the registers of the programs), `mm/` (page tables, the heap
with its large pieces and its cushion, the memory for a password, MMIO and DMA
windows, the pages that go to swap), memory that can be refused (`room.rs`), `boot/` (UEFI calls), the
task switch, the lock primitives, the space for the settings of a PCI device,
the framebuffer writes (`crates/gfx/src/screen.rs`, whose rows the kernel names
once), the RAM disk (copying to and from the memory of the
live image), the address spaces of programs (`mm/user.rs` and `mm/user/`: their
page tables, and the copies between a program's memory and the kernel's), the entry into
ring 3, what the programs in the ACPI tables read and write (`acpi/host.rs`),
the registers that these tables name (`acpi/registers.rs`), the firmware while
the system runs (`firmware.rs`: the calls, and `mm/firmware.rs`: the page
tables they run with), the report of a panic (`crash.rs`: the memory that is
there for it), the ports of the real-time clock, and the heap allocator in
`crates/kcore`. Each block has a `SAFETY` comment, and each module offers a
safe interface: drivers such as AHCI, NVMe, xHCI or PS/2 are written against
`MmioRegion`, `DmaBuffer` and `Port` and contain almost no `unsafe` themselves.
The whole of the USB code, hubs included, has one `unsafe` block, the one that
maps the registers of a controller; the rings, the contexts and the data it
shares with the controller lie in `DmaBuffer`s. `crates/bootui` has two, for
the question whether the firmware has a console and for the files it reads
through it, and the boot manager has two, one of which hands the kernel its
options. The network has two: the one that maps the registers of the adapter,
for all three drivers, and the read of the one byte by which the timer sees
that a frame waits. The sound has five, all of them in the file of its
controller: mapping the registers, the handler of the interrupt finding its own
device again, and a register of the bus for the chipsets of Intel and of AMD.
The interrupts of devices and the random numbers have none outside `arch/`.
Assembly appears in twelve files of the kernel: `arch/port.rs` (port input and
output), `arch/cpu.rs` (flags, control registers, model-specific registers,
CPUID, halting), `arch/gdt.rs` (loading the GDT and the task register),
`arch/percpu.rs` (reading the task register, which says which processor this
is), `arch/fpu.rs` (saving and loading the registers for floating-point numbers
and vectors), `arch/interrupts.rs` (the interrupt entry stubs, the gate of the
system calls, the way into ring 3, loading the IDT), `arch/gate.rs` (the
careful way into the kernel and out of it), `arch/trampoline.rs` (the first
instructions of a further processor), `arch/speculation.rs` (filling the return
buffer, emptying the buffers before a processor halts), `task/switch.rs` (the
task switch), `panic.rs` (capturing the registers for the report) and
`user/selftest.rs` (the small program the kernel tests user space with); and
one instruction, the barrier `lfence`, is in `crates/kcore/src/speculation.rs`.
An instruction that changes what the CPU does with memory or with interrupts,
or that starts a device (`cli`, `sti`, `hlt`, a load of CR0, CR3 or CR4,
`invlpg`, `wrmsr`, `out`), must not say `options(nomem)`: that would allow the
compiler to move reads and writes of memory across it. Only the functions that
read a register may say it. No run shows such a mistake reliably, so a test of
the build tool (`xtask/tests/barriers.rs`) reads the source of the kernel and
holds it against a list of both kinds. It also reads the careful way into the
kernel, in which nothing may lead on by a register or by memory: that is where
a processor would guess. The registry, the program manager, the loader, the
users with the rights and the passwords, and the Installer's part of the kernel
contain no `unsafe` at all.

The programs and the SDK are a different matter: a program is ordinary safe
Rust, and the SDK's `unsafe` is in the system call itself (one `int 0x80` in
`sdk/src/sys.rs`) and the functions around it, the allocator, the entry
point, the question what the processor can do, the functions for copying
memory that the compiler expects to find (`sdk/src/support.rs`), and the
beginning of a thread and the locks between threads (`sdk/src/thread.rs`,
`sdk/src/sync.rs`).

### Adding to the system

What the system is asked for most often to have one more of stands in a
list, and each entry of it in a file of its own or of its group. Whoever
adds one writes that file and a line; the list says in its head comment
what belongs there.

| One more | The file | The line | What notices a mistake |
|---|---|---|---|
| system call | its arguments and its number in `crates/abi/src/call.rs`; the answer in the file of its group in `kernel/src/user/syscall/`, as `call::NAME =>`; the function for programs in `sdk/src/` | in the table of `crates/abi/src/contract.rs`, under the next version; for the first call of a group also in `dispatch` (`syscall/mod.rs`) | `crates/abi/tests/frozen.rs`: a number used twice, a call that is in no table, one that was released and is not answered or stands in the file of another group |
| call that takes the path of a file, or changes something that is everybody's | the same; the path goes through `rights::with_files`, which hands over a judge: he turns it into the place on the disk, if the program may use that, and what is done there is done with his `files()`, as the user and not as the system. A change for everybody begins with `rights::administrator` (`kernel/src/rights.rs`) | a new kind of file that not everybody may see: its zone in `crates/guard/src/rules.rs` | the tests of `crates/guard`; `faults.app reach <path>`, which tries seventeen ways to a file, and the scenarios `s5-two-homes` and `s2-rights-users` |
| permission that a program can ask for | `Word` in `crates/permits/src/asks.rs`: its word, what it is to the user, its picture; and the rule that asks for it in `crates/guard/src/rules.rs` | in `WORDS` of the same file | the tests of the two crates; `cargo xtask words` for the sentences |
| kind of rule of the firewall | `crates/permits/src/reach.rs`: how it is written, and how precise it is | in the order of what is more precise, in the same file | the table of every pair of rules in `reach/tests.rs` |
| error, number, structure of the contract | `error.rs`, or the file of its area in `crates/abi/src/` | in the tables of `contract.rs`, the same way | the same tests |
| command of the prompt | `crates/shell/src/commands/<name>.rs` with a `Command`: name, arguments, a line for `help` and more lines for `help <name>`, the function that runs it | in `commands!` in `commands/mod.rs`, in one of its three lists (what does something by itself, what works on files and text, what belongs to the language), at the place where `help` is to list it | the test of the table (no name twice); `help_lists_every_command` in `crates/shell/tests/commands.rs`, which names them all |
| page of Settings | `settings/src/pages/<name>.rs` in `DuffOS Apps`, with a type that has the trait `Page` (`settings/src/page.rs`) | in `pages!` in `pages/mod.rs`, below the others, so that each keeps its row | the compiler; the scenarios that step through the pages |
| sign of the taskbar | a type with the trait `TraySign` (`kernel/src/gui/desktop/tray.rs`, where that of the network is): what it reads, its face (a picture or a few letters), its words, its click | in `signs()`, counted from the clock to the left. Who changes what the sign shows calls `desktop::signs_changed()` | the scenarios of the taskbar |
| setting of the system | a `Setting` in the file of its group in `crates/registry/src/system/`, and its field in `Settings` (`crates/kcore/src/settings.rs`) | in `SETTINGS` of that file; a new group also in `GROUPS` (`system/mod.rs`) | the test of the group, which has an example for each key |
| setting that each user has for himself | the same as any setting; a program writes it with `registry::settings_key` of the SDK, the kernel with `write_together` | its folder or its key in `PERSONAL` (`crates/registry/src/system/mod.rs`) | the tests beside it; `s5-two-homes` |
| setting that the start needs before there is a volume | the same as any setting, and its line in `StartSettings` (`crates/boot/src/settings.rs`), which has 512 bytes for all of them | none; `kernel/src/bootfile.rs` writes what is in there | the tests beside it; the scenarios `s2-start-settings` |
| setting of the network | `crates/registry/src/network.rs` | the same file | its tests |
| picture | `crates/gfx/src/icons.rs`: the name in `Icon`, its place in `ALL` and `NAMES` at the end, its drawing | the same file | its tests, and `crates/gfx/tests/frozen.rs`, because a program names a picture by number and by name |
| key of the keyboard that programs are told of | `Key` in `crates/kcore/src/keyboard/mod.rs`; its number in `crates/gfx/src/window.rs`, behind `KEY_SYSTEM` and not in `NAMED_KEYS`, because the number of the System key is the length of that table | `key_number` and `key_of` there | `crates/gfx/tests/frozen.rs` |
| layout of the keyboard | `crates/kcore/src/keyboard/layouts.rs`: its name, its sign and four drawings of the keyboard | the same file; its name for the user in `layout_title` (`crates/registry/src/system/keyboard.rs`) | the tests beside it: every character of ASCII can be typed, and every character has a picture in the font |
| kind of network adapter | for a driver that is there, the numbers of the adapter in its table in `crates/kcore/src/` (`e1000.rs`, `igb.rs`, `realtek.rs`), as `untried` until somebody has run it; for a new driver, a file in `kernel/src/drivers/` with a `Model` and an `Adapter` | for a new driver in `DRIVERS` (`kernel/src/net/adapter.rs`) | the tests of the table; the log says of an adapter that it was never tried |
| device that interrupts | its driver calls `irq::attach`, and is told by which way the interrupt comes, or that it has to look. Its handler may be called for the interrupt of another device on the same line, so it asks its own and says whether it was the one; a disk goes through `drivers/waiting.rs` | none | the scenarios `b-irq-...`; at the shutdown the log lists who had interrupts |
| device that only the tables of the firmware know | what it is to the system in `Role` (`crates/aml/src/power.rs`), by its ID, and an arm for that in `find` in `kernel/src/acpi/devices/mod.rs`; the driver then asks the device for its `resources`, switches it on with `power_on` and asks it with `dsm`, as `kernel/src/drivers/i2c/` does. To look for an ID by itself (`acpi::firmware::find`) is only in a test build | none | the scenarios `e-acpi-...` and `b-i2c-...` |
| device that plays | a driver with a type that has the trait `Output` (`kernel/src/audio/output.rs`): it begins, takes a step of 10 ms after the other, and says how far it is; what is wrong with it is a `Fault`, and the engine does the rest | in `start` in `kernel/src/audio/mod.rs`, where the devices are looked for; one that comes while the system runs is given to `audio::add`, and says itself when it is gone | the scenarios `a9-sound-...`, which listen to what was played |
| kind of USB device | a file in `kernel/src/drivers/usb/` with a `ClassDriver`, which looks at what a device says about itself and takes the interfaces it knows, and a `Function`, which is started and looked after | in `CLASSES` (`class.rs`) | the log says of every device what it is used for, or that no driver knows it |
| program of the system | its folder in `DuffOS Apps`, with a line in `programs.txt` | in `SYSTEM` (`crates/registry/src/programs.rs`), if it is in the Menu, opens files or is started by its name; one row more in the Menu moves the clicks of every scenario that uses the mouse there | the build, if its note says something else than that list; `p4-program-files`, which has all of them |
| library that programs share | a folder in `DuffOS Apps` like `tls/`: the macro `library!`, and a `build.rs` that names its table as the place where the file starts; the table in `crates/abi/src/libraries.rs`, whose functions take numbers and addresses only, and in which further ones are added at the end; the call of it in a module of the SDK, which has to do without the library if it is not there | in `programs.txt`, with the path `/System/Libraries/<id>.dlib`; the table in `crates/abi/src/contract.rs` | the build, which reads it as the system will; `crates/abi/tests/frozen.rs` |
| lock that is held while others are taken | where it is needed, with a name | its place in `RULES` (`kernel/src/sync/mod.rs`), and in the comment above it | every scenario: a test build stops at two locks that are taken in both orders |
| thing that is painted over the windows | a word in `What` of `kernel/src/gui/desktop/paint.rs`, with how far it reaches, what of that hides everything below it (nothing is always right, and only costs), and how it is drawn; its place among the others in `layers()` | the same file; whoever changes how it looks calls `add_damage` with where | `d8-painting-twice`, and every scenario with the feature `check-painting`: a picture that is not painted whole ends there |
| page of the guide of the first start | a file in `welcome/src/pages/` of `DuffOS Apps` with the trait `Page` | in `all()` of `pages/mod.rs` | the scenarios `i7-first-start...` |
| place for the clock, or the rules of a country | a line in `PLACES` (`crates/net/src/places.rs`), whose first name is what the registry keeps and never changes; the rules as a `Summer` in `summer.rs` | the length of the table | `crates/net/tests/summer.rs`, which holds every line against the changes in `changes.txt` |
| colour | a role in the list `roles!` of `crates/gfx/src/theme.rs`, with what it is for, its light and its dark colour | the same file | `crates/gfx/src/theme/tests.rs`: what is written on what, and how much contrast that needs; `crates/gfx/tests/palette.rs`: that what is drawn follows the theme |
| text the user reads | `tr`, `t!` or `tf!` of `crates/lang` around the English words, and a line in the files of `languages/` (see `languages/README.md`); a reason in an error of the file system is marked with `t!` where it is made | none | `cargo xtask words` lists what a language lacks; the test in `crates/fs/src/words.rs` finds a reason that is not marked |
| place in the kernel that keeps something whose size a program, a file or a disk has said | where it is needed, with `room::zeros`, `copy`, `list` or `text` (`kernel/src/room.rs`) in place of `vec!`, and an answer for when there is no memory | none | `crash memory refuse` in a test build: what is larger than 8 KiB and cannot be refused ends in a panic there; the scenario `k-memory-refused` |
| folder of the system that belongs to one version only | the folder below `/System`, with a `version.txt` | in `FOLDERS` (`crates/pack/src/versions.rs`); the installer, the kernel and the runner go by it | the tests of that crate, and `crates/setup/tests/setup/versions.rs`, which cut the power while versions change places |
| language | a folder in `languages/`, here and in `DuffOS Apps`, with a `language.txt`, which also names the layout of the keyboard that goes with it | none; for the texts that are shown before the desktop (`boot.txt`), one in `FILES` in `crates/bootui/src/words.rs` | the tests of the build tool, which read every file; `cargo xtask words` says if there is no such layout |
| ACPI table for a scenario | `tests/acpi/<name>.asl`, and what `cargo xtask acpi-tables` makes of it | none | `cargo xtask acpi-tables --check` |
| option or step of a scenario | a function in the file of its area in `xtask/src/script/`, and its description in the head comment | in the table `AREA` of that file | a test of the runner: a name twice, or one that is not described |

A call, an error or a structure that is new goes under the version after the
present one, and stays *planned* until that version is released: until
then it may still change, and no program may count on it. When the version
is released, `ABI_VERSION` is raised; the test then fails and writes the
text file of the new version into `target/tmp`, to be looked through and
put beside the older ones. What has not been built by then moves on to the
version after it first.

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
                        device registers (APIC, AHCI, NVMe, xHCI) and the
                        framebuffer are in here too, the framebuffer
                        write-combining. Kernel only: no page of it has
                        the user bit
0x0000_4000_0000_0000   the program that runs, in its own address space:
0x0000_4000_0040_0000     its image, somewhere from here to 0x4700_0000_0000
0x0000_4800_0000_0000     the libraries it has opened, each somewhere from here to
                          0x5000_0000_0000
0x0000_5000_0000_0000     memory it asks the system for, which begins up to 1 TiB
                          further
0x0000_7000_0000_0000     the end of its first stack, or up to 64 GiB below that:
                          256 KiB, mapped when the program starts, above an
                          unmapped page; the stacks of its other threads lie
                          below it, one every 4 MiB
0x0000_8000_0000_0000   (not an address)
0xFFFF_8000_0000_0000   kernel heap; 1 MiB at first, grows in steps of 1 MiB, to
                        64 GiB at most
0xFFFF_8010_0000_0000   the cushion of the heap: 1 MiB for small requests when
                        there is no more memory
0xFFFF_9000_0000_0000   task stacks; 128 KiB each, each above an unmapped
                        guard page
0xFFFF_9800_0000_0000   the memory a password is worked through in: 19 MiB, for
                        that moment only
0xFFFF_A000_0000_0000   large pieces of the kernel's memory, from 64 KiB on, each
                        with pages of its own and an unmapped one behind it
```

On a processor that is open to Meltdown this is what the kernel sees. While a
program runs, another table is loaded that has the program and, of all the
rest, seven pages that lead into the kernel and one for each further processor,
where they always are (`kernel/src/mm/split.rs`).

Physical memory:

* The frame allocator manages what the firmware reports as free conventional
  memory, with a bitmap of one bit per 4 KiB frame. Frames below 1 MiB are
  never handed out; one of them, the highest that is free, is where the
  further processors begin.
* Memory the firmware used for its boot services is left alone, not
  reclaimed. That costs about 50 MiB under OVMF and keeps the kernel clear
  of firmware bugs in that area.
* The disk image of a live system (54 MiB, of which 44 take memory at the start, see
  [The ISO image](#the-iso-image)) lies in memory the firmware set aside
  for the kernel at its request, in pieces of 1 MiB wherever the
  firmware had room. The frame allocator never hands that memory out; the
  RAM disk driver is its only user. For a piece that was empty that driver takes memory of the kernel, when
  something is written there.
* The memory of the firmware's runtime services can only be read. While
  DuffOS asks the firmware for something (a variable that says what the
  computer starts, or to turn it off when nothing else works), the processor
  has page tables of the firmware's own, in which its code runs and its data
  can be written.
* What the kernel asks for in one piece of 64 KiB or more (the pixels of a
  window, a file that a program writes in one go) has pages of its own, and they
  are free again in the moment it is given back. The heap, where everything
  smaller goes, keeps what it has grown by, and uses it again.
* The kernel image is about 6.1 MiB, the copy of the Command Prompt in it
  included. After boot on a machine with 512 MiB, about 458 MiB are free
  before the first program is started.
* A program's memory is page frames of its own: the parts of its file, its
  stacks, what it asks for (the SDK takes it in pieces of 256 KiB), and its
  page tables. All of it goes back to the frame allocator when the program has
  ended, but for its code and its constants while another run of it is there:
  those are in memory once for all of them. The Task Manager shows the count
  for each program, and a page that several have for one of them. The Desktop,
  which the system starts by itself, has about 1.2 MiB, a File Explorer and a
  Command Prompt about 3 MiB together. With QEMU's firmware DuffOS 0.6.0 needed
  76 MiB of memory for those three at work, at 1280x800. What comes after it needs
  as much, and with four processors 78 (see [Known
  limitations](#known-limitations)).

**When there is no more memory.** A sixteenth of it, and never less than 4 MiB,
is kept back for the kernel, and a program that asks for more than is left
before that is told so. On a computer with users the memory for one password is
kept back as well, so that one whose memory is full can be unlocked.

On a computer with [swap](#swap) pages of programs go to the disk before it comes
to that (`kernel/src/mm/swap.rs`, `crates/kcore/src/swap.rs`): the task `swap` goes
round over the programs like the hand of a clock, takes the mark from each page
that was used since the last round, and moves out those that have none, sixteen
with one request. Code, constants, libraries and memory that programs share stay,
and so do 256 KiB of each program. Whoever asks for memory and finds none has pages
of his own moved out, waits for the task as long as it gets on, and is refused
after that. A page comes back by a page fault, or because the kernel wants it for a
call, with up to seven that went together with it. A disk that cannot write ends
the moving out until the next start and costs nothing; one that cannot read a page
back costs the program it belongs to. The kernel itself waits for no disk: it has
what is kept back for it, and the memory keeper.

If the kernel needs memory itself and finds none, this happens in turn:

1. A request of more than 8 KiB can be refused: whoever made it has words for
   that, and what a program had asked for ends as an error in that program. One
   of 64 KiB or more is refused already if it would leave the kernel less than
   half of what is kept back.
2. A small one is met from the cushion, which nobody else gets anything of.
3. If that is empty, whoever can wait does so, for up to five seconds, until
   the memory keeper has made room. It looks ten times a second whether the
   kernel still has half of what is kept back for it, and if not, ends one
   program after the other: first one that is ending anyway, then those that
   are not of the system before those that are, those without unsaved work
   before those with some, those behind before the one in front, the one first
   whose end gives back the most (what another run of it still uses does not
   come back) for what is lost on the disk. While pages are on their way to the disk
   and will be enough it waits for them, 12 seconds at the most, before it ends anybody.
   Whoever wants 64 KiB or more in one piece has to leave a little more than that half. It takes the memory of the program away before the program is
   over, so that it does not have to wait for anybody who may be waiting for
   memory himself.
4. Only then, or where nobody can wait and the cushion is empty, is it a panic,
   as it always was before.

The log says what happened:

```
[ WARN ] Memory — 1.9 MiB are left; ending Faults (program 10), which has 17.8 MiB
[  OK  ] Stopped Faults (program 10, 2 threads; it was ended from outside; 18320 KiB given back)
```

The kernel is built without floating-point and vector instructions. A task
switch saves the callee-saved general purpose registers and, for a task that
runs a program, the registers for floating-point numbers and vectors (832
bytes with AVX, up to 2688 with AVX-512; each such task has a page of memory
for them), and the base of the segment FS, by which a thread finds what is its
own. Most programs are built without such instructions, too, and
calculate with `f64` all the same, by functions that do it in whole numbers.
One that has the word `float` in `programs.txt` is built for the registers,
and gets a sine, a square root and the like from `duffos_sdk::float::math`.
What the processor has beyond SSE2 is asked with `duffos_sdk::cpu::has`.

## Boot sequence

The firmware loads `\EFI\BOOT\BOOTX64.EFI` from the EFI system partition of
the disk, or from the boot volume of the ISO image. That file is the kernel.
(On a disk that DuffOS is installed on it is the boot manager, which then starts
the kernel; see [Starting an installed system](#starting-an-installed-system).)
`kernel/src/main.rs` is the list of the phases below, and `kernel/src/start/`
has what they do (USB, the registry, the network and the installer have it
in files of their own). In order, each step with its own log line:

1. **Serial port**: COM1 is set up first, so that everything after it can
   be logged.
2. **Firmware handoff**: firmware vendor and version; where the kernel image
   was loaded; whether Secure Boot is on; the options this start was given (see
   below); the size of the screen that was chosen in Settings and how many
   processors are to be used, from `\DUFFOS\SETTINGS.TXT`; what this start was
   asked for by the one before it, if there is no boot manager, which is taken
   out of `\DUFFOS\NEXT.TXT` first; the choices of this start, if somebody
   holds F8 down, has asked for them before the restart, or the options say so
   (see [Safe mode](#safe-mode)); the framebuffer from the Graphics Output
   Protocol, switched to the size that was chosen or that suits the screen,
   with a line that says why it is this size and one that says how many sizes
   there are to choose from; the boot console on that framebuffer; the ACPI
   root pointer; the live image, read from the boot volume if it carries one;
   random numbers of the firmware, if it has any; then `ExitBootServices` and
   the final memory map.
3. **CPU**: vendor, model, the features the kernel cares about; GDT and TSS
   with separate stacks for double faults, NMIs and machine checks; the
   record of the processor, which holds what each has of its own; IDT
   with all 256 vectors; exception handlers, tested with a breakpoint.
4. **Memory**: the kernel's own image sections; the physical memory manager;
   new page tables and the switch to them; a test that the CPU forgets where
   an address led when it is mapped anew (the same addresses are mapped
   twice, to other memory the second time, once with few pages and once with
   many; if it fails, the start ends here); the heap, tested by allocating,
   growing and freeing; large pieces with pages of their own, tested by whether
   all of it comes back; the page tables that the services of the firmware run
   with; and then, because it takes a heap to say it, which disk the system
   was started from.
5. **Platform**: ACPI tables (one line each), MADT, FADT, the soft-off
   state; legacy PICs masked; local APIC and I/O APIC; interrupt routing;
   timer calibration; the 100 Hz tick, with a check that ticks arrive; the
   real-time clock.
6. **Scheduler**: started and tested (a busy task must be preempted); then
   what needs tasks to be tested: the locks, the levels (who is woken goes
   before those of lower ones, and nobody waits for ever), the log, the
   interrupt with which one processor asks another to forget a page, the
   interrupts of devices. After that the **random numbers**, with what they
   are made from.
7. **User space**: the segments of ring 3; the gate of the system calls; the
   guards of the CPU (the kernel can neither run nor touch a program's memory
   by accident, and a program cannot ask where the kernel's tables are); the
   guards against processors that guess, with what they leave open, and a line
   that says so if programs run without the kernel in their page tables; the
   registers for floating-point numbers and vectors; the address spaces; the
   threads; the loader; then the test: six runs of a small program that the
   kernel carries, with the frames counted before and after, and a line that
   says what a system call costs.
8. **The other processors**: all of them are started, and tested (a task
   runs on each; what they add up together behind a lock is right; a page
   that changes is seen by all). One that does not answer has a `[ WARN ]`
   line. A computer with one processor has no line here, and in safe mode the
   line says that the others are not started.
9. **PCI**: every device, one line each; then the **tables of the firmware**:
   how much they describe, what in them did not work, and that their devices
   were started; and the embedded controller of a laptop, if there is one.
10. **USB**: every xHCI controller is taken over, reset and started (a line
    with its version, ports and device slots, and one that says how it
    interrupts); every port with a device, with the name, the vendor and
    product IDs and the speed of the device and what it will be used as; the
    hubs, and then the devices behind them; then a line with the totals. A
    machine without such a controller gets one line that says so.
11. **Storage**: the RAM disk of a live system, if there is a live image;
    the AHCI controllers, every port with a device, the SATA disks; the NVMe
    controllers and their disks; the USB disks.
12. **File system**: the partition table of every disk, every partition; which of
    the partitions named `DuffOS` is the root, and why; if it is encrypted, the
    keyboard and the mouse are started here already (step 17) and the password is
    asked for, in a panel that stands alone on the screen; its mount; a check and
    repair if the volume was not unmounted cleanly or if somebody has asked for one,
    and what was put in order (what is said of a DuffFS volume is under
    [DuffFS](#dufffs)); whether files have owners on it; the file system service,
    and the task that writes the volume out while the system runs; the users, or
    that there are none, and what a power cut has left undone of a change to them;
    the folders `Home`, `Home/Documents` and `Home/Pictures`, which are made if a
    volume lacks them, and likewise the folder of the desktop, with the seven icons
    of a new desktop in it, and the folder of the Recycle Bin, which a volume
    written by 0.4 does not have (a line for each that was made; a desktop the user
    has emptied stays empty; on a computer with users all of these are looked at
    when somebody signs in); the log on the disk; the place for the report of a
    panic, and what the last start may have left there; on a disk with the boot
    manager, whether this is the first start of a new version, and the programs,
    libraries, texts and fonts of the version that runs, which are put into their
    place if another one ran last; whether the variables of the firmware may be
    used; the registry, with the number of branches and values it found in
    `/System/Registry` (a settings file of 0.3 is taken over into it, and what a
    change that was cut short left behind is cleared); then whether the settings
    that the start has gone by are those of the registry, with a line that has all
    four of them; what the next start can be asked for on this computer, and what is
    left of a wish that was not done; then an installation that was cut off is
    undone, if its journal is there; on a computer with users that waits until
    somebody signs in; and swap, with how large the partition is and how much a
    program may have now, or why there is none. (On a computer whose processor and
    firmware have no generator of random numbers, the seed of the last run is read
    before the registry, and another one put in its place.) No other volume is
    opened, and no line speaks of any.
13. **Network**: every adapter there is a driver for, with its address on
    the cable; the one that is used started, with the way it interrupts; the
    stack and its task, with the name of the computer and where the address
    comes from; then, each as far as it comes within a few seconds, the
    cable, the address and the time (see [The network](#the-network)).
    Without an adapter this step is one line, and so it is in safe mode.
14. **Sound**: every controller for it, what each codec behind it has, and by
    which way the sound gets there; then what is used, and how loud it is.
    Without one this step is one line, and so it is in safe mode.
15. **The battery, the temperatures and the brightness**, a line for each that
    the tables of the firmware have, or one that says that there is no battery;
    in safe mode there is none. When the desktop is there, a line says how the
    processors rest, by what their speed is set, and whether the clock ticks while
    nobody works (`Started processor power management`).
16. **Who and in what language**: who is signed in, if there is one user without
    a password, or that nobody is yet; the languages, with the one in use. Both
    are known before anything can be plugged in that the user is told about.
17. **Input**: the USB keyboards, mice, tablets and touchpads, and the USB task that
    watches the ports from here on; what the tables of the firmware have on an I2C
    bus, which a task of its own looks for, so that its lines can come later; the
    PS/2 controller, its keyboard, its mouse; the input queue. An adapter for
    Bluetooth, if there is one, says that it was started when it has answered. If
    there is no keyboard, the line that says so says as well whether one can still
    come, over I2C or by Bluetooth.
18. **Desktop**, part by part: the pictures of the icons are drawn; the
    clipboard; the program manager, with the programs it knows; a line that
    says that no program is opened; the window manager; the taskbar; the
    notifications; the guard, which will ask for passwords and permissions; the
    Desktop, the program that draws the icons into the background, with the
    line of its file and that of its window, which has the number 0; then the
    desktop takes the screen over from the boot console. (On a computer with
    users who have passwords the panel that asks for them stands there instead,
    and the Desktop is started when somebody is in. On a system that was just
    installed the guide of [the first start](#the-first-start) opens in the place
    of the Desktop, which is started when the guide has ended. On a machine without a
    volume there is no file to start anything from: the Command Prompt that the
    kernel carries is opened instead, and the desktop has no icons.)
19. **The memory keeper**, with how little memory has to be left before it ends
    a program. Before that a start with too little memory says so and goes
    without.
20. **The events of the firmware**: from here on the power button counts. The
    line says which buttons are among the events, and for how many others the
    tables have a method.

**The options of a start** come from what the entry of the firmware hands to
the kernel, if that begins with the word `duffos`, or else from the file
`\DUFFOS\OPTIONS.TXT` on the volume the kernel was started from (the EFI
partition of a disk or a stick). What was asked of this one start beforehand
(see [The next start](#the-next-start)) counts in the place of what the file
says about safe mode and the choices. The file is one line with words that have
a space between them, and large and small letters are the same in it.
`root=<GUID>` names the partition that is to be the root, by the unique number
its partition table gives it. It has to be one with the name `DuffOS`; if none
of those has that number, the log warns and another one is used. `safe` makes
it a start in [safe mode](#safe-mode), and `choices` has the kernel show the
list of the choices without a key being held. `acpi=off` leaves the programs in
the tables of the firmware out, for a computer on which one of them does harm.
The word `recovery` is safe mode with [Recovery](#recovery) in place of the icons,
and `check` has the volume of the system looked through before it is used. The boot manager has four words of its
own: `manager` says that it was the one, `trial=<version>` that this is the
first start of a new version, and which one was there before,
`refused=<version>` that a newer one did not get to the desktop, and
`by=<version>` of which version the boot manager is. The log has a line with
the words that were understood, and none if there are none; any other word is
passed over. What is chosen from the list counts instead of what the file says
about the same thing.

```
[ INFO ] Options of this start: duffos root=D0FF05DA-5C02-4D1F-8103-445546464F53 (from \DUFFOS\OPTIONS.TXT)
```

**Secure Boot**: a kernel that nobody has signed, or somebody whom this
firmware does not know, is not started while Secure Boot is on, and what the
user sees is the firmware's own message. Where it does start, the log says how
things stand: that this firmware does not offer Secure Boot, that it is off,
that it is off and the firmware waits for keys (*setup mode*), or that it is on
and the signature of this kernel was accepted (see
[docs/SECURE-BOOT.md](docs/SECURE-BOOT.md)). The kernel checks no signature
itself.

The parts of a boot log that belong to the screen, to the page tables, to
user space and to the desktop, on a system whose settings were never
changed:

```
[ INFO ] Secure Boot is not offered by this firmware
[ INFO ] No settings are stored yet; the size of the screen is up to the system
[  OK  ] Configured GOP framebuffer (1280x800, 32 bpp BGRX, 30 modes offered)
[ INFO ] Screen size 1280x800: the largest size offered up to 1280x800 (the firmware passes on no EDID of the screen)
[ INFO ] 30 screen sizes can be chosen in Settings for the next start, from 640x480 to 2560x1600
...
[ INFO ] Framebuffer is mapped write-combining
[  OK  ] Verified page tables (addresses that are mapped anew lead to their new memory)
[  OK  ] Initialized kernel heap (1024 KiB at 0xffff800000000000)
[  OK  ] Verified kernel heap (allocate, grow to 3072 KiB, release)
[  OK  ] Verified large pieces of memory (pages of their own from 64 KiB on at 0xffffa00000000000, which come back)
[  OK  ] Built page tables for the services of the firmware (8 tables; 932 KiB of code, 2416 KiB of data, 4096 KiB of device memory)
...
[ INFO ] Started from partition 1 of a SATA disk on AHCI port 0
...
[  OK  ] Started scheduler (5 levels, 10 ms time slice, up to 128 tasks)
[  OK  ] Verified task switching (209 switches in 80 ms; the timer preempts a busy task)
[  OK  ] Verified locks (each knows its holder; a task waits for a mutex that another one holds)
[  OK  ] Verified levels (a task that is woken goes before those of lower ones, and lends its own to whom it waits for; the lowest has its turn)
[ INFO ] This line was written by a task while another one had the serial port and the screen
[  OK  ] Verified the log (a task that writes a line waits for nobody; whoever shows lines shows that one too)
[  OK  ] Verified interrupts between processors (this one asked itself to forget 2 pages that had changed)
[  OK  ] Verified interrupts of devices (one for two of them reached both, and a task that waited for it went on; 48 vectors)
[  OK  ] Started random numbers (seeded by the processor (RDSEED) and timing)
[  OK  ] Made the segments of the programs usable (ring 3 code and data in the GDT; the TSS names the kernel stack of the running task)
[  OK  ] Opened the system call gate (interrupt 0x80, the only one a program may raise; contract version 1)
[  OK  ] Shielded the kernel from programs (execution prevention on, access prevention on, hiding of its tables on)
[  OK  ] Guarded against speculation (Meltdown: not affected; branches: a filled return buffer; buffers: not affected)
[ INFO ] Left open to speculation: bounds (the processor needs to be told that `lfence` waits, and does not take it)
[ INFO ] Left open to speculation: branches in the kernel (the processor offers no IBRS; newer firmware may bring it)
[ INFO ] Left open to speculation: branches of another program (the processor offers no IBPB; newer firmware may bring it)
[  OK  ] Enabled the floating-point and vector registers for programs (x87, SSE, AVX; 832 bytes for each thread, saved with xsaveopt)
[  OK  ] Started user space (an address space for each program, 4-level tables; up to 16 programs, 127.5 MiB each at most, 31.8 MiB kept back for the kernel)
[  OK  ] Started threads of programs (up to 32 in each, 104 in all; 128 KiB of stack in the kernel for each)
[  OK  ] Started program loader (ELF64 for x86_64 with a DuffOS note, at a random address)
[  OK  ] Started sharing the code of programs (what never changes in one that runs twice is in memory once)
...
[  OK  ] Verified user space (6 test programs in 330 ms: system calls from ring 3, bad pointers and unknown calls refused, two copies with memory and threads of their own, a write to kernel memory contained, an endless loop ended from outside)
[ INFO ] A system call takes about 1765 ns (4662 clock cycles, the average of 20000 calls)
...
[  OK  ] Started 3 further processors (4 in use, APIC IDs 0, 1, 2, 3; 335 ms)
[  OK  ] Verified the processors (a task on each, 1000 locked additions each, a changed page seen by all)
...
[  OK  ] Loaded the ACPI namespace (DSDT: 275 objects, 38 devices; 80 KiB, 28 ms)
[  OK  ] Started the devices of the firmware (1 _INI method, 0 _REG methods; interrupts go to the I/O APIC; 12 ms)
...
[  OK  ] Routed the interrupt of the AHCI controller at 00:1f.2 (MSI, vector 0x50)
[  OK  ] Detected SATA disk on AHCI port 0 as disk 0 (QEMU HARDDISK, 128.0 MiB, 262144 sectors)
...
[  OK  ] The system was started from disk 0; its volume is used
[  OK  ] Mounted DuffFS volume "DUFFOS" as / (disk 0, partition 2; 82.2 MiB total, 44.3 MiB free, 4096-byte blocks)
[  OK  ] Started rights of files on / (each has an owner, and says what the others may do)
...
[  OK  ] Started background sync of / (2 s after a change; marked clean after 30 s without one)
[  OK  ] Loaded users (none: this computer is used without accounts)
[  OK  ] Home folders are in place (/Home, /Home/Documents, /Home/Pictures; 0 of them new)
[  OK  ] Started log on disk (/System/Logs/log.txt)
[  OK  ] Made room on the disk for the report of a panic (/System/Logs/failure.raw, 64 KiB from sector 119794 of disk 0)
[  OK  ] Started access to the variables of the firmware (none is read before a program asks)
[  OK  ] Started registry (nothing is stored yet; the defaults are in use)
[  OK  ] Settings for the start: as in the registry (screen automatic, all processors, language en, keyboard us)
[ INFO ] What the next start does: it can be asked for safe, recovery, choices, firmware, check
[ INFO ] No swap: no disk has a partition for it
...
[ INFO ] No battery found; the computer runs from its plug
...
[  OK  ] Started languages (English)
[  OK  ] Drew the icons of the desktop (202 pictures of 16 and 20 pixels)
[  OK  ] Started clipboard (empty)
[  OK  ] Started program manager (Notepad, File Explorer, Command Prompt, Calculator, Player, Camera, Settings, Task Manager, Registry Editor, Disks, Backup, Install DuffOS, Programs and Updates; up to 12 windows)
[ INFO ] No program is opened at the start; the Menu and the icons of the desktop open them
[  OK  ] Started window manager (no window is open; 1280x756 pixels for windows)
[  OK  ] Started taskbar (list of programs, no button for a window yet, one button for all windows of a program, sign of the network, clock)
[  OK  ] Started notifications (50 are kept)
[  OK  ] Started guard (asks for passwords and permissions; up to 8 questions wait)
[  OK  ] Started Desktop (program 7, /System/Apps/desktop.app, a program of the system; 732 KiB in 4 parts and a stack of 256 KiB)
[  OK  ] Started desktop icons (window 0)
[  OK  ] Started desktop (1280x800, no window is open)
[  OK  ] Started memory keeper (if less than 15.9 MiB are left, it ends a program)
[  OK  ] Started ACPI events (interrupt 9 on interrupt line 9; the power button; 2 events of the firmware have a method)
```

(All four processors were emulated in this run, on a computer that did other
work as well: hence the nanoseconds. What an emulated processor lacks against
speculation, a real one mostly has. The lines about the levels, the firmware,
its tables and its events, the memory, the battery, the guard, the users, the
volume, swap, the programs, the next start and the report of a panic, and the
sizes, are from later runs.)

Where there is a partition for swap the line is this one:

```
[  OK  ] Started swap (256.0 MiB, partition 3 of disk 0; a program may have up to 87.5 MiB from here on)
```

This is what the log says about sound in QEMU, with a controller for Intel HD
Audio and one codec; the codec of a real computer has a line for each
loudspeaker and each socket:

```
[  OK  ] Detected sound controller at 00:02.0 (Intel HD Audio 1.0, 8086:2668, 4 output and 4 input streams)
[  OK  ] Routed the interrupt of the sound controller at 00:02.0 (MSI, vector 0x51)
[ INFO ] Codec 0 at 00:02.0 is 1af4:0022: Line output (socket that cannot tell what is in it), Line input (socket that cannot tell what is in it)
[ INFO ] Codec 0 at 00:02.0 has 4 nodes, revision 0x100101, in the computer 1af4:0022; its pins: 0x03 00004010, 0x05 00805020
[ INFO ] Line output: converter 0x02, pin 0x03; volume at node 0x02 in 74 steps of 1.00 dB
[  OK  ] Started sound (Line output of Intel HD Audio, 48000 Hz, 16 bits; volume 60 % by the device; 30 ms ahead)
```

This is what it says about a laptop, here one that is made up of tables for the
tests. The first four lines come before the desktop, the others when the plug is
pulled and the battery is used up:

```
[  OK  ] Found battery BAT0 (TESTBAT by DUFFOS, 51.3 Wh of 57.0 Wh when new, 123 charges; at 100 %)
[ INFO ] The computer is plugged in (its battery is at 100 %)
[  OK  ] Found thermal zone THM0 (40.0 degrees; critical at 100.0)
[  OK  ] Found the brightness of the screen (\_SB.PCI0.GFX0.LCD0: 6 levels; at 80 %)
...
[ INFO ] The computer runs on its battery (87 %)
[ WARN ] The battery is at 10 %
[ WARN ] The battery is at 5 %: it is almost empty
[ WARN ] The battery is at 3 %: the computer is shut down
```

And this about a processor of 2013 that QEMU plays (`--cpu Haswell`), which
reads for a program what its page tables forbid:

```
[  OK  ] Guarded against speculation (Meltdown: separate page tables; bounds: lfence; branches: a filled return buffer)
[ INFO ] Programs run without the kernel in their page tables, but for 7 pages that lead into it (and one for each further processor)
```

This is what a computer with two users says instead of the line that there are
none, and when one of them has signed in. The log goes on while the panel
waits:

```
[  OK  ] Loaded users (2 users, 1 administrator)
...
[ INFO ] Nobody is signed in yet; no program is started before
...
[ WARN ] Signing in — wrong password for Anna (1 in a row)
[  OK  ] Signed in Anna (administrator; home /Users/anna)
```

("Drew the icons" is the kernel's line for the small pictures it uses
itself, in the taskbar, the menus and the title bars. The large ones on
the desktop are drawn by the Desktop, when it first shows each.)

The first start on a volume that 0.4 wrote has two lines more, once:

```
[  OK  ] Made the folder of the Recycle Bin (/System/Recycle)
[  OK  ] Made the folder of the desktop (/Home/Desktop, with the 7 icons of a new desktop: Computer, Home, Documents, Notepad, Command Prompt, Settings, Recycle Bin)
```

After a size was chosen in Settings, the first lines read:

```
[  OK  ] Read the screen size chosen in Settings (1024x768, from \DUFFOS\SETTINGS.TXT)
[  OK  ] Configured GOP framebuffer (1024x768, 32 bpp BGRX, 30 modes offered)
[ INFO ] Screen size 1024x768: chosen in Settings (the firmware passes on no EDID of the screen)
```

A system that was just installed says before its desktop comes:

```
[ INFO ] DuffOS was installed on this computer, and has something to ask: the guide opens before the desktop does
```

The log goes on while the system runs. Every program that is started or has
ended gets its lines (`Started notepad (window 3, opening
/Home/Documents/Welcome.txt)`, `Stopped Hello (program 10; it ended with code
0; 624 KiB given back)`), and so does one that could not be started, with the
reason. A change to the registry outside the programs' own branches is a line
(`Changed registry (system/desktop/colour = Sage; saved to
/System/Registry/system.txt)`), and so is a change of the Menu (`Changed the
programs of the Menu (Notepad, File Explorer, Command Prompt, Calculator,
Player, Camera, Settings, Task Manager, Registry Editor, Disks, Backup, Install
DuffOS, Programs and Updates, Clock)`), an
installation (`Installed Clock 2.2.0 in /Apps/Clock (from
/samples/clock-2.2.0.duff)`), a removal (`Uninstalled Clock 2.3.0
(/Apps/Clock)`), a program that was ended from the Task Manager, and one that
the system ended for what it did:

```
[ WARN ] Ended Faults (program 9) — it tried to read from 0xffff800000000000, which is memory of the kernel (page fault at instruction 0x43b6328eb7e7 (+0x107e7))
```

The number behind the plus is the address in the file of the program, which its
developer can look up; the one before it is another one each time.

`dmesg` shows them all.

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
[  OK  ] Routed the interrupt of the USB controller at 00:02.0 (MSI-X, vector 0x50)
[  OK  ] Detected USB device on port 1: QEMU USB HARDDRIVE [46f4:0001], SuperSpeed, mass storage
[  OK  ] Detected USB device on port 6: QEMU USB Keyboard [0627:0001], full-speed, keyboard
[  OK  ] Detected USB device on port 7: QEMU USB Mouse [0627:0001], full-speed, mouse
[  OK  ] Enumerated USB devices (3 connected, 3 in use, 8 ports)
[  OK  ] Detected USB disk on port 1 as disk 0 (QEMU QEMU HARDDISK, 1024.0 MiB, 2097152 sectors)
[  OK  ] Started storage driver (USB, 1 disk)
[  OK  ] Started USB keyboard driver for the device on port 6 (boot protocol, US layout)
[  OK  ] Started USB mouse driver for the device on port 7 (report protocol, 5 buttons, wheel)
[  OK  ] Started USB task (watches the ports for devices that are plugged in or removed)
[ INFO ] No PS/2 controller found; keyboard and mouse have to be USB devices
```

A port is named by its number at the controller, which is not always the
number printed next to a socket: a USB 3 socket is two ports to the
controller, one for SuperSpeed devices and one for all others. With more
than one controller the names become `0.3` and `1.3`: the first number
counts the controllers in the order of the PCI scan, from zero.

A stick that is plugged in while the system runs has these lines, the last two
when it is taken out in order:

```
[  OK  ] Detected USB device on port 2: QEMU USB HARDDRIVE [46f4:0001], SuperSpeed, mass storage
[  OK  ] Detected USB disk on port 2 as disk 1 (QEMU QEMU HARDDISK, 64.0 MiB, 131072 sectors)
[ INFO ] Disk 1: revision 2.5+, fixed medium
[  OK  ] Opened FAT32 volume "STICK" as /Volumes/STICK (disk 1, partition 1; 61.0 MiB total, 60.9 MiB free, 512-byte clusters)
...
[  OK  ] Closed /Volumes/STICK (volume marked clean)
[  OK  ] Disk 1 can be taken out (write cache flushed, stopped)
```

A camera has a line when it is found, and one whenever a program opens it or
lets go of it (these are from the camera that the build tool plays):

```
[  OK  ] Found a camera on USB port 5: Lab Camera [1209:0020], full-speed
[ INFO ] Camera (program 10) has opened the camera on USB port 5: Lab Camera [1209:0020]
[ INFO ] Camera (program 10) has let go of the camera on USB port 5
```

An encrypted disk has these lines before the one that says that the volume is mounted.
They say what has opened it, and never whose password it was:

```
[ INFO ] The disk is encrypted; waiting for its password
[ WARN ] Unlocking the disk — wrong password (1 in a row)
[  OK  ] Opened encrypted partition 2 of disk 0 (AES-256-XTS, pieces of 4096 bytes)
[  OK  ] Unlocked the disk (AES-256-XTS; password)
```

A touchpad, on USB and on the I2C bus of a laptop, says what it can do, and the
controller it hangs on how it is asked (the first of these is played by the build
tool, the other two by the kernel of a test):

```
[  OK  ] Started touchpad driver for the device on port 5 (5 fingers, 105 x 65 mm, one button)
...
[  OK  ] Initialized I2C controller at 0xfd6c0000 (DesignWare, 400 kHz, interrupts by line 5)
[  OK  ] Started touchpad driver for TEST0670 on I2C (3 fingers, 102 x 70 mm, one button, read 100 times a second)
```

With an adapter for Bluetooth there are lines for the adapter, for a device that was
paired, and for one that is turned away. What the devices send is in none of them
(these are from the adapter that the build tool plays):

```
[  OK  ] Started Bluetooth adapter on port 5 (Bluetooth 4.0, address 00:1A:7D:DA:71:13)
[  OK  ] Paired Bluetooth keyboard Lab Keyboard (34:88:5D:00:00:01)
[  OK  ] Connected Bluetooth keyboard Lab Keyboard (34:88:5D:00:00:01)
```

What Backup has done is said with numbers, and never with the name of a file:

```
[ INFO ] Backing up 17 files, 58 KB
[  OK  ] Backed up 17 files in 590 ms: 0 were known, 5 KB are new; 0 were being changed, 0 could not be read; 0 old backups removed
```

A hub adds lines of its own, and the ports behind it have its number in
front of theirs. This is a machine whose disk is on the third port of a hub:

```
[  OK  ] Detected USB device on port 5: QEMU USB Hub [0409:55aa], full-speed, hub
[  OK  ] Started USB hub on port 5 (8 ports, tier 1)
[  OK  ] Detected USB device on port 5-1: QEMU USB Keyboard [0627:0001], full-speed, keyboard
[  OK  ] Detected USB device on port 5-2: QEMU USB Mouse [0627:0001], full-speed, mouse
[  OK  ] Detected USB device on port 5-3: QEMU USB HARDDRIVE [46f4:0001], full-speed, mass storage
[  OK  ] Detected USB device on port 5-4: QEMU USB HARDDRIVE [46f4:0001], full-speed, mass storage
[  OK  ] Enumerated USB devices (5 connected, 5 in use, 8 ports, 1 hub)
[  OK  ] Detected USB disk on port 5-3 as disk 0 (QEMU QEMU HARDDISK, 512.0 MiB, 1048576 sectors)
```

## Shutdown sequence

"Shut down" and "Restart" in the menu of the taskbar, `shutdown` and `reboot`
at the command prompt, and the power button of the computer, ask the kernel
task to shut down; a battery that is nearly empty and too much heat do it
without anybody. It undoes the boot in reverse, with a log line per step:

1. every program that holds work that is not saved is brought to the front and
   asks what to do with it: *Save*, *Don't save* or *Cancel*. *Cancel* calls
   the shutdown off, with a line that says so, and the desktop goes on as if
   nothing had been asked. Of a program with several windows each one with such
   work is asked, its main window last; while it shows a question in one of
   them, that one is brought to the front and the shutdown waits for the
   answer. (Behind the lock nobody can be asked, so the shutdown is called off
   if there is such work.) Where the power is about to go, at 1 % of the
   battery or after a minute of too much heat, nobody is asked, a question that
   is open is ended, and a restart becomes a power-off;
2. the programs are told to end, the one started last first, and are waited for
   (10 seconds at most; one that does not react is ended, with a `[ WARN ]`
   line), the Desktop last of them; then the program manager, user space (which
   ends the programs without a window that still run), the clipboard (with what
   it held), the guard, the notifications (with how many were shown), the
   taskbar, the window manager, the desktop, the languages, the registry (with
   the number of changes since boot) and the users (who is signed in, is signed
   out) stop, and the text console takes the screen back, showing the whole
   log, traced as before; swap, with how much went to the disk and came back; on a
   disk with the boot manager the start is written
   down as a good one, if it was shorter than the ten seconds after which that
   happens by itself; if something was asked of the next start, a line says
   what;
3. the network, on a machine that has one: the sockets that are still open are
   closed and the other sides told, the task of the stack ends (the line says
   how many frames were sent and received), and the adapter is reset, so that
   it writes no more into memory; the sound, which fades out, with how long
   something was played; the random numbers, which write a seed for the next
   start on a computer that has no generator; Bluetooth, which says good-bye to
   the devices, with how many there were;
4. input: the queue, the USB and PS/2 keyboard and mouse drivers, the touchpads,
   the PS/2 controller's interrupts; the controllers of the I2C buses, with how many
   transfers each has made;
5. the log on the disk, which is written for the last time; the variables of the
   firmware, with how often they were read and changed; the other volumes that are
   open, all at once, which may take 30 seconds together: one whose disk does not
   answer has a `[FAILED]` line and keeps nobody waiting longer; the file system
   service, and with it the syncs in the background, with how many there were;
   cached data is written; the volume is unmounted and marked clean; the place for the
   report of a panic; the key of an encrypted disk, which is forgotten;
6. the disks: write cache flushed, and before a power-off a SATA disk is put
   on standby, an NVMe disk is told that the power will go, and a USB disk
   that it will not be used any more (for the RAM disk of a live system
   there is nothing to do, and the line says that its contents are not
   kept); the storage driver;
7. USB: the USB task ends, then the hubs, and every controller is stopped, so
   that it does not go on writing into memory that whatever runs next (after a
   restart, the firmware) uses for something else; then the events of the
   firmware, with how many there were (one of its methods that still runs is
   waited for, two seconds at most), and how often the battery and the
   temperatures were asked for, which is once where there are none; before a
   power-off the tables of the firmware are asked how the chipset is switched
   off, and told that it will be; the embedded controller;
8. the memory keeper, with how many programs it had to end; the further
   processors, which are halted; the scheduler, the timer, the
   interrupts of the devices that had one, with how many each had, all
   interrupt lines;
9. power-off or restart.

A shutdown log, here with a File Explorer and a Command Prompt open, in
which `shutdown` was typed, on a computer with a SATA disk, a PS/2 keyboard
and no network. (A Notepad whose text is not saved comes first with a line
of its own, `Notepad (window 2) holds unsaved work; asking the user what to
do with it`, and the shutdown waits for the answer.)

```
[ INFO ] Power-off requested; shutting down
[  OK  ] Stopped Command Prompt (program 8; it ended with code 0; 856 KiB given back)
[  OK  ] Stopped command prompt (window 2)
[  OK  ] Stopped File Explorer (program 7; it ended with code 0; 1176 KiB given back)
[  OK  ] Stopped file explorer (window 1)
[  OK  ] Stopped Desktop (program 9; it ended with code 0; 1096 KiB given back)
[  OK  ] Stopped desktop icons (window 0)
[  OK  ] Stopped program manager (3 programs were started since boot)
[  OK  ] Stopped user space (3 programs were started since boot, 0 still ran and were ended)
[  OK  ] Stopped sharing the code of programs (0 of them found 0 KiB of theirs in memory)
[  OK  ] Stopped clipboard (it was empty)
[  OK  ] Stopped guard (0 questions since boot)
[  OK  ] Stopped notifications (0 shown)
[  OK  ] Stopped taskbar
[  OK  ] Stopped window manager (2 windows were opened since boot)
[  OK  ] Stopped desktop
[  OK  ] Stopped languages
[  OK  ] Stopped registry (nothing was changed since boot)
[  OK  ] Stopped users (none)
[  OK  ] Returned the screen to the system console
[  OK  ] Stopped random numbers
[  OK  ] Stopped input subsystem
[  OK  ] Stopped PS/2 keyboard driver
[  OK  ] Stopped PS/2 mouse driver
[  OK  ] Turned off the interrupts of the PS/2 controller
[  OK  ] Stopped log on disk (12 KiB in /System/Logs/log.txt)
[  OK  ] Stopped access to the variables of the firmware (read 0 times, changed 0 times)
[  OK  ] Stopped file system service
[  OK  ] Stopped background sync of / (0 syncs since boot, 0 of them marked it clean)
[  OK  ] Wrote cached file system data of / to its disk
[  OK  ] Unmounted / (volume marked clean)
[  OK  ] Stopped keeping room for the report of a panic
[  OK  ] Stopped disk 0 (QEMU HARDDISK on AHCI port 0; write cache flushed, put on standby)
[  OK  ] Stopped storage driver (1 disk)
[  OK  ] Stopped ACPI events (0 since boot)
[  OK  ] Stopped looking after the battery and the temperatures (read since boot: 1 and 1 times)
[  OK  ] Stopped memory keeper (it had no program to end)
[  OK  ] Stopped 3 further processors
[  OK  ] Stopped scheduler (983 task switches since boot)
[ INFO ] 1452 pages were taken away in 52 batches, and forgotten by every processor that knew them
[  OK  ] Stopped system timer after 5190 ms of uptime
[  OK  ] Released the interrupts of 1 device (00:1f.2 1130)
[  OK  ] Masked all interrupt lines (24 I/O APIC inputs)
```

Power-off tries, in order: the ACPI sleep state S5 (enabling ACPI mode
first where the firmware has not done so); the firmware's `ResetSystem`
call; and if neither works, a line that says the machine has to be switched
off by hand. A restart tries: the ACPI reset register; the keyboard
controller's reset line; the firmware's `ResetSystem`; a triple fault.
Each attempt is logged before it is made.

## Design decisions

Where the task left a choice, the simplest option that meets it was taken.

* **Icons are drawn, never emoji** (a rule of the project, set by its
  author on 10 December 2026). Every icon of the system and of its
  programs, in a window, in the Menu, on the taskbar or on the desktop, is
  one of the system's pictures (`crates/gfx/src/icons.rs`, by name) or a
  drawing made of the same shapes (a program's `icon` line). No emoji, and
  no other character, ever stands in for one. The pictures then have one
  look across the whole desktop, and the font of the system has no such
  characters anyway. A picture that is missing is drawn and added to
  `icons.rs`, as `registry` was for the Registry Editor. The same holds for
  drawings of DuffOS screens made to show a design before it is built.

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
* **No user mode, up to 0.3.** The first task asked for a desktop with a
  few fixed programs and explicitly for no third-party programs, so the
  programs were tasks of the kernel, with the boundary in the source code
  only. Phase 4 asked for the opposite, and since 0.4 the CPU enforces
  the boundary: see the decisions of phase 4 below.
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
* **The live system is a disk image in memory.** An ISO image was asked
  for as a release file. Reading it from the kernel would have taken a
  driver for optical drives (ATAPI) and an ISO 9660 reader, for a medium
  that cannot be written to, and it still would not have worked from a USB
  stick. Instead the firmware, which has to read the medium anyway to start
  the kernel, also reads one file from it into memory, and a RAM disk of
  about a hundred lines stands in for the disk. The partition table code,
  the FAT32 driver and the programs run unchanged, the kernel file is the
  same for the disk and for the ISO, and the files can be changed. The
  price is memory, 44 MiB of it, and that changes do not last.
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
* **USB without interrupts**, up to 0.6. The controller keeps a ring of
  events, and the driver read it from the 100 Hz tick and from every wait,
  as the AHCI driver did too: the kernel had no interrupts by message. Since
  the second wave of phase 7 the controller interrupts, and looking is what
  remains if its messages do not arrive. The interrupt only takes the events
  out of the ring and passes reports on to the input queue; everything that
  takes time (resetting ports, setting devices up, recovering endpoints, the
  lights of a keyboard) happens in tasks, as before.
* **No hubs**, up to 0.6. Only the sockets of the computer itself were used;
  a hub was reported with a warning, because what hangs behind it silently
  does not work. But many computers have one inside, between the controller
  and some of the sockets, and there the keyboard did not work. Phase 7
  brought the driver.
* **The boot protocol for keyboards and mice**, up to 0.6. Every USB keyboard
  and nearly every mouse can be switched to it, and it needs no parser for
  report descriptors. But a device that offers only the full protocol, as
  tablets and the mouse of VMware do, was named and not used, and no mouse
  had its buttons at the side. Phase 7 brought the parser; see below.
* **The root only at start-up.** The volume of the system is chosen once, in
  the boot sequence, and a disk that comes later is never it. Up to 0.6 a stick
  that was plugged in later was named in the log and left alone; now it is
  opened as a volume beside that one (see "A slow stick makes nobody wait"
  below). Keyboards and mice are taken into use whenever they are plugged in,
  since that is what one does when the keyboard turns out to be in a socket
  that does not work.
* **Which disk is the root.** The one the system was started from. Up to 0.6
  it was the first disk with a partition named `DuffOS`, in the order RAM
  disk, SATA, USB; so somebody who chose the stick in the boot menu of a
  computer with DuffOS on its disk got the kernel of the stick and the files
  of the disk. The firmware knows which partition it loaded the kernel from,
  and the kernel asks it. In this order: the image of a live medium; the
  partition that the options of this start name (`root=`); the partition
  named `DuffOS` on the disk that has the partition the kernel came from; if
  several disks have that very partition, because one is a copy of another,
  the one at the port the firmware names; and if all that says nothing, the
  first one, as before. The log says which was taken and why, and warns
  where there is a doubt.
* **ACPI without AML**, up to 0.6. Power-off needs one value from the DSDT. It
  was found by pattern instead of by an interpreter, with the firmware's
  `ResetSystem` as a fallback where that fails. Both are still there for a
  start without the interpreter that came with the fourth wave of phase 7; see
  below.
* **One CPU**, up to 0.6. Further processors were counted and left halted.
  Since the second wave of phase 7 all of them are used; see below.
* **Window placement.** Every window that is opened is placed a step
  down and to the right of the last one, and is made smaller if the
  screen is. The smallest screen the desktop is meant for is 640x480.
  (Up to 0.4 the desktop started with two windows, a File Explorer and a
  Command Prompt, side by side where the screen had the room. A test
  build can still start that way; see the feature `start-windows` in
  [TESTING.md](TESTING.md).)

The desktop of phase 2 (windows, taskbar, mouse, Notepad, the new File
Explorer) left more to decide. Again the simplest option that matches what
was asked for was taken:

* **Twelve windows at most.** Every window owns the pixels of its client
  area, and every program is a task with a stack. A fixed limit keeps
  both bounded and gives the taskbar a number of buttons it can show; a
  thirteenth window is refused with a notice. (Since phase 7 this is the
  number of programs with a window, and their further windows have a limit of
  their own; see below.)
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
* **One font of fixed width**, with smooth edges, regular and bold, at 16
  pixels. Text layout stays grid arithmetic in the whole system, in the
  terminal as in a menu, and the kernel needs no floating-point numbers.
  Since phase 7 the volume has the font in three larger sizes as well, for
  the day the desktop can be scaled; the largest is used on paper already.
* **The places.** *Home* is the folder `/Home`, *Documents* and *Pictures* are
  folders in it, *Computer* shows the disks: the volume the system runs from,
  whose top is `/`, and since phase 7 the others. The three folders are made at
  boot if they are missing, so the places always lead somewhere. A user who
  signs in finds his own under that name (since phase 7).
* **One selected item at a time** in the File Explorer, until 0.5:
  copying or deleting several things at once meant doing it to the
  folder they were in, or one after the other. Phase 5 changed that; see
  below.
* **Searching looks at the folder that is shown**, not at the folders
  inside it: it is a filter on the list, which is what the box says
  ("Search this folder").
* **Deleting was final** until 0.5: the question before every deletion
  said that the thing could not be brought back, and for a folder how
  much was in it. Since 0.5 Delete sends to the Recycle Bin, and that
  question is asked where a thing is deleted for good.
* **Pasting never replaces anything.** A copy that would get a name that
  is taken gets " - copy" added to its name; a thing that is moved to
  where its name is taken is not moved, and the window says why.
* **What counts as text** is decided by what is in a file: the beginning
  must be valid UTF-8 without zero bytes. Up to 0.3 that alone decided
  what a double click did. Since 0.4 the ending of the name says what a
  file is, and the content has to agree (see below).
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
* **The clock shows what the real-time clock says**, taken as local time,
  until a time server says better (since 0.6), the user sets it (since the
  third wave of phase 7) or the clocks are changed in the place that he has chosen
  (since the seventh). QEMU is started with `-rtc base=localtime` so that
  file dates and the clock agree with the host.
* **Cluster size of the image.** 512 bytes where it has FAT32, because such a
  volume needs at least 65525 clusters and the image should stay small. (Since
  phase 7 that is the partition the firmware starts from and the image of a live
  system; the volume of the system has DuffFS.)
* **Fatal errors stay fatal.** A panic or an exception in the kernel halts
  the machine with a report instead of trying to carry on in an unknown
  state. Up to phase 7 that included running out of kernel memory; since the
  first part of its fifth wave a program goes first (see below).

Phase 3 (a Task Manager, one taskbar button per program, a screen size
that follows the screen, Settings, icons on the desktop) was asked for in
five lines, so most of it was a choice:

* **Another screen size needs a restart**, on a real computer. Only the firmware can change
  the size there, and it is gone once the kernel has taken the machine over; a
  video driver of DuffOS's own would be one per graphics chip, each of thousands of lines. So the size
  is decided at boot, and Settings says what it will be after a restart
  and offers to restart. The adapters of virtual machines are simple, and since phase 7 DuffOS
  drives them itself (`kernel/src/drivers/screen/`): there the size changes at once. `reg set` stays for
  the next start everywhere, because it writes the value before anybody has seen the size.
* **Automatic means the screen's own size, within reason.** Text has one
  size, 8 by 16 pixels, and gets hard to read on anything finer than
  1920x1200. A screen with more pixels than that gets the largest size of
  its shape below that limit, unless a size is chosen in Settings. Where
  the firmware passes on nothing about the screen, the rule of the first
  versions stays: the largest size offered up to 1280x800.
* **The settings were one small text file**, `/System/settings.txt`, with
  lines like `screen size = 1024x768`, so that it could be read and
  repaired with Notepad or `echo`. The registry of 0.4 keeps that
  property and takes the file over at the first start that finds it.
* **What Settings offers** is what the other four things made adjustable
  (the size of the screen, the buttons of the taskbar, the icons on the
  desktop), and two small things that came with them: the colour of the
  desktop, five calm ones to choose from, and the date beside the clock.
  There is still no wallpaper. A dark theme and the choice of the accent
  came with phase 7, as keys of the registry; Settings has a page for them
  since its third wave.
* **One button per program**, as in the picture that came with the
  request: a button for several windows shows their number and opens a
  panel with a small picture of each. The pictures are what the windows
  show at that moment. The panel opens on a click and when the pointer
  rests on the button; only after a click does it take the keyboard.
* **Settings and Task Manager have one window each.** There is one set of
  settings and one list of tasks; opening either again brings its window
  to the front.
* **Processor time is measured.** The time a task has run costs one
  reading of the time-stamp counter per task switch. Memory could not be
  told apart while all programs shared the kernel's heap; since 0.4 a
  program's memory is its own page frames, and the Task Manager shows
  them for each program.
* **Ending a program by force** was, in 0.3, the one place where a task
  was stopped from outside, and it could not be done to a task that held
  a lock of the kernel. A program outside the kernel never holds one, so
  since 0.4 ending a program always works and gives back all its memory.
* **The icons on the desktop were fixed**, up to 0.4: six of them, in two
  columns at the right edge, drawn by the kernel from a table. They could
  not be moved, added or removed, only hidden all at once, and the
  desktop was not a folder. Phase 5 changed that; see below.

Phase 4 (a user space and a kernel space, a registry, a place for the
programs, a way to build and to distribute them with an installer, kinds
of files) was planned in `PLAN.md` before any of it was tried. Where the
code showed a simpler or safer way than the plan proposed, that way was
taken:

* **The kernel stays where it is; the programs get a quarter that nothing
  used.** The plan wanted the kernel moved out of the lower half of the
  address space. That is a rewrite of the boot path for no gain: the user
  bit of a page decides what a program can reach, not the address. The
  kernel's map of physical memory keeps the lowest quarter, and the
  programs run in the second one.
* **One address space per program**, whose top-level table carries the
  kernel's entries. An entry the kernel adds later is written into every
  program's table at that moment, so nothing has to be reserved in
  advance.
* **System calls through an interrupt gate**, `int 0x80`, not
  `syscall`/`sysret`. The gate needs no state per CPU and runs on the
  task's own kernel stack like every interrupt. A call costs about half a
  microsecond under QEMU, which nothing here notices. Since the fourth wave of
  phase 7 the two instructions for the other way are switched off besides: they
  would lead to wherever the firmware has said.
* **The kernel never touches a program's addresses.** Every pointer of a
  system call is looked up in the program's page tables and the bytes
  are copied through the kernel's own map of memory. A bad pointer is an
  error code, and the CPU's guards stay on without exception.
* **A program is ended by its own task**, at the border to the kernel,
  where it holds nothing of the kernel's. That is why ending always
  works.
* **ELF, linked to a fixed address.** The programs are built for
  `x86_64-unknown-none` with position-independent code and a linker that
  is told not to make the file relocatable. The loader maps the parts and
  jumps; it relocates nothing. What makes a file a DuffOS program is a
  note the macro `program!` builds while the program is compiled. Phase 7
  changed the fixed address; see below.
* **No floating point in programs**, up to 0.6: the kernel did not save
  those registers at a task switch, and a program that used one was ended
  with a line that said so. Phase 7 changed that; see below.
* **A program has a current folder**, which the plan did not mention: the
  one of whoever started it. A path that does not begin at the root is
  read from there.
* **The registry stores only what was set.** "Nothing is stored" means
  "what holds when nothing is set", so a later version can change a
  default without finding the old one frozen on every disk. A branch
  without values has no file.
* **The registry is text files**, one for each branch, written beside the
  old file and then put in its place. A value the system cannot use
  stays as it was written; the kernel falls back to the default and says
  so in the log. The registry never repairs what somebody wrote.
* **Following the registry is a count, not a subscription.** A program
  asks whether anything at or below a key changed since a count, with a
  time limit. Nothing is kept for a program that stopped asking, and
  nothing has to be cleaned up when one dies.
* **The system makes a program's window**, before the program runs, from
  what the note of its file says. The plan proposed calls that open and
  close windows; this way what is typed right after a click is kept while
  the file is still being read, as it was when the programs were part of
  the kernel, and a window can never outlive its program. One window for
  each program, up to 0.6 (phase 7 brought calls for more, see below);
  questions and the panel that chooses a file are painted inside it.
* **A program draws in its own memory and hands over what changed.** The
  kernel copies the rectangle into the window. No memory is shared
  between a program and the kernel.
* **One crate draws for both sides** (`crates/gfx`), so that a program
  looks like the desktop without a second copy of the look to keep in
  step.
* **The kernel carries a copy of the Command Prompt**, because five
  scenarios start the system without a volume and a prompt is all the
  user has then. It is loaded into ring 3 like the file would be: no
  program is kernel code.
* **A program is known by what its file says**, not by a list in the kernel:
  name, version, picture, window, the files it opens. Those of the system
  are the one exception, a fixed list that no key of the registry can
  replace, so that the system can start its own programs whatever the
  registry holds. The build refuses an image in which the file of one of
  them says something else than that list.
* **A picture is a name or a drawing.** A program names one of the
  system's pictures or describes its own with a few shapes on a grid of
  64 by 64, inside its note. No picture file format had to be invented.
* **The kinds of files: defaults in code, differences in the registry.**
  The plan put every kind into the registry. What the system knows by
  itself (text and its endings, a program, a package) is in
  `duffos_registry::types`; the branch `types` holds only what was
  changed. An empty or lost registry is a working one.
* **A file is what its name says and what it holds, both.** Text holds
  text, a program is an executable with the note of DuffOS, a package
  begins with its signature. Where the two disagree, nothing is opened or
  started, and "Open with" is no way around it.
* **A package is not compressed.** It is a word by which it is known, a short
  text about the program, the list of the files with the length and the SHA-256
  sum of each, a sum over all of that, the signatures of that sum if it has
  any, and the files. The largest package so far is Clock 2.x, about 414 KiB; a
  decompressor in the kernel's trusted code would cost more than it saves.
  SHA-256 is written here (`crates/pack`), tested against the published
  examples.
* **A package says nothing twice.** Its id, name, version and the
  sentence about it are read from the note of the program in it, and the
  Installer refuses a package whose description and program disagree. A
  program without a window is not packed and not installed: what is
  installed goes into the Menu.
* **One crate installs** (`crates/pack`), for the Installer, for Settings
  and for the kernel. An installation writes a journal first, copies the
  files to a folder beside their place and checks every sum as it
  writes, moves an older version aside, renames the new folder into
  place, writes the keys, and removes the journal; that last step is the
  one that makes it done. Whatever finds a journal undoes everything: the
  system at boot, before any program runs, and the Installer before it
  begins. Undoing can itself be cut off and done again. The tests cut the
  installation off after every single step.
* **The Installer is a program of the system that is not in the Menu.**
  It is started by opening a package. Taking a program off is not its
  job but a page of Settings, where the user looks for what is on the
  system.
* **Uninstalling removes what the installation and the program made**:
  the folder, the line in the Menu, the record of the installation, the
  branch `apps/<id>` and every kind of file that was set to open with
  the program. A copy that is still running is not ended; it runs until
  it is closed, and its file is gone.
* **Installing does not take over what was registered by hand.** A
  program that somebody put into the Menu with `reg set`, and a folder in
  `/Apps` that no installation made, are named in the refusal and left
  alone, as is a package that calls its program by the id of a program of
  the system.
* **The second version of Clock is a second package of the same source**
  (`clock-seconds`), so that the scenarios have a newer version to
  install over an older one without building anything twice per image.
* **Clock with alarms, a timer and a stopwatch is 2.0.0 and 2.1.0**, not
  a change of 1.0.0 and 1.1.0: those two are released as packages on
  GitHub, and a package of the same name with another program in it
  would say something false. For the same reason the Clock that makes a sound
  is 2.2.0 and 2.3.0; what was published stands in `published.txt` of
  `DuffOS Apps`, and a number in it cannot be used again.
* **An alarm rings by bringing its window to the front.** There was no sound
  in DuffOS when this was decided, and there were no notices of programs
  that stay. The system call that brings a window to the front was for
  programs of the system; now every program may call it for its own window,
  and only for that. Since phase 7 a notification says it as well, which is
  still in the list if the window was closed over it. That it is heard, too, is
  to come.

Phase 5 (a desktop that can be arranged like the desktop of any system,
and a system that starts with no program open) was planned in
`PLAN-PHASE-5.md` and agreed before it was built:

* **The system opens no program at its start.** The two windows of the
  first versions were there to show that something works. The scenarios
  that were written against them keep them through a feature of test
  builds, `start-windows`, which a release cannot have; the scenarios of
  this phase start as the system of a user does.
* **The desktop is a folder**, `/Home/Desktop`, and an icon is a file or
  a folder in it. Nothing about an icon is kept anywhere else but the
  cell it stands in, so every program that can write a file can put
  something on the desktop, and what the desktop shows cannot disagree
  with what the File Explorer shows of the same folder.
* **A shortcut is a text file** with the ending `.link`: a first line
  that says what it is, and one line that names a program or a path. A
  program is named by the id the registry knows it by, not by the path
  of its file, so the shortcut still leads to it after an update has
  put the file elsewhere. Like the registry, it can be read and written
  with `cat` and `echo`.
* **The icons are drawn by a program**, the Desktop, not by the kernel.
  Reading folders, reading what users wrote into shortcut files and
  working out what opens what is exactly the kind of code phase 4 took
  out of the kernel. The kernel gives the Desktop the background of the
  screen in place of a window (it is window 0, lies behind every other
  and has no frame), and keeps what it had: the windows, the taskbar,
  the menus. A Desktop that falls takes the icons with it for a moment,
  not the system: it is started again, up to three times within a
  minute.
* **The Desktop has no picture of the background.** A program draws in
  its own memory and hands over what changed, and the kernel keeps the
  picture of the window. For a window as large as the screen that is
  3.7 MiB on each side, and the program's half is more than a system
  with little memory can spare. A second drawing call takes one
  rectangle without a copy of the rest, and the Desktop draws in pieces
  of 192 KiB at most, whose memory it asks for once and keeps: drawing
  the icons again never needs memory that another program may have
  taken in the meantime.
* **What the Desktop has to say, another program shows.** A question of
  a program is a panel inside its window, and the Desktop has no window
  that could not lie behind another. It starts Message, a program of
  the system with a window of its own, which ends with the number of
  the button that was chosen.
* **The File Explorer and the Desktop share one library** (`files`, in
  `DuffOS Apps`): what a file is, which picture it has, what opening it
  does and in which words a refusal is said. An icon on the desktop and
  a row of the list are the same thing shown twice.
* **A click on the background takes the keyboard**, away from the
  window in front, so that the arrow keys and Enter work on the icons.
  Up to 0.4 such a click changed nothing.
* **Where an icon stands is a cell, kept in the registry** under the
  Desktop's own keys (`apps/desktop/places/2.5 = Settings.link`: the
  third column from the right edge, the sixth cell down). A cell and not
  a point, so that a place means the same on every screen; and a screen
  that is too small for a place forgets nothing: the icon stands in the
  nearest free cell for as long as that screen is used, and its key
  stays as it is. The columns reach from one side of the screen to the
  other: where the width is more than the cells of 96 pixels need, what
  is over lies between the columns in equal parts (four or five pixels
  at 1440x900, none at 1280x800), and no strip is left at the far side
  that icons cannot be put on. The rows are not spread: what is over
  there is above the taskbar.
* **Icons that are dragged on the desktop are shown on their way**: the
  Desktop draws them as far from their cells as the pointer has gone,
  faint (`icons::draw_faint`, which lays the layers of a picture over
  each other before it makes the whole faint), and lets each go to the
  cell it is shown nearest to. Nothing marks the cells beforehand.
* **Choosing several things is written once**
  (`duffos_explorer::Selection`, with the words that name several things
  in a question or a line of the status). The list of the File Explorer
  and the icons of the desktop use the same code, and so do deleting,
  copying, pasting and the properties of both (`files::act`): a click
  with Ctrl means the same in the two places because it is the same.
* **A program may ask for another size of its window**
  (`window::SIZE`). The system still makes the window, and the desktop
  decides what becomes of the wish: it keeps the window inside the
  screen. Message uses it, to be as high as the text it shows.
* **What is deleted waits in a folder**, `/System/Recycle`: for each
  thing a number, a folder of that number in which the thing lies under
  its own name, and a record of three lines. A folder for each thing, so
  that two things of one name never meet and `ls` shows every file as
  what it is. Nothing else is written down, no list of what the bin
  holds: a list would have to agree with the folders after every cut of
  the power, and the folders and records say by themselves what they
  are, whichever step was the last.
* **A thing is moved into the bin, not copied.** Deleting takes the same
  short time for a file of a few bytes and a folder of many megabytes,
  and no room but two pieces of the volume, one for the folder and one
  for the record. That is also why the bin is on the volume itself.
* **Reading the bin changes nothing, and only the Desktop tidies it**,
  once, when it starts. A program may list the bin at the moment another
  one is half way through putting a thing there; a reader that took
  leftovers away would take the folder the other has just made. (Putting
  a thing in survives even that: it takes the next number and starts
  again.)
* **Delete does not ask**, because what it does can be undone. The
  question stays where a thing goes for good: Shift and Delete, the bin
  itself, and the places the bin takes nothing from.
* **What lies under `/System` and `/Apps` never goes to the bin.** The
  bin is in `/System` itself; and an installed program whose folder lay
  in the bin would still be in the registry and in the Menu, with
  nothing to start. Taking a program off is what *Uninstall* is for.
* **The system never empties the bin**: no limit of size, no number of
  days. What the user deleted is the user's until the user says
  otherwise.
* **`rm` deletes for good**, as before. A command does what its name
  says, and a script that makes room by removing files must get that
  room.
* **The Installer asks in its own window, not in a panel over it.** A
  panel in the middle of the window covered the very facts the question
  is about: the package, where it goes, the room it takes. The question
  is the heading of the window now, the facts stand below it, the box is
  at the lower left and the buttons at the lower right; what came of it
  is said in the same place, with "Close". Other questions of the system
  stay panels (`Dialog`): they are asked over work that goes on behind
  them, and the Installer's window is nothing but its question.
* **The Installer asks about the icon in the question it asks anyway**:
  one box, ticked. Only a program that is new gets the box. A newer
  version leaves the desktop as the user has it: an icon that was
  deleted on purpose does not come back with an update.
* **A shortcut that is made for the user is made in one place**
  (`duffos_desk::shortcut::place`), whoever asks: the File Explorer, the
  Desktop, the Installer or Settings. It names a program by its id and
  calls the icon as the program calls itself, and it gives a name that
  is taken its number.
* **Uninstalling takes the shortcuts on the desktop, and no others.**
  They lead nowhere without the program, and the desktop is where the
  system itself puts them. A shortcut elsewhere is a file of the user in
  a folder of the user: the system does not search the volume for it,
  and it says by itself what is missing. Settings removes them, the one
  place a program is taken off, after the program is gone: the package
  crate knows folders and keys of a program, not the desktop.
* **The standard icons are put back one by one**, by where they lead.
  A new volume gets its seven from the build tool and an old one from
  the kernel, once; after that they are the user's files, and nothing
  writes them again unless the user asks.
* **A drag is carried by the system, not by the programs.** The kernel
  gives the mouse to the window it was pressed in, and no other window
  hears of it: that is why dragging between windows was first left out
  of 0.5, and why it became a thing of the system when it was asked for.
  A program hands over what the user took hold of (three calls beside
  those of the clipboard), and the desktop does everything that two
  programs would otherwise have to agree on: the panel beside the
  pointer, which window is under it, the sign for that window's answer,
  Escape, the taskbar. The window that is dropped on does the work, with
  its own rights and its own questions, through the code that pastes: a
  drop asks what Paste asks and says what Paste says. A program that
  knows nothing of all this takes nothing, by doing nothing, because the
  answer of a window is "nothing" until the program says otherwise.
* **A drag begins by the user's hand, and is nobody else's business.**
  The kernel takes what is to be carried only from the program whose
  window holds the mouse by its left button at that moment, and only the
  program whose window the pointer is over can read what is carried: a
  program can neither begin a drag by itself nor watch what is dragged
  elsewhere.
* **Letting go moves, and Ctrl copies**, everywhere on one volume. There was
  no other for a long time; since phase 7 a drag to another disk copies, as on
  other systems, and Shift moves (see below). What is let go on a program (its
  icon, Notepad, the Command Prompt) stays where it is: that is a third
  answer, "use", which has no sign.
* **The window a drag began in is asked like any other**, and is given
  the drop whatever it answered. So the File Explorer moves a file onto
  a folder of its own list with the code that takes a file from another
  window, and the Desktop puts its icons into other cells with it.
* **The network: one family of adapters, and a stack that is not
  written here.** The e1000 is the adapter both virtual machines offer,
  its registers are public, and three of its models differ in little
  more than how the EEPROM is read. The TCP/IP stack is `smoltcp`, the
  one dependency the kernel took on since the font: a stack is a large
  body of rules that others have tested against the networks of the
  world, and nothing about DuffOS would be better for a second one. It
  is used without its default features, with a fixed list of what DuffOS
  needs, and pinned to one version.
* **The stack stays in the kernel, behind one lock, run by one task.**
  A program never touches it: a system call puts a request into the
  table of sockets and waits, and the task of the network wakes the
  program when the stack has what it waits for. So a program that is
  ended in the middle of anything leaves a socket the kernel knows and
  closes, and nothing of the stack's.
* **No interrupt for the adapter**, up to 0.6. The timer already runs a
  hundred times a second; it looks at one byte the adapter writes and wakes
  the task. That costs up to ten milliseconds on the way in, which `ping`
  shows, and saves an interrupt line, its routing on every kind of machine,
  and a handler that would do nothing but the same wake-up. It is still the
  way for an adapter whose interrupts do not arrive.
* **The address is applied where it is set.** Settings and `reg set`
  write the registry; the task of the network sees the change and acts
  on it once the values have stood still for 150 ms, because an address
  by hand is four values written one after another. There is no command
  that "restarts the network".
* **The clock of the computer is not written** by the network. The time of a
  server corrects what the system shows and stamps, as a difference kept in
  memory. The real-time clock goes on showing what it showed, which is
  what tells the zone at the next start, and what another system on the
  same computer expects to find. Only the user sets it, in Settings, and
  only while the time does not come from the network. (Since the seventh wave of
  phase 7 there is summer time, and that does not write it either: see below.)
* **HTTP without encryption**, up to 0.6. TLS is a second body of rules as
  large as the stack, with certificates and their dates on top. `curl` said in
  one sentence that it could not do `https://`, instead of trying. Phase 7
  brought it, for the programs; see below.
* **A network for the tests that is part of the tests.** The scenarios
  must not need the internet, and QEMU's own network cannot be told to
  stay silent, to shorten a lease or to say what the time is. So the
  build tool is the other end of the cable: QEMU hands every frame of
  the machine to a thread of the runner, which is a machine of its own
  with `smoltcp` (10.77.0.1) and answers as a DHCP server, a name
  server, a time server, a web server and an echo, each of which a
  scenario can switch off or change.

Phase 7 (a system for a real computer) is planned in `PLAN-PHASE-7.md`; the
order of its steps was changed during the third wave, and `PROGRESS.md` has
the one that holds ("The order from here on"). What was done first prepares
the source for the rest and shows nothing new; what was decided in it:

* **Programs are kept, not only built again.** Up to 0.6 a program and the
  kernel had to be built from the same contract, version for version. From
  0.7 on the contract only grows, and a program runs on every later system
  (see "The promise" under [User space](#user-space)). What keeps a
  promise like that is not care but files that nobody edits: one that says
  what each version holds, and programs as they were released. The calls
  of version 1 look away from what they do not know; a new call refuses
  it, so that it can be given a meaning later.
* **The numbers of the next version were given out all at once**, 97 for
  calls and 18 for errors, before the first of them was built, so that no
  two parts of the work take the same one. Until a call is built, the
  kernel answers it like a number that names nothing.
* **One more of something is a file and a line.** The desktop, the boot
  sequence, the system calls, the commands of the prompt, the pages of
  Settings, the settings in the registry and the runner of the scenarios
  were one long file each. They are divided so that whoever adds a call, a
  page or a sign touches a list and nothing that somebody else is changing
  (see [Adding to the system](#adding-to-the-system)). The lists are
  written out in the source, not collected by the build: what the system
  has can be read in one place.
* **What cannot be seen is tested on purpose.** Two mistakes about memory
  were in the kernel that no scenario could show. A page was given back
  before the CPU had forgotten where it was: harmless as long as one
  processor does it with interrupts masked, and not with two. And the
  compiler was allowed to move memory accesses across the instructions that
  mask interrupts and load page tables; whether it does depends on the code
  of the day. Both are put right, and a test reads the source for the
  second. A mistake next to the first one, a page the CPU is never told to
  forget, passed the scenarios too when it was made on purpose: loading
  other page tables makes the CPU forget everything, and task switches did
  that all the time. The boot looks for it now, with addresses mapped twice,
  and a mode of `faults.app` does for the memory of a program.
* **A scenario does not name numbers it is not about.** The free space of a
  volume and the size of a file change with every program that grows.
  Where a scenario only wants to see a number there, it writes `{n}`; where
  it compares two, it gives the number a name (see
  [TESTING.md](TESTING.md)).

The first wave after that brought interrupts by message, floating point for
the programs, a disk that is written out while the system runs, the network
adapters of ordinary PCs, random numbers and a dark theme. What was decided
in it:

* **A driver that nobody could run says so.** For most of the adapters
  there is no emulator, and none of them was at hand. The drivers were
  written from documents and from what other free systems do about faults of
  the hardware, tested against made-up registers, and marked as untried. The
  log says it of the adapter it finds, and a driver that cannot start one
  writes down what stands in its registers, so that the first person with
  such a computer can send back a log that helps. The adapter is left alone
  then, and another one is used if there is one.
* **Interrupts by message, and otherwise looking.** A line of the PCI bus
  can only be followed with an interpreter for the ACPI tables, which the
  kernel did not have then; a message needs none. And because the message
  can get lost on the way (that is up to the chipset, and to what the
  firmware has made of it), a driver asks for one and waits for it before it
  relies on them. Looking stays as the way that always works.
* **The registers of a program are saved whenever it leaves the processor**,
  and not first when somebody else uses them, which is less work and was
  usual once: a processor that guesses ahead lets one program see the numbers
  of the other before it reports anything (CVE-2018-3665). The kernel itself
  is still built without them, and lends them in one place if it ever needs
  them.
* **Two seconds, ten seconds, half a minute.** A disk that is told to empty
  its cache after every write would crawl; one that is only told at the
  shutdown loses a session with the power. So the volume is written out when
  nothing was changed for two seconds, and at the latest after ten. After
  half a minute it is also marked as clean, so that a computer that is
  switched off at the socket while nobody uses it starts without a check.
  Who has to know at once can ask, and three things do: Notepad when it
  saves, the registry, the Installer.
* **One source of random numbers, and it can say no.** The kernel counts
  what it has collected by what it is worth, and gives a program nothing
  before that is enough. On a computer that has nothing to make them from the
  answer is an error and not a number that looks like one. A seed is kept on
  the disk only where the processor and the firmware have no generator, and
  no program can read it. The generator is not written here: ChaCha20 comes
  from a crate that many others rely on.
* **A colour is what it is for.** What draws names a role (*the ground of
  content*, *text that matters less*), and only the palette knows what that
  looks like. So a dark theme is a second column in one table, and nothing
  that draws had to learn of it; what is hard to read is found by a test and
  not by an eye. A program of 0.6 has the light colours built in, and may
  leave the ground of its window as it finds it: so that window stays light,
  or dark letters would stand on a dark ground.
* **The common letters are built in, the others are a file.** Every program
  with a window carries the characters of Western Europe; those of Central
  Europe, and the larger sizes, are read from the volume by whoever needs
  one. What cannot be read is `?`, never a program that does not start.
* **The English text is the key of its translation.** No numbers and no
  names for texts, which nobody could read in the source. What has no
  translation is shown in English, so that a language can be begun with one
  line.

The second wave brought the further processors, NVMe, hubs, disks and USB
that interrupt, the log on the disk, the start from the right disk, damaged
volumes that are put in order, programs with floating-point numbers, Italian
on the desktop, places for windows and notifications. What was decided in
it:

* **All processors do the same work, and one of them does a little more.**
  There is one line of tasks for all, behind one lock, and not one for each:
  with the few tasks of a desktop, that no processor rests while something
  waits matters more than that they never meet at the lock. The first one
  gets the interrupts of the devices and counts the time, because then
  nothing about either had to become more complicated. It is also the one
  that turns the computer off, since firmware expects to be asked from
  there.
* **The others are started late.** Everything the start tests (locks, page
  tables, tasks, programs) it tests on one processor, and everything that
  takes long, which is the disks, the network and the desktop, has all of
  them. A processor that does not come, or is of another kind than the
  first, is left out: a slower computer is better than one that does not
  start.
* **Whoever waits for something long rests**, whether that is a disk, a USB
  transfer or a mutex. With one processor, asking again and again was a
  waste of what nobody else wanted; with four, three of them asked while one
  wrote to the disk. A task that waits for a mutex sleeps until it is free;
  one that has missed it three times is handed it, so that nobody waits for
  ever.
* **No interrupt is trusted.** A disk, a USB controller and an adapter are
  asked for one interrupt when they are set up, and are looked at from then
  on if it does not come. A task that waits for a disk wakes after ten
  milliseconds in any case and looks for itself. So a message that is lost
  costs a hundredth of a second and never a request, and a board whose
  messages go nowhere has a slower DuffOS and not a dead one.
* **One command at a time for NVMe too**, though its controllers take
  thousands. One command is easy to be right about, and to take back when a
  controller falls silent. It is a place where speed can be gained later,
  and the speed was not measured yet.
* **The options of a start are words in a text**, in the load options of the
  firmware or in a file that can be written with any editor on another
  computer: somebody whose computer does not start has the stick and no
  DuffOS.
* **Repairs take what is there twice, and nothing else.** A second copy that
  the rest of the volume agrees with can be put in the place of the first
  without a guess. Damage to the folders has no second source; what a repair
  makes of it can be worse than what was there, so it is left alone and
  said. And a disk that fails to read is not written to: it needs its
  contents copied, not one write more. (Damage to the folders is repaired too
  since the sixth wave, with a report of what became of everything; see below.)
* **The log on the disk must do no harm.** It is for the case that something
  has gone wrong, which is when writing is most dangerous. So the task that
  writes it holds no lock and is waited for by nobody; a disk that has just
  failed is left alone for a minute, and the first write of the log that
  fails is the last; the last megabyte of the volume belongs to others. A
  panic does not write it: the kernel does not know then what of itself is
  still whole. The files are in `/System`, which programs can read and not
  change.
* **What a processor guesses about is guarded where a register does it**,
  and what is not guarded is said at every start. Meltdown needs the
  kernel's memory out of the tables of the programs, and other holes need
  work at every way into and out of the kernel; that was a later step, and came
  with the fourth wave (see below). Saying *safe* before would have been the
  worse mistake.
* **Floating point is asked for, not given to all.** Rust's target for
  programs without a system has no such registers and calculates in
  software, which is right for nearly all programs here. One that says
  `float` is built for the target of Linux with a static library, the only
  one that Rust ships ready-made with these registers, and that says how a
  function is called with them. Nothing of that library gets in: what `core`
  expects of one is in the SDK, and a program that would call Linux is ended
  at that instruction. The functions of mathematics are the crate `libm`.
  The kernel does without all of it.
* **The desktop knows its languages as text files.** The kernel reads those
  of the desktop, each program its own. No program has to be built again for
  a language, and somebody who translates needs no compiler. The log stays
  English: it is for whoever helps, who may speak another language than the
  user.
* **A window takes a place when it is let go**, and an outline shows which
  before that. The window remembers the size it had, and has it back when it
  is dragged away. The keys do the same as the mouse, and the mouse can be
  told not to.
* **The system key opens the Menu when it is let go**, and only if nothing
  was pressed with it. It is the first half of combinations now (with an
  arrow, D or N), and a Menu that opened when it goes down would be in their
  way.
* **A notification comes from the kernel's hand.** A program gives the
  words; the name and the picture are those of its file, and a program that
  tells more than five things in ten seconds is refused. They are for what
  the user would want to know at that moment or later; what must not be
  missed belongs into the window. The list is in memory only: what it says
  is old after a restart, and what others have told is nobody's business on
  the disk.
* **A picture in a scenario waits until the machine has nothing to do**, not
  for a third of a second. The build tool can ask QEMU what each processor
  is at. The scenarios say what they wait for now, and pass on a computer
  that does other work at the same time, with one processor and with four
  (see [TESTING.md](TESTING.md)).

The first part of the third wave brought levels for the tasks, the report of
a panic on the disk, the variables of the firmware, disks with sectors of
4096 bytes, tablets and mice that describe themselves, seven layouts of the
keyboard, long transfers and streams over USB, four pages of Settings and the
clock set by hand, Italian in nearly every program, and HTTPS. What was
decided in it:

* **Whoever is of a higher level goes first, always**, and not a little more
  often. A user feels the longest wait and not the mean one, and a rule that
  can be said in one sentence can be tested. The price is that a program in
  front that never stops keeps the others waiting; so whoever has waited for
  half a second has a turn all the same.
* **A task that is woken has its processor at once.** The tick of the timer
  ends a turn, and nothing waits for it any more. What was measured was not
  the scheduler but the way from the key to the screen, and that is what a
  scenario holds to a limit now.
* **A panic writes to one file and to nothing else.** The place is made
  beforehand, and every sector of it says itself that it belongs to it, with a
  key that was drawn at random. Before the first byte is written all of them
  are read. A kernel whose memory is damaged must not write to the disk of the
  user by what it remembers. On USB there is no report: moving data there
  takes tasks and lists that a kernel in that state cannot rely on.
* **The firmware is asked for nothing at the start.** Its services are code
  that nobody here has seen, and there are computers in which it fails. So
  only a program that needs a variable gets it asked, a file on the disk says
  so before, and the start after a crash leaves it alone.
* **A disk is what it says it is, and the file system does not know.** All of
  the system counts in units of 512 bytes, and one piece of code in front of
  the disk makes whole sectors of them. A disk that was filled through an
  adapter with sectors of another size is still read: the partition table is
  looked for in both.
* **A device says itself what its reports mean**, and the boot protocol is
  what is left for one that says it badly. A keyboard is the other way round:
  its boot reports are the same for all and tell everything, so there is
  nothing to win and something to lose by trusting its own.
* **The layouts are those of Windows**, because that is what is printed on
  the keys. The Italian one has `~` and `` ` `` besides, where Linux has them: a
  command prompt cannot do without. They are drawn in the source as the
  keyboard looks, so that a mistake can be seen.
* **System+Space goes back and forth between two layouts**, also if more were
  chosen. Going round in a circle would mean looking at the sign each time;
  a third one is taken to the top in Settings.
* **The clock is set by the user or by the network, never by both.** A switch
  chooses, and what was set is read again: a clock whose battery is empty is
  said to be one that keeps nothing.
* **What a file is called stays, what is made is named in the language.** The
  folder *Documents* is one folder in every language, and paths and programs
  rely on that. A new folder is a new name anyway, so it is one the user can
  read.
* **HTTPS is in the programs and not in the kernel**, and only in those that
  ask for it. What strangers send is read outside of the kernel, by a program
  that can be ended; and one that never fetches anything should not carry a
  megabyte for it. (Since phase 7 no program does: it is a
  [library](#user-space) that is opened with the first such address.)
* **The cryptography is written by others, and most of it was never audited.**
  Of the ways there are, one is C and assembly and cannot be built for DuffOS,
  and one says of itself that it is not for use. What was taken is the work of
  RustCrypto, joined with rustls by a piece of our own, which refuses what the
  ready-made one had let through (RSA keys under 2048 bits, a record that is
  too short, half of a key that says nothing). What that is worth is said
  wherever HTTPS is described.
* **No way around a bad certificate.** A question that can be answered with
  *go on* is answered with *go on*. Whoever has a server of their own puts its
  certificate into `/System/Certificates`, once.
* **`curl` is a program**, because it reads what strangers send and because the
  kernel carries a copy of the prompt with it. Where the program cannot be read,
  the prompt still fetches, without encryption: it is what somebody has who is
  repairing a system.
* **What can be written ahead is a library.** Seven more crates waited for their
  turn (`aml`, `setup`, `catalogue`, `backup`, `bluetooth`, `media`, `print`), and
  in the folder of the programs the one that draws PDF: each whole and tested before
  anything of the system used it. All of them have had their turn since, `bluetooth`
  as the last, and so have `archive`, `calc`, `picture`, `audio`, and most of
  `guard` and `secrets`, of those before. What they decide about data and about
  strangers was easier to get right without a computer around it.

The second part of the third wave brought threads and several windows for
programs, safe mode with the choices of a start, the disks as such for the
programs of the system, a shell with a language and with commands for files,
and DuffFS, which waits as a library. What was decided in it:

* **A thread is a task, and a program is what its threads share.** The
  scheduler knows nothing new: it has more tasks, each with its own level.
  Nobody can end a single thread from outside: it could have a lock that the
  others wait for. Whoever wants one to stop tells it so. And when one of them
  does what it may not, the whole program is over, since its memory is what
  that one has written into.
* **Waiting for one another is one pair of calls**, about a number in the
  memory of the program. Locks, conditions and channels are written in the
  SDK, where they cost no call as long as nobody waits, and where a mistake in
  them ends one program.
* **Memory can go away in the middle of a call**, because another thread gives
  it back. The kernel never used an address of a program as a pointer, so
  there was little to do: every copy looks the address up again, and what is
  decided upon is copied first. A mode of `faults.app` tries nothing else.
* **What a program can have the kernel keep does not grow with its threads.**
  They take turns where much is kept for them, as with the data of a long
  write: the first try had one program that took all the memory of the
  computer, with thirty-one threads that wrote at the same time.
* **A window has a number, and zero is the first one.** The number stands in
  the half of the register that every older program leaves empty, so nothing
  had to be asked twice, and a program of 0.6 does not know that there can be
  more.
* **The main window is the program.** It is asked last when everything closes,
  and the program ends with it. A window that belongs to it alone, a tool, has
  no button on the taskbar, because it leads nowhere by itself.
* **A program that asks a question in one window is not hung**, though the
  clicks into its others wait. Whether it answers is judged by when it last
  came for anything, and a shutdown waits for the user and not for ten
  seconds.
* **Safe mode leaves out what can be the reason, and nothing that repairs.**
  The network, the other processors, the look, and programs of others in the
  Menu can be why a start fails; disks, their repair, the log and the
  notifications are what is needed then. The settings are not changed by it:
  what is wrong with them is to be put right by the user, not by a start.
* **The kernel looks for F8 for an eighth of a second.** It was to look once
  and go on. That missed the key in more than half of the starts, because
  firmware fetches keys now and then and not while it reads from a disk. To
  catch every key that was just pressed it would take half a second, at every
  start.
* **The choices are shown by the firmware's own text screen.** Every computer
  has one, it needs no driver, and where a computer has a serial port it is
  there as well. It is a poor one, and is seen by whoever has a problem.
* **A disk is written to by the piece.** A program claims what it will write
  to, and nothing it does afterwards reaches further, not even by a wrong
  number. What a mounted volume has cannot be claimed.
* **The shell speaks the language of `sh`**, and the commands have the letters
  they have elsewhere. It could have had a nicer language, which nobody would
  know; what others have written about `sh` holds here, and 322 scripts give
  the same in `dash`, 537 calls the same as with the programs of GNU.
* **The commands of a pipeline run one after the other, in memory**, for there is
  one shell. It says so where it is too much for that. Programs run at the same
  time since the tenth wave, and nothing goes through the shell between two of them.
* **`rm -r` asks**, at the prompt and nowhere else, because what it takes is
  gone: there is no bin behind it. A script is not asked, and `-f` says that
  the user has thought about it.
* **The kernel still carries the whole prompt**, three quarters of a mebibyte by
  now. A smaller one for emergencies would have been a second shell with ways
  of its own.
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

* **Programs at random places.** They are linked to run at any address, with
  the short list of addresses of the linker (`RELR`). The kernel puts them
  right in the file and not in the memory of the program. It does nothing else
  that a loader of other systems does: it looks for no names and links nothing,
  and a file that asks for that is refused. The kernel does not move itself.
* **The programs of the firmware get at everything but what is ours.** They
  have the rights of the kernel, and nobody can tell a wrong one from a right
  one, so there is no list of what they may do. There is one of what they never
  reach: the memory of the kernel, the interrupts, the screen, the disks. A
  limit of steps and of time ends one that does not end by itself, and what it
  was for is done without it.
* **A line is for a device that has nothing better.** One whose messages get
  lost is looked at and not moved to its line: whatever swallows the one may
  swallow the other, and looking always works.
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
* **The boot manager shows nothing unless there is a reason.** Somebody asks, or
  two starts have failed, or there is another system to choose. Whoever has none
  of that waits half a second longer.
* **What has begun is written down before it begins.** A new kernel is marked as
  tried before the firmware has even read it, since a firmware can stand still
  over a damaged file. So a first start that ends in the dark needs nobody to
  report it.
* **A start is good when the desktop has been there for ten seconds.** Not when
  the kernel is up: a version whose desktop falls over is no better than one
  that does not start.
* **Archive is one program with three faces**: a window to look into an
  archive, a small one for the work, and lines of text at the prompt. So the
  File Explorer, the shell and the user get the same, and the File Explorer
  goes on meanwhile.
* **What an archive says about itself is not believed.** How much room it takes
  is counted before the first file is written, a name that leads anywhere else
  is left out, and nothing goes into the folders of the system, though the
  program could write there.
* **Pictures reads without a thread of its own.** The reader asks every 65,536
  pixels whether to go on, and the window is looked after there. There is
  nothing then to be ended from outside, and nothing two could want at once.
* **The Calculator has decimal numbers**, because people write those. It is
  slower than the processor by far, and nobody notices.
* **What a command tells is translated, what it finds is not.** A script has to
  do the same on every computer, so `ls`, `wc` and `reg` print what they always
  did.
* **The prompt fetches nothing any more.** It had a small copy of `curl` for
  the case that `curl.app` is gone, which was one more place where words of
  strangers were read, and it had to be translated, too.

The second part of the fourth wave brought the power button, the lid and the
events of the firmware, the embedded controller of laptops, a way into the
kernel for processors that guess too much, sound, the panel in which the system
will ask for passwords, printing into a file, and the PDF Viewer. What was
decided in it:

* **The power button is a click on *Shut down*, and nothing stronger.**
  Programs with work that is not saved ask, and whoever cancels goes on
  working. For a computer that does not react there is the button that is held
  down, which the board sees to by itself. A press before the desktop is there
  counts for nothing.
* **Closing the lid does nothing unless somebody wants it to.** What it does on
  other systems is to put the computer to sleep, and DuffOS cannot do that.
* **Whatever the firmware does without an end gets one.** Nobody here has seen
  the tables of a real computer, and one mistake in them could keep a processor
  busy for ever. So an event, a method, the interrupt line and the embedded
  controller each have a number of times or a time after which they are left
  alone, the log says so, and the power button goes on.
* **A processor takes the way into the kernel that it needs, and no other pays
  for it.** There are two ways, whole, one beside the other, and not one with
  questions in it. The one with the guards has pages of its own for its code
  and its few numbers, since on a processor that is open to Meltdown a program
  can find out what is in them. So as little as possible stands there: where a
  program was interrupted and where its stack is, and none of the numbers it
  calculates with.
* **The first processor decides for all.** A computer whose processors need
  different things runs on those that need no more than the first one.
* **Sound is mixed in the kernel, by the most urgent task there is.** It is the
  one thing that is heard if it comes too late. It takes what is there, waits
  for no program, and is never more than a few hundredths of a second ahead of
  what is heard.
* **A program need not ask whether there is anything to play on.** On a computer
  that has nothing the sound goes on by the clock, so that a player does not
  stand still and nobody has to write a second way through his program.
* **A program that is late is silent, and then has to have a tenth of a second
  ready** before it is heard again. A buzz of ever so many small pieces would be
  worse than the gap.
* **What a scenario hears is looked up, not recorded beforehand.** The runner
  takes the file in which QEMU has written what was played, and asks whether a
  tone is in it, for how long, and whether anything else is.
* **The system asks for a password where no program is.** The desktop shows the
  panel itself, over everything, and while it is there no key, no click and no
  movement gets to a program. It darkens the whole screen, which no program
  can. It was built before the users, who found it ready.
* **What was typed is nowhere afterwards.** The queue of the keys used to keep
  the last 256 of them, whoever had taken them out; now it forgets each at
  once. A scenario looks through the whole memory of the machine for the
  password.
* **One prints into a file before there is a printer.** *Save as PDF* is the
  first entry of a list that the printers have joined since. Everything up to
  there is the same: the panel, the pages, the thread that prints and the
  window that shows how far it is. And what comes out can be read back by a
  test, which paper cannot.
* **A printed page is a picture.** The programs draw it as they draw a window,
  and nobody has to describe letters to a printer. Its price is the size of the
  file, and that nothing can be searched in it. It is asked for in strips of 256
  lines, so that nobody has to keep a page in memory whole, which takes 35 MB.
  (The PDF Viewer does it all the same, because its library draws whole pages.)
* **The panel asks nothing that has no meaning**: no copies and no two sides
  for a file, and for a printer only what that one can do.
* **A thread may fall alone where strangers decide what it does.** What draws
  PDF documents is written by others and takes it for granted that memory is
  there; a few bytes in a document can ask for more than any computer has. To
  make every one of its requests ask first would have been to write it anew. So
  it works in a thread of its own, which has a border for its memory and whose
  end is not the end of the program.
* **What takes too long is stopped, and what is missing is said.** A page has a
  minute, and after ten seconds everything else goes before it. A page that
  could not be shown whole has a line that says so: whoever reads a contract has
  to know.
* **A link to the web is shown and not opened**, for there is no browser. The
  address can be copied.

The first part of the fifth wave brought the battery, the heat and the
brightness, versions of the system that take their programs with them, the
volume in the taskbar, Player, and a system that ends a program instead of
itself when memory runs out. What was decided in it:

* **A battery at its end has the last word, and heat has it too.** At 3 % a
  shutdown is a click on *Shut down*, with every question and a *Cancel*; at 1 %
  it asks nobody, because the next thing that happens is that the power is gone.
  Two readings have to agree before anything is said or done, and a battery that
  gives nothing of use keeps quiet about itself and not about the others for
  long.
* **Nobody waits for the firmware but the one task that asks it.** What a
  battery says can take the embedded controller a while. So everybody else gets
  what was read last, which is half a minute old at most, and the sign, the page
  of Settings and the prompt say the same words, out of one crate.
* **What is shown is what the computer has.** No sign without a battery, no
  brightness without a place for a battery or a lid, on the page *Power* no line
  that would stay empty. And no word about sleep anywhere, because there is none.
* **A version is everything that belongs to it, and what users have made belongs
  to none.** The kernel of one version with the programs of another is a system
  nobody has tried. So programs, texts and fonts change places with the kernel,
  and certificates, the registry and what was installed do not.
* **The kernel that runs decides whose programs are used**, before it reads any
  of them, and not who puts a version on the disk. Whichever version starts
  after a power cut, or because somebody chose it from the list, finds its own
  ones.
* **A new boot manager has to prove itself too.** The entry of the firmware
  leads to the new one, and the copy that every firmware falls back to stays the
  old one until the new one has started a system on this computer.
* **The volume is in the taskbar, because it is wanted in the middle of
  something.** The panel for the keys shows itself for two seconds and takes
  nothing away from whoever types. Headphones have a volume of their own, so
  that nobody gets the one of the loudspeakers into his ears.
* **The keys for music are for who made the last sound**, and not for the window
  in front: whoever presses *Pause* means what he hears.
* **What a player does is a library** (`crates/player`), tested with songs whose
  numbers say which they are; the window around it only draws and passes keys
  on. Its second thread reads and plays, so that a slow disk stops neither the
  music nor the window.
* **Large pieces of the kernel's memory are pages, and small ones a heap.** A
  heap cannot give back what has something small in it that stays; a window of 4
  MB can be given back whole.
* **What somebody else has said the size of can be refused, and what is small
  cannot.** To write an answer for every line of text the kernel makes would
  have been a system full of answers nobody has ever tried. So there is a
  cushion for those, and a task that sees to it that the cushion is there.
* **One program goes, chosen by what the user loses, and it is said which.** To
  wait would be to stop: whoever could save its work first would need the memory
  that is not there. The Task Manager and the other programs of the system go
  last, for they are what one gets the computer back in order with.

In the same part came the program that installs DuffOS, users, and printers on
the network. What was decided in it:

* **What is written is what was read out.** *Install DuffOS* makes a plan
  first, shows it as a picture of the disk and as sentences, and then does that
  and nothing else. It claims from the kernel just the sectors that are in the
  plan, so that a mistake of its own cannot reach further. If the disk is not
  any more what the plan was made for, it stops before the first write.
* **Nothing that takes something away is chosen beforehand**, and with Enter
  alone nobody gets further than the plan. Whoever erases a disk ticks a box,
  presses a button and answers a question that names the disk.
* **What it does not know for sure, it leaves alone.** Beside BitLocker, beside
  a damaged partition table and on a disk that Windows uses together with
  others nothing is installed, though it might go well. The price of being
  wrong is somebody's files, and nobody can be asked afterwards.
* **It moves no partition and makes none smaller.** The other system can do
  that with its own volume, and knows what it is doing.
* **The other system is there first.** Beside one, what starts DuffOS comes
  last: the files on the EFI partition, then the partition table, then the entry
  in the firmware. So a power cut on the way leaves a computer that starts as
  before.
* **A computer has no users until somebody wants them.** Most computers at home
  have one person at them, who should not be made to think of a name and a
  password before the first look. Without users every rule is as it was, and
  nothing has moved on the disk.
* **`/Home` is always one's own.** A program that saves to `/Home/Documents`
  does it in the folder of whoever is signed in, without knowing. That is one
  place in the kernel, where a path comes from a program, and not a rule for
  whoever writes one.
* **What is allowed is asked in one place, by the rules of a library.** A
  program can forget to ask, and so can one of two calls that lead to the same
  file. The library knows the zones of the disk and has a test for each; the
  kernel finds out first what a name really leads to.
* **An administrator is a user whose password can say yes**, not a program that
  runs with more rights from the start. A program of the system gets the yes
  for itself, until it ends. It asks when it was refused something for want of
  one, and not before.
* **Whoever types wrongly waits, and nobody is ever locked out.** Three are
  free; then it takes longer each time, up to a minute. To close an account
  after ten would be a way to lock somebody else out.
* **The settings that say how the desktop looks and works are each user's**,
  those that say what the computer is are everybody's: the colours, the layout
  of the keyboard and the volume on one side, the size of the screen, the
  network, the clock and the brightness on the other.
* **A program that prints does not speak to the printer.** It makes its pages
  and hands them to `print.app`, which has the encryption, the languages of
  printers and the patience. So Notepad can be closed while the paper comes
  out, and what a stranger answers is read by a program that has nothing else
  in it.
* **Nothing has to be fetched for a printer.** What is asked of one is what it
  says about itself (IPP, or its identification on a cable), and one that says
  nothing gets one of the languages nearly all of them read. There is no driver
  by its maker, and so no list of models.
* **USB devices are given out by what they are, and one at a time.** What has a
  driver, what one types with and what holds files is never given to a program.
  A printer or something that measures the heat of a room is, to the program
  that knows it, as long as that one runs.

The second part of the fifth wave brought volumes beside that of the system,
which the File Explorer shows as disks, the page *Users*, signatures, the file
of a new version, what the next start does, and printers and headsets on a
cable:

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
* **A program asks after it was refused.** It tries what the user wants, and
  only if an administrator is what is missing it has him asked. So the rules
  stand in one place, a computer without users is no case of its own, and what
  is refused for another reason asks nobody.
* **A yes is for a window, and for the users only once.** With no end but that
  of the program everybody can see how long it holds. But a change to the users
  stays when the window is closed, so somebody who is no administrator gets
  leave for each of them.
* **Whoever opens what comes from strangers gets no rights.** Notepad, Archive
  and Pictures do not ask for an administrator, for a mistake in how they read
  a file would then be one with his rights.
* **A signature may be missing, and may not be wrong.** A program can be
  written and given away without asking anybody, so a package without one is
  installed, and the user is told. One that is wrong says that somebody has
  changed something, and refuses the package whoever else has signed it.
* **The first maker stays the maker.** A program that was signed is replaced
  only by the one whose key is recorded, and one key is recorded, not all that
  a package has: the block with the signatures can be added to by anybody, and
  who has added his own could take the program over with the next version.
* **A user can trust a maker of programs, and nobody can make him trust a maker
  of DuffOS.** What replaces the system has to be signed by a key that came
  with it. The list in the source is short, has a spare in it, and an update
  can take a key out of use.
* **No key where everybody builds.** The CI builds what is published and signs
  nothing. Whoever can change a workflow could read a key there; so a release
  is signed by its owner at home.
* **Secure Boot belongs to whoever owns the computer.** DuffOS asks for no
  signature by Microsoft and hides nothing about that. Who wants Secure Boot
  makes a key, and then nobody else's DuffOS starts there either.
* **The boot manager is replaced last, and never by one that would not start.**
  If the firmware asks for signatures, a new one that does not have that of the
  running kernel stays where it is.
* **What the start has to know is on the partition it starts from.** The
  firmware reads FAT32 and nothing else, so the size of the screen was lost
  with the first volume of another kind. The registry keeps the word: the small
  file is a copy that is put right whenever the two differ.
* **What is asked of the next start holds for one start.** Somebody who asks
  for safe mode wants to put something right and have his computer back
  afterwards. So it is no setting and not in the registry, the page asks the
  system at the click and has no *Apply*, and who does it strikes it out before
  he begins: a power cut or a panic in that start makes the next one a usual
  one.
* **What cannot be struck out is not done.** On a disk that takes no writes
  every start would be one in safe mode from then on, and nobody could end that
  from within. A usual start and a notice are the smaller harm.
* **Nobody restarts for something else than he asked for.** If the next start
  cannot do it, `reboot safe` says why and leaves the computer on.
* **What is the same is found by what is in it, not by where it lies.** A file
  can have the time and the length of another one, and a program can be made
  that carries the code of another beside something of its own. If it were
  given the pages of that one it could watch it work. So two programs share
  their code only if the files are the same to the last byte.
* **Shared code has no address in it, and no fixed place.** What had been
  planned was a place for each library, the same in all programs. With code
  that finds everything from where it runs that is not needed, and a program
  learns nothing about where things are in another one.
* **Nothing is kept for the next time.** The pages go with the last program
  that has them. A store of code that might be wanted again would be the first
  thing to throw away when memory runs out, and one thing more that can be
  wrong then.
* **The first library is what encrypts, and not the font.** It was measured
  first. A library is worth a promise that holds for good where it is large,
  the same in several programs, and can be asked with numbers and bytes alone.
  The font is small, and the controls of a window cannot be asked that way.
  What the library saves is the disk, and one place where a mistake in the
  cryptography is put right for all.
* **A program does without a library that is not there.** It is a file, and
  files can be missing. So `curl` fetches what is not encrypted, and says of
  the rest which file it lacks; to carry a copy for that case would be the
  megabyte again.
* **A printer on a cable is driven by a program.** It is spoken to for seconds,
  by something that reads the answers of a stranger, and only while somebody
  prints. None of that has to be in the kernel, and nothing stays in memory to
  watch for printers: whoever shows a list looks.
* **A document that was cut off is thrown away in the printer too.** One that
  has half a page in its memory prints it with the next document, on the paper
  of somebody else.
* **A headset says how fast it is, and is believed within limits.** Two clocks
  are never alike, and a mixer that goes by its own is a click ahead or behind
  after a minute. What cannot be is passed over, and a device that says it
  again and again is not listened to any more.

The sixth wave brought DuffFS as what an installation gets, the repair of FAT32,
owners and rights of files, permissions of programs, swap, Recovery, Disks, and
Programs and Updates with a catalogue:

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
* **Whose a file is and which program wants it are two questions**, and both have
  to be answered with yes. The zones of the disk stay as they are; the rights come
  behind them, in the file system, where nothing can change between the look and
  the deed.
* **Rights are four yes or no**, for the owner and for all others, to read and to
  change. There are no groups and no right to run, and the command is `rights` and
  not `chmod`, which would promise them. In his home everything counts as the
  user's own.
* **What cannot be kept is not made up.** FAT32 has no place for an owner, so a
  program that asks is told that, and not what might be. On a stick the owners do
  not count, because number 2 there is somebody else on every computer.
* **A program asks the system and not the user.** The system puts the question, in
  a place no program can paint, with the file and the maker beside the name, and
  the program only waits. What it is good for the user can see at that moment,
  because it is in the middle of it. One that is installed is asked about before,
  all at once, because there he decides anyway.
* **A no is remembered like a yes.** Otherwise the program that asks most often
  would get everything in the end.
* **Who a program is, its maker says or its bytes do.** The name in the file is
  what it calls itself. So an answer is for the key and the id where a signed
  package has brought it, and otherwise for that very file and no other.
* **Whoever is started may not do more than who has started him.** Else a program
  without the network would have `curl` fetch for it.
* **To point at a file is to give it.** Whoever drops a file on a window or chooses
  it has said that this program is to have it, and a question after that would
  only teach him to press *Allow*. It is that file and nothing beside it, until the
  program ends. The panel that chooses is of the system, because a program that
  draws its own could show one file and take another.
* **Swap is encrypted, and there is no switch for that.** What a program had in
  memory would otherwise be readable on the disk years later, and nobody would
  have been told. The key is made at the start and never written, so there is
  nothing to wipe when the computer goes off.
* **The kernel never waits for a disk to have memory.** Only pages of programs go
  out, and only a program that wants one back waits for it. The kernel looks up the
  pages of a program that it needs and brings them back by itself, so it has no
  page fault of its own there.
* **A program does not end because of swap, but for one that cannot be read
  back.** Every one keeps 256 KiB that nobody takes from it, or it would do nothing
  but fetch them.
* **Swap is a partition and not a file**, so that no file system stands between the
  memory and the disk. It is on a disk that stays in the computer, for what is
  pulled out takes the programs along.
* **Recovery is safe mode with another first window**, and not a system of its own:
  one way through the kernel less that nobody tries before he needs it.
* **Recovery opens for whoever can sign in, and for nobody else.** It could get
  around a lost list of users, and then the users would protect from nobody who can
  damage a file. What a computer does whose list is gone is still to be decided.
* **A repair of the start writes what can be started, in an order in which
  everything that started before starts after every step.** A file that cannot be
  read is one that is missing, and what belongs to another system is not touched.
* **The version that runs is the one to be used where the record is lost**, for it
  has just shown that it starts.
* **The keyboard stands on what does no harm.** When a new version is ready that is
  *Later*: a key that comes a moment too late is not to restart the computer.
* **An update can be stopped until the kernel goes to the partition the computer
  starts from**, and after that the window has no *Cancel*. One moment decides
  which of the two it is, so that nobody is promised a stop that does not come.
* **An old catalogue is refused, and not taken for less.** Somebody who stands
  between the computer and the server can keep every newer one away and nothing
  else; so the window shows the date of the one it has.
* **Nothing is installed by itself**, and the daily look is off until somebody wants
  it. Each version is told of once.
* **No address is built in, because there is none.** An empty one asks nobody, and
  the window says what to do instead.
* **What divides a disk shares its rules with what installs on one.** Disks refuses
  what *Install DuffOS* refuses, with the same words, and writes through the same
  guard, which lets nothing pass that is outside of what was agreed to.
* **Whoever erases a whole disk types a word.** A button is pressed out of habit.
* **No image is made of the disk DuffOS runs from.** It would have the first half
  from before a write and the second from after it.

The seventh wave brought the camera, the guide of the first start with places for
the clock, Backup, and a desktop that paints less:

* **Who has a camera is said by the system**, in a place no program can paint and in
  the one colour that no other sign has. What counts is that a program *has* it, and
  not whether pictures come at this moment: whoever has it can have it film at any
  time. A menu is no way to hide it either.
* **A camera is read by a program, and by one that may do little.** What a camera
  sends comes from a stranger, whoever has plugged it in. So the kernel hands over
  packets and understands none of them, and *Camera* is held to cameras and the
  folder Pictures, though it is a program of the system.
* **What is missing is said by whoever knows.** A photograph with a hole in it can
  still be drawn, and looks like a bad camera. Only the system knows that a packet was
  lost, so it says so with the next one, and such a picture is thrown away.
* **The window is a mirror and the file is not.** Everybody knows himself from the
  mirror, and everybody else has to read what is on the sheet that he holds up.
* **An installation leaves a wish, and the guide takes it away.** So an image, a
  stick, an update and a system that has been in use for long ask nothing, without
  anybody having to find out whether they are new. The word of the wish is another
  one than the one that was written before there was a guide.
* **The guide can be put off, and nothing can go wrong with it.** *Later*, the button
  that closes the window, a crash and a power cut are the same thing: the desktop
  comes, or the next start asks again. A window that cannot be closed would be a
  prison, and one that is closed by mistake would be gone for good.
* **What the guide asks is what Settings offers**, from the same lists, in the
  library `choices/` that both have. A new language or a new place needs no thought
  about the guide.
* **A place, and not a number.** `+01:00` is Rome in winter and Lagos all year, so no
  number says when the clocks are changed. For the same reason a number that somebody
  has chosen before is not taken for a place, and stays what it is.
* **The clock of the computer is not written for summer time.** Whoever does that
  twice, two systems on one computer or one that lost its power in the middle, is an
  hour off. DuffOS remembers what that clock is ahead of universal time and reckons.
  Where Windows writes it, DuffOS lets it.
* **Rules, and not a database.** Ten rules are enough for the places in the list, and
  the tests hold them against the database that all others use, for fourteen years.
  The price is that a new law needs a new DuffOS.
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
* **Settings that are true for a moment or for this computer only are not in a
  backup**: what is known of the clock, when the last backup was made, what a program
  was allowed. The last one because others can write to a stick, and nobody should be
  able to allow a program something there.
* **What is covered is not painted**, and what a program hands over is compared with
  what is there. The programs did not have to learn anything: most of them hand over
  all of their window for one letter, and that is where nearly all of it went.
* **The picture has to be the same, to the pixel.** That can be proven, and "it looks
  right" cannot: desks that are put together by chance are painted both ways and
  compared, in the tests and in the running system. Whoever makes painting quicker
  later has the same proof.
* **How long it takes decides what comes next, and not how it feels.** The counters
  are in every test build, and go into the log, because hardly any computer has a
  serial port. What they say on a real screen nobody knows yet, so nothing was built
  that only helps if painting is what takes long.

The eighth wave brought keyboards and mice by Bluetooth, and the touchpads of
laptops:

* **What Bluetooth is lies in a crate without a radio and without a clock**: it gets
  bytes and the time, and says what is to be sent. So an adapter and the devices
  around it can be played on the build machine, broken off at every moment and made to
  lie, and the same played ones are plugged into the machines of the scenarios.
* **It was written first and compared afterwards.** The specifications were laid
  beside it three times, by three readers, chapter by chapter. To the first everything
  seemed to agree; the two others found some twenty places where it did not, and the
  played adapter had agreed with every one of them, for who writes both sides makes the
  same mistake twice. The conversations of the document stand in the tests now, byte
  by byte.
* **A device is paired with the computer.** The other way, a keyboard that comes and
  goes with a user, leaves a computer whose lock nobody can type at.
* **What can type is asked about if it has proven nothing**, and by what its reports can
  do. A "mouse" with keys would otherwise be paired without a word, and type.
* **The keys are where no program reads them**, not even one of the system with an
  administrator behind it: nothing that a program could want with them is as harmless
  as it looks.
* **The computer decides when a device has to go**, not the adapter: no proof, no
  encryption, too short a key, and nothing of it is read.
* **A touchpad is one engine for every bus.** What a pad says about itself is read by
  the same code from USB, from I2C and in the tests, and the driver of a bus has two
  functions to write: get a report, set a report. All of it is counted in whole
  numbers from the size that the pad gives, so a finger goes as far on a small one as
  on a large one.
* **What a finger did while nobody could say what it meant is not made up for later.** A
  stroke of three fingers that are lifted one after the other would otherwise turn the
  wheel at its end.
* **An I2C device is asked, because its interrupt cannot be had.** The pins it ends at
  are a driver of its own for each chipset, and the difference is thirty milliseconds
  for the first movement. Where the tables name a line that can be had, it is used.
* **Late is what does not move.** With a clock for the whole transfer three of nine
  devices were given up on a busy computer, though nothing was wrong with them.

And it brought the encrypted disk:

* **The volume is encrypted, and not each file.** Then the names, the sizes and the
  journal are hidden as well, and no file can be forgotten. Of what the computer has
  to read before anybody can be asked, on the EFI partition, nothing is about a
  user: a language, a layout, the size of the screen.
* **It is decided when the volume is made.** To encrypt one that is in use, block by
  block, would be a long time in which a power cut must do no harm; whoever
  wants it installs anew and takes his files along.
* **It hides and does not vouch.** A sum for each piece would take room and a second
  write for each one, and a place for them that a power cut cannot tear. What that
  means is said wherever the encryption is offered.
* **The password does not encrypt anything itself.** It opens the key, which is
  random; so it can be changed in a moment, and there can be two ways in. The price
  is that an older copy of the disk keeps opening with the older password.
* **The recovery key has to be typed back** before anything is written. What nobody has
  written down is noticed then, and not on the day it is needed.
* **No program is told a password**, the installer and Settings neither. They say
  what they want, and the system asks.
* **The password of the disk signs somebody in only if it is his as well.** The two
  are looked at one after the other: that somebody can open the disk is no reason to
  open an account.
* **A guess at a disk costs more than one at a user.** Whoever sits before the computer
  is made to wait; whoever has the disk is not, so the work is all there is against him.
* **Signing out closes what the user has opened.** Otherwise a stick that Anna has
  unlocked would be open to Bruno.
* **A sector that cannot be read hides no volume.** The second copy counts for that too;
  before, one bad sector at the beginning would have been the loss of everything.

The firewall is what the user has asked for, who did not want programs to be let out blindly. He has agreed to
it point by point before it was built:

* **It asks on the way out.** Most systems do not, because whoever is asked too often says yes to everything. So a
  program can name its servers beforehand, one answer can be about all of the Internet, and three times no is the end of it.
* **By the name, before anybody hears the name.** Whoever asks later has already let a question out, and a question for
  `the-password-is-1234.example.com` arrives.
* **All of the Internet does not contain the home.** A program that shows web pages needs the one and has no business with
  the router.
* **What the user takes back ends at once.** A rule that holds from the next connection on would be no answer to somebody who
  sees one that he does not want.
* **Whether a network is at home is asked when it matters** and not when the cable is plugged in. Until then it is public,
  which nobody notices who has not opened anything.
* **A program is not told that nobody can reach it.** It could do nothing with that but ask the user to switch the
  firewall off.
* **The log names no server.** It is for every program to read.

## Dependencies

The kernel has ten dependencies outside this repository: the five in this
table before `libm`, four that its users brought and one that swap brought,
which are in the table under *Passwords, swap and encrypted disks* further
down. Two of the five, the font and `zeroize`, are in
every program with a window as well. One more is in programs only, those that
say `float`, and the last three rows are in single programs. HTTPS and the PDF
Viewer have tables of their own:

| Crate | Used for | Why not written here |
|-------|----------|----------------------|
| [`uefi`](https://crates.io/crates/uefi) (without default features) | the calls to the firmware before `ExitBootServices`: Graphics Output Protocol, loaded image, configuration tables, memory map; the types of its services for the calls afterwards, which the kernel makes itself | the UEFI structures and calling conventions are a large, exactly specified interface; a maintained binding is safer than a private copy of it, and most of it is used during a few milliseconds of the boot only |
| [`noto-sans-mono-bitmap`](https://crates.io/crates/noto-sans-mono-bitmap) 0.4 (licence MIT; the font in it has one of its own, see below) | the font: pre-rendered bitmaps of the characters of ASCII and Latin-1, regular and bold, 16 pixels high | a font is data, not code; drawing 189 characters twice by hand adds nothing |
| [`chacha20`](https://crates.io/crates/chacha20) 0.10.2 (without default features; licence MIT or Apache-2.0) | the cipher that makes the random numbers from what was collected | a cipher that is written once more is a cipher nobody has looked at; this one is of the project RustCrypto and has been audited |
| [`zeroize`](https://crates.io/crates/zeroize) 1.9.2 (without default features; licence Apache-2.0 or MIT) | wipes memory in a way the compiler does not leave out: what is typed as a password (in the panel of the system, and in the field for one in a program, as the PDF Viewer has for a locked document) and what it is worked through in, and what the cipher of the random numbers leaves behind | the compiler may drop a write that nobody reads; that it does not is all this crate is about |
| [`smoltcp`](https://crates.io/crates/smoltcp) 0.14.0 (without default features; licence 0BSD) | the TCP/IP stack of the network: Ethernet frames, ARP, IPv4, ICMP, UDP, TCP, and its clients for DHCP and DNS | a stack that has been run against real networks for years is worth more than one written in a few weeks; see [Design decisions](#design-decisions) |
| [`libm`](https://crates.io/crates/libm) 0.2.16 (without default features, with `arch`; licence MIT) | in programs with floating-point numbers only: sine, square root, logarithm and the other functions that `core` does not have, as `duffos_sdk::float::math` | it is of the Rust project itself, in Rust alone, and is what Rust uses where there is no C library; functions like these are right to the last bit only after years of others looking at them |
| [`miniz_oxide`](https://crates.io/crates/miniz_oxide) 0.8.9 (without default features; licence MIT, Apache-2.0 or Zlib) | in Archive and in Backup, by way of `crates/archive`, in Camera, by way of `crates/picture`, and in the PDF Viewer: packing and unpacking what ZIP, gzip and PNG rest on (deflate) | the library that comes with Rust uses the same one, and it has been fed with damaged data for years |
| [`zune-png`](https://crates.io/crates/zune-png) 0.5.3, [`zune-jpeg`](https://crates.io/crates/zune-jpeg) 0.5.17 and [`zune-core`](https://crates.io/crates/zune-core) 0.5.6 (each MIT, Apache-2.0 or Zlib), [`weezl`](https://crates.io/crates/weezl) 0.1.10 (MIT or Apache-2.0), all without default features | in Pictures, by way of `crates/picture`: the insides of PNG and JPEG, and the way a GIF is packed; all of them are in Player too, for the covers, and the one for JPEG in the PDF Viewer and in Camera, whose cameras send photographs | these formats have corners that take years to be found; BMP and everything around the insides are written here |
| [`nanomp3-core`](https://crates.io/crates/nanomp3-core) 0.2.0 (MIT or Apache-2.0) | in Player, by way of `crates/media`: what is in one frame of an MP3; finding the frames, what stands before and behind them, and WAV, FLAC and Ogg Vorbis are written here | the tables and filters of MP3 are long and exactly specified; the crate has no `unsafe` in it, needs neither memory nor a system, and 5,000,000 frames of noise did not end it |

All of them are `no_std`. `uefi` pulls in a few small helper crates for its
types and no further run-time code. The boot manager has `uefi` and nothing
else from outside. `chacha20` brings `rand_core` and `cpufeatures` with it
(each MIT or Apache-2.0), beside `cfg-if` and `zeroize`; it is told to use its
form without vector instructions, which the kernel does not touch
(`.cargo/config.toml`). `smoltcp` brings four small crates with it: `managed`
(0BSD), `heapless` with `hash32` and `stable_deref_trait` (each MIT or
Apache-2.0), beside `byteorder` (Unlicense or MIT), `bitflags` and `cfg-if`
(each MIT or Apache-2.0), which were here before. It is built with a fixed list
of features (`kernel/Cargo.toml`): IPv4 and IPv6 over Ethernet, the sockets for ICMP,
UDP, TCP, DHCP and DNS, and the answer to echo requests; not its way to find an address of IPv6, which is
our own (`crates/net/src/slaac.rs`); no logging, and no floating point. `Cargo.lock` also names the crates of its optional
features (`defmt` and what that needs), which are not built. `uefi` is a
dependency of `crates/bootui` too, which asks the firmware for keys and is part
of the kernel and of the boot manager. The font and `zeroize` are dependencies
of `crates/gfx`, so the programs carry them too. They and the SDK have no other
dependency outside this repository but `libm`, for the programs that ask for
it, what archives, pictures, MP3 files and PDF documents take, for the programs
that open them, what checks a signature, for those that have the feature
`signatures` or `catalogue` (the Installer, `update.app` and `desktop.app`),
and what HTTPS takes, for the library `tls`: the stack and the cipher of the
random numbers are in the kernel alone.

**HTTPS** (`crates/tls`) is the largest body of code from outside: 60 crates in
the library that has it, all of them Rust, and none that runs a C compiler. A
program that fetches something (`curl`, Print, Programs and Updates and
`knock.app` so far) has the
half of the crate that calls the library, and none of them. Those the library
asks for by name are in this table; each is pinned to one version and comes
without default features:

| Crate | Used for | Why not written here |
|-------|----------|----------------------|
| [`rustls`](https://crates.io/crates/rustls) 0.23.49 (Apache-2.0, ISC or MIT), with `rustls-webpki` 0.103.17 (ISC) for the certificates | the protocol, TLS 1.3 and 1.2: what is said in which order, and which certificate is believed | the rules are many, and a mistake in them shows nowhere until somebody looks for it; others have looked at this one for years |
| [`webpki-roots`](https://crates.io/crates/webpki-roots) 1.0.12 (CDLA-Permissive-2.0) | whom Mozilla trusts, about 120 who sign certificates for the web | it is a list, and somebody has to keep it |
| [`aes-gcm`](https://crates.io/crates/aes-gcm) 0.11.1 and [`chacha20poly1305`](https://crates.io/crates/chacha20poly1305) 0.11.0 (each MIT or Apache-2.0) | the two ciphers of a connection | of the project RustCrypto, like most that follow. A security firm looked at both in 2020, in older versions, and found nothing of weight |
| [`x25519-dalek`](https://crates.io/crates/x25519-dalek) 3.0.0 (BSD-3-Clause); [`p256`](https://crates.io/crates/p256) and [`p384`](https://crates.io/crates/p384) 0.14.0 (each MIT or Apache-2.0) | how two that have never met agree on a key; the last two also check signatures | as above; but the curves of the last two were **never audited**, as their authors say |
| [`rsa`](https://crates.io/crates/rsa) 0.10.0 (MIT or Apache-2.0) | checking the signatures under most certificates. The known weakness of this crate is in the half that has a secret key, which no program calls; the build tool does, to sign for Secure Boot on the computer of whoever has the key | as above; audited in 2019, and changed a lot since |
| [`ed25519-dalek`](https://crates.io/crates/ed25519-dalek) 3.0.0 (BSD-3-Clause) | signatures of the kind Ed25519 under certificates; and those of packages and of new versions of the system: the programs that install check them (the feature `signatures` of the SDK), and the build tool makes them | as above; it is of the project that `x25519-dalek` is of |
| [`sha2`](https://crates.io/crates/sha2) 0.11.3 and [`hmac`](https://crates.io/crates/hmac) 0.13.0 (each MIT or Apache-2.0) | sums over what was said, and keys made of them | as above |
| [`once_cell`](https://crates.io/crates/once_cell) 1.21.4 (MIT or Apache-2.0) | keeps what is wrong with a certificate until it is said | `rustls` brings it anyway |

The server that the tests and the scenarios talk to has the same protocol and
the cryptography of
[`rustls-rustcrypto`](https://crates.io/crates/rustls-rustcrypto) 0.1.0-pre.0
(Apache-2.0, ISC or MIT), so that both ends do not have the same mistakes in
the piece that joins the two; it is in no program.

**Most of these licences ask for their text beside a program that is handed
on.** The build tool collects them with every image and every update: it asks
Cargo which crates are in the kernel, the boot manager and the programs, reads
the texts and the names in the folders of those crates, and writes one file,
`/System/Apps/licences.txt`, with the library of Rust and the font in it as
well. *Settings > About > Licences...* opens it, and so does *Licences...* in the
menu of the PDF Viewer. A package has a `licences.txt` of its own, with what is in
that program. A crate without a licence, with one that nobody has looked at (the
list is `crates/licences/src/known.rs`), or without its text stops the build
and is named. `cargo xtask licences` says all of it, with the crates that only
the build needs apart.

**The PDF Viewer** has 38 crates from outside in it: the font and `zeroize`,
which every program with a window has, 34 others from crates.io, and two that
were taken over from there. 12 more take part while it is compiled only. Those
its library asks for by name:

| Crate | Used for | Why not written here |
|-------|----------|----------------------|
| [`hayro-syntax`](https://crates.io/crates/hayro-syntax) 0.10.0 (Apache-2.0 or MIT), which brings readers for the pictures in a document (`hayro-jpeg2000`, `hayro-jbig2`, `hayro-ccitt`, `zune-jpeg`) | the objects of a document, also of a damaged one, and what is locked with a password | the format has thirty years of corners, and most programs that write it have made some of their own |
| [`hayro-interpret`](https://crates.io/crates/hayro-interpret) 0.10.0 and [`hayro-font`](https://crates.io/crates/hayro-font) 0.6.0 (each Apache-2.0 or MIT), **taken over** into `pdf/` of the programs | what a page says, step by step, and the older kinds of fonts | as above. The two want a standard library, which no program here has, and could not be stopped in the middle of a page; what was changed is in `pdf/TAKEN-OVER.md` |
| [`skrifa`](https://crates.io/crates/skrifa) 0.50.0 (MIT or Apache-2.0), [`hayro-cmap`](https://crates.io/crates/hayro-cmap) 0.1.2 and [`hayro-postscript`](https://crates.io/crates/hayro-postscript) 0.2.0 (each Apache-2.0 or MIT) | the outlines of the letters, and which letter is meant | as above |
| [`tiny-skia`](https://crates.io/crates/tiny-skia) 0.12.0 (BSD-3-Clause), [`kurbo`](https://crates.io/crates/kurbo) 0.13.2 (Apache-2.0 or MIT) | lines, dashes, pictures that are turned, and most of the ways in which one thing shines through another; the curves of an outline | a line with dashes, joints and ends has many cases that are easily got wrong. Filling an outline is written here (`pdf/src/fill.rs`): with lines that lead far away from the page, as damaged documents have them, the crate ended the program |
| [`phf`](https://crates.io/crates/phf) 0.13.1 (MIT), [`siphasher`](https://crates.io/crates/siphasher) 1.0.5, [`smallvec`](https://crates.io/crates/smallvec) 1.16.7, [`bitflags`](https://crates.io/crates/bitflags) 2.13.2, [`once_cell`](https://crates.io/crates/once_cell) 1.21.4 (each MIT or Apache-2.0), [`bytemuck`](https://crates.io/crates/bytemuck) 1.25.2 (Zlib, Apache-2.0 or MIT), `libm` | tables that are made while the program is built, sums over names, short lists, and the like, which the two that were taken over ask for; `bytemuck` hands the pixels to `tiny-skia` | the others bring most of them anyway |

The fourteen fonts that a document may use without bringing them are those of
PDFium, by Foxit, under a licence of the BSD kind.

**Passwords, swap and encrypted disks.** `crates/secrets` is in the kernel since
there are users, and `crates/crypt` since memory goes to the disk (see
[Swap](#swap)). Both are also in the programs that make or change an [encrypted
disk](#an-encrypted-disk), *Install DuffOS* and Settings, and in the build tool. Each of
these is pinned to one version and comes without default features:

| Crate | Used for | Why not written here |
|-------|----------|----------------------|
| [`argon2`](https://crates.io/crates/argon2) 0.6.0 and [`chacha20poly1305`](https://crates.io/crates/chacha20poly1305) 0.11.0, with [`base64ct`](https://crates.io/crates/base64ct) 1.8.3 (each MIT or Apache-2.0) and [`subtle`](https://crates.io/crates/subtle) 2.6.1 (BSD-3-Clause) | `crates/secrets`: a key made of a password (Argon2id), the key of a disk wrapped with it, the text that is kept of a password, two hashes compared in a time that does not say where they differ | a mistake in cryptography shows nowhere; these are the crates of the project RustCrypto and of those it builds on, and what comes out of them is held here against the examples of the standards |
| [`aes`](https://crates.io/crates/aes) 0.9.4 (MIT or Apache-2.0) | `crates/crypt`: the cipher of the pages in swap, and of an encrypted disk; the mode around it, XTS, is written here, because the crate for it hands over one block at a time and is four times slower | as above |

`zeroize` is in both of them as well, and in `guard`, `bluetooth` and `registry`,
which have the keys of paired devices for a moment; `miniz_oxide` is in `backup`, by
way of `archive`, and in `uvc`, by way of `picture`. `setup` and `disks` have the
crates of this table, by way of `secrets` and `crypt`, and no others from outside.
None at all have `hid`, `aml`, `audio` and `power`, which the kernel uses, and
`calc`; `catalogue` has only what checks its signature, by way of `pack`, and
`print` only the font and `zeroize`, by way of `gfx`. The ciphers are told, like
`chacha20`, to use their forms without vector instructions, for the kernel and for
programs (`.cargo/config.toml`); without that the compiler gives up on two of them.
The tests of `crypt` compare it with another implementation of the same mode,
`xts-mode` 0.6.0 (MIT).

**The font** is Noto Sans Mono, Copyright 2022 The Noto Project Authors
(<https://github.com/notofonts/latin-greek-cyrillic>), under the
[SIL Open Font License 1.1](https://openfontlicense.org). It is not only in
the kernel and the programs: the build tool turns the same crate, with more
characters and sizes, into the four files
`/System/Fonts/noto-sans-mono-16.font`, `-20`, `-24` and `-32` (318
characters each, 71 to 285 KB). The licence asks to go wherever the font
goes, so its text lies beside them, as `/System/Fonts/OFL.txt`
(`rootfs/System/Fonts/OFL.txt` in this repository).

The build tool and the tests use `smoltcp` as well, with `std`, for the
network the scenarios give a machine (`xtask/src/lab.rs`), and the font
crate for the font files, and one more crate, on the host only:

| Crate | Used for |
|-------|----------|
| [`fatfs`](https://crates.io/crates/fatfs) | formatting and filling the FAT32 file systems of the build tool: the first partition of the disk image, the ISO image, and the volume of the system where `--file-system fat32` asks for it; reading them back in test scenarios; cross-checking the kernel's FAT32 driver in its tests |

The small application that stands for another system in some scenarios
(`tests/stand-in`) is built with `uefi`, like the kernel; it is in no image
of DuffOS.

`fatfs` 0.3.6, the newest release, writes the start of a folder in a way
that every reader at hand accepts and `fsck.vfat` reports as damage: the
entries `.` and `..` each get a long-name entry and so are not the first
two, and `..` names the root folder by its real cluster number instead of
0. The build tool puts that right in every folder after `fatfs` has written
a volume (`xtask/src/fatfix.rs`), and the CI has `fsck.vfat` check the
result. Folders that DuffOS makes itself never had the flaw.

Everything else is written here: memory management, interrupt handling, the
scheduler, the drivers, the code of FAT32, DuffFS and GPT, the ACPI parsers and
the interpreter behind them, the boot manager, the window system, the shell and
the explorer; the loader of executables, the system calls and the SDK, the
registry, the package format with its SHA-256; in the build tool, the partition
tables, the ISO 9660 image and the VMware files. USB support brought no
dependency with it: the xHCI driver, the handling of devices and hubs, the
drivers for keyboards, mice and tablets with what reads their descriptions, and
the mass-storage driver with its SCSI commands are written here, from the
specifications, and so are the driver for NVMe, the start of the further
processors, and the languages. Of the network, the drivers of the adapters, the
SNTP client, HTTP and everything around the stack are written here; the stack
is not, and neither are the protocol and the cryptography of HTTPS. Of the
random numbers, collecting them and deciding when there are enough is written
here; the cipher is not.

The CI uses nothing but GitHub's own actions (`checkout`, `cache`,
`upload-artifact`, `download-artifact`) and programs of the runner: QEMU, OVMF,
`zip`, and for a second opinion `fsck.vfat` on the file systems with FAT32,
`sgdisk` on the partition tables, `sbverify` on the signatures for Secure Boot
and `unzip` on the archives. For DuffFS, which no other system knows, the second
opinion is `duff-read` (`crates/fs/tests/duff_reader`), written from the
document of the format by somebody who had not read the driver.

## Real hardware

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

### What a machine needs

* A 64-bit x86 processor, 128 MiB of memory or more (192 for the live medium), and UEFI firmware
  that starts the stick or disk in UEFI mode (not "legacy" or "CSM"), with
  Secure Boot off (or a DuffOS signed with a key that the firmware knows, see
  [docs/SECURE-BOOT.md](docs/SECURE-BOOT.md)) and a display the firmware
  drives through the Graphics Output Protocol.
* The system, in one of four places:
  * a **USB stick** that `build/duffos.img` was written to (see below);
    DuffOS then keeps its files on the stick;
  * a **SATA disk** on a controller in AHCI mode, that *Install DuffOS* has put
    it on (see [Installing DuffOS](#installing-duffos)) or that the image was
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
  [The network](#the-network) has them all. **None of these has ever been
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

### Writing the image to a USB stick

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
firmware and used by DuffOS for its files (see [Testing](#testing)).

Then put the stick into a socket of the computer, open the boot menu of the
firmware (often F12, F11, F8 or Esc right after power-on) and choose the
stick, in its "UEFI" entry if there are two. If the desktop does not come,
hold F8 down after that, while the stick is being read, for the [choices of a
start](#safe-mode). If that shows nothing, write the word `safe` into the file
`\DUFFOS\OPTIONS.TXT` on the first partition of the stick, on another
computer: DuffOS starts in safe mode then, without a list and without a key,
until the word is taken out. A short list for the first try, and what to note
down if something fails, is in
[TESTING.md](TESTING.md#6-a-first-try-on-a-pc).

**Another computer sees only the first partition of the stick**, the one the
firmware reads. The second one, with the system and everybody's files, has
[DuffFS](#dufffs) since version 0.7, which no other system reads. The log, for
one, is there. There are three ways to what is on it: a DuffOS that copies it
to another stick, with FAT32; `cargo xtask volume read` and `write`, which take
the stick like an image; or an image that was made with
`cargo xtask image --file-system fat32`, whose second partition shows as a drive
elsewhere.

**A DuffOS that runs writes a stick as well**: [Disks](#disks) writes an image,
of DuffOS or of another system, compares what is on the stick with the file
afterwards, and formats sticks for other systems.

If the computer has DuffOS on its disk already, the one that was chosen in
the boot menu runs, with its own files: the stick when it was started from
the stick. (Up to 0.6 the files of the disk were used then; see "Which disk
is the root" in [Design decisions](#design-decisions).)

### Code that has only met an emulator, or nothing at all

Some code exists only for machines that differ from the two virtual ones.
How far each part could be run:

| Code | State |
|------|-------|
| Local APIC in x2APIC mode | run in QEMU with a test build that switches to that mode itself, since neither firmware hands the processor over in it |
| Timer calibration against the ACPI PM timer | run in QEMU on a machine without a PIT |
| Restart and power-off fallbacks (keyboard controller, firmware, triple fault, enabling ACPI mode) | run in QEMU with a test build that skips the earlier methods; partly in VMware (see [Testing](#testing)) |
| ACPI 1.0 root table (RSDT instead of XSDT) | parser tested on the build machine; never met on a machine |
| 5-level paging | run in QEMU only with a kernel that was changed to go from four levels to five by itself, on a processor that needs the careful way into the kernel: twelve scenarios. No firmware at hand turns it on, so the kernel as it is **never** met it |
| Screens with red-green-blue or bit-mask pixel layouts | written, **never run**: both firmwares offer blue-green-red |
| The screen's own size, read from its EDID through the firmware | the reading of an EDID and the choice by it are tested on the build machine; on a machine **never run**: neither firmware passes an EDID on, so both get the size for a screen that says nothing |
| What the start has to know, read through the firmware's file system before the kernel has one of its own | run in QEMU from `\DUFFOS\SETTINGS.TXT`, with the system on FAT32 and on DuffFS: a file that is damaged, missing, or of a version to come, one that cannot be written, one that says something else than the registry, and a live medium. In VMware only the way before that, which read the registry |
| xHCI: SuperSpeed, high-speed and full-speed devices; a controller with USB 2 ports only; two controllers; devices plugged in and pulled out; a request that is refused; a disk that fails, stops answering or disappears | run in QEMU; the controller, a disk and a keyboard also in VMware, whose controller and devices are another implementation (see [Testing](#testing)) |
| xHCI: taking the controller away from firmware that still uses it ("USB legacy support") | written, **never run**: the firmware of QEMU and that of VMware have let go of the controller by the time the kernel runs, although both had used it to start DuffOS from a USB disk |
| xHCI: controllers with 64-byte contexts, and controllers that ask for memory of their own (scratchpad buffers) | written, **never run**: the controllers of QEMU and of VMware have 32-byte contexts and ask for none. Many real controllers differ in both |
| USB hubs: up to five in a row, a disk with the system behind one, one that is pulled out in the middle of a request | run in QEMU, whose hub is a USB 1 one with full speed. High-speed and USB 3 hubs, and hubs that misbehave (too much current, a port that never gets ready, a change that is reported for ever), were played by a program outside this repository. **Never run**: a real hub; a slow keyboard behind a fast hub, which needs help from the hub (its "translator"); a disk behind a USB 3 hub; the hubs of VMware |
| USB devices with several parts (a headset, a receiver for a keyboard and a mouse), and what a device says about itself beyond 4 KiB | tested as bytes on the build machine; real ones were **never** seen |
| Low-speed devices, which many keyboards and mice with a cable are | written, **never run**: the emulated keyboards and mice are full-speed or high-speed. The code differs from that for full-speed devices in the packet size it starts with |
| A SuperSpeed port that needs a second, "warm" reset | written, **never run** |
| A disk that refuses a transfer on a bulk endpoint (a stall), and the recovery from it | written, **never run**: QEMU's disk reports its failures in the status of the command. The same recovery on the control endpoint was run |
| USB disks larger than 2 TiB | written, **never run** |
| Card readers, with a card, without one and with two slots; cards and sticks whose switch against writing is on | run with a reader that is played in the emulator, which changes its cards at the worst moment; **never run** with a real one |
| How deep the processors rest, and the choice of their speed | the first way to rest (`mwait`) runs in QEMU, and the choice of the others is tested with the answers of a laptop on the build machine; a deeper one and a speed that is set: **never run**, and what it saves was never measured |
| The clock that does not tick while nobody works | run in QEMU for 25 minutes without anybody: as right as the clock outside to a second, and nobody waited too long; **never run** on a real computer, nor for a day |
| More than eight xHCI controllers, a controller that fails while it runs | the lines of the log exist; **never run** |
| Network adapters of Intel that the driver `e1000` knows, but for the 82540EM, the 82545EM and the 82574L: 80 models, from the 82571 to the I219 of the newest chipsets | written from documents, **never run**. What the driver does for a chipset alone was run in QEMU against an 82574L (a test build takes it for an I219), its interrupts included, which shows that it is in nobody's way, and no more. So was emptying the rings before an I219 is reset, without which such an adapter can hang the computer |
| Network adapters of Intel that the driver `igb` knows, but for the 82576 with one adapter on the card: 82576NS, 82580, I350, I210, I211, I225, I226 | written from documents, **never run**, nor their interrupts, which the I225 and the I226 have in other registers. What is for the I210 alone was run in QEMU against an 82576, in the same way; what puts the clock of an I210 or I211 right is tested against a made-up adapter |
| Realtek's network adapters on PCI Express (RTL810xE, RTL8111, RTL8168) | written from what other systems do, **never run** on one: QEMU has the RTL8139C+ only. Their steps were run against a made-up chip on the build machine. No Realtek was ever heard to interrupt by message; if the message does not come, the log warns and the adapter is looked at instead |
| Realtek's RTL8125 (2.5 Gb/s) | written from what other systems do, **never run**; the part with the least behind it. If it does not work on a real computer it is taken out again |
| A controller for disks, USB or sound that was left asleep (D3), and a bridge | the sleep is played in QEMU by a test build, for its controllers have none that would forget anything; **never seen** on a real computer |
| A network adapter that was left asleep (D3); keeping the link to one from going to sleep (ASPM) | waking is run in QEMU; what a real adapter forgets in its sleep was not seen. That the setting of the link changes was **never** seen: QEMU's is read only |
| A link at 10 or 100 Mb/s or at half duplex; a network adapter that does not come out of its reset | written, **never run**: the adapters of QEMU and VMware report 1000 Mb/s, full duplex |
| An adapter whose registers hold no address, so that its EEPROM is read | read once, in QEMU, from an 82540EM whose EEPROM holds no address that can be used either; an adapter that got its address from there was **never** seen |
| Interrupts by a line of a PCI device | run in QEMU with the adapters 82540EM, 82545EM and 8139C+, and with a test build that takes the messages from AHCI, NVMe, xHCI and the other adapters: a line that several share, one behind a bridge, one where nothing arrives, and one that a device without a driver pulls without end. **Never run**: a real board, where the way through its tables is longer (two bridges in a row, a line that has to be switched on first), and the first Realtek models for PCI Express, which need it |
| The programs in the tables of the firmware (AML) | run in QEMU with its own table of 8 KiB, and with tables written for it: one that reaches for the kernel, the interrupts, the screen and the disks, ones that never end, one that is damaged, devices that are switched on and off, events, a method before the power goes. **The tables of a real computer were never run**: they are thirty times as long, talk to the embedded controller all the time, and may hold a lock that the kernel waits for. If a computer stops or misbehaves right after the list of its PCI devices, `acpi=off` is the first thing to try |
| The power button, the lid and the other events of the firmware | run in QEMU: the button as its monitor presses it, and a processor that is put into the running machine; everything else with tables written for it (`tests/acpi/laptop.asl`, `events.asl`): buttons that are devices, a lid, an event without end, a method without end, a line that somebody pulls for ever. **Never run**: a real board; a second block of registers for events, or for the button; a computer without these registers (*hardware-reduced*), as some tablets are, on which the button is not listened to |
| The embedded controller of a laptop | QEMU has none. What it says and is told was run against one that two devices of QEMU play together, with tables written for it: one that answers, one that never does, one that reports without end, one that reports and has nothing to say, one whose ports belong to somebody else. **No real one was ever asked**, and that the lid or the battery of a laptop works through it was never seen |
| The battery, the plug, the temperatures, the fans and the brightness of the screen | run in QEMU with tables written for it (`tests/acpi/laptop.asl`, `batteries.asl`, `plug.asl`): one battery and two, one that counts in mAh, one that is taken out, one that never answers, a package that is too short, the way from 10 to 1 % with work that is not saved, a minute of too much heat, a screen that does not follow, the keys for the brightness on a USB keyboard and those of the firmware. **No laptop has ever run it**: whether its battery says what the specification has it say, how old a reading is, whether one press of a key is one level or two (the firmware of some changes the brightness as well), and screens whose firmware has no program for it, which have no brightness here |
| Sound with Intel HD Audio | heard in QEMU, from two kinds of controllers and three of codecs, by a program that looks for the tones in what was played: several programs at once, a controller that has only a line to interrupt with, one that disappears in the middle, a panic. QEMU's codecs have two or three parts; those of real computers have thirty, sockets that say what is plugged in, and amplifiers that have to be switched on. How a way is found through those is tested with made-up ones on the build machine. **No real codec was ever met**, and neither was VMware's. How long the mixer lasts without a gap was not measured on a computer that is not busy with other work |
| The volume, its keys and the choice of the output | run in QEMU with one output and with two, with keys on a PS/2 and on a USB keyboard. QEMU can neither pull a plug nor has headphones, so **that the sound moves with a plug, and that headphones have their own volume, was never heard**: the choice is tested on the build machine. The keys of a laptop often come from its firmware, in ways nobody here has seen; a key for silence that never says it was let go is served as one was described |
| Player, and the reading of sound files | heard in QEMU: songs of WAV, FLAC, MP3 and Ogg Vorbis that were made for the tests, one after the other without a gap, beside a program that computes without a rest, and from a disk that gives 40,000 bytes a second; and files that are cut off, damaged, hollow, or lie about their length. On the build machine the reading was compared with `ffmpeg`, and one frame of MP3 with 5,000,000 of noise. **Nobody has listened to it**, on no real computer, and no album of anybody's was played with it |
| Another size of the screen while the system runs | run in QEMU with `VGA`, `bochs-display` and `vmware-svga`, also with an adapter that refuses and with a panic in the middle. **Never run**: VMware itself, VirtualBox and Xen, for which the drivers follow the public descriptions (steps in `TESTING.md`, section 5) |
| Interrupts by message (MSI, MSI-X) | run in QEMU with the AHCI controller, NVMe, xHCI and two network adapters (82574L, 82576), and with messages that are lost on purpose. How the chipset of a real board takes them was never seen, and neither was VMware |
| NVMe disks | run in QEMU, with one and several disks and namespaces, a block that cannot be written, a disk that stops answering, small requests and lost interrupts; and with a controller made up for it, outside this repository, that misbehaves in every way that came to mind. A real one was **never** tried, nor VMware's |
| Several processors | run in QEMU with two to eight, under emulation: processors that are not alike, places without a processor, half a minute in which four get in each other's way as much as they can. **Never run**: a real computer; a firmware that leaves processors in an odd state; two kinds of cores in one processor; more than eight; hardware virtualization. A processor that does not answer was made with a changed kernel; that there is no free page below 1 MiB is read and not run |
| Counters of two processors that do not agree; the clock that makes up for lost ticks | tested on the build machine, and run in QEMU, whose counters agree. A computer whose time-stamp counter changes its speed was never seen |
| The guards against processors that guess (Spectre and its relatives) | which processor needs what is tested on the build machine, with what the makers say about their models. QEMU offers nearly none of the registers for it, so **most of what is switched on was never switched on**; that the guards close anything has not been measured, which would take a real computer and an attack. Some hypervisors refuse such registers |
| The careful way into the kernel, for processors that are open to Meltdown or need a guard on every way in | run in QEMU on processors of three kinds that need separate page tables (Nehalem, Haswell, Skylake), with one and with four: a program reads twelve parts of the kernel and finds no page where it needs none; tens of thousands of interrupts that nothing can mask came between nearly any two of its instructions; and each of six mistakes that were made in it on purpose was found. The guards on the way itself (IBRS, `verw`) were run with a test build only, which takes another register for the first and does nothing by the second. **Never run**: a real processor, and what it costs there; hardware virtualization |
| The panel in which the system asks for passwords | run in QEMU with every question there is, in English and Italian, on the smallest screen, over programs that never rest, and before there is a desktop. Signing in, the lock, the changes to the users, the rights of an administrator and what a program may do go through it |
| What a program may do, and the files the user points at | run in QEMU with samples that ask for one word, for several, for none and for more than they had: every call with a yes, with a no and without a question, a yes that is taken back while the program works, two users, a computer without accounts, safe mode; files that are opened, dropped, pasted and chosen in the panel of the system, with the mouse and the keys, on the smallest screen and in Italian. A camera was given to a copy of the program *Camera* that was no program of the system, refused, allowed, and taken back while it was on. **Never run**: a printer or another USB device with a program that is not of the system. Nobody outside of this project has written a program that asks for anything |
| Whose files are whose | run in QEMU on DuffFS, where each file has an owner and rights, and on FAT32, where the folder says it: two users, one of them an administrator, a computer without accounts, and a stick that comes from another computer. On the build machine every question was asked for every kind of file and of user. Another system does not ask at all |
| Swap | run in QEMU, nearly always on SATA disks: more programs than there is memory for, a disk that refuses to write or to read a place, one that is slow, one that stops answering, a panic on the way, and a disk that was searched afterwards for what had been in memory. Encrypted and written, about 9 MiB went out in a second there, and all of that time is the cipher. **How fast it is on a real computer, and whether the desktop stays usable meanwhile, nobody knows** |
| The registers of a program: AVX-512; the exception for a mistake in SSE | written, **never run**: QEMU emulates no AVX-512 and never raises that exception (`faults.app sse` is there for a real processor). Programs that calculate with SSE2 and AVX2 were run in QEMU (`curves.app`) |
| Which disk the system was started from | run in QEMU with SATA, NVMe and USB disks, behind a hub too, and with copies of one disk. The way a real board, or VMware, names its disks was never seen; if the kernel does not know it, the log has it in full |
| The boot manager, and going back to the version before | run in QEMU with OVMF, on disks that the build tool made: the first start, a new version that works, one that panics, one that resets the computer before its first line, one that stands still, a damaged record, a disk that refuses the write, and another system beside. **No real firmware** has ever had an entry made by it or started one; some of them sort their entries anew or forget them. The other system was a small program that plays one, never Windows. Since then *Install DuffOS* makes the entry on the running system, in the same firmware |
| Versions that bring their programs, and the way back with them | run in QEMU: an update that works, one that panics, one without its programs, one whose note the disk refuses, a reset right after the programs have changed places; the power cut at every write of the first start of an update, by hand; and on the build machine at every write on FAT32 and DuffFS, on a disk that writes in any order. The version that comes is always the present one with another number. **Never run**: two versions that really differ, a real disk that loses its power, a firmware that starts `BOOTX64.EFI` whatever its entries say, an EFI partition that is full (tested on the build machine only) |
| The file of a new version, and taking it | run in QEMU with a key of the tests, on FAT32 and on DuffFS: an update that is taken, started and proves itself; one that is damaged, one whose signature is wrong, one that somebody else has signed, one that is older; no room, two at the same moment, the power cut three times on the way, and a build that knows no key. On the build machine the power was cut at every write. **Never run**: an update between two versions that were published, with a real key; giving up the version before because the EFI partition is too small; a real disk |
| Memory that runs out | run in QEMU: a program that fills the memory in two threads while the kernel takes the rest, with one and with four processors; six programs ended one after the other; requests of the kernel that are refused from the hundredth on, or one in twenty, and by hand three in ten for ten minutes, while programs, files and windows are in use, also with the system on DuffFS; with several programs whose code would not come back with one of them; and, with a kernel changed for it, every small request of two dozen other scenarios, the network and the hubs among them. **What nobody has seen** is a day of ordinary use on a computer with little memory. A megabyte of small requests at a moment in which nobody can wait is still a panic |
| Secure Boot | run in QEMU with OVMF: a kernel that nobody has signed is refused, one that is signed with the key the firmware knows starts, is installed and is updated, and one with another key or a damaged signature is refused; `sbverify` agrees with the signatures. The guide was gone through by hand in the setup of OVMF, both ways. **Never tried**: the firmware of a real board, whose setup has other words and may not read the file; a real Windows beside it, which may ask for its recovery key; the commands of the guide on Windows |
| Random numbers of the firmware | run in QEMU, whose firmware passes on what a device of the machine gives. That a real firmware has a generator, often in the chip that holds its keys, was not seen |
| What a power cut costs | tested with virtual machines that are switched off, and on the build machine with a disk made up for it, which writes in any order until it is told to empty its cache. A real disk that loses its power was **never** tried |
| The choices of a start, and F8 | run in QEMU with a PS/2 and a USB keyboard, from a slow and from a fast disk, from a CD and a stick, and without a screen, on the terminal at the serial port. On a real board **never**: whether it has the keyboard ready that early (with *fast boot* some do not), and whether it keeps F8 for a list of its own. A firmware without a console, one that does not take the wish to show its settings and one that does not offer them were **never seen** |
| Safe mode | run in QEMU. It leaves the network, the sound, the further processors and the look aside on every computer; that this helps on one that does not start otherwise was **never** seen |
| What the next start does, asked for before it | run in QEMU with OVMF, on a disk with the boot manager, on one that an image was written to and from the ISO image: each wish, one that takes the place of another, the power cut in the start that was asked for, a disk that refuses the write once or always, a file that is damaged, a new version that waits. **Never on a real board**: whether its firmware can overwrite a file, whether it shows its settings when it says that it does, and one that does not take that wish out itself, which would show them at every start |
| Programs at another address each time | run in QEMU. Nothing in it depends on the computer but the random numbers; **never run** on a real one |
| Code that several programs have in memory once, and the library `tls` | run in QEMU with one and with four processors: copies that end in four ways while the first one uses the same pages, two that start at the same moment, memory that runs out at every page in turn, a file that is replaced while programs have it, a library that is missing, older or something else. **Never run** on a real computer, nor with more than four processors |
| Threads of programs | run in QEMU with one and with four processors: eight threads that do everything at once, programs that end in the middle of calls a hundred times, memory that is taken away under the kernel's hands. **Never run**: a real computer, where the base of the segment FS and the interrupts to other processors are what to look at first |
| Several windows of one program | run in QEMU, with the mouse and the keys, and with as many as there can be on the smallest screen. **Never** in VMware, and never with a hand on the mouse |
| Disks as such, for programs of the system | run in QEMU on SATA, NVMe and USB disks, also with sectors of 4096 bytes, one that is pulled out while it is written to, and a program that is ended while it writes. *Install DuffOS* writes with nothing else. **No real disk** was ever claimed |
| DuffFS, the file system of our own | the driver, the check and the repair ran on the build machine with the power cut at every moment, requests that fail, and hundreds of thousands of volumes damaged at random, which a second reader looked at as well. The whole system ran on it in QEMU, on SATA, NVMe and USB disks, and the power was cut at every single write of whole sessions. **No real disk** ever had such a volume. What the journal is for, a disk with a cache of its own that writes in another order or lies about it, QEMU does not have |
| Damaged partition tables, boot sectors and file allocation tables | run in QEMU with sectors that were filled with zeros, and on the build machine with thousands of volumes damaged at random, and the power cut at every moment of the repair. A real disk that loses sectors was **never** seen |
| The repair of a damaged FAT32: folders, lost files, chains that cross | run in QEMU with volumes that were damaged on purpose, twice in a row, with a repair that was cut off, and with disks that do not write or do not read a sector, on which nothing is repaired and everything can still be copied; on the build machine with thousands damaged at random, the power cut at every write of the repair, and `fsck.vfat` as the judge of what comes out. **Never run**: a stick that a real computer has damaged, or one that Windows has repaired half |
| Disks with sectors of 4096 bytes | run in QEMU on NVMe and USB, also with volumes that were made for the other size, and repaired; on SATA only with a controller made up for it, because QEMU has no such disk. A real one was **never** tried |
| Installing DuffOS onto a disk | run in QEMU, from the ISO image and from a disk, onto SATA, NVMe and USB disks, also one with sectors of 4096 bytes: alone on a disk, beside another system, and as a repair; stopped, cut off while the files are copied, while the boot files are written and while a disk is erased, the disk pulled out in the middle, and somebody else at work on the same sectors. Where it went beside something, every sector outside the plan was compared afterwards. The volume it makes has DuffFS since the sixth wave, with a partition for swap beside it; a disk with an older version is brought to the one of the medium, and one that is damaged is repaired first. On the build machine the power was cut at every single write and the disk failed at every one, and Linux's programs find nothing wrong with the result. **The Windows and the Linux beside it were made for the tests**: their partitions and files, with a small program that plays the other system. **Never run**: a real Windows or Linux beside it, a real firmware that is to take the entry, a real disk. Try it first on a disk that may be lost ([TESTING.md](TESTING.md#6-a-first-try-on-a-pc)) |
| Users: signing in, the lock, signing out, a home for each, the page *Users*, an administrator who is asked | run in QEMU with one processor and with four, in English and Italian and on the smallest screen: the first user and the last one, wrong passwords over a restart, a lock with the memory full, two sessions one after the other and what is left between them, a damaged list, two programs that change the users at once, the power cut while the first one comes; one who is no administrator in each of the programs that ask, with yes and with no. **Nobody has lived with it**, on no real computer; and how long a password takes on one was not measured |
| Volumes beside that of the system, and sticks that come and go | run in QEMU with disks of up to 1 GiB, FAT32 and DuffFS, with a GPT, an MBR and no table: pulled out while something is copied, two hundred times in and out, on a hub, while the computer is shut down, with a disk that fails or says nothing any more, damaged, and with tables and folders that mean harm; the power cut at every write with two volumes open; and with the mouse, opened, closed, checked, repaired and copied to in the File Explorer, and pulled out under the windows of five programs. **No stick from a shop was ever in it**, no card reader, no stick with a lock (which is noticed only when something is saved), no disk of today's size |
| Signed packages | run in QEMU with the key of the tests: a maker who is known, one who is not, one who is trusted from then on, no signature, a wrong one, somebody else who wants to replace a program. On the build machine every bit of a key, a sum and a signature was changed, and signatures of OpenSSL were read. **There is no real key yet**, and the passphrase was never typed on Windows |
| The report of a panic on the disk | run in QEMU on SATA and NVMe disks, with a page fault, a stack that ran over, a lock that was held, a disk that hangs and a sector that cannot be written. After a panic **no real disk** was ever written to |
| The variables of the firmware, read and written while the system runs | run in QEMU with OVMF, also where only code in system management mode can write them, and with a firmware that is made to crash or to stand still. On a real board **never**: some of them fail there, which is what `/System/firmware.txt` is for |
| Mice, keyboards, tablets and touch screens that describe their own reports | run in QEMU with its mouse and its tablet, and with devices of the build tool that no emulator has: a keyboard without the boot protocol, a touchpad, and a device that is wrong in 30 ways. A real one was **never** connected; how touch screens and pens of other makers describe themselves is tested as bytes on the build machine. VMware's mouse should work now, and was not tried |
| The layouts of the keyboard | written down from those of Windows and compared with those of Linux. The Italian and the American ones were typed in QEMU; the British, the German, the French and the Spanish one were typed on the build machine only. No keyboard of any country was at hand |
| USB: transfers of up to 1 MiB, streams, other settings of an interface | the long transfers run in QEMU with every disk at the speed of USB 3; the streams with a loudspeaker, a headset and a camera, and with a network adapter by a trial in a test build. **Never run**: a real controller, streams at the speed of USB 3, a controller that has no room for a stream |
| HTTPS | run in QEMU against the server of the build tool, which shows good certificates and bad ones of every kind, and on the build machine against OpenSSL and seven servers of the internet. DuffOS itself has **never** spoken to a server of the internet over it |
| Setting the clock of the computer | run in QEMU; a clock that counts to twelve, one that does not count in decimal digits, and one whose battery is empty are tested on the build machine or read only |
| Pictures and archives | run in QEMU with files of other programs: 23 archives, three of which mean harm, and pictures made for the tests, damaged ones among them. That a photograph of 12 million pixels is there in a second or two was measured on the build machine; how long it takes on a real computer with a slow disk was **never** seen |
| Printing | run in QEMU into PDF files, from Notepad and from the PDF Viewer, also onto a disk that is full; the files were read back on the build machine (so many pages, on that paper), where other programs have read, dot by dot, what the same code writes |
| Printers on the network | run in QEMU against printers that the build tool plays: with IPP, with IPP over HTTPS, one that only listens on port 9100, one without paper, one that is busy, one that hangs up in the middle, one that never answers, one that answers nonsense and one whose answer has no end; what arrives is read again by the build tool: so many pages, on that paper, in colour or grey. **No real printer was ever spoken to, and nothing was ever printed on paper.** The likeliest trouble: the second side of a sheet turned the wrong way, a printer that wants a job made before the document comes, one that insists on a certificate of its own, and margins |
| Printers on a USB cable | run in QEMU against printers that the build tool plays at the speed of USB 1: PCL, PostScript and IPP over USB, one that knows only its own language, one that talks rubbish, one that always says it is not ready, a slow one; no paper, *Cancel*, the cable pulled in the middle. **Not one byte has gone to a real printer.** Never run: packets of USB 2 and 3, a printer behind a hub, one without a serial number that changes its port, a paper jam. What to try is in [TESTING.md](TESTING.md#6-a-first-try-on-a-pc) |
| Headsets and loudspeakers on a USB cable | heard in QEMU, from its loudspeaker (USB audio 1.0) and from a headset of the build tool: 1.0 and 2.0, a clock that is too fast and one that is too slow, 44,100 frames a second, a converter, one that says nonsense, one that stands still; plugged in and pulled out while something plays. On the build machine three devices with every byte of what they say about themselves changed. **No real device was ever heard.** Never run: one at 12 Mbit/s behind a hub for 480, as in nearly every docking station; a bus that has no room for it; USB 3 |
| USB devices for programs | run in QEMU with a device that sends back what it gets, and with printers, all played by the build tool at the speed of USB 1: bytes both ways, a device that refuses, one that never answers, one that takes a part only, one with more interfaces than a program can have, one that is a keyboard as well, one that is pulled out in the middle, and a program that is ended with a transfer under way; and with the camera of the build tool, which sends at a steady pace, at the speed of USB 2 too. **Never run**: a real device of any kind |
| The PDF Viewer | run in QEMU with ten documents made for it: one of 26 pages, one of 2,000, one with a password, a plan, two that want all the memory or all the time there is, one with 400,000 letters in one place, three that are damaged or none, and with nine of those that its library is tested with: five were written by a browser, an office program and a library for reports, the others were put together for what those programs do not use. Its library met more than a hundred thousand documents that were damaged at random, on the build machine. **How fast it is was not measured** on DuffOS, and nobody has opened the documents he has at home with it |
| Programs and Updates, and the catalogue | run in QEMU: versions from a file, with the disk that fails, the volume and the EFI partition full, stopped, closed in the middle, by keyboard and mouse, and the way back; and from a server that the build tool plays, over HTTP and HTTPS: programs and versions, one that hangs up, falls silent, sends something else or has a catalogue that is wrong, older or somebody else's, the check once a day. **There is no catalogue anywhere yet**: a real server, one that sends the program on to another before the file comes, as GitHub does, and a file of 31 MB over a slow line were never tried |
| Recovery, and the repair of the start | run in QEMU with OVMF: a kernel that is gone, one in a sector that cannot be read, a boot record that is damaged or cannot be written, the power cut in the middle of the repair, settings that keep a computer from working, a list of users that nobody can read, Secure Boot with a key of the tests; on two sizes of the screen, in both languages. On the build machine the power was cut at every write. **Never on a real board**: what its firmware does with an entry that is written anew |
| Disks | run in QEMU: a new disk with FAT32 and DuffFS, one beside Windows and Linux whose other sectors were compared afterwards, a stick that was open, one with sectors of 4096 bytes, images made and written, a partition table that is damaged, a stick pulled out at every moment that came to mind, and the disks that it refuses; Linux's programs find nothing wrong with the tables and the FAT32 volumes. The Windows and the Linux were made for the tests. **No real stick** was ever formatted or written: one that lies about its size, a slow card reader and a computer that starts from a stick written here are what to try |
| Cameras on the USB | run in QEMU with a camera that the build tool plays: YUY2, NV12 and MJPEG, at the speed of USB 1 and of USB 2, by packets and in bulk, up to 640 by 480 and ten pictures a second, two of them, one that is pulled out, one whose pictures arrive damaged, one that sends nothing, one that talks rubbish, one that refuses, and one that sends only H.264; the sign, also over the lock. Larger pictures and every bit of what a camera says about itself were tested on the build machine. **Not one picture of a real camera has been seen by DuffOS.** Never run: 30 pictures a second and 1280 by 720, USB 3, a camera behind a hub, one that shares the bus with others, one that needs to be treated in a way of its own, as lists of other systems have hundreds. Whether its light goes on and off with the picture nobody has looked at. What to try is in [TESTING.md](TESTING.md#6-a-first-try-on-a-pc) |
| The guide of the first start | run in QEMU after an installation in QEMU: by the keyboard alone and by the mouse alone, put off, gone on with after the power was cut in the middle, with and without an account, with a full disk, for somebody who is no administrator, after signing out, in Italian on the smallest screen, and on systems of before, which it leaves alone. **Nobody has met it on a computer of his own** |
| Summer time, and the clock of a computer that another system uses too | the changes of 54 lines of places until 2040 compared on the build machine with the time zone database, second by second around each of the 616 changes; in QEMU both changes in Rome, a restart in the hour that comes twice, and by a time server in Sydney. That Windows on the same computer changes the clock is played by a test, from what the registry says. **Never run**: beside a Windows that runs, or on a computer that was off in such a night |
| Backup | run in QEMU: onto FAT32 and DuffFS, onto a stick and a second disk, with 4,000 files, over days, onto a disk that is full, closed, pulled out, away, or damaged; the power cut in the middle; a system whose own disk is damaged; two computers with one name; two users, and all of them by an administrator. What comes out was put together and compared by `gzip` and `sha256sum` of Linux. **No file of anybody's was ever saved with it**, on no real stick; how long it takes for a home folder of many gigabytes nobody knows |
| Painting only what has changed | run in QEMU with every picture painted a second time in the other way and compared, in more than twenty scenarios, and on the build machine with 960,000 pictures of desks put together by chance: no pixel different. What was saved is counted in pixels. **How long a picture takes on a real screen was never measured**, and neither was how fast the way to a real graphics card is; the screen of the emulator is ordinary memory. How to measure both is in [TESTING.md](TESTING.md#6-a-first-try-on-a-pc) |
| Touchpads on USB | run in QEMU with a pad that the build tool plays: a good one, one that sends its fingers in several reports, one that refuses to be a touchpad, one that sends rubbish in between, and all of them pulled out while something was pressed. **A real one was never connected, and no hand has tried how it feels**: the speeds, how long a touch is a tap, how far two fingers go for a line. All of that are numbers at the top of `crates/hid/src/touchpad.rs` |
| Touchpads and keyboards of laptops, on I2C | run in QEMU with a controller and a pad that the kernel of a test plays, by the same hand and from the same sources as the driver; the tables, the search, the interrupts and the desktop were the real ones. **No real controller and no real pad was ever used**, no document of the controller was at hand, and the clock where the tables say nothing, the private registers of Intel's chipsets, and whether AMD's controllers interrupt by the line that the tables name, are guesses that a laptop decides. What to look at is in [TESTING.md](TESTING.md#6-a-first-try-on-a-pc) |
| Bluetooth | run in QEMU with an adapter that the build tool plays, and eight devices around it: found, paired in each way there is, typed on, away and back, over a restart, on the panel for signing in; and some that lie, fall silent, have too short a key, use the address of another one or stop encrypting. Compared chapter by chapter with the published specifications. **No real adapter was ever asked**: whether commands and events look like this on a stick from a shop, the radio, the timing, and the habits of real keyboards |
| An encrypted disk | run in QEMU on SATA, NVMe and USB disks, with sectors of 512 and 4096 bytes: installed, alone and beside another system, started with the password and with the recovery key, on a screen of 640x480 and in Italian, with a keyboard on USB; the password changed, and a disk that fails while that is written; the power cut in the middle of a session, bad sectors where the key is kept, a partition that somebody has formatted over it; a panic, whose report may not be readable on the disk. In some of these the memory of the machine was looked through for the password and for the key of the volume. The place where the key is kept was computed once more by another program from its description. **No real computer was ever asked for the password of a disk**: how long a guess takes there, how much a fast disk loses, and whether every keyboard is there at that moment, nobody knows. And nobody from outside has looked for a way in |
| The network: a DHCP server that refuses a renewal, two name servers of which the first is silent, a time server whose answer is wrong (a "kiss of death", a clock that is not set), more than sixteen machines on the cable | the lines and the paths exist; the SNTP answers are tested on the build machine; on a machine **never run** |

### What is still missing

* A run on a real computer, above all: see everything in the table above
  that says *never run*.
* The older USB controllers (UHCI, OHCI, EHCI), which a PC from before
  about 2012 would need.
* What a touchpad of a laptop needs to interrupt: a driver for the pins of each
  chipset, at which its line ends. Until then it is asked again and again. Pads
  behind SMBus go on as PS/2 mice, and screens behind Intel's touch host controller
  are not used.
* Bluetooth Low Energy, which many mice and keyboards of today speak and nothing
  else; the files that most adapters in notebooks want from their makers; headphones,
  telephones and files by Bluetooth.
* SATA controllers in RAID mode.
* Network adapters of other makers than Intel and Realtek, adapters on the
  USB, and Wi-Fi.
* A signature by Microsoft on the kernel, for computers whose Secure Boot can
  neither be switched off nor be given another key.
* What the tables of the firmware know about and no driver uses yet: slower or
  faster processors. The brightness of a laptop whose tables have no program for it.
* Sound over the cable to a screen and from a microphone, and the amplifiers of
  laptops that only their makers know how to switch on.
* The keys of DuffOS, without which no update can be taken and no package is
  one of the project; and an address with a catalogue behind it. What fetches
  from there, and the window for it, exist and wait for the two.
* exFAT, which large sticks come with.
* A way to encrypt a disk that is in use, a stick that is encrypted without a DuffOS
  on it, more than one password for a disk, and a repair of an encrypted DuffOS from
  the medium.
* Films from a camera, and what a camera sends as H.264.
* Printers on the network that are found by themselves.

## Testing

See [TESTING.md](TESTING.md) for the test layers and the manual checklist.
In short:

* `cargo test`: 4556 tests of the hardware-independent crates, of the SDK and
  of the build tool on the build machine (and 9 of the tool in `DuffOS Apps`),
  among them the FAT32 driver against an independent implementation, with power
  loss and disk failures at every single write (renaming included); the text
  behind Notepad and every text field; what the File Explorer shows of a folder
  and how it copies, moves and removes; the size a screen names in its EDID,
  the choice among the sizes on offer, and the settings text; and everything
  about USB that can be said without a controller: requests, descriptors, the
  structures of xHCI, the reports of keyboards and mice, SCSI commands. For
  phase 4: the reader of executables with every way a header or a part can be
  wrong and a file cut at every length; the registry, with its text cut at
  every place; the package format, and an installation, an update and an
  undoing cut off after every single step. For phase 5: the text of a shortcut,
  with every text that is none; the grid the icons stand in, and which icon
  keeps which cell on screens of every size; where icons that are dragged or
  stepped together come to stand; several things chosen at once, with the words
  for them; and the Recycle Bin on a volume in memory whose power goes after
  every single write: whatever was being deleted, brought back or removed is
  then in one place, listed or gone, and tidying takes away what is left over
  and nothing that was deleted; and the rules of a drag: the pointer over a
  window and off it again, an answer that counts only while the pointer is over
  its window, letting go with an answer and without, Ctrl on the way, Escape, a
  window that closes under what is carried, and the buttons of the taskbar. For
  phase 6: addresses, masks and an address by hand that has to make sense;
  every day of four centuries to seconds and back, and the zone a clock stands
  for; the SNTP packet; HTTP as far as `curl` goes, with heads and bodies in
  pieces; the registers and descriptors of the network adapter; the five
  commands of the network against a made-up network in every state; and the
  network of the scenarios itself, which a guest made of `smoltcp` asks for an
  address, names, the time and files, on a clock the test moves. For phase 7:
  the power cut at every moment while files are written, and replaced, on a
  disk that writes in any order until it is told to empty its cache; when a
  volume is written out; partition tables written and held against those of
  `sgdisk`, FAT32 file systems made in many sizes, sectors of 512 to 4096
  bytes; who gets which interrupt; the order of locks; whose turn it is to show
  the log; what a processor says about its registers; the queues, commands and
  answers of NVMe; the registers and descriptors of 110 network adapters, and
  the steps of Realtek's against a made-up chip in 19 versions; what random
  numbers are made from and when that is enough; the font files; the contrast
  of the two palettes; the texts of a language, with every text of the system
  that has none; what a USB device and a hub say about themselves, right, wrong
  and cut off; which disk is the root, for every way a firmware can name it;
  the record of the last starts and the files of the EFI partition, whose power
  is cut at every moment too; a volume whose boot sector, partition table or
  file allocation table is damaged, put in order with the power cut at every
  moment; when the log goes to the disk; who gets a mutex next, and how many
  ticks were lost; the places of a window; which notifications are on the
  screen; what each kind of processor needs because it guesses; whose turn it
  is among tasks of five levels, with mutexes that are lent and handed on, also
  in 650,000 steps that are thrown with dice; the seven layouts; how 1 MiB is
  cut into pieces for a USB controller, and the packets of a stream; what 13
  devices say about their reports, and what comes of nonsense; what is done
  with the memory of a firmware; the report of a panic, with the power cut at
  every moment; the registers of the clock in all their kinds; the threads of a
  program in every order of beginning and ending, and where their stacks lie;
  what waits in a window; the locks and the channels of the SDK; the list of
  the choices, on a console made of letters; the disk a start came from, also a
  stick with the image of a CD; the language of the shell, with 322 scripts
  that `dash` agrees with and 40,000 random texts, and its commands for files
  and text, with 537 calls held against the programs of GNU, a disk that is
  full and memory that runs out; DuffFS, whose power is cut at every moment,
  whose disk fails at every request, and which is damaged in every kind of
  block and repaired, with a second reader written from the description alone,
  which has to find the same on 10,000 damaged volumes; going along to another
  address and going on with a file; a certificate with every mistake the lab
  can make, against a server of other people's cryptography; what other
  programs make of the same archives, pictures and terms; what the interpreter
  of ACPICA answers to 733 questions about ACPI tables, and what those tables
  are kept from; a program put right for any address, and one that wants an
  address where it has no data; the boot manager over the whole life of a
  computer that is updated, switched off at every write and broken in turn;
  every message of the shell, in Italian; which events the firmware can report,
  which of them comes too often, and an embedded controller that is slow,
  silent or lies; what is heard of a program that is late, stops or throws away
  what it has written, the sounds of several mixed and compared with the same
  calculated with floating point, the way of a sound through codecs that were
  made up for it, and a device that plays and says what cannot be; what a
  battery says that is empty, new, silent, or lies, when somebody has to be
  told, and how long it lasts; a player whose songs say in every number which
  they are, with jumps, lists that change and files that are hollow; versions
  of the system that change places, with the power cut at every write; which
  program goes when there is no more memory; a file system of our own that is
  refused every piece of memory in turn; which question of the system comes
  first, and what comes of an answer to one that is gone; and that the careful
  way into the kernel goes nowhere by a register or by memory; a page that is
  read back from the PDF file it was printed into; an installation whose power
  is cut at every write, beside other systems; the parts of a disk in tables
  that are damaged or mean harm, volumes from strangers and how much memory
  they may take, and a move from one volume to another cut at every step;
  signatures of packages with every bit changed, keys that are none, and who
  may replace a program; what a package needs; the file of a new version cut at
  every place and changed at every byte, and the power cut at every write while
  it is taken; what a system asks of its next start, and who can do it; where
  the cards of the disks stand, and what letting go of a file does between two
  disks; the signature of a program for the firmware, held against `sbverify`
  where that is there; what the start has to know, as one sector; printers
  behind a cable that answer late, never or with rubbish; and what a headset
  says about itself, with every byte changed, and how a clock that is not the
  computer's is followed; and, with the sixth wave, FAT32 volumes that are
  damaged at random, repaired, and looked at by `fsck.vfat` and by the driver;
  who may do what with whose file, on both file systems, and that what is there
  on a volume of DuffFS another reader finds as well; what every call asks before
  it does something, for each kind of program and of user; the settings that say
  what a program may do, over installations, updates and other users; which pages
  of a program go to the disk, which place there each gets, and when they come
  back; a repair of the start whose power is cut at every write; what the program
  Disks does with a disk that fails, that loses its power at every write, or that
  is smaller than it says, and that the other partitions stay what they are; and
  a catalogue that is cut at every place and damaged at random, and which programs
  of it need one another; and, with the seventh, what a camera says about itself,
  with every bit changed, its pictures with every packet lost once, and pictures
  written as PNG that another program reads; every change of summer time until 2040
  in every place of the list; whose files and settings go along to a new disk; what
  of the settings goes into a backup, which backups are kept, and when one is due;
  and desks that are put together by chance and painted twice, from the back to the
  front and without what is covered, which must give the same picture; and,
  with the eighth, a hand on a touchpad, in every speed and with a pad that
  lies, and the way of its reports over an I2C bus that is slow, held or
  silent; an adapter for Bluetooth with devices around it, broken off at every
  step and up to no good; and an encrypted disk whose key lies in two places,
  each cut, damaged and unreadable in turn; the ciphers with the examples of
  their standards; and whatever reads a file or an answer from outside fed with
  damaged data. (`cargo test` counts 4596, because 40 of them, for the ciphers, run
  once more in the form that the kernel uses.) Another 56 take long, or
  need a program that not everybody has, and are run by hand.
* `cargo xtask test`: 1044 scripted sessions that boot the real images in QEMU
  and drive the system with keyboard and mouse, covering every milestone from
  the first log line to shutdown, panics, bad input, full, failing, silent and
  damaged disks, unusual machines, the live system from the ISO image as a CD,
  a USB stick and a disk, and USB: twelve sessions with a USB keyboard, mouse
  and disk, among them devices that are plugged in and pulled out while the
  system runs and a USB disk that fails, stops answering or disappears.
  Fourteen of them are about the desktop: windows moved, resized, maximized,
  minimized and closed with the mouse and the keyboard, the taskbar and its
  menu, every menu of the right button, Notepad and the File Explorer with
  both, the clipboard between the three programs, twelve windows at once, and a
  screen of 640x480; the Task Manager with programs that stop answering, ended
  at once by the key and by the mouse, and one with unsaved work, ended after a
  question; the buttons of the taskbar with the small pictures of their
  windows; Settings with the mouse; and restarts into four other sizes of the
  screen, from 800x600 to 1920x1080, with the pointer checked at the new size.
  Twenty are about phase 4: programs started from the prompt and ended; every
  thing a program may not do, each ended with its line and nothing else
  disturbed; damaged program files; fifty starts that leave no memory behind;
  the registry at the prompt, in the desktop, across restarts, written badly by
  hand and cut short; a program with a window that faults; the kinds of files
  and "Open with"; the Menu from the registry; and the Installer: a program
  installed by double click, started from the Menu, replaced by a newer
  version, taken off in Settings with nothing left; packages with a wrong sum,
  with `..` in a name, cut in half or larger than the room on the volume, each
  refused before anything is written; and the machine switched off in the
  middle of an installation, after which the next start leaves nothing of it.
  Twenty-two are about phase 5: the start with no window, with a prompt from
  the Menu and a program from an icon; the icons as the files of
  `/Home/Desktop`, marked, opened, hidden and shown, appearing and going with
  their files; shortcuts of every kind, good and bad, on the desktop and in the
  File Explorer; a volume of 0.4, which gets its desktop at the first start;
  the Desktop ended four times, by the Task Manager and by a fault, with
  everything else going on; the smallest screen, also with more icons than it
  has cells; icons chosen one and several at a time and moved, once with the
  keys alone and once with the mouse, a frame and a drop onto a folder among
  it; the places kept over a restart, on a smaller screen and back on the
  larger one; files and folders made, named, copied, moved and deleted on the
  desktop itself; several things at once in the File Explorer; and the Recycle
  Bin: things deleted on the desktop and in the File Explorer, listed with
  where they were, brought back to their place, to a folder that is gone and
  beside a namesake, deleted for good, and the bin emptied from its list and
  from its icon; a volume without room for it; what a cut of the power leaves
  in the bin, tidied at the next start; and the shortcuts that are made for the
  user: a program installed with its icon and without, its icon gone with it
  when it is uninstalled, a shortcut made from the menu of a file, a folder and
  a program, with *Paste shortcut*, and in Settings, and the standard icons put
  back after they were deleted; and dragging, in four of them: files between
  two File Explorers, moved, copied with Ctrl, three together, onto a folder, a
  place and the bin, refused where a name is taken, and carried into a list
  that moves at its edge; between a File Explorer and the desktop, both ways,
  onto the icons of a folder, of the bin and of a program, with the icon still
  in its cell after a restart; onto Notepad, with its question about unsaved
  changes and each answer, onto the Command Prompt, where the path is written,
  and onto Settings, which takes nothing; and windows that are covered or put
  away, reached by resting on their buttons on the taskbar, with Alt+Tab
  calling a drag off. Sixteen are about phase 6, the network, and need no
  internet: the other end of the cable is the build tool itself (see
  [TESTING.md](TESTING.md)). They show the start with each of the three
  adapters, the lines of the log in their order and the shutdown; two adapters
  DuffOS has no driver for, and a machine with none; the cable pulled and put
  back, also under a connection; a DHCP server that is silent, a lease renewed
  and a lease lost; QEMU's own network; the time of a server with the zone told
  by the clock of the machine, the switch, a zone that is set and a time server
  that is silent; the sample `knock` over TCP and UDP, listening, held and
  ended with Ctrl+C, and ended by the system with a connection open; every
  command of the prompt with what it says when something is wrong, a file of
  300 KB and one of 2.5 MB fetched and compared byte for byte on the disk
  afterwards; the address given back and renewed, set by hand and back; the
  sign of the taskbar in each of its states and the click on it; the page of
  Settings with the keyboard; and the box of the Task Manager. Forty-two came
  with phase 7 so far: programs of 0.6.0, as they were released, started and
  used on the system of today; a machine with four disks, of which two hold
  DuffOS, and then the second of them alone in a machine; an adapter that
  interrupts by message, one whose messages get lost and one that has none; the
  vector registers of two programs kept apart, on five kinds of processors; a
  lock taken twice or in the wrong order, and a panic in the middle of a line
  of the log; a computer whose power goes after a file was replaced, after a
  value of the registry was set and after half a minute of rest; a USB disk
  pulled out in the middle of a request; each driver of a network adapter with
  a cable that is pulled, 2.5 MB fetched and a restart; two adapters of which
  one has the cable, one that cannot be started, and an adapter for Wi-Fi;
  random numbers from the processor, from the firmware, from a seed and from
  nothing; universal time; the folders of the system by their short names; the
  two themes, the accents, and a program of 0.6.0 in the dark; letters the font
  file is needed for, and a font file that is damaged. Sixty more came with the
  second wave of phase 7: SATA and NVMe disks and USB controllers that
  interrupt by message, whose messages get lost, and that have none; an NVMe
  disk as the only one, two of them, one that takes small requests only, one
  that fails a write and one that stops answering; hubs, one and five in a row,
  with the system on a stick behind one, and one that is pulled out in the
  middle of a request; four processors that work on the same things for half a
  minute, two that are not alike, places without one, a panic on one of four;
  the start from the second of two copies, from a stick beside an installed
  system, from the partition that is named in a file, and beside a disk with
  another system, over several starts and two computers; Secure Boot with keys
  and without; the log on the disk over four starts, one of them cut off; a
  boot sector, a partition table and a file allocation table that are damaged,
  put right and used once more; programs that calculate with floating-point
  numbers beside each other, on processors with AVX and without; what is
  guarded against processors that guess, on four kinds of them; an adapter that
  was left asleep; the desktop in Italian; windows in halves and quarters, with
  the mouse and the keys; notifications, on two sizes of the screen; and a Menu
  that stays open while something changes. Sixty-five more came with the first
  part of the third wave: keys, menus and the pointer beside three programs
  that compute, each held to a time; the report of a panic, saved from a
  prompt, a page fault, a stack that ran over, a lock that is held and a file
  that is being written, one start after the other on the same disk, and four
  machines on which it cannot be saved; the variables of the firmware read and
  written, and a firmware that crashes or stands still; disks with sectors of
  4096 bytes on NVMe and USB, and volumes that were made for the other size; a
  mouse with buttons at its side and a tablet; an Italian keyboard on PS/2 and
  USB, and the change between layouts in the middle of a line; streams from and
  to USB devices, also behind a hub and without interrupts; a keyboard, a
  touchpad and a device that lies, all of them played by the build tool; a
  machine with ACPI tables of a laptop; the new pages of Settings with the
  keyboard and the mouse, on two sizes of the screen, and the clock set by
  hand; every program that speaks Italian, at two sizes of the screen; `curl`
  along three addresses and on with a file that was cut off; and HTTPS with
  every certificate that is good, damaged, expired or somebody else's.
  Twenty-five more came with the second part: the list of the choices, called
  by the file and by F8, on PS/2 and USB keyboards, from a disk, a stick and a
  CD, in Italian, on a computer without a screen, and with nobody there; a
  start in safe mode on a volume where everything is set otherwise, and the
  start after it; the disks as such, with everything that is refused, two
  programs that want the same sectors, one that is ended while it writes and a
  disk that is pulled out; threads, all they can do and all of it at once, and
  what they may not do; several windows of a program, on two sizes of the
  screen, with a dialog in one of them, closed together, and asked one by one
  at the shutdown; and the language of the prompt, scripts, files let go on its
  window, and each of its new commands. Sixty-one more came with the first part
  of the fourth wave: the Calculator, Archive and Pictures, with the keys and
  the mouse, in both languages, with archives that go to other programs and
  back, and work that is cancelled; the tables of the firmware, with ones that
  reach for what is not theirs and ones that never end; devices that interrupt
  by a line, alone, together, behind a bridge, and one whose line is pulled
  without end; programs that are somewhere else each time; the system on a
  DuffFS volume, whole, cut off, damaged in several places and made by a
  version to come, and the power cut at every write of what four sessions have
  written; a computer that rests and writes nothing; the boot manager on an
  installed disk, with a new version that works and with four that do not, and
  beside another system; and the Command Prompt and the Task Manager in
  Italian. Fifty-four more came with the second part: the power button, pressed
  once, ten times, at the wrong moment, with work that is not saved and on a
  computer without a screen; a lid; events of the firmware that have a method,
  that never end and that nobody has a method for, and a line that is pulled
  for ever; an embedded controller that answers, one that is silent, one that
  has too much to say and one at the wrong ports; a program that tries to read
  the kernel, on a processor that is open to Meltdown, where it finds no page,
  and on one that is not, with interrupts that nothing can mask at every step
  of the way between the two, and panics on it; tones that a program plays,
  listened to in what the machine has played, alone and together, on two kinds
  of controllers, without any, in safe mode, up to a panic and through a
  controller that disappears; the panel in which the system asks for passwords,
  every question of it, over busy programs, over a desktop that is not to
  notice anything, on two sizes of the screen, in both languages, and with the
  memory of the machine searched for the password; a text that Notepad prints,
  all of it and one of its pages, with the question before a file is replaced,
  onto a disk that gets full, and given up in the middle, and the files read
  back; and the PDF Viewer with a document of 26 pages, one of 2,000, ones that
  other programs have written, one with a password, ones that want all the
  memory or all the time there is, on a computer with 160 MB too. Twenty-five
  more came with the first part of the fifth wave: a battery from the plug that
  is pulled to its last per cent, two of them, one that says nothing any more,
  its sign in the taskbar and the page *Power* in both languages; a computer
  that is too hot, and the brightness; an update that brings its programs,
  entered by the running system, one that has lost them, one that is cut off in
  the middle, one that fails, and one whose good start cannot be written down;
  the volume with the mouse, the wheel and the keys, on two outputs, and a test
  that is heard at the left and then at the right; Player, listened to song by
  song, with files that are damaged or lie, beside a program that takes all the
  time it can get, in Italian on the small screen; and memory that comes back,
  memory that is refused, and memory that runs out while two threads of a
  program and the kernel fight for the rest. Fifty-one more came with the rest
  of that part: DuffOS installed from the ISO image onto an empty disk, beside
  a Windows and beside a Linux made for it, onto an NVMe disk, and from the
  disk of a computer onto a USB disk with everything on it, each started
  afterwards without the medium; one that is cancelled, regretted, cut off
  three times and begun again, and one that puts a kernel back that was gone;
  the disks it leaves alone, and why; the first user of a computer, and the
  power cut while the files become hers; signing in with the keyboard and with
  wrong passwords, the lock, also with every page of memory taken, two users
  who find nothing of each other, two programs that change the users at the
  same moment, and a list of users that is damaged once and twice; printers
  that are asked what they can do, that get their pages in each of their
  languages, that have no paper, no time or no sense, and one that wants to be
  spoken to in secret; and a program that drives a USB device. A hundred and
  twenty-three more came with the second part of the fifth wave: volumes with
  FAT32 and DuffFS beside that of the system, opened, checked, repaired, moved
  to and from, damaged, dead, and in the middle of a power cut; sticks that are
  plugged in and pulled out while something is copied, two hundred times in a
  row, behind a hub, at the shutdown, and by somebody who wants nothing opened;
  the same disks as cards in the File Explorer, dragged to, closed, checked,
  and gone while six programs show something of them, and one that is damaged
  repaired for somebody who is no administrator; what the next start does,
  asked for in every way there is, and on a disk that does not let go of it;
  the page *Users*, one who is no administrator in every program that asks
  for one, and two users of whom neither finds anything of the other; signed
  packages, a maker who is trusted, one who is somebody else, and packages that
  need another program; a file with a new version that is taken, started and
  used, one that is damaged, too old or signed by somebody else, one that is
  cut off three times, and two at once; Secure Boot with a key that the
  firmware knows, with another one and with a signature that was changed, over
  an installation and an update; printers on a cable in three languages, and
  one that wants to be spoken to in none; headsets whose clock runs too fast or
  too slow, listened to while they come and go; the settings of a start on a
  disk whose registry the firmware cannot read; programs that have their code
  in memory once and end in every way, and the library that encrypts, also
  gone, older and replaced while somebody has it; and DuffFS without memory in
  the middle of its changes. A hundred and twelve more came with the sixth wave:
  programs that ask before they do something, with yes, no and nobody there,
  held to it at every call, in Italian and on the smallest screen; files that
  somebody opens with a program, lets go on it, pastes or chooses in the panel
  of the system, and those beside them, which it does not get; an installation
  that says what the program asks for, and the page on which all of it is
  switched; whose a file is, with two users on DuffFS, with one alone, and on
  FAT32; Programs and Updates, from the file to the way back, stopped at every
  moment, without room and on a disk that fails; a catalogue of programs and of
  versions from a server that is good, slow, silent, wrong or somebody else's;
  Recovery on a computer where nothing is broken and on ones where the kernel,
  the record of the start, the settings or the list of users is; a FAT32 volume
  whose folders are damaged, repaired twice, cut off, on a computer with users, and
  on disks that do not read or write; programs that have more memory together than
  there is, on a disk that is slow, damaged or gone; DuffOS put on a disk with DuffFS and
  swap, over an older one and over one that is damaged; and Disks: a new disk,
  one beside Windows and Linux, sticks formatted, written, kept as a file and
  pulled out in the middle, and those it does not touch. Nearly all of the
  older ones run on DuffFS since, because that is what the image has. Forty-eight
  more came with the seventh wave: the guide of the first start on a disk that
  *Install DuffOS* has made, by the keyboard and by the mouse, put off, cut off, and
  on systems that it is to leave alone; the files and the accounts of one user and of
  all of them taken along; both changes of summer time, with a clock that nobody
  writes and by a time server; an update that Secure Boot would refuse; a camera that
  is good, slow, silent, damaged or pulled out, two of them, and the sign that says
  who has one, over the lock too; Backup onto sticks of both kinds, over four days,
  cut off, pulled out, full, damaged and from a damaged disk, with two users and two
  computers, and looked at from outside; what the desktop paints, counted, and every
  picture of it compared with one that is painted whole; and a live system on which
  somebody saves something. Fifty-eight more came with the eighth wave: a
  touchpad on USB that points, taps, scrolls and is set as somebody likes it,
  and one that sends rubbish; one on an I2C bus that the kernel plays, by its
  interrupt and without, and devices there that cannot be used; keyboards and
  mice by Bluetooth, paired in each way there is, away and back, at the panel
  for signing in, and strangers who type and are not heard; DuffOS installed on
  an encrypted disk, alone and beside another system, started with its password
  and with its recovery key, with a disk that fails, bad sectors, a panic and
  an update on the way; and sticks that are locked when they are ejected and
  when somebody signs out. Twenty-five came with the firewall: every answer to every question, names
  that lead home, a program that has another one go for it, a rule that goes while somebody is connected, a public
  network in which no frame goes out for whoever knocks, forty thousand frames of nonsense, two users with an
  administrator, and every list of the page in Settings. Seven hundred and twenty-three of all run with a
  test build that opens the two windows of the old start, so that they test
  what they tested. Several machines run at once, each in a folder of its own,
  and each can have several processors (`--smp 4`). How long all of them take
  is in [PROGRESS.md](PROGRESS.md). A scenario that needs something the QEMU at
  hand does not have is skipped, and the reason is printed.
* `scripts/check-images.sh`: Linux reads the disk image and the ISO image
  with its own partition table, ISO 9660 and FAT code, and for DuffFS the program
  `duff-read` does, which shares nothing with the driver. What they
  find is compared with what was put in (the files of `rootfs/`, every program as
  it was built, the four font files, and the seven shortcuts of a new desktop,
  which the script writes out for itself), and each file system is checked, by
  `fsck.vfat` or by `duff-read`: those the build tool made, and the one on the
  disk after DuffOS has written to it.
* The CI runs all of this for a pull request and when it is started by hand, and
  after a push to `main` all but the scenarios on Linux; see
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

With phase 4, in VMware Workstation 26 again and by keyboard, with a test
build: the test of user space in the boot log; `hello.app` at the prompt
with a file to print, and `faults.app` reading the memory of the kernel,
ended with its line in the log; the registry at the prompt, with values
of the system set and taken away; Notepad as a program, a Command Prompt
that was made to fault and took only its own window with it, and *End
task*; Peek put into the Menu with one key of the registry and started
from there; a text file opened in Notepad with Enter, the chooser for an
ending no program is set for, with the box ticked, and a text named
`.app` refused; then the Installer: Clock installed from its package
with Enter in the File Explorer, found in the Menu and started, the
newer version installed over it, the program taken off in Settings while
its window was open (it went on showing the time until it was closed),
and the registry without a trace of it; *Shut down* from the Menu.

With phase 5, in VMware Workstation 26 again and by keyboard, with a test
build: a start with no window open, which the boot log says in so many
words; a Command Prompt from the Menu and commands in it; the arrow keys
down the icons of the desktop, each marked in turn; Enter on Notepad, on
the Command Prompt (where `ls /Home/Desktop` listed the seven shortcuts)
and on *Computer*, which opened the File Explorer; Ctrl+Alt+D with windows
open, which put them away and left the keyboard on the icons, and once
more, which brought the last one back; three icons chosen with Shift and
the arrow keys and moved two columns to the left and one cell down with
Alt and the arrow keys; *Restart* from the Menu, after which the icons
stood where they had been left; a folder made on the desktop with
Ctrl+Shift+N, named in place and opened with Enter; such a folder deleted
with the Delete key, which sent it to the Recycle Bin without a question
and changed the picture of the bin, and a text deleted the same way in the
File Explorer; the bin opened with Enter on its icon, with both things
listed and where they had been; the text brought back to its folder with
*Restore* from the menu that Shift+F10 opens; the bin emptied from the
menu of its icon, after one question; Clock installed from its package
with the box of the Installer left ticked, after which its icon stood on
the desktop, in the first free cell and with the picture the program
draws; the program started with Enter on that icon; Clock taken off in
Settings, and the icon gone with it; *Shut down* from the Menu, with
programs running and with none. After dragging was built, once more: a
start, *Documents* opened from its icon with the letter D and Enter, a
text cut in the File Explorer with Ctrl+X and pasted on the desktop with
Ctrl+V, where its icon then stood, and *Shut down* from the Menu.

All of that was driven through VMware's command-line tools, which cannot
move the pointer. **With this desktop the mouse has not been tried in
VMware**: moving and resizing windows, the menus of the right button, the
wheel, double clicks and selecting were run in QEMU only, and so were the
icons on the desktop and the panel with the pictures of the windows, which
were seen in VMware and never clicked, and dragging from one window to
another, which nothing but a hand can do there. The driver of the PS/2
mouse is the one that was tried by hand in VMware with the desktop before
this one, and worked there.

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
| USB mouse | yes: full speed and high speed, with its own reports and with those of the boot protocol | no: VMware's USB mouse has no boot protocol, and DuffOS 0.6 needed it | no |
| USB tablet | yes | no | no |
| USB disk as the root file system | yes: SuperSpeed and high speed | yes: SuperSpeed | no |
| Plugging in and pulling out | yes | no | no |
| Failing, silent and removed disk; a refused request | yes | no | no |
| Two controllers at once | yes, once by hand | no | no |
| Under hardware virtualization | yes, once by hand (WHPX), up to a restart, which does not come back there with or without USB | yes (VMware always uses it) | - |

Not tested in VMware: the triple-fault restart and the switch into ACPI mode,
which VMware's firmware never makes necessary; the pointer in a machine with a
USB controller; devices of the host handed to the machine, which VMware puts
behind a hub. **Nothing of phase 7 was run in VMware so far**: neither several
processors, nor NVMe, nor its hubs, nor the interrupts by message, nor its USB
mouse, which should work since, nor its sound, nor the button by which it asks
a guest to shut down.

Not tested at all: a physical machine. See [Real hardware](#real-hardware).

## Known limitations

* **Processors**: at most 64. All interrupts of devices go to the first one. Of
  the programs of the system only the PDF Viewer and Player have more than one
  thread all the time, and Install DuffOS, Disks, Recovery, Programs and Updates,
  Print, Notepad, Settings and the File Explorer while they are at some longer
  work, the last one only for what it asks of a disk; each of the others runs on
  one processor at a time. A program or a task is moved to any processor that is
  free, without regard to which cores are fast and which are slow, or which two
  are threads of one core. A processor with nothing to do is halted; nothing makes
  it use less power beyond that, and nothing changes its speed. How much faster
  anything is with several was not measured yet.
* **Who goes first**: the levels are strict. On a computer with one processor
  a program in front that never rests leaves the others 10 of every 500
  milliseconds. The user can give a program a low priority until it ends, and
  nothing keeps that for the next time; the list of the Task Manager does not
  show it, only the menu of the row. A lock inside a program does not lend its
  level: a thread of a low one that holds it keeps a thread of a high one
  waiting.
* **Threads**: 32 in a program and 104 in all. None can be ended from outside
  or is listed on its own; the Task Manager shows the program. What a thread
  has for itself alone it has to keep on its stack: there is no
  `thread_local`. A program that uses the feature `web` still stands still
  while two computers agree on a key.
* **Processors that guess**: programs are not kept from finding out what the
  processor has guessed about the kernel or about each other wherever the log
  says *Left open to speculation*. On Intel processors from before about 2019
  programs run with page tables that do not have the kernel, so that they
  cannot read its memory that way; they can still find out where a few parts
  of it are, and where the programs on the other processors run at that moment.
  That costs time with every system call and every interrupt, and it was tried
  on emulated processors only. A further processor that needs more than the
  first one is not used. Nothing helps yet where a program can teach the
  processor where a function of the kernel returns to, nor between two programs
  on the two threads of a core beyond what STIBP does. A program that is not
  trusted does not belong on this system (see "Processors that guess" under
  [User space](#user-space)).
* **Programs**: sixteen at once, twelve of them with a window, each with a quarter
  of the memory and the swap together at most (127.5 MiB of 512 without swap) and
  never more than 4 GiB. But for the one that encrypts there are no shared
  libraries: every program carries its own copy of the SDK, the font and the
  controls, which is why the smallest one of the system with a window is a file of
  321 KiB, the File Explorer one of 982 KiB and Disks one of two megabytes;
  `curl`, which has none, has 230 KiB. That copy is in memory once if the same
  program runs twice, and twice if two different ones do. A package cannot bring a
  library along. The PDF Viewer is the largest, with 5.5 MB, two thirds of which
  are program code; the fourteen fonts it brings are a quarter of a megabyte. The
  system calls are a stable interface from version 0.7 on (see "The promise" under
  [User space](#user-space)); that covers a program that was built, not the
  functions of the SDK, which may change for whoever builds one again.
* **Permissions**: they hold programs that did not come with the system; those in
  `/System/Apps` may what the user may. The unit is the program, not the thing it
  wants: `network` is every address, `files` every file of the user and `camera` every
  camera, and nothing shows afterwards what a program has done with a yes. That a
  camera is in use shows as long as it is. Who a program is, is known
  by the key that signed it, or by the sum of its file where nobody has; the id it
  names is its own word, so two programs without a signature that name the same
  one share a folder in `AppData`. A permission counts for whoever may make a
  request, not for what goes over it: a program with `network` can send away
  whatever else it may read. What a program has shown or played before a no cannot be
  taken back. A word that this DuffOS does not know gives nothing. And a program can
  show the panel that chooses a file as often as it likes, one at a time.
* **Installing**: a package is not compressed. It can be signed and need not
  be, and **DuffOS has no key yet**, so nothing says of any package that it is
  one of the project. A key that somebody else has got hold of cannot be called
  back: a maker who was trusted is trusted until his file in `/System/Keys` is
  deleted. What a package needs comes with it only from a
  [catalogue](#programs-and-updates), and **there is no catalogue yet**; from a
  file, what is missing has to be installed by hand before. The names and the
  descriptions in a catalogue are in one language. There
  is one installation at a time. A DuffOS from before 0.7.0 that
  somebody goes back to knows nothing of all this, and replaces a signed
  program without a question. A program that is replaced or taken off while it
  runs goes on running until it is closed, and what it stores in its branch of
  the registry after it was taken off stays there. On a live system what was
  installed is gone at power-off, like every other file.
* **Installing DuffOS**: no partition is made smaller, so beside another system
  there has to be free room (512 MiB at least). Nothing is installed beside
  BitLocker, on a disk with a table of the older kind (MBR) or a damaged one, unless
  the whole disk is erased; a disk that Windows uses together with others, and the
  medium the computer was started from, not at all. The partition for [swap](#swap)
  cannot be left out or given another size, and a DuffOS that was installed without
  one gets none later. A volume cannot be turned from FAT32 into [DuffFS](#dufffs):
  whoever wants the other one installs anew. If it is started from a Command Prompt,
  it ends with that window. The other system is started from the list of the boot
  manager or from the firmware; DuffOS has no icon for it.
* **An encrypted disk**: only with DuffFS, only when DuffOS is installed, and with
  one password and one recovery key. An encrypted DuffOS cannot be repaired from the
  medium. The password cannot be typed with a keyboard by Bluetooth. The disk is
  open while the computer runs, also behind the lock. The power button does nothing
  while the password is asked for; the panel has *Shut down*. It is against whoever
  has the disk of a computer that is switched off, and against nobody else (see [An
  encrypted disk](#an-encrypted-disk)).
* **Users**: sixteen at most. **They hide nothing from somebody who has the disk**,
  unless it is [encrypted](#an-encrypted-disk). With FAT32 every other system reads
  all of it, and with DuffFS whoever has a program for it, for the format is written
  down for everybody. There are no groups: a file has an owner, all the others, and
  what an administrator may. The log is one for all, and says who signed in and
  when. One user is signed in at a time; there is no changing over to another one
  while the first one's programs stay. The number of attempts can be set back by
  whoever can write to the disk from elsewhere. A forgotten password can be changed
  by an administrator, and by nobody if that was the only one: neither Recovery nor
  the installation medium can do it, nor put a list of users right that cannot be
  read. The yes of an administrator holds as long as the program runs, also when he
  has left the computer meanwhile; and what somebody deletes with it goes to his own
  Recycle Bin. The desktop, Notepad, Archive and Pictures do not ask for an
  administrator, they only say that one is missing. There are eight pictures, and
  none of one's own. An image, a stick and a live system do not ask who somebody is;
  the [guide](#the-first-start) does that where DuffOS was installed.
* **Registry**: text, numbers, yes or no, and lists; no other kinds of
  values. The file of a branch is at most 256 KiB.
* **Two repositories, held together by a name and a number.** The system
  and its programs are built from two repositories. For a branch nothing
  but its name says which commits belong together: a change that needs
  both (a new system call and the program that uses it) has to be pushed
  to both, the programs first, or the CI builds a pair that never existed
  on any machine. For a version it is the commit written into
  `scripts/apps-commit.txt`, by hand: a number that was not raised makes
  a release with older programs than the ones `main` was tested with, and
  the CI of the tag says so in a notice and goes on.
* **Desktop**: twelve programs with a window at most, and 24 windows that they
  open besides, eight in one program. Of the programs of the system only the
  PDF Viewer opens a second one, for the licences. Questions are still painted
  inside the window they belong to, and while one waits for its answer the
  other windows of that program wait too. With a button for each window, those
  there is no room for have none, and Alt+Tab leads to them. A menu does not
  scroll. At 640x480 there is room for 25 rows of the Menu, over the taskbar too,
  and 15 of them are taken, 17 with users: whoever installs more than ten
  programs, or eight, does not see the last ones, *Shut down* first of all. There is
  one font, and one size of it is used on the screen. Of the look, the theme (light
  or dark), the accent and the colour of the desktop can be changed; there is no
  wallpaper. The icons on the desktop stand in the cells of a grid, and nowhere
  between two cells. A window takes a half or a quarter of the screen, and no
  other part; two windows beside each other do not change their size together.
  A window that is moved or resized shows its contents all the time, which
  costs more on a slow machine than an outline would. The clipboard holds one
  thing, text or the names of files, and is empty after a restart.
* **Language**: English and Italian, which every program of the system speaks.
  Before the desktop is there, and while the computer shuts down, what shows is
  the log, which is English; only the choices of a start are in the language
  that was chosen. So are the files in `/docs`, the names of the commands and
  what they give to a script. In safe mode a prompt that is started from the
  copy in the kernel has its Italian from the volume, and speaks English where
  that cannot be read. A program in Italian takes a quarter of a megabyte more
  memory than in English.
* **Notifications**: text, and one thing a click does; no buttons, and nothing
  that is heard. The list is empty after a restart. *Do not disturb* is for all
  programs or for none.
* **Dragging**: files and folders, with the left button. Text is not
  dragged, the right button drags nothing, and no shortcut is made by a
  drag. A folder does not open under a pointer that rests on it. Nothing
  is dragged out of the Recycle Bin, into a text field, into a question
  or into the panel that chooses a file. Of the programs that can be
  installed, none takes a drop yet. All of it was run with the mouse in
  QEMU only; see [TESTING.md](TESTING.md).
* **File Explorer**: a long copy does not say how far it is, and its window does
  nothing else until it is over; Escape stops it, and so does closing the window.
  The same goes for counting what a large disk contains, for its properties; what a
  folder contains is counted to the end. And the desktop copies to the end what is
  let go on it. Searching looks at the folder that is shown, not at the ones inside
  it. A file of a kind no program is set for gets the list of the programs to choose
  from. There are no small pictures of the files in place of their icons. A disk can
  be opened, closed, checked and repaired there, and formatted in [Disks](#disks),
  which gives it a name then and not afterwards; one that DuffOS has encrypted is
  opened with its password, and one of another system not. That of the system is not
  checked while it runs, but at the next start if somebody asks for it.
* **Calculator**: no units and no currencies. A result has 34 digits at most,
  in groups only in the mode *Programmer*.
* **Player**: WAV, FLAC, MP3 and Ogg Vorbis, with 4,000 to 384,000 frames a
  second; no AAC, no WMA, no Opus. Its list is that of a folder, or what was
  dropped on it, and is forgotten when it closes; it has no sleep timer and no
  equalizer. If repeating is switched off in the last second or so of a song,
  what was read ahead is still played. An Ogg that says it is longer than it is
  goes on in silence until somebody chooses the next one. The keys for music do
  nothing while its panel for choosing a file is open.
* **Archive**: ZIP, tar and gzip, and of the ZIP archives those without a
  password whose files are stored or packed with Deflate. Another kind is named
  and not unpacked. A program that is ended by force while it packs leaves a
  file with the ending `.part`, and the copies of what was opened inside an
  archive stay in `/tmp`, or with users in `AppData/archive` of the home
  folder. *Extract all...* wants the path of a folder typed, which on a stick
  is `/Volumes/STICK/...`. An icon on the desktop has no *Extract here*.
* **Pictures**: it shows BMP, PNG, JPEG and GIF, and changes nothing in a file.
  A picture needs four bytes of memory for each of its pixels, and a program
  has a quarter of the memory of the computer: with 1 GB that is enough for a
  photograph of about 60 million pixels, and a larger one is read in a smaller size. A JPEG in passes
  takes two to three times as much for a moment, at every size, and may still be refused, as are a PNG or
  a BMP that is too large and a GIF that moves. *Copy*
  copies the file, not the picture.
* **PDF Viewer**: it shows documents and changes nothing in them: no forms, no
  notes of one's own, no signatures, no films, no sound, no scripts. What is
  drawn is the whole page and not the part in view, with 4096 pixels on a side
  at most, so a large plan is not sharp at 400 %. Colours made of the four inks
  of a printer are worked out with a plain formula, and are brighter than
  elsewhere. Chinese, Japanese and Korean text shows if the document brings its
  own table of letters, as most do today. Of a search the first 10,000 places
  are kept, and of a page the first 262,144 letters. A password with an í or an ß does not open a document from before PDF 2.0
  whose program has taken the wrong bytes for it (ReportLab does); one with other accents does. What was marked in
  text that is turned is shown in boxes that do not turn with it. A thread that
  ends over a page takes its memory with it: after more than twenty such pages,
  or with less than a quarter of the memory left, the document is closed with a
  sentence that says so. Where one was in a document is forgotten when it is
  closed. Nothing was measured of how fast it is.
* **Printing**: Notepad, the PDF Viewer and Pictures print, and no other program does. A
  printer on the network has to be given by its address: none there is found by
  itself. One on a USB cable has to know PCL, PostScript, PWG, URF, PDF or IPP:
  many cheap ones know only a language of their maker. Two of the same kind
  without a serial number are told apart by their ports. One cannot be given
  another name afterwards; it is removed and added again. A printer that wants
  encryption and has signed its certificate itself, as most have, is refused in
  words, and the same address without encryption is left. What a printer cannot
  say about itself (what it reads, if it only listens) the user has to know.
  There is no list of what is waiting: each document has its window, and what
  was not sent before the computer is switched off is not sent afterwards. A
  document goes as pictures, but for a PDF that is printed whole on a printer
  that reads it. In a file each page is a picture too, in which nothing can be
  searched or marked: about 0.8 MB for one of text, and up to 26 MB for one
  full of colours, since only what repeats itself is packed; a text of hundreds
  of pages may not fit on a small disk, and then nothing of it is kept. There
  are four sizes of paper. When the PDF Viewer prints a page of which something
  could not be shown, or one that it had to draw with fewer dots because there
  was too little memory for all of them (35 MB for A4), it does not say so. Two
  programs that print documents of the same name in the same moment can get in
  each other's way.
* **Recycle Bin**: it takes what the desktop and the File Explorer delete, not
  what `rm` or another program removes, and nothing from `/System` and `/Apps`
  and nothing from another disk. It is never emptied by itself and has no
  limit, so a volume can fill up with what was deleted; a volume that is full
  to the last piece cannot put anything into it. A thing that comes back goes
  to the place it was in, not to one that is chosen, and a folder comes back
  whole or not at all. Nothing in the bin can be looked at before it is brought
  back.
* **Notepad**: plain text in UTF-8, files of up to 1 MB. Long lines are not
  wrapped; the window scrolls sideways. A character the font does not have
  (Greek, Cyrillic, everything written in other than Latin letters) is shown as
  `?` and saved unchanged. The kind of line ends a file has is kept. There is
  no choice of font, neither on the screen nor on paper.
* **Storage**: three drivers, AHCI, NVMe and USB mass storage, each with one
  request at a time. No IDE or SCSI controllers, and none in RAID mode. Disks
  on SATA and NVMe are looked for once, when the system starts. A USB disk can
  come and go, but for the one the system runs from: if that is pulled out,
  every command that needs it says that the device is no longer connected, and
  putting it back does not help before a restart. A stick that was ejected
  comes back when it is pulled out and plugged in again. The sectors of a disk
  have 512, 1024, 2048 or 4096 bytes; one with others, such as 520, is named in
  the log and not used. A SATA disk that is slow to spin up may be missed,
  because a port without an established link counts as empty.
* **USB**: xHCI controllers only (not UHCI, OHCI or EHCI), at most eight of them.
  Hubs, five in a row at most; keyboards, mice, tablets, touch screens, touchpads,
  disks, headsets, loudspeakers and adapters for Bluetooth; every other device is
  named in the log and left to programs, of which Print uses printers and Camera
  cameras. Of a disk, the first logical unit only, by the bulk-only transport (not
  UAS). Nothing is ever put to sleep to save power.
* **Interrupts**: a device on the PCI bus interrupts by message, or by a line
  if it has no messages. Where the messages of one do not arrive it is looked at
  a hundred times a second, and its line is not tried. Without the tables of
  the firmware (in safe mode, with `acpi=off`) no line is known.
* **Disk errors** are reported and logged, and the port or the device is
  recovered, but nothing is retried and bad clusters are not marked in the
  FAT.
* **Damaged volumes**: a start repairs either file system, and says afterwards what
  it did, but not while it is at it: on a disk of 2 TiB with FAT32 it reads 3 GiB
  for that. What has lost its folder is in `/Recovered`, with names like
  `part-0001.bin` where nobody knows what it was. A volume whose root folder cannot
  be found by either copy of the file allocation table is refused, and there is no
  program that saves files from it. The contents of files have no sums on either:
  a picture with a damaged piece in the middle is noticed by whoever looks at it. The
  partition the firmware starts from is only put in order as after a power cut.
  Damage in the middle of a volume that is marked as clean shows only when something
  is read there, or when somebody has the volume checked.
* **File system**: DuffFS and FAT32 (not FAT12, FAT16, exFAT or NTFS). The
  volume of the system is the one with the partition name `DuffOS` in a GPT;
  the others are found in a GPT, in the four entries of an MBR (not in its
  extended partition), or on a disk without a table. A file can have any name
  when it is created here that the layout of the keyboard can type; the Latin
  letters of Europe are shown, and other characters as `?`. What does not work on
  DuffFS yet is in [its section](#dufffs); above all, no other system reads it. No
  volume can be made larger or smaller. Time
  stamps are what the clock showed, in local time (see **Time** below). A power
  cut can lose what was changed in the last seconds, on either file system (see
  "What a power cut costs" under [Drivers and
  services](#drivers-and-services)), except for what was saved in Notepad, set
  in the registry, or asked for with `sync`; the volume itself stays consistent
  and is checked at the next boot. That is as true as what a disk says about
  its cache.
* **Live system (ISO image)**: the files are in memory, and what is written
  is lost at a restart or a power-off; there is no way to save it to the
  medium. The disk in memory has a fixed size of 52 MiB, of which some 10 MiB are
  free; on a computer with little memory less than that can be written. The machine needs 112 MiB of RAM to load it, and 128 for the File Explorer,
  the Command Prompt and the icons together; where the image does not fit, DuffOS starts
  without a file system and the log says how much memory is missing. A
  read error of the medium during the boot has the same result. Only the
  firmware reads the medium, so it must be one the firmware can start from.
* **Input**: seven layouts (US, US International, UK, Italian, German, French,
  Spanish), one at a time for all keyboards; System+Space changes between two. An
  accent goes onto the letters that the languages of Western Europe have, and there
  is no way to type by the number of a character. The middle button of a mouse and
  the button "forward" have no use, nor has a wheel that tilts. A touch screen has
  one finger: no gestures. Of the keys that many keyboards have besides, those for
  the volume, for music and for the brightness do something; the others, for a
  browser or the calculator, do nothing. The signs in the taskbar cannot be reached
  with the keyboard. Each USB keyboard has its own Caps Lock and Num Lock.
* **Touchpads**: those that follow Microsoft's description, on USB and on I2C. Two
  fingers that go to the side are understood, and no window knows a wheel for that;
  no zooming with two fingers, no gestures with three. One on I2C is asked 33 times
  a second as long as nobody touches it, 10 times on the battery after a minute, for
  in most laptops its interrupt ends at a chip DuffOS has no driver for: the first
  movement can come that much late. A pad that is taken off and put back, as the
  keyboard of some tablets is, comes back with the next start only.
* **Bluetooth**: keyboards and mice of the classic kind. No Low Energy, no sound, no
  files, no telephones; no adapter that needs a file of its maker, as most of those in
  notebooks do. One adapter is used, with seven connections and 32 paired devices at
  most. A device that is out of reach is noticed after about two seconds, in which a
  key that was held goes on repeating. Whether an adapter still answers is noticed
  only when something is wanted of it. The battery of a device is not shown.
* **Graphics**: the firmware's framebuffer, drawn by the CPU, in one of
  the sizes the firmware offers. No mode switch after boot (another size
  needs a restart), no acceleration, no scaling: text and icons have the
  same number of pixels on every screen, so they are small on a very fine
  one. (The key `system/display/scale` is there, and nothing follows it.)
  The desktop is meant for screens from 640x480 up. One screen. The desktop
  does not wait for the screen when it paints: of something that moves, the
  upper part can be a picture older or newer than the lower one for a moment. A
  program hands over the whole picture of its window for one letter that is
  new, and the system compares all of it to find that letter; how long this and
  the way to a real screen take was never measured.
* **Log**: the file on the disk ends when the volume is unmounted and begins
  only once it is mounted. There is none on a live system. The report of an
  error that stops the kernel is kept on a SATA or an NVMe disk and nowhere
  else, and not when it happens before the volume is mounted; a computer that
  stands still without such an error leaves nothing.
* **The start**: the [boot manager](#starting-an-installed-system) is only on a
  disk that DuffOS is installed on. As long as DuffOS has no key no new version
  can be taken at all, and nothing says where one could be fetched. One can go
  back to one version, the one before, and what the newer one
  has written into the registry stays; to one from before 0.7.0 not at all where
  the volume has DuffFS. From an image or a stick the choices of
  a start (see [Safe mode](#safe-mode)) are shown by the kernel itself, so they
  cannot offer an earlier version of the system or another system, and a kernel
  that does not start shows none. [Recovery](#recovery) is a program of the system
  on the disk: where neither version of it starts, the installation medium is what
  is left. A key that went down less than
  half a second before somebody looks can be missed; `reboot choices` needs
  none. What the [next start](#the-next-start) does cannot be said from a live
  medium, but for the settings of the computer. After a boot record had to be made
  anew the list of the systems stands for five seconds at every start, and nothing
  turns that off again.
* **Disks as such**: *Install DuffOS*, *Disks*, *Recovery* and *Programs and
  Updates* write to them, and no program that did not come with the system can. The
  sectors that no mounted volume has, the partition table and the boot files among
  them, can be claimed also on the disk the system runs from.
* **Disks** (the program): partitions keep their size, and nothing says how healthy a
  disk is. One with a table of the older kind (MBR) can only be begun anew as a
  whole. If the program is ended by force in the middle of its work, the volumes it
  has closed for that stay closed until somebody opens them.
* **Secure Boot**: nobody but the owner of a computer can sign DuffOS for it,
  and has to build it for that. Checked are the kernel and the boot manager,
  and nothing that is read after them: not the programs, not the registry, not
  the options of the start. There is no shim, so a key that a Linux has put
  into its own list does not help. DuffOS does not read which keys the firmware
  knows: of a new version that is signed with another key than the present one it
  can only say, before it takes it, that the computer may refuse it.
* **Settings**: a live system from the ISO image keeps its settings only until
  it is turned off, and always starts with the automatic size of the screen. On
  a screen of 640x480 the page *Network* is higher than the window, and scrolls.
* **Task Manager**: the memory of a program is the page frames of its address
  space; what the kernel keeps for it, the pixels of its window above all, is
  not counted. Of a program that runs twice the first one has the code in its
  number, and the second one only what it has for itself. The tasks of the
  system cannot be ended.
* **Memory**: [swap](#swap) is a partition, which only an installation on a disk
  with room for it has; there is no file for it, and a stick, an image and a
  virtual machine from a release have none. When the kernel has too little left it
  ends a program without asking it, and what is not saved in it is lost (see
  [Memory layout](#memory-layout)). Running out of memory is still a panic
  where a megabyte of small things is wanted at once in places that cannot
  wait; and the Menu with more than some 170 installed programs asks for larger
  pieces as if there were always enough. Under QEMU's firmware, at 1280x800,
  DuffOS needs 76 MiB of RAM for the icons of the desktop and two programs at
  work (a File Explorer and a Command Prompt), and 73 MiB for the icons and one
  program. That is 6 MiB more than 0.4 needed: the icons are drawn by a program
  now, and the kernel keeps the picture of the background as it keeps the
  picture of every window, which is 3.7 MiB at this size. (The one program ran
  with 72 MiB up to 0.5; the network made the kernel a third of a megabyte
  larger.) With 72 MiB the icons are there and a program that is opened gives
  up for want of memory. With 64 MiB the desktop comes up plain: a notice says
  that the icons cannot be shown, a program that is asked for gets the notice
  that there is not enough memory, and *Shut down* in the Menu works. With 53
  MiB or less the start ends with a line that says what is missing. In VMware
  it was run with 128 MB and 512 MB. (All these numbers are those of 0.6.0, and
  were not measured again on the computer they are from. The kernel is some four
  megabytes larger since, and the firmware of another QEMU takes another amount
  for itself. With QEMU 8.2.2 and the firmware of Ubuntu 24.04, and the kernel
  of the sixth wave, which is a little smaller than this one, measured once on
  26 December 2026, two programs work from 76 MiB on, one from 72, and the icons
  are there from 68; with four processors that is 78, 73 and 70. The desktop
  comes up plain from 59 MiB on, or 60. One thing is not true there any more:
  with 57 MiB or less there is no line that says what is missing, because the
  firmware has no room for the kernel and starts nothing. What DuffOS does when
  it has too little left is in the scenarios `m7-memory-*`, which give the
  kernel an amount of free memory and not the machine a size.) 128 MiB or more
  is recommended.
  Memory used by the firmware's boot services is not reclaimed.
* **Shell**: only programs run in the background, and no commands of the shell; there
  is no Ctrl+Z. The commands of a pipeline run one after the other, so a group
  without an end in front of a command (`(yes.app) | head -n 1`) runs until 16 MiB are
  full. A program that reads what is typed gets whole lines, and none of the keys by
  themselves, and at most eight programs run from one prompt. Of the language there are no lists, no `local` and no
  `getopts`. `zip` and `unzip` are the program Archive, and there is no command
  for tar and gzip alone: `/System/Apps/archive.app` takes them. `cp`, and `mv`
  to another volume, give a copy the time of now. A line that is typed is at
  most 512 characters long, a script a mebibyte, and what one command writes
  for the next 16 MiB; the shell stops with a sentence before it takes more
  than a quarter of the memory a program may have. While a command runs, at
  most 64 keys are kept. `cat file > file` empties the file, as in other
  shells.
* **Power**: the power button and the lid can shut the computer down or do
  nothing. DuffOS cannot put a computer to sleep or switch only the screen off,
  not even when nobody is there for hours, and it does not slow a processor down
  to save the battery. The brightness goes only where the tables of the firmware
  have a program for it (`_BCM`), and one level at a press, also on a screen
  with a hundred of them. Whoever calls the shutdown off at 3 % of the battery
  is not asked again before 1 %. A sensor that always says that it is too hot
  switches the computer off at every start, until `acpi=off` leaves the tables
  out. Whoever presses the button while a method of the firmware runs waits for
  that, ten seconds at most, and for that long nobody looks at the battery
  either. The button is not listened to on a computer without the registers for
  it, as some tablets are (*hardware-reduced*). After a panic the machine has to
  be switched off by hand, unless a new version of the system was being tried.
* **The programs of the firmware**: they are kept from the memory of the kernel
  and from the disks, and one that does not end is given up. What they do with
  the rest of the board, which is what they are for, nobody can check. An event
  that comes too often, or whose method never ends, is not listened to again
  until the next start, and what depended on it is lost with it: with some
  mistakes in the tables of a laptop that is its lid.
* **Sound**: Intel HD Audio, and USB audio 1.0 and 2.0; to be heard and not
  recorded, two channels at 48,000 frames a second. It goes to one place at a
  time. Of a laptop with a second pair of loudspeakers for the low tones only
  the first is heard, and a codec that needs a word of its maker before it
  plays stays silent. Of the devices on USB those that want the computer to
  find out how fast they are from what they record get what the bus gives, and
  click now and then; one that has met a bus without room stays with the
  smaller form of sound until it is plugged in again. Nothing goes to a screen
  over its cable or to a digital output. There is no volume for each program in
  the taskbar; Player has one of its own. Notifications
  make no sound yet (see [Sound](#sound)).
* **Time**: one place for the whole computer, out of 54 lines with one or several
  towns; whoever lives elsewhere takes one with the same time, and there is no
  search in the list. The rules for summer time are part of the system: when a
  country changes its own, only a new version of DuffOS knows. A distance from
  universal time that was typed (`+01:00`), and *Automatic*, know no summer time.
  *Automatic* is what an image has: without a network, files get the date and time
  that the clock of the computer shows, and with one the zone is what lies between
  that clock and the time of the server, to the quarter of an hour, at the
  moment the server answers; a clock of the computer that is wrong by more
  than seven minutes therefore shifts the zone instead of being corrected. With a
  place, a virtual machine that takes the time of the computer around it at every
  start, and has no network, is an hour off after a change of summer time; for such
  a machine *Automatic* is right. A file on FAT32 has its time as the clock showed
  it, so in the hour that comes twice in autumn a later file can seem older.
* **Network**: Ethernet over one adapter, of Intel's or of Realtek's; no
  Wi-Fi, no adapter of another maker, none on the USB. Most of the adapters
  there is a driver for were never run (see [Real
  hardware](#real-hardware)). No proxy, no browser, no shared
  folders. One address of IPv4, and those of IPv6 that a router announces: none by DHCPv6 and none by hand, and with IPv6 alone the
  clock is not set from the network. No routes beside the gateway. Names are asked anew every time
  (nothing remembers an answer), from two name servers at most. A program
  has eight sockets at most and all programs twenty-four; a listening socket
  takes one connection at a time, and the next machine can connect when the
  program listens again. A datagram carries 1472 bytes at most, over IPv6
  1232, and a segment there 1220, because "packet too big" is not listened to. An adapter
  whose interrupts do not arrive is polled a hundred times a second, which adds
  up to ten milliseconds to every answer. With 64 buffers in each direction an
  adapter of 2.5 Gb/s is far below what its cable could do. `ping` cannot be
  asked for another size or interval. `arp` says when a machine last announced
  itself on the cable (ARP), not when it last sent anything.
* **HTTPS**: TLS 1.3 and 1.2, as a client. Most of the cryptography was never
  audited. A certificate that was taken back is not noticed,
  and those with Ed25519 or P-521 are refused. The clock has to be right to
  the day. Nothing keeps a connection for the next time, and a program with a
  window stands still for the moment in which two agree on a key.
* **Random numbers**: a computer without a generator in its processor or its
  firmware has them only once enough was collected, which on a quiet machine
  can take a moment after the first start, and one on which time runs
  perfectly evenly (which only an emulator does) has none for programs.
* **Backup**: what it writes is as readable as the disk it goes to, and a program that may use all files of the user
  can change his backups too, as it can his files. What comes back
  has the time of now as that of its last change. The older states of one file are
  not listed together: the backups are opened one after the other, and the File
  Explorer has no way there. Nothing goes to another computer on the network. The
  first backup of thousands of small files is slow, on FAT32 above all, where each
  piece is a file. The backups of all users are made only when an administrator
  starts one. One that has begun by itself is cut off when the computer is shut
  down, and the next one goes on from there. The disk with the backups has to be
  there: none is kept for later on the computer.
* **Camera**: cameras on the USB that follow the rules for video there (UVC) and
  send YUY2, NV12 or MJPEG; none that sends H.264 alone, and none on another bus, as
  a few notebooks have. One program at a time has a camera. It takes pictures and
  no films, records nothing that is said, and does not change what the camera does
  with light and colours. Colours are read by the older one of the two rules there
  are for them, so with a camera that uses the newer one they are slightly off. A
  computer that is too slow for the pictures loses some of them. What a program does
  with a picture that it was allowed to have nobody can see.
* **Never run on physical hardware.**

## Licence

DuffOS is free software. The system and its programs are under the [GNU General
Public License, version 3](LICENSE): everybody may use them, copy them, change
them and sell them, and whoever hands on a changed DuffOS hands on its source as well. What
goes into the programs of others, the SDK and the crates it is made of, is
under the [MIT licence](LICENSE-MIT), and so are the C library and the samples. So **a
program for DuffOS may have any licence**, also one that is not free.
[LICENSING.md](LICENSING.md) says which part has which. What others have written keeps its
own licence (see [Dependencies](#dependencies)).
