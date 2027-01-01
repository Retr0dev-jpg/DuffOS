# Boot sequence

The firmware loads `\EFI\BOOT\BOOTX64.EFI` from the EFI system partition of
the disk, or from the boot volume of the ISO image. That file is the kernel.
(On a disk that DuffOS is installed on it is the boot manager, which then starts
the kernel; see [Starting an installed system](../guide/starting.md).)
`kernel/src/main.rs` is the list of the phases below, and `kernel/src/start/`
has what they do (USB, the registry, the network and the installer have it
in files of their own). In order, each step with its own log line:

1. **Serial port**: COM1 is set up first, so that everything after it can
   be logged.
2. **Firmware handoff**: firmware vendor and version; where the kernel image
   was loaded; whether Secure Boot is on; the options this start was given (see
   below); the size of the screen that was chosen in Settings and how many
   processors are to be used, from `\DUFFOS\SETTINGS.TXT`; what this start was
   asked for by the one before it, if there is no boot manager, which is taken
   out of `\DUFFOS\NEXT.TXT` first; the choices of this start, if somebody
   holds F8 down, has asked for them before the restart, or the options say so
   (see [Safe mode](../guide/safe-mode-and-recovery.md)); the framebuffer from the Graphics Output
   Protocol, switched to the size that was chosen or that suits the screen,
   with a line that says why it is this size and one that says how many sizes
   there are to choose from; the boot console on that framebuffer; the ACPI
   root pointer; the live image, read from the boot volume if it carries one;
   random numbers of the firmware, if it has any; then `ExitBootServices` and
   the final memory map.
3. **CPU**: vendor, model, the features the kernel cares about; GDT and TSS
   with separate stacks for double faults, NMIs and machine checks; the
   record of the processor, which holds what each has of its own; IDT
   with all 256 vectors; exception handlers, tested with a breakpoint.
4. **Memory**: the kernel's own image sections; the physical memory manager;
   new page tables and the switch to them; a test that the CPU forgets where
   an address led when it is mapped anew (the same addresses are mapped
   twice, to other memory the second time, once with few pages and once with
   many; if it fails, the start ends here); the heap, tested by allocating,
   growing and freeing; large pieces with pages of their own, tested by whether
   all of it comes back; the page tables that the services of the firmware run
   with; and then, because it takes a heap to say it, which disk the system
   was started from.
5. **Platform**: ACPI tables (one line each), MADT, FADT, the soft-off
   state; legacy PICs masked; local APIC and I/O APIC; interrupt routing;
   timer calibration; the 100 Hz tick, with a check that ticks arrive; the
   real-time clock.
6. **Scheduler**: started and tested (a busy task must be preempted); then
   what needs tasks to be tested: the locks, the levels (who is woken goes
   before those of lower ones, and nobody waits for ever), the log, the
   interrupt with which one processor asks another to forget a page, the
   interrupts of devices. After that the **random numbers**, with what they
   are made from.
