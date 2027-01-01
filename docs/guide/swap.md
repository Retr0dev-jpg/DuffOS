# Swap

What programs have in memory and have not used for a while can go to the disk, so
that they have more memory together than the computer has. There is nothing to do
for it: *Install DuffOS* makes a partition for it where the room is large enough
(see [Installing DuffOS](installing.md)), and every usual start uses it.

* **It is always encrypted**, with a key that is made at each start from random
  numbers and kept in memory alone. When the computer is off, nobody can read what
  is there any more, DuffOS neither. If the system has not collected enough chance
  for a key, there is no swap; it is never written without.
* **What goes** is memory that a program can write to and that nobody has used for
  a round; the program the user works in is asked last. What comes back does so by
  itself, when the program wants it. What windows show, the kernel and everything
  that is in it stays in memory.
* **A program may have** a quarter of the memory and the swap together, and 4 GiB at
  most.
* **It can be turned off** in Settings, on the page *About*, with **Swap...**: "Move
  memory to the disk" or "Keep all of it in memory", from the next start on. The
  page says how much there is and how much of it is free, and the Task Manager shows
  it below the memory.
* **Not used** is it in safe mode, and by a DuffOS that runs from a stick or from
  the installation medium: that is a guest on the computer and writes nothing to the
  disks it finds. A disk that can be taken out is never used for it.
* **If the disk fails**, a program whose memory cannot be read back is ended, with a
  notice that says so, and the others go on.

If everything is full, a program is ended as on a computer without swap (see **Task
Manager** in [Using DuffOS](desktop.md)). Once, one of two
programs that exchanged their pages with the disk was ended although there was room on
it: a large file was opened just then. That is a fault, and not corrected yet. `cargo xtask image --swap 256` makes a
disk image with such a partition.
