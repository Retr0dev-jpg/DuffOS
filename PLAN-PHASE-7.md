# DuffOS phase 7 plan: a system for a real computer

Written on 2026-12-22, after phase 6 (version 0.6.0) and the shorter
scenario runs. The phase answers a list of the user with twelve items,
from the installer to the programs. This file says for each item where it
is met, which steps there are, in which order they are built, what was
decided before the work, what is left out, and what cannot be shown
without a real computer. `PLAN.md`, `PLAN-PHASE-5.md`, `PLAN-PHASE-6.md`
and `PLAN-SHORTER-RUNS.md` stay as the records of the work before;
`PROGRESS.md` is the working log and has a section for this phase. Where a
decision here turns out to be wrong, change it here, say why in
`PROGRESS.md`, and note it in the README.

The version becomes 0.7.0 at the end. Until then the parts below are
plans, not promises: what is built is what `PROGRESS.md` says.

## The aim

DuffOS 0.6.0 is a system for an emulator. It starts from an image that
another system has written to a disk, it knows SATA disks, USB sticks and
three network adapters, it uses one processor, it has one user, and it is
silent. After this phase it is a system that can be put on a computer and
kept there:

- it is installed by a program, beside another system if there is one,
  starts by itself, goes back to the version before when a new one does not
  start, and is repaired without a second computer;
- it finds the disks, keyboards, touchpads, adapters and sound devices of
  ordinary computers, as far as they can be driven from public documents;
- what is stored survives a power cut and a bad sector, and can be
  encrypted;
- it uses all processors, does not stop for want of memory, and keeps the
  programs apart from each other and from the user's files;
- somebody who reads Italian and types on an Italian keyboard can use it;
- programs that were made for it go on running.

## What was asked, and where it is met

The numbers are the steps under "The areas and their steps". 1 to 4 are
the first part of the list, 5 to 9 the second, 10 to 12 the third.

| | Item | Where it is met |
|---|---|---|
| 1 | Installer: onto a disk, beside another system, first start | 1.2, 1.7, 1.8, 1.10 to 1.12, 1.16; settings carried along 2.23; the file system it writes 2.24; encryption 5.18 |
| 2 | A reliable start: the log and a panic kept, safe mode, recovery, going back, Secure Boot | 1.1, 1.4 to 1.6, 1.9, 1.10, 1.13 to 1.15; 1.21 |
| 3 | Hardware: disks, interrupts, USB, touchpads, network adapters | 2.2 to 2.6; 3.1 to 3.13; 7.1 to 7.6 |
| 4 | Data: a file system that survives, repair, several disks, sticks that come and go | 2.7 to 2.20 |
| 5 | Kernel: several processors, threads, priorities, memory, floating point, a stable interface for programs | 4.1 to 4.19 |
| 6 | Security: accounts, permissions, signatures, encryption, random places | 5.1 to 5.15, 5.17, 5.18, with 2.21 and 2.22 |
| 7 | Energy: power button, battery, lid, brightness, sleep | 6.1 to 6.16 |
| 8 | Network: HTTPS, firewall, IPv6, more adapters | 7.1 to 7.14 |
| 9 | Updates: of the system and of programs, from a file and from the network | 1.17 to 1.20, 5.12, 4.17 |
| 10 | Desktop: languages, keyboards, dark theme, scale, several screens, notifications, snapping | 8.1 to 8.20 |
| 11 | Audio and devices: sound, printers, cameras, Bluetooth | 9.1 to 9.10; 3.12, 3.14 to 3.20, and 3.21 if there is time |
| 12 | Programs: pictures, player, archives, calculator, disks, backup, PDF, the shell, the first programs in C | 9.11, 9.13 to 9.33, 9.37, and 9.34 if there is time |

## Rules that still hold

Everything under "Rules that still hold" in `PLAN.md`: Rust only, x86_64,
every new part in the boot and shutdown logs, steps that are run before
they are called done, `PROGRESS.md` kept up, integer arithmetic in the
kernel, one calm look. And about the machine and the repositories: no
commit, push or tag unless the user says so; never two `cargo` commands at
once; no edits to sources or `rootfs/` while scenarios run. The user's rule
of phase 6 stays as well: tests come when the code is written. While a step
is written it is only compiled; its tests, the lints and its scenarios run
when all of it is there.

