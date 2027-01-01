# The map of the repository

**Code:** `Cargo.toml`, `kernel/`, `crates/`, `bootmgr/`, `sdk/`, `xtask/`, `languages/`, `rootfs/`, `tests/`, `scripts/`, `packaging/`

DuffOS is one Cargo workspace: a kernel that touches the hardware, 39 libraries that do not, an SDK for programs, and
a build tool. This page says what each folder is for; the comment at the head of each file says the rest. Which page
of the documentation is about which folder stands in the [table of the documentation](../README.md#from-the-code-to-the-pages).

## The folders

| Folder | What it is for |
|---|---|
| `kernel/` | The kernel, which is also the UEFI application that is started: the hardware, and the glue between it and the crates |
| `crates/` | Everything that can be written without touching hardware |
| `bootmgr/` | What the firmware starts on an installed system: chooses the version, and goes back to the one before if a new one fails |
| `sdk/` | What programs are built with: the other half of the system calls, windows, threads, files, network |
| `xtask/` | The build tool `cargo xtask`: images, QEMU, VMware files, releases, signatures, and the runner of the scenarios (`xtask/src/script/`) |
| `languages/` | The texts of the system in other languages, a folder for each; Italian so far |
| `rootfs/` | The files of the DuffOS volume, without what is built: programs, fonts, kernel, boot manager |
| `tests/` | The scenarios, and what they and the tests of the crates need |
| `scripts/` | Wrappers around the build tool, and `scripts/apps-commit.txt` |
| `packaging/` | The texts and scripts that go into the release packages |
| `.github/workflows/` | [CI](../building/ci.md) and [releases](../building/releases.md) |

## The kernel

| Part of `kernel/src/` | What it does |
|---|---|
| `main.rs`, `start/` | The boot sequence: the list of its phases, and what each does |
| `boot/` | The handoff from the firmware, and the choices of a start |
| `arch/` | The processor: tables, interrupts, timers, starting further processors, guards against speculation |
| `irq/` | Interrupts of devices: who has which vector |
| `mm/` | [Memory](memory-layout.md): frames, page tables, heap, address spaces, the memory keeper, swap |
| `task/`, `sync/`, `time.rs` | [Tasks](tasks.md), locks and their order, the clock that counts up |
| `acpi/`, `power.rs`, `firmware.rs` | The tables of the firmware and their events, batteries and heat; shutdown; calls to the firmware while the system runs |
| `drivers/` | Drivers: disks, screen, network adapters, PCI, PS/2, sound, USB, I2C |
| `audio/`, `bluetooth.rs`, `touchpad.rs`, `input.rs`, `display.rs` | What lies between these drivers and the rest |
| `net/` | The network: TCP/IP stack (smoltcp), addresses, names, sockets |
| `fs/`, `fs.rs`, `volumes/`, `volumes.rs`, `disklock/`, `disklock.rs` | The volume of the system, the other volumes, encrypted volumes |
| `gui/` | Windows, painting, the boot console; `gui/desktop/` is the desktop with its taskbar, menus and panels |
| `user/` | Programs: loading, running, threads, ending; `user/syscall/` has a file for each group of sixteen system calls |
| `apps.rs`, `clipboard.rs` | Which programs there are, and starting them with a window; the clipboard |
| `users/`, `users.rs`, `rights/`, `rights.rs`, `password.rs` | Who uses the computer, and which program may do what |
| `registry.rs`, `settings.rs`, `lang.rs` | The registry, the settings the kernel acts on itself, the language of the desktop |
| `klog.rs`, `logfile.rs`, `panic.rs`, `crash.rs` | The log in memory and on the disk, the panic screen, its report on the disk |
| `esp.rs`, `bootfile.rs`, `next_start.rs`, `proof.rs`, `versions.rs`, `installer.rs`, `first_start.rs` | What one start leaves for the next: options, versions, updates, installations that were cut off, the guide of a new system |
| `random.rs`, `room.rs`, `util.rs` | Random numbers, memory that can be refused, small helpers |

## The crates, in their order

A crate uses only crates of the rows above its own (tests may use others). The package of `crates/fs` is called
`duffos-fs`, and so on.

| Row | Crate | What it is for |
|---|---|---|
| 1 | `kcore` | What the kernel decides without hardware: scheduler, heap, registers and structures of devices, keyboard layouts, what goes when memory runs out |
| | `lang` | Texts and their translations, dates and numbers as a language writes them |
| | `text` | Editing text: the document behind Notepad and every text field |
| | `hid` | What keyboards, mice, tablets, touch screens and touchpads report |
| | `aml` | Runs the programs in the ACPI tables of the firmware, with limits |
| | `licences` | For the build tools: the crates of others, and the file with their licences |
| 2 | `abi` | The contract between kernel and programs: numbers of the system calls, errors, structures |
| | `fs` | Block devices, partition tables, FAT32, [DuffFS](../DUFFFS.md), rights of files |
| | `net` | Addresses, dates and time zones, SNTP, HTTP; no adapter and no stack |
| | `audio` | Mixing, levels, rates, and the codecs of Intel HD Audio and USB sound |
| | `bluetooth` | Classic Bluetooth for keyboards and mice |
| | `bootui` | The choices of a start, on the text console of the firmware |
| | `calc` | The arithmetic of the Calculator, and the command `calc` |
| 3 | `exe` | The executable format: reading, checking, placing at an address |
| | `gfx` | Drawing: canvas, font, theme, icons, controls, the layers of the screen |
| | `registry` | Keys, values, their text, the settings of the system, the programs of the system |
| | `explorer` | The File Explorer without drawing: listing, sorting, copying, moving |
| | `crypt` | A disk that lies encrypted on another one (AES-256-XTS) |
| | `power` | What is said about battery, plug and heat |
| | `fetch` | Fetching over HTTP, and the command `curl` |
| | `media` | WAV, FLAC, MP3, Ogg Vorbis |
| | `picture` | PNG, JPEG, BMP, GIF; writes PNG |
| 4 | `pack` | Packages and the file of a new version: format, installing, signatures |
| | `permits` | What programs ask for and what was said to that; the rules of the firewall |
| | `desk` | Shortcuts, the grid of the icons, the Recycle Bin, the list of notifications |
| | `tls` | TLS 1.3 and 1.2, on `rustls` and the cryptography of RustCrypto |
| | `archive` | ZIP, tar and gzip, read and written |
| | `player` | What a music player does behind its window |
| | `print` | Pages for paper, PDF, the languages and protocols of printers |
| | `uvc` | Cameras on the USB |
| 5 | `boot` | Which disk and volume a start came from, versions, everything the boot manager decides |
| | `guard` | Users, their homes, who may do what, the panel that asks for a password |
| | `secrets` | Passwords (Argon2id), the key area of an encrypted disk, recovery keys |
| | `random` | The generator of random numbers (ChaCha20) |
| | `backup` | Copies of files as they were at different times |
| | `catalogue` | The list of programs and versions that can be had |
| 6 | `shell` | The Command Prompt: its language, its commands, the line editor |
| | `setup` | Installing DuffOS onto a disk, and repairing it |
| 7 | `disks` | Partitions, new tables and images, for the program Disks |

`kernel/` and `sdk/` stand on row 5, `bootmgr/` on `boot`, `bootui`, `lang` and `registry`.

* All but `licences` are `no_std` libraries that also build for the host, where their tests run. Only `bootui` talks to
  the firmware, in two of its files.
* These never get into the kernel: `archive`, `backup`, `calc`, `catalogue`, `disks`, `fetch`, `licences`, `media`,
  `picture`, `player`, `print`, `setup`, `shell`, `tls` and `uvc`. What reads files and answers of strangers belongs
  into a program if it can.
* `cargo build` and `cargo test` leave out the kernel, the boot manager and `tests/stand-in/`, which build for UEFI
  only. `cargo xtask build` builds them.

## The tests

| Folder | What is in it |
|---|---|
| `tests/scenarios/` | Scripts that start DuffOS in QEMU and use it ([Scenarios](../testing/scenarios.md)) |
| `tests/files/` | Files that scenarios put on the volume, and the scripts that make them |
| `tests/scripts/` | Scripts for the Command Prompt that scenarios run |
| `tests/acpi/` | ACPI tables for the scenarios and for `crates/aml` |
| `tests/certificates/`, `tests/keys/`, `tests/secure-boot/` | Certificates and keys for tests. Everybody has them, so nothing real may be signed with them |
| `tests/stand-in/` | A small UEFI application that plays another system on the computer |
| `tests/frozen/` | Programs as released with earlier versions, which have to go on running. Never build them anew |

## The programs

No program is part of this repository. They are a workspace of their own, `DuffOS-Apps`, in a folder called
`DuffOS Apps` beside this one; `--apps <folder>` or the variable `DUFFOS_APPS` names another place. The
[SDK](../sdk/README.md) pages say how a program is written.

* **Branches.** The CI builds a branch of this repository with the branch of the same name there, or with `main` if
  there is none. A tag is built with the commit in `scripts/apps-commit.txt`.
* **`programs.txt`** in that folder lists what is built and where it goes on the volume: the 23 programs of the system
  in `/System/Apps`, the library `tls.dlib` in `/System/Libraries`, samples in `/samples`. The word `float` marks a
  program that is built with the registers for floating-point numbers.
* **The build** of an image builds the programs first and reads each with the checks of the kernel's loader. It stops if
  the note in a program says something else than the list of the kernel (`SYSTEM` in `crates/registry/src/programs.rs`).
* **The kernel carries a copy of the Command Prompt** (about 1.6 MiB). It starts when the file on the volume cannot be
  read, for instance without a usable disk. The log says which of the two runs.
