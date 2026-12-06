# Testing DuffOS

There are two layers of automated tests, a check of the built images by
another system, and one short manual checklist. The CI runs everything but
the checklist on every push.

## 1. Host tests

Everything that does not touch hardware lives in ordinary Rust crates and is
tested on the build machine:

```
cargo test
```

| Crate | What its tests cover |
|-------|----------------------|
| `duffos-kcore` | ACPI table parsing (including damaged tables), ATA identify data, keyboard scan codes, mouse packets, PCI class names, the heap allocator (against a model, with random operations), the log ring buffer, the arithmetic of a disk that is kept in pieces |
| `duffos-fs` | GPT parsing, FAT32 name handling, the FAT cache; the driver against an independent implementation (`fatfs`) and an independent consistency checker: random operations, a full volume, power loss after every single write, a disk request failing at every single point, 4000 damaged volumes |
| `duffos-shell` | the command parser, the line editor, the scroll-back buffer, every command on a real FAT32 volume in memory, odd input |
| `duffos-explorer` | what the file explorer shows and how it reacts to keys, clicks, the wheel and to folders that change or vanish |
| `xtask` | the scenario parser, the disk image layout, the correction of the folders `fatfs` writes, every structure of the ISO image that a firmware or another system reads, the texts of the release packages |

## 2. Scenarios in QEMU

A scenario boots the real disk image or the real ISO image in QEMU without
a window, types and moves the mouse through QEMU's monitor, and checks the
serial log, the screen (screenshots) and, after the machine is off, the
contents of the disk image.

```
cargo xtask test            # all scenarios, about a quarter of an hour
cargo xtask test m6         # those whose name contains "m6"
cargo xtask test m4-reboot m8-iso                   # several parts of names
cargo xtask script tests/scenarios/m4-shell.txt     # a single one, with its steps shown
```

Serial logs are kept in `build/logs/<scenario>.log`, screenshots in
`build/shots/`. The commands a scenario can use are described at the top of
`xtask/src/script.rs`.

Scenarios build the kernel with test-only features. They are never part of
a normal build:

| Feature | What it adds |
|---------|--------------|
| `test-mirror` | copies what the command prompt and the file explorer show to the serial port |
| `crash-test` | the shell command `crash`, which brings the kernel down in several ways and makes the shutdown code skip its first methods |
| `small-screen` | uses at most 640x480 pixels of the screen |
| `force-x2apic` | switches the local APIC to x2APIC mode before setting it up, as some firmware does and that of QEMU and VMware does not |

What the scenarios cover (`tests/scenarios/`):

| Scenarios | Subject |
|-----------|---------|
| `m2-kernel-core` | CPU setup, memory management, interrupts, timer, heap, scheduler |
| `m3-storage`, `m3-other-devices`, `m3-no-sata-disk` | PCI, AHCI, GPT, FAT32 mount; an optical drive and a blank second disk; a disk on a controller without a driver |
| `m4-first-look`, `m4-shell`, `m4-input` | every shell command, line editing, history, Ctrl+C, scrolling |
| `m4-shutdown`, `m4-reboot`, `m4-power-loss-1..3` | data survives shutdown and reboot; a power cut is noticed and repaired at the next boot |
| `m4-whpx` | the same system under hardware virtualization; skipped, with the reason, where QEMU cannot use the Windows hypervisor (on other systems, and on Windows where it is switched off or not passed on to a virtual machine) |
| `m5-first-look`, `m5-explorer`, `m5-windows` | both windows; the explorer by mouse and keyboard; focus, overlap, dragging |
| `m5-screen-640x480`, `-832x624`, `-1024x768` | other screen sizes and another display adapter |
| `m6-shutdown`, `m6-reboot`, `m6-hung-program` | the shutdown log, step by step; a program that does not end |
| `m6-fallback-*` | every way of powering off and restarting, including a machine that cannot be turned off |
| `m6-panic`, `m6-page-fault`, `m6-stack-overflow`, `m7-out-of-memory` | the panic screen and its serial copy |
| `m7-bad-input`, `m7-keys`, `m7-mouse` | malformed commands, meaningless keys, overlong lines, typing and mouse use while a command prints |
| `m7-disk-full`, `m7-disk-read-error`, `m7-disk-write-error`, `m7-disk-timeout` | a full disk; sectors that cannot be read or written; a disk that stops answering |
| `m7-damaged-boot-sector`, `m7-damaged-fat` | a volume whose boot sector or file allocation table is destroyed |
| `m7-no-display`, `m7-no-keyboard-controller` | machines without a screen or without PS/2 ports |
| `m7-memory-48m`, `-52m`, `-64m`, `-6g` | too little memory for the kernel, for the desktop, just enough, and more than 4 GiB |
| `m7-cpu-qemu64`, `m7-cpu-nehalem`, `m7-cpus-4` | old processor models; more than one processor |
| `m7-no-pit`, `m7-x2apic` | a machine without the legacy timer chip (the timer is then measured against the ACPI PM timer); the local APIC in x2APIC mode |
| `m8-iso-boot` | the live system, started from the ISO image in a CD drive on a machine without a disk: the files are there and can be changed; a file of 3.5 MB comes back intact across the pieces the disk in memory is kept in; the explorer; a restart, after which the changes are gone; shutdown |
| `m8-iso-and-disk`, `m8-iso-on-disk`, `m8-iso-usb-stick` | the ISO image on a machine that also has a disk with DuffOS on it (which is left alone); the ISO image written to a SATA disk, and to a USB stick, as it is |
| `m8-iso-read-error`, `m8-iso-memory-96m`, `-128m` | a medium with a place that cannot be read; too little memory for the live image; the amount of memory the text on the ISO asks for |

