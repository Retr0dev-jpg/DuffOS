# How programs run

**Code:** `kernel/src/user/`, `kernel/src/apps.rs`, `kernel/src/rights.rs`, `kernel/src/rights/`, `kernel/src/users.rs`, `kernel/src/password.rs`, `kernel/src/random.rs`, `kernel/src/arch/gate.rs`, `kernel/src/arch/speculation.rs`, `crates/abi/`, `crates/exe/`, `crates/guard/`, `crates/permits/`, `crates/random/`, `sdk/`

A program is a file that runs outside the kernel, in ring 3 and in an address space of its own. It reaches everything
else through system calls. This page is about the kernel's side of that. How one writes a program is in
[the SDK](../sdk/README.md), how threads work in [Tasks](tasks.md#threads-of-a-program).

## The file

A program is an ELF executable, linked to run at any address, for `x86_64-unknown-none`, or for
`x86_64-unknown-linux-musl` if it uses floating-point registers (nothing of Linux is in it). Its note says what the
system has to know without running it: `id`, name, version, the version of the system calls, the window, the picture,
the files it opens and [what it asks for](../sdk/permissions.md).

`crates/exe` reads the file. It refuses one whose parts overlap or lie outside the memory of a program, that wants
memory which is writable and executable at once, or that has no note.

* **Places.** The image, the memory a program asks for and its stack begin at random addresses at each start
  ([Memory layout](memory-layout.md)). The kernel itself is always where the firmware has put it.
* **Shared pages.** Code and constants are in memory once for all runs of the same file, compared to the last byte
  (`kernel/src/user/shared.rs`). Who shares pages can measure which of them the other one uses. So a program that is told
  secrets writes `share: "no"` into its note, as the PDF Viewer does.
* **Libraries.** A program can open a library by name and gets a table of functions. Only files in `/System/Libraries`
  are taken, because a library has the rights of the program it is in. There is one, `tls.dlib`, which
  `duffos_sdk::web` opens with the first `https://`.

## System calls

`int 0x80` is the only way in: the number in `rax`, up to six arguments in registers, the answer in `rax`. `syscall` and
`sysenter` are switched off.

* The numbers and what each call takes are in `crates/abi/src/call.rs`, in groups of sixteen. Each group is answered in
  a file of its own in `kernel/src/user/syscall/`. [Adding to the system](adding-to-the-system.md) says how you add one.
* A number the kernel does not know is an error code, and so is one that is planned and not built yet.
* A call about a window names it in the upper half of `rax`. Zero is the main window.
* **Pointers.** The kernel never uses an address of a program directly. It looks it up in the tables of the program and
  copies through its own map of memory (`kernel/src/user/access.rs`). A bad pointer is an error code.

Limits of one program: 32 threads, 8 windows, 64 handles (open files and ends of pipes), 8 sockets, 8 interfaces of USB
devices, 8 claimed parts of disks.

## The promise

**A program that ran on DuffOS 0.7 runs on every later one, as the file it is.** So:

* A number never gets a second meaning, and a structure that crosses the border never changes. A limit may be raised and
  is never lowered. What has to be different is a new call beside the old one.
* `crates/abi/src/contract.rs` says since which version of the contract each thing holds. `crates/abi/tests/frozen.rs`
  compares that with a text file for each version, which is never edited.
* The loader takes programs from `ABI_OLDEST` to `ABI_VERSION`. Both are 1 today. What came after version 1 stands under
  2. A program for a later version is refused with the reason, by the loader and by the Installer.
* Three programs of 0.6.0 lie in `tests/frozen/`, and the scenario `k-old-programs` starts them.

How things look, the words of the log and what the registry holds are not part of it.

## Errors and the end

* **A fault ends the program**, and nothing else: forbidden memory or instruction, division by zero, a full stack. The log
  has a `[ WARN ]` line with the reason, whoever started the program is told it, and the desktop shows a notice if it had
  a window.
* **Ending always works.** "End it" is a mark that is looked at on the way out of every system call and interrupt. So a
  program that never calls the kernel is gone within a tick of 10 ms. Every wait in a call has to end when it is set.
* The Task Manager asks a program to close and ends it after three seconds. At the shutdown it has ten.
* Whatever a program had open is closed by the kernel: files, pipes, connections, USB devices, claimed disks.

## Who may do what

`crates/guard/src/rules.rs` decides, without a disk or a screen, and is tested rule by rule. `kernel/src/rights.rs` asks
it, for every call that reaches a file or a key, starts a program or changes what is not the user's alone. A refusal has
a reason in words. There are three kinds of programs:

| Program | May do |
|---|---|
| Any other | what [its permissions](../guide/permissions.md) say, asked at every call |
| One of the system, in `/System/Apps` | everything with the files of the user; reads most others |
| One of the system, as administrator | also what concerns everybody: settings, users, disks, files of others |

**Without users every program of the system is of the third kind.** With users, an administrator gives his password in
the panel of the kernel, and the yes holds for that program until it ends.

* **Files** lie in zones; the table is at the head of `rules.rs`. Zone, permission and the owner of the file all have to
  say yes. What is judged is the file that a path leads to, not how it was typed. No program reads
  `/System/random seed` or `/System/network secret`.
* **Files that the user points at** are given to a program until it ends (`kernel/src/rights/files.rs`). The panel for
  *Open* and *Save as* belongs to the program Message, which tells only the kernel what was chosen.
* **A program that was started by another one** has no more than each of those that started it.
* **The answer of the user** is kept for the key of the maker and the `id` if the package was signed, else for the sum of
  the file (`crates/permits/src/identity.rs`).
* **Users.** `/Home` and `/System/Recycle` stand for the folders of who is signed in; the kernel puts them in where a path
  comes from a program. Signing out ends all programs of the session.
* **Passwords** are typed into a panel of the kernel that no program can see or cover. What is kept is made with Argon2id:
  19 MiB and two rounds, or less memory and more rounds on a small computer. The password and the memory it was worked
  through in are wiped.

## Direct access to devices

* **Disks as such** (`duffos_sdk::disk`) are for programs of the system, as administrator. Reading is free; for writing
  a program claims a part first. A claim is refused if an open volume or another program has the place.
* **USB devices** that no driver uses (`duffos_sdk::usb`) take the permission `printer`, `camera` or `usb`. Keyboards,
  mice, disks, hubs, and adapters for sound, network and Bluetooth are never given out, and nothing is in safe mode.

## Random numbers

Kernel and programs have one source (`kernel/src/random.rs`): the generators of processor and firmware, the last bits of
the moments at which things happen, and a seed from the last run. It gives out numbers once it has 256 bits that nobody
can know. A program that asks earlier waits three seconds at most and then gets an error, never a weak number.

## Processors that guess

A processor works ahead before it knows whether it may, and what it read on the way can be found out by measuring time
(Meltdown, Spectre and others). `crates/kcore/src/speculation.rs` decides what each processor needs:

* What it learned about branches in a program is not used in the kernel, and forgotten before another program runs.
* `speculation::barrier()` stands between the check of a number that comes from a program and its use as a place in
  memory. **Put it into new code that does this.**
* On processors that are open to Meltdown, mostly Intel's from before 2019, a program runs with page tables that do not
  have the kernel, but for the few pages that lead into it.

There are two ways into the kernel: the short one, and the careful one (`kernel/src/arch/gate.rs`) for a processor that
has to change page tables, set IBRS or empty its buffers on the way. The first processor decides for all. One that needs
more than the first is not used.

**This does not make DuffOS safe against such attacks, and it was tried on emulated processors only.** The log says at
every start what this processor has got and what stays open.

## The test at the start

Before any program runs, the kernel starts a small one of its own six times (`kernel/src/user/selftest.rs`): system calls,
bad pointers, two copies at once, a write to kernel memory, an endless loop. It counts the free memory before and after.
If the test fails, no program is started and the log says why.