What the user has said about commits and pushes in this phase, on 22
December 2026: the work, and its commits on the branch of this phase, were
asked for together with the whole list. That branch may be pushed to GitHub,
in both repositories, at the end of every wave, after the tests. Everything
else still needs their word each time: the main branch, tags, releases and
pull requests.

**One rule changes, by the user's own list.** "Everything in English" was
the rule for the text the system shows as well, and "no translation
system" went with it. From this phase on:

- code, comments, documents, commit messages and the log stay English;
- what a user reads exists in **English and Italian** (steps 8.5 to 8.7),
  and the keyboard has a choice of **layouts** (step 8.3);
- English and the US layout stay the default. A system in which nobody has
  chosen anything else says the same words as today.

The rule is changed in `PLAN.md` where it stands.

Two more change with their steps, and only there: programs may use
floating point once the kernel keeps their registers (4.7, 4.8); the
kernel goes without. And a few lines of C appear as *declarations* for the
C library (9.32), which is itself written in Rust.

New for this phase:

- **The promise.** *A program that ran on DuffOS 0.7 runs on every later
  one*, as the file it is. What that asks of a change is written at the
  top of `crates/abi`, and tests hold it (4.17).
- **Several processors are the normal case** from wave 3 on. New code is
  tried with one and with four.
- **The settings of today are the default of everything new.** A dark
  theme, a scale, an account, DuffFS, a layout: who does not choose them
  has the system as it was, and the scenarios of the phases before go on
  meaning what they meant.
- **Nothing is claimed for real hardware that only ran in QEMU.** Each
  driver says in the README what it was tried with.

## Starting point (read in the code on 2026-12-22)

- **The root is the first partition called `DuffOS`**, in the order RAM
  disk, SATA, USB, whichever disk the machine was started from. There is no
  boot manager, no way to choose, and no trace of a start that failed: the
  log is in memory and on the serial line.
- **Disks are SATA (AHCI) and USB sticks, with sectors of 512 bytes**,
  looked for once, at the start. All of them share one lock. FAT32 is the
  only file system, one volume is mounted, and a damaged one is refused:
  the second copies that FAT32 keeps are written and never read.
- **No device raises an interrupt** apart from the timer, the serial line
  and PS/2. The timer asks USB and the network adapter, and whoever waits
  for a SATA disk asks it without a pause.
- **USB has no hubs**, and keyboards and mice speak the boot protocol.
- **One processor.** Tasks have no priorities, programs have one thread
  and one window. The vector registers are not kept, so programs are built
  without floating point.
- **No users and no permissions** beyond "of the system or not".
- **ACPI is read as far as tables go.** The bytecode in them (AML) is not
  run, except for the one package that switches the machine off.
- **The network is IPv4 over three Intel models**, HTTP without TLS.
- **The desktop has one theme, one scale and one screen**, in English.
- **Several files were too large to be changed by more than one step at a
  time**: the desktop (3396 lines), `main.rs` (1389), the system calls,
  the contract, Settings, the runner. Wave 0 divides them.

## The areas and their steps

Each step leaves a system that starts and passes what passed before. The
crates named here hold what needs no hardware and are tested on the build
machine; the kernel keeps the part that touches registers.

### 1. Installing, starting, updating

| Step | What |
|---|---|
| 1.1 | `crates/boot`: which disk the system was started from, which root belongs to it, options of a start, the record of the last starts, firmware entries |
| 1.2 | `crates/fs` writes a partition table and formats FAT32 |
| 1.3 | The runner: an empty target disk, firmware variables that are kept, a firmware with Secure Boot |
| 1.4 | The kernel takes the root that belongs to the disk it was started from, reads options, and says whether Secure Boot is on |
| 1.5 | The log on disk |
| 1.6 | A panic is written to the disk, and the next start says so |
| 1.7 | System calls for whole disks, with claims: nobody writes where a volume is in use |
| 1.8 | The variables of the firmware after the start |
| 1.9 | Safe mode, reached by F8, with a mark in the taskbar |
| 1.10 | A boot manager; the kernels of two versions on the volume (`/System/Versions`) |
| 1.11 | `crates/setup`: looks at the disks, makes a plan, carries it out, repairs |
| 1.12 | `setup.app` on the desktop of the live image |
| 1.13 | Good starts are counted; a new version starts on trial and the one before comes back if it fails |
| 1.14 | `reboot safe`, `reboot recovery`, the page *Start* in Settings |
| 1.15 | `recovery.app`: repair, going back, a look at the last failure, a prompt |
| 1.16 | `welcome.app`: language, keyboard, zone, account at the first start; rules for summer time |
| 1.17 | An update file, signed, and the tool that makes it |
| 1.18 | `update.app`, from a file |
| 1.19 | A catalogue of programs, and packages that say what they need |
| 1.20 | Programs and updates from the network |
| 1.21 | Signing for Secure Boot (optional, last) |

