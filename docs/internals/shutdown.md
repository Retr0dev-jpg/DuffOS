# Shutdown sequence

"Shut down" and "Restart" in the menu of the taskbar, `shutdown` and `reboot`
at the command prompt, and the power button of the computer, ask the kernel
task to shut down; a battery that is nearly empty and too much heat do it
without anybody. It undoes the boot in reverse, with a log line per step:

1. every program that holds work that is not saved is brought to the front and
   asks what to do with it: *Save*, *Don't save* or *Cancel*. *Cancel* calls
   the shutdown off, with a line that says so, and the desktop goes on as if
   nothing had been asked. Of a program with several windows each one with such
   work is asked, its main window last; while it shows a question in one of
   them, that one is brought to the front and the shutdown waits for the
   answer. (Behind the lock nobody can be asked, so the shutdown is called off
   if there is such work.) Where the power is about to go, at 1 % of the
   battery or after a minute of too much heat, nobody is asked, a question that
   is open is ended, and a restart becomes a power-off;
2. the programs are told to end, the one started last first, and are waited for
   (10 seconds at most; one that does not react is ended, with a `[ WARN ]`
   line), the Desktop last of them; then the program manager, user space (which
   ends the programs without a window that still run), the clipboard (with what
   it held), the guard, the notifications (with how many were shown), the
   taskbar, the window manager, the desktop, the languages, the registry (with
   the number of changes since boot) and the users (who is signed in, is signed
   out) stop, and the text console takes the screen back, showing the whole
   log, traced as before; swap, with how much went to the disk and came back; on a
   disk with the boot manager the start is written
   down as a good one, if it was shorter than the ten seconds after which that
   happens by itself; if something was asked of the next start, a line says
   what;
3. the network, on a machine that has one: the sockets that are still open are
   closed and the other sides told, the task of the stack ends (the line says
   how many frames were sent and received), and the adapter is reset, so that
   it writes no more into memory; the sound, which fades out, with how long
   something was played; the random numbers, which write a seed for the next
   start on a computer that has no generator; Bluetooth, which says good-bye to
   the devices, with how many there were;
4. input: the queue, the USB and PS/2 keyboard and mouse drivers, the touchpads,
   the PS/2 controller's interrupts; the controllers of the I2C buses, with how many
   transfers each has made;
5. the log on the disk, which is written for the last time; the variables of the
   firmware, with how often they were read and changed; the other volumes that are
   open, all at once, which may take 30 seconds together: one whose disk does not
   answer has a `[FAILED]` line and keeps nobody waiting longer; the file system
   service, and with it the syncs in the background, with how many there were;
   cached data is written; the volume is unmounted and marked clean; the place for the
   report of a panic; the key of an encrypted disk, which is forgotten;
6. the disks: write cache flushed, and before a power-off a SATA disk is put
   on standby, an NVMe disk is told that the power will go, and a USB disk
   that it will not be used any more (for the RAM disk of a live system
   there is nothing to do, and the line says that its contents are not
   kept); the storage driver;
7. USB: the USB task ends, then the hubs, and every controller is stopped, so
   that it does not go on writing into memory that whatever runs next (after a
   restart, the firmware) uses for something else; then the events of the
   firmware, with how many there were (one of its methods that still runs is
   waited for, two seconds at most), and how often the battery and the
   temperatures were asked for, which is once where there are none; before a
   power-off the tables of the firmware are asked how the chipset is switched
   off, and told that it will be; the embedded controller;
8. the memory keeper, with how many programs it had to end; the further
   processors, which are halted; the scheduler, the timer, the
   interrupts of the devices that had one, with how many each had, all
   interrupt lines;
9. power-off or restart.

A shutdown log, here with a File Explorer and a Command Prompt open, in
which `shutdown` was typed, on a computer with a SATA disk, a PS/2 keyboard
and no network. (A Notepad whose text is not saved comes first with a line
of its own, `Notepad (window 2) holds unsaved work; asking the user what to
do with it`, and the shutdown waits for the answer.)

```
[ INFO ] Power-off requested; shutting down
[  OK  ] Stopped Command Prompt (program 8; it ended with code 0; 856 KiB given back)
[  OK  ] Stopped command prompt (window 2)
[  OK  ] Stopped File Explorer (program 7; it ended with code 0; 1176 KiB given back)
[  OK  ] Stopped file explorer (window 1)
[  OK  ] Stopped Desktop (program 9; it ended with code 0; 1096 KiB given back)
[  OK  ] Stopped desktop icons (window 0)
[  OK  ] Stopped program manager (3 programs were started since boot)
[  OK  ] Stopped user space (3 programs were started since boot, 0 still ran and were ended)
[  OK  ] Stopped sharing the code of programs (0 of them found 0 KiB of theirs in memory)
[  OK  ] Stopped clipboard (it was empty)
[  OK  ] Stopped guard (0 questions since boot)
[  OK  ] Stopped notifications (0 shown)
[  OK  ] Stopped taskbar
[  OK  ] Stopped window manager (2 windows were opened since boot)
[  OK  ] Stopped desktop
[  OK  ] Stopped languages
[  OK  ] Stopped registry (nothing was changed since boot)
[  OK  ] Stopped users (none)
[  OK  ] Returned the screen to the system console
[  OK  ] Stopped random numbers
[  OK  ] Stopped input subsystem
[  OK  ] Stopped PS/2 keyboard driver
[  OK  ] Stopped PS/2 mouse driver
[  OK  ] Turned off the interrupts of the PS/2 controller
[  OK  ] Stopped log on disk (12 KiB in /System/Logs/log.txt)
[  OK  ] Stopped access to the variables of the firmware (read 0 times, changed 0 times)
[  OK  ] Stopped file system service
[  OK  ] Stopped background sync of / (0 syncs since boot, 0 of them marked it clean)
[  OK  ] Wrote cached file system data of / to its disk
[  OK  ] Unmounted / (volume marked clean)
[  OK  ] Stopped keeping room for the report of a panic
[  OK  ] Stopped disk 0 (QEMU HARDDISK on AHCI port 0; write cache flushed, put on standby)
[  OK  ] Stopped storage driver (1 disk)
[  OK  ] Stopped ACPI events (0 since boot)
[  OK  ] Stopped looking after the battery and the temperatures (read since boot: 1 and 1 times)
[  OK  ] Stopped memory keeper (it had no program to end)
[  OK  ] Stopped 3 further processors
[  OK  ] Stopped scheduler (983 task switches since boot)
[ INFO ] 1452 pages were taken away in 52 batches, and forgotten by every processor that knew them
[  OK  ] Stopped system timer after 5190 ms of uptime
[  OK  ] Released the interrupts of 1 device (00:1f.2 1130)
[  OK  ] Masked all interrupt lines (24 I/O APIC inputs)
```

Power-off tries, in order: the ACPI sleep state S5 (enabling ACPI mode
first where the firmware has not done so); the firmware's `ResetSystem`
call; and if neither works, a line that says the machine has to be switched
off by hand. A restart tries: the ACPI reset register; the keyboard
controller's reset line; the firmware's `ResetSystem`; a triple fault.
Each attempt is logged before it is made.
