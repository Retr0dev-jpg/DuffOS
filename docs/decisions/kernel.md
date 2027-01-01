# Decisions: Kernel, memory, processors and programs

* **UEFI, and the kernel as the UEFI application.** UEFI gives a 64-bit
  environment with paging on, a linear framebuffer without any video
  driver, the memory map and the ACPI pointer, and it is what VMware and
  current PCs provide. Making the kernel itself the `BOOTX64.EFI` file
  removes the boot loader, its protocol and a second build target: the
  whole boot path is one program, and the first log line is printed by the
  code that later runs the desktop. The price is that the kernel runs at
  whatever physical address the firmware loads it to, inside the identity
  map, which a relocatable PE image handles by itself.
* **Identity mapping.** Physical memory is mapped at its own addresses.
  Page tables, ACPI tables and device registers can be reached without a
  translation step, and the kernel can keep running where the firmware put
  it. Only the heap and the stacks live at high addresses, because they
  need to grow and need guard pages.
* **No user mode, up to 0.3.** The first task asked for a desktop with a
  few fixed programs and explicitly for no third-party programs, so the
  programs were tasks of the kernel, with the boundary in the source code
  only. Phase 4 asked for the opposite, and since 0.4 the CPU enforces
  the boundary: see the decisions of phase 4 below.
* **ACPI without AML**, up to 0.6. Power-off needs one value from the DSDT. It
  was found by pattern instead of by an interpreter, with the firmware's
  `ResetSystem` as a fallback where that fails. Both are still there for a
  start without the interpreter that came with the fourth wave of phase 7; see
  below.
* **One CPU**, up to 0.6. Further processors were counted and left halted.
  Since the second wave of phase 7 all of them are used; see below.
* **Fatal errors stay fatal.** A panic or an exception in the kernel halts
  the machine with a report instead of trying to carry on in an unknown
  state. Up to phase 7 that included running out of kernel memory; since the
  first part of its fifth wave a program goes first (see below).

Phase 3 (a Task Manager, one taskbar button per program, a screen size
that follows the screen, Settings, icons on the desktop) was asked for in
five lines, so most of it was a choice:
* **Processor time is measured.** The time a task has run costs one
  reading of the time-stamp counter per task switch. Memory could not be
  told apart while all programs shared the kernel's heap; since 0.4 a
  program's memory is its own page frames, and the Task Manager shows
  them for each program.
* **Ending a program by force** was, in 0.3, the one place where a task
  was stopped from outside, and it could not be done to a task that held
  a lock of the kernel. A program outside the kernel never holds one, so
  since 0.4 ending a program always works and gives back all its memory.
* **The kernel stays where it is; the programs get a quarter that nothing
  used.** The plan wanted the kernel moved out of the lower half of the
  address space. That is a rewrite of the boot path for no gain: the user
  bit of a page decides what a program can reach, not the address. The
  kernel's map of physical memory keeps the lowest quarter, and the
  programs run in the second one.
* **One address space per program**, whose top-level table carries the
  kernel's entries. An entry the kernel adds later is written into every
  program's table at that moment, so nothing has to be reserved in
  advance.
* **System calls through an interrupt gate**, `int 0x80`, not
  `syscall`/`sysret`. The gate needs no state per CPU and runs on the
  task's own kernel stack like every interrupt. A call costs about half a
  microsecond under QEMU, which nothing here notices. Since the fourth wave of
  phase 7 the two instructions for the other way are switched off besides: they
  would lead to wherever the firmware has said.
* **The kernel never touches a program's addresses.** Every pointer of a
  system call is looked up in the program's page tables and the bytes
  are copied through the kernel's own map of memory. A bad pointer is an
  error code, and the CPU's guards stay on without exception.
* **A program is ended by its own task**, at the border to the kernel,
  where it holds nothing of the kernel's. That is why ending always
  works.