### 2. Disks and files

| Step | What |
|---|---|
| 2.1 | Finding the root in a file of its own |
| 2.2 | Sector sizes other than 512 bytes in `crates/fs`; other partition tables are recognized |
| 2.3 | NVMe: what needs no hardware |
| 2.4 | A lock for each disk |
| 2.5 | The NVMe driver |
| 2.6 | Disks with sectors of 4096 bytes |
| 2.7 | A file is replaced in one step; the volume is marked clean when nothing is being written; `sync` |
| 2.8 | A test disk that loses power at every write, for any file system |
| 2.9 | FAT32 and the partition table are read from their second copies and written back |
| 2.10 | Repair of FAT32: chains, crossed files, free space, lost clusters |
| 2.11 | **DuffFS**, a file system with a journal, checksums, owners and rights; its format in `docs/DUFFFS.md` |
| 2.12 | A second reader of DuffFS, written from that document alone |
| 2.13 | Check and repair of DuffFS |
| 2.14 | DuffFS as the root, by choice |
| 2.15 | The runner records what a machine writes and cuts the power at each place |
| 2.16 | Several volumes: `/Volumes`, the commands `disks`, `eject`, `check` |
| 2.17 | USB disks that come and go |
| 2.18 | Several disks in the File Explorer, on the desktop and in the bin |
| 2.19 | Checking and repairing from the desktop |
| 2.20 | Owners and rights of files |
| 2.21 | `crates/crypt`: AES-256-XTS |
| 2.22 | An encrypted root |
| 2.23 | The settings that are needed before the root is there: `\DUFFOS\SETTINGS.TXT` on the EFI partition |
| 2.24 | DuffFS as the default of images and installer |

### 3. Buses, input, devices

| Step | What |
|---|---|
| 3.1 | `kernel/src/irq/`: interrupts of PCI devices by MSI-X, MSI or a line, and tasks that sleep until one comes |
| 3.2, 3.3, 3.4 | USB, SATA and the network adapter by interrupt |
| 3.5 | The interrupt lines of boards without MSI, read from ACPI |
| 3.6 | The USB driver divided by what it does: the tree of devices, classes, storage, input |
| 3.7 | Hubs |
| 3.8 | `crates/hid`: report descriptors |
| 3.9 | Keyboards and mice in their full protocol, tablets, side buttons, volume keys |
| 3.10 | USB devices played by the runner |
| 3.11 | Touchpads on USB: tap, two fingers, speed; a page in Settings |
| 3.12 | The transfers that sound and cameras need |
| 3.13 | Touchpads of laptops, on I2C |
| 3.14 | USB devices driven by programs of the system |
| 3.15 | `crates/print`: a page as a picture, in the languages of printers and as PDF |
| 3.16 | `print.app`: into a file, over the network (raw and IPP) |
| 3.17 | USB printers |
| 3.18 | A camera and `camera.app` |
| 3.19, 3.20 | Bluetooth: adapters that need no file of their maker, the surroundings, then keyboards and mice of the classic kind |
| 3.21 | Bluetooth Low Energy (optional, last) |

### 4. The kernel

| Step | What |
|---|---|
| 4.1 | Address translations are given up in the right order; the compiler moves nothing across the instructions that need it |
| 4.2 | Shorter sections with a lock held: the log, the heap |
| 4.3 | What each processor has of its own; locks that know their holder |
| 4.4 | One place that flushes translations, for all processors |
| 4.5 | Several processors: up to 64, one queue of tasks |
| 4.6 | All scenarios with four processors |
| 4.7, 4.8 | Vector registers of programs (SSE, AVX), and programs with floating point |
| 4.9 | Five levels of priority; a lock lends the level of who waits for it |
| 4.10, 4.11 | Threads and waiting on a word of memory, in the kernel and in the SDK |
| 4.12, 4.13 | Several windows of one program |
| 4.14 | Large pieces of memory outside the heap |
| 4.15 | A keeper of the memory: a program is ended before the kernel fails |
| 4.16 | Swap, in a partition, with a new key at each start |
| 4.17 | The promise about the contract, and programs of 0.6.0 that keep it |
| 4.18, 4.19 | Read-only parts of programs are shared; one shared library, the fonts |

