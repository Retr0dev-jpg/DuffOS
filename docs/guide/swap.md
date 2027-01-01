# Swap

**Code:** `kernel/src/mm/swap.rs`, `kernel/src/start/swap.rs`, `crates/fs/src/swap.rs`, `crates/setup/src/swap.rs`

With swap, memory that programs have not used for a while goes to the disk, so that programs can have more memory together than
the computer has. You need not do anything: *Install DuffOS* makes a partition for it where the room is large enough (see
[Installing DuffOS](installing.md#the-boxes)), and every usual start uses it.

## Seeing it and turning it off

The page *About* of Settings says how much there is and how much is free, and the [Task Manager](task-manager.md) shows it with the
memory. **Swap...** on that page turns it off: "Move memory to the disk" or "Keep all of it in memory", from the next start on. In the
registry that is `system/memory/swap`, `yes` or `no`.

The log has the line `Started swap (...)`, or one that says why there is none (`No swap: ...`).

## What to know

* **It is always encrypted**, with a key that is made at each start and kept in memory alone. When the computer is off, nobody can
  read what is there. Without enough randomness for a key there is no swap.
* **Only memory of programs goes to the disk.** The program you work in is asked last. What the kernel has, and the pictures of the
  windows, stay in memory.
* **A program may have** a quarter of memory and swap together, and 4 GiB at most.
* **There is none** in safe mode, in a DuffOS that runs from a stick or from the installation medium, or in an installation that got no
  partition for it: one cannot be added later.
* **If the disk fails**, a program whose memory cannot be read back is ended, and the others go on.
* **If memory and swap are full**, a program is ended: see [When memory runs out](task-manager.md#when-memory-runs-out). If the
  disk takes longer than twelve seconds to answer, this can happen although there is room on it.

How it works is in [Memory layout](../internals/memory-layout.md#swap). `cargo xtask image --swap 256` builds a disk image with such a
partition of 256 MiB.
