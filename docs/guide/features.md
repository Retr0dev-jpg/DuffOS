# What there is in DuffOS

**Code:** `kernel/`, `bootmgr/`, `crates/`, `DuffOS-Apps/`

DuffOS is a desktop operating system for 64-bit PCs with UEFI, written from scratch in Rust. This page lists what it
has, by subject, each with a link to the page that says more. What it cannot do is in
[Known limitations](limitations.md).

**DuffOS was never run on a real computer.** Version 0.7.0 was tried in QEMU, and in VMware only the versions up to
0.6.0. Every driver below has met virtual or made-up devices only; see [Real hardware](real-hardware.md).

![The desktop of DuffOS](../pictures/desktop.png)

## Trying and installing

| What | More |
|---|---|
| **A live system** from an ISO image, which keeps nothing after a restart, and ready-made machines for QEMU and VMware | [Running in VMware](vmware.md), [in QEMU](../building/qemu.md) |
| **Install DuffOS** puts the system on a whole disk, or beside Windows or Linux in free room. It also repairs a DuffOS that does not start. It says beforehand what it will do | [Installing DuffOS](installing.md) |
| **A guide at the first start** asks for the language, the keyboard, the place and the user | [The first start](installing.md#the-first-start) |
| **Updates** in one signed file, and a way back: if a new version does not get to the desktop, the one before starts again. No web address for updates is built in | [Programs and Updates](updates.md), [Starting](starting.md) |
| **Safe mode and Recovery**, for when something has to be put right: hold F8 down during the start | [Safe mode and Recovery](safe-mode-and-recovery.md) |
| **Secure Boot**, if you sign DuffOS with a key of your own. Otherwise it has to be off | [Secure Boot](../SECURE-BOOT.md) |

## The desktop

| What | More |
|---|---|
| **Windows** that move, resize, and take halves and quarters of the screen; a taskbar with a Menu and small pictures of the windows; notifications | [The desktop](desktop.md) |
| **Icons**, which are the files of a folder, and a Recycle Bin | [Desktop icons and the Recycle Bin](icons-and-recycle-bin.md) |
| **Light and dark**, with seven colours for the accent, and a choice of screen sizes | [Settings](settings.md) |
| **English and Italian** in the desktop, in every program of the system and in the Command Prompt. The names of the commands and the log are English | [Settings](settings.md) |
| **One clipboard** for all programs, and files that you drag from one window to another | [Copying and dragging](input.md#copy-and-paste) |

## The programs

| Program | What it is for | More |
|---|---|---|
| File Explorer | files and folders on all disks; "Open with" | [File Explorer](file-explorer.md) |
| Notepad, Calculator | text files; sums with results of up to 34 digits | [Small programs](small-programs.md) |
| Archive | looks into ZIP, tar and gzip files, unpacks and makes them | [Archive](small-programs.md#archive) |
| Pictures, PDF Viewer | JPEG, PNG, GIF and BMP; PDF documents with outline, links and search | [Small programs](small-programs.md) |
| Player | WAV, FLAC, MP3 and Ogg Vorbis, without a gap between the pieces | [Small programs](small-programs.md) |
| Camera | takes pictures with a USB camera | [Camera](camera.md) |
| Command Prompt | the language of `sh`: pipes, variables, loops, functions, scripts, and the usual commands for files and text | [Command Prompt](command-prompt.md) |
| Settings, Registry Editor | the settings of the system and of each program, kept as text files | [Settings](settings.md), [Registry](registry.md) |
| Task Manager | what runs, and what it takes | [Task Manager](task-manager.md) |
| Disks | divides disks, formats partitions, writes images to sticks and makes images of disks | [Sticks and disks](sticks-and-disks.md) |
| Backup | copies your files to another disk once a day and keeps older states | [Backup](backup.md) |

**More programs** come as packages (`.duff`). The Installer checks a package, says who signed it and what it asks for,
and asks you; Settings removes the program again. See [Programs](programs.md).

## Files and disks

* **Disks:** SATA (AHCI), NVMe and USB, with GPT. A stick is opened when you plug it in. See
  [Sticks and disks](sticks-and-disks.md).
* **File systems:** [DuffFS](file-system.md), with a journal, so that a power cut does not damage it, and an owner for
  each file; and FAT32, for sticks and for other systems.
* **An encrypted disk**, if you choose it when you install. Without the password or the recovery key nobody can
  read it, you neither. See [An encrypted disk](encrypted-disk.md).
* **Swap**, always encrypted, when memory runs short. See [Swap](swap.md).

## Users and safety

* **Users** with passwords, each with files, settings and a Recycle Bin of their own. What concerns the whole
  computer needs an administrator. See [Users](users.md).
* **Permissions:** a program that did not come with the system sees your files, the network or a camera only if you
  allow it. See [Permissions of programs](permissions.md).
* **A firewall** asks before a program reaches a server for the first time, and lets nobody in unless you said so. See
  [Firewall](firewall.md).
* **Programs are kept apart:** each runs in an address space of its own, outside the kernel. One that does what it may
  not is ended, and the system goes on.

## Network and devices

| What | More |
|---|---|
| **Network** by cable, with adapters of Intel and Realtek: IPv4 and IPv6, DHCP, names, the time, HTTPS. No Wi-Fi | [The network](network.md) |
| **Keyboards, mice, tablets, touch screens and touchpads**, over USB, PS/2, Bluetooth and I2C; seven keyboard layouts | [Input](input.md), [Bluetooth](bluetooth.md) |
| **USB** through xHCI controllers, hubs too | [Real hardware](real-hardware.md) |
| **Sound** through Intel HD Audio, and USB headsets and loudspeakers; several programs at once | [Sound](sound.md) |
| **Printing** on the network or on a USB cable, or into a PDF file | [Printing](printing.md) |
| **Laptops:** battery, brightness, lid, and a shutdown in order before the battery is empty | [Power](power.md) |
| **Processors:** up to 64 | [Tasks](../internals/tasks.md) |
| **A log** of every step of the start, on the screen, on the serial port and in a file | [The log](log.md) |

## For programmers

You can write programs in Rust with [the SDK](../sdk/README.md), or bring programs in C with a small
[C library](../sdk/c-programs.md). How the system works inside begins with [The map of the repository](../internals/workspace.md), and why it is
as it is stands in [Decisions](../decisions/README.md).
