# DuffOS phase 4 plan: programs outside the kernel

Written on 2026-12-07, after phase 3 (version 0.3.0, commit `4d06b49`, tag
`v0.3.0`). This file is the plan; `PROGRESS.md` is the working log that
follows it. Where a decision here turns out to be wrong, change it here, say
why in `PROGRESS.md`, and note it in the README.

## What was asked

The user wants to start dividing the programs from the kernel (request of
2026-12-07, in Italian). In short:

- a user space and a kernel space;
- a registry of the system, where keys and values are stored;
- a place for the programs, "so that we always know where they are";
- a way to build and to distribute them, with an installer;
- file extensions that are quick to recognise and that also tell the system
  what a file is.

Instructions given with it:

- the programs are developed in the folder `DuffOS Apps`, next to this one
  (`../DuffOS Apps`, empty on 2026-12-07, not a git repository);
- work through the whole plan without stopping to ask;
- test at the end of every milestone.

## Rules that still hold

From the task document of phase 2, unchanged:

- Rust only, no C, assembly only where truly necessary.
- x86_64; it must work in VMware and stay compatible with the goal of
  running on real hardware later.
- Everything in English: code, comments, documents, commit messages and all
  text the system shows. No translation system. **Changed for phase 7, by
  the user's own list:** code, comments, documents, commit messages and the
  log stay English; what a user reads will exist in English and Italian,
  and the keyboard will have a choice of layouts. English and the US layout
  stay the default. See "Rules that still hold" in `PLAN-PHASE-7.md`.
- Every new part of the system appears in the boot and shutdown logs, in the
  same fully traced style as today.
- Plan the work in steps, and test each step by actually running the system
  before moving on. Do not claim something works unless it was run.
- Keep `PROGRESS.md` up to date (what is done, how it was tested, what is
  missing), so the work can resume if context is lost.
- Where something is ambiguous, choose the simplest option that matches what
  was described and note it in the README instead of stopping to ask.
- At the end, update the README, with pictures.
- Look and feel: modern, clean, calm, light colours, one style everywhere,
  feedback on hover and selection, no flicker, no lag, original icons.
- Integer arithmetic only, in the kernel and in the programs.

About the machine and the repository:

- No commit, no push and no tag unless the user says so. The repository
  `Retr0dev-jpg/DuffOS` is public: everything pushed can be read by anyone.
- Nothing is downloaded or installed on this machine without the user's yes
  (see "Open points").
- Never two `cargo` or `cargo xtask` commands at once; no edits to kernel
  sources or to `rootfs/` while a scenario run is in progress.

## Starting point (read in the code on 2026-12-07)

- **Programs are kernel code.** `kernel/src/notepad.rs`, `explorer.rs`,
  `shell.rs`, `settings_app.rs` and `task_manager.rs` (about 4,900 lines)
  are started by `kernel/src/apps.rs` as kernel tasks, chosen by the enum
  `Kind`. They call `crate::gui::*` and `crate::fs` directly. Part of their
  logic is already in crates of its own that are tested on the build
  machine: `crates/text`, `crates/explorer`, `crates/shell`.