The scenarios were written against QEMU 11.1 for Windows and the firmware
that comes with it. A few depend on that firmware: the `m7-memory-*` and
`m8-iso-memory-*` scenarios on how much memory it keeps for itself, and
`m7-x2apic` needs QEMU 9.0 or newer. The CI therefore runs all of them in
that QEMU build, and on Linux only eight that do not depend on such things.

## 3. A second opinion on the images

The disk image and the ISO image are written by the build tool, and DuffOS
reads them with code from this repository. `scripts/check-images.sh` asks a
system that shares none of that code:

```
cargo xtask image && cargo xtask iso && sudo scripts/check-images.sh
```

It needs Linux and root, because it attaches the images as loop devices and
mounts them (read-only). Linux has to find the partition table of the disk
image and both partitions; mount both file systems; find the kernel on the
first and exactly the files of `rootfs/` on the second; find the partition
table of the ISO image; mount it as ISO 9660 and see its three files; find
the boot volume at the place the partition table names and identical to the
file `EFIBOOT.IMG`; mount the boot volume and find the kernel and
`LIVE.IMG` on it; and find in `LIVE.IMG` a partition named `DuffOS` with
the files of `rootfs/`. Where `fsck.vfat` is installed, it checks each of
the four FAT file systems first, and anything it would repair counts as a
failure. It has one remark on these volumes, which is not a fault: the
count of free clusters is not filled in. The field is optional and `fatfs`
leaves it open; DuffOS fills it in when it unmounts a volume.

The same script looks at what DuffOS writes:

```
cargo xtask test m4-shell && sudo scripts/check-images.sh written
```

After a scenario that ends with a shutdown, the disk image holds the root
file system as DuffOS left it. With `written`, `fsck.vfat` checks that
volume (here it has to be installed), and Linux mounts it and reads every
folder and every file to its end.

The first time `fsck.vfat` saw the images, in the CI, it reported every
folder on them as damaged: the `fatfs` crate, which the build tool makes
the file systems with, writes the entries `.` and `..` in a way that
Linux, the firmware and DuffOS accept and the specification does not. The
build tool now corrects that (see "Dependencies" in the README).

## 4. The CI

`.github/workflows/ci.yml` runs on every push and pull request:

| Job | What it runs |
|-----|--------------|
| Linux (Ubuntu 24.04, QEMU and OVMF of the distribution) | the kernel build; Clippy over all crates, the kernel with and without its test features, warnings as errors; `cargo test`; the scenarios `m4-reboot`, `m6-shutdown`, `m8-iso-boot` and `m8-iso-usb-stick`; `scripts/check-images.sh written` after `m4-shell`, after `m7-disk-full`, and after `m4-power-loss-1` and `-2`; `cargo xtask dist`; `scripts/check-images.sh`; the `run.sh` of the QEMU package, and the ISO image of the release as the CD of a machine with 128 MiB of memory, each until the desktop is reported on the serial port |
| Windows (QEMU 11.1) | `cargo test`; all scenarios |