### 5. Security

| Step | What |
|---|---|
| 5.1 | Random numbers: step 7.2 |
| 5.2 | `crates/secrets`: passwords (Argon2id), the area with the keys, a recovery key |
| 5.3 | `crates/guard`: who may do what, as rules that are tested without a system |
| 5.4 | Buttons and fields that the kernel and the SDK both draw |
| 5.5 | The surface that asks for a password: drawn by the kernel, out of reach of programs |
| 5.6 | Users: signing in, locking, signing out, a home and a registry for each |
| 5.7 | The page *Users* in Settings |
| 5.8 | Administrator's rights, asked for once with a reason |
| 5.9 | Permissions of a program: files, network, devices; asked at the first use |
| 5.10 | A file the user chooses is a file the program may open |
| 5.11 | Permissions in the Installer and in Settings |
| 5.12 | Signatures of packages, updates and the catalogue (Ed25519) |
| 5.13 | Programs, stacks and heaps at random places |
| 5.14, 5.15 | Protection against the speculation of the processor; the kernel out of the page tables of programs where the processor needs it |
| 5.17, 5.18 | An encrypted disk: unlocking at the start, choosing it at the installation |

### 6. Energy

| Step | What |
|---|---|
| 6.1, 6.2, 6.3 | `crates/aml`: an interpreter for the bytecode of ACPI |
| 6.4 | Tables of our own for the tests |
| 6.5, 6.6 | Events of ACPI, and the interpreter in the kernel |
| 6.7 | The power button |
| 6.8 | The embedded controller of laptops |
| 6.9 | Battery, mains, lid, temperature, brightness; the command `power` |
| 6.10, 6.11 | A sign in the taskbar, a page *Power* in Settings |
| 6.12 | Deeper idling and the speed of the processor, left to the processor |
| 6.13 | No timer while nothing happens |
| 6.14 | Light sleep: everything waits, nothing is switched off |
| 6.15, 6.16 | Devices that sleep and wake; deep sleep (S3), off by default |

### 7. Network

| Step | What |
|---|---|
| 7.1 | The interface to adapters: a table of drivers, the one with a cable is taken, a line for adapters that are known and not driven |
| 7.2 | `crates/random`: random numbers from several sources; the time in UTC |
| 7.3, 7.4 | Intel: the adapters on the board of office computers (I217 to I219), and 82576, I210, I350, I225 |
| 7.5, 7.6 | Realtek: 8139C+, 8168, 8125 |
| 7.7 | `crates/fetch`: HTTP with redirects and ranges; `curl.app` |
| 7.8, 7.9 | HTTPS in programs, after a trial of `rustls` |
| 7.10, 7.17, 7.11 | A firewall, as the user has defined it on 28 December 2026: each program is asked about each server, closed from outside, networks at home and public ones; its page in Settings |
| 7.12, 7.13 | IPv6, first the system, then programs (both built on 29 December 2026) |
| 7.14 | Network adapters on USB, and phones that share their connection |

### 8. The desktop

| Step | What |
|---|---|
| 8.1 | The desktop divided into files |
| 8.2 | How a program learns what the desktop looks like, and when that changes |
| 8.3 | Keyboard layouts, with AltGr and dead keys; a sign in the taskbar |
| 8.4 | Letters with accents, the euro and typographic signs; the font in more sizes, as files |
| 8.5 | `crates/lang`: the English text is the key, a language is a folder of text files |
| 8.6 | The desktop and the SDK speak through it |
| 8.7 | The programs translated, in five parts (a to e) |
| 8.8 | New pages of Settings: Appearance, Language, Notifications; date and time by hand |
| 8.9 | A dark theme, a choice of accents |
| 8.10 | A picture as the background |
| 8.11 | Windows snap to halves and quarters of the screen |
| 8.12 | Notifications, with a list of the past ones |
| 8.13 | The runner compares pictures and types on other layouts |
| 8.14, 8.15 | Scales of 100, 125, 150 and 200 % |
| 8.16 | The size of the screen changes without a restart, on adapters that have a driver |
| 8.17, 8.18 | Those of VMware and of QEMU (virtio) |
| 8.19 | Several screens |
| 8.20 | Painting less |

