# DuffOS

DuffOS is a minimal x86_64 desktop operating system written in Rust, from
scratch. It boots through UEFI, shows a complete log of its boot, and starts
a plain desktop with exactly two programs: a command prompt and a file
explorer. Nothing else.

* Kernel: Rust, `no_std`, no C. Assembly only where the CPU leaves no choice.
* Boot: the kernel is itself the UEFI application; there is no separate
  boot loader.
* Storage: SATA disk on an AHCI controller, GPT, FAT32 with long file names,
  reading and writing.
* Input: PS/2 keyboard (US layout) and PS/2 mouse.
* Graphics: the UEFI linear framebuffer, a bitmap font, rectangles.
* Runs in QEMU (with OVMF) and in VMware Workstation or Player.

Contents:
[Quick start](#quick-start) ·
[Building](#building) ·
[Running in QEMU](#running-in-qemu) ·
[Running in VMware](#running-in-vmware) ·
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

All of this was done on Windows 11. The build tool also looks for QEMU and
its firmware where Linux and macOS keep them, but building there has not
been tried; the `.sh` scripts were run in Git Bash on Windows only.

Then, from the root of the repository:

```
cargo xtask run             # build everything and boot it in a QEMU window
cargo xtask run --headless  # the same without a window; the log goes to build/serial.log
cargo xtask vmware          # build everything and write a VMware machine to build/vmware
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
| `scripts/run-qemu` | `cargo xtask run`: QEMU with a window |
| `scripts/run-qemu-headless` | `cargo xtask run --headless`: QEMU without a window, serial log in `build/serial.log` |
| `scripts/vmware` | `cargo xtask vmware`: the VMware machine |
| `scripts/test` | `cargo test`, then `cargo xtask test` |

## Building

`cargo xtask` is the build tool; it is a small Rust program in `xtask/`, so
nothing but Cargo is needed to build.

| Command | Result |
|---------|--------|
| `cargo xtask build` | the kernel: `target/x86_64-unknown-uefi/release/duffos-kernel.efi`, and a link map in `build/duffos-kernel.map` |
| `cargo xtask image` | the kernel and the disk image `build/duffos.img` |
| `cargo xtask run` | the image, booted in QEMU |
| `cargo xtask vmware` | the image as a VMware virtual machine in `build/vmware/` |

The disk image is a raw 128 MiB disk with a GUID partition table:

| Partition | Start | Size | Contents |
|-----------|-------|------|----------|
| 1, EFI system partition | sector 2048 | 40 MiB | FAT32 with the kernel as `\EFI\BOOT\BOOTX64.EFI` |
| 2, basic data partition named `DuffOS` | sector 83968 | 86 MiB | FAT32, mounted by DuffOS as `/`, filled from the folder `rootfs/` |

Both file systems are made by the build tool with the `fatfs` crate. The
kernel never formats anything; it finds its root volume by the partition
name `DuffOS`.

The image can be written to a USB stick or a disk as it is (see
[Real hardware](#real-hardware)).

## Running in QEMU

```
cargo xtask run                        # window; the serial log also appears in the terminal
cargo xtask run --headless             # no window; serial log in build/serial.log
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
qemu-system-x86_64 -machine q35 -accel tcg -cpu max -m 512M \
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

### The settings, for a machine made by hand

| Setting | Value |
|---------|-------|
| Guest operating system | Other > Other 64-bit |
| Firmware type | **UEFI** (not BIOS), Secure Boot **off** |
| Processors | 1 (more are detected and left unused) |
| Memory | 512 MB (128 MB works too; below 96 MB VMware does not start a UEFI machine at all) |
| Hard disk controller | **SATA** |
| Hard disk | "Use an existing virtual disk": `build/vmware/DuffOS.vmdk` |
| USB controller | remove it (keyboard and mouse are then PS/2 devices) |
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

Why these matter: DuffOS boots only through UEFI; its one storage driver is
for AHCI, which is what VMware's SATA controller is (not IDE, SCSI or NVMe);
and it has no USB driver, so it relies on the PS/2 keyboard and mouse that
VMware emulates.

Notes:

* Click into the window (or press Ctrl+G) to give the machine the keyboard
  and the mouse; Ctrl+Alt gives them back.
* After a kernel panic DuffOS halts the processor for good. VMware then
  shows a dialog saying that the CPU has been disabled by the guest
  operating system. That is expected; power the machine off.
* What was verified in VMware Workstation, and what was not, is listed in
  [Testing](#testing).

## Using DuffOS

After the boot log the desktop appears: a plain background and two windows.

![The DuffOS desktop with the Command Prompt and the File Explorer](docs/desktop.png)

* Click a window to bring it to the front and give it the keyboard, or
  press Alt+Tab.
* Drag a window by its title bar.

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
| `clear` | clears the window |
| `dmesg` | prints the kernel log, boot messages included |
| `reboot` | shuts down and restarts the computer |
| `shutdown` | shuts down and turns the computer off |

`> file` after a command writes its output to a file, `>> file` appends it:
`echo hello > note.txt`, `dmesg > boot.log`, `cat a b > both`. Names with
blanks go in quotes. Paths use `/`; `.` and `..` work.

Keys: Up and Down recall commands; Left, Right, Home, End, Backspace and
Delete edit the line; Page Up, Page Down and the mouse wheel scroll back;
Ctrl+C cancels the line or stops a running command.

**File Explorer**

It shows the name, the type and the size of everything in a folder. A
double click or Enter opens a folder; the button "Up" or Backspace goes to
the parent folder; the arrow keys, Page Up, Page Down, Home, End and the
wheel move through the list. The view follows changes made at the command
prompt by itself. It browses and nothing more: files are not opened.

The disk has a few files to look at: `/readme.txt`, `/docs/shell.txt`,
`/docs/explorer.txt` and `/samples`.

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
  src/drivers/         serial, framebuffer, PCI, AHCI, PS/2, real-time clock, the list of disks
  src/gui/             font, drawing, boot console, windows, desktop, terminal
  src/task.rs          tasks and the scheduler
  src/time.rs          system tick, calibrated delays
  src/sync.rs          spin lock and mutex
  src/klog.rs          the kernel log
  src/input.rs         the input queue
  src/fs.rs            the file system service
  src/shell.rs         the command prompt program (window, keys, files)
  src/explorer.rs      the file explorer program (window, drawing)
  src/power.rs         shutdown, power-off, restart
  src/panic.rs         the panic screen
  src/main.rs          the boot sequence
crates/kcore/        hardware-independent logic: ACPI and ATA parsers, scan codes,
                     mouse packets, heap allocator, frame bitmap, log ring
crates/fs/           block devices, GPT, the FAT32 driver
crates/shell/        the shell: parser, line editor, scroll-back, commands
crates/explorer/     the file explorer: what it shows and how it reacts
xtask/               build tool: kernel build, disk image, QEMU, VMware files, test scenarios
rootfs/              the files of the DuffOS volume
tests/scenarios/     scripted QEMU sessions
scripts/             wrappers around the build tool
docs/                the pictures in this file
```

The four crates under `crates/` contain everything that can be written
without touching hardware. They are `no_std` libraries that also build for
the host, which is where their unit tests run. The kernel supplies what is
left: the hardware, and the glue between it and those crates.

### Tasks

The kernel is one address space, running in ring 0. Inside it there are
kernel tasks, each with its own stack, scheduled round robin with a time
slice of 10 ms (100 Hz timer); a task that waits does not use the CPU.

| Task | What it does |
|------|--------------|
| kernel | runs the boot sequence, then waits for a shutdown request and runs the shutdown sequence |
| idle | halts the CPU when nothing else is ready |
| desktop | takes input events, moves the pointer and the windows, composes the screen |
| command prompt | the shell with its terminal window |
| file explorer | the explorer with its window |

The two programs are tasks of the kernel, not processes: there is no user
mode. They reach the rest of the system through three narrow interfaces: a
window (a pixel surface and a queue of events), the file system service,
and the power request.

### Drivers and services

* **Serial**: COM1, 16550, polled, used for the log only.
* **Framebuffer**: the linear framebuffer the firmware's Graphics Output
  Protocol provides, 32 bits per pixel, mapped write-combining. The mode is
  the largest one that fits 1280x800.
* **PCI**: configuration mechanism #1, all buses scanned, one log line per
  device.
* **AHCI**: SATA disks, 48-bit LBA, DMA, one command at a time, polled,
  through a 64 KiB bounce buffer; cache flush and standby at shutdown;
  recovery of the port after a failed command, with a reset of the link
  to the disk after a command that got no answer within 10 seconds.
* **PS/2**: the 8042 controller, keyboard (scan code set 2 translated to
  set 1, US layout, Caps Lock, Num Lock, keypad) and mouse (three buttons of
  which the left one is used, wheel).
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
* **Desktop**: windows are pixel surfaces owned by their programs. The
  desktop composes them into a copy of the screen in memory and copies the
  changed rectangles to the framebuffer.

### Unsafe code

`unsafe` is confined to the modules that talk to the CPU or to memory the
compiler knows nothing about: `arch/` (ports, control registers, descriptor
tables, interrupt entry), `mm/` (page tables, heap growth, MMIO and DMA
windows), `boot/` (UEFI calls), the task switch, the lock primitives, the
framebuffer writes, and the heap allocator in `crates/kcore`. Each block has
a `SAFETY` comment, and each module offers a safe interface: drivers such as
AHCI or PS/2 are written against `MmioRegion`, `DmaBuffer` and `Port` and
contain almost no `unsafe` themselves. Assembly appears in six files:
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
                        device registers (APIC, AHCI) and the framebuffer
                        are in here too, the framebuffer write-combining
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
* The firmware's runtime services stay mapped, because resetting through
  the firmware is one of the fallbacks of the shutdown code.
* The kernel image is about 640 KiB. After boot on a machine with 512 MiB,
  about 456 MiB are free.

The kernel is built without floating-point and vector instructions, so a
task switch saves only the callee-saved general purpose registers.

## Boot sequence

The firmware loads `\EFI\BOOT\BOOTX64.EFI` from the EFI system partition.
That file is the kernel. In order, each step with its own log line:

1. **Serial port**: COM1 is set up first, so that everything after it can
   be logged.
2. **Firmware handoff**: firmware vendor and version; where the kernel image
   was loaded; the framebuffer from the Graphics Output Protocol (the mode is
   switched if a better one fits); the boot console on that framebuffer; the
   ACPI root pointer; then `ExitBootServices` and the final memory map.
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
8. **Storage**: the AHCI controller, every port with a device, the disks.
9. **File system**: the partition table, every partition, the mount of the
   partition named `DuffOS`; a check and repair if the volume was not
   unmounted cleanly; the file system service.
10. **Input**: the PS/2 controller, the keyboard, the mouse, the input
    queue.
11. **Desktop**: the command prompt, the file explorer, then the desktop,
    which takes the screen over from the boot console.

A complete log of a boot is in `build/serial.log` after any run.

Steps that are not essential may fail: without a disk the system comes up
and the command prompt says that no file system is mounted; without a
keyboard the desktop comes up and the log says that nothing can be typed;
without a framebuffer everything up to the desktop runs, with the log on
the serial port.

## Shutdown sequence

`shutdown` and `reboot` at the command prompt ask the kernel task to shut
down. It undoes the boot in reverse, with a log line per step:

1. the programs are asked to end and are waited for (10 seconds at most;
   one that does not react is reported and left behind);
2. the desktop stops and the text console takes the screen back, showing
   the log;
3. input: the queue, the keyboard and mouse drivers, the controller's
   interrupts;
4. the file system service; cached data is written; the volume is unmounted
   and marked clean;
5. the disks: write cache flushed, and before a power-off the disk is put
   on standby; the storage driver;
6. the scheduler, the timer, all interrupt lines;
7. power-off or restart.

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
* **No user mode.** The task asks for a desktop with two fixed programs and
  explicitly for no third-party programs. The two programs therefore are
  tasks of the kernel. That removes system calls, address space switching
  and an executable loader. Their logic lives in separate crates with
  narrow interfaces, so the boundary is in the source code even though the
  CPU does not enforce it.
* **AHCI as the storage driver.** It is what VMware offers as "SATA", what
  QEMU's `q35` machine has built in, and what nearly every PC of the last
  fifteen years has. It is driven by polling, one command at a time: with a
  single CPU and two programs there is nothing to gain from interrupts and
  command queuing, and a lot less to get wrong.
* **Own FAT32 driver.** The file system is at the heart of both programs, so
  it is written here rather than taken from a crate, with long file names
  and an explicit ordering of writes. The existing `fatfs` crate is used on
  the host only, as an independent implementation to build the image and to
  test the driver against.
* **PS/2 input.** VMware and QEMU emulate it, and it needs a few hundred
  lines instead of a USB stack. The input queue between the drivers and the
  desktop does not know where events come from, so a USB HID driver can be
  added later without touching anything above it.
* **ACPI without AML.** Power-off needs one value from the DSDT. It is
  found by pattern instead of by an interpreter, with the firmware's
  `ResetSystem` as a fallback where that fails.
* **One CPU.** Further processors are counted and left halted, as the
  firmware left them.
* **Window placement.** Side by side if the screen is at least 1192 pixels
  wide; otherwise overlapping, with the explorer behind. The smallest
  screen the desktop is meant for is 640x480.
* **Cluster size of the image.** 512 bytes, because a FAT32 volume needs at
  least 65525 clusters and the image should stay small.
* **Fatal errors stay fatal.** A panic or an exception in the kernel halts
  the machine with a report instead of trying to carry on in an unknown
  state. That includes running out of kernel memory.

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
| [`fatfs`](https://crates.io/crates/fatfs) | formatting and filling the two FAT32 file systems of the disk image; reading the image back in test scenarios; cross-checking the kernel's FAT32 driver in its tests |

Everything else is written here: memory management, interrupt handling, the
scheduler, the drivers, the FAT32 and GPT code, the ACPI parsers, the
window system, the shell and the explorer.

## Real hardware

DuffOS has not been run on a physical machine. The hardware layer was
written so that it can be:

* Nothing in the kernel is specific to VMware or QEMU. Devices are found
  through ACPI and PCI, not assumed; the AHCI driver follows the
  specification rather than one controller; timer frequencies are measured.
* It boots through UEFI from a GPT disk, powers off and restarts through
  ACPI with fallbacks, and copes with more than 4 GiB of RAM, with further
  processors and with missing legacy devices (no PIT, no PS/2 controller).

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

What a machine needs today:

* UEFI firmware with Secure Boot off (the kernel is not signed) and a
  display the firmware drives through the Graphics Output Protocol.
* A SATA disk on a controller in AHCI mode that holds the image
  (`build/duffos.img` written to the whole disk). The firmware can also
  start DuffOS from a USB stick with the image on it, but DuffOS itself
  cannot read the stick: it then runs without a file system, and says so.
* A PS/2 keyboard and mouse. Some firmware presents USB keyboards and mice
  as PS/2 devices ("legacy USB support"); whether that still works after an
  operating system has started differs from machine to machine and is not
  something to count on.

What is missing for real hardware, and deliberately not started: USB (HID
and storage), NVMe, and anything that needs AML (the power button, laptop
lids, batteries).

## Testing

See [TESTING.md](TESTING.md) for the test layers and the manual checklist.
In short:

* `cargo test`: about 190 tests of the hardware-independent crates on the
  build machine, among them the FAT32 driver against an independent
  implementation, with power loss and disk failures at every single write.
* `cargo xtask test`: 52 scripted sessions that boot the real image in QEMU
  and drive it with keyboard and mouse, covering every milestone from the
  first log line to shutdown, panics, bad input, full, failing, silent and
  damaged disks and unusual machines.

Verified in VMware Workstation: boot with the full log on screen and on the
serial port; both windows; every shell command; Alt+Tab; the explorer by
keyboard, following changes made in the shell; shutdown and restart with
their logs; the panic screen; the restart fallbacks through the keyboard
controller and the firmware, and power-off through the firmware. All of
that was driven through VMware's command-line tools, which cannot move the
pointer; the mouse was tried by hand there and works.

Not tested in VMware: the triple-fault restart and the switch into ACPI
mode, which VMware's firmware never makes necessary.

## Known limitations

* **One CPU, no user mode, no memory protection between the programs.**
  By design; see [Design decisions](#design-decisions).
* **Storage**: one driver, AHCI. No IDE, NVMe, SCSI or USB disks. No
  hot-plug. Disks with sectors other than 512 bytes are not used. A disk
  that is slow to spin up may be missed, because a port without an
  established link counts as empty.
* **Disk errors** are reported and logged, and the port is recovered, but
  nothing is retried and bad clusters are not marked in the FAT.
* **Damaged volumes** are refused, not repaired. The only repair DuffOS
  makes is the one after an unclean shutdown (giving lost clusters back);
  it does not fall back to the second copy of the FAT.
* **File system**: FAT32 only (not FAT12, FAT16 or exFAT), one volume,
  found by the partition name `DuffOS` in a GPT. File names are limited to
  what a US keyboard can type when they are created here; other characters
  in existing names are shown as `?`. Time stamps are written but not shown.
  The write cache of the disk is flushed at shutdown, not after every
  command, so a power cut can lose the last changes; the volume itself
  stays consistent and is repaired at the next boot.
* **Input**: PS/2 only, US layout only. No USB keyboards or mice.
* **Graphics**: the firmware's framebuffer at up to 1280x800, drawn by the
  CPU. No mode switch after boot, no acceleration.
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
