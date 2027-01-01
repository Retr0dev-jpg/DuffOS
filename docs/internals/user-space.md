# User space

* **The file.** A program is an ELF executable for `x86_64-unknown-none`, or
  for `x86_64-unknown-linux-musl` if it wants the registers for floating-point
  numbers (nothing of Linux is in it, and the loader sees no difference),
  linked to run at any address. It has up to four parts to load (constants,
  code, tables of addresses that are read-only once loaded, data), a list of
  the addresses in its data, and a note that names the program (`id`, `name`,
  `version`) and says what the system has to know before it starts it: the size
  of its window, its picture, whether there is one window of it at most, the
  endings of the files it opens, and what it asks for (see [Permissions of
  programs](../guide/permissions.md)). `crates/exe` refuses a file whose headers are
  cut short, whose parts overlap or lie outside the memory of a program, that
  asks for memory which is writable and executable at once, that wants an
  address written where it has no data, that wants to be linked with a library
  when it starts, that has no such note, or that was built for a version of the
  system calls this system does not have (see "The promise" below). The kernel
  reads the note of a file without loading it; that is where the Menu, the
  taskbar and the Task Manager have names and pictures from.
* **Its places.** The kernel chooses at each start, at random, where the image
  of a program goes, where the memory begins that it asks for, and where its
  stack ends; the stacks of its further threads hang below that. Who finds a
  mistake in a program does not know where to go with it then. The addresses in
  its data are put right in the bytes of the file before they are mapped, so
  nothing has to be writable for that. A program that is linked to its address,
  as all of them were up to 0.6, goes there and still runs. What this does not
  do: the kernel itself is always where the firmware has put it.
* **Once in memory.** What never changes in a program, its code and its
  constants, is in memory once, however often it runs: a second Notepad takes
  48 KiB for itself where the first took 472. Each still has a place of its own
  that nobody can guess, because no address stands in those pages. They are
  there as long as somebody has them, and nothing is kept for later. Two files
  are the same program if they are the same to the last byte, wherever they lie
  and whatever they are called; one that was changed on the disk while it runs
  is another program from the next start on. A shared page counts for one of
  those that have it, so that the memory of all programs together is what they
  take of the computer. Whoever shares pages can measure which of them the
  other one has just used, so a program that is told secrets, such as a
  password, puts `share: "no"` into its description and has everything for
  itself; the PDF Viewer does, for the documents that ask for one. A second
  start is not faster than the first: the file is read, summed up and compared,
  which costs about a millisecond.
* **Libraries.** The programs carry some things several times, and it was
  measured how much that is: the font is 44 KiB, the icons 28, all of the
  drawing 92. That is too little for a library each, and the shared pages save
  the same where it counts. What encrypts connections was 790 KiB in each
  program that fetches something, so that is a library:
  `/System/Libraries/tls.dlib`. With it `curl.app`, Print and `knock.app` take
  2.1 MB of the disk, the library included, where they took 4.4. A program asks
  the system for a library by name while it runs, and gets the address of a
  table of functions in its own memory; the table is promised for good, as the
  system calls are. The code of the library is in memory once, at another place
  in each program, and what it writes to is each program's own. It has the
  rights of the program it is in, so only what lies in `/System/Libraries` is
  taken, where nobody but the system can put anything. Whoever writes a program
  does not see any of this: `duffos_sdk::web` opens the library with the first
  `https://`.
* **The address space.** Every program has a top-level page table of its own.
  On most processors its upper half and the lower quarter are the kernel's,
  without the user bit; the second quarter is the program's (see [Memory
  layout](memory-layout.md)): the image, memory it asks for, the stacks of its
  further threads, and a stack of 256 KiB above an unmapped page. An entry the
  kernel adds to its own part later (a larger heap) is written into every
  program's table at the same moment. On a processor that reads for a program
  what its page tables forbid a program has two such tables, and the one it
  runs with does not have the kernel (see "Processors that guess" below).