- **The toolkit is kernel code.** `kernel/src/gui/`: `canvas.rs`,
  `painter.rs`, `font.rs`, `theme.rs`, `icons.rs` (drawing), `widgets.rs`,
  `menu.rs`, `terminal.rs` (controls), and `desktop.rs`, `window.rs`,
  `preview.rs` (the desktop, the windows with their surface and their queue
  of events, the taskbar's panel).
- **Memory.** `kernel/src/mm/paging.rs`: the kernel has page tables of its
  own. All physical memory is mapped at its own address in the lower half;
  the heap is at `0xFFFF_8000_0000_0000`, the task stacks at
  `0xFFFF_9000_0000_0000`. No entry carries the user bit. The code works
  with 4 and with 5 levels. `mm/phys.rs` gives and takes back frames.
- **Processor.** `kernel/src/arch/gdt.rs`: null, kernel code, kernel data
  and a task state segment whose stacks for a change of privilege are
  unused. `arch/interrupts.rs`: 256 entry stubs that save every general
  register into an `InterruptFrame`, and handlers registered by vector.
- **Tasks.** `kernel/src/task.rs`: threads of the kernel, round robin, 100
  ticks a second, one processor, `MAX_TASKS = 24`. A task switch saves the
  registers the calling convention makes the callee keep. `kill` is refused
  while the task holds a `Mutex`.
- **Files.** `kernel/src/fs.rs`: calls by path (`list`, `metadata`, `info`,
  `read_at`, `write`, `create_dir`, `remove`, `rename`) on the project's
  own FAT32 with long names.
- **Settings.** `kernel/src/settings.rs` and `crates/kcore/src/settings.rs`
  keep five values in `/System/settings.txt`. The size of the screen is
  read from that file at boot through the firmware's file system, before
  the kernel has one (`kernel/src/boot/mod.rs`).
- **Tests.** 291 tests on the build machine, 82 scenarios in QEMU (about 26
  minutes for all of them).
- **Rust.** The installed targets are `x86_64-pc-windows-msvc` and
  `x86_64-unknown-uefi`. `x86_64-unknown-none` was not installed on that
  day; it is now (see "Open points").

## Decisions

Who decided what, so that nothing here is taken for more than it is.

| Decision | Whose |
|---|---|
| Programs are developed in `DuffOS Apps` | the user |
| Tests at the end of every milestone | the user |
| The order of the milestones below | proposed by Claude; the user said to work through "this whole plan" |
| The five programs of the system leave the kernel too | proposed, same |
| Registry as readable text, one file per branch, under `/System/Registry` | proposed, same |
| `/System`, `/Apps`, `/Home` | proposed, same |
| `.app` for a program, `.duff` for a package; the system believes the content of a file, not its name | proposed, same; the user did not answer the question about the two names |
| One Installer for all packages, a program of the system | proposed, same |
| Programs are linked statically; the executable is ELF | proposed, same |
| Everything under "How" in the milestones | Claude's, written before the work started: change it where the code shows a simpler way, and say so |

## Where things live

```
DuffOS/                  this repository: the system
  kernel/                the kernel, the desktop, the window manager
  crates/abi (new)       the contract between kernel and programs: numbers
                         of the system calls, their structures, error
                         codes, the note inside an executable. One source
                         for both sides.
  crates/... (new)       what both sides draw with (canvas, painter, font,
                         theme, icons), the registry's logic, the format of
                         a package: each testable on the build machine
  sdk/ (new)             what a program is built against: entry point,
                         memory, the system calls as Rust functions, the
                         controls (today's widgets)
  tests/scenarios/       all scenarios, also those that drive the programs

DuffOS Apps/             the programs (a Cargo workspace of its own)
  hello/, faults/        test programs of milestone 1
  notepad/, ...          the five programs of the system (milestone 3)
  installer/, clock/     milestone 5
  README.md              how to build, pack and start a new program
```

The SDK is in the system's repository because it is one half of every
system call and must change together with the other half. A program names
it by path (`../../DuffOS/sdk`).

Every command that builds an image (`cargo xtask build`, `script`, `test`,
`vmware`, `dist`) also builds the programs and puts them on the volume. It
finds them in the folder next to this one; a variable of the environment or
an option names another place. Where the folder is missing it says so and
stops. Kernel features that scenarios turn on (`test-mirror`, `crash-test`)
must reach the programs' build as well.

On the volume:

| Folder | Holds | Written by |
|---|---|---|
| `/System` | the registry, `/System/Apps/<Name>.app` for the programs of the system | programs of the system only |
| `/Apps` | one folder for each installed program | the Installer only |
| `/Home` | the user's files | the user and every program |

A program's rights follow from where it was started: one from
`/System/Apps` is a program of the system and may do what the others may
not (write under `/System` and `/Apps`, change the system's branch of the
registry, end other programs, turn the machine off). This is the whole
permission model of this phase.

## Milestone 1: user space

**Goal.** A program built in `DuffOS Apps` runs in ring 3 in an address
space of its own, and whatever it does wrong ends that program and nothing
else.

**How.**

1. *Address spaces.* One top-level page table for each program. It shares
   every entry of the kernel and has a region of its own that the map of
   physical memory can never reach (a fixed range of top-level entries,
   which the kernel refuses to use for anything else). The kernel is not
   moved. Watch for: kernel mappings made later (heap growth, new stacks,
   device memory) must be seen in every address space, so the top-level
   entries they need must exist before the first program does, or be
   carried over; 5-level paging adds a level to all of this; the user bit
   must be set on every level of a user mapping and on no level of a
   kernel one.
2. *Ring 3.* User code and user data segments in the GDT, laid out so that
   `syscall`/`sysret` could be added later without moving a selector
   (kernel code, kernel data, user data, user code). The task state
   segment gets the kernel stack of the current task at every task switch.
   A program is a kernel task that owns an address space: an interrupt
   from ring 3 lands on that task's kernel stack, the existing stub saves
   every register there, and the existing task switch goes on working
   unchanged.
3. *System calls.* First choice: a software interrupt through a gate that
   ring 3 may use. The 256 stubs already save all registers and already
   return with `iretq`, so the kernel side needs no new assembly, and
   there is one way into the kernel instead of two. Measure what one call
   costs and write it down. Every pointer and length a program passes is
   checked against its own address space before the kernel touches it;
   text is a pointer and a length, checked to be UTF-8. An unknown number
   is an error, not a fault.
4. *The executable.* ELF64 for `x86_64-unknown-none` (the target the user
   allowed, see "Open points"), linked at a fixed address inside the user
   region, without floating-point or vector instructions. A note inside it
   says that it is a DuffOS program: name, version, version of the
   contract. The reader of the format is a crate tested on the build
   machine with damaged files (cut short, sizes that lie, segments that
   overlap or lie outside the user region, writable and executable at
   once).
5. *Loader.* Reads the file, checks it, maps its segments with their own
   rights (code is not writable, data and stack are not executable), a
   stack below an unmapped page, memory on request up to a limit for each
   program. Everything a program owned goes back when it ends: after many
   starts the count of free frames is what it was.
6. *Faults.* An exception that comes from ring 3 ends the program with a
   line in the log that says what it did (which address, which
   instruction); one that comes from ring 0 is the panic screen as before.
   Vector and floating-point instructions trap instead of spoiling another
   program's registers.
7. *Ending.* A program is ended at the border between user and kernel, so
   it never holds a lock of the kernel at that moment; a program blocked
   in a call is woken to be ended. The refusal "it holds a lock" can no
   longer happen for a program.
8. *First calls.* End, write to the output, time, sleep, give the
   processor up, ask for and give back memory, the calls on files that
   `fs.rs` already has, start a program and wait for it. The Command
   Prompt (still in the kernel here) starts a `.app` by its path, shows
   its output and can end it with Ctrl+C.
9. *Logs.* Lines at boot for the user segments, the gate, the loader, and
   a self-test in the style of the existing ones; lines when a program
   starts, ends and is ended; a line at shutdown.

**Done when** (each of these run, in scenarios named `p4-*`):

- `hello.app`, written in Rust against the SDK, prints from ring 3, reads
  a file named as its argument, and ends with its code;
- two copies at once keep different values at the same address;
- `faults.app` is contained in every one of its modes: reading and writing
  kernel memory, jumping into the kernel, a null pointer, division by
  zero, a privileged instruction, a stack that overflows, a vector
  instruction, an endless loop (ended from outside), a request for too
  much memory (refused), a bad pointer and an unknown number given to a
  system call. After each the desktop still answers;
- a damaged `.app` and a text file renamed to `.app` are refused, with the
  reason in the log;
- starting and ending a program fifty times leaves no frame behind;
- the Task Manager lists the programs;
- in VMware, by keyboard: `hello.app`, one fault, the log.

## Milestone 2: registry

**Goal.** One service for all settings of the system and of the programs,
which grows out of today's settings service.

**How.**

- Keys are paths (`system/display/screen size`, `apps/<program>/...`);
  values are text, numbers, yes or no, lists.
- Stored as text a person can read and repair in Notepad, one file for
  each branch: `/System/Registry/system.txt`, `types.txt`,
  `apps/<program>.txt`. Lines that say nothing are passed over and
  counted, as today.
- The size of the screen must stay readable at boot through the firmware's
  file system, before the kernel has one.
- A change never leaves half a file: write beside, then replace; what a
  power cut left behind is cleared at boot, with a line in the log.
- `/System/settings.txt` of version 0.3.0 is taken over once, with a line
  in the log.
- Calls: read, write, remove, list, and "tell me when something under this
  key changes" (the desktop changes colour without asking again).
- A program writes only under its own branch; the system's branch is for
  programs of the system.
- A command in the Command Prompt to look at and to change keys.
- Lines at boot (branches and values found) and at shutdown (changes since
  boot).

**Done when:** the logic is tested on the build machine (parsing, writing
back, damaged files); Settings and the desktop use the registry; the
scenarios of phase 3 about settings pass, changed only where a path
changed; new scenarios cover reading and writing from the prompt, a restart
in between, a damaged file, the takeover of the old file, and a change that
the desktop follows at once.

This milestone does not need user space. If the Rust target of milestone 1
may not be installed yet when the first program has to be built, do this
milestone first and come back.

## Milestone 3: windows for programs, and the five programs leave the kernel

**Goal.** No program is kernel code any more.

**How.**

- The drawing code that the desktop and the programs both need (canvas,
  painter, font, theme, icons) becomes a crate of its own; the controls
  (`widgets.rs`, the terminal) go into the SDK.
- Calls for windows: open and close, title, unsaved mark, pointer shape,
  the next event (waiting, with a time limit), a menu, the questions at
  closing, the clipboard, the list of tasks and programs, ending a
  program, the screen sizes, restart and shutdown (the last four for
  programs of the system).
- First choice for drawing: the program paints into memory of its own and
  hands a rectangle over; the kernel copies that rectangle into the
  window's surface under the window's lock. The surface stays the
  kernel's, so the taskbar's panel of pictures works as it does, nothing
  half painted is ever shown, and no memory is shared. Measure it; share
  memory only if the copy can be felt.
- The lines that scenarios wait for (`notepad|`, `explorer|`, `shell|`,
  `settings|`) come from the programs through a call that only test
  builds have. Keep their text where the behaviour is the same: the 82
  scenarios are the net under this whole milestone.
- One program at a time, each followed by its own scenarios before the
  next: Notepad, Command Prompt, File Explorer, Settings, Task Manager.
  Programs in the kernel and programs in ring 3 run side by side until the
  last one has moved. Then `apps.rs` starts files, not variants of an
  enum, and the kernel no longer depends on `crates/text`,
  `crates/explorer` and `crates/shell` (they belong with their programs).
- Every program carries the font and the controls inside it. Write down
  the size of each `.app` and the time from a click to its window; do
  something about it only if it is slow.
- What stays in the kernel in this phase: the desktop, the taskbar, the
  Menu, the frames of the windows, the panel of pictures.
- When a program is ended because of a fault, its window goes and the
  desktop says so in a small notice.
- The Task Manager shows the memory of each program.

**Done when:** all scenarios pass with the five programs in ring 3;
"End task" on a program that does not answer works at once; a program that
faults (a command of test builds) takes only its own window with it, in
QEMU and in VMware; the five files are gone from `kernel/src/`; typing,
scrolling and dragging windows are as quick as before, with numbers in
`PROGRESS.md`.

## Milestone 4: `/Apps`, kinds of files, "Open with"

**Goal.** The system knows what every file is and which program opens it,
from the registry and from the file itself.

**How.**

- A program has an identity (a name that is unique, the name shown, a
  version) and carries its icon inside its file, so that a lone `.app`
  shows what it is in the File Explorer, on the taskbar and in the Menu.
  The programs of the system keep the icons they have.
- The registry's `types` branch: extension, kind (with the name shown and
  the icon), the program that opens it, the other programs that can.