### 9. Sound and programs

| Step | What |
|---|---|
| 9.1, 9.2 | `crates/audio`: mixing, resampling, the routes through a sound chip |
| 9.3 | Sound for programs: 48,000 frames a second, two channels, 16 bits |
| 9.4, 9.5 | Intel HD Audio; the runner hears what a machine plays |
| 9.6, 9.7 | Volume: a sign, a panel, keys; a page in Settings; sounds of the system |
| 9.8 | Recording |
| 9.9, 9.10 | USB sound; sound after sleeping |
| 9.11, 9.13 | `crates/picture` (PNG, JPEG, BMP, GIF) and `pictures.app` |
| 9.14, 9.15, 9.16 | `crates/media` and `player.app`: WAV, FLAC, then MP3 and Ogg Vorbis |
| 9.17, 9.18 | ZIP: `crates/archive`, `archive.app`, the menu of the File Explorer |
| 9.19, 9.20 | A calculator that counts in decimal |
| 9.21 | `disks.app`: partitions and formats |
| 9.22, 9.23 | Backup, by snapshots |
| 9.24, 9.25 | Open files, pipes, waiting for several things at once |
| 9.26, 9.27, 9.28 | The shell: the language of `sh`, more commands, pipelines and jobs |
| 9.29, 9.30, 9.31 | A viewer for PDF |
| 9.32, 9.33 | A C library, and Lua as the first program in C |
| 9.34 | SQLite (optional, last) |
| 9.37 | The new programs on the image, in the Menu and in the kinds of files |

The numbers that are missing here (4.20, 5.16, 6.17, 7.16, 8.21 to 8.23,
9.12, 9.35, 9.36) stand under "What is cut, and why". 3.22, 4.21, 5.19, 7.15
and 8.24 were the documents of their areas; those belong to every step.

## The order, in waves

A wave is a set of steps that need nothing from each other that is not
there yet. The programs' repository goes along with every wave, and
`scripts/apps-commit.txt` names the commit that belongs to the system. **If
the work has to end early, it ends after a whole wave.**

**This table was overtaken on 23 December 2026, during wave 3.** Some points
of the list rest for now, and what is done in part is finished before anything
new is begun. On 26 December the browser was dropped, and what is left got its
order. The waves that hold, with the steps that rest, are in `PROGRESS.md`,
under "The order from here on (phase 7)". The steps and their numbers are the
same, and the last wave is the eleventh there too. The table stays as the
record of the first order.