* **System calls.** `int 0x80` is the one gate a program may use: the number in
  `rax`, up to six arguments in registers, the answer in `rax`. The two instructions
  that lead into a kernel without an interrupt, `syscall` and `sysenter`, are
  switched off on every processor, whatever the firmware has left in their
  registers. There are 144 calls: files and folders, memory, time, starting and
  ending programs and reading what they write, threads, the registry, the windows
  (their events, drawing, menus), the clipboard, what the mouse carries from one
  window to another, notifications, the network (how it stands, names, echo
  requests, and nine calls for sockets), sound, the battery and the brightness, a
  few for the programs of the system (the list of tasks, the sizes of the screen,
  shutting down, what the next start does, the log, the disks as such, the lock of
  an encrypted one, the users, asking for an administrator, Bluetooth), devices on
  the USB that nobody has a driver for, the volumes beside that of the system, and
  two that only a test build answers. 72 of them came with version 1 of the
  contract. The other 72 are new and belong to the next version:

  | Calls | What for |
  |---|---|
  | 1 | random numbers |
  | 1 | universal time |
  | 2 | waiting until a file, or the whole volume that a path is on, is safe on the disk; putting a file in the place of another one in one step |
  | 3 | how things are to look; telling the user something in a notification, and taking it back |
  | 2 | how urgent a program or a thread is |
  | 2 | how many processors there are and are used, and how the memory of the computer stands; the clock set by hand |
  | 7 | threads: beginning, ending, waiting for the end of one or letting go of it, a base for what is a thread's own, and waiting at a number and waking who waits there |
  | 4 | further windows: opening and closing one, waiting for the events of all, and a value that any thread puts among the events of a window |
  | 2 | the variables of the firmware |
  | 6 | disks as such: which there are, reading, claiming a part and giving it back, writing there, emptying the cache |
  | 2 | how the system was started and what can be asked of its next start; asking for it |
  | 1 | opening a library that programs share |
  | 6 | sound: opening a stream and closing it, writing to it, stopping it and saying how loud it is, how far it is, and which devices and streams there are |
  | 1 | waiting until the other side of a connection has everything that was sent |
  | 8 | devices on the USB that no driver uses: the list, which every program may read; and, for one that has the permission for such a device, taking an interface and giving it back, the bytes that describe it, another setting, a request, moving bytes, and taking what a camera sends at a steady pace |
  | 7 | the users: the list; making, changing and removing one; a password; locking the screen and signing out; and, for the programs of the system, having an administrator asked |
  | 4 | the volumes: which there are; opening, closing, checking and repairing one; what the last check has found; and which one a path is on |
  | 1 | whose a file is and who may do what with it: asking and changing it |
  | 2 | having the user choose a file in the panel of the system; and, for the program that shows the panel, saying what he has chosen |
  | 1 | putting the settings back to those of a new computer, for the programs of the system, as administrator |
  | 3 | how the computer has its power: the plug, all batteries together, the lid, the temperature, the brightness; what each battery says of itself; and, for the programs of the system, the brightness and a new look at all of that |
  | 3 | Bluetooth, for the programs of the system alone: how the adapter stands and which pairing is under way; the devices that are paired and those that are near; and looking for some, pairing, connecting and forgetting one |
  | 3 | the lock of an encrypted disk, for the programs of the system alone: whether the disk of the system is encrypted and what opens it; making the lock of a new volume, and changing that of the system, both as administrator |

  A call about a window names it in the upper half of `rax`; zero there is the
  main window of the program, which is what every program built before there
  were several says. A number the kernel does not know is an error code. The
  numbers come in groups of sixteen, and each group is answered in a file of
  its own (`kernel/src/user/syscall/`). The numbers of the calls the next
  version will have are given out already (`crates/abi/src/call.rs`); until
  one of them is built it is answered like a number nobody knows.
* **The promise.** *A program that ran on DuffOS 0.7 runs on every later
  one*, as the file it is, without being built again. A number is never
  given a second meaning, a structure that crosses the border never
  changes, a limit may be raised and is never lowered; what has to be
  different is a new call beside the old one. `crates/abi/src/contract.rs`
  says for every call, error, number, limit and structure since which
  version of the contract it holds (`ABI_VERSION`, 1 today), and a test
  holds that against a text file for each version, which is never edited.
  The note of a program names the version it was built against, and the
  loader takes those from `ABI_OLDEST` to `ABI_VERSION`. A program built
  for a later one is refused with the reason (*it was made for a newer
  DuffOS*), by the loader and, before anything is replaced, by the
  Installer. Three programs of 0.6.0, as they were released, lie in
  `tests/frozen`, and a scenario starts them on every new system. How
  things look, the words of the log and what the registry holds are not
  part of the promise.