The serial logs and screenshots of the scenarios are kept with each run, as
`test-logs-linux` and `test-logs-windows`.

## 5. Manual checklist

For a machine the scenarios cannot drive, VMware in particular. Build the
normal image first (`cargo xtask vmware` or `cargo xtask image`), boot it,
and go through the list. The serial log (`build/vmware/serial.log` or
`build/serial.log`) holds everything the screen showed during the boot.

Boot

- [ ] The boot log scrolls by on a black screen, one line per step, and
      ends with the desktop. No line starts with `[FAILED]`.
- [ ] The serial log has the same lines, from `Initialized serial port` to
      `Started desktop`.
- [ ] The log names the display mode, the amount of RAM, every PCI device,
      the disk, both partitions and the mounted volume.

Desktop

- [ ] Two windows on a plain background: "Command Prompt" (in front, with
      the cursor) and "File Explorer". Nothing else.
- [ ] The pointer follows the mouse. A click on a window brings it to the
      front; its title bar turns blue. Alt+Tab does the same.
- [ ] A window can be dragged by its title bar, and not out of reach.

Command prompt

- [ ] `help` lists the commands; `ls`, `cd docs`, `pwd`, `cat shell.txt`
      work as described there.
- [ ] `mkdir /tmp/test`, `echo hello > /tmp/test/a.txt`,
      `cat /tmp/test/a.txt`, `rm -r /tmp/test` work.
- [ ] `dmesg` shows the boot log; Page Up and the wheel scroll back.
- [ ] Up brings the last command back; Ctrl+C stops `cat samples/numbers.txt`.
- [ ] A wrong command (`frobnicate`, `cat nothing`, `rm /`) is answered with
      one line that says what is wrong.

File explorer

- [ ] It lists `docs`, `samples`, `tmp` and `readme.txt` with type and size.
- [ ] A double click (or Enter) opens a folder; "Up" (or Backspace) leaves it.
- [ ] A folder made at the command prompt appears without doing anything.

Shutdown

- [ ] `reboot` shows the shutdown log (`Stopped ...`, `Unmounted /`,
      `Restarting`) and the machine starts again; files made before are
      still there.
- [ ] `shutdown` shows the same log, ending with `Powering off`, and the
      machine turns off.
- [ ] The next boot does not say that the volume was not unmounted cleanly.

Panic screen (needs `cargo xtask vmware --features crash-test`)

- [ ] `crash` shows a full-screen report: reason, location, task, registers,
      and the same text on the serial port. The machine stays halted.

Live system (a machine with the ISO image in its CD drive and no disk; see
"From the ISO image" in the README)

- [ ] The boot log has `Loaded live image from the boot volume` and
      `Registered live image as disk 0 (RAM disk, ...)`, and no line that
      starts with `[FAILED]` or `[ WARN ]`.
- [ ] The desktop, the command prompt and the file explorer work as above.
- [ ] `echo test > /tmp/a.txt`, then `reboot`: after the restart
      `cat /tmp/a.txt` says that there is no such file.
- [ ] `shutdown` ends with `Stopped disk 0 (RAM disk; its contents are not
      kept)` and `Powering off`, and the machine turns off.

On VMware Workstation 26 the list was gone through with the disk image
while DuffOS was written. For the release files, less was repeated, and
with the files as `cargo xtask dist` builds them on the development
machine (the published ones are built by the CI from the same sources, and
the CI has no VMware): the virtual machine as it is packaged was started, a
file was written and read, and it was shut down, started again and
restarted, with the file still there; and the "Live system" part was gone
through with the ISO image on a machine with 128 MB of memory. Both through
VMware's command-line tools, so without the mouse, and both once more after
the build tool began to correct the folders `fatfs` writes.

## 6. What is not covered

- Mouse movement and clicks under VMware are not part of any automated
  test. The scenarios drive the mouse in QEMU only; in VMware it has to be
  tried by hand (the last two items of "Desktop"). It was tried that way
  on VMware Workstation 26 and works.
- Code for machines that neither QEMU nor VMware imitates: 5-level paging
  (no firmware at hand turns it on) and screens whose pixels are not in
  blue-green-red order. Both are written and have never run.
- The ISO image on a physical disc or a physical USB stick, and in VMware
  with the CD drive on anything but the SATA controller.
- The whole set of scenarios on Linux, and anything at all on macOS.
- Real hardware. DuffOS has only run in QEMU and in VMware Workstation.
