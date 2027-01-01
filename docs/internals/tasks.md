# Tasks

The kernel runs in ring 0. It has tasks, each with its own stack; one that
waits for something does not use a processor. A thread of a program is such a
task that spends its time in ring 3, in the address space of the program, and
a program begins with one of them. The other tasks have none and need none:
the kernel's part of memory is the same in every address space, so they run in
whichever they find loaded, and the processor does not have to forget how
memory is mapped at every switch. An address space that ends is left, by every
processor, before its page tables are freed.

All processors of the computer, up to 64, run the tasks. The firmware starts
the kernel on one of them, which goes through the start of the system up to
the point where there are tasks and programs, and then starts the others:
each begins in one page below 1 MiB, in the 16-bit mode of the first PCs,
and is in the kernel a few instructions later. The tasks that can run stand
in one line for all; one that becomes ready goes to a processor with nothing
to do, or to the one whose task is the least urgent. When a page of memory is
taken away, every processor that may remember it is told to forget it, and
the page is not used again until all have. Two things stay with the first
processor: the interrupts of all devices arrive there, and it counts the
time. A processor that does not answer within five seconds, or whose
registers are not those of the first, is left out with a `[ WARN ]` line,
and the system runs without it; so it does if there is no free page below 1
MiB. `system/processors/use` in the registry says how many are used at most
(0, which is what holds when nothing is set, means all).

**Who goes first.** Every task has a level, and whoever is of a higher one
goes before the others, always:

| Level | Who has it |
|-------|------------|
| Urgent | the task that mixes the sound: one that comes too late is heard |
| System | the desktop, the drivers, the network, the memory keeper, swap, and the task that looks after the system |
| Front | the program whose window the user works in; and what looks at a password |
| Normal | every other program, and the task that listens to the firmware: what it reports is never more urgent than what the user does |
| Background | a program that the user has given a low priority in the Task Manager, and what it starts: it has what the others leave |

Within a level the tasks take turns of 10 ms of a processor. One that waits
for something in the middle of its turn, such as a disk, goes on with the
rest of it as soon as that has come, before the others of its level; so a
program that reads a file beside three that compute does not stand in line
with them after every piece. Whoever is woken and goes before the one that
runs has its processor at once, and not at the next tick of the timer. And
nobody waits for ever: a task that has stood in line for half a second has a
turn, whatever its level.

What that is worth was measured in QEMU with one processor and three
programs that compute without a pause: a key was on the screen after 1 ms
where it had taken 33 to 41, a menu after 20 to 29 ms instead of 131 to 197.
All decisions are made in `crates/kcore/src/sched.rs`, which knows no
hardware and is tested on the build machine; `kernel/src/task/` carries them
out.

What several processors use is behind a lock, and the locks have an order:
whoever holds one may only take one that stands behind it (`RULES` in
`kernel/src/sync/mod.rs`). A test build watches that at every lock and stops
at the first one that is taken the wrong way round, whether or not that
would have ended badly this time. A processor that waits for another one, for a
lock or for a page to be forgotten, stops the system with a panic after ten
seconds, because the other one must have died; what a virtual machine was
paused does not count. There are two kinds of locks. Around a few
instructions stands a spin lock, with the interrupts off. Around something
that can take long, such as the volume, stands a mutex: whoever finds it
taken rests until it is told that it is free. While it rests, whoever holds
the mutex has at least its level: otherwise the desktop could wait for a
program in the background, and that one for every program that computes. A
task that has missed a mutex three times has it handed over the next time.

**Threads of a program.** A program can start more threads, up to 32 with the
one it has begun with, and all programs together have 104 at most: there are
128 tasks, and the rest is for the kernel. The threads of a program share its
memory, its files and its windows, and run on several processors at the same
time. Each has a stack of its own (64 KiB if it does not ask for another size,
3 MiB at most), a level of its own, and its own registers. The stacks lie in
63 places of 4 MiB below the stack the program has begun with, each at the top
of its place, so that there is at least a mebibyte of nothing below it: a
thread whose stack is full ends the program with a sentence that names the
thread. The number of a thread is not given to another one as long as somebody
may still ask for what it has ended with.

A thread that has to wait for another one does so at a number in the memory of
the program (a *futex*): the system puts it to sleep if the number still is
what the thread has seen, and whoever changes the number wakes one of them, or
all. The locks, the channels and the rest of `duffos_sdk::sync` are made of
that, and ask the system only if somebody has to wait. The program is over
when its beginning comes back, when one of its threads asks for the end, and
when one of them panics or does what it may not. The others are woken from
whatever they wait for, those that run on another processor are interrupted
there, each goes at its next step over the border of the kernel, and the last
one gives back what the program had.

One kind of thread may panic without the program (`Builder::spawn_alone` of the
SDK): one that works on what comes from strangers with code that asks for
memory as if there were always enough. It gets none any more once so much is
left as the others are to keep, a panic ends it alone, and its last words tell
the others. What it had is lost to the program until that ends. The kernel knows
nothing of this; a thread that does what it may not, or whose stack is full,
still ends the program. The PDF Viewer draws its pages in such a thread, and
prints in another.