* **Pointers.** The kernel never reads or writes through an address a
  program gave it. It looks the address up in the program's own page
  tables (present, user, writable where it will write) and copies through
  its own map of physical memory. A bad pointer is an error code, never a
  fault in the kernel, and the CPU's guards against the kernel touching
  user memory (SMEP and SMAP, where the CPU has them) stay on all the
  time.
* **Processors that guess.** A processor goes on before it knows whether it
  may, and what it has read on the way can be found out afterwards by how
  long an access takes (Meltdown, Spectre and their relatives). What each
  kind of processor needs is decided in `crates/kcore/src/speculation.rs`,
  and what can be switched on is: the processor does not use in the kernel
  what it has learned about branches in a program, and forgets it before
  another program runs; the kernel waits after it has checked a number of a
  program that it is about to use as a place in memory; and it is built
  without tables of jumps. A program cannot read where the kernel's tables
  are either (UMIP). **On Intel processors from before about 2019 programs run
  with page tables that do not have the kernel**, so that they cannot read its
  memory that way (Meltdown). What is left in those tables are seven pages that
  lead into the kernel, and one for each further processor. A program can still
  find out what is in those: where a few parts of the kernel are, and where the
  programs on the other processors run at that moment and have their stacks. The
  numbers that these, or the kernel, calculate with are not there.

  For that there are two ways into the kernel. The *short* one is the one it
  always had, for a processor that needs nothing on the way. The *careful* one
  (`kernel/src/arch/gate.rs`) is for a processor that needs any of three
  things: the page tables are changed on the way in and on the way out; the
  processor is told on every way in not to use what it has learned about
  branches (IBRS, where it has to be told each time); or what was read last is
  wiped out of its buffers on every way out (`verw`). The first processor
  decides at the start, for all of them, and one that needs more than the first
  is not used. The careful way makes a system call and an interrupt of a
  program longer by about fifty instructions, two of which change the page
  tables. With 2 ns counted for each instruction in QEMU a call takes 614 ns
  instead of 506; a real processor pays more, because it has to look up again
  afterwards what the tables say.

  **This does not make DuffOS safe against such attacks**, and all of it was
  tried on emulated processors only. The log says at every start what this
  processor has got and, in further lines, what stays open.
* **What a program may not do ends it.** A fault in ring 3 (memory that is
  not the program's, a privileged instruction, a port, a division by zero, a
  floating-point calculation it had asked to be stopped for, a stack that
  ran out) ends the program at that instruction. The log gets a `[ WARN ]`
  line with the reason, whoever started the program is told the same
  sentence, and for a program with a window the desktop shows a notice.
  Nothing else is affected.
* **Ending a program always works.** A program is ended by its own task,
  at the border between its code and the kernel, where it holds nothing
  of the kernel's. "End it" is a mark that is looked at on the way back
  from every system call and every interrupt that arrived in ring 3, so a
  program that never calls the kernel is gone within a timer tick. The
  Task Manager tells a program to close and ends it three seconds later
  if it has not; at shutdown a program has ten seconds. A program that
  waits for the network is no exception: every such wait is a wait of
  the kernel with an end, and it is cut short when the program is ended.
  What the program had open on the network is closed by the kernel then,
  and the other side of a connection is told.
