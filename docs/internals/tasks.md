# Tasks, levels and locks

**Code:** `kernel/src/task/`, `kernel/src/sync/`, `kernel/src/arch/smp/`, `kernel/src/time.rs`, `kernel/src/user/thread.rs`, `kernel/src/user/futex.rs`, `crates/kcore/src/sched.rs`, `crates/kcore/src/sched/`

Everything that runs is a task with a stack of its own. A thread of a program is a task that spends its time in ring 3,
in the address space of the program; the others belong to the kernel. `crates/kcore/src/sched.rs` decides who runs and
is tested on the build machine; `kernel/src/task/` carries it out.

## Limits

| What | How many |
|---|---|
| Processors | 64 |
| Tasks | 128, of which the threads of all programs may have 104 |
| Threads of one program | 32, with the first |
| Stack of a further thread | 64 KiB if it does not say, 3 MiB at most |
| Stack of a task in the kernel | 128 KiB |
| Programs with a window | 12; one more is refused with a `[FAILED]` line and a notice |
| Further windows of all programs | 24 |

## Who goes first

A task of a higher level always goes before the others:

| Level | Who has it |
|---|---|
| Urgent | the tasks of the sound: who comes too late is heard |
| System | the desktop, drivers, network, memory keeper, swap, and the task `kernel` |
| Front | the program whose window the user works in, and what looks at a password |
| Normal | other programs, and the tasks of the kernel that ask for no level, such as `power` and `disks` |
| Background | programs the user has given a low priority, and what they start |

* Within a level the tasks take turns of 10 ms of a processor. Who waits for something in the middle of a turn, such as
  a disk, goes on with the rest of it before the others of its level.
* Who is woken and is more urgent than the one that runs gets the processor at once, not at the next tick.
* Nobody waits for ever: after half a second in line a task has a turn, whatever its level.
* A new task of the kernel is made with `task::spawn` (Normal) or `task::spawn_at` with a level.

## Several processors

The firmware starts the kernel on one processor, which goes through the start until there are tasks and programs, and
then starts the others. All tasks stand in one line for all processors.

* Two things stay with the first processor: the interrupts of devices arrive there, and it counts the time.
* A processor that does not answer within five seconds, or whose registers are not those of the first, is left out with a
  `[ WARN ]` line. So are all others if there is no free page below 1 MiB, where they begin.
* `system/processors/use` in the registry says how many are used at most; 0, the default, means all.
* When a page of memory is taken away, every processor that may remember it has to forget it before the page is used
  again. A loop that waits with interrupts masked has to call `tlb::serve`, or that answer never comes.
* Tasks of the kernel run in whichever address space is loaded, because the kernel's part is the same in all. Every
  processor leaves an address space before its page tables are freed.

## Locks

| Lock | For what | Who finds it taken |
|---|---|---|
| `SpinLock` | a few instructions, with interrupts masked | turns round until it is free |
| `Mutex` | something that can take long, such as a volume | sleeps until it is told |

* **The order.** Who holds one lock may only take one that stands behind it. The comment at the head of
  `kernel/src/sync/mod.rs` explains the order, `RULES` in the same file lists it. Every mutex comes before every spin lock.
* Builds with the feature `test-mirror`, which nearly all scenarios use, watch this at every lock and stop at the
  first two that are taken in both orders, even if nothing went wrong that time.
* While a task waits for a mutex, whoever holds it has at least its level. A task that has missed a mutex three times
  has it handed over the next time.
* Who waits ten seconds for a spin lock or for another processor panics: the other one must have died. The time for
  which a virtual machine was paused does not count.

## Threads of a program

Threads share the memory, files and windows of their program and run on several processors at once. Each has its own
level, stack and registers, those for floating-point numbers and vectors included.

* **Stacks** lie in 63 places of 4 MiB below the first one, each at the top of its place. A thread whose stack is full
  therefore hits an unmapped page, and the program ends with a sentence that names the thread.
* **Waiting** is done at a number in memory (a *futex*): the system puts a thread to sleep if the number still is what it
  has seen, and whoever changes it wakes one thread or all. `duffos_sdk::sync` is made of that.
* **The end.** A program is over when its beginning comes back, when a thread asks for the end, or when one panics or
  does what it may not. The other threads are woken or interrupted, and the last one gives back what the program had.
* `Builder::spawn_alone` of the SDK makes a thread whose panic ends only itself, for work on data from strangers. The
  kernel knows nothing of it: a forbidden access or a full stack still ends the program.
* **Floating point.** The kernel is built without these instructions, so a system call or an interrupt saves nothing. The
  scheduler saves and loads the registers when a processor changes from one thread to another.

## The tasks of the kernel

Names as they stand in the log:

| Task | There when | What it does |
|---|---|---|
| `kernel` | always | the boot sequence, then housekeeping: starts programs, clears up after those that ended, writes out the volume of the system, signs users out, runs the shutdown |
| `idle` | always, one for each processor | rests the processor when nothing else is ready |
| `desktop` | always | input, windows, taskbar, menus, notifications; composes the screen |
| `memory` | always | the memory keeper ([Memory layout](memory-layout.md)) |
| `swap` | there is a partition for it | moves unused pages of programs to the disk ([Swap](../guide/swap.md)) |
| `usb` | there is a USB controller | sets up what is plugged in, and takes out of use what is pulled. A disk that comes is looked at by a task `new disk` |
| `disks` | another volume was opened | writes out and looks after the volumes beside that of the system. A `check` has a task of its own |
| `network` | there is an adapter with a driver | feeds the TCP/IP stack, keeps the address, asks for the time |
| `sound` | something plays | mixes 10 ms at a time, 30 ms ahead of what is heard |
| `power` | the firmware reports events, or there is a battery, fan or temperature | power button, lid, batteries, heat, brightness |
| `touchpad` | there is an input device on I2C | reads it; one task for each device, eight at most |
| `bluetooth` | there is an adapter | finds, pairs and lets in devices, and passes on what they send |
| `password` | a password is looked at | works through it with 7 to 19 MiB of memory, by what the computer has (up to 64 for the password of a disk), given back afterwards |

## Starting a program, and its end

The program manager (`kernel/src/apps.rs`) takes the request, the loader reads and checks the file and builds the
address space. A program with a window gets it before its first instruction, so nothing typed is lost. The log has one line
of user space and one of the program manager, and two that match them at the end:

```
[  OK  ] Started Notepad (program 9, /System/Apps/notepad.app, a program of the system; 544 KiB in 4 parts and a stack of 256 KiB)
[  OK  ] Started notepad (window 3, opening /Home/Documents/Welcome.txt)
```

A program that leaves events waiting for three seconds, and takes none for another of its windows either, counts as not
responding. The processor time in the Task Manager is added up by the scheduler at every switch, by the time-stamp
counter. More about programs is in [How programs run](user-space.md).