| Wave | Steps | What there is at the end |
|---|---|---|
| 0 | 4.17, 4.1, 8.1, 2.1, the large files divided, the numbers of all new system calls, the runner prepared | the same system as before |
| 1 | 4.2, 4.3, 4.4, 4.7, 3.1; 1.2, 2.2, 2.3, 2.4, 2.7, 2.8; 7.1 to 7.6; 8.2, 8.4, 8.5, 8.9, 5.4 | interrupts by MSI, floating point, the network adapters of ordinary computers, a dark theme |
| 2 | 4.5, 4.6, 4.8, 5.14; 1.1, 1.3, 1.4, 1.5, 2.5, 2.9; 3.2, 3.3, 3.4, 3.6, 3.7; 8.6, 8.11, 8.12, 8.13 | several processors, NVMe, hubs, a damaged FAT32 that mounts, the root of the disk it was started from, notifications, snapping |
| 3 | 4.9 to 4.13, 5.2, 5.3; 1.6, 1.8, 2.6, 2.11, 2.13; 3.8, 3.9, 3.12, 8.3; 8.8, 8.7d | threads, priorities, an Italian keyboard, any mouse and keyboard on USB, a panic that leaves a report, sectors of 4096 bytes |
| 4 | 4.14, 4.15, 5.13, 5.15; 1.7, 1.9, 1.10, 1.11; 3.10, 3.11, 3.14, 6.4, 6.5; 5.5, 5.6, 5.12 | the boot manager, safe mode, accounts and a lock, signed packages, programs at random places, no panic for want of memory |
| 5 | 6.1, 6.2, 6.3, 6.6, 3.5; 2.14 to 2.17, 2.21; 7.7 to 7.10; 5.7, 5.8, 5.9, 5.11 | DuffFS by choice, sticks that come and go, HTTPS, the firewall, permissions |
| 6 | 1.12, 1.13, 1.14, 1.17, 2.23; 6.7 to 6.11, 6.14; 8.14, 8.16, 8.18; 2.10, 2.12, 2.18, 2.19, 2.20; 7.11, 8.7b | **the installer**, also beside another system; going back to the version before; battery, lid, light sleep; several disks in the File Explorer |
| 7 | 1.15, 1.16, 1.18, 1.19, 1.20, 2.24; 3.13, 6.12, 6.15, 6.16; 8.15, 8.17, 8.19, 8.20; 9.1 to 9.6, 9.11 | the first start, recovery, updates and a catalogue, scale, several screens, touchpads of laptops, sound |
| 8 | 9.24 to 9.27, 4.18, 4.19; 8.7a, 8.7c, 8.7e; 3.18, 3.19, 3.20; 9.7 to 9.10, 5.10 | pipes and scripts, Italian everywhere, camera, Bluetooth, USB sound, files that are chosen instead of allowed |
| 9 | 2.22, 4.16, 5.17, 5.18; 9.13 to 9.16, 9.28, 9.32, 9.33; 7.12, 7.13, 6.13; 3.15, 3.16, 3.17, 8.10 | an encrypted disk, swap, Lua, a player, pictures, IPv6, printing, a background |
| 10 | 9.17 to 9.23, 9.29, 9.30, 9.31; 7.14; reading exFAT; then what was left over, and 1.21, 9.34, 3.21 in this order | PDF, calculator, archives, disks, backup, network adapters on USB |
| 11 | 9.37; all scenarios with one and with four processors, on DuffFS, and on other models of processor; the documents; one list for the first start on a real computer; the release | 0.7.0 |

By this table all of the first part of the list was to be there after wave 7,
and most of the second.

What holds for every wave:

1. Wave 2 is not finished before the scenarios pass with four processors.
   From then on the whole suite runs twice at the end of a wave, with one
   processor and with four.
2. From the end of wave 2 every new text goes through `lang` in the change
   that brings it, with its Italian line. The steps 8.7 only translate
   what was there before.
3. Numbers that a scenario pins (memory amounts, sizes of pictures, the
   order of pages, the programs in the Menu) are changed in wave 11 and not
   before, except by writing `{n}` in their place.
4. The steps that can lose data or open a door are read by a second pair
   of eyes before they count: 1.12, 2.12, 4.5, 5.9, 5.12, 5.15.
5. "No scenario fails that passed before" is what a step is held to. Some
   scenarios depend on the build of the firmware or on the version of QEMU,
   and "all pass" cannot be reached on every machine.

## Decisions

Made before the work, where two parts of it wanted different things. Each
stands once here and holds for all steps.

**Processor and interrupts**

- `kernel/src/irq/` is the only place that gives out interrupt vectors, from
  0x50 to 0x7F. Whoever has none goes on by asking, as today: no driver
  fails for want of an interrupt.
- The page of code that starts a further processor is also the one that
  wakes the machine from deep sleep.
- A panic stops the other processors first and writes to the disk then. A
  processor that was stopped with a lock held never runs again, so the
  lock may be passed over.
- The kernel itself uses no vector registers. Where it calls code that
  does (the firmware), one function lends them.

**Memory and programs**

- Programs end below 0x4700_0000_0000 and shared libraries begin at
  0x4800_0000_0000, so that a random place never hits a library.
- No general dynamic linker: Rust has no stable calling convention. A
  shared library is linked to its address and entered through a table of
  functions.
- Swap is a partition that the installer makes. Its key is made anew at
  each start, so it never holds anything that can be read later.

**Disks and files**

- DuffFS is a format of our own and not ext4, because what has to be shown
  is that the state after a power cut is one the user has seen, and that
  can be tried for every write only if the order of the writes is ours.
  FAT32 stays for the EFI partition, for sticks, for live media, and for
  whoever chooses it. An existing FAT32 root is not converted.