* **Who may do what** is decided in `crates/guard` (`rules.rs`), which knows
  neither a disk nor a screen and is tested rule by rule, and asked in one
  place in the kernel (`kernel/src/rights.rs`) by every call that reaches a
  file or a key, starts a program, or changes something that is not the user's
  alone. A refusal has a reason in words. There are three kinds of programs:
  any other one; one of the system, which are the files in `/System/Apps`; and
  one of the system that an administrator has said yes to, until it ends or he is none any more.
  **Without users every program of the system is of the third kind**, and
  nobody is asked for a password.
  * *Files*: the rules divide the volume into zones. A program of the system does
    everything with the files of the user and in `/tmp`, and reads the others; as
    administrator it changes those too, and gets at the text of the registry, the
    list of the users and the files of other users. The seed of the random numbers
    (`/System/random seed`) none may read, write or give another name. Under
    `/System` and `/Apps` nobody else changes anything.
  * *Permissions*: any other program is held to what it asks for in its note and
    what the user has said to that, on top of the zones: files, the network, other
    programs, devices. The kernel asks the user, in the panel in which it asks for
    passwords, while the program waits in its call (`kernel/src/rights.rs`), and
    looks again at every call, so an answer that is taken away counts at once. The
    answer is kept for the key of the maker and the id where a signed package
    brought the program, and for the sum of the file otherwise
    (`crates/permits/src/identity.rs`). A program that runs has with it what all
    those have been allowed that have started it, and has no more than each of
    them. The samples of an image are told by a list of their sums that is built
    into the kernel.
  * *Files that the user points at* (`kernel/src/rights/files.rs`) are given while a
    program runs, until it ends, and never kept. A drop gives when the button is
    let go and not before, and the clipboard when somebody has pasted. The panel for
    *Open* and *Save as* is a window of the program Message, which the kernel starts
    in front of the one that asks, and which tells the kernel alone what was chosen.
    A program that is not of the system hands on what it has, and what it hands on
    by a permission is gone with that permission.
  * *Owners*: on a volume that keeps them the file system is asked last, under the
    same lock under which the thing is done (`kernel/src/fs/files.rs`,
    `crates/fs/src/access.rs`). Zones, permissions and owners all have to say yes.
  * *Keys*: any program reads `system` and `types`, and has `apps/<its id>/`
    for itself. The programs of the system read and write all branches,
    `system` as administrator.
  * What counts is the file a path leads to and not how it was typed: the short
    names of FAT32 are looked up on the volume, and the file system is then
    asked for the path that was judged.
  * The clock of the computer, the network switched off or on, the variables of
    the firmware and the disks as such are for the programs of the system
    alone, as administrator. A USB device takes the permission that goes with
    what it is: `printer`, `camera` or `usb`, and that is looked at in every call
    about it, not only when it is opened. When the permission of a program that has
    a camera is taken back, the camera is put into the setting in which it sends
    nothing before the call is refused.
* **Users.** The kernel knows who they are and who is signed in
  (`kernel/src/users.rs`). `/Home` and `/System/Recycle` are names that it puts
  the folders of that user in the place of, at the one point where a path comes
  from a program; a program sees no other name for them. The settings of a user
  are read after those of the computer and count instead of them. Signing out
  ends every program of the session, and one that was asked for in one session
  never starts in the next. A user and his files are made and removed in steps
  that each are one change on the disk, and the list says what is still to be
  done, so the next start goes on after a power cut.
* **Passwords.** What is kept is what Argon2id makes of one with 19 MiB of
  memory, two rounds and 16 bytes at random; less memory and more rounds on a
  small computer. It is typed into a panel of the kernel, which no program can
  see or cover. Only the programs of the system may have the whole screen (`WINDOW_SET`, `FULL_SCREEN`), and that panel darkens it for them too. What it was, and the memory it was worked through in, is wiped
  afterwards. The number of wrong ones is on the disk before anybody is told.
* **An administrator** is asked by the kernel, in the same panel, when a
  program of the system asks for one (`duffos_sdk::rights`). The program gives
  the reason twice, in the language of the user for the panel and in English
  for the log. It is what a call was refused for that makes it ask, for the
  refusal says whether an administrator is what is missing; so no program has
  to know the rules. The yes belongs to the program until it ends, and is given
  to no other that it starts.
* **Disks as such.** A program of the system can read any sector of any disk,
  past the file system, and write to those it has claimed before: whole sectors
  of the disk, eight parts at a time, a mebibyte with each call. A claim is
  refused if a volume that is open lies there or another program has it, unless the program asks for the
  volumes to be closed: then the system opens them again when nobody has their places any more, except where something was written to them. A claim
  goes when the program ends, however that is. The number of a disk is given
  again when that one is gone and nobody uses it any more; so a program reaches
  only those that were there when it last asked which there are. This is what
  *Install DuffOS*, *Disks* and *Recovery* write with (`duffos_sdk::disk`). A
  claim that is refused names the program that has the place. On a computer with
  users it takes an administrator.
* **Volumes** (`duffos_sdk::volumes`). Any program may list those beside the one
  of the system, and open, check and close them if it may use all files of the
  user, for these are among them; nothing on them is `/System` or `/Apps` to the
  rules, and their owners do not count. A repair is for the
  programs of the system, as administrator. `/Volumes` itself is on no disk,
  and nothing can be made, removed or renamed there. What a window says of a
  volume, its title, why it cannot be opened, where it is, is in the SDK, so
  that the File Explorer and the panels for files say the same; and a question
  to a disk can be asked by a thread (`Asked`), which wakes the window when it
  has the answer.