7. **User space**: the segments of ring 3; the gate of the system calls; the
   guards of the CPU (the kernel can neither run nor touch a program's memory
   by accident, and a program cannot ask where the kernel's tables are); the
   guards against processors that guess, with what they leave open, and a line
   that says so if programs run without the kernel in their page tables; the
   registers for floating-point numbers and vectors; the address spaces; the
   threads; the loader; then the test: six runs of a small program that the
   kernel carries, with the frames counted before and after, and a line that
   says what a system call costs.
8. **The other processors**: all of them are started, and tested (a task
   runs on each; what they add up together behind a lock is right; a page
   that changes is seen by all). One that does not answer has a `[ WARN ]`
   line. A computer with one processor has no line here, and in safe mode the
   line says that the others are not started.
9. **PCI**: every device, one line each; then the **tables of the firmware**:
   how much they describe, what in them did not work, and that their devices
   were started; and the embedded controller of a laptop, if there is one.
10. **USB**: every xHCI controller is taken over, reset and started (a line
    with its version, ports and device slots, and one that says how it
    interrupts); every port with a device, with the name, the vendor and
    product IDs and the speed of the device and what it will be used as; the
    hubs, and then the devices behind them; then a line with the totals. A
    machine without such a controller gets one line that says so.
11. **Storage**: the RAM disk of a live system, if there is a live image;
    the AHCI controllers, every port with a device, the SATA disks; the NVMe
    controllers and their disks; the USB disks.
12. **File system**: the partition table of every disk, every partition; which of
    the partitions named `DuffOS` is the root, and why; if it is encrypted, the
    keyboard and the mouse are started here already (step 17) and the password is
    asked for, in a panel that stands alone on the screen; its mount; a check and
    repair if the volume was not unmounted cleanly or if somebody has asked for one,
    and what was put in order (what is said of a DuffFS volume is under
    [DuffFS](../guide/file-system.md)); whether files have owners on it; the file system service,
    and the task that writes the volume out while the system runs; the users, or
    that there are none, and what a power cut has left undone of a change to them;
    the folders `Home`, `Home/Documents` and `Home/Pictures`, which are made if a
    volume lacks them, and likewise the folder of the desktop, with the seven icons
    of a new desktop in it, and the folder of the Recycle Bin, which a volume
    written by 0.4 does not have (a line for each that was made; a desktop the user
    has emptied stays empty; on a computer with users all of these are looked at
    when somebody signs in); the log on the disk; the place for the report of a
    panic, and what the last start may have left there; on a disk with the boot
    manager, whether this is the first start of a new version, and the programs,
    libraries, texts and fonts of the version that runs, which are put into their
    place if another one ran last; whether the variables of the firmware may be
    used; the registry, with the number of branches and values it found in
    `/System/Registry` (a settings file of 0.3 is taken over into it, and what a
    change that was cut short left behind is cleared); then whether the settings
    that the start has gone by are those of the registry, with a line that has all
    four of them; what the next start can be asked for on this computer, and what is
    left of a wish that was not done; then an installation that was cut off is
    undone, if its journal is there; on a computer with users that waits until
    somebody signs in; and swap, with how large the partition is and how much a
    program may have now, or why there is none. (On a computer whose processor and
    firmware have no generator of random numbers, the seed of the last run is read
    before the registry, and another one put in its place.) No other volume is
    opened, and no line speaks of any.
13. **Network**: every adapter there is a driver for, with its address on
    the cable; the one that is used started, with the way it interrupts; the
    stack and its task, with the name of the computer and where the address
    comes from; then, each as far as it comes within a few seconds, the
    cable, the address and the time (see [The network](../guide/network.md)).
    Without an adapter this step is one line, and so it is in safe mode.
14. **Sound**: every controller for it, what each codec behind it has, and by
    which way the sound gets there; then what is used, and how loud it is.
    Without one this step is one line, and so it is in safe mode.
15. **The battery, the temperatures and the brightness**, a line for each that
    the tables of the firmware have, or one that says that there is no battery;
    in safe mode there is none. When the desktop is there, a line says how the
    processors rest, by what their speed is set, and whether the clock ticks while
    nobody works (`Started processor power management`).
16. **Who and in what language**: who is signed in, if there is one user without
    a password, or that nobody is yet; the languages, with the one in use. Both
    are known before anything can be plugged in that the user is told about.
17. **Input**: the USB keyboards, mice, tablets and touchpads, and the USB task that
    watches the ports from here on; what the tables of the firmware have on an I2C
    bus, which a task of its own looks for, so that its lines can come later; the
    PS/2 controller, its keyboard, its mouse; the input queue. An adapter for
    Bluetooth, if there is one, says that it was started when it has answered. If
    there is no keyboard, the line that says so says as well whether one can still
    come, over I2C or by Bluetooth.
18. **Desktop**, part by part: the pictures of the icons are drawn; the
    clipboard; the program manager, with the programs it knows; a line that
    says that no program is opened; the window manager; the taskbar; the
    notifications; the guard, which will ask for passwords and permissions; the
    Desktop, the program that draws the icons into the background, with the
    line of its file and that of its window, which has the number 0; then the
    desktop takes the screen over from the boot console. (On a computer with
    users who have passwords the panel that asks for them stands there instead,
    and the Desktop is started when somebody is in. On a system that was just
    installed the guide of [the first start](../guide/installing.md#the-first-start) opens in the place
    of the Desktop, which is started when the guide has ended. On a machine without a
    volume there is no file to start anything from: the Command Prompt that the
    kernel carries is opened instead, and the desktop has no icons.)
19. **The memory keeper**, with how little memory has to be left before it ends
    a program. Before that a start with too little memory says so and goes
    without.
20. **The events of the firmware**: from here on the power button counts. The
    line says which buttons are among the events, and for how many others the
    tables have a method.

**The options of a start** come from what the entry of the firmware hands to
the kernel, if that begins with the word `duffos`, or else from the file
`\DUFFOS\OPTIONS.TXT` on the volume the kernel was started from (the EFI
partition of a disk or a stick). What was asked of this one start beforehand
(see [The next start](../guide/starting.md#the-next-start)) counts in the place of what the file
says about safe mode and the choices. The file is one line with words that have
a space between them, and large and small letters are the same in it.
`root=<GUID>` names the partition that is to be the root, by the unique number
its partition table gives it. It has to be one with the name `DuffOS`; if none
of those has that number, the log warns and another one is used. `safe` makes
it a start in [safe mode](../guide/safe-mode-and-recovery.md), and `choices` has the kernel show the
list of the choices without a key being held. `acpi=off` leaves the programs in
the tables of the firmware out, for a computer on which one of them does harm.
The word `recovery` is safe mode with [Recovery](../guide/safe-mode-and-recovery.md#recovery) in place of the icons,
and `check` has the volume of the system looked through before it is used. The boot manager has four words of its
own: `manager` says that it was the one, `trial=<version>` that this is the
first start of a new version, and which one was there before,
`refused=<version>` that a newer one did not get to the desktop, and
`by=<version>` of which version the boot manager is. The log has a line with
the words that were understood, and none if there are none; any other word is
passed over. What is chosen from the list counts instead of what the file says
about the same thing.

```
[ INFO ] Options of this start: duffos root=D0FF05DA-5C02-4D1F-8103-445546464F53 (from \DUFFOS\OPTIONS.TXT)
```

**Secure Boot**: a kernel that nobody has signed, or somebody whom this
firmware does not know, is not started while Secure Boot is on, and what the
user sees is the firmware's own message. Where it does start, the log says how
things stand: that this firmware does not offer Secure Boot, that it is off,
that it is off and the firmware waits for keys (*setup mode*), or that it is on
and the signature of this kernel was accepted (see
[docs/SECURE-BOOT.md](../SECURE-BOOT.md)). The kernel checks no signature
itself.

The parts of a boot log that belong to the screen, to the page tables, to
user space and to the desktop, on a system whose settings were never
changed:

```
[ INFO ] Secure Boot is not offered by this firmware
[ INFO ] No settings are stored yet; the size of the screen is up to the system
[  OK  ] Configured GOP framebuffer (1280x800, 32 bpp BGRX, 30 modes offered)
[ INFO ] Screen size 1280x800: the largest size offered up to 1280x800 (the firmware passes on no EDID of the screen)
[ INFO ] 30 screen sizes can be chosen in Settings for the next start, from 640x480 to 2560x1600
...
[ INFO ] Framebuffer is mapped write-combining
[  OK  ] Verified page tables (addresses that are mapped anew lead to their new memory)
[  OK  ] Initialized kernel heap (1024 KiB at 0xffff800000000000)
[  OK  ] Verified kernel heap (allocate, grow to 3072 KiB, release)
[  OK  ] Verified large pieces of memory (pages of their own from 64 KiB on at 0xffffa00000000000, which come back)
[  OK  ] Built page tables for the services of the firmware (8 tables; 932 KiB of code, 2416 KiB of data, 4096 KiB of device memory)
...
[ INFO ] Started from partition 1 of a SATA disk on AHCI port 0
...
[  OK  ] Started scheduler (5 levels, 10 ms time slice, up to 128 tasks)
[  OK  ] Verified task switching (209 switches in 80 ms; the timer preempts a busy task)
[  OK  ] Verified locks (each knows its holder; a task waits for a mutex that another one holds)
[  OK  ] Verified levels (a task that is woken goes before those of lower ones, and lends its own to whom it waits for; the lowest has its turn)
[ INFO ] This line was written by a task while another one had the serial port and the screen
[  OK  ] Verified the log (a task that writes a line waits for nobody; whoever shows lines shows that one too)
[  OK  ] Verified interrupts between processors (this one asked itself to forget 2 pages that had changed)
[  OK  ] Verified interrupts of devices (one for two of them reached both, and a task that waited for it went on; 48 vectors)
[  OK  ] Started random numbers (seeded by the processor (RDSEED) and timing)
[  OK  ] Made the segments of the programs usable (ring 3 code and data in the GDT; the TSS names the kernel stack of the running task)
[  OK  ] Opened the system call gate (interrupt 0x80, the only one a program may raise; contract version 1)
[  OK  ] Shielded the kernel from programs (execution prevention on, access prevention on, hiding of its tables on)
[  OK  ] Guarded against speculation (Meltdown: not affected; branches: a filled return buffer; buffers: not affected)
[ INFO ] Left open to speculation: bounds (the processor needs to be told that `lfence` waits, and does not take it)
[ INFO ] Left open to speculation: branches in the kernel (the processor offers no IBRS; newer firmware may bring it)
[ INFO ] Left open to speculation: branches of another program (the processor offers no IBPB; newer firmware may bring it)
[  OK  ] Enabled the floating-point and vector registers for programs (x87, SSE, AVX; 832 bytes for each thread, saved with xsaveopt)
[  OK  ] Started user space (an address space for each program, 4-level tables; up to 16 programs, 127.5 MiB each at most, 31.8 MiB kept back for the kernel)
[  OK  ] Started threads of programs (up to 32 in each, 104 in all; 128 KiB of stack in the kernel for each)
[  OK  ] Started program loader (ELF64 for x86_64 with a DuffOS note, at a random address)
[  OK  ] Started sharing the code of programs (what never changes in one that runs twice is in memory once)
...
[  OK  ] Verified user space (6 test programs in 330 ms: system calls from ring 3, bad pointers and unknown calls refused, two copies with memory and threads of their own, a write to kernel memory contained, an endless loop ended from outside)
[ INFO ] A system call takes about 1765 ns (4662 clock cycles, the average of 20000 calls)
...
[  OK  ] Started 3 further processors (4 in use, APIC IDs 0, 1, 2, 3; 335 ms)
[  OK  ] Verified the processors (a task on each, 1000 locked additions each, a changed page seen by all)
...
[  OK  ] Loaded the ACPI namespace (DSDT: 275 objects, 38 devices; 80 KiB, 28 ms)
[  OK  ] Started the devices of the firmware (1 _INI method, 0 _REG methods; interrupts go to the I/O APIC; 12 ms)
...
[  OK  ] Routed the interrupt of the AHCI controller at 00:1f.2 (MSI, vector 0x50)
[  OK  ] Detected SATA disk on AHCI port 0 as disk 0 (QEMU HARDDISK, 128.0 MiB, 262144 sectors)
...
[  OK  ] The system was started from disk 0; its volume is used
[  OK  ] Mounted DuffFS volume "DUFFOS" as / (disk 0, partition 2; 82.2 MiB total, 44.3 MiB free, 4096-byte blocks)
[  OK  ] Started rights of files on / (each has an owner, and says what the others may do)
...
[  OK  ] Started background sync of / (2 s after a change; marked clean after 30 s without one)
[  OK  ] Loaded users (none: this computer is used without accounts)
[  OK  ] Home folders are in place (/Home, /Home/Documents, /Home/Pictures; 0 of them new)
[  OK  ] Started log on disk (/System/Logs/log.txt)
[  OK  ] Made room on the disk for the report of a panic (/System/Logs/failure.raw, 64 KiB from sector 119794 of disk 0)
[  OK  ] Started access to the variables of the firmware (none is read before a program asks)
[  OK  ] Started registry (nothing is stored yet; the defaults are in use)
[  OK  ] Settings for the start: as in the registry (screen automatic, all processors, language en, keyboard us)
[ INFO ] What the next start does: it can be asked for safe, recovery, choices, firmware, check
[ INFO ] No swap: no disk has a partition for it
...
[ INFO ] No battery found; the computer runs from its plug
...
[  OK  ] Started languages (English)
[  OK  ] Drew the icons of the desktop (202 pictures of 16 and 20 pixels)
[  OK  ] Started clipboard (empty)
[  OK  ] Started program manager (Notepad, File Explorer, Command Prompt, Calculator, Player, Camera, Settings, Task Manager, Registry Editor, Disks, Backup, Install DuffOS, Programs and Updates; up to 12 windows)
[ INFO ] No program is opened at the start; the Menu and the icons of the desktop open them
[  OK  ] Started window manager (no window is open; 1280x756 pixels for windows)
[  OK  ] Started taskbar (list of programs, no button for a window yet, one button for all windows of a program, sign of the network, clock)
[  OK  ] Started notifications (50 are kept)
[  OK  ] Started guard (asks for passwords and permissions; up to 8 questions wait)
[  OK  ] Started Desktop (program 7, /System/Apps/desktop.app, a program of the system; 732 KiB in 4 parts and a stack of 256 KiB)
[  OK  ] Started desktop icons (window 0)
[  OK  ] Started desktop (1280x800, no window is open)
[  OK  ] Started memory keeper (if less than 15.9 MiB are left, it ends a program)
[  OK  ] Started ACPI events (interrupt 9 on interrupt line 9; the power button; 2 events of the firmware have a method)
```

(All four processors were emulated in this run, on a computer that did other
work as well: hence the nanoseconds. What an emulated processor lacks against
speculation, a real one mostly has. The lines about the levels, the firmware,
its tables and its events, the memory, the battery, the guard, the users, the
volume, swap, the programs, the next start and the report of a panic, and the
sizes, are from later runs.)

Where there is a partition for swap the line is this one:

```
[  OK  ] Started swap (256.0 MiB, partition 3 of disk 0; a program may have up to 87.5 MiB from here on)
```

This is what the log says about sound in QEMU, with a controller for Intel HD
Audio and one codec; the codec of a real computer has a line for each
loudspeaker and each socket:

```
[  OK  ] Detected sound controller at 00:02.0 (Intel HD Audio 1.0, 8086:2668, 4 output and 4 input streams)
[  OK  ] Routed the interrupt of the sound controller at 00:02.0 (MSI, vector 0x51)
[ INFO ] Codec 0 at 00:02.0 is 1af4:0022: Line output (socket that cannot tell what is in it), Line input (socket that cannot tell what is in it)
[ INFO ] Codec 0 at 00:02.0 has 4 nodes, revision 0x100101, in the computer 1af4:0022; its pins: 0x03 00004010, 0x05 00805020
[ INFO ] Line output: converter 0x02, pin 0x03; volume at node 0x02 in 74 steps of 1.00 dB
[  OK  ] Started sound (Line output of Intel HD Audio, 48000 Hz, 16 bits; volume 60 % by the device; 30 ms ahead)
```

This is what it says about a laptop, here one that is made up of tables for the
tests. The first four lines come before the desktop, the others when the plug is
pulled and the battery is used up:

```
[  OK  ] Found battery BAT0 (TESTBAT by DUFFOS, 51.3 Wh of 57.0 Wh when new, 123 charges; at 100 %)
[ INFO ] The computer is plugged in (its battery is at 100 %)
[  OK  ] Found thermal zone THM0 (40.0 degrees; critical at 100.0)
[  OK  ] Found the brightness of the screen (\_SB.PCI0.GFX0.LCD0: 6 levels; at 80 %)
...
[ INFO ] The computer runs on its battery (87 %)
[ WARN ] The battery is at 10 %
[ WARN ] The battery is at 5 %: it is almost empty
[ WARN ] The battery is at 3 %: the computer is shut down
```

And this about a processor of 2013 that QEMU plays (`--cpu Haswell`), which
reads for a program what its page tables forbid:

```
[  OK  ] Guarded against speculation (Meltdown: separate page tables; bounds: lfence; branches: a filled return buffer)
[ INFO ] Programs run without the kernel in their page tables, but for 7 pages that lead into it (and one for each further processor)
```

This is what a computer with two users says instead of the line that there are
none, and when one of them has signed in. The log goes on while the panel
waits:

```
[  OK  ] Loaded users (2 users, 1 administrator)
...
[ INFO ] Nobody is signed in yet; no program is started before
...
[ WARN ] Signing in — wrong password for Anna (1 in a row)
[  OK  ] Signed in Anna (administrator; home /Users/anna)
```

("Drew the icons" is the kernel's line for the small pictures it uses
itself, in the taskbar, the menus and the title bars. The large ones on
the desktop are drawn by the Desktop, when it first shows each.)

The first start on a volume that 0.4 wrote has two lines more, once:

```
[  OK  ] Made the folder of the Recycle Bin (/System/Recycle)
[  OK  ] Made the folder of the desktop (/Home/Desktop, with the 7 icons of a new desktop: Computer, Home, Documents, Notepad, Command Prompt, Settings, Recycle Bin)
```

After a size was chosen in Settings, the first lines read:

```
[  OK  ] Read the screen size chosen in Settings (1024x768, from \DUFFOS\SETTINGS.TXT)
[  OK  ] Configured GOP framebuffer (1024x768, 32 bpp BGRX, 30 modes offered)
[ INFO ] Screen size 1024x768: chosen in Settings (the firmware passes on no EDID of the screen)
```

A system that was just installed says before its desktop comes:

```
[ INFO ] DuffOS was installed on this computer, and has something to ask: the guide opens before the desktop does
```

The log goes on while the system runs. Every program that is started or has
ended gets its lines (`Started notepad (window 3, opening
/Home/Documents/Welcome.txt)`, `Stopped Hello (program 10; it ended with code
0; 624 KiB given back)`), and so does one that could not be started, with the
reason. A change to the registry outside the programs' own branches is a line
(`Changed registry (system/desktop/colour = Sage; saved to
/System/Registry/system.txt)`), and so is a change of the Menu (`Changed the
programs of the Menu (Notepad, File Explorer, Command Prompt, Calculator,
Player, Camera, Settings, Task Manager, Registry Editor, Disks, Backup, Install
DuffOS, Programs and Updates, Clock)`), an
installation (`Installed Clock 2.2.0 in /Apps/Clock (from
/samples/clock-2.2.0.duff)`), a removal (`Uninstalled Clock 2.3.0
(/Apps/Clock)`), a program that was ended from the Task Manager, and one that
the system ended for what it did:

```
[ WARN ] Ended Faults (program 9) — it tried to read from 0xffff800000000000, which is memory of the kernel (page fault at instruction 0x43b6328eb7e7 (+0x107e7))
```

The number behind the plus is the address in the file of the program, which its
developer can look up; the one before it is another one each time.

`dmesg` shows them all.

A complete log of a boot is in `build/serial.log` after any run.

Steps that are not essential may fail: without a disk the system comes up
and the command prompt says that no file system is mounted; without a
keyboard the desktop comes up and the log says that nothing can be typed;
without a framebuffer everything up to the desktop runs, with the log on
the serial port. The same holds for USB: a controller that cannot be
started, a port that cannot be reset and a device that does not answer or
refuses a request each get a `[FAILED]` line with the reason, and the boot
goes on with what is left. A missing PS/2 controller is not a failure on a
machine whose keyboard and mouse are USB devices; the log then says so in
an `[ INFO ]` line.

This is the part of a boot log that USB adds, on a machine with a USB
disk, a USB keyboard and a USB mouse:

```
[  OK  ] Initialized USB controller at 00:02.0 (xHCI 1.0, 8 ports, 64 of 64 device slots, 64-bit addresses, 32-byte contexts)
[  OK  ] Routed the interrupt of the USB controller at 00:02.0 (MSI-X, vector 0x50)
[  OK  ] Detected USB device on port 1: QEMU USB HARDDRIVE [46f4:0001], SuperSpeed, mass storage
[  OK  ] Detected USB device on port 6: QEMU USB Keyboard [0627:0001], full-speed, keyboard
[  OK  ] Detected USB device on port 7: QEMU USB Mouse [0627:0001], full-speed, mouse
[  OK  ] Enumerated USB devices (3 connected, 3 in use, 8 ports)
[  OK  ] Detected USB disk on port 1 as disk 0 (QEMU QEMU HARDDISK, 1024.0 MiB, 2097152 sectors)
[  OK  ] Started storage driver (USB, 1 disk)
[  OK  ] Started USB keyboard driver for the device on port 6 (boot protocol, US layout)
[  OK  ] Started USB mouse driver for the device on port 7 (report protocol, 5 buttons, wheel)
[  OK  ] Started USB task (watches the ports for devices that are plugged in or removed)
[ INFO ] No PS/2 controller found; keyboard and mouse have to be USB devices
```

A port is named by its number at the controller, which is not always the
number printed next to a socket: a USB 3 socket is two ports to the
controller, one for SuperSpeed devices and one for all others. With more
than one controller the names become `0.3` and `1.3`: the first number
counts the controllers in the order of the PCI scan, from zero.

A stick that is plugged in while the system runs has these lines, the last two
when it is taken out in order:

```
[  OK  ] Detected USB device on port 2: QEMU USB HARDDRIVE [46f4:0001], SuperSpeed, mass storage
[  OK  ] Detected USB disk on port 2 as disk 1 (QEMU QEMU HARDDISK, 64.0 MiB, 131072 sectors)
[ INFO ] Disk 1: revision 2.5+, fixed medium
[  OK  ] Opened FAT32 volume "STICK" as /Volumes/STICK (disk 1, partition 1; 61.0 MiB total, 60.9 MiB free, 512-byte clusters)
...
[  OK  ] Closed /Volumes/STICK (volume marked clean)
[  OK  ] Disk 1 can be taken out (write cache flushed, stopped)
```

A camera has a line when it is found, and one whenever a program opens it or
lets go of it (these are from the camera that the build tool plays):

```
[  OK  ] Found a camera on USB port 5: Lab Camera [1209:0020], full-speed
[ INFO ] Camera (program 10) has opened the camera on USB port 5: Lab Camera [1209:0020]
[ INFO ] Camera (program 10) has let go of the camera on USB port 5
```

An encrypted disk has these lines before the one that says that the volume is mounted.
They say what has opened it, and never whose password it was:

```
[ INFO ] The disk is encrypted; waiting for its password
[ WARN ] Unlocking the disk — wrong password (1 in a row)
[  OK  ] Opened encrypted partition 2 of disk 0 (AES-256-XTS, pieces of 4096 bytes)
[  OK  ] Unlocked the disk (AES-256-XTS; password)
```

A touchpad, on USB and on the I2C bus of a laptop, says what it can do, and the
controller it hangs on how it is asked (the first of these is played by the build
tool, the other two by the kernel of a test):

```
[  OK  ] Started touchpad driver for the device on port 5 (5 fingers, 105 x 65 mm, one button)
...
[  OK  ] Initialized I2C controller at 0xfd6c0000 (DesignWare, 400 kHz, interrupts by line 5)
[  OK  ] Started touchpad driver for TEST0670 on I2C (3 fingers, 102 x 70 mm, one button, read 100 times a second)
```

With an adapter for Bluetooth there are lines for the adapter, for a device that was
paired, and for one that is turned away. What the devices send is in none of them
(these are from the adapter that the build tool plays):

```
[  OK  ] Started Bluetooth adapter on port 5 (Bluetooth 4.0, address 00:1A:7D:DA:71:13)
[  OK  ] Paired Bluetooth keyboard Lab Keyboard (34:88:5D:00:00:01)
[  OK  ] Connected Bluetooth keyboard Lab Keyboard (34:88:5D:00:00:01)
```

What Backup has done is said with numbers, and never with the name of a file:

```
[ INFO ] Backing up 17 files, 58 KB
[  OK  ] Backed up 17 files in 590 ms: 0 were known, 5 KB are new; 0 were being changed, 0 could not be read; 0 old backups removed
```

A hub adds lines of its own, and the ports behind it have its number in
front of theirs. This is a machine whose disk is on the third port of a hub:

```
[  OK  ] Detected USB device on port 5: QEMU USB Hub [0409:55aa], full-speed, hub
[  OK  ] Started USB hub on port 5 (8 ports, tier 1)
[  OK  ] Detected USB device on port 5-1: QEMU USB Keyboard [0627:0001], full-speed, keyboard
[  OK  ] Detected USB device on port 5-2: QEMU USB Mouse [0627:0001], full-speed, mouse
[  OK  ] Detected USB device on port 5-3: QEMU USB HARDDRIVE [46f4:0001], full-speed, mass storage
[  OK  ] Detected USB device on port 5-4: QEMU USB HARDDRIVE [46f4:0001], full-speed, mass storage
[  OK  ] Enumerated USB devices (5 connected, 5 in use, 8 ports, 1 hub)
[  OK  ] Detected USB disk on port 5-3 as disk 0 (QEMU QEMU HARDDISK, 512.0 MiB, 1048576 sectors)
```
