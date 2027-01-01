# What the boot log says

**Code:** `kernel/src/start/`, `kernel/src/klog.rs`

Lines of the log to look for when you want to know how a start went, or write a scenario that waits for one. Numbers and names
are examples. Where the log is kept and how to read it is in [The log](../guide/log.md), the order of the phases in [Boot
sequence](boot.md).

To see a whole log, run `cargo xtask run` and read `build/serial.log`, or type `dmesg` at the prompt.

## The start itself

```
[ INFO ] Secure Boot is not offered by this firmware
[ INFO ] Screen size 1280x800: the largest size offered up to 1280x800 (the firmware passes on no EDID of the screen)
[ INFO ] Started from partition 1 of a SATA disk on AHCI port 0
[ INFO ] Options of this start: duffos root=D0FF05DA-5C02-4D1F-8103-445546464F53 (from \DUFFOS\OPTIONS.TXT)
[  OK  ] Started scheduler (5 levels, 10 ms time slice, up to 128 tasks)
[  OK  ] Started 3 further processors (4 in use, APIC IDs 0, 1, 2, 3; 335 ms)
```

There is no line about options if none were given.

What the processor lacks against speculation follows `Guarded against speculation (...)`, a line `Left open to speculation: ...`
for each gap. An emulated processor lacks more than a real one. On a processor with Meltdown there is also
`Programs run without the kernel in their page tables, ...`. See [Processors that
guess](user-space.md#processors-that-guess).

## Disks and the volume

```
[  OK  ] Detected SATA disk on AHCI port 0 as disk 0 (QEMU HARDDISK, 128.0 MiB, 262144 sectors)
[  OK  ] The system was started from disk 0; its volume is used
[  OK  ] Mounted DuffFS volume "DUFFOS" as / (disk 0, partition 2; 82.2 MiB total, 44.3 MiB free, 4096-byte blocks)
[  OK  ] Started log on disk (/System/Logs/log.txt)
[  OK  ] Started registry (nothing is stored yet; the defaults are in use)
[ INFO ] What the next start does: it can be asked for safe, recovery, choices, firmware, check
[  OK  ] Started swap (256.0 MiB, partition 3 of disk 0; a program may have up to 87.5 MiB from here on)
```

Without swap the line begins with `No swap:` and says why.

An encrypted volume has these lines before `Mounted`. They say whether a password or a recovery key has opened it, but not
whose it was:

```
[ INFO ] The disk is encrypted; waiting for its password
[  OK  ] Opened encrypted partition 2 of disk 0 (AES-256-XTS, pieces of 4096 bytes)
[  OK  ] Unlocked the disk (AES-256-XTS; password)
```

## USB and other devices

```
[  OK  ] Detected USB device on port 1: QEMU USB HARDDRIVE [46f4:0001], SuperSpeed, mass storage
[  OK  ] Detected USB device on port 5: QEMU USB Hub [0409:55aa], full-speed, hub
[  OK  ] Started USB hub on port 5 (8 ports, tier 1)
[  OK  ] Detected USB device on port 5-1: QEMU USB Keyboard [0627:0001], full-speed, keyboard
[  OK  ] Enumerated USB devices (3 connected, 3 in use, 8 ports, 1 hub)
```

How a port is named:

| Name | Which port |
|---|---|
| `5` | port 5 of the controller. It need not be the number printed beside the socket: a USB 3 socket is two ports, one for SuperSpeed and one for everything else |
| `5-3` | port 3 of the hub on port 5 |
| `1.3` | port 3 of the second controller, if there are several. They are counted from zero, in the order of the PCI scan |

| Device | Line | If there is none |
|---|---|---|
| Network | `Started network (...)` | `No network adapter found; the network is not used` |
| Sound | `Started sound (...)`, after a line for each codec and each socket | `No sound device found; what programs play is not heard` |
| Battery | `Found battery BAT0 (...)` | `No battery found; the computer runs from its plug` |
| Touchpad on I2C | `Initialized I2C controller at ...`, `Started touchpad driver for ... on I2C (...)` | no line |
| Bluetooth | `Started Bluetooth adapter on port 5 (...)` | no line |
| Camera | `Found a camera on USB port 5: ...` | no line |
| PS/2 | `Initialized PS/2 controller (...)` | `No PS/2 controller found; keyboard and mouse have to be USB devices`, which is no failure |

## The desktop

```
[  OK  ] Loaded users (none: this computer is used without accounts)
[  OK  ] Started window manager (no window is open; 1280x756 pixels for windows)
[  OK  ] Started Desktop (program 7, /System/Apps/desktop.app, a program of the system; 732 KiB in 4 parts and a stack of 256 KiB)
[  OK  ] Started desktop (1280x800, no window is open)
[  OK  ] Started memory keeper (if less than 15.9 MiB are left, it ends a program)
[  OK  ] Started ACPI events (interrupt 9 on interrupt line 9; the power button; 2 events of the firmware have a method)
```

`Started Desktop` is the program that draws the icons, `Started desktop` the desktop of the kernel. With users there is
`Nobody is signed in yet; no program is started before`, and later `Signed in Anna (administrator; home /Users/anna)`.

## While the system runs

| What happened | Line |
|---|---|
| A program was started | `Started notepad (window 3, opening /Home/Documents/Welcome.txt)` |
| It has ended | `Stopped Hello (program 10; it ended with code 0; 624 KiB given back)` |
| The system has ended it | `Ended Faults (program 9) — it tried to read from 0xffff800000000000, ... (page fault at instruction 0x43b6328eb7e7 (+0x107e7))` |
| A setting of the system was changed | `Changed registry (system/desktop/colour = Sage; saved to /System/Registry/system.txt)` |
| A stick was plugged in | `Opened FAT32 volume "STICK" as /Volumes/STICK (...)` |
| It was taken out in order | `Closed /Volumes/STICK (volume marked clean)`, `Disk 1 can be taken out (...)` |
| A program uses the camera | `Camera (program 10) has opened the camera on USB port 5: ...`, and `has let go of the camera` |
| The battery runs out | `The battery is at 3 %: the computer is shut down` |
| A wrong password | `Signing in — wrong password for Anna (1 in a row)` |

The number behind the plus in an `Ended` line is the address in the file of the program, which its developer can look up. The
one before it is different each time, because programs are loaded at a random address.

What is typed on a Bluetooth keyboard and the names of backed-up files are in no line.