* **USB devices for programs** (`duffos_sdk::usb`). A program that may use the
  device can take an interface of it for itself, up to eight at a time, and move
  bytes over it, up to a mebibyte with each call and for as long as it says.
  Not given out is what the system has a driver for, and by its kind every
  keyboard, mouse, disk, hub, sound device, network adapter and Bluetooth
  adapter; and nothing at all in safe mode. When the program ends or the device
  is pulled out, a call that waits is over at once and the interface goes back.
  Print is what uses it, for a printer on a cable.
* **Random numbers** come from one place, for the kernel and the programs
  alike (`kernel/src/random.rs`, `crates/random`). The start collects what
  nobody can know: the generator of the processor (RDSEED, or RDRAND), the
  one the firmware offers, the last bits of the moments at which things
  happen, and the seed the last run has left. Each is counted with what it is
  worth, and a source that repeats itself is worth nothing. With 256 bits
  the numbers are ready; the cipher ChaCha20 makes them, and gets a new
  key with every answer and new material every five minutes. A program that
  asks earlier waits, three seconds at most, and is told then that there are
  none: what could be guessed is never given out.
* **How things are to look**: a program asks once (`APPEARANCE`) and is told
  about every change by an event. The colours of `crates/gfx` are names of
  what a colour is for, and follow the theme by themselves. A program that
  asks about its window without having asked how things look was built
  before there were themes, and its window is kept light.
* **Languages.** A program writes its texts in English and marks those that
  are shown (`tr`, `tf!`, `t!` in `duffos_sdk::lang`). A text is looked up
  by its English words, in the file of the program below
  `/System/Languages`, in the one all programs share, or in the program's
  own folder if it was installed from a package, which brings its texts
  along. What is not found is shown in English.
* **Fetching from the web** (`duffos_sdk::web`, with the feature `web`) is code
  of the program and not of the kernel: `crates/fetch` speaks HTTP over the
  sockets, and the library `tls` (`crates/tls`) lays the encryption between the
  two. So a mistake in what reads the words of a stranger ends one program.
* **Notifications.** `notify::show` tells the user something, with a title,
  some sentences, how much it matters and a word that the program gets back
  when the user clicks on it. It can be taken back (`withdraw`). The name
  and the picture beside it are those of the program's file, not something
  the call can say. A program without a window can do it too; if it has said a
  word with it, a click starts it with that word, and otherwise the notification
  only goes away.
* **What a program writes** with `println!` goes to whoever started it,
  through a pipe of 16 KiB: the window of the prompt, or a file. Without
  a reader it is thrown away.
* **Files that stay open, and pipes.** A program has 64 handles, for files that it
  has opened, for the ends of pipes, and for what it reads and writes from its start. The
  permission is asked for when a file is opened, and what is open is right from then on:
  nobody can remove or replace it, or close its volume, and whoever tries is told which
  program has it. A pipe holds 64 KiB, which count for the program that has made it. One call
  (`POLL`) waits for pipes, connections, programs, windows and sounds together. Handles are given
  to another program only when it is started. However a program ends, all it had is closed.
* **Windows.** A program has a window from its start if its note asks for one,
  and can open more while it runs: eight at once, and all programs together 24
  besides their first ones. The first one is its main window, and the program
  ends with it. Another one is a window like all others, with its place on the
  taskbar and in Alt+Tab, or a tool, which stays in front of the main window
  and goes with it. One thread can wait for the events of all of them, in the
  order in which they happened, or each window has a thread of its own; and
  any thread can put a value among the events of a window. A program keeps a
  picture of the inside of each window in its own memory, draws into it with
  `crates/gfx`, the code the desktop draws with, and names the rectangle that
  changed; the kernel copies that rectangle into the window the desktop shows.
  No memory is shared. What happens to the window (keys, the mouse, a new
  size, focus, a menu choice, the request to close) reaches the program as
  events of six numbers each, one call at a time, with a time limit.

At boot the kernel tests all of this before any program from the volume runs:
a program of about two hundred instructions, kept inside the kernel and
wrapped as an executable file, is started six times through the same loader
(system calls, bad pointers, two copies at once, each with a second thread, a
write to kernel memory, an endless loop that is ended, the cost of a call),
and the page frames are counted before and after. At the end the CPU must have
left the page tables of the last program, whose memory is free by then. If the
test fails, user space stays closed and the log says why.
