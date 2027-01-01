# The log

**Code:** `kernel/src/klog.rs`, `kernel/src/logfile.rs`, `kernel/src/crash.rs`, `kernel/src/panic.rs`

DuffOS writes a line for every step of the start, for what goes wrong while it runs, and for the shutdown. Look here first if something
does not work.

```
[  OK  ] Started storage driver (AHCI, 1 disk)
[FAILED] Storage driver — no SATA disk found
[ WARN ] Root file system — it was not unmounted cleanly; checking it
[ INFO ] Disk 0 partition 2: basic data partition "DuffOS", 86.0 MiB, first sector 83968
```

A line is written after the step, with what it really found. If a step fails, the line says why, and the start goes on if it can.

![The first screen of a boot log](../pictures/boot-log.png)

## Where to read it

| Where | What is there |
|---|---|
| `dmesg` at the prompt | the log since the start: the last 128 KiB of it |
| `/System/Logs/log.txt` | the log of this start, if DuffOS runs from a disk or a stick that it can write to. `log-1.txt` and `log-2.txt` are those of the two starts before |
| `/System/Logs/failure.txt` | the report of a fatal error, `failure-1.txt` the one before |
| `/System/Logs/check.txt` | what a check of the disk has found, if you asked for one |
| the screen | during the start and the shutdown |
| the serial port COM1 | everything, at 115200 baud, 8N1. QEMU and VMware write it to a file |

To show somebody the log, copy the file to a stick with FAT32. If DuffOS does not start any more, Linux can read it from the disk or
stick with the [tools of DuffOS](../building/building.md): `cargo xtask volume read <the stick> /System/Logs/log.txt`, with
`--password <password>` if the volume is encrypted.

What the single lines mean is in [What the boot log says](../internals/boot-log.md).

**What can be missing in the file:** it is written at the start, soon after a warning or an error, every five minutes if there is something
new, and at the shutdown. If the computer stands still, the last minutes may not be there. It holds 256 KiB at most and says so in its last
line if more came. Nothing is written with less than 1 MiB free, or after a write has failed. A live system from the ISO image has no file.

## When DuffOS stops with a red bar

A fatal error in the kernel stops the computer and shows a report on the whole screen: the reason, the place, the registers and the
addresses on the stack.

1. **Read the last lines of the screen.** They say whether the report was saved. If not, photograph the screen.
2. Start the computer again. A new version that was just installed gives way to the one before by itself (see
   [Starting an installed system](starting.md)).
3. If the report was saved, a notification says so, and it is in `/System/Logs/failure.txt`.

The report can be saved only if DuffOS runs from a SATA or an NVMe disk, not from a USB disk or from memory, and not if the error comes
before the disk is used. DuffOS says at the start if it cannot.
The file `/System/Logs/failure.raw`, of 64 KiB, is the room kept free for the report; leave it there.

If you built DuffOS yourself, `build/duffos-kernel.map` translates the addresses ("kernel image + offset") into names of functions.
How the report gets to the disk is in [The report of a panic](../internals/firmware-and-power.md#the-report-of-a-panic).