The registers for floating-point numbers and vectors (x87, SSE, AVX and
AVX-512, as far as the processor has them) belong to the programs; those
built for them are the ones that have the word `float` in `programs.txt`.
The kernel is built without the instructions that use them, so nothing is
saved on the way into a system call or an interrupt; when the processor goes
on with another task, the scheduler saves them for the thread that leaves
and loads them for the next one that runs in ring 3. A thread begins with
clean registers and never sees what another one has calculated.

| Task | What it does |
|------|--------------|
| kernel | runs the boot sequence, then, on a disk with several versions of the system, tidies up when this start has proved to be a good one; starts the programs that are asked for, reads the programs of the Menu again when the registry changed, frees the address spaces of the programs that ended, ends by force those that were told to end and did not, writes out what was changed on the volume a moment ago and marks the volume as clean when nothing changes any more, reads the font files that something drawn by the kernel needs, signs a user out, waits for a shutdown request and runs the shutdown sequence |
| idle | halts a processor when nothing else is ready; each has one of its own, and the Task Manager shows them as one |
| desktop | takes input events; moves the pointer; moves, resizes and orders the windows; shows the taskbar, the menus and the notifications; composes the screen |
| one for each thread of each program that runs | the program: its code in ring 3, and the system calls it makes, on the task's stack in the kernel |
| usb | on a machine with a USB controller: sets up devices that are plugged in, on the computer or on a hub, takes those that are pulled out of use, sets the lights of USB keyboards. A disk that comes later is asked what it is by a task of its own, `new disk`, because that can take long |
| disks | from the moment another volume than that of the system was opened: writes out what was changed on those volumes and marks them as clean, tells when one was pulled out, and starts programs that lie there, so that nobody else waits for their disks. A check has a task of its own while it lasts |
| network | on a machine with a network adapter DuffOS knows: hands the frames that came in to the TCP/IP stack and sends what the stack has to send; watches the cable; gets, renews and gives up the address; asks for the time; wakes the programs that wait for something of the network |
| sound | on a machine with a device that plays, and elsewhere while a program plays: takes 10 ms at a time from everybody who plays, makes one sound of it and hands that to the device, 30 ms ahead of what is heard; sleeps while nothing plays |
| power | on a machine whose firmware reports events, or that has a battery, a fan or a temperature: does something about the events, the power button and the lid among them; reads the batteries, the plug and the temperatures, and has the computer shut down in time; sets the brightness of the screen, and keeps it for the next start |
| touchpad | on a laptop whose firmware names something to type or point with on an I2C bus: looks for the first of them, gets its controller ready and reads what it sends, by its interrupt or by asking a hundred times a second while a finger is on it and 33 times otherwise (10 on the battery, once nobody has touched it for a minute). Each further one, eight at most, has a task of its own with the same name |
| bluetooth | once an adapter for Bluetooth was found: starts it, looks for devices, pairs them and lets them in again, passes on what they send, keeps their keys in the registry, and does what Settings asks for |
| password | only while the system looks at a password, or makes what is kept of a new one: works through it with 19 MiB of memory (12 on a computer with 128 MiB), which go back afterwards |
| memory | the memory keeper: takes the pages of large pieces of the kernel's memory away that nobody could give back in the place where they were left, fills the cushion for when there is no more memory, and ends a program if the kernel has little left (see [Memory layout](memory-layout.md)) |
| swap | on a computer with a partition for it: goes round over the programs when little memory is free, and moves what nobody has used for a while there, up to 64 KiB with one request (see [Swap](../guide/swap.md)) |

A program is started by a request to the program manager: from the Menu,
from an icon on the desktop, from the File Explorer, or from another
program (the Command Prompt starts what is typed as a path). The loader
reads the file, checks it (see below), builds an address space and the
task. If the note in the file says that the program has a window, the
program manager makes the window before the program has run a single
instruction, so that what is typed at once is kept for it. Two lines go
to the log, one of user space and one of the program manager:

```
[  OK  ] Started Notepad (program 9, /System/Apps/notepad.app, a program of the system; 544 KiB in 4 parts and a stack of 256 KiB)
[  OK  ] Started notepad (window 3, opening /Home/Documents/Welcome.txt)
```

When the program ends, however it ends, the window goes, the kernel's own
task frees the address space with every frame in it, and the two matching
lines say how it ended and how much memory came back. At most twelve
programs with a window are open at once; a thirteenth is refused with a
`[FAILED]` line in the log and a notice above the taskbar that says to close
one first. The windows that programs open besides their first one are counted
apart (see **Windows** under [User space](user-space.md)).

At every switch from one task to another the scheduler adds the time the
leaving task has run, by the time-stamp counter, to that task's total.
(Where the counters of two processors do not say the same, the difference is
measured when the processor is started, and taken off.) The Task Manager
reads the totals once a second and shows the difference as a share of all
processors together. Every window notes when its program last took an event
from its queue; a program that has left events waiting for three seconds, and
has not come for those of another of its windows meanwhile, counts as not
responding.