- A DuffFS partition has a type of its own, so that Windows does not offer
  to format it. A FAT32 root stays "basic data". Both are accepted.
- The EFI partition has 200 MiB, and 264 MiB where the sectors have 4096
  bytes, which is what FAT32 needs there.
- The settings that are needed before the root is mounted (keyboard,
  language, size of the screen, number of processors) stand in
  `\DUFFOS\SETTINGS.TXT` on the EFI partition, as a copy. The record of the
  last starts is a single sector and only says what to start.
- The log is written to the disk when the desktop shows, at a line with
  WARN or FAILED, at the shutdown, and otherwise every five minutes: often
  enough to be of use and seldom enough for the volume to be marked clean
  in between.
- A version of the system is offered for going back only if it can read
  the root as it is now. The record names the oldest one that can.

**Security**

- One source of random numbers (7.2), started before the first program.
- One form of signature, one list of keys, for packages, updates and the
  catalogue.
- **Accounts are a choice.** Without one, the system starts to the desktop
  as today. With the first account the files move into a home of their own.
- Questions about passwords and rights are asked by the kernel, on a
  surface no program can draw on or read.
- A program without a line about permissions was made before there were
  any: it is asked about once and goes on working, as the promise wants.

**Network, sound, devices**

- HTTPS, printing and cameras are work for programs, not for the kernel: a
  mistake in a decoder then ends a program and nothing else.
- One format of sound crosses the border to the kernel. The SDK converts.
- A driver that cannot be tried here is written from the maker's documents,
  or, where those cannot be had, from what other free systems do with the
  device: facts are taken from them (numbers, meanings of bits, the order of
  steps) and no code. It says so in the log and in the README.

**The desktop**

- The signs of the taskbar are a list, from the clock outwards: network,
  sound, battery, bell, keyboard layout.
- New pages of Settings stand below *About* until wave 11 puts them in
  their final order, once.
- Keys that are new get numbers behind the ones there are. Volume and
  brightness are no keys for a program at all.
- The boot manager and the question for the disk's password know English
  and Italian and show the layout they use beside the field; the panic
  screen stays English.

**Things the list did not name, found while planning**

- Rules for summer time. Today's zone is a fixed number of minutes, and a
  clock set to Rome in winter would be wrong from March to October (with
  1.16).
- A key that says whether the clock of the computer has local time or UTC;
  the installer sets it to local when it finds Windows (with 1.12).
- Setting date and time by hand (with 8.8).
- Reading exFAT, which large sticks come with (wave 10).
- Lists that age: the certificates of HTTPS, the keys of signatures, the
  rules of the time zones. They are files on the volume, and an update of
  the system brings new ones (with 1.17).
- The size of all this. The areas that name a figure let the kernel grow by
  more than half a megabyte together, and some twenty programs join the
  live image.
  `PROGRESS.md` says after every wave how large both are.

## The numbers of the system calls

They were given out together, in wave 0, before the first of the new
calls was built, so that no two steps take the same one. They are not
repeated here:

- `crates/abi/src/call.rs` has every number with its arguments, in groups
  of sixteen;
- `crates/abi/src/contract.rs` says since which version of the contract
  each of them holds. What stands there under the version after the present
  one is **planned**: the number is taken, the kernel answers `BadCall`, and
  what the call takes and answers may still change;
- `crates/abi/src/error.rs` has the errors, given out in the same way.

The version of the contract is raised once, at the release. What has not
been built by then moves on to the version after it, because a promise
about something that is not there would have to be kept as well.

## What is cut, and why