* **ELF, linked to a fixed address.** The programs are built for
  `x86_64-unknown-none` with position-independent code and a linker that
  is told not to make the file relocatable. The loader maps the parts and
  jumps; it relocates nothing. What makes a file a DuffOS program is a
  note the macro `program!` builds while the program is compiled. Phase 7
  changed the fixed address; see below.
* **No floating point in programs**, up to 0.6: the kernel did not save
  those registers at a task switch, and a program that used one was ended
  with a line that said so. Phase 7 changed that; see below.
* **The system makes a program's window**, before the program runs, from
  what the note of its file says. The plan proposed calls that open and
  close windows; this way what is typed right after a click is kept while
  the file is still being read, as it was when the programs were part of
  the kernel, and a window can never outlive its program. One window for
  each program, up to 0.6 (phase 7 brought calls for more, see below);
  questions and the panel that chooses a file are painted inside it.
* **A program draws in its own memory and hands over what changed.** The
  kernel copies the rectangle into the window. No memory is shared
  between a program and the kernel.
* **The kernel carries a copy of the Command Prompt**, because five
  scenarios start the system without a volume and a prompt is all the
  user has then. It is loaded into ring 3 like the file would be: no
  program is kernel code.
* **Programs are kept, not only built again.** Up to 0.6 a program and the
  kernel had to be built from the same contract, version for version. From
  0.7 on the contract only grows, and a program runs on every later system
  (see "The promise" under [User space](../internals/user-space.md)). What keeps a
  promise like that is not care but files that nobody edits: one that says
  what each version holds, and programs as they were released. The calls
  of version 1 look away from what they do not know; a new call refuses
  it, so that it can be given a meaning later.
* **The numbers of the next version were given out all at once**, 97 for
  calls and 18 for errors, before the first of them was built, so that no
  two parts of the work take the same one. Until a call is built, the
  kernel answers it like a number that names nothing.
* **Interrupts by message, and otherwise looking.** A line of the PCI bus
  can only be followed with an interpreter for the ACPI tables, which the
  kernel did not have then; a message needs none. And because the message
  can get lost on the way (that is up to the chipset, and to what the
  firmware has made of it), a driver asks for one and waits for it before it
  relies on them. Looking stays as the way that always works.
* **The registers of a program are saved whenever it leaves the processor**,
  and not first when somebody else uses them, which is less work and was
  usual once: a processor that guesses ahead lets one program see the numbers
  of the other before it reports anything (CVE-2018-3665). The kernel itself
  is still built without them, and lends them in one place if it ever needs
  them.
* **Two seconds, ten seconds, half a minute.** A disk that is told to empty
  its cache after every write would crawl; one that is only told at the
  shutdown loses a session with the power. So the volume is written out when
  nothing was changed for two seconds, and at the latest after ten. After
  half a minute it is also marked as clean, so that a computer that is
  switched off at the socket while nobody uses it starts without a check.
  Who has to know at once can ask, and three things do: Notepad when it
  saves, the registry, the Installer.
* **One source of random numbers, and it can say no.** The kernel counts
  what it has collected by what it is worth, and gives a program nothing
  before that is enough. On a computer that has nothing to make them from the
  answer is an error and not a number that looks like one. A seed is kept on
  the disk only where the processor and the firmware have no generator, and
  no program can read it. The generator is not written here: ChaCha20 comes
  from a crate that many others rely on.
* **All processors do the same work, and one of them does a little more.**
  There is one line of tasks for all, behind one lock, and not one for each:
  with the few tasks of a desktop, that no processor rests while something
  waits matters more than that they never meet at the lock. The first one
  gets the interrupts of the devices and counts the time, because then
  nothing about either had to become more complicated. It is also the one
  that turns the computer off, since firmware expects to be asked from
  there.
* **The others are started late.** Everything the start tests (locks, page
  tables, tasks, programs) it tests on one processor, and everything that
  takes long, which is the disks, the network and the desktop, has all of
  them. A processor that does not come, or is of another kind than the
  first, is left out: a slower computer is better than one that does not
  start.
