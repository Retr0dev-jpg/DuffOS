# Boot sequence

**Code:** `kernel/src/main.rs`, `kernel/src/start/`, `kernel/src/boot/`, `kernel/src/esp.rs`, `crates/boot/src/options.rs`, `crates/boot/src/origin.rs`

What the kernel does between the firmware and the desktop, in which file, and what it can be told to do differently. How an
installed system picks the version to start is in [Starting an installed system](../guide/starting.md), the lines of the log
are in [What the boot log says](boot-log.md).

## Who starts the kernel

| Started from | The firmware loads `\EFI\BOOT\BOOTX64.EFI`, which is |
|---|---|
| a live medium, or a disk or stick that an image was written to | the kernel |
| a disk DuffOS was installed on | the boot manager (`bootmgr/`), which then starts a kernel from `\EFI\DUFFOS` |

The kernel is a UEFI application. `kernel_main` in `kernel/src/main.rs` is the list of the phases, in their order, and most
of them are functions in `kernel/src/start/`. Each step logs its real outcome when it has finished.

## The phases

| # | Phase | Where | What happens |
|---|---|---|---|
| 1 | Firmware | `kernel/src/start/firmware.rs` | the serial port; options, Secure Boot, settings for the start; the list of choices, if asked for; the screen and the boot console; the ACPI root pointer; the live image; then `ExitBootServices` and the memory map |
| 2 | Processor | `kernel/src/start/processor.rs` | features, GDT, TSS, IDT; the exception handlers are tested with a breakpoint |
| 3 | Memory | `kernel/src/start/memory.rs` | frames, page tables, heap, large pieces, each with a test; page tables for the services of the firmware. Then the log says what the system was started from, and with which options |
| 4 | Board | `kernel/src/start/processor.rs` | ACPI tables, interrupt controllers, the 100 Hz timer, the real-time clock |
| 5 | Scheduler | `kernel/src/start/processor.rs` | tasks; tests of switching, locks, levels, the log and the interrupts |
| 6 | Random numbers | `kernel/src/random.rs` | needed from the first program on |
| 7 | User space | `kernel/src/start/user.rs` | ring 3, system calls, guards, the loader; [six runs of a test program](user-space.md#the-test-at-the-start) |
| 8 | Other processors | `kernel/src/start/processor.rs` | started and tested. One that does not answer is left out |
| 9 | PCI, screen driver, firmware tables | `kernel/src/start/processor.rs`, `kernel/src/start/screen.rs`, `kernel/src/start/acpi.rs` | every device on the bus; the driver of a virtual display adapter; the programs in the ACPI tables, and the embedded controller |
| 10 | USB | `kernel/src/drivers/usb/` | controllers, ports, hubs, and the devices behind them |
| 11 | Disks | `kernel/src/start/storage.rs` | the live image as a RAM disk, then AHCI, NVMe and USB disks |
| 12 | Volume of the system | `kernel/src/start/storage.rs`, `kernel/src/start/root.rs` | [see below](#the-volume-of-the-system) |
| 13 | What the volume brings | `kernel/src/versions.rs`, `kernel/src/registry.rs`, `kernel/src/bootfile.rs`, `kernel/src/installer.rs`, `kernel/src/start/swap.rs` | the programs of this version; the variables of the firmware; the registry; the settings for the next start; an installation that was cut off is undone; swap |
| 14 | Network, sound, power | `kernel/src/net/`, `kernel/src/audio/`, `kernel/src/start/acpi.rs` | the network waits a few seconds at most for the cable, an address and the time; then sound, battery, temperatures and brightness |
| 15 | User and language | `kernel/src/users/`, `kernel/src/lang.rs` | who is signed in, or that the panel has to ask; both are known before the user is told anything |
| 16 | Input | `kernel/src/start/desktop.rs` | Bluetooth, USB, I2C and PS/2 keyboards and pointers. I2C and Bluetooth may come later than their phase |
| 17 | Desktop | `kernel/src/start/desktop.rs` | clipboard, programs, windows, taskbar, notifications, guard, and the program that draws the icons. Here the desktop takes the screen from the boot console |
| 18 | Last | `kernel/src/start/memory.rs`, `kernel/src/start/acpi.rs`, `kernel/src/economy.rs` | the memory keeper, the events of the firmware, the saving of power. **From here on the power button counts** |

After that the same task, `kernel`, runs `look_after_the_system`: it cleans up after programs, writes the log to the disk
and waits for a [shutdown](shutdown.md).

To add a step, put it into the phase it belongs to, after everything it needs, and log what came of it.

### The volume of the system

1. Read the partition table of every disk, and choose among the partitions named `DuffOS`: the one the options name, else
   the one on the disk the kernel was started from, else the first. The log says which, and why.
2. If it is encrypted, start the keyboard and the mouse now and ask for the password.
3. Check and repair it, if it was not unmounted cleanly or if `check` was asked for, and mount it as `/`.
4. Start the file system service, load the users, and make the folders that are missing. With users, each one's folders are
   made when they sign in.
5. Start the log on the disk, keep room for the report of a panic, and fetch the report of the last start if there is one.

No other volume is opened in these steps.

### The programs of this version

The boot manager can have started another version than the last time. So before any program is read, the kernel looks at the
`version.txt` in `/System/Apps`, `Libraries`, `Languages` and `Fonts`. A folder of another version changes places with the one
that is kept in `/System/Versions/<version>`. That is two moves; if the power goes between them, the next start makes the
second. A folder without a `version.txt`, as on an image, stays (`crates/pack/src/versions.rs`).

Once the start counts as a good one, `kernel/src/versions.rs` puts in order what an update has left: the boot manager is
replaced by that of this version, and versions that nobody can need any more are deleted.

### What is open at the end

| The system | What shows |
|---|---|
| as usual | the desktop with its icons, and no program |
| has users with passwords | the panel for signing in; no program runs before |
| was just installed | the guide of [the first start](../guide/installing.md#the-first-start) |
| was asked for Recovery | [Recovery](../guide/safe-mode-and-recovery.md#recovery) in place of the icons |
| has no volume | the Command Prompt that the kernel carries, without icons |

## When a step fails

The kernel goes on without what it can spare, with a `[FAILED]` or `[ WARN ]` line that says why:

* without a disk, the prompt says that no file system is mounted;
* without a keyboard, the desktop comes up all the same;
* without a framebuffer there is no desktop, and the log goes to the serial port;
* a USB controller, port or device that fails is left out.

It stops with `Boot — cannot continue without ...; system halted` if what everything else stands on is missing or fails its
test: a processor feature, the memory, the interrupts, the timer, the scheduler. If no memory is left, it also says that the
computer should have 128 MiB or more.

In the first start of a new version, such a stop is a panic, and the computer goes back to the version before. The same
happens if [nothing moves on for three minutes](../guide/starting.md#what-happens-with-a-new-version).

## The options of a start

The kernel takes its options from the first of these that there is:

1. the load options, if they begin with the word `duffos`: that is how the boot manager hands them over;
2. the file `\DUFFOS\OPTIONS.TXT` on the volume the kernel was started from.

The file is one line of words with spaces between them, in large or small letters. Unknown words are passed over.

| Word | What it does |
|---|---|
| `safe` | [safe mode](../guide/safe-mode-and-recovery.md) |
| `recovery` | safe mode with Recovery |
| `choices` | shows the list of choices without a key being held |
| `check` | checks the volume of the system before it is used |
| `acpi=off` | does not run the programs in the tables of the firmware, for a computer on which they do harm |
| `root=<GUID>` | uses the partition with this unique GUID; its name has to be `DuffOS`. If there is none, the log warns and another one is used |

Only the boot manager can say these:

| Word | Meaning |
|---|---|
| `manager` | the boot manager has started this kernel |
| `by=<version>` | the version of the boot manager |
| `trial=<version>` | this is the first start of a new version, and this is the one to go back to |
| `refused=<version>` | this newer version did not get to the desktop |

Where there is no boot manager, what was asked for with [`reboot safe`](../guide/starting.md#the-next-start) and the like
stands in `\DUFFOS\NEXT.TXT`. The kernel takes it out of the file before it acts on it, so that it holds for one start, and
it counts more than the words of `OPTIONS.TXT` for safe mode, Recovery and the list. What somebody chooses from the list
counts most.

## The settings for the start

The screen size, the number of processors, the language and the keyboard have to be known before the registry can be read.
`kernel/src/bootfile.rs` keeps a copy in `\DUFFOS\SETTINGS.TXT` on the partition the computer starts from. The registry is
right if the two differ, and the copy is written again.

## Secure Boot

The firmware checks the signature of the kernel; the kernel checks none itself. While [Secure Boot](../SECURE-BOOT.md) is on,
a kernel without a signature the firmware knows does not start, and the message is the firmware's own.
