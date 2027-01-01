# Decisions: kernel, memory, processors and programs

**Code:** `kernel/src/`, `crates/kcore/`, `crates/abi/`, `crates/exe/`, `crates/aml/`, `sdk/`

Why the kernel is built the way it is. How it works is in [Boot sequence](../internals/boot.md),
[Memory layout](../internals/memory-layout.md), [Tasks](../internals/tasks.md),
[How programs run](../internals/user-space.md) and [Firmware and power](../internals/firmware-and-power.md).

## The shape of the kernel

### The kernel is a UEFI application

**Question:** Does DuffOS need a boot loader of its own in front of the kernel?

**Choice:** No. The firmware gives 64-bit mode, paging, a framebuffer, the memory map and the ACPI tables, so the kernel itself is
a file that the firmware can start.

**What follows:** One program goes all the way from the firmware to the desktop. Only an installed system has a boot manager in
front of it, which chooses the version and starts the same kernel file.

### The kernel stays where the firmware puts it

**Question:** Should the kernel move to the upper half of the address space, as is usual, or to a random place?

**Choice:** No. Physical memory is mapped at its own addresses, and programs get a quarter of the address space that nothing used.
The user bit of a page protects the kernel, not its address.

**What follows:** Page tables and device registers are reached without a translation. An attacker can guess where the kernel is,
since only programs have random places.

### A fatal error in the kernel stops the computer

**Question:** Should the kernel try to go on after a panic or an exception of its own?

**Choice:** No. It stops with a report, because nobody knows what of its state is still right.