- The system's own kinds are known by their content: an `.app` is ELF with
  the DuffOS note, a `.duff` starts with its signature. Where name and
  content disagree, the file is not opened and the message names both.
- File Explorer: a double click asks the registry; "Open with"; the kind
  in its own column; a double click on an `.app` starts it.
- The Menu lists the programs from the registry: those of the system and
  those installed.

**Done when:** scenarios show a `.txt` opened by the program the registry
names, the default changed with "Open with", an `.app` in `/Home` started
by double click, a text file renamed to `.app` refused with the message,
an unknown extension offered "Open with", and the Menu filled from the
registry.

## Milestone 5: package, Installer, uninstalling, tools

**Goal.** A program built in `DuffOS Apps` becomes one file, and a double
click on that file installs it.

**How.**

- The `.duff` format: a signature and a version of the format, a manifest
  as text (identity, version, publisher, version of the contract, the
  kinds of file it opens), then the files, each with its length and its
  SHA-256. Not compressed. Its reader and writer are one crate, tested on
  the build machine and used by the build tool and by the Installer.
- A package is checked whole before anything is written: sums, sizes
  against the free space, names (no `..`, no absolute path, nothing the
  file system would refuse).
- The sums guard against damage, not against a forged package: packages
  are not signed. The Installer and the README say so.
