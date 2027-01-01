# Groups of scenarios

**Code:** `tests/scenarios/`

The name of a scenario begins with its group. This page says what each group covers, so that you can choose what to run
after a change. What a single scenario tests stands in the comment at the top of its file.

```
cargo xtask test n-fw          # all whose name contains "n-fw"
head -5 tests/scenarios/n-fw*  # what they test
```

A filter matches anywhere in a name, so give more than one letter: `e-` is in many names, `e-acpi` is not. A number at
the end (`i1-panic`, `i1-panic-2` ...) marks parts that go on with the same
disks, in this order. `640x480` is the smallest screen, `it` the system in Italian.

## The groups by area

The letter is the area, the digit behind it a part of that area.

| Group | How many | What it covers | Examples |
|---|---|---|---|
| `a9` | 98 | programs and sound: Backup, Disks, PDF Viewer, Pictures, Archive, Player, Calculator, the language and commands of the prompt, programs in C | `a9-backup-full`, `a9-pdf-accents`, `a9-shell-commands` |
| `b` | 71 | devices: USB, hubs, interrupts, touchpads on I2C, Bluetooth, cameras, controllers that sleep | `b-usb-hub-deep`, `b-irq-disk-lost`, `b-bluetooth-adapters` |
| `d8` | 50 | the desktop: themes, languages, size of the screen, Menu, notifications, windows in halves, pages of Settings | `d8-theme-programs`, `d8-screen-keep`, `d8-menu-640x480` |
| `e` | 38 | energy: power button, lid, battery, brightness, temperature, ACPI events, embedded controller, rest | `e-lid`, `e-thermal`, `e-ec-answers` |
| `i1` | 45 | the start: which disk is the root, a system beside DuffOS, entries of the firmware, the log and the report of a panic on the disk | `i1-options`, `i1-two-sticks`, `i1-panic-2` |
| `i2` | 42 | *Install DuffOS*: alone, beside Windows or Linux, as a repair, cut off | `i2-install-disk`, `i2-install-beside`, `i2-install-repair` |
| `i3` | 84 | boot manager, choices of the start, safe mode, Recovery, a version on trial; also printing and printers | `i3-choices-f8`, `i3-recovery-check-duff`, `i3-printer-cancel` |
| `i4` | 28 | updates from a file, *Programs and Updates*, packages that need others | `i4-update-ordinary`, `i4-updates-disk-2`, `i4-needs-it-640x480` |
| `i5` | 10 | the catalogue of programs and versions from the network | `i5-catalogue-again`, `i5-catalogue-ordinary` |
| `i6` | 15 | Secure Boot, and signed updates | `i6-secure-boot-another`, `i6-setup-mode` |
| `i7` | 13 | the guide of the first start; an update that Secure Boot would refuse | `i7-first-start-2`, `i7-update-secure-boot-key` |
| `k` | 78 | the kernel: several processors, threads, locks, memory that runs out, swap, guards of the processor, old programs | `k-smp-empty-places`, `k-swap-behind-gone`, `k-old-programs` |
| `n` | 61 | the network: adapters, HTTPS, IPv6, firewall, random numbers, summer time | `n-fw-answers`, `n-six-address`, `n-net-adapter-fails` |
| `s1` | 18 | cards in a reader, disks with a switch against writing, a stick with two tables | `s1-disks-locked`, `s1-stick-two-tables` |
| `s2` | 140 | disks and files: DuffFS, FAT32 and its repair, encrypted disks, NVMe, sticks, sectors of 4096 bytes, power cuts, rights | `s2-stick-eject`, `s2-encrypted-2`, `s2-rights-alone` |
| `s5` | 95 | security: users, signing in, lock, permissions, choosing files for a program, signed packages, the password of a disk | `s5-sign-in`, `s5-lock-click`, `s5-signed-640x480` |
| `u` | 1 | the folders of the system, under any name | `u-protected-folders` |

## The groups from before 0.7.0

These follow the order in which the system was built. They are still run.

| Group | How many | What it covers | Examples |
|---|---|---|---|
| `m2` | 1 | memory, interrupts, timer, heap | `m2-kernel-core` |
| `m3` | 3 | PCI, SATA, the volume of the system | `m3-storage`, `m3-no-sata-disk` |
| `m4` | 9 | the prompt: input, commands, shutdown, restart, loss of power | `m4-shell`, `m4-reboot` |
| `m5` | 2 | other display adapters and sizes | `m5-screen-1024x768` |
| `m6` | 12 | shutdown and its other ways, panics, programs that hang | `m6-shutdown`, `m6-page-fault` |
| `m7` | 24 | unusual machines and bad luck: much and little memory, full and failing disks, no display, old processors | `m7-disk-full`, `m7-no-display` |
| `m8` | 9 | the live system from the ISO image | `m8-iso-boot`, `m8-iso-and-disk` |
| `m9` | 12 | USB keyboards, mice and disks | `m9-usb2-disk`, `m9-usb-and-sata-disk` |
| `p2` | 10 | windows, Notepad, File Explorer, clipboard | `p2-clipboard`, `p2-twelve-windows` |
| `p3` | 4 | Settings, Task Manager, taskbar, sizes of the screen | `p3-task-manager`, `p3-settings` |
| `p4` | 21 | programs and what they may not do, registry, Installer | `p4-faults`, `p4-registry-damaged` |
| `p5` | 28 | icons, shortcuts, Recycle Bin, dragging | `p5-empty-start`, `p5-bin-full` |
| `p6` | 22 | the network with IPv4 and its commands, Clock, Registry Editor | `p6-net-82545em`, `p6-clock-locked` |

The numbers are those of version 0.7.0; `ls tests/scenarios | cut -d- -f1 | sort | uniq -c` counts again.