| Step | What becomes of it | Why |
|---|---|---|
| 7.16 Wi-Fi | a line in the log and in Settings that names the adapter; network adapters on USB instead (7.14) | there is no adapter it could be tried with, and the adapters want files of their makers that are not free to pass on. It stays open |
| 9.36 a browser (a port of NetSurf), 9.35 sockets for C | dropped on 26 December 2026 | the port alone is larger than any wave here, and nothing else would use 9.35 |
| 3.21 Bluetooth Low Energy | optional, last | many keyboards and mice of today need it, so it is the first thing to add afterwards; nothing here can play one |
| 5.16 a kernel that moves itself | not built | it would hide the kernel by 12 to 18 bits at most and touches the first instructions of every start |
| 4.20 tagged address spaces (PCID) | not before 5.15 has been measured on a real computer | the emulator has none: it could be neither run nor measured |
| 8.21 to 8.23 vector code, several processors and hardware help for painting | after measuring, if painting is slow | speed cannot be judged in an emulator, and 8.20 gives most of it |
| 3D graphics | not | a driver for each family of adapters and a compiler for shaders |
| 9.12 WebP | not | 8,200 lines taken over for one format |
| 9.34 SQLite | optional, last | Lua proves the C library |
| 1.21 signing for Secure Boot | the state is detected and explained (1.4); signing is optional, last | the list asks for no more at first |
| 2.10 repair of FAT32 | the common damages only | the root is DuffFS by then |
| 6.12 speed of the processor | only what the processor does by itself (HWP, MWAIT) | the computers this is for have it |
| 6.13 no timer while idle | dropped if a scenario about time wavers | a small gain that touches every timer |
| 6.16 deep sleep | built, and off by default | without a driver for the graphics adapter the screen may stay dark after waking |
| 6.17 the deepest idling of new laptops | a note in the README | it needs a driver for every device in the machine |
| 9.30 colours for print in PDF | the simple formula | a large table for few files |
| SATA disks that come and go | not built | QEMU refuses it, so it could not be tried. USB does it |
| TRIM for SSDs | not built, and said in the README | it follows DuffFS once that has proved itself |

## What cannot be proven without real hardware

Everything is run in QEMU, and in VMware where the user does it. What
follows can be written from documents and tested as logic, and nothing
more. It is tried on the user's own computer at the end, by the one list
of wave 11, and until then the README calls it untried.

- **Disks:** real NVMe and SATA drives with sectors of 4096 bytes; what a
  drive keeps of its cache when the power goes.
- **Start:** the variables and the boot menu of a real firmware; Secure
  Boot; installing beside a real Windows or Linux.
- **USB:** hubs of USB 3, slow devices behind fast hubs, controllers with
  habits of their own; touchpads of laptops on I2C; real printers, cameras
  and Bluetooth adapters.
- **Network:** the adapters without an emulator (I217 to I226, RTL8168,
  RTL8125); HTTPS with servers of the internet; a real network with IPv6.
- **Processor:** a translation that was not flushed (an emulator forgets
  more often than a processor does and hides the mistake); protection
  against speculation and what it costs; PCID; the race of two real
  processors.
- **Energy:** battery, lid, embedded controller, brightness, how much is
  saved, waking from S3 through a real firmware.
- **Screen:** sizes a real monitor reports, several monitors, a panel of
  high density; VMware and VirtualBox themselves where only QEMU's version
  of their adapter was tried.
- **Sound:** that anything is heard, headphone sockets, USB headsets of the
  second version of the standard.
- **Speed of anything.** The performance of the system is measured at the
  end, on the user's own computer, and nowhere before.

## What the user should know

No plan changes these, and each is said in the README when its time comes:

1. Wi-Fi is not built. A laptop gets onto the network by cable, by an
   adapter on USB or by a phone on USB.
2. On a real computer there is one screen, in the size the firmware set or
   the next start sets. Changing it at once and using several screens need
   a driver for the graphics adapter, and only those of virtual machines
   have one. (Changing it at once is built for these since 29 December 2026.)
3. There is no browser in this round.
4. Installing beside Windows needs free space on the disk, which Windows
   itself has to make. DuffOS does not shrink a volume of another system.
5. Deep sleep is off until it has been tried on the machine in question.
6. What concerns real hardware is written from documents, or from what other
   systems do, and was tried against QEMU only.

## At the end of every wave

1. `cargo test` in both repositories.
2. Clippy the ways the CI runs it, on the system, the SDK, the programs and
   the two tools.
3. All scenarios (`cargo xtask test`), with nothing else running; from wave
   2 on with one and with four processors.
4. `PROGRESS.md`: what was done, what departs from this plan, what was
   found, what ran and what did not, what is open; README and TESTING.md
   where they are touched.

## Open points for the user

None stands in the way of the work. These were decided here and are the
user's to change:

1. DuffFS becomes the default for new installations only after a full run
   on it (2.24); FAT32 stays a choice in the installer.
2. Without an account nothing asks for a password, as today.
3. Deep sleep is off by default.
4. Which of the optional steps comes first if there is time: signing for
   Secure Boot, then SQLite, then Bluetooth Low Energy.
