# Decisions: Testing

* **A network for the tests that is part of the tests.** The scenarios
  must not need the internet, and QEMU's own network cannot be told to
  stay silent, to shorten a lease or to say what the time is. So the
  build tool is the other end of the cable: QEMU hands every frame of
  the machine to a thread of the runner, which is a machine of its own
  with `smoltcp` (10.77.0.1) and answers as a DHCP server, a name
  server, a time server, a web server and an echo, each of which a
  scenario can switch off or change.

Phase 7 (a system for a real computer) is planned in `PLAN-PHASE-7.md`; the
order of its steps was changed during the third wave, and `PROGRESS.md` has
the one that holds ("The order from here on"). What was done first prepares
the source for the rest and shows nothing new; what was decided in it:
* **One more of something is a file and a line.** The desktop, the boot
  sequence, the system calls, the commands of the prompt, the pages of
  Settings, the settings in the registry and the runner of the scenarios
  were one long file each. They are divided so that whoever adds a call, a
  page or a sign touches a list and nothing that somebody else is changing
  (see [Adding to the system](../internals/adding-to-the-system.md)). The lists are
  written out in the source, not collected by the build: what the system
  has can be read in one place.
* **What cannot be seen is tested on purpose.** Two mistakes about memory
  were in the kernel that no scenario could show. A page was given back
  before the CPU had forgotten where it was: harmless as long as one
  processor does it with interrupts masked, and not with two. And the
  compiler was allowed to move memory accesses across the instructions that
  mask interrupts and load page tables; whether it does depends on the code
  of the day. Both are put right, and a test reads the source for the
  second. A mistake next to the first one, a page the CPU is never told to
  forget, passed the scenarios too when it was made on purpose: loading
  other page tables makes the CPU forget everything, and task switches did
  that all the time. The boot looks for it now, with addresses mapped twice,
  and a mode of `faults.app` does for the memory of a program.
* **A scenario does not name numbers it is not about.** The free space of a
  volume and the size of a file change with every program that grows.
  Where a scenario only wants to see a number there, it writes `{n}`; where
  it compares two, it gives the number a name (see
  [TESTING.md](../testing/README.md)).

The first wave after that brought interrupts by message, floating point for
the programs, a disk that is written out while the system runs, the network
adapters of ordinary PCs, random numbers and a dark theme. What was decided
in it:
* **A picture in a scenario waits until the machine has nothing to do**, not
  for a third of a second. The build tool can ask QEMU what each processor
  is at. The scenarios say what they wait for now, and pass on a computer
  that does other work at the same time, with one processor and with four
  (see [TESTING.md](../testing/README.md)).

The first part of the third wave brought levels for the tasks, the report of
a panic on the disk, the variables of the firmware, disks with sectors of
4096 bytes, tablets and mice that describe themselves, seven layouts of the
keyboard, long transfers and streams over USB, four pages of Settings and the
clock set by hand, Italian in nearly every program, and HTTPS. What was
decided in it:
* **What a scenario hears is looked up, not recorded beforehand.** The runner
  takes the file in which QEMU has written what was played, and asks whether a
  tone is in it, for how long, and whether anything else is.
