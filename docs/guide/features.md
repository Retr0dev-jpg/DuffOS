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

![The DuffOS desktop](../pictures/desktop.png)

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
  [Programs and Updates](updates.md)).
* Installing the system: a program of the system puts DuffOS on a disk, from
  the ISO image, from a stick or from another disk: on the whole of it, beside
  Windows or Linux in the free room, or over a DuffOS that does not start any
  more. It says beforehand what it will do and writes nowhere else. The first
  time the new system starts, a guide asks for the language, the keyboard, the
  place, who uses the computer, and what it is called. **It has never run on a
  real computer** (see [Installing DuffOS](installing.md)).
* Recovery: a start with one window that goes back to the version before, has
  the disk checked, puts the settings back, takes a program off, or writes anew
  what the computer starts DuffOS with (see [Recovery](safe-mode-and-recovery.md#recovery)).
* Users: a computer has none until somebody makes the first one, and then each
  signs in with a password, locks the screen and signs out, and has a home,
  settings and a Recycle Bin of his own. The page *Users* of Settings makes
  them. What is everybody's needs an administrator, and the system asks for one
  in a panel of its own where a program needs him (see [Users](users.md)).
* Processors: all those of the computer, up to 64, run the programs and the
  tasks of the system. Who is more urgent goes first: a program that
  computes takes nothing from the pointer, the keys and the menus. A program
  can do several things at once, in threads.
* An encrypted disk: *Install DuffOS* can encrypt the volume of DuffOS, names and all,
  and the computer asks for its password before it reads anything there. Without the
  password and without the recovery key nobody can read the files, the owner
  neither. What that keeps from whom, and what it does not, is in [An encrypted
  disk](encrypted-disk.md).
* Storage: a SATA disk on an AHCI controller, an NVMe disk, or a USB disk or
  stick, with sectors of 512 to 4096 bytes, and GPT. DuffOS runs from a file
  system of its own, [DuffFS](file-system.md), which keeps a journal, so that a power
  cut does it no harm, and an owner for each file. FAT32, with long names, is
  what sticks have, what the ISO image has, and what a DuffOS that was installed
  before goes on with; whoever wants other systems to read the volume of DuffOS
  can choose it. Damage on either is repaired. A stick that is plugged in while
  the computer runs is opened by itself, and another disk with a click on it;
  the File Explorer shows them all, checks them, and says when one can be taken
  out (see **Sticks and other disks** in [Using DuffOS](desktop.md)).
* Disks: a program that divides disks, formats partitions, writes an image to a
  stick and makes one of a disk (see [Disks](sticks-and-disks.md#disks)).
* Backup: once a day the files of a user are copied to another disk or a stick,
  with older states of them, and each state can be looked through like a folder.
  What is on that disk is **not encrypted**, unless the disk itself is (see
  [Backup](backup.md)).
* Input: keyboard and mouse, USB, PS/2 or Bluetooth, tablets and touch screens on
  USB, and touchpads that say where the fingers are, on USB and on the I2C bus of
  a laptop: tapping, scrolling with two fingers, dragging. The keyboard has seven
  layouts (US, US International, UK, Italian, German, French, Spanish), and
  System+Space changes between two of them. **No real touchpad and no real
  Bluetooth device was ever connected** (see **The touchpad** in [Using
  DuffOS](desktop.md), and [Bluetooth](bluetooth.md)).
* USB: a driver for xHCI controllers, written here like everything else, for
  keyboards, mice, tablets, disks, and headsets and loudspeakers, in the
  sockets of the computer and behind hubs. A program can drive a device of
  another kind itself, if it is allowed to: the one that prints does so with a
  printer, and *Camera* with a camera. A sign in the taskbar says as long as a
  program has a camera, and which one it is. **No picture of a real camera has
  been seen yet** (see [Camera](camera.md)).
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
  [Permissions of programs](permissions.md)).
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
  in [Using DuffOS](desktop.md)).
* A command prompt with the language of `sh`: pipes, patterns for the names of
  files, variables, decisions, loops, functions and scripts, and the usual
  commands for files and text, from `cp` and `mv` to `find`, `grep`, `sort` and
  `zip`. Programs run side by side in a pipeline, or in the background.
* Programs that others have written in C can be brought to DuffOS, with a C
  library of its own. The first is the language Lua. It is **not part of
  DuffOS**: whoever wants it makes its package, with one command (see
  [Programs](programs.md)).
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
  (see [Real hardware](real-hardware.md)). The TCP/IP stack is `smoltcp`, in
  the kernel. The address comes from a DHCP server or is set by hand, names
  are looked up, the clock is set from a time server, and the programs
  have sockets. `ipconfig`, `ping`, `nslookup`, `arp`, `netstat` and
  `curl` are commands of the prompt. A program can fetch over HTTPS, and
  `curl` does; the cryptography for it is the work of others, and **most of it
  was never audited**. Where a router offers IPv6 the computer has addresses of that kind
  too, and programs use them by themselves. No Wi-Fi.
* A firewall: a program is asked about before it reaches a server for the first time, by the name of
  the server; nobody gets in unless the user has said so, and nobody at all in a public network
  (see [Firewall](firewall.md)).
* Sound: what several programs play is heard together, on computers with Intel
  HD Audio, which nearly every PC has, and on headsets and loudspeakers on a
  USB cable. **It was heard in an emulator only.** How
  loud it is stands in the taskbar and in Settings, headphones have a volume of
  their own, and the keys of a keyboard for it work (see [Sound](sound.md)).
* Laptops: how full the battery is and how long it lasts, the brightness of the
  screen with the keys for it, and a shutdown in order before the battery is
  empty or when the computer is too hot. **No laptop has run any of it yet**:
  the batteries so far are those of the tests (see **The battery, the
  brightness and the heat** in [Using DuffOS](desktop.md)).
* The power button shuts the computer down in order, the way *Shut down* in the
  Menu does; closing the lid of a laptop does it as well if the user wants that.
* When memory runs short, what programs have not used for a while is moved to
  the disk, always encrypted, if there is a partition for that; an installation
  on a disk with enough room makes one (see [Swap](swap.md)). When it runs out,
  programs are refused more of it; and if the system itself needs what is left,
  it ends one program, says which one, and goes on.
* Processors that guess (Meltdown, Spectre and their relatives): the guards that
  a processor offers are switched on, and on those that are open to Meltdown a
  program runs without the kernel in its page tables. What stays open is in the
  log of every start.
* Secure Boot: DuffOS has no signature of Microsoft, so it starts with Secure
  Boot off, or with it on if somebody builds it signed with a key of their own
  and puts the certificate into the firmware
  ([docs/SECURE-BOOT.md](../SECURE-BOOT.md)).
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
QEMU. See [Releases and CI](../building/releases.md).

Contents:
[Quick start](../building/quick-start.md) ·
[Building](../building/building.md) ·
[The ISO image](../building/iso-image.md) ·
[Running in QEMU](../building/qemu.md) ·
[Running in VMware](vmware.md) ·
[Releases and CI](../building/releases.md) ·
[Keys of whoever publishes DuffOS](../building/keys.md) ·
[Installing DuffOS](installing.md) ·
[Using DuffOS](desktop.md) ·
[The network](network.md) ·
[The log](log.md) ·
[Architecture](../internals/workspace.md) ·
[Memory layout](../internals/memory-layout.md) ·
[Boot sequence](../internals/boot.md) ·
[Shutdown sequence](../internals/shutdown.md) ·
[Design decisions](../decisions/README.md) ·
[Dependencies](../building/dependencies.md) ·
[Real hardware](real-hardware.md) ·
[Testing](../testing/README.md) ·
[Known limitations](limitations.md)