**What follows:** Only the first start of a new version restarts by itself, to go back to the version before. Running out of memory
is no such error until nothing else helps (see [below](#memory)).

### The report of a panic goes to one file and nowhere else

**Question:** How can a kernel whose memory may be damaged write to the user's disk?

**Choice:** The place is made beforehand, and every sector of it carries a random key. The kernel reads all of them before it writes
the first byte.

**What follows:** A wrong address costs the report and not somebody's files. There is no report on a USB disk, because writing there
needs tasks and lists that cannot be relied on then.

## Programs and system calls

### One address space for each program, and a copy at the border

**Question:** How does the kernel get at the memory of a program?

**Choice:** It never uses an address of a program as a pointer. It looks the address up in the tables of the program and copies
through its own map of memory.

**What follows:** A bad pointer is an error code, and the guards of the processor stay on. Another thread can give memory back in
the middle of a call, so the kernel copies first what it decides upon.

### `int 0x80` and not `syscall`

**Question:** Which way do system calls take?

**Choice:** An interrupt gate. It needs no state for each processor and uses the stack of the task like every interrupt.

**What follows:** A call takes longer than with `syscall`, which nothing here notices. `syscall` and `sysenter` are switched off,
because they would lead to wherever the firmware has said.

### A program is ended by its own task

**Question:** How can a program be ended at any time without leaving something locked?

**Choice:** Ending is a mark. The task of the program looks at it at the border to the kernel, where it holds nothing of the kernel.

**What follows:** Ending always works and gives everything back. Every new call that waits has to look at the mark too.

### Programs run at random places, and the loader does little

**Question:** How much of the loader of other systems is needed?

**Choice:** Programs are linked to run at any address, with a short list of places to put right (`RELR`). The kernel looks up no
names and links nothing.

**What follows:** A file that asks for more is refused. What makes an ELF file a program of DuffOS is the note that the macro
`program!` writes.

### A program stays usable on every later system

**Question:** Does a program have to be built again for each version of DuffOS?

**Choice:** Not from 0.7 on. The contract only grows, and a number never gets a second meaning. Files that nobody edits keep the
promise: a list of what each version holds, and programs as they were released.

**What follows:** What has to be different is a new call beside the old one. New calls refuse what they do not know, so that it can
get a meaning later; those of version 1 pass over it.

### The system makes the first window of a program

**Question:** Should a program open its main window itself?

**Choice:** No. The system makes it before the program runs, from the note in the file. Calls are only for further windows.

**What follows:** What somebody types right after the click is kept while the file is still being read, and no window outlives its
program.

### A program draws in its own memory

**Question:** Should a program and the kernel share the pixels of a window?

**Choice:** No. The program hands over the rectangle that has changed, and the kernel copies it.

**What follows:** One copy more for each change, and no memory that both can write to.

### A question in one window does not make a program count as hung

**Question:** When does a program no longer answer, if it has several windows?

**Choice:** When it has come for nothing at all, in no window, for three seconds.

**What follows:** The clicks into its other windows wait while it asks something. A shutdown waits for the answer of the user, not
only for ten seconds.

### The kernel carries a copy of the Command Prompt

**Question:** What can somebody do whose system starts without a volume?

**Choice:** Use the prompt, which is built into the kernel file for this case.

**What follows:** It is loaded into ring 3 like every program. No program is code of the kernel.

### Floating point only where a program asks for it

**Question:** Should all programs, and the kernel, use the registers for floating-point numbers?

**Choice:** Only programs whose note says `float`. They are built for the Linux target of Rust, the only one that comes ready-made
with these registers and a static library. The others calculate in software, and the kernel not at all.

**What follows:** Nothing of Linux gets in, and a program that tried a call of Linux would be ended. The registers are saved at every
change of threads and not first when somebody else uses them, since some processors leak them otherwise (CVE-2018-3665).

## Tasks and processors

### One line of tasks for all processors

**Question:** Should each processor have a line of its own?

**Choice:** No, one line behind one lock. With the few tasks of a desktop it matters more that no processor rests while something
waits.

**What follows:** The lock is the limit if there are ever many more tasks or processors. The first processor alone takes the
interrupts of devices, counts the time and turns the computer off.

### The other processors are started late, and can be missing

**Question:** When do the others join, and what if one does not?

**Choice:** After the tests of the start, and before the disks, the network and the desktop. One that does not come, or is of another
kind than the first, is left out.

**What follows:** A slower computer, and not one that does not start.

### The higher level always goes first

**Question:** Should important tasks run more often, or always first?

**Choice:** Always first, and at once when they are woken. People feel the longest wait and not the mean one, and a rule of one
sentence can be tested.

**What follows:** A program in front that never stops holds the others up. So whoever has waited for half a second gets a turn all
the same.

### Whoever waits for long sleeps

**Question:** May a task ask again and again until a disk, a USB transfer or a mutex is ready?

**Choice:** No, it sleeps until it is told. Several processors that only ask take the time from the one that works.

**What follows:** A mutex that a task has missed three times is handed to it, so that nobody waits for ever.

### A thread is a task, and nobody ends one from outside

**Question:** What is a thread, and who can stop it?

**Choice:** It is one more task in the same program. It can only be told to stop, because it could hold a lock that others wait for.

**What follows:** When one thread does what it may not, the whole program is over, since they share their memory.

### Locks of programs are written in the SDK

**Question:** Which locks does the kernel offer?

**Choice:** None, only one pair of calls: wait at a number in memory, and wake who waits there.

**What follows:** A lock costs no call as long as nobody waits, and a mistake in one ends one program.

## Devices, firmware and random numbers

### Every interrupt can be missing

**Question:** What if the interrupt of a device never arrives?

**Choice:** A driver tries its interrupt when it sets the device up, and looks at the device from then on if none comes. A task that
waits for a disk looks for itself after 10 ms in any case.

**What follows:** A lost interrupt costs a hundredth of a second and no request. A device whose messages get lost is not moved to an
interrupt line, because whatever swallows the one may swallow the other.

### The programs of the firmware run, but not everywhere

**Question:** The ACPI tables hold programs that nobody here has seen. May they run in the kernel?

**Choice:** Yes, because battery, lid and interrupt lines need them. They cannot reach the memory of the kernel, the interrupts, the
screen or the disks, and everything they do has a limit of steps and time.

**What follows:** A mistake in them costs one device and not the start. With `acpi=off` and in safe mode they do not run, and
switching off then works by searching the table for one number.

### Only one task asks the battery

**Question:** Who may ask the firmware for battery and temperature, which can take a while?

**Choice:** The task `power`. Everybody else gets what it has read last.

**What follows:** A value can be half a minute old, and no window ever waits for the firmware.

### An empty battery has the last word

**Question:** May the computer switch itself off while work is not saved?

**Choice:** At 3 % it shuts down with every question and a *Cancel*. At 1 % it asks nobody, because the power is about to go anyway.

**What follows:** What is not saved at 1 % is lost. Before anything happens, two readings have to agree.

### One source of random numbers, and it can say no

**Question:** What does a program get on a computer that has too little to make random numbers from?

**Choice:** An error, never a weak number. The generator itself is ChaCha20 from a crate that many others rely on.

**What follows:** Programs have to handle that error. No program can read the seed that is kept on the disk.

### Guards against processors that guess

**Question:** Does every processor pay for the protection against Meltdown and the like?

**Choice:** No. There are two whole ways into the kernel, a short one and a careful one, and the first processor decides for all. The
log says at every start what stays open.

**What follows:** A change at the way into the kernel has to be made in both. A processor that needs more than the first one is not
used.

## Memory

### Large pieces can be refused, small ones cannot

**Question:** Does the kernel have to expect a "no" each time it asks for memory?

**Choice:** Only where a program, a file or a disk has said the size. For small things there is a cushion; an answer for every line
of text would be a system full of answers that nobody has ever tried.

**What follows:** New code takes what others have sized through `kernel/src/room.rs`. Pieces of 64 KiB and more are pages of their
own, so they can be given back whole.

### If memory runs out, one program goes

**Question:** Who gives way when nothing is left?

**Choice:** One program is ended, chosen by what the user loses, and a notice says which. To let it save its work first would need
the memory that is not there.

**What follows:** The Task Manager and the other programs of the system go last, for one gets the computer back in order with them.

### What the kernel keeps for a program does not grow with its threads

**Question:** What if 32 threads each have the kernel hold a large piece of data?

**Choice:** They take turns where much is kept for them, as with a long write.

**What follows:** One program cannot use up the memory of the kernel in this way. New calls that hold much need the same care.

### Swap is for programs, and the kernel never depends on it

**Question:** What may be moved to the disk when memory is short?

**Choice:** Only pages of programs, and 256 KiB of each always stay. The kernel never waits for a disk to have memory for itself.

**What follows:** A disk that fails ends at most the programs whose memory cannot be read back. Why swap is a partition and is
encrypted stands in [Storage](storage.md#swap-is-an-encrypted-partition).

### Code is shared only between files that are the same

**Question:** When may two programs use the same pages of code?

**Choice:** When their files are the same to the last byte. By name, time and length, a made-up program could get the pages of another
one and watch it work.

**What follows:** Each file is compared. The pages go with the last program that uses them; nothing is kept for the next time.

### One library, for what encrypts

**Question:** What is worth a shared library, with an interface that has to hold for good?

**Choice:** Only what is large, used by several programs, and asked with numbers and bytes alone. That is HTTPS
(`/System/Libraries/tls.dlib`), and not the font or the controls of a window.

**What follows:** A mistake in the cryptography is put right in one place. A program whose library is missing goes on without it:
`curl` still fetches what is not encrypted.