- The Installer is a program of the system, opened by a double click on a
  `.duff`. It shows what the package is and installs into `/Apps/<Name>/`
  by way of a folder beside it that is renamed at the end; a folder left
  half done is removed at boot. It writes the registry and a line in the
  log. A newer version replaces an older one after a question.
- Settings gets a page "Apps": what is installed, its version and size,
  and "Uninstall", which removes the folder and the program's branch of
  the registry and gives its kinds of file back.
- Tools in `DuffOS Apps`: one command builds all programs, one packs a
  program, one makes a new program from a template; its README explains
  them, and how a package reaches a machine (there is no network).
- `clock`: a small program that is not part of the system, to be packed,
  installed, started and removed.
- At the end: README with pictures, `TESTING.md`, `PROGRESS.md`, the texts
  on the volume and in `packaging/`, and the version raised to 0.4.0 (no
  tag: that is the user's).

**Done when:** scenarios install `clock` by double click, find it in the
Menu, start it, install a newer version over it, uninstall it and find the
registry clean; a package with a wrong sum, one with `..` in a name and one
larger than the free space are refused before anything is written; an
installation cut off by a restart leaves nothing behind.

## At the end of every milestone

1. `cargo test` in both folders.
2. Clippy the three ways the CI runs it (`.github/workflows/ci.yml`), and
   on the programs.
3. All scenarios (`cargo xtask test`), in the background; the time it took
   goes into `PROGRESS.md` beside the 26 minutes of phase 3.
4. In VMware, by keyboard: what the milestone added.
5. `PROGRESS.md`: what was done, how each thing was tested, what is
   missing, what was not run.

Within a milestone, run only what the step touches. A milestone is not
left with a failing scenario.

## Open points for the user

None of these stops the work today.

- **The Rust target `x86_64-unknown-none`: answered.** Asked on
  2026-12-07; the user said yes the same day ("Sì, installalo"). The
  target is installed and named in `rust-toolchain.toml`. The executable
  is ELF, as milestone 1 says; the way round through a PE file for the
  UEFI target is off the table, and the milestones go in their order,
  1 to 5. The yes is for this one target: anything else that would be
  downloaded or installed is asked for again.
- **The CI.** Once the kernel is built with the programs, the workflows on
  GitHub need `DuffOS Apps` too, and it is in no repository. How they get
  it (a second repository, or the programs inside this one) is the user's
  to decide before the phase is pushed. They need the second Rust target
  as well: `ci.yml` installs the toolchain with `--target
  x86_64-unknown-uefi` in two places. Until the phase is pushed a change
  to the workflows cannot be tried, so none is made, and the checks are
  the ones run on this machine; say so wherever results are reported.
- **Commits.** None unless the user asks, in either folder.

## Not in this phase

Libraries shared between programs; several users; permissions beyond "a
program of the system or not"; signed packages; a network or a store;
several threads in one program; the desktop outside the kernel; drivers
outside the kernel; several processors; floating point in programs.
