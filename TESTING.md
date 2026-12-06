# Testing DuffOS

There are two layers of automated tests and one short manual checklist.

## 1. Host tests

Everything that does not touch hardware lives in ordinary Rust crates and is
tested on the build machine:

```
cargo test
```

| Crate | What its tests cover |
|-------|----------------------|
| `duffos-kcore` | ACPI table parsing (including damaged tables), ATA identify data, keyboard scan codes, mouse packets, PCI class names, the heap allocator (against a model, with random operations), the log ring buffer |
| `duffos-fs` | GPT parsing, FAT32 name handling, the FAT cache; the driver against an independent implementation (`fatfs`) and an independent consistency checker: random operations, a full volume, power loss after every single write, a disk request failing at every single point, 4000 damaged volumes |
| `duffos-shell` | the command parser, the line editor, the scroll-back buffer, every command on a real FAT32 volume in memory, odd input |
| `duffos-explorer` | what the file explorer shows and how it reacts to keys, clicks, the wheel and to folders that change or vanish |
| `xtask` | the scenario parser and the disk image layout |

## 2. Scenarios in QEMU

A scenario boots the real disk image in QEMU without a window, types and
moves the mouse through QEMU's monitor, and checks the serial log, the
screen (screenshots) and, after the machine is off, the contents of the
disk image.

```
cargo xtask test            # all scenarios, about a quarter of an hour
cargo xtask test m6         # those whose name contains "m6"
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
| `m4-whpx` | the same system under hardware virtualization (Windows hosts only) |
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

## 3. Manual checklist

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

## 4. What is not covered

- Mouse movement and clicks under VMware are not part of any automated
  test. The scenarios drive the mouse in QEMU only; in VMware it has to be
  tried by hand (the last two items of "Desktop"). It was tried that way
  on VMware Workstation 26 and works.
- Code for machines that neither QEMU nor VMware imitates: 5-level paging
  (no firmware at hand turns it on) and screens whose pixels are not in
  blue-green-red order. Both are written and have never run.
- Real hardware. DuffOS has only run in QEMU and in VMware Workstation.
