# Shutdown sequence

**Code:** `kernel/src/power.rs`, `kernel/src/apps.rs`, `kernel/src/proof.rs`, `kernel/src/volumes.rs`

How the kernel ends the system and switches the computer off or restarts it. It undoes the [boot](boot.md) in the opposite
order and logs every step. What a user sees of it is in [Switching off](../guide/power.md).

## Who asks for it

| Call | Who | Unsaved work |
|---|---|---|
| `power::request` | the Menu, `shutdown` and `reboot`, the power button, the battery at 3 %, too much heat | programs ask, and *Cancel* calls the shutdown off |
| `power::request_now` | the battery at 1 %, too much heat for a minute | nobody is asked, an open question is ended, and a restart becomes a power-off |

Both wake the task `kernel`, which runs `power::shut_down`. Only the first request counts, but one that cannot wait takes its
place.

If somebody chooses to shut down or restart while the system asks for the password of the disk,
`power::shut_down_at_the_lock` runs instead. There are no programs and no volume yet, so it has only the last steps.

## Work that is not saved

1. Each window with such work comes to the front and asks: *Save*, *Don't save* or *Cancel*. The main window of a program
   comes last.
2. A program that is asking gets all the time it needs. One that does not react within 10 seconds loses its work, with a
   `[ WARN ]` line.
3. On *Cancel* the system goes on as before. The log says `Shutdown cancelled: the user chose to go on working in ...`.
4. If the screen is locked and there is such work, the shutdown is called off, because nobody can be asked.

## The steps

| # | What stops | To know |
|---|---|---|
| 1 | Programs with a window, the one started last first, the Desktop last | each has 10 seconds, then it is ended, with a `[ WARN ]` line |
| 2 | Program manager, other programs, clipboard, desktop, registry, users | the text console takes the screen back and shows the log |
| 3 | Swap | |
| 4 | The record of this start | on a disk with the boot manager the start is noted as a good one, if the ten seconds for that were not over yet. What was asked of the next start is logged |
| 5 | Network, sound, random numbers, Bluetooth | open sockets are closed and the adapter is reset, so that it writes no more into memory. A computer without a generator of random numbers keeps a seed for the next start |
| 6 | Input | |
| 7 | The log on the disk | **what comes after this is not in the file**, only on the screen and the serial port |
| 8 | The other volumes, all at once | 30 seconds for all together. One whose disk does not answer gets a `[FAILED]` line |
| 9 | The volume of the system | written out, unmounted and marked clean; the key of an encrypted disk is forgotten |
| 10 | Disks | the write cache is flushed. Before a power-off, disks are also told that the power will go |
| 11 | USB | the controllers are stopped, so that they do not write into memory that the firmware uses after a restart |
| 12 | Events of the firmware | a method that still runs has 2 seconds. Before a power-off the firmware is told (`_PTS`) and asked how to switch off; then the embedded controller stops |
| 13 | Memory keeper, other processors, scheduler, timer, interrupts | nothing but this task runs any more |
| 14 | The computer | see below |

A new part of the system stops before whatever it needs, and its line says `Stopped ...` with a number or two that is worth
knowing, such as how often it was used.

## Power-off and restart

Each way is logged before it is tried, because one that works leaves nobody to log it. After about two seconds without effect
comes the next.

| Order | Power-off | Restart |
|---|---|---|
| 1 | ACPI sleep state S5; ACPI mode is switched on first if the firmware has not done so | the ACPI reset register |
| 2 | `ResetSystem` of the firmware | the reset line of the keyboard controller |
| 3 | a line that says it has to be done by hand | `ResetSystem` of the firmware |
| 4 | | a triple fault |

## Reading the log

The lines that show a good end, here from a computer with one SATA disk:

```
[ INFO ] Power-off requested; shutting down
[  OK  ] Stopped user space (3 programs were started since boot, 0 still ran and were ended)
[  OK  ] Returned the screen to the system console
[  OK  ] Unmounted / (volume marked clean)
[  OK  ] Stopped disk 0 (QEMU HARDDISK on AHCI port 0; write cache flushed, put on standby)
[  OK  ] Stopped storage driver (1 disk)
[  OK  ] Masked all interrupt lines (24 I/O APIC inputs)
[ INFO ] Powering off: entering ACPI sleep state S5
```

`Unmounted / — the volume stays marked for checking` means that the next start checks it.

Further lines worth a look: `Stopped memory keeper (it had 1 program to end)` if memory ran out, `Disk 0 — 3 of its requests
failed while the system ran`, and `Interrupts — ... arrived that no driver was waiting for`.
