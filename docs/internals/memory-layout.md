# Memory layout

**Code:** `kernel/src/mm/`, `kernel/src/room.rs`, `kernel/src/user/shortage.rs`, `kernel/src/user/swapping.rs`, `crates/exe/src/place.rs`, `crates/kcore/src/memory.rs`, `crates/kcore/src/swap.rs`, `crates/kcore/src/heap.rs`

Where things lie in the address space, who owns which physical memory, and what happens when there is none left.

## Virtual addresses

The kernel keeps the paging mode that the firmware chose: 4 levels on every machine so far
([Real hardware](../guide/real-hardware.md) says more about 5).

| From | What lies there |
|---|---|
| `0x0` | Page 0, never mapped: a null pointer faults |
| `0x1000` | Identity map, virtual address = physical address: all RAM and at least the first 4 GiB, with the kernel image, device registers and the framebuffer. For the kernel only |
| `0x0000_4000_0000_0000` | The program that runs, in its own address space. Its image begins somewhere from `0x4000_0040_0000` to `0x4700_0000_0000` |
| `0x0000_4800_0000_0000` | The libraries it has opened |
| `0x0000_5000_0000_0000` | The memory it asks for; begins up to 1 TiB further |
| `0x0000_7000_0000_0000` | The end of its first stack (256 KiB), or up to 64 GiB below. The stacks of its other threads lie below it, one every 4 MiB |
| `0xFFFF_8000_0000_0000` | Kernel heap: grows in steps of 1 MiB to 64 GiB at most |
| `0xFFFF_8010_0000_0000` | The cushion of the heap, 1 MiB |
| `0xFFFF_9000_0000_0000` | Stacks of the tasks, 128 KiB each, each above an unmapped guard page |
| `0xFFFF_9800_0000_0000` | The memory a password is worked through in, for that moment only |
| `0xFFFF_A000_0000_0000` | Large pieces of the kernel's memory, 64 KiB and more, each with an unmapped page behind it |

* The places of a program are chosen anew at each start (`crates/exe/src/place.rs`).
* Code of the kernel is read-only, and its data cannot be executed.
* On a processor that is open to Meltdown, another table is loaded while a program runs. It has the program and only
  those few pages of the kernel that the processor needs to get out of it (`kernel/src/mm/split.rs`).

## Physical memory

* **Frames.** The frame allocator manages what the firmware reports as free, with one bit for each 4 KiB. Frames below
  1 MiB are never handed out; the highest free one is where the further processors begin.
* **Memory of the firmware's boot services** is left alone. That costs about 50 MiB under OVMF and keeps the kernel
  clear of firmware bugs there.
* **Runtime services of the firmware** run with page tables of their own (`kernel/src/mm/firmware.rs`). Otherwise their
  memory can only be read.
* **The image of a live system** lies in pieces of 1 MiB that only the driver of the RAM disk uses
  ([The ISO image](../building/iso-image.md)).
* **The heap** keeps what it has grown by. Pieces of 64 KiB or more, such as the pixels of a window, have pages of their
  own that are free again at once.
* **A program** owns its data, stacks, page tables and what it asks for (the SDK takes that in pieces of 256 KiB). Code
  and constants are in memory once for all its runs. Everything goes back when it has ended.

[Known limitations](../guide/limitations.md) says how much memory DuffOS needs.

## What is kept back for the kernel

A sixteenth of the memory, and at least 4 MiB, is out of the reach of programs. A program that asks for more than is left
before that is refused. On a computer with users the memory for one password is kept back as well, so that a full
computer can still be unlocked.

Code of the kernel that keeps something whose size a program, a file or a disk has said takes it with `room::zeros`,
`copy`, `list` or `text` (`kernel/src/room.rs`) and has an answer for a refusal. Small things are taken without asking.

## Swap

On a computer with a partition for it, the task `swap` moves pages of programs there before they are refused memory or
ended. [Swap](../guide/swap.md) is the page for users; this is how it works:

* The task goes round over the programs like the hand of a clock: it takes the mark from each page that was used since the
  last round, and moves out those without one, up to sixteen with one request.
* Code, constants, libraries and memory that programs share stay, and so does all memory of the kernel. Of its other pages
  each program keeps at least 64 (256 KiB).
* Who asks for memory for a program and finds none has pages of that program moved out, then waits for the task, and is
  refused if that gets nowhere.
* A page comes back by a page fault, or when a system call wants it, with up to seven that left together with it.
* Everything is encrypted, with a key that exists only in memory.
* If a write fails, nothing more is moved out until the next start. If a page cannot be read back, its program ends.
* The kernel never depends on that disk for its own memory.

## When the kernel itself finds no memory

In this order:

1. **A request of more than 8 KiB is refused.** What a program had asked for ends as an error in that program. One of
   64 KiB or more is refused already if it would leave the kernel little more than half of what is kept back.
2. **A small one is met from the cushion**, which nobody else gets anything of.
3. **If the cushion is empty, whoever can wait does so**, up to five seconds, until the memory keeper has made room.
4. **Only then, or where nobody can wait, the kernel panics.**

The memory keeper (task `memory`, `kernel/src/mm/keeper.rs`) looks ten times a second whether half of what is kept back is
still there. If not, it waits up to 12 seconds for pages that are on their way to the swap partition, one second if
somebody waits for the keeper, and then ends one program after the other. Who goes first:

* programs that are ending anyway;
* programs that are not of the system before those that are;
* those without unsaved work before those with some;
* those behind before the one in front;
* then the one whose end gives back the most for what is lost on the disk.

It takes the memory of a program away before the program is over, and waits for no lock that somebody without memory may
hold. The log says what happened:

```
[ WARN ] Memory — 1.9 MiB are left; ending Faults (program 10), which has 17.8 MiB
[  OK  ] Stopped Faults (program 10, 2 threads; it was ended from outside; 18320 KiB given back)
```

To try it: `crash memory refuse <per mille>` in a test build refuses so many requests on purpose, and
`crash memory refuse 0` ends that (scenario `k-memory-refused`).
