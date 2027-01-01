# The log

Before the desktop, DuffOS shows a full-screen text console with one line
for every step of the boot, in this format:

```
[  OK  ] Started storage driver (AHCI, 1 disk)
[FAILED] Storage driver — no SATA disk found
[ WARN ] Root file system — it was not unmounted cleanly; checking it
[ INFO ] Disk 0 partition 2: basic data partition "DuffOS", 86.0 MiB, first sector 83968
```

![The first screen of a boot log](../pictures/boot-log.png)

The log is real. A line is written by the code that performs the step,
after the step has finished, with what it actually found; there are no
delays and no prepared text. If a step fails, the line says so and why, and
the boot goes on if it can (for example without a disk) or stops with a
line that says what is missing.

Every line goes to four places:

1. a ring buffer of 128 KiB in the kernel, which `dmesg` prints;
2. the serial port COM1 (115200 baud, 8N1), where QEMU and VMware write it
   to a file;
3. the screen, as long as the text console owns it (during boot and again
   during shutdown);
4. the file `/System/Logs/log.txt`, on a system that runs from a disk. On a
   stick that lies on a volume with DuffFS, which other systems cannot read:
   `cargo xtask volume read <the stick> /System/Logs/log.txt` can, on Linux, and in
   DuffOS it can be copied to a second stick with FAT32. If the volume is encrypted,
   the command takes `--password <password>`.

A line is in the log once it is in the ring, and whoever wrote it goes on.
The serial port and the screen are slow, and one task at a time shows there
what has not been shown yet, in the order of the ring. The interrupts stay
on meanwhile, unless the line comes from somebody who has them off anyway (a
handler of an interrupt that has something to report). Whoever writes a line
now and then does not wait; a task that writes more than can be shown does.

**The file on the disk** is there so that somebody whose computer has no
serial port, which is nearly everybody, can say later what happened. It is
written when the volume is mounted, when the desktop shows, half a second
after a warning or an error (not more often than every 30 seconds), every
five minutes if there is something new, and at the shutdown. The next start
makes it `log-1.txt` and the one before that `log-2.txt`. It holds 256 KiB
at most; what comes after that is not in it, and its last line says so. It
is written beside everything else and nobody waits for it; a disk that has
just failed is left alone for a minute, one that refuses the log is not
asked again, and with less than 1 MiB free nothing is written. What the last
file cannot have: what comes after the volume is unmounted, and an error that
stops the kernel, which has a file of its own (see below).

A shutdown is logged the same way, in the opposite order, down to the line
that announces the power-off or the restart. This is the screen at the end
of a shutdown; its upper half is the end of the boot log:

![The end of a boot log followed by a complete shutdown log](../pictures/shutdown-log.png)

A fatal error (a Rust panic or a CPU exception in the kernel) stops the
machine, with all its processors, and shows a full-screen report: the
reason, the source location or the faulting address, the processor and the
task that was running, all registers and the return addresses found on the
stack. The same text goes to the serial port, after the lines of the log
that had not been shown yet. `build/duffos-kernel.map` translates the
"kernel image + offset" addresses of the report into function names; for the
kernels of the scenarios it is `build/kernels/<features>.map`.

**The report is kept** on a SATA or an NVMe disk: at the next start it is in
`/System/Logs/failure.txt`, the one before it in `failure-1.txt`, and a
notification says so. For that DuffOS keeps 64 KiB of the disk free
(`/System/Logs/failure.raw`), and a kernel that has failed writes to those
sectors and to no others, past the file system: it reads all of them first,
and writes nothing if one of them does not say that it belongs to that file.
A system that runs from a USB disk or from memory cannot do that. It says so
at the start and once more on the screen of the report, which is then the
only place besides the serial port.

![The panic screen](../pictures/panic.png)

The pictures were taken in QEMU. The panic was caused on purpose, with the
`crash` command that only test builds have. (Its picture is older than the
report on the disk: today the last lines say whether the report was saved.)