* **Whoever waits for something long rests**, whether that is a disk, a USB
  transfer or a mutex. With one processor, asking again and again was a
  waste of what nobody else wanted; with four, three of them asked while one
  wrote to the disk. A task that waits for a mutex sleeps until it is free;
  one that has missed it three times is handed it, so that nobody waits for
  ever.
* **No interrupt is trusted.** A disk, a USB controller and an adapter are
  asked for one interrupt when they are set up, and are looked at from then
  on if it does not come. A task that waits for a disk wakes after ten
  milliseconds in any case and looks for itself. So a message that is lost
  costs a hundredth of a second and never a request, and a board whose
  messages go nowhere has a slower DuffOS and not a dead one.
* **What a processor guesses about is guarded where a register does it**,
  and what is not guarded is said at every start. Meltdown needs the
  kernel's memory out of the tables of the programs, and other holes need
  work at every way into and out of the kernel; that was a later step, and came
  with the fourth wave (see below). Saying *safe* before would have been the
  worse mistake.
* **Floating point is asked for, not given to all.** Rust's target for
  programs without a system has no such registers and calculates in
  software, which is right for nearly all programs here. One that says
  `float` is built for the target of Linux with a static library, the only
  one that Rust ships ready-made with these registers, and that says how a
  function is called with them. Nothing of that library gets in: what `core`
  expects of one is in the SDK, and a program that would call Linux is ended
  at that instruction. The functions of mathematics are the crate `libm`.
  The kernel does without all of it.
* **Whoever is of a higher level goes first, always**, and not a little more
  often. A user feels the longest wait and not the mean one, and a rule that
  can be said in one sentence can be tested. The price is that a program in
  front that never stops keeps the others waiting; so whoever has waited for
  half a second has a turn all the same.
* **A task that is woken has its processor at once.** The tick of the timer
  ends a turn, and nothing waits for it any more. What was measured was not
  the scheduler but the way from the key to the screen, and that is what a
  scenario holds to a limit now.
* **A panic writes to one file and to nothing else.** The place is made
  beforehand, and every sector of it says itself that it belongs to it, with a
  key that was drawn at random. Before the first byte is written all of them
  are read. A kernel whose memory is damaged must not write to the disk of the
  user by what it remembers. On USB there is no report: moving data there
  takes tasks and lists that a kernel in that state cannot rely on.
* **A thread is a task, and a program is what its threads share.** The
  scheduler knows nothing new: it has more tasks, each with its own level.
  Nobody can end a single thread from outside: it could have a lock that the
  others wait for. Whoever wants one to stop tells it so. And when one of them
  does what it may not, the whole program is over, since its memory is what
  that one has written into.
* **Waiting for one another is one pair of calls**, about a number in the
  memory of the program. Locks, conditions and channels are written in the
  SDK, where they cost no call as long as nobody waits, and where a mistake in
  them ends one program.
* **Memory can go away in the middle of a call**, because another thread gives
  it back. The kernel never used an address of a program as a pointer, so
  there was little to do: every copy looks the address up again, and what is
  decided upon is copied first. A mode of `faults.app` tries nothing else.
* **What a program can have the kernel keep does not grow with its threads.**
  They take turns where much is kept for them, as with the data of a long
  write: the first try had one program that took all the memory of the
  computer, with thirty-one threads that wrote at the same time.
* **A program that asks a question in one window is not hung**, though the
  clicks into its others wait. Whether it answers is judged by when it last
  came for anything, and a shutdown waits for the user and not for ten
  seconds.
* **Programs at random places.** They are linked to run at any address, with
  the short list of addresses of the linker (`RELR`). The kernel puts them
  right in the file and not in the memory of the program. It does nothing else
  that a loader of other systems does: it looks for no names and links nothing,
  and a file that asks for that is refused. The kernel does not move itself.
