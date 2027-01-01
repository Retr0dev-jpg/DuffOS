# Memory layout

Virtual address space. The kernel keeps the paging mode the firmware chose,
which has been 4-level paging on every machine so far (see
[Real hardware](../guide/real-hardware.md) about 5-level paging):

```
0x0000_0000_0000_0000   page 0, never mapped (null pointers fault)
0x0000_0000_0000_1000   identity map: virtual address = physical address
        ...             all RAM and at least the first 4 GiB, in 2 MiB pages;
                        the kernel image is in here, wherever the firmware
                        loaded it, remapped in 4 KiB pages so that code is
                        read-only and data is not executable;
                        device registers (APIC, AHCI, NVMe, xHCI) and the
                        framebuffer are in here too, the framebuffer
                        write-combining. Kernel only: no page of it has
                        the user bit
0x0000_4000_0000_0000   the program that runs, in its own address space:
0x0000_4000_0040_0000     its image, somewhere from here to 0x4700_0000_0000
0x0000_4800_0000_0000     the libraries it has opened, each somewhere from here to
                          0x5000_0000_0000
0x0000_5000_0000_0000     memory it asks the system for, which begins up to 1 TiB
                          further
0x0000_7000_0000_0000     the end of its first stack, or up to 64 GiB below that:
                          256 KiB, mapped when the program starts, above an
                          unmapped page; the stacks of its other threads lie
                          below it, one every 4 MiB
0x0000_8000_0000_0000   (not an address)
0xFFFF_8000_0000_0000   kernel heap; 1 MiB at first, grows in steps of 1 MiB, to
                        64 GiB at most
0xFFFF_8010_0000_0000   the cushion of the heap: 1 MiB for small requests when
                        there is no more memory
0xFFFF_9000_0000_0000   task stacks; 128 KiB each, each above an unmapped
                        guard page
0xFFFF_9800_0000_0000   the memory a password is worked through in: 19 MiB, for
                        that moment only
0xFFFF_A000_0000_0000   large pieces of the kernel's memory, from 64 KiB on, each
                        with pages of its own and an unmapped one behind it
```

On a processor that is open to Meltdown this is what the kernel sees. While a
program runs, another table is loaded that has the program and, of all the
rest, seven pages that lead into the kernel and one for each further processor,
where they always are (`kernel/src/mm/split.rs`).

Physical memory:

* The frame allocator manages what the firmware reports as free conventional
  memory, with a bitmap of one bit per 4 KiB frame. Frames below 1 MiB are
  never handed out; one of them, the highest that is free, is where the
  further processors begin.
* Memory the firmware used for its boot services is left alone, not
  reclaimed. That costs about 50 MiB under OVMF and keeps the kernel clear
  of firmware bugs in that area.
* The disk image of a live system (54 MiB, of which 44 take memory at the start, see
  [The ISO image](../building/iso-image.md)) lies in memory the firmware set aside
  for the kernel at its request, in pieces of 1 MiB wherever the
  firmware had room. The frame allocator never hands that memory out; the
  RAM disk driver is its only user. For a piece that was empty that driver takes memory of the kernel, when
  something is written there.
* The memory of the firmware's runtime services can only be read. While
  DuffOS asks the firmware for something (a variable that says what the
  computer starts, or to turn it off when nothing else works), the processor
  has page tables of the firmware's own, in which its code runs and its data
  can be written.
* What the kernel asks for in one piece of 64 KiB or more (the pixels of a
  window, a file that a program writes in one go) has pages of its own, and they
  are free again in the moment it is given back. The heap, where everything
  smaller goes, keeps what it has grown by, and uses it again.
* The kernel image is about 6.1 MiB, the copy of the Command Prompt in it
  included. After boot on a machine with 512 MiB, about 458 MiB are free
  before the first program is started.
* A program's memory is page frames of its own: the parts of its file, its
  stacks, what it asks for (the SDK takes it in pieces of 256 KiB), and its
  page tables. All of it goes back to the frame allocator when the program has
  ended, but for its code and its constants while another run of it is there:
  those are in memory once for all of them. The Task Manager shows the count
  for each program, and a page that several have for one of them. The Desktop,
  which the system starts by itself, has about 1.2 MiB, a File Explorer and a
  Command Prompt about 3 MiB together. With QEMU's firmware DuffOS 0.6.0 needed
  76 MiB of memory for those three at work, at 1280x800. What comes after it needs
  as much, and with four processors 78 (see [Known
  limitations](../guide/limitations.md)).

**When there is no more memory.** A sixteenth of it, and never less than 4 MiB,
is kept back for the kernel, and a program that asks for more than is left
before that is told so. On a computer with users the memory for one password is
kept back as well, so that one whose memory is full can be unlocked.

On a computer with [swap](../guide/swap.md) pages of programs go to the disk before it comes
to that (`kernel/src/mm/swap.rs`, `crates/kcore/src/swap.rs`): the task `swap` goes
round over the programs like the hand of a clock, takes the mark from each page
that was used since the last round, and moves out those that have none, sixteen
with one request. Code, constants, libraries and memory that programs share stay,
and so do 256 KiB of each program. Whoever asks for memory and finds none has pages
of his own moved out, waits for the task as long as it gets on, and is refused
after that. A page comes back by a page fault, or because the kernel wants it for a
call, with up to seven that went together with it. A disk that cannot write ends
the moving out until the next start and costs nothing; one that cannot read a page
back costs the program it belongs to. The kernel itself waits for no disk: it has
what is kept back for it, and the memory keeper.

If the kernel needs memory itself and finds none, this happens in turn:

1. A request of more than 8 KiB can be refused: whoever made it has words for
   that, and what a program had asked for ends as an error in that program. One
   of 64 KiB or more is refused already if it would leave the kernel less than
   half of what is kept back.
2. A small one is met from the cushion, which nobody else gets anything of.
3. If that is empty, whoever can wait does so, for up to five seconds, until
   the memory keeper has made room. It looks ten times a second whether the
   kernel still has half of what is kept back for it, and if not, ends one
   program after the other: first one that is ending anyway, then those that
   are not of the system before those that are, those without unsaved work
   before those with some, those behind before the one in front, the one first
   whose end gives back the most (what another run of it still uses does not
   come back) for what is lost on the disk. While pages are on their way to the disk
   and will be enough it waits for them, 12 seconds at the most, before it ends anybody.
   Whoever wants 64 KiB or more in one piece has to leave a little more than that half. It takes the memory of the program away before the program is
   over, so that it does not have to wait for anybody who may be waiting for
   memory himself.
4. Only then, or where nobody can wait and the cushion is empty, is it a panic,
   as it always was before.

The log says what happened:

```
[ WARN ] Memory — 1.9 MiB are left; ending Faults (program 10), which has 17.8 MiB
[  OK  ] Stopped Faults (program 10, 2 threads; it was ended from outside; 18320 KiB given back)
```

The kernel is built without floating-point and vector instructions. A task
switch saves the callee-saved general purpose registers and, for a task that
runs a program, the registers for floating-point numbers and vectors (832
bytes with AVX, up to 2688 with AVX-512; each such task has a page of memory
for them), and the base of the segment FS, by which a thread finds what is its
own. Most programs are built without such instructions, too, and
calculate with `f64` all the same, by functions that do it in whole numbers.
One that has the word `float` in `programs.txt` is built for the registers,
and gets a sine, a square root and the like from `duffos_sdk::float::math`.
What the processor has beyond SSE2 is asked with `duffos_sdk::cpu::has`.