* **The programs of the firmware get at everything but what is ours.** They
  have the rights of the kernel, and nobody can tell a wrong one from a right
  one, so there is no list of what they may do. There is one of what they never
  reach: the memory of the kernel, the interrupts, the screen, the disks. A
  limit of steps and of time ends one that does not end by itself, and what it
  was for is done without it.
* **A line is for a device that has nothing better.** One whose messages get
  lost is looked at and not moved to its line: whatever swallows the one may
  swallow the other, and looking always works.
* **Whatever the firmware does without an end gets one.** Nobody here has seen
  the tables of a real computer, and one mistake in them could keep a processor
  busy for ever. So an event, a method, the interrupt line and the embedded
  controller each have a number of times or a time after which they are left
  alone, the log says so, and the power button goes on.
* **A processor takes the way into the kernel that it needs, and no other pays
  for it.** There are two ways, whole, one beside the other, and not one with
  questions in it. The one with the guards has pages of its own for its code
  and its few numbers, since on a processor that is open to Meltdown a program
  can find out what is in them. So as little as possible stands there: where a
  program was interrupted and where its stack is, and none of the numbers it
  calculates with.
* **The first processor decides for all.** A computer whose processors need
  different things runs on those that need no more than the first one.
* **A battery at its end has the last word, and heat has it too.** At 3 % a
  shutdown is a click on *Shut down*, with every question and a *Cancel*; at 1 %
  it asks nobody, because the next thing that happens is that the power is gone.
  Two readings have to agree before anything is said or done, and a battery that
  gives nothing of use keeps quiet about itself and not about the others for
  long.
* **Nobody waits for the firmware but the one task that asks it.** What a
  battery says can take the embedded controller a while. So everybody else gets
  what was read last, which is half a minute old at most, and the sign, the page
  of Settings and the prompt say the same words, out of one crate.
* **Large pieces of the kernel's memory are pages, and small ones a heap.** A
  heap cannot give back what has something small in it that stays; a window of 4
  MB can be given back whole.
* **What somebody else has said the size of can be refused, and what is small
  cannot.** To write an answer for every line of text the kernel makes would
  have been a system full of answers nobody has ever tried. So there is a
  cushion for those, and a task that sees to it that the cushion is there.
* **One program goes, chosen by what the user loses, and it is said which.** To
  wait would be to stop: whoever could save its work first would need the memory
  that is not there. The Task Manager and the other programs of the system go
  last, for they are what one gets the computer back in order with.

In the same part came the program that installs DuffOS, users, and printers on
the network. What was decided in it:
* **What is the same is found by what is in it, not by where it lies.** A file
  can have the time and the length of another one, and a program can be made
  that carries the code of another beside something of its own. If it were
  given the pages of that one it could watch it work. So two programs share
  their code only if the files are the same to the last byte.
* **Shared code has no address in it, and no fixed place.** What had been
  planned was a place for each library, the same in all programs. With code
  that finds everything from where it runs that is not needed, and a program
  learns nothing about where things are in another one.
* **Nothing is kept for the next time.** The pages go with the last program
  that has them. A store of code that might be wanted again would be the first
  thing to throw away when memory runs out, and one thing more that can be
  wrong then.
* **The first library is what encrypts, and not the font.** It was measured
  first. A library is worth a promise that holds for good where it is large,
  the same in several programs, and can be asked with numbers and bytes alone.
  The font is small, and the controls of a window cannot be asked that way.
  What the library saves is the disk, and one place where a mistake in the
  cryptography is put right for all.
* **A program does without a library that is not there.** It is a file, and
  files can be missing. So `curl` fetches what is not encrypted, and says of
  the rest which file it lacks; to carry a copy for that case would be the
  megabyte again.
* **The kernel never waits for a disk to have memory.** Only pages of programs go
  out, and only a program that wants one back waits for it. The kernel looks up the
  pages of a program that it needs and brings them back by itself, so it has no
  page fault of its own there.
* **A program does not end because of swap, but for one that cannot be read
  back.** Every one keeps 256 KiB that nobody takes from it, or it would do nothing
  but fetch them.
