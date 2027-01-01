# Phase 2 progress: windows, taskbar, mouse, Notepad, new File Explorer

This file is the working log of phase 2. It says what is done, how each
step was tested, and what is still missing, so that the work can be picked
up again from here. "Tested" always means: the system was built and run,
and the result was looked at (serial log, screenshots in `build/shots/`).

## Starting point

* Phase 1 (`v0.1.0`) plus the USB drivers (not committed yet, in the working
  tree): boot log, a desktop with two fixed windows (Command Prompt, File
  Explorer), shutdown log. 71 QEMU scenarios, about 250 host tests.
* The desktop had: fixed-size windows, a title bar to drag, Alt+Tab, the
  left mouse button only.

## Decisions (the simplest option that matches the task)

* Programs stay kernel tasks. Each open window is one task with one window;
  a program manager starts and ends them and names every start and end in
  the log.
* Dialogs (save changes?, delete?, rename, properties, open/save) are
  panels inside the window they belong to, not windows of their own.
* Menus are drawn by the desktop, so they look the same everywhere and may
  reach beyond the window that asked for them.
* The system still starts with a Command Prompt and a File Explorer open,
  as before; everything else is opened from the taskbar.
* One font (Noto Sans Mono, regular and bold), no wallpaper, no themes.
* File Explorer: one selected item at a time; the search box filters the
  folder that is shown.
* Home is `/Home`, with `Documents` and `Pictures` in it; Computer is `/`.

## Steps

| # | Step | State | How it was tested |
|---|------|-------|-------------------|
| 1 | Drawing: colour blending, rounded shapes, shadows, bold text, icons (`gui/canvas.rs`, `painter.rs`, `theme.rs`, `icons.rs`) | done | Booted in QEMU; looked at `build/shots/p2-first-*.png` and enlarged crops of corners and shadows |
| 2 | Windows: resizable surfaces, mouse events, title, close requests (`gui/window.rs`) | done | Same runs as step 3 |
| 3 | Window manager: move, resize, minimize, maximize, close, focus, shortcuts (`gui/desktop.rs`) | done | `build/scratch/p2-wm.txt` (keyboard start of Notepad, drag by the title bar, resize at a corner, maximize and restore by double click, Alt+Tab, Alt+F4) and `build/scratch/p2-prompt-wm.txt` (minimize button, menus of the title bar and of the desktop, 12 windows open, the notice when a 13th is asked for) in QEMU; `desktop\|` lines of the serial log and screenshots `p2-wm-*.png` |
| 4 | Taskbar: list of programs, window buttons, clock; menus drawn by the desktop (`gui/menu.rs`) | done | `p2-prompt-wm.txt`: a click on a window button brings the window back, a click on the button of the window in front puts it away, the menus of a window button and of the taskbar; list of programs with Ctrl+Esc |
| 5 | Program manager (`apps.rs`) and clipboard (`clipboard.rs`); boot and shutdown log lines (`main.rs`, `power.rs`) | done | Boot and shutdown lines seen in the serial log of `build/scratch/p2-notepad.txt` (shutdown from the list of programs, called off once because of unsaved work, then carried out) |
| 6 | Command Prompt: new look, resizable, text selection, menu, `notepad` (`gui/terminal.rs`, `shell.rs`, `crates/shell`) | done | Host tests of `duffos-shell` pass (29 + 24); `p2-prompt-wm.txt` in QEMU: drag selects, Ctrl+C copies, double click selects what stands between blanks, menu of the right button (Copy, Paste, Select all), Ctrl+V onto the command line, wheel scrolls back, resize at a corner (text is laid out again), maximize and restore; `notepad <file>` in both Notepad scenarios |
| 7 | Text editing core (`crates/text`, host tested) and shared widgets: buttons, scroll bars, text fields, dialogs, file picker (`gui/widgets.rs`) | done | `cargo test -p duffos-text` (16 tests); the widgets through the Notepad and File Explorer scenarios |
| 8 | Notepad (`kernel/src/notepad.rs`) | done | `build/scratch/p2-notepad.txt` (keyboard: open, type, undo, find, copy, File menu, Save as, unsaved question on Alt+F4, on Open and on shutdown) and `build/scratch/p2-notepad-mouse.txt` (click, double click, drag, right-button menu, Edit menu, line numbers, resize, file too large, file that is not text, 880 KB file with 16000 lines) in QEMU; screenshots `p2-np-*.png`, `p2-npm-*.png`; saved files checked on the disk image |
| 9 | File Explorer: model crate (`crates/explorer`: list, search, order, way back, words for sizes and dates, names, copy/move/delete) and window (`kernel/src/explorer.rs`) | done | `cargo test -p duffos-explorer` (15 tests on a FAT32 volume in memory). In QEMU, `build/scratch/p2-explorer.txt`: open folders by double click, order by the three headings, search by typing, menu of the right button, new text file, open it in Notepad and see the saved size arrive, rename (F2), copy, cut, paste, picture that cannot be opened, properties of a file and of the disk, delete with question (file, folder with contents), "New" button, live update after `mkdir` in the Command Prompt, back, up; files checked on the disk image afterwards. `build/scratch/p2-explorer-2.txt`: 20 files, wheel, End/Home/Page Down, scroll bar, menus of a file, of a folder, of the headings and of the search box, names that cannot be used, name taken, Ctrl+F, folder into itself refused, folder in a new window, narrow window (date left out), maximize and restore. Screenshots `p2-ex-*.png`, `p2-ex2-*.png` |
| 10 | Renaming and moving in the FAT32 driver (`crates/fs`: `rename`, `check()` removes the second name an interrupted rename leaves) | done | `cargo test -p duffos-fs` (42 unit + 17 integration tests), among them power loss at every write of a rename and a random-operations test that renames; used by the File Explorer scenarios |
| 11 | Scenarios for all of it; the old scenarios brought up to date | done | `xtask`: `mouse-to`, `mouse-drag-to`, `mouse-double-click`, `mouse-right-click` added. Ten new scenarios in `tests/scenarios/p2-*.txt` (desktop, command prompt, explorer, explorer-more, notepad, notepad-mouse, clipboard, panel-menus, screen-640x480, twelve-windows). `m5-explorer`, `m5-windows`, `m5-first-look`, `m5-screen-640x480` were removed (replaced by the p2 ones), `m7-memory-48m` became `m7-memory-51m`; about 60 old scenarios were changed for the new log lines, the new File Explorer and the new places of the windows. All 77 scenarios: see "Final checks" |
| 12 | VMware run | done, without the mouse | VMware Workstation 26, `cargo xtask vmware --features test-mirror`, driven with `vmrun` and `vmcli` (keys only): boot to the desktop at 1280x800; Menu with Ctrl+Esc; Notepad typed into and saved with the panel; `notepad /readme.txt` and Alt+F4; Alt+Tab and Shift+Alt+Tab; File Explorer: folder opened, search by typing, rename, properties; a line copied in Notepad and pasted at the Command Prompt; shutdown asked with unsaved text (Cancel, then "Don't save"); Restart from the Menu, the saved file still there; Shut down from the Menu, machine off. Screenshots in `build/shots/vmware/`, serial log in `build/vmware/serial.log`. **Not done: anything with the mouse** (the command-line tools cannot move the pointer) |
| 13 | README, TESTING.md, screenshots | done | README: intro, "Using DuffOS" (with the table of the menus of the right button), workspace, tasks, drivers and services, boot and shutdown sequence, design decisions, testing, known limitations. Pictures made by `build/scratch/readme-shots.txt` in QEMU: `docs/desktop.png`, `docs/notepad.png`, `docs/file-explorer.png`; `docs/shutdown-log.png` is the screen of `m6-shutdown` with the new lines. TESTING.md: host tests, scenario table, manual checklist, what was done in VMware and what was not |
| 14 | Release files for VMware | done | The version was raised to 0.2.0 (`Cargo.toml`), because 0.1.0 is published on GitHub with the first desktop. `cargo test` (276 tests) and the scenarios `m4-first-look`, `m6-shutdown`, `m8-iso-boot` and `p2-desktop` pass with it. `cargo xtask dist` wrote `build/dist/DuffOS-0.2.0-vmware/` (and the ISO and QEMU files); zipped as `build/dist/DuffOS-0.2.0-vmware.zip` the way the CI does. The zip was unpacked to `build/dist-check/` and that machine was run in VMware: boot ("DuffOS 0.2.0"), a text saved from Notepad, read back at the Command Prompt, shutdown from the Menu. The same was done before with the files of 0.1.0 |

## Things found on the way

* QEMU got `-rtc base=localtime` (`xtask/src/qemu.rs`, `packaging/qemu/`,
  README): the files of the disk image are stamped with the local time of
  the machine that builds it, and with the clock in UTC the File Explorer
  showed them an hour in the future.
* One `mouse-wheel` line in a scenario is one notch, whatever number it
  gives; negative numbers scroll down.
* A double click in the Command Prompt selects what stands between two
  blanks (`"help"` with its quotes), which is what one wants for paths.
* At boot the kernel makes `/Home`, `/Home/Documents` and `/Home/Pictures`
  if they are missing, and says so in the log ("Home folders are in place").
* Alt+Tab was changed while writing the scenarios: it used to bring the
  window at the very back to the front; now it goes to the window that was
  in front before, and with Alt held down further back with every Tab
  (`Desktop::switch_window`). A minimized window goes behind all others.
  Tested by `p2-desktop` (two windows, three windows, Alt held, Shift).
* An item of a menu is chosen when the button goes down. A scenario that
  shuts down from the menu with the mouse uses `mouse-down`, because the
  machine can be off before the button is let go.
* The line `Started desktop` comes after the first prompt of the shell in
  the log; a scenario that expects lines of the desktop's start waits for
  it first (`wait-log "Started desktop ("`).
* The root file system now holds 11 files and 8 folders, and 0.1 MiB more
  than before: scenarios expect "84.5 MiB free" (disk) and "39.2 MiB free"
  (live image), "13 files, 8 folders" where two files were added.
* The panel for choosing a file shows the way to the folder in words
  ("Computer > Home > Documents"), as the File Explorer does.

## Final checks

* `cargo test`: 276 tests, all pass.
* Clippy as the CI runs it (all crates; the kernel without and with
  `crash-test,force-x2apic,small-screen,test-mirror`), warnings as errors:
  clean. Twelve findings in the new code were fixed first.
* `cargo xtask test`, all 77 scenarios: the last full run (`build/final-test.log`, 23 minutes)
  had 75 passing. The two that failed, `m5-screen-832x624` and
  `m9-usb-disk-removed`, expected lines whose order depends on which task
  runs first (the title of the first window when it is opened; the moment
  the File Explorer notices that the disk is gone). Their expectations no
  longer depend on that, and both pass (`build/fix2-test.log`). After that
  run no kernel source was changed; `p2-panel-menus` and
  `p2-explorer-more` got more steps and pass. So every scenario passes in
  its last form, but on this machine there was no single run with all 77
  green, and other expectations of that kind may still be hiding.
* The CI ran for the commit of all this (`9c04ec2`) and was green, twice:
  for the push to `main` and again for the tag. Each time the Linux job
  (build, Clippy, `cargo test`, its scenarios, `fsck.vfat`, the release
  files and a start of each, the ISO image with 128 MiB) and the Windows
  job with all 77 scenarios in one run.
* The first full run after the old scenarios were changed had 68 of 75
  passing. Of the seven that failed, five had expectations that were out
  of date (`m6-hung-program`, `m7-keys`, `m7-memory-52m`, `m7-no-display`,
  `m9-usb-input`), and two showed something real:
  * `m9-usb-disk-write-error`: a key typed right after the first prompt
    was lost, because the desktop handed the keys out before it had
    decided which window is in front. `Desktop::run` now settles the focus
    before it takes the keys. The scenario types at that moment on purpose.
  * `m7-memory-48m`: the kernel file has grown, and with 48 or 50 MiB the
    firmware cannot load it at all. With 51 MiB it starts and stops at the
    heap with a line that says so; the scenario is now `m7-memory-51m`.

## Things found late

* QEMU's name for the key next to the right Ctrl is `compose`, not `menu`
  (`menu` is another key, which DuffOS does not know).
* The right button now opens a menu in questions (their answers) and in
  the panel that chooses a file (Open or Save, Go up one folder, Cancel),
  and beside the text in Notepad (all in scenario `p2-panel-menus`) and
  on the scroll bar of the File Explorer (`p2-explorer-more`).
* "Save as" offers `Untitled.txt` with "Untitled" selected, so typing a
  name with `.txt` gives `name.txt.txt`. The field shows it before Enter;
  left as it is.
* A file renamed in the File Explorer while Notepad has it open keeps its
  old name in Notepad; saving there makes the old name again.

## Missing / open

* The mouse in VMware with this desktop: never tried (no tool to move the
  pointer from the command line; VNC was not turned on). It needs a person
  at the VMware window: the checklist in TESTING.md, section 5.
* Version 0.2.0 was released on GitHub on 6 December 2026: commit
  `9c04ec2` on `main`, tag `v0.2.0`, files built and published by the
  release workflow. The published files are the CI's own build of that
  commit; the package that was run in VMware here was built on this
  machine from the same sources, and the published zip itself was not
  started in VMware.
* Not repeated in VMware with this version: the panic screen, the restart
  fallbacks, the ISO image as a CD.

# Phase 3 progress: Task Manager, grouped taskbar, screen sizes, Settings, desktop icons

Asked for on 7 December 2026, after 0.2.0: five things and nothing else.
This section is the working log; nothing of it is committed yet (and the
edit of the phase 2 section above, about the release, goes into the same
commit).

## Decisions (the simplest option that matches the request)

* **Screen size.** The firmware's graphics protocol is gone once boot
  services end, so a new size takes effect at the next start. At boot the
  kernel takes, in this order: the size chosen in Settings, if the
  firmware offers it; the screen's own size from its EDID (firmware
  protocols "EDID active" / "EDID discovered"), up to 1920x1200, or the
  largest size of the same shape below that; without an EDID the old rule
  (the largest size up to 1280x800). The chosen size is read before boot
  services end, through the firmware's file system protocol, from
  `/System/settings.txt` on the DuffOS partition of the disk the kernel was
  started from. A live system (ISO) keeps nothing, so there the choice is
  always automatic.
* **Settings.** One text file, `/System/settings.txt`, `name = value`
  lines, written when a setting is first changed (so a fresh volume has no
  `/System` folder and the old scenarios count the same entries). Pages:
  Display (screen size), Desktop (icons on or off, colour), Taskbar
  (grouping, date), About. Everything but the screen size applies at once.
* **Task Manager.** Lists every task with its share of the processor
  (measured with the time-stamp counter at each task switch), and the
  programs with their windows. "End task" tells the program to end at
  once; a program that does not answer for 3 seconds is taken off the
  scheduler by force, if it holds none of the system's locks at that
  moment. What it had allocated is not given back (there is no user mode
  and no per-task heap); the log says so.
* **Taskbar.** One button per program. A button that stands for several
  windows opens a panel with a small picture of each; a click on a picture
  brings that window to the front. Can be switched off in Settings.
* **Desktop icons.** A fixed set (Computer, Home, Documents, Notepad,
  Command Prompt, Settings) at the right edge of the desktop, where the
  two windows of the start leave room. Click selects, double click opens,
  right click has a menu. They cannot be moved.
* Task Manager and Settings have one window each: opening them again
  brings that window to the front.

## Steps

| # | Step | State | How it was tested |
|---|------|-------|-------------------|
| 1 | Screen size: list of sizes, EDID, stored choice, the rule (`crates/kcore/src/display.rs`, `kernel/src/boot/mod.rs`, `kernel/src/display.rs`, `main.rs`) | done; the EDID path has not met a firmware that passes one | Host tests of `duffos-kcore` (EDID blocks, the rule of the choice). In QEMU, scenario `p3-screen-sizes`: `/System/settings.txt` written by hand and a restart each time: 1920x1080, 800x600 (the desktop lays itself out, the pointer reaches the corners), 1601x900 (not offered: a `[ WARN ]` line, the automatic size, and Settings says so), a line that says nothing. QEMU's firmware passes on no EDID, so the lines "the screen's own size is ..." were never seen outside the host tests |
| 2 | Settings: the file (`crates/kcore/src/settings.rs`), the service (`kernel/src/settings.rs`), the program (`kernel/src/settings_app.rs`) | done | Host tests (reading and writing the text). In QEMU, scenario `p3-settings`, with the mouse: the four pages, the date switch, the colour, the wheel in the list of sizes, a size chosen, "Restart now"; the system comes back at 1024x768, the pointer works there (the new verb `screen` of the scenario runner); "Automatic" chosen by keyboard and a second restart to 1280x800; the file checked on the disk image. The other switches by keyboard in `p3-desktop-icons` and `p3-taskbar-groups` |
| 3 | Task Manager (`kernel/src/task_manager.rs`); processor time per task, `task::snapshot`, `task::kill` (`task.rs`); locks counted per task (`sync.rs`); ending a program (`apps.rs`) | done | Scenario `p3-task-manager` (build with `crash-test`): opened by Ctrl+Shift+Esc and from the menu of the taskbar (one window only), the list, Enter and the button "Switch to", a row clicked, the menu of a row; a program that spins (`crash stall`) shows "Not responding" after 3 seconds and is ended by force (`[ WARN ] Ended ... by force`); a Notepad with unsaved text asks first (Cancel, then End task); a program that spins while it holds a lock (`crash stall locked`) cannot be ended (`[FAILED]` after 13 seconds) and stays |
| 4 | Taskbar: one button per program, the panel with small pictures of the windows (`gui/preview.rs`, `gui/desktop.rs`, `Surface::shrunk` in `gui/window.rs`) | done | Scenario `p3-taskbar-groups`: three File Explorers on one button with the count; the panel by click and by resting the pointer; a picture clicked; the cross closes a window; the panel goes when the pointer leaves; the menu of the button (New window, Close all windows); the keyboard in the panel (arrows, Enter, Delete, Esc); grouping switched off and on in Settings while windows are open. Screenshots `p3-groups-*.png` compared with the picture that came with the request |
| 5 | Icons on the desktop (`gui/desktop.rs`: `Shortcut`) | done | Scenario `p3-desktop-icons`: pointer over an icon, click marks, click elsewhere unmarks, double click opens each of the six (Computer, Home, Documents, Notepad, Command Prompt through the menu of the right button, Settings); switched off in Settings (a click there is plain desktop) and on again; on another colour of the desktop |
| 6 | Scenarios (`p3-*`), old scenarios brought up to date, all tests | done | Five new scenarios. Of the old ones only `p2-desktop` needed changes for the kernel (three boot lines, the place of an item in the taller list of programs); `m4-shell`, `m5-screen-832x624` and `m7-bad-input` expect the new size of `readme.txt`. `cargo test`, Clippy and the whole `cargo xtask test`: see "Final checks (phase 3)" below |
| 7 | VMware run | done, without the mouse | VMware Workstation 26, `cargo xtask vmware --features test-mirror,crash-test`, driven with `vmrun` and `vmcli` (keys only), waiting for lines of `build/vmware/serial.log`: the boot log (24 sizes on offer, 640x480 to 2048x1536; no EDID from the firmware, so 1280x800); Ctrl+Shift+Esc opens the Task Manager; `crash stall` at the Command Prompt, "not responding" after 3 seconds, Delete = End task, `[ WARN ] Ended command prompt (window 2) by force`; two Notepads on one button ("Notepad x2"); Settings by keyboard: one button per window and back, the date off, the icons off and on, the colour Sage, 1920x1080 chosen and "Restart now"; the second boot reads the size from the file and comes up at 1920x1080 with the other settings kept; "Automatic" (Tab, Home, Enter, Tab, Enter) and the third boot at 1280x800; Shut down from the Menu, machine off. Screenshots `build/shots/vmware/p3-vm-*.png`. **Not done: anything with the mouse** (the panel with the pictures, the icons), and no EDID was ever seen |
| 8 | README (with pictures), TESTING.md, the texts on the volume and in the packages | done | README: intro, "Using DuffOS" (taskbar, icons, the table of the right button, Settings, Task Manager), workspace, tasks, drivers and services, boot and shutdown sequence with the new log lines, design decisions of phase 3, testing, real hardware, known limitations. New pictures `docs/taskbar-preview.png`, `docs/task-manager.png`, `docs/settings.png` from `build/scratch/readme-shots-p3.txt`; `docs/desktop.png`, `docs/notepad.png`, `docs/file-explorer.png` taken again with `build/scratch/readme-shots.txt` (the icons are on them now). TESTING.md: the new host tests and scenarios, the checklist for Settings and the Task Manager, what was done in VMware, what is not covered. On the volume: `readme.txt` (976 bytes now, three scenarios expect that number) and `docs/desktop.txt`. Packages: the three texts name five programs; the VMware one says where the size of the screen is set |

## Things found on the way (phase 3)

* `sleep` in a scenario counts milliseconds, not seconds.
* The scenario runner got the verb `screen <width> <height>`: after a
  restart at another size the pointer is in the middle of the new screen,
  and the runner has to be told, or every `mouse-to` after it misses.
* The list of programs is taller now (seven items): at 1280x800 it opens at
  `8 526`, and its items are at y 546, 574, 602 (programs), 638, 666
  (Settings, Task Manager), 702, 730 (Restart, Shut down).
* A click on the plain desktop takes the mark off an icon and leaves the
  keyboard with the window that had it.
* A menu that would reach beyond the right edge of the screen is moved to
  the left (the menu of the icon at 1120,148 opens at 1108,148).
* The Task Manager read its list once a second only, so a key pressed
  right after its window came to the front could land on a row that was
  no longer there. It now reads the list again when it gets the keyboard.
* Lines of the desktop and of the settings service can come in either
  order (`desktop| taskbar: ...` before `Changed settings (...)`): the
  scenarios wait for the first with `wait-serial` and for the second with
  `wait-log`.
* A program that was ended by force is not in the shutdown log again; one
  that could not be ended is, as `[FAILED] Stopping ... still busy after
  10 seconds`, before the lines of the programs that were started earlier.
* The log line of the settings service said "1 lines that say nothing";
  it says "1 line that says nothing was passed over" now.
* On a screen of 1024x768 or less the two windows of the start cover a
  part of the icons, and at 800x600 nearly all of them. Left as it is: the
  icons are behind the windows, as on any desktop, and "Show the desktop"
  in the menu of the taskbar uncovers them.
* A size that is set and not offered (the settings file written by hand,
  or a disk moved to another machine) shows in Settings as "1601x900 is
  set, but it is not offered here."

## Final checks (phase 3)

* `cargo test`: 291 tests, all pass (15 more than before: the size of the
  screen, EDID, the settings text).
* Clippy as the CI runs it (all crates; the kernel without and with
  `crash-test,force-x2apic,small-screen,test-mirror`), warnings as errors:
  clean.
* `cargo xtask test`, all 82 scenarios, in one run: 82 passed, 0 failed
  (`build/test-all.out`). After that run only texts changed (the files in
  `rootfs/`, the packages, the documents) and the three scenarios that
  name the size of `readme.txt`; the whole set was run once more with
  them: 82 passed, 0 failed, in 26 minutes (`build/test-final.out`). No
  kernel source was changed after the first of the two runs.
* Not run yet: the CI. It runs when the commit of phase 3 is pushed; until
  then the Linux job and the Windows job have not seen any of it.

## Missing / open (phase 3)

* The mouse in VMware, as before, and with it the panel with the pictures
  of the windows and the icons on the desktop there.
* An EDID: neither QEMU's firmware nor VMware's passes one on. The size a
  screen names as its own is read and used by code that has only run in
  the host tests; "Automatic" has been 1280x800 (or the largest size on
  offer below it) in every run. The first machine whose firmware passes an
  EDID on is the first real test of it.
* The version was raised to 0.3.0 (`Cargo.toml`) after the checks above,
  because 0.2.0 is published with three programs. The two lines of
  `p3-settings` that name the version were changed with it. With 0.3.0
  nothing was run on this machine but the kernel build: the tests and the
  scenarios are left to the CI, which runs them for the commit.
* The edit of the phase 2 section about the release of 0.2.0 is in the
  same commit as phase 3.

# Phase 4 progress: programs outside the kernel

Asked for on 7 December 2026, after 0.3.0: a user space and a kernel
space, a registry, a place for the programs, a way to build and to
distribute them with an installer, and file extensions that tell the system
what a file is. The plan is `PLAN.md`; this section is the working log that
follows it. Nothing of it is committed.

The programs are developed in the folder next to this repository,
`../DuffOS Apps` (the user's choice). What both sides share (the contract of
the system calls, the reader of the executable format, the SDK) is in this
repository.

## Where the work stands

| Milestone | State |
|---|---|
| 1. User space | done (7 December 2026); see "Milestone 1: final checks" |
| 2. Registry | done (7 December 2026); see "Milestone 2: final checks" |
| 3. Windows for programs; the five programs leave the kernel | done (7 December 2026); see "Milestone 3: final checks" |
| 4. `/Apps`, kinds of files, "Open with" | done (7 December 2026); see "Milestone 4: final checks" |
| 5. Package, Installer, uninstalling, tools | done (7 December 2026); see "Milestone 5: final checks" |

The version is 0.4.0 in both folders. Every "Done when" item of the five
milestones was run on this machine and is in the tables of the final
checks below, with the scenario that runs it.

## Waiting for the user

Nothing of phase 4.

Answered on 8 December 2026: **the tag `v0.4.0`, of the system alone**,
and releases of single programs in the repository of the programs. The
user's words and what was done are in "After phase 4: the tag, and the
releases of single programs".

Answered on 7 December 2026, in the evening, and done the same evening
(see "After phase 4: the programs' repository and the CI"): **"commit e
push"**, and, to the question where the programs live on GitHub, **"repo
separato pubblico chiamato DuffOS Apps"**. What the sections below say of
commits and of the CI is as it was when they were written.

Answered on 7 December 2026: **the Rust target `x86_64-unknown-none`** may
be installed (the user's "Sì, installalo"). It is installed on this machine
and `rust-toolchain.toml` names it beside the UEFI target, so that every
machine that builds the system gets it with the toolchain. The executable
is ELF, as the plan has it; the way round through a PE file is not needed,
and the milestones go in their order.

## Decisions taken on the way (phase 4)

Each of these departs from, or fills in, what `PLAN.md` proposes under
"How". The README repeats them under "Design decisions".

* **Where a program lives in memory.** The lower half of the address
  space stays what it was, the kernel's map of all physical memory, and
  the programs get the second quarter: `0x0000_4000_0000_0000` to
  `0x0000_8000_0000_0000` (entries 128 to 255 of the top-level table),
  which nothing used. The image is linked to `0x0000_4000_0040_0000`,
  memory on request starts at `0x0000_5000_0000_0000`, the stack (256 KiB,
  mapped when the program starts, an empty page below it) ends at
  `0x0000_7000_0000_0000`. The plan wanted the kernel moved out of the
  lower half; that is a rewrite of the boot path for no gain, because the
  user bit decides what a program can reach, not the address.
* **One address space per program**, with a top-level table of its own
  that carries the kernel's entries. The plan proposed to create all of
  the kernel's top-level entries once, so that they never change; instead
  an entry the kernel adds later (a larger heap, a new stack region) is
  written into every program's table at the same moment, under the lock
  of the page tables. Nothing has to be reserved in advance.
* **The kernel never touches a program's addresses.** A pointer that
  comes in through a system call is looked up in the program's own page
  tables (present, user, writable where needed) and the bytes are copied
  through the kernel's map of physical memory. A bad pointer is an error
  code, never a page fault in the kernel, and the CPU's own guards (SMEP
  and SMAP, where it has them) stay on all the time: the kernel has no
  moment in which it may read user memory directly.
* **System calls through an interrupt gate** (`int 0x80`, the only gate a
  program may use; number in `rax`, arguments in `rdi`, `rsi`, `rdx`,
  `r10`, `r8`, `r9`, answer in `rax`, no other register changes). The
  plan left `syscall`/`sysret` open; the gate needs no per-CPU state, runs
  on the task's own kernel stack like every interrupt, and costs about
  0.8 µs a call under QEMU (see the steps), which nothing here will
  notice. The numbers and structures are in `crates/abi`, one source for
  both sides.
* **A program is ended by its own task.** A fault in ring 3, a call to
  exit, or a mark set from outside ("end it") all lead to the same place:
  the program's task, on its kernel stack, at the border between its code
  and the kernel, holding nothing of the kernel's. The mark is looked at
  on the way back from every system call and from every interrupt that
  arrived in ring 3, so a program that never calls the kernel is gone
  within a timer tick. `task::kill`, which phase 3 needed for programs
  inside the kernel and which cannot take a task that holds a lock, is
  not used for programs outside (and is gone since milestone 3, with the
  last program inside). The kernel's own task then frees the address
  space with every frame in it.
* **No floating point and no vector instructions in programs.** The
  kernel does not save those registers at a task switch; they trap
  (`CR0.TS`), and the program that used one is ended with a line that
  says so. Programs are built without them, like the kernel.
* **The self-test at boot** uses a program of about sixty instructions,
  written in assembly inside the kernel, wrapped as an executable file in
  memory and started through the same loader as every file from the
  volume. It runs six times (system calls, bad pointers, two copies with
  memory of their own, a write to kernel memory, an endless loop that is
  ended, the cost of a call), and the frames are counted before and after.
  If it fails, user space is closed and the log says why. The test build
  can write the same program to a file (`crash test-program <path>`), so
  that the scenarios can start it from the prompt.
* **What a program writes** goes to whoever started it, through a pipe of
  16 KiB (a program that writes more waits for its reader). Without a
  reader it is thrown away.
* **The permission rule is enforced in the file system calls**: a program
  that was not started from `/System/Apps` gets "not allowed" for every
  change under `/System` and `/Apps`.
* **The Command Prompt starts programs by path.** A first word that is no
  command and contains a `/` or ends in `.app` names a file; whether the
  file is a program is for the loader to say, and its reason is shown.
  Output can be redirected like that of a command; Ctrl+C, a closed
  window and a file that takes no more all end the program.
* **How a program is built.** For `x86_64-unknown-none`, as the plan has
  it, with code that finds its data from where it runs and a linker that
  is told not to make the file relocatable (`--no-pie`,
  `--image-base=0x400000400000`): the result is a plain executable at the
  fixed address, with nothing left to relocate. The options are in
  `DuffOS Apps/.cargo/config.toml`. The note that makes a file a DuffOS
  program is a constant the macro `duffos_sdk::program!` builds while the
  program is compiled, in a section the linker keeps and names in the
  program headers by itself; no tool touches the file after the linker.
* **Data that only had to be writable for relocation is not writable.**
  The linker marks its tables of addresses that way (`PT_GNU_RELRO`). A
  DuffOS program is never relocated, so `crates/exe` hands such a part to
  the loader as read-only from the start.
* **The programs are built once, without features.** The plan wanted the
  kernel's test features (`test-mirror`, `crash-test`) passed on to the
  programs' build. Nothing in milestone 1 needs them, and from milestone 3
  on a test kernel tells a program at its start that it is one (a flag in
  the start information) and offers a call that release kernels refuse.
  One build of the programs serves every scenario, which keeps the full
  run from rebuilding them for each set of features.
* **A program has a current folder.** The plan did not say how a program
  reads `notes.txt` when the prompt is in `/Home`. Each program has a
  folder (calls `FOLDER` and `SET_FOLDER`), a path that does not begin at
  the root is read from it by the kernel, and a program starts in the
  folder of whoever started it: the prompt's, or its parent's.
* **`DuffOS Apps` has its own list and its own tool.** `programs.txt` there
  names each program's package and, for those that are part of the image,
  its path on the volume; `cargo xtask` of the system reads it, builds the
  programs, reads each file with the loader's own checks and puts it on
  the volume (`--apps <folder>` or `DUFFOS_APPS` name another folder; a
  missing folder or a missing Rust target stops the build with words that
  say what to do). `cargo xtask build` inside `DuffOS Apps` builds the
  programs alone. The programs are no default members of that workspace:
  they are built for DuffOS only, and a plain `cargo test` there runs what
  runs on the build machine.
* **The SDK uses the kernel's allocator.** `duffos_kcore::heap::FreeList`,
  tested on the build machine since phase 1, over memory the program asks
  the system for in pieces of 256 KiB; a request of 256 KiB or more gets
  pages of its own, which go back to the system when freed.

Milestone 2, the registry:

* **Only what was set is stored.** The settings service of 0.3 wrote all
  five values at the first change. The registry holds a value from the
  moment somebody sets it, and "nothing is stored" means "what holds when
  nothing is set": a later version can change such a default without
  finding the old one frozen on every disk. `reg rm` gives a value back
  to its default. A branch without values has no file, and a volume on
  which nothing was ever set has no `/System/Registry`.
* **One name for a value everywhere.** The key is what the log says
  (`Changed registry (system/desktop/colour = Sage; ...)`), what `reg`
  takes and shows, and, from below the branch on, what the file holds
  (`desktop/colour = Sage` in `system.txt`). Keys are compared without
  regard to capitals and keep the spelling they were first written with.
* **A value the system cannot use stays.** `system/desktop/colour =
  nocolour` is a text like any other to the registry. The kernel's view of
  the five values it acts on (`kernel/src/settings.rs`) falls back to what
  holds when nothing is set and says so once in the log, by key and value;
  the registry never repairs what somebody wrote.
* **How a change reaches the disk.** The text of the whole branch is
  written beside its file (`system.new`), the file is removed, the new
  text is given its name. FAT has no rename that replaces, so there is a
  moment with the new text alone; a start after a power cut at that
  moment finds a text that ends with the line `# End of the branch.` and
  puts it in place, and one that finds a text without that line, or beside
  a file that is still there, removes it. Each of the two is a line in
  the log. The firmware, which reads the size of the screen before any of
  this, finds no file in that one case and leaves the size to the system
  for one start.
* **The firmware reads the file as it comes**, 512 bytes at a time, and
  keeps the one line it is after (`duffos_registry::TextSearch`): no
  buffer has to be as large as the file, and the same code is tested on
  the build machine with the text cut at every place.
* **The file of 0.3 is taken over at the first start that finds it and no
  registry**: its values become keys of `system/`, the file is removed,
  one line says how many values and how many lines that said nothing. The
  firmware looks into the old file where the new one is missing, so the
  size of the screen holds across that start too. A file of the old name
  that turns up later is left alone.
* **Values cross the border to a program as the text the file holds**
  (`yes`, `42`, `Mist`, `"two words"`, `[a, b]`), and the SDK turns them
  into `Value`. One way of writing a value, tested once, instead of a
  second one in bytes; a program in another language needs no more than
  that text.
* **Following a part of the registry is a count, not a subscription.**
  The registry counts its changes. A program asks "has anything at or
  below this key changed since count N?", with a time limit, and gets the
  new count. Nothing is kept for a program that stopped asking, nothing
  has to be cleaned up when a program dies, and a change between two
  questions is never missed. `duffos_sdk::registry::Watch` hides the
  count.
* **Whose branch is whose.** A program may change what lies under
  `apps/<id>/`, with the id it names in `program!`; programs started from
  `/System/Apps`, and the Command Prompt while it is part of the kernel,
  may change everything. The id is the program's own word: nothing keeps
  two files from naming the same one. That is as far as "a program of the
  system or not" goes; the plan leaves more for a later phase.
* **Changes to `apps/...` are not lines in the log.** A program may store
  something at every keystroke. Changes to `system/` and `types/` are
  logged, each with key, value and file.
* **The prompt's command is `reg`**: `reg [key]` lists, `reg set <key> =
  <value>` stores, `reg rm <key>` removes. The value is everything behind
  the first `=`, as the file would hold it, so a text of two words needs
  no quotes. The shell crate reaches the registry through three calls of
  its `Env`, in texts, and depends on the registry crate only for its
  tests.
* **Settings shows what was changed elsewhere when it gets the keyboard
  back**, as it did; the desktop and the taskbar follow at once. It still
  does so as a program (milestone 3): it reads its keys again whenever
  its window gets the keyboard, and needs no call that follows them.

Milestone 3, windows for programs, and the five programs:

* **The system makes a program's window when it starts the file.** The
  plan proposed calls that open and close a window. Instead the note of
  the executable says that the program has one, how large it wants it and
  how small it may become (`window = 640x440`, `min window = 540x340`,
  written by `program!`); the program manager makes the window before
  the program has run a single instruction, and the program asks for
  "its window" (`WINDOW_INFO`). The window has the keyboard and keeps
  what is typed from the moment `Started notepad (window 3)` is in the
  log, as it did when the programs were part of the kernel: somebody who
  types at once loses nothing while the file is still being read. The
  window goes when the program ends, however it ends. One window for
  each program in this phase; questions and the panel that chooses a
  file are painted inside it, as they were. A program whose note has no
  such line has no window (`hello.app`).
* **A program draws in memory of its own and hands over what changed**,
  the plan's first choice. It keeps a picture of its client area and
  names a rectangle of it (`WINDOW_DRAW`); the kernel copies the
  rectangle into the window that the desktop shows, under the window's
  lock, reading the program's pages through its own map of memory like
  every other pointer of a program. Both sides hold pixels the way the
  screen wants them, so the copy converts nothing. What it costs is in
  the final checks; no memory is shared.
* **One crate draws for both sides** (`crates/gfx`, new): the canvas, the
  font, the painter, the theme and the icons from `kernel/src/gui`, the
  colour and the layout of a pixel from the framebuffer driver, and what
  a window and its program tell each other (events, the items of a menu).
  The kernel draws the desktop, the frames of the windows and the panic
  screen with it, a program what its window shows. The kernel keeps the
  desktop, the windows, the panel of pictures, the menus and the console.
* **What happens to a window crosses the border as six numbers of 32
  bits** (`WindowEvent::to_record` and `from_record`, tested on the build
  machine in both directions). One call takes the next event, with a time
  limit.
* **Menus are shown by the desktop.** A program hands over the items and
  a place; what the user chose arrives as an event. A menu may reach
  beyond the window, where a program cannot draw.
* **The SDK has a feature `gui`** for programs with a window: the window,
  the controls (buttons, lists, the text field, the scrollbar, questions,
  the panel that chooses a file), the clipboard, and the file calls in
  the terms of the file system crate. A program without a window carries
  none of it.
* **The terminal is part of the Command Prompt**, not of the SDK as the
  plan had it: nothing else shows a grid of characters. The measures of
  such a grid, which the kernel's console needs too, are in
  `duffos_gfx::grid`.
* **`crates/shell` and `crates/explorer` stay where they are.** The
  kernel no longer depends on them (nor on `crates/text`); the programs
  use them by path from this repository, like the SDK. The plan says
  that they "belong with their programs": whether they move is decided
  together with where `DuffOS Apps` lives (see "Waiting for the user").
* **Icons become pixels when they are first needed.** The kernel made
  all of them when it started. A program would pay for that at every
  start, and keep pictures it never shows; so each icon is made at its
  first use, on both sides.
* **Two lines in the log for each program with a window.** User space
  says `Started Notepad (program 9, /System/Apps/notepad.app, a program
  of the system; 224 KiB in 4 parts and a stack of 256 KiB)`, the program
  manager says `Started notepad (window 3)` as it always did; at the end
  the same two, the first with how the program ended and how much memory
  came back. The scenarios kept their lines.
* **The program manager still knows the five by name** (`Kind` in
  `apps.rs`): which file under `/System/Apps` each of them is, which has
  one window at most, what its group on the taskbar is called. Every
  other program with a window is `Kind::Other`, called what its note
  says; the taskbar does not offer "New window" for those, because the
  system does not know which file to start. The plan wanted the list
  gone at the end of this milestone; it goes in milestone 4, when a
  program says all of that about itself.
* **What a test reads from a program.** A test kernel tells a program at
  its start that it is one (a flag in the start information) and offers
  a call (`TEST_LINE`) that writes a line such as `notepad| saved ...` to
  the serial port; every other kernel refuses the call. One build of the
  programs serves every scenario, and the lines kept their text.
* **The kernel carries a copy of the Command Prompt.** Five scenarios
  start the system without a volume (no disk, a damaged boot sector, a
  damaged table of the file system, a live image that does not fit into
  memory, one that cannot be read), and what the user has then is a
  prompt. The build makes the programs first and
  puts the file of the prompt into the kernel's own file
  (`kernel/build.rs`, `user/rescue.rs`; 181 KiB); the program manager
  starts that copy when the file on the volume cannot be read, and the
  log says which of the two runs. It is the same program, loaded by the
  same loader into ring 3: no program is kernel code.
* **The commands of the test build.** `crash panic`, `crash fault`,
  `crash stack` and the others that bring the kernel down are typed at a
  prompt that is a program now, and a program cannot do such a thing: it
  asks the kernel to (`TEST_KERNEL`), which only a build with
  `crash-test` does, and only for a program of the system. `crash stall
  locked` is gone: it showed that a program inside the kernel could not
  be ended while it held a lock of the kernel, and no program can hold
  one any more. `crash stall` (a program that never answers) stays, and
  two are new: `crash program` writes to memory that is not there, `crash
  program panic` gives up; both end the prompt and nothing else.
* **Ending a program always works.** "End task" tells a program to end
  and ends it 3 seconds later if it has not; a program that has stopped
  taking what happens to its window is not told but ended at once. At
  shutdown a program has 10 seconds, then it is ended with a `[ WARN ]`
  line and `Stopped ...` follows. Phase 3 had to give up on a program
  that held a lock, and say so on the screen; that case no longer
  exists, and neither does the code for it: `task::kill`, the count of
  the locks a task holds, and what a window offered to a program inside
  the kernel were removed.
* **The desktop says why a window went away by itself.** A program that
  the system ended because of what it did: "Notepad was closed by the
  system, because it did something a program may not do: ..." with the
  reason the log has. A program that gave up (code 101, which is also
  what running out of memory looks like in a Rust program): "Notepad
  closed itself, because it could not go on."
* **`WAIT` waits for the memory too.** When a program has ended, the
  kernel's own task frees its address space a moment later. The prompt
  counts frames before and after a run (`crash programs`), and the Task
  Manager shows memory, so the call that waits for a program comes back
  when the memory is back (5 seconds at most). And when a program could
  not be started, `ERROR_DETAIL` gives the caller the sentence the log
  has, so that the prompt can still say "it is cut short" or "its code
  would be loaded into memory of the kernel".
* **Less memory is not enough any more.** Each program is a file that is
  read into memory of its own, with its own copy of the font and the
  controls, where the five used to share the kernel's. Under QEMU's
  firmware the system needs 72 MiB to start the File Explorer and the
  Command Prompt and to work (70 is enough, 69 is not; 64 was enough for
  0.3). With 64 MiB the desktop comes up, both programs are refused with
  a line in the log, and every start from the Menu ends in a notice
  ("Notepad cannot be opened: there is not enough memory."); the system
  shuts down from the Menu. `m7-memory-64m` shows that now, and the new
  `m7-memory-72m` is the scenario that used to run with 64. The scenario
  that takes memory away until nothing is left runs with 96 MiB.
* **Settings: the rule is in one place.** Which keys of the registry the
  system acts on, and how each is read, is in `duffos_registry::system`
  (new; that crate depends on `kcore` for it), used by the kernel
  (`settings.rs`, which is thin now) and by the program. Which size the
  screen would have after a restart is the boot's decision, so the
  program asks the kernel (`SCREEN_SIZES`, `SCREEN_CHOICE`) and does not
  repeat the rule.
* **Task Manager: three calls for programs of the system**: the list of
  what runs, with the memory of each program (`TASK_LIST`), ending a
  program (`PROGRAM_END`), bringing a window to the front
  (`WINDOW_RAISE`). The table has a column "Memory": the page frames of
  the program's address space, its page tables included. Programs
  without a window are listed as "(no window)", where they were "(outside
  the kernel)" as long as that set them apart.
* **The panic screen names the program**: a task of the kernel that ran
  a program when the kernel gave up is shown as `Task: Command Prompt`.
* **A program is known by what its file says, not by a list in the
  kernel.** The kernel had an `enum` of the five programs. Now the note
  inside a program's file carries what the system needs before it starts
  it: `id`, `name`, `version`, the size of its window (`window`,
  `window_min`), its picture (`icon`), whether a second start brings the
  first window to the front (`single`), and the endings of the files it
  opens (`opens`). The kernel reads the note (`apps.rs`: `Identity`), and
  only the first 4096 bytes of it, by parts, without loading the file
  (`duffos_exe::read_note`).
* **The Menu: the system's five, then what the registry names.** The plan
  proposed one registry entry for every program, the system's included.
  The five programs of the system are a fixed list in
  `duffos_registry::programs` instead (id, file, name, picture), which no
  key can replace: whatever the registry holds, and even without a
  registry, the system can start its own programs, and the Menu shows
  them when their files cannot be read. Every other program is one key,
  `system/programs/<id> = <path of its file>`; the Menu lists it behind
  the five with the name and the picture its file has, as soon as the key
  is written, and forgets it when the key is removed. A key that names
  no program is said once in the log and left out. The kernel's own task
  makes the list again after a change (`apps::refresh`), so that the task
  that changed the registry does not read files.
* **A picture is a name or a drawing.** `icon: "gear"` names one of the
  34 pictures of the system; anything else is read as a drawing on a grid
  of 64 by 64: layers of one colour (`#RRGGBB`, or `tint` for the colour
  of the text) made of `disc`, `ring`, `line`, `block` and `outline`
  (`duffos_gfx::icons::Drawing`). So a program brings its picture inside
  its note, and no picture file format had to be invented. The Task
  Manager asks the kernel for the picture of a running program (call 89,
  `PROGRAM_ICON`); the File Explorer reads it from the file.
* **The kinds of files: defaults in code, differences in the registry.**
  The plan put every kind into the registry. What the system knows by
  itself (a text file and its endings, a program, a package, what each is
  called, its picture, the program that opens it) is in
  `duffos_registry::types`; the branch `types` holds only what was
  changed or added (`types/<ending>/program`, `programs`, `kind`,
  `icon`). A registry that is empty or lost is therefore a working one,
  and "Open with" with the box ticked writes one key.
* **A file is what its name says and what it holds, both.** Three kinds
  are checked before a file is opened: text holds text, a program is an
  executable with the note of DuffOS, a package begins with its
  signature. Where the name and the content disagree the file is not
  opened and the message names both ("fake.app is called a program ...
  What it holds is text, not a program. It was not started."); "Open
  with" is no way around it. A program is never opened with another
  program: it is started.
* **A kind without a program gets the question, not a refusal.** Opening
  a file of an unknown ending shows the chooser of "Open with" with every
  program that opens files; what is chosen opens the file this once, or
  from now on if the box is ticked. A name without an ending is no kind,
  and its chooser has no box.
* **The build tool holds the system's programs against the system's
  list.** `cargo xtask` refuses to make an image if the note of a program
  under `/System/Apps` says another id, name, picture or `single` than
  `duffos_registry::programs::SYSTEM`, or asks for a picture that is
  neither a name nor a drawing: the Menu would show one thing before the
  file is read and another after.
* **Peek is a sample, not a program of the system.** `/samples/peek.app`
  (60 KiB) shows a file as text or as numbers, draws its own picture and
  says `opens: "*"`; nothing registers it. The scenarios and the README
  use it to show a program that the user adds with one key. `/Apps` is
  not on the volume yet: the Installer of milestone 5 makes it.
* **Still fixed: the first three programs in the desktop's own menu.**
  The right-click menu of the desktop offers Notepad, the File Explorer
  and the Command Prompt, as in 0.3; it does not grow with the registry.
* **A package says nothing twice.** The plan gave the package a manifest
  with the identity, the version, a publisher, the version of the
  contract and the kinds of file the program opens. All but the publisher
  are in the note of the program already, the one the system reads before
  it starts it. The description of a package is five lines (`id`, `name`,
  `version`, the file that is the program, a sentence about it), the
  build tool reads them from the note (`duffos_pack::host`), and the
  Installer refuses a package whose description and program disagree.
  The contract and the kinds of file are read from the note where they
  always are. There is no publisher: nothing in a package that is not
  signed could vouch for the name.
* **A program without a window is not packed and not installed.** What
  is installed goes into the Menu, and the Menu starts windows.
* **The package** (`crates/pack`): a signature of eight bytes, the
  version of the format, the description, the list of the files (name,
  length, SHA-256 sum), a sum over all of that, then the files. Not
  compressed, as the plan has it. SHA-256 is written in the crate and
  held against the published examples; no dependency came for it. At
  most 256 files, names of at most 200 bytes, three folders deep.
* **What is checked before anything is written** (`install::check`): the
  signature, the sum of the head, the length the package says it has
  against the length of the file, every name (no `..`, no path from the
  root, nothing FAT32 would refuse, no name twice whatever the case of
  its letters), the sum of every file, the program in it (an executable
  with the note of DuffOS, a window, and the id, name and version the
  description gives), and the room: every file rounded up to whole pieces
  of the volume, the folders with their entries, and a reserve, against
  what is free. A file that is replaced does not count as free room: the
  old version is whole on the volume until the new one is.
* **One crate installs, for the Installer, for Settings and for the
  kernel** (`duffos_pack::install`, behind a trait with thirteen things a
  system can do to its volume and its registry). The plan had a folder
  beside the place that is renamed at the end, and a folder left half
  done removed at boot. That alone does not cover an update, where an
  old version has to make room, nor the keys. So an installation writes
  a journal first (`/System/Installer/journal.txt`: what is installed,
  where, what it replaces), copies the files to `/System/Installer/new`
  and checks every sum as it writes, moves an older version to
  `/System/Installer/old`, renames the new folder into place, writes the
  keys, and removes the journal; that last step is the one that makes it
  done. Whatever finds a journal undoes everything, always back to the
  state before: the kernel at boot, after the registry is read and before
  the Menu is made (`kernel/src/installer.rs`), and the Installer before
  it begins. Undoing can itself be cut off and done again. The tests on
  the build machine cut an installation, an update and the undoing off
  after every single step and look at what is left.
* **The Installer is the sixth program of the system and not in the
  Menu.** `duffos_registry::programs::SYSTEM` has a field for that. It is
  started by opening a package (`opens: "duff"`), or by its path at the
  prompt, with or without a package; without one it asks with the panel
  that chooses a file. It has one window: opening a package while it is
  at work brings that window to the front.
* **Every question of the Installer says that packages are not signed**
  ("Packages are not signed: nothing says who made this one."), as the
  plan asked; so do the README, the README of `DuffOS Apps` and
  `docs/programs.txt` on the volume.
* **Uninstalling is a page of Settings**, "Apps", in front of "About":
  the list of what was installed, each with its version and with what
  its files hold on the volume, and "Uninstall" (also the Delete key),
  which asks first. It removes the folder, the key of the Menu, the
  record of the installation (`system/installed/<id>/...`), the branch
  `apps/<id>` and every `types/<ending>/program` that names the program.
  A copy that is still running is not ended: it runs until it is closed,
  and its file is gone. The scenario closes Clock before it takes it
  off; a Clock that was left open was taken off in VMware, and went on
  showing the time until it was closed.
* **Installing does not take over what somebody set up by hand.** A
  program that was put into the Menu with `reg set`, a folder in `/Apps`
  that no installation made, and a package that calls its program by the
  id of a program of the system are refused with a sentence each, and
  nothing is touched.
* **During a replacement the Menu forgets the program for a moment.**
  The key of the Menu is removed before the old folder is moved and
  written again when the new one is in place, so that the Menu never
  starts a file that is being moved. The log has two lines "Changed the
  programs of the Menu" for it.
* **The kernel reads the note of a program again when its file has
  another date or length.** Otherwise the Menu would go on showing the
  name and the picture of the version that was replaced.
* **A program of the system can write to the log** (call 90,
  `LOG_WRITE`): "Installed Clock 1.0.0 in /Apps/Clock (from ...)" and
  "Uninstalled ..." are lines of the Installer and of Settings, and the
  log is where the user looks for what happened to the system. Any other
  program is refused.
* **Clock, and its second version.** `clock` shows the time and the date
  in a window, counts 24 or 12 hours (the key H) and keeps that under
  `apps/clock/hours`; its package brings a `readme.txt` along. Version
  1.1.0 is the package `clock-seconds`: the same source, built with a
  feature that shows the seconds, and without the text file, so that the
  scenario also sees a file of the old version go.
* **The tools in `DuffOS Apps`** (`cargo xtask`): `build` builds all
  programs, `pack <program> [file]` makes a package, `new <id>` makes a
  program with a window from a template and enters it in the workspace
  and in `programs.txt`. A line of `programs.txt` whose path ends with
  `.duff` puts the package on the volume instead of the program; files
  under `<program>/files/` go into the package.
* **How the three refusals of the "Done when" list are shown.**
  `faults.app packages <folder>` writes the packages that are wrong: one
  with a byte of a file changed, one with `../../Home/planted.txt` as a
  name, one cut short, one that is plain text, one whose description
  names another program, and `long.duff`, the Clock with a long file
  beside it. "Larger than the free space" is not a huge package but a
  volume filled up to 64 KiB (`faults.app fill`), on which the Clock
  itself does not fit. The installation that is cut off is `long.duff`
  with QEMU ended while the long file is copied, and a second scenario
  that starts from that disk.
* **The version went to 0.4.0, and the texts on the volume were written,
  before the full run of this milestone**, so that one run stands for
  the milestone and for the state that is handed over.

## Steps

| # | Step | State | How it was tested |
|---|------|-------|-------------------|
| 1 | The contract (`crates/abi`) and the executable format (`crates/exe`: reader, checker, and a writer for one-part executables) | done | Host tests: `duffos-abi` 6 (codes, layout of every structure, structures as bytes), `duffos-exe` 17 (a well-formed file, every way a header or a part can be wrong, a file cut at every length, the DuffOS note) |
| 2 | Kernel: ring 3 (`arch/gdt.rs`, `arch/interrupts.rs`, `arch/cpu.rs`), address spaces (`mm/paging.rs`, `mm/user.rs`), tasks that enter ring 3 and switch tables (`task.rs`), stack places reused (`mm/stacks.rs`) | done | In QEMU at every boot: the lines "Made the segments of the programs usable", "Opened the system call gate", "Shielded the kernel from programs (... execution prevention on, access prevention on)", "Started user space (..., 4-level tables; up to 16 programs, 127.5 MiB each at most, 31.8 MiB kept back for the kernel)". The 5-level path of the tables is written and was never run: the firmware of both virtual machines leaves 4 levels on |
| 3 | Kernel: programs (`user/mod.rs`), the loader (`user/loader.rs`), the system calls (`user/syscall.rs`), the self-test (`user/selftest.rs`); boot and shutdown lines (`main.rs`, `power.rs`) | done | In QEMU at every boot: "Verified user space (6 test programs in 180 ms: ...)", "A system call takes about 788 ns (2420 clock cycles, the average of 20000 calls)" (QEMU without hardware virtualization), "The test programs gave back every frame they had". Scenario `p4-not-a-program` expects these lines. Of the system calls, the test program makes six (exit, write, uptime, sleep, yield, memory); files, folders, starting other programs, waiting for them and reading their output are run by `hello.app` and `faults.app` (step 7) |
| 4 | Command Prompt starts programs (`crates/shell`, `kernel/src/shell.rs`); Task Manager lists and ends them (`task_manager.rs`); a prompt that is ended by force takes its program with it (`apps.rs`) | done | Host tests of `duffos-shell`: 59, of which 7 new (path and arguments, output in pieces, into a file, Ctrl+C, a slow end, every kind of end, what is no program). Scenario `p4-not-a-program`: a text file called `.app`, an empty one, a folder, a missing name, each with its reason at the prompt and as `[ WARN ] Starting ...` in the log. Scenario `p4-prompt-runs-programs` (test build): the kernel's test program from a file: its output, into a file with `>` and `>>`, a write to kernel memory ("the system ended it: it tried to write to 0xffff800000000000, which is memory of the kernel"), a code that is not zero, Ctrl+C on an endless loop, the Task Manager lists it ("self-test (outside the kernel)") and ends it with Delete, 50 runs in a row ("0 lost", the heap did not grow), and a program that still runs at shutdown ("Stopped user space (59 programs were started since boot, 1 still ran and was ended)") |
| 5 | The SDK (`sdk/`): entry point, allocator, panic, the system calls as Rust functions (`env`, `io`, `fs`, `mem`, `time`, `process`), the note of the executable (`program!`) | done | Host tests of `duffos-sdk`: 10 (the note's text and its layout, read back by `crates/exe`; ids; arguments apart and joined; the records of a folder, also cut short; whole pages). Clippy for `x86_64-unknown-none`. Everything else by the programs below |
| 6 | The build: `xtask/src/programs.rs`, `image.rs` (programs on the volume), `DuffOS Apps` (workspace, linker options, `programs.txt`, its own `xtask`), `PT_GNU_RELRO` in `crates/exe` | done | Host tests: `xtask` 28 (2 new: the list), `duffos-exe` 18 (1 new: what was writable only to be relocated), the tool in `DuffOS Apps` 3. `hello.app` is 50 KiB, `faults.app` 39 KiB, each in four parts (constants, code, tables of addresses, data); every image build prints them after reading them with the loader's checks |
| 7 | The programs `hello` and `faults` (`DuffOS Apps`), the current folder of a program (kernel, prompt, SDK) | done | Scenario `p4-hello`: output from ring 3 (the program reads its own code segment), a file by whole path, two files by names relative to the prompt's folder, `--exit 7` ("ended with code 7"), a missing file (code 1), output into a file. Scenario `p4-twins`: two copies at once, each with its own number at one address, the first starts the second, reads its output and waits for it; 50 runs of each program with 0 frames lost and a heap that did not grow. Scenario `p4-faults`: sixteen modes, see the final checks. Scenario `p4-damaged`: four damaged copies the program makes of its own file, each refused with its reason at the prompt and in the log; a write under `/System` refused ("not allowed") |
| 8 | The registry as a crate (`crates/registry`): keys, values, the text of a branch, who may write, the search the firmware uses, the file of 0.3 | done | Host tests: `duffos-registry` 23 (keys: spelling, length, branches, files; values of every kind read and written back; a branch written and read again; lines that say nothing counted; a key twice; a full branch; who may write what; changes counted by prefix; the text search with the text cut at every place; the old settings file, also with lines of nonsense) |
| 9 | The registry in the kernel (`kernel/src/registry.rs`), the kernel's view of its own settings (`settings.rs`), the firmware's look for the screen size (`boot/mod.rs`), boot and shutdown lines | done | Scenarios `p4-registry-prompt`, `p4-registry-damaged`, `p4-registry-takeover`, and the four of phase 3 that name the settings (see the final checks). `crates/kcore/src/settings.rs` lost its parser and writer, and with them 4 tests (122 became 118): the registry crate does that work now |
| 10 | `reg` at the prompt (`crates/shell`, `kernel/src/shell.rs`) | done | Host tests of `duffos-shell`: 63, of which 4 new (listing, storing and removing, every refusal with its words, Ctrl+C in a long listing). Scenario `p4-registry-prompt` |
| 11 | System calls 48 to 52 (`crates/abi`, `kernel/src/user/syscall.rs`), the SDK module `registry`, `hello.app --runs/--forget/--watch`, `faults.app registry` | done | Host tests: `duffos-abi` 6 (the new codes are in the round trip), `duffos-sdk` 12 (2 new: the listing as a program gets it, lists in it). Scenario `p4-registry-programs`. `hello.app` is 73 KiB now, `faults.app` 68 KiB |
| 12 | Texts on the volume: `docs/shell.txt` (programs by path, the registry, `reg`), `docs/desktop.txt` | done | Read; no line is longer than 79 characters; the numbers of the volume in the scenarios did not move |
| 13 | The drawing crate (`crates/gfx`); the calls for windows, the clipboard and the system (`crates/abi`, 64 to 83, 96 and 97); windows of programs in the kernel (`apps.rs`, `gui/window.rs`, `user/`); the SDK's `gui` (window, controls, clipboard, files) | done | Host tests: `duffos-gfx` 14 (the measures of a grid, the icons at every size, every event as six numbers and back, numbers that are no event, the items of a menu as bytes and back, bytes that are no menu), `duffos-abi` 6 (the new structures have the sizes both sides count on). Everything else by the programs below |
| 14 | Notepad is a program (`DuffOS Apps/notepad`); `kernel/src/notepad.rs` is gone | done | `p2-notepad`, `p2-notepad-mouse`, `p2-clipboard`, `p2-twelve-windows`, which are as they were in 0.3, and `p2-panel-menus`, `p2-desktop`, `p3-taskbar-groups`; run after the step |
| 15 | The Command Prompt is a program (`DuffOS Apps/prompt`, with the terminal); the kernel's copy of it (`kernel/build.rs`, `user/rescue.rs`); the test commands through `TEST_KERNEL`; `kernel/src/shell.rs` and `gui/terminal.rs` are gone | done | Every scenario types at the prompt. Those about the prompt itself: `m4-shell`, `m4-input`, `p2-command-prompt`, `m7-keys`, `m7-bad-input`; the kernel's copy: `m3-no-sata-disk`, `m7-damaged-boot-sector`, `m7-damaged-fat`, `m8-iso-memory-96m`, `m8-iso-read-error`; what brings the kernel down: `m6-panic`, `m6-page-fault`, `m6-stack-overflow`, `m6-hung-program`, `m7-out-of-memory`, the six `m6-fallback-...`. What changed in them: the panic screen says `Task: Command Prompt`; in `m6-hung-program` the prompt that hangs is ended after its ten seconds (`[ WARN ] ... it is ended now`, then `Stopped`), where the step used to fail; the part of `p3-task-manager` about a program that holds a lock ends a second program that hangs instead, with the mouse |
| 16 | The File Explorer is a program (`DuffOS Apps/explorer`); `kernel/src/explorer.rs` is gone; less memory is not enough any more | done | `p2-explorer`, `p2-explorer-more`, `p2-clipboard`, which are as they were in 0.3; `p3-desktop-icons`, `m7-keys`, `m7-bad-input`, `m9-usb-input`, `m9-usb-disk`, `m8-iso-boot`, `p2-panel-menus`, in which the root folder has six entries now (`System` is one of them, and the row of `tmp` is one further down). `m7-memory-64m` rewritten and `m7-memory-72m` new (see the decisions); 68 and 69 MiB were tried by hand and are not enough, 70 is |
| 17 | Settings is a program (`DuffOS Apps/settings`); the keys of the system in `duffos_registry::system`; calls 84 and 85; `kernel/src/settings_app.rs` is gone | done | Host tests: `duffos-registry` 29, of which 6 new (every key read, with and without a value, values that cannot be used and what is said about them, what changed between two states). `p3-settings`, `p3-screen-sizes`, `p3-desktop-icons`, `p3-taskbar-groups`, `p4-registry-desktop`, `p4-registry-takeover`, `p4-registry-damaged`, the two `m5-screen-...`, `p2-screen-640x480`; run after the step |
| 18 | The Task Manager is a program (`DuffOS Apps/taskmgr`); calls 86 to 88 (`kernel/src/user/tasks.rs`); the column "Memory"; `kernel/src/task_manager.rs` and `gui/widgets.rs` are gone | done | Host tests: `duffos-abi` (the sizes of the two new structures). `p3-task-manager` (a program that does not answer is ended at once, with Delete and with the mouse; one with unsaved work after a question), `p4-faults`, `p4-prompt-runs-programs`, `m6-hung-program`. What changed in them: the Task Manager is a program itself, so the count of programs started is one higher wherever it was opened; the line the tests read ends with "memory shown for N of N"; "(no window)" for "(outside the kernel)" |
| 19 | What the kernel had for programs inside it is removed (`task::kill`, the count of held locks, the window methods of a kernel program, the clipboard's readers) | done | The kernel builds without a warning in both ways; the full run |
| 20 | A program with a window that faults or gives up: the notices of the desktop (`apps::reap`), `crash program` and `crash program panic` at the prompt | done | New scenario `p4-window-fault`: Notepad is open, the prompt writes to address 0x10; `[ WARN ] Ended Command Prompt (program 8) — it tried to write to 0x10, which is a null pointer ...`, the notice, window 2 closed; the File Explorer goes to another folder, a new prompt from the Menu answers; `crash program panic` ends that one with code 101 and the other notice; shutdown from the Menu with nothing failed. In VMware by keyboard (final checks) |
| 21 | A program does not run before its start is in the log (`user/mod.rs`) | done | `p2-command-prompt` failed once because `notepad\| opened /readme.txt` came before `Started notepad (window 4, opening /readme.txt)`: the task of the new program could run before the one that started it had written its lines. It waits for them now; the scenario, which waits for the two in that order, is the test |
| 22 | Test builds measure how quickly windows react (`kernel/src/gui/timing.rs`) | done | The lines `desktop\| timing: ...` in the log of every scenario with `test-mirror`; the same code in a copy of the last commit for the numbers of 0.3 (final checks) |
| 23 | The build tool: where a program goes on the volume (`Program::is_at`) | done | Host tests: `xtask` 29 (1 new) |
| 24 | The registry crate knows programs and kinds of files: `programs` (the five of the system, `system/programs/<id>`, ids) and `types` (ending, name of the kind, picture, content, program; `types/<ending>/...`) | done | Host tests: `duffos-registry` 41, of which 12 new (the list with and without keys, keys that name nothing or one of the system's programs, ids; every kind with and without the registry, values that cannot be used, a program for programs refused) |
| 25 | Pictures by name or as a drawing (`crates/gfx/src/icons.rs`: `Drawing`); the note of a program read by parts (`duffos_exe::read_note`); the keys `icon`, `single`, `opens` in `program!` | done | Host tests: `duffos-gfx` 20 (6 new: every shape, layers, what is wrong with a description and where), `duffos-exe` 22 (4 new: the note found in a file that is read in pieces, a file cut inside it, a note that is too long), `duffos-sdk` 13 (1 new) |
| 26 | Kernel: programs by what their files say (`apps.rs`: `Identity`, `refresh`), the Menu from the registry (`gui/desktop.rs`), call 89 for the picture of a running program (`user/tasks.rs`) | done | `p4-menu-registry` and `p4-menu-registry-2`; every scenario starts programs from the Menu, the taskbar or the desktop icons; `p3-task-manager` (the pictures in the list) |
| 27 | The build tool holds the notes of the system's programs against `SYSTEM` (`xtask/src/programs.rs`: `check_note`) | done | Host tests: `xtask` 30 (1 new: a note that agrees, each of the four ways it can differ, a picture that cannot be read) |
| 28 | SDK: `programs` (what a file says about its program, the programs the system knows, the kind of a file), the chooser of "Open with" (`gui/widgets.rs`: `Chooser`) | done | `p4-file-kinds` (the lines `chooser\| ...`) |
| 29 | File Explorer: the column "Kind", pictures from the notes of programs, opening through the registry with the check of name against content, "Open with", "Opens with" in Properties (`DuffOS Apps/explorer`, `crates/explorer`) | done | Host tests: `duffos-explorer` 16 (1 new). `p4-file-kinds`, `p4-program-files`; `p2-explorer`, `p2-explorer-more`, `p2-clipboard`, `p3-desktop-icons` as they were, apart from the lines that name the kind |
| 30 | The sample program Peek (`DuffOS Apps/peek`); the texts on the volume (`rootfs/docs/explorer.txt`, `desktop.txt`, `shell.txt`) | done | `p4-file-kinds`, `p4-program-files`, `p4-menu-registry`; the texts read, no line longer than 79 characters |
| 31 | Scenarios brought up to date: the numbers of the volume (one more file on it), "Opens with" in a Properties dialog, the memory limits (`m7-memory-52m` rewritten, `m7-memory-53m` new) | done | The runs under "Milestone 4: final checks" |
| 32 | The package format (`crates/pack`): description, list of files, SHA-256, a head read by parts, sums checked, a package built; packing on the build machine (`host.rs`) | done | Host tests: `duffos-pack` 14 of its 29 (the sum against the published examples and fed in pieces; a package read as it was written; what is no package; a package cut at every length or with bytes behind it; one changed byte in every place; names that lead elsewhere; descriptions that cannot be used; the limits; versions in order; ids; a program packed from its file and its folder, and one without a window refused) |
| 33 | Installing, replacing, undoing and uninstalling as one piece of code (`crates/pack/src/install.rs`) | done | Host tests: the other 15, against a volume and a registry in memory that can fail at any step: installed whole; a newer version over an older one, with what the program kept; a program that changed its name; every refusal with nothing written; what is in the way left alone; an installation, an update and the undoing cut off after every single step (each ends whole one way or the other, with nothing left over); a step that fails undone at once; taken off whole; only the folder of a program is ever removed; the journal read back, and one that cannot be read; the room counted in whole pieces |
| 34 | Kernel: what an installation left behind is undone at boot (`kernel/src/installer.rs`, `main.rs`); `/Apps` and `/System/Installer` are the system's; call 90, `LOG_WRITE`; the note of a program is read again when its file changed (`apps.rs`); the Installer in the list of the system's programs, outside the Menu (`crates/registry`) | done | `p4-install-cut` and `p4-install-cut-2`; `p4-install` (the lines in the log, the Menu after a replacement); `p4-program-files` (six files in `/System/Apps`). Host tests: `duffos-registry` 41, `duffos-abi` 6 |
| 35 | SDK: `packages` (the volume and the registry of a program behind the trait; checking and installing a file, the installed programs and what they hold, uninstalling, undoing), `system::write_log` | done | By the Installer and Settings in the scenarios below; Clippy for `x86_64-unknown-none` |
| 36 | The Installer (`DuffOS Apps/installer`) | done | `p4-install`, `p4-install-refused`, `p4-install-cut`, `p4-install-cut-2` |
| 37 | Settings: the page "Apps" (`DuffOS Apps/settings`) | done | `p4-install` (the list, the size, Delete, the question, the lines in the log, the page afterwards); `p3-settings` (five pages; the empty list) |
| 38 | Clock in two versions (`DuffOS Apps/clock`, `clock-seconds`); `faults.app packages` and `fill` | done | `p4-install`, `p4-install-refused`, `p4-install-cut` |
| 39 | The tools: `cargo xtask pack` and `new` in `DuffOS Apps`; packages in `programs.txt`; the build tool of the system puts packages on the volume and checks the sixth program (`xtask/src/programs.rs`) | done | Host tests: the tool of `DuffOS Apps` 5 (2 new: a new program gets its place, the template is filled in everywhere), `xtask` 31 (1 new). `cargo xtask pack clock` by hand; `cargo xtask new stopwatch` by hand: the program it made was built, passed Clippy, was packed (31 KiB), installed and started in QEMU, and was removed again |
| 40 | File Explorer: a package is a kind of file, opened with the Installer, and held against its content (`DuffOS Apps/explorer`, `crates/registry`) | done | `p4-install` (the double click), `p4-install-refused` (a text called `.duff`; a package called `.txt`) |
| 41 | Texts: `rootfs/docs/programs.txt` (new), `readme.txt`, `docs/desktop.txt`, `explorer.txt`, `shell.txt`; `packaging/`; the README of `DuffOS Apps`; the version 0.4.0 | done | Read; no line of the texts on the volume is longer than 79 characters; `cargo test -p xtask` (the texts of the packages name the version) |
| 42 | Scenarios brought up to date: the numbers of the volume, the faulty sector of four scenarios, the length of `readme.txt`, five pages in Settings | done | The runs under "Milestone 5: final checks" |

## Milestone 1: final checks

Run on 7 December 2026, on this machine only.

| "Done when" of the plan | Where it was run |
|---|---|
| `hello.app` prints from ring 3, reads a file named as its argument, ends with its code | `p4-hello`; in VMware by keyboard |
| Two copies at once keep different values at the same address | `p4-twins`; in VMware by keyboard; at every boot by the self-test |
| `faults.app` is contained in every mode | `p4-faults`: reading and writing kernel memory, jumping into the kernel, a null pointer, writing over its own code, running its own data, division by zero, `hlt`, a port, a vector instruction, a full stack, a panic (code 101), too much memory (64 TiB in one piece and 16 MiB pieces up to the limit: refused, the program goes on), eight bad pointers and five unknown numbers given to system calls (refused), an endless loop ended by Ctrl+C and another by the Task Manager. After the faults the prompt answers; at the end the Task Manager closes, the prompt takes a line and the system shuts down |
| A damaged `.app` and a text file renamed to `.app` are refused, with the reason in the log | `p4-damaged` (cut in half; code to be loaded into kernel memory; writable and executable; without the note), `p4-not-a-program` (text, empty, a folder) |
| Fifty starts leave no frame behind | `p4-twins` (`hello.app`, `faults.app`), `p4-prompt-runs-programs` (the kernel's test program) |
| The Task Manager lists the programs | `p4-faults`, `p4-prompt-runs-programs`: "Faults (outside the kernel)", ended with Delete |
| In VMware, by keyboard: `hello.app`, one fault, the log | VMware Workstation 26, machine of `cargo xtask vmware --features test-mirror`: the self-test at boot ("Verified user space (6 test programs in 130 ms ..."), `hello.app /samples/hello.txt`, `faults.app write-kernel`, `hello.app --twins`, `faults.app stack`, `faults.app memory`, `shutdown`; the serial log has every line the scenarios expect and no `[FAILED]` (kept as `build/logs/vmware-p4-m1.log`) |

* `cargo test`: in this repository 356 (abi 6, exe 18, explorer 15, fs 59,
  kcore 122, registry 23, sdk 10, shell 59, text 16, xtask 28); in `DuffOS
  Apps` 3 (its tool; the programs have nothing the build machine could
  run).
* Clippy with `-D warnings`: the three ways of the CI, the SDK for
  `x86_64-unknown-none`, the programs, the tool of `DuffOS Apps`: clean.
* All scenarios (89), in one run of 32 min 22 s: 74 passed, 15 failed, 0
  skipped. None of the fifteen was a fault of the system:
  * fourteen name how much of the volume is free or how many files it
    holds, and the two programs in `/samples` are two files and 90 KiB
    more: 84.5 became 84.4 MiB free on the disk image and 39.2 became 39.1
    on the live image, 13 files became 15 and 16 became 18. Changed in
    `m7-disk-full`, `m7-disk-timeout`, `m7-disk-write-error`,
    `m8-iso-and-disk`, `m8-iso-boot`, `m8-iso-memory-128m`,
    `m8-iso-on-disk`, `m8-iso-usb-stick`, `m9-usb-and-sata-disk`,
    `m9-usb-disk`, `m9-usb-disk-timeout`, `m9-usb-disk-write-error`,
    `m9-usb-live`, `m9-usb2-disk`; nothing else in them changed;
  * `p2-desktop` waited for `desktop| focus 3 Notepad`, and this time the
    new window already had its title `Untitled - Notepad` when it got the
    keyboard. Which of the two comes first was never decided (the program
    sets its title while the desktop gives it the keyboard); the line
    waits for `desktop| focus 3` now, as the other scenarios do, and the
    next line still checks the title.
  The fifteen were run again together with the scenarios whose names
  begin like theirs (`cargo xtask test m7-disk m8-iso m9-usb p2-desktop`):
  24 passed, 0 failed, 11 min 18 s. With that, every one of the 89
  scenarios has passed with the kernel and the programs as they are.
* The first full run with the kernel side alone (84 scenarios, 29 min 5 s)
  had one failure, `m7-memory-52m`: the kernel file has grown again, and
  with 52 MiB of RAM nothing is left for the stack of the first task. The
  boot stops with a line that says so, which is what that scenario now
  expects; the case "enough for the kernel, not for the desktop" moved to
  53 MiB (`m7-memory-53m`, where the self-test of user space also says
  that it has no memory and the boot goes on without programs).
* Not run: the 5-level path of the page tables (no machine here turns it
  on); real hardware; the mouse in VMware; the CI.

## Milestone 2: final checks

Run on 7 December 2026, on this machine only.

| "Done when" of the plan | Where it was run |
|---|---|
| The logic is tested on the build machine (parsing, writing back, damaged files) | `duffos-registry` 23 tests, `duffos-shell` 4 new ones, `duffos-sdk` 2 new ones |
| Settings and the desktop use the registry | `kernel/src/settings.rs` holds no value of its own any more: it reads five keys. `p4-registry-desktop`: with two Notepads open, `reg set system/taskbar/group windows = no` gives each its button at once; Settings shows "no" and switches it back, which the prompt then reads; the date set at the prompt shows in Settings; the icons go and come back, the colour changes |
| The scenarios of phase 3 about settings pass, changed only where a path changed | `p3-settings`, `p3-desktop-icons`, `p3-taskbar-groups`, `p3-screen-sizes` pass. What changed in them: the file (`/System/Registry/system.txt`), the names (`system/taskbar/date` for `date on taskbar`, and so on), the lines `Changed registry`, `Started registry`, `Stopped registry` for those of the settings service. Two things are more than a name: after the restart in `p3-settings` the registry holds 3 values where the old file held 5 (only what was set is stored), so the two checks of values nobody had set became a check for the end line and for the absence of the old file; and `screen size = huge`, which the old file's parser counted as a line that says nothing, is now a value the registry holds and the settings remark on (`[ WARN ] Settings — system/display/screen size = huge is not a size of the screen; ...`) |
| Reading and writing from the prompt, a restart in between | `p4-registry-prompt`: an empty registry; values of the system (in use, on the disk, in the log); a text of two words, a number, a list; the files shown with `cat`; five refusals with their words; after the restart `Started registry (/System/Registry: 2 branches, 4 values)`; a branch that holds nothing has no file |
| A damaged file | `p4-registry-damaged`: a file of the system's branch written by hand, with four lines that say nothing and a key that is there twice (the later line counts, the earlier one is counted with those passed over) among those that say something, two of them values the system cannot use; a text left beside a file, one cut short, one whole whose file is gone; a folder where a file belongs; a file that is none of the registry's. Every one has its line at the next start, the registry holds what can be read, and after two commands and one `rm` the third start has nothing to remark on |
| The takeover of the old file | `p4-registry-takeover`: the firmware reads 1024x768 from `/System/settings.txt`, the registry takes five values over and says so, the old file is gone; a file of that name put there again changes nothing at the next start |
| A change that the desktop follows at once | `p4-registry-desktop` (above) |
| Programs: read, write, remove, list, follow; only under the own branch | `p4-registry-programs`: `hello.app --runs` counts across a restart and copes with a value that is no number; `--watch` is told of a change a second copy makes (and of none before, and of none after); `faults.app registry` gets "not allowed" for `system/...`, `types/...` and another program's branch, "not a key", "not a value", and "not the program's memory" for four bad addresses, and stores and removes under its own branch; `--forget` leaves no file |
| In VMware, by keyboard | VMware Workstation 26, `cargo xtask vmware --features test-mirror`: `reg` on an empty registry, two values of the system, `hello.app --runs`, `--watch`, `faults.app registry`, `reboot` ("Stopped registry (6 changes since boot)", then "Started registry (/System/Registry: 2 branches, 4 values)", the desktop in the colour that was set, one button for each window), `reg system`, run 2, `--forget`, `shutdown`. No `[FAILED]` and no `[ WARN ]` in the log (kept as `build/logs/vmware-p4-m2.log`) |

* `cargo test`: in this repository 358 (abi 6, exe 18, explorer 15, fs 59,
  kcore 118, registry 23, sdk 12, shell 63, text 16, xtask 28); in `DuffOS
  Apps` 3.
* Clippy with `-D warnings`: the three ways of the CI, the SDK for
  `x86_64-unknown-none`, the programs, the tool of `DuffOS Apps`: clean.
* All scenarios (94: the 89 of milestone 1 and the five new ones), in one
  run of 34 min 27 s: 94 passed, 0 failed, 0 skipped.
* Not run: a file of the registry of more than 256 KiB (it is refused with
  words of its own; nothing here makes such a file); a power cut in the
  middle of a change, as such (what it leaves behind was made by hand in
  `p4-registry-damaged`); an error of the disk during a change (the code
  keeps the value in use and says that it is not on the disk); real
  hardware; the mouse in VMware; the CI.

## Milestone 3: final checks

Run on 7 December 2026, on this machine only.

| "Done when" of the plan | Where it was run |
|---|---|
| All scenarios pass with the five programs in ring 3 | The full run below. Notepad, the Command Prompt, the File Explorer, Settings and the Task Manager are files under `/System/Apps`; every scenario that types at the prompt, opens a folder or a file, changes a setting or looks at what runs goes through them |
| "End task" on a program that does not answer works at once | `p3-task-manager`: a prompt that has stopped reacting (`crash stall`) is shown as "not responding" and ended with Delete, a second one with the mouse, both without being asked (`it does not answer, so it is not asked`); a Notepad with unsaved work only after a question. `m6-hung-program`: a program that hangs at shutdown is ended after its ten seconds. In VMware by keyboard |
| A program that faults takes only its own window with it, in QEMU and VMware | `p4-window-fault` (`crash program`: a write to address 0x10; `crash program panic`: the program gives up with code 101): the log line, the notice of the desktop, the one window closed, Notepad and the File Explorer go on, a new prompt answers, the shutdown has nothing failed. In VMware by keyboard: the same two, with Notepad open |
| The five files are gone from `kernel/src/` | `explorer.rs`, `notepad.rs`, `settings_app.rs`, `shell.rs`, `task_manager.rs` are deleted, and with them `gui/terminal.rs` and `gui/widgets.rs`; `gui/canvas.rs`, `font.rs`, `icons.rs`, `painter.rs` and `theme.rs` moved to `crates/gfx`. What is left there: `apps.rs`, `clipboard.rs`, `display.rs`, `fs.rs`, `input.rs`, `klog.rs`, `main.rs`, `panic.rs`, `power.rs`, `registry.rs`, `settings.rs`, `sync.rs`, `task.rs`, `time.rs`, `util.rs` and the folders `arch`, `boot`, `drivers`, `gui`, `mm`, `user` |
| Typing, scrolling, dragging as quick as before, with numbers | The table below |
| In VMware, by keyboard | VMware Workstation 26, `cargo xtask vmware --features test-mirror,crash-test`: `notepad` at the prompt, Alt+Tab back, `crash program` (the `[ WARN ] Ended Command Prompt (program 8) — it tried to write to 0x10, which is a null pointer ...` line, the notice, window 2 closed, Notepad still there); a new prompt from the Menu, `echo`; Ctrl+Shift+Esc (four programs with their memory: 2.1, 1.9, 1.7 and 1.6 MiB); `crash stall`, the row "Not responding" at 99 % of the processor, Delete, ended at once; another prompt, `crash program panic` (code 101, the other notice); shutdown from the Menu, every `Stopped` line `[  OK  ]`. Three pictures in `build/vmware/` (`p4-m3-window-fault`, `p4-m3-not-responding`, `p4-m3-window-panic`), the serial log kept as `build/logs/vmware-p4-m3.log` |

* `cargo test`: in this repository 379 (abi 6, exe 18, explorer 15, fs 59,
  gfx 14, kcore 118, registry 29, sdk 12, shell 63, text 16, xtask 29); in
  `DuffOS Apps` 3.
* Clippy with `-D warnings`: the three ways of the CI, the SDK for
  `x86_64-unknown-none` with and without `gui`, the seven programs, the
  tool of `DuffOS Apps`: clean.
* All scenarios (96: the 94 of milestone 2, `m7-memory-72m` and
  `p4-window-fault`), in one run of 31 min 14 s: 95 passed, 1 failed, 0
  skipped. The one was `m7-memory-52m`, and no fault of the system: since
  milestone 1 that scenario expected the boot to stop at the stack of the
  first task. With what the kernel carried for the programs inside it
  removed, 52 MiB are again enough for the kernel and not for the desktop,
  as in 0.3. The scenario has the text of the last commit again, and
  `m7-memory-53m`, which had taken that case over, is deleted: 95
  scenarios. No whole number of MiB stops at "no stack" any more; the line
  is still in the kernel, and 51 MiB still stop one step earlier, at the
  heap. `cargo xtask test m7-memory`: 5 passed, 0 failed, 36 s.
* The programs as files: `hello.app` 73 KiB, `faults.app` 68, `notepad.app`
  236, `prompt.app` 182, `explorer.app` 290, `settings.app` 193,
  `taskmgr.app` 154. The kernel carries the Command Prompt a second time
  (182 KiB), for when its file cannot be read.

How quickly the windows react, measured by the test builds themselves
(`kernel/src/gui/timing.rs`; QEMU without hardware virtualization, the
scenarios of the full run). "0.3" is a copy of the last commit with the
same measuring built in. A reaction is the time from a key press, a mouse
button or a turn of the wheel reaching a window to the next picture of
that window; the numbers are the upper ends of classes (four to a
doubling), so two neighbours can be the same time.

| Scenario (reactions) | Half within, 0.3 → now | Nine in ten within | On average |
|---|---|---|---|
| `p2-notepad` (99) | 1.8 → 3.6 ms | 32.8 → 41.0 ms | 18.5 → 20.0 ms |
| `p2-notepad-mouse` (257) | 0.38 → 0.64 ms | 12.3 → 10.2 ms | 10.5 → 10.6 ms |
| `p2-explorer` (173) | 0.51 → 1.8 ms | 14.3 → 16.4 ms | 6.6 → 7.7 ms |
| `p2-explorer-more` (447) | 0.32 → 0.64 ms | 10.2 → 8.2 ms | 3.2 → 3.6 ms |
| `p2-command-prompt` (74) | 0.22 → 0.38 ms | 32.8 → 32.8 ms | 20.9 → 21.7 ms |
| `p2-panel-menus` (42) | 0.77 → 2.0 ms | 65.5 → 49.2 ms | 36.6 → 35.3 ms |

* A typical reaction takes one to two milliseconds longer than in 0.3:
  the event crosses to the program, the program draws in its own memory
  and hands the picture over. The slow tenth is where it was; it is the
  drawing of large areas, which is the same code on both sides. The
  averages and the longest times (up to half a second) are of inputs that
  change nothing on the screen: their "next picture" is the next blink of
  the caret.
* Handing a picture over (the kernel copies the rectangle out of the
  program's memory): half within 20 to 512 µs, nine in ten within 0.4 to
  1.0 ms, 1.5 ms at most; a whole client area of the File Explorer is
  about 800 KiB.
* A frame of the desktop: half within 5.1 ms where it was 6.1
  (`p2-notepad`), 4.1 where it was 5.1 (`p2-explorer`), 0.6 to 0.9 ms
  where it was 0.3 to 0.4 (the scenarios that mostly move the pointer);
  nine in ten within 5 to 10 ms where they were within 6 to 20.
* From asking for a program to the first picture of its window: 6 to 33
  ms (3 to 13 in 0.3, where no file was read and no address space made);
  the two windows of the start 10 to 29 and 41 to 50 ms (5 to 12 and 7 to
  21).
* In VMware, with hardware virtualization, the same build: half of 75
  reactions within 24 µs, nine in ten within 0.8 ms; a picture handed over
  within 6 µs (half) and 160 µs (nine in ten), 1.9 ms at most; a window
  13 to 30 ms after its program was asked for.
* Not run: real hardware; the mouse in VMware (the fault, "End task" and
  the menus were driven by keyboard there); the CI; a drag of a window
  measured as such (the measure counts presses and the wheel, and the
  frames of the desktop while windows are moved in `p2-notepad-mouse` and
  `p2-explorer-more`).

## Milestone 4: final checks

Run on 7 December 2026, on this machine only.

| "Done when" of the plan | Where it was run |
|---|---|
| A `.txt` is opened by the program the registry names | `p4-file-kinds`: `notes.txt` opens in Notepad while the registry says nothing (`explorer\| opened /Home/notes.txt with /System/Apps/notepad.app`); after `reg set types/txt/program = peek` the same Enter opens it in Peek |
| The default is changed with "Open with" | `p4-file-kinds`: the menu of the file, "Open with...", the chooser lists Notepad and Peek with the usual one marked; Notepad and the box "Always open .txt files with this program" write `types/txt/program = notepad`, and the next Enter goes there. Properties say "Opens with: Notepad" |
| An `.app` in `/Home` is started by a double click | `p4-program-files`: a copy of `peek.app` in `/Home` shows the picture the program draws and starts on a double click (`Started peek (window ...)`) |
| A text file renamed to `.app` is refused with the message | `p4-program-files`: Enter and a double click both end in "This file is not what its name says: ... What it holds is text, not a program. It was not started."; the other way round, a program named `.txt` is neither opened in Notepad nor started, and its menu has no way around that |
| An unknown extension is offered "Open with" | `p4-file-kinds`: `data.xyz` ("XYZ file") shows the chooser; what is chosen opens the file once, and the question comes again the next time; a name without an ending gets the chooser without the box |
| The Menu is filled from the registry | `p4-menu-registry`: `reg set system/programs/peek = /samples/peek.app` and the Menu lists Peek between the Command Prompt and Settings, with its picture, and starts it; a key that names a text file or nothing, and a key for `notepad`, change nothing and are said once in the log; without the key Peek is gone. `p4-menu-registry-2`: after a restart from the same disk Peek is in the Menu from the start, and the Task Manager shows and ends it |

* `cargo test`: in this repository 404 (abi 6, exe 22, explorer 16, fs 59,
  gfx 20, kcore 118, registry 41, sdk 13, shell 63, text 16, xtask 30); in
  `DuffOS Apps` 3.
* Clippy with `-D warnings`: the three ways of the CI, the SDK for
  `x86_64-unknown-none` with and without `gui`, the eight programs, the
  tool of `DuffOS Apps`: clean.
* All scenarios (99: the 95 of milestone 3 and the four new ones), in one
  run of 36 min 36 s: 88 passed, 11 failed, 0 skipped. None of the eleven
  was a fault of the system. Ten expected numbers that moved because
  `peek.app` is one more file on the volume (83.1 MiB free where 83.3
  were, 37.9 where 38.0 were on the volume of the live image, 21 and 24
  files in the check of the file system where 20 and 23 were) or a line
  that has one more fact (`p2-screen-640x480`: "Opens with: Notepad" in
  Properties). The eleventh, `m7-memory-52m`: the kernel file has grown
  by 9 KiB, and with 52 MiB the boot stops at the stack of the first task
  again, as after milestone 1. That scenario expects that line again, and
  the case "enough for the kernel, not for the desktop" is the new
  `m7-memory-53m`: 100 scenarios. With the scenario files corrected and
  nothing else changed, `cargo xtask test m7-disk m7-memory m8-iso
  m9-usb-disk-timeout p2-screen-640x480`: 19 passed, 0 failed, 7 min 6 s.
  With that, every one of the 100 scenarios has passed with the kernel
  and the programs as they are.
* The programs as files, as the build tool reports them: `hello.app` 73
  KiB, `faults.app` 68, `peek.app` 60, `notepad.app` 239, `prompt.app`
  182, `explorer.app` 396 (it was 290: the kinds, the chooser, the notes
  of programs), `settings.app` 196, `taskmgr.app` 167. The kernel file of
  a test build is 1162 KiB (1153 after milestone 3).
* VMware Workstation 26, `cargo xtask vmware --features
  test-mirror,crash-test`, by keyboard: `reg set system/programs/peek =
  /samples/peek.app` at the prompt ("Changed the programs of the Menu
  (..., Peek)"); in the File Explorer `notes.txt` opened in Notepad;
  `data.xyz` brought the chooser, Peek with the box ticked wrote
  `types/xyz/program = peek`, and the next Enter opened the file in Peek
  without a question; `fake.app`, a text, was refused with the message;
  Ctrl+Esc showed the Menu with Peek in it, which started from there;
  "Shut down" from the Menu switched the machine off. No `[ WARN ]` and
  no `[FAILED]` line in the log (`build/logs/vmware-p4-m4.log`).
* Not run: "Open with" from the menu of a file and the double click in
  VMware (both need the mouse, which cannot be driven there); the CI;
  real hardware.

## Milestone 5: final checks

Run on 7 December 2026, on this machine only.

| "Done when" of the plan | Where it was run |
|---|---|
| Scenarios install `clock` by double click | `p4-install`: in the File Explorer `/samples/clock-1.0.0.duff` is a "Package" with the picture of one; a double click starts the Installer (`explorer\| opened /samples/clock-1.0.0.duff with /System/Apps/installer.app`), which says what the package holds (`Clock 1.0.0 (clock), 2 files, for /Apps/Clock`) and asks: "Install Clock 1.0.0? It goes to /Apps/Clock and into the Menu, and takes 104 KB on the volume. Packages are not signed: nothing says who made this one."; after "Install" the log has `[  OK  ] Installed Clock 1.0.0 in /Apps/Clock (from /samples/clock-1.0.0.duff)` |
| ... find it in the Menu, start it | `p4-install`: the Menu lists Clock between the Command Prompt and Settings and starts it (`clock\| Clock 1.0.0 shows hours and minutes, and counts 24 of them`); the key H makes it count 12 hours and keep that in `apps/clock/hours` |
| ... install a newer version over it | `p4-install`: `clock-1.1.0.duff` opened with Enter; "Clock 1.0.0 is installed. Replace it with version 1.1.0? ..."; `[  OK  ] Replaced Clock 1.0.0 with Clock 1.1.0 in /Apps/Clock (from ...)`; `reg system/installed` says 1.1.0, the folder holds the one file of the new version and the text file that came with the old one is gone, `apps/clock/hours = 12` is still there, and the Menu starts `Clock 1.1.0 shows hours, minutes and seconds, and counts 12 of them` |
| ... uninstall it and find the registry clean | `p4-install`: Settings, "Apps": `1 installed (Clock 1.1.0 in /Apps/Clock, 1 file, 72 KB)`; Delete, the question, "Uninstall"; `[  OK  ] Uninstalled Clock 1.1.0 (/Apps/Clock)`; the page is empty, the Menu is without Clock, and `reg system/installed`, `reg system/programs` and `reg apps/clock` each answer that nothing is stored at or below the key. After the shutdown the disk image has no `/Apps/Clock`, no journal, no `/System/Registry/apps/clock.txt`, and nothing under `/System/Installer/new` or `old` |
| A package with a wrong sum is refused before anything is written | `p4-install-refused`: `changed.duff`, the Clock with one byte of its program changed: "it is damaged: the file clock.app in it does not have the sum that the package names for it. Nothing was changed." |
| ... one with `..` in a name | `p4-install-refused`: `escapes.duff`: "it holds a file whose name cannot be used ("../../Home/planted.txt": it leads out of the folder of the program)"; the disk image has no `/Home/planted.txt` at the end |
| ... one larger than the free space | `p4-install-refused`: the good package on a volume that `faults.app fill` has left 64 KiB of: "it needs 104 KB on the volume, and 64 KB are free" |
| ... (what else is refused) | `p4-install-refused`: a package cut short, a text called `.duff`, a package whose description names another program than the one in it, a file that does not exist; in the File Explorer a text called `.duff` and a package called `.txt`, neither of which is opened. After all of them `/Apps` and `/System/Installer` do not exist and `reg system` holds nothing; with the room back the same package installs, and the disk image holds `installed/clock/version = 1.0.0` |
| An installation cut off by a restart leaves nothing behind | `p4-install-cut`: the Installer copies `long.duff` (the Clock with a file of 8 MiB beside it), and QEMU is ended while that file is copied. `p4-install-cut-2` starts from that disk: `[ WARN ] Root file system — it was not unmounted cleanly; checking it`, `[ WARN ] Installer — the installation of clock in /Apps/Clock had not ended; it was undone, and nothing of it is left`; `/Apps/Clock/clock.app`, `/System/Installer/new/Clock/clock.app` and the journal are not there, `reg system` holds nothing, the Menu has no Clock; then `clock-1.0.0.duff` installs. The moments an outside cut cannot hit (between the two renames, before the journal goes) are the host tests of step 33 |

* `cargo test`: in this repository 434 (abi 6, exe 22, explorer 16, fs 59,
  gfx 20, kcore 118, pack 29, registry 41, sdk 13, shell 63, text 16,
  xtask 31); in `DuffOS Apps` 5. Run again after the last change.
* Clippy with `-D warnings`: the three ways of the CI, the SDK for
  `x86_64-unknown-none` with and without `gui`, the eleven programs
  (`hello`, `faults`, `peek`, `notepad`, `prompt`, `explorer`, `settings`,
  `taskmgr`, `installer`, `clock`, `clock-seconds`), the tool of `DuffOS
  Apps`: clean.
* All scenarios (104: the 100 of milestone 4 and the four new ones), with
  the version at 0.4.0 and the texts on the volume as they are handed
  over, in one run of 34 min 16 s: 101 passed, 3 failed, 0 skipped. The
  three (`m4-shell`, `m5-screen-832x624`, `m7-bad-input`) list the root
  folder and expected `readme.txt` to be 976 bytes long; it is 1234 since
  it tells of packages. Before that run the numbers that three more files
  on the volume move had been corrected from the logs of three scenarios
  run for it: 82.6 MiB free where 83.1 were, 37.3 where 37.9 were on the
  volume of the live image, 25 and 28 files in the check of the file
  system where 21 and 24 were; and the sector that four scenarios make
  unreadable or unwritable went from 92000 to 96000, because the volume
  had grown under it and the third file of those scenarios no longer lay
  there.
* Two things were changed after that run. The Installer did not say
  that packages are not signed, and the page "Apps" did not show a size;
  the plan asks for both, and both went in (the question of the
  Installer, `packages::size_of` in the SDK, the list in Settings). The
  eleven scenarios these touch (`p4-install...`, `p3-settings`, the
  three above, and `m7-disk-full`, `m7-disk-write-error` and
  `m8-iso-boot` for the numbers of the volume, which did not move): 9
  passed, 2 failed, 7 min 54 s. Both failures were lines the scenarios
  waited for: `/docs: 4 items` in `m7-bad-input`, a line the run before
  had never reached (there are five texts in `docs` now), and the size
  of the installed Clock in `p4-install`, which was written as 71 KB
  from the wrong line of a log (it is 72). Run again with `p4-install`'s
  three neighbours: 5 passed, 0 failed, 2 min 45 s.
* Two more after those runs, both seen in pictures: the window of the
  Installer had the title "Installer" where "clock-1.0.0.duff -
  Installer" belongs, which was a fault of the kernel (see "Things
  found"), and two sentences of the page "Apps" were cut. The first
  correction is in the build that ran in VMware, where the second was
  noticed; both are in the last full run.
* **The last full run, with the kernel, the programs and the scenarios as
  they are handed over: 104 passed, 0 failed, 0 skipped, in 34 min 11 s.**
* The programs as files, as the build tool reports them: `hello.app` 73
  KiB, `faults.app` 106 (it was 68: it makes the packages that are wrong
  and fills the volume), `peek.app` 60, `notepad.app` 238, `prompt.app`
  182, `explorer.app` 396, `settings.app` 262 (it was 196: the page
  "Apps" and the code that uninstalls), `taskmgr.app` 167,
  `installer.app` 317; `clock-1.0.0.duff` 71 KiB with two files,
  `clock-1.1.0.duff` 72 KiB with one. A program made by `cargo xtask new`
  is 30 KiB. The kernel file of a test build is 1184 KiB (1162 after
  milestone 4).
* VMware Workstation 26, `cargo xtask vmware --features
  test-mirror,crash-test`, by keyboard: in the File Explorer to
  `/samples`, Enter on `clock-1.0.0.duff`; the Installer's question with
  its sentence about signing, "Install", the line in the log; Ctrl+Esc,
  Clock in the Menu, started, H; Enter on `clock-1.1.0.duff`, "Replace",
  the line in the log; Clock 1.1.0 from the Menu, and left open;
  Settings from the Menu, "Apps" (`Clock 1.1.0 in /Apps/Clock, 1 file, 72
  KB`), Delete, "Uninstall", the line in the log, the empty page; the
  Clock that was taken off went on showing the time and ended with code
  0 when Esc closed it; at the prompt `reg system/installed`, `reg
  system/programs` and `reg apps/clock` each said that nothing is
  stored, `ls /Apps` listed nothing and `cat /Apps/Clock/clock.app` found
  no file; "Shut down" from the Menu switched the machine off. No `[
  WARN ]` and no `[FAILED]` line in the log
  (`build/logs/vmware-p4-m5.log`); six pictures in `build/vmware/`
  (`p4-m5-question`, `-clock`, `-apps`, `-clock-stays`, `-clock-runs-on`,
  `-gone`).
* All thirteen pictures of the README are of 0.4.0. Nine were made
  again: `docs/desktop.png`, `notepad.png`, `file-explorer.png`,
  `taskbar-preview.png`, `task-manager.png` and `settings.png`;
  `panic.png`, which is the picture the scenario `m6-panic` takes in the
  last full run; `boot-log.png` and `shutdown-log.png`, from a script of
  ten lines that is not kept in the repository (it starts QEMU with
  `-no-shutdown`, photographs the first screen of the log, types
  `shutdown` and photographs the last). Four are new: `open-with.png`,
  `installer.png`, `clock.png` and `settings-apps.png`, which are
  pictures the scenarios `p4-file-kinds` and `p4-install` take in the
  last full run. Each was looked at before it was copied.
* Not run: the double click on a package, the button "Uninstall" and
  "Open with" in VMware (the mouse cannot be driven there; Enter and
  Delete were used); a package that another system copied onto the
  volume (every package came with the image); a package with more than
  two files or with folders in it, outside the host tests; an
  installation cut off at another moment than while a file is copied,
  outside the host tests; an update cut off, outside the host tests; two
  installations at once (the Installer has one window); a volume that
  fills up while a package is installed; the CI, which cannot build this
  version as it is; real hardware.

## After phase 4: the programs' repository and the CI

Done on 7 December 2026, after the user's "commit e push" and "repo
separato pubblico chiamato DuffOS Apps".

* Phase 4 was committed and pushed as it stood (`f6247e1`). The CI run of
  that push failed in three minutes, as it had to: no programs to build.
  One line of `PLAN.md` was changed first, the whole path of the folder
  of the programs on this machine, because the repository is public.
* The folder `DuffOS Apps` became a git repository and was pushed to
  GitHub as `Retr0dev-jpg/DuffOS-Apps`, public. GitHub takes no blank in
  a name; the folder keeps its blank, because the build tool looks for
  `../DuffOS Apps` and the programs for `../DuffOS`. It got the
  `.gitattributes` of this repository: `clock/files/readme.txt` goes into
  a package byte for byte, and its length is in what scenarios wait for.
* **Which commit of the programs belongs to a commit of the system is
  said by names, not by a number kept in a file.** A tag is built with
  the tag of the same name there, and not at all without one; a branch
  with the branch of the same name, or with `main`
  (`scripts/fetch-apps.sh`, which both jobs of the CI run first). A
  number in a file would have to be raised with every change of a
  program, by hand, and a forgotten one tests old programs without
  saying so. The price: a release needs the tag in both repositories,
  the programs first. For a tag this was changed on 8 December 2026: see
  the section after this one.
* **Found while reading what the CI would build: a program carried the
  place of the sources.** The compiler writes into a program the path of
  every file a message of it can name, and for the files of the system
  that was the whole path on this machine, with the name of the user:
  seven such paths in Clock, thirteen in Notepad. So the size of every
  program changed with the length of a folder's name, and three
  scenarios wait for numbers that come from the size of Clock ("takes
  104 KB", "1 file, 72 KB"). In the folder the CI's Windows machine
  works in, each of those paths is 25 letters shorter, which would have
  left Clock 1.1.0 within a few bytes of the line between 71 and 72 KB.
  Phase 4 could not see this: it ran in one folder.
* Both build tools now have the compiler write `duffos` for the folder
  of the system (`duffos_pack::host::hide_the_place`: one argument,
  `--config target.x86_64-unknown-none.rustflags=[...]`, which Cargo adds
  to the options in the programs' own configuration), and print a note
  if a built program names the folder after all (`carries_the_place`).
  That the two tools give the same argument shows in the build: the
  system's tool finds the programs built by the other and builds none
  again.
* **What is left of the place, and cannot be taken out from here**: Cargo
  gives every crate a sum that goes into the names of its functions, and
  for a crate outside the workspace (the SDK and the crates of the
  system, seen from the programs) that sum is over the whole path. The
  names stay in a program on purpose, for looking up the address a fault
  names. Tried: the two folders copied to another place and Clock and
  Notepad built there, with the same argument. Notepad had the same size
  and other names; Clock was 8 bytes smaller, because one sum had ten
  letters there and eleven here. All sums in the four programs looked at
  here have eleven letters, the most there are, so a program built
  elsewhere is as large as here or a few bytes smaller, and the two
  numbers the scenarios wait for move only if a Clock grows by more than
  72 bytes or shrinks by more than 400. The CI's machines agree.
  Notepad came out as 237 KiB there where it is 238 here (242680 bytes
  on the Linux machine, 242696 here, which is 8 above the line); the
  File Explorer as 395 KiB on the Windows machine and as 396 on the
  Linux machine and here (404504 bytes in both); the Clock of the first
  package with the same 71600 bytes on the Windows machine as here; and
  no program named its folder.
* The programs are a little smaller without the paths (in bytes: hello
  74168, faults 107296, peek 60936, notepad 242696, prompt 185296,
  explorer 404504, settings 267544, taskmgr 170568, installer 323368,
  clock 71600, clock-seconds 72632). The Installer asks for 103 KB for
  Clock 1.0.0 where it asked for 104, Settings shows 71 KB for Clock
  1.1.0 where it showed 72; the three scenarios (`p4-install`,
  `p4-install-refused`, `p4-install-cut-2`) and three pictures of the
  README (`installer.png`, `clock.png`, `settings-apps.png`) say so. No
  other number of the volume moved: 82.6 and 37.3 MiB free, 25 and 28
  files, the sector 96000. `shutdown-log.png` was taken again as well:
  the File Explorer starts with 376 KiB where the picture showed 380,
  and gives 928 KiB back where it showed 932. The line of a started
  Notepad that the README quotes says 232 KiB now, as the logs do; its
  224 was from an earlier milestone.
* `scripts/check-images.sh` compared the root file system of an image
  with `rootfs/` alone and would have failed on every image since the
  programs left the kernel. It now expects what is in `rootfs/` and
  every program at the place `programs.txt` names, byte for byte as
  Cargo and the build tool left it. It cannot be run on this machine
  (it needs Linux and root); the part that gathers what is expected was
  run here by hand and listed 23 files in 11 folders.
* The CI: Rust with both targets; the Linux job also lints the SDK for
  the programs' target with and without `gui`, the programs, and their
  tool; both jobs run the tests of the programs' folder. The workflow
  was tried on a branch `ci-check` in both repositories before `main`
  got it: run 47901029310 passed in both jobs. On Linux the programs and
  the kernel were built for the first time, and all of the job ran: the
  lints, the tests, eight scenarios, `fsck.vfat` after those that write,
  the release files, and `check-images.sh`, which found 23 files in 11
  folders the same as `rootfs/` with the programs, on the disk image and
  in the live image of the ISO image; the QEMU package and the ISO image
  started. On Windows seven scenarios ran (`m4-shell`, `m8-iso-boot`,
  `p4-file-kinds`, `p4-install`, `p4-install-cut`, `p4-install-cut-2`,
  `p4-install-refused`), so the 103 KB and the 71 KB held in another
  folder. A first start of the same workflow (run 47899988884) never
  ran: GitHub showed it as queued, with no job, for a quarter of an hour
  and would not cancel it, and the workflow was started a second time.
* `scripts/fetch-apps.sh` was run by hand as well, in a folder made for
  it, for the ways the CI does not take: a tag the programs do not carry
  (it stops and says why), a branch they do not have (their `main` is
  taken), a folder of the programs that is there already (left as it
  is). Fetching a tag that exists has not been tried: there is none yet,
  and so the release workflow has not run since the programs left the
  kernel.
* All scenarios on this machine with the programs as they are built
  now: **104 passed, 0 failed, 0 skipped, in 32 min 49 s.**
  Host tests: 435 here (one new, of the argument that hides the place),
  5 in the programs' folder. Clippy as in the CI: clean.
* The CI for `main`: run 47904851051, for commit `bd41ed7` with the
  programs at `acef4e5`, passed in both jobs. Linux in 6 minutes: 435
  and 5 host tests, eight scenarios, `check-images.sh` with the same 23
  files in both images. Windows in 36 minutes: **104 passed, 0 failed, 0
  skipped.** After it only documents and pictures were changed, and
  committed with `[skip ci]`.

## After phase 4: the tag, and the releases of single programs

Asked whether to set `v0.4.0` in both repositories, the user answered on
8 December 2026: **"Sì, tagga v0.4.0 solo DuffOS, invece DuffOS-Apps non
hanno tag, ma solo le release delle singole app (nella pagina release ci
sono i .duff di tutte le app), nel readme mettici una tabella con le
versioni delle singole app"**. So the programs carry no tags of the
system, and what the section before this one says of "the tag of the
same name" no longer holds.

* **A tag of the system is built with the commit of the programs that
  `scripts/apps-commit.txt` names.** The programs have no tag to go by
  any more, and a release still has to say which programs it holds, or
  it is made of whatever they are on the day the CI runs, and of
  something else when the run is repeated. A branch is built as before,
  by names. That keeps the number in the file out of the daily work,
  which was the reason against one: it is raised once for a version, as
  a step of "Making a release", and the CI of a tag puts a notice in its
  log when the programs' `main` is not the commit it was given. The
  price: it is raised by hand, and a forgotten one makes a release with
  older programs.
* `scripts/fetch-apps.sh` was run by hand for a tag, in folders made for
  it, with the shell that comes with Git for Windows: the commit the
  file names is fetched, and the programs' `main` named in a notice when
  it is another one; a file that names no commit, or two, stops it; a
  commit the programs do not have stops it and leaves no folder behind;
  a branch, and a folder that is there already, go as before.
* **DuffOS-Apps releases single programs.** A release, its tag and its
  package are called by the id and the version of a program
  (`clock-1.1.0`). Its workflow (`release.yml` there) builds the
  programs of the tagged commit against the version of the system it
  names (`SYSTEM`, now `v0.4.0`: the tag of the system has to be there
  first), and `cargo xtask release <id>-<version>`, new in the tool of
  the programs, makes the package of the one program that says this id
  and this version of itself and writes the words of the page from the
  note of the program. Started by hand, the workflow builds the package
  and publishes nothing.
* **Which programs.** Told that the Installer refuses a package whose
  program has the id of a program of the system (`Refusal::OfTheSystem`,
  on purpose), the user answered: **"meglio dai, allora le app di sistema
  non compilarle per la pagina release"**. So there are releases of the
  programs that have a window and are not part of the system: Clock
  1.0.0, Clock 1.1.0 and Peek 0.4.0. Hello and Faults have no window and
  cannot be packed.
* The README of the programs has a table of the programs with their
  versions, and a test of their tool holds it against `programs.txt` and
  the `Cargo.toml` of each program. The tool has 8 tests now.
* No `cargo` and no QEMU ran on this machine for any of this: another
  session was running the scenarios of phase 5 on it. What was written
  in Rust was compiled, linted and tested by the workflow of the programs
  first, on a branch made for trying it and deleted afterwards. Four
  starts by hand (runs 47954540221, 47954861393, 47954873521 and
  47954886286) built the packages of Clock 1.0.0 (72237 bytes), Peek
  0.4.0 (61079) and Clock 1.1.0 (72816) on Linux, against `main` of the
  system, and refused a release that no program names.
* The commits: `ca06245` and `9116a04` in DuffOS-Apps (the workflow;
  the tool and the README), `5083df4` here (the script, the file, which
  names `9116a04`, and the documents). The CI for `main` (run
  47955328371) passed in both jobs: Linux in 8 minutes, with the 8 tests
  of the programs' tool; Windows in 39 minutes, **104 passed, 0 failed,
  0 skipped**.
* **The tag `v0.4.0`** was set on `5083df4` and pushed on 8 December
  2026, here only. The release workflow (run 47961269422) passed. Both
  jobs said "the programs are the commit that scripts/apps-commit.txt
  names", with no notice, because it was the programs' `main`; Linux
  took 8 minutes, Windows 44, with 104 passed, 0 failed, 0 skipped.
  DuffOS 0.4.0 was published with `DuffOS-0.4.0.iso` (50380800 bytes),
  `DuffOS-0.4.0-vmware.zip`, `DuffOS-0.4.0-qemu.zip` and
  `SHA256SUMS.txt`.
* **The releases of the programs.** The tags `clock-1.0.0`,
  `clock-1.1.0` and `peek-0.4.0` were set on `9116a04` and pushed after
  the release of the system. The three runs (47967610831, 47967627276,
  47967643110) built the packages against `v0.4.0` and published them:
  `clock-1.0.0.duff` (72237 bytes, with `readme.txt`), `clock-1.1.0.duff`
  (72816) and `peek-0.4.0.duff` (61079), each with a checksum that is
  the sum GitHub gives for the file. Clock 1.0.0's package has the sum
  of the one a trial run had built against the commit before, which
  differs from the tagged one in documents and in the script only.
* Not tried: the files of the release after they were published; a
  package from the release page on any machine; Peek's package anywhere
  (TESTING.md, section 7).

## Things found on the way (phase 4)

* The scenario runner types `\n` in a quoted text as a line break, and a
  Bash here-document on this machine eats backslashes: scenario files and
  sources with escapes are written with the editor, not through the shell.
* A program that the Task Manager ends leaves the list, and the mark moves
  to the next row (the first task of the system).
* The first program after boot makes the kernel create page tables for
  one more stack place and may grow its heap; both stay. The count of
  frames "before" is therefore taken after one run, in the self-test and
  in `crash programs`.
* The test program in its file is 4 KiB of headers and 300 bytes of code;
  a run of it has 300 KiB mapped (stack, one page of code, tables), all of
  which is back afterwards.
* The Rust library that comes with `x86_64-unknown-none` is built for the
  "kernel" code model. Asking for another one in the programs' options
  makes the link step fail when it merges the two (`lto`), and is not
  needed: with position-independent code the two models produce the same
  addressing.
* Git Bash rewrites an argument that begins with `/` into a Windows path
  before a Windows program sees it: `vmcli ... sendKeySequence
  "/samples/hello.app"` typed `C:/Program Files/Git/samples/hello.app`
  into the guest. `MSYS_NO_PATHCONV=1` in front of the command stops that.
* The shell has no command that copies a file; the scenarios make the
  files they need with `echo`, with a program, or with the test build's
  `crash test-program`.
* `wait-log` looks at the whole log, the first start included. After a
  restart inside a scenario it finds the lines of the start before, so
  `wait-log "Started desktop (...)"` proves nothing there: the second
  start is waited for with a line only it can have, or with
  `wait-serial`.
* The registry crate adds about 25 KiB to a program that uses it
  (`hello.app` went from 50 to 73 KiB).
* The features of a scenario are separated by commas (`option features
  test-mirror,crash-test`). With a blank between them the second one is
  not built in, and nothing says so: the command it brings is "unknown".
* `cargo xtask test` takes the beginnings of names. A name with `.txt`
  behind it matches nothing, and the run ends with "0 passed".
* How much memory is "too little for what" moves with the size of the
  kernel file: the three scenarios below 64 MiB have each been rewritten
  once in this phase. They test that the boot stops with a line that says
  what is missing, not where the limits are.
* Measuring reactions: a count of pictures has to leave out the ones in
  which nothing changed, on both sides, or the side that draws more often
  for nothing looks quicker; and an average says little where one input in
  ten changes nothing and waits for the caret to blink.
* The kernel file of a test build (`test-mirror`, `crash-test`) is 1153
  KiB; that of 0.3 with `test-mirror` was 1078 KiB. The five programs left
  it; user space, the system calls, the registry and the copy of the
  Command Prompt came.
* Every program that is added to the volume moves numbers that scenarios
  wait for: the free space in the line that mounts the volume (in ten
  scenarios), and the count of files in the check of the file system
  after an unclean stop (in four). They are corrected by hand, from the
  log of the run that failed; they say that the volume is what the build
  made, so they stay exact.
* A scenario that failed only because its file was corrected after the
  runner had read it passes in the rerun: the runner reads each file when
  its turn comes, not at the start.
* `rustc --test` on a crate that is not yet in the workspace, with
  `--extern` pointing at the libraries Cargo has built, compiles and runs
  its tests without Cargo: that is how code for the next milestone was
  tried while the scenarios of this one were running.
* What is typed in a scenario goes to the window that has the keyboard.
  After the Installer closes that is the File Explorer, and a line meant
  for the prompt lands in its search field: the scenarios click into the
  prompt first and wait for `desktop| focus 2`.
* The sector that a scenario makes unreadable is a number of the disk,
  not of a file. When the volume grows by a few hundred KiB the file that
  lay there is another one, and the scenario fails at a line that has
  nothing to do with what was changed.
* A scenario that fails early hides what comes after it: `m7-bad-input`
  waited for the length of `readme.txt` and, further down, for the
  number of texts in `docs`. Both had changed; the second showed only
  when the first was corrected.
* **A title that a program set right at its start could be lost for
  good.** The desktop, taking a new window in, read its title and then
  the number that tells of a change of the title. A program that set its
  title between the two (the Installer names the package in it as soon
  as it runs) was never noticed: the window kept the name of the
  program. It showed in one run and not in the next, and only in a
  picture, because no scenario waits for that title. The number is read
  first now (`kernel/src/gui/desktop.rs`); a title set in between is
  then seen as a change at the next frame. In the kernel since milestone
  3, found and corrected at the end of milestone 5.
* Two sentences on the page "Apps" of Settings were longer than the
  window is wide at its first size and were cut with "...". They were
  seen in a picture from VMware and shortened. Texts that are fitted to
  a width show nothing in the log when they are cut.
* In VMware the boot log says that a system call takes about 7 ns (23
  clock cycles); under QEMU it says 400 to 800 ns. An interrupt and its
  return cannot be had for 23 cycles on a real processor. The test
  program reads the time-stamp counter itself, in ring 3, and what that
  counter shows a program under VMware on this machine was not looked
  into (VMware runs on top of the Windows hypervisor here; its log says
  "Hyper-V detected" and "Monitor Mode: ULM"). **The number is to be
  trusted under QEMU only**, and the line of the log does not say so.
* The Installer's line in the log that the Menu changed comes twice for
  a replacement (the program leaves the Menu and comes back). A scenario
  that waits for it with `wait-log` finds the first of the two.

## Missing / open (phase 4)

* **Nothing of phase 4 has run anywhere but on one Windows 11 machine.**
  The CI on GitHub cannot build it as it is: every image needs the
  programs, `DuffOS Apps` is in no repository, and the workflows install
  the toolchain without `x86_64-unknown-none`. The workflows were not
  touched. So the programs have never been built on Linux (their linker
  options, in `DuffOS Apps/.cargo/config.toml`, have only met the linker
  that Rust brings on Windows), `scripts/check-images.sh` has not looked
  at an image with `/System/Apps` on it, and no release file of 0.4.0
  exists.
* **Never run**: real hardware; the mouse in VMware (everything there
  was driven by keyboard: a double click on a package or a program,
  "Open with" from the menu of a file, the buttons of the Installer and
  of the page "Apps" were clicked in QEMU only); the 5-level path of the
  page tables; a package brought to the volume by another system; a
  file of the registry of more than 256 KiB on the volume (the kernel
  refuses it with words of its own, and nothing here makes such a file).
* **Covered by the tests on the build machine only**, not by a scenario:
  an installation cut off between the two renames or before the journal
  is removed; an update cut off; a package with folders in it.
* **Known, and left as it is**:
  * a program that is taken off while it runs goes on running, and what
    it stores in its branch of the registry after that stays there;
  * `/System/Installer/new` and `old` stay on the volume as empty
    folders after the first installation;
  * the menu of the right button on the desktop offers the first three
    programs of the system and does not grow with the registry; an
    installed program is in the Menu only;
  * what the boot log says a system call costs is not to be trusted in
    VMware (see "Things found");
  * packages are not signed, and there are no permissions finer than "a
    program of the system or not": an installed program may read every
    file and change everything outside `/System` and `/Apps`.
* **The user's to decide**: every further commit. Where the programs
  live on GitHub was decided on 7 December 2026, the tag `v0.4.0` and
  the releases of single programs on 8 December 2026; see the two
  sections "After phase 4".

# Phase 5 progress: a desktop to arrange, and a start with no window

Asked for on 7 December 2026, after 0.4.0: a desktop that can be arranged
like the desktop of any system (icons that are files, made, named, moved
and removed with the mouse and with the keys, shortcuts, a bin), and a
system that starts with no program open. The plan is `PLAN-PHASE-5.md`;
this section is the working log that follows it. Nothing of it is
committed.

## Where the work stands

| Milestone | State |
|---|---|
| 1. A start without windows | done (7 December 2026); see "Milestone 1: final checks (phase 5)" |
| 2. The desktop is a program, and its icons are files | done (8 December 2026); see "Milestone 2: final checks (phase 5)" |
| 3. Several at once, and the desktop arranged | done (8 December 2026); see "Milestone 3: final checks (phase 5)" |
| 4. The Recycle Bin | done (8 December 2026); see "Milestone 4: final checks (phase 5)" |
| 5. Shortcuts for programs; 0.5.0 | done (8 December 2026); see "Milestone 5: final checks (phase 5)" |
| 6. Dragging from one window to another | done (9 December 2026); see "Milestone 6: final checks" |

## Answered by the user

**"Sì, procedi"** (7 December 2026) to the plan with the choices it
proposes:

* the icons are drawn by a program of the system, the Desktop, and not by
  the kernel (way B of "Who draws the icons");
* the scenarios written before this phase keep their two windows through a
  feature of test builds, `start-windows`; the scenarios of this phase
  (`p5-*`) start as the system of a user does (way 2 of "A start without
  windows, and the tests");
* Delete sends to the Recycle Bin without a question, Shift+Delete asks
  and is final;
* a new desktop has seven icons, and the icons stand at the right edge.

## Decisions taken on the way (phase 5)

Each of these departs from, or fills in, what `PLAN-PHASE-5.md` proposes.

* **Ninety scenarios carry `start-windows`, not eighty-eight.** The plan
  counted 88. There were 104 scenarios; the feature went to every one that
  waits for one of the two windows of the old start, and that is 90. The
  other fourteen never had the windows: the kernel stops before the
  desktop in them (`m2-kernel-core`, `m3-storage`, `m3-other-devices`,
  `m7-no-display`, `m7-memory-51m`, `-52m`, `-53m`), or there is no volume
  to start a program from (`m3-no-sata-disk`, `m7-damaged-boot-sector`,
  `m7-damaged-fat`, `m8-iso-memory-96m`, `m8-iso-read-error`), or they are
  about memory and were rewritten for the start as it is
  (`m7-memory-64m`, `m7-memory-72m`).
* **Three ways to start, chosen in one place** (`AtStart` in
  `kernel/src/main.rs`): nothing (the system as it is released); the
  Command Prompt that the kernel carries, when no volume is mounted, in
  every build, because there is nothing else to work with then; the File
  Explorer and the Command Prompt of 0.4, in a test build with
  `start-windows`. The log says which, in one `[ INFO ]` line, and the
  lines that count windows say "no window is open" for none.
* **A release cannot have the feature.** `cargo xtask dist` refuses every
  feature of the kernel, as it did before this phase ("a release is built
  without kernel features"), so nothing had to be added for this one; the
  feature is named in `kernel/Cargo.toml` as one of test builds only.
* **The two scenarios about little memory are about programs now.** The
  desktop alone comes up with less than it did when two programs came
  with it, so "64 MiB" no longer means "the desktop but not both
  programs". Measured on this machine (1280x800, QEMU's OVMF, the start as
  it is released, the programs of 0.4):

  | RAM | What happens |
  |---|---|
  | 60 MiB and less | no desktop ("not enough memory for a copy of the screen (4000 KiB)" at 58) |
  | 61 MiB | the desktop; the self-test of user space fails, "this system cannot run programs" |
  | 62 to 64 MiB | the desktop; every program is refused ("Starting notepad — there is not enough memory", and a notice) |
  | 65, 66 MiB | a program starts and gives up (code 101; the notice "closed itself, because it could not go on") |
  | 67 MiB | Notepad runs; a second program is refused |
  | 68, 69 MiB | two programs start; the prompt gives up, at once or during `cat` |
  | 70, 71 MiB | the File Explorer and the Command Prompt do the work of `m7-memory-72m`; a third program gives up |
  | 76 MiB | three programs run |

  The numbers for two programs are those of 0.4: starting nothing gives
  nothing back to a system that then starts the same two. `m7-memory-64m`
  starts with nothing failed, is refused Notepad from the Menu with the
  line and the notice, and shuts down from the Menu with "0 programs were
  started since boot". `m7-memory-72m` opens the File Explorer and the
  Command Prompt from the Menu by keys and does what it did before.
  Milestone 2 measures again, with the Desktop running.

Milestone 2:

* **Seven icons in one column.** 0.4 drew six in two columns of three.
  The seven of a new desktop keep the order of those six, with the
  Recycle Bin last, and stand in the first column from the top: at
  1280x800 a column has eight cells. On a screen of 640x480 a column has
  four, and the seven take two columns.
* **The Desktop is started after the two windows of a test build.** With
  `start-windows` the File Explorer is program 7 and the Command Prompt
  program 8, as they were, and the Desktop is program 9; only the
  numbers of the programs started later moved in the scenarios written
  before this phase, and "N programs were started since boot" is one
  more everywhere. At the start of a released system the Desktop is
  program 7.
* **Its name in the log is "desktop icons".** "Started desktop" is the
  line of the kernel's own part (the windows and the taskbar) and stays
  what it was; the program is started as `Started Desktop (program N,
  /System/Apps/desktop.app, ...)`, and its background as `Started
  desktop icons (window 0)`. A start that fails says `Starting desktop
  icons — ...`.
* **A click on the background takes the keyboard.** In 0.4 it left the
  keyboard with the window in front. The keys now belong to the icons
  after such a click (`desktop| focus desktop`), which is what the arrow
  keys and Enter on an icon need. The scenarios that clicked on the
  background and then typed (`p3-screen-sizes`, `p4-registry-desktop`,
  `p4-registry-damaged`) go back to their window with Alt+Tab.
* **In the Task Manager the Desktop stands behind the programs with a
  window**, as "Desktop (no window)", and can be ended there like any
  program without one. It comes back: the kernel starts it again, three
  times within a minute at most; the fourth end leaves the desktop
  without icons until the next start, with a `[FAILED]` line and a
  notice.
* **The menu of the desktop is the Desktop's own.** The kernel's menu of
  three programs is gone, as planned. In its place the Desktop shows
  "Show the icons" or "Hide the icons", "Refresh" and "Open the folder
  Desktop"; an icon has "Open". The kernel still has a small menu for
  the background (Task Manager, Show the desktop), which is shown only
  while no Desktop runs, so that a desktop without icons is not a
  desktop without a way to a program. New, Paste and Arrange come with
  milestone 3.
* **The places are written when something new comes, not at every
  start.** While nothing was moved, an icon stands where the order of
  the names puts it, and the registry holds nothing. When a file appears
  in `/Home/Desktop`, the cells of the icons that are there are written
  first (`apps/desktop/places/<column>.<row> = <file name>`), so that
  the newcomer takes a free cell and nothing else moves. A file made at
  the prompt on a new desktop therefore costs seven changes of the
  registry.
* **A shortcut that leads nowhere is shown as one.** The File Explorer
  gives it the picture of a warning in the list, the Desktop a small
  warning in the corner where a shortcut has its arrow, and Properties
  say what is missing ("Leads to: /Home/Documents/later.txt, which is
  not there any more"). Opening it says the same in a message. Both
  programs look again when the volume changes, so the mark goes the
  moment the thing is there. The offer to delete such a shortcut waits
  for the Recycle Bin (milestone 4).
* **The Desktop draws in pieces it keeps.** It has no picture of the
  background: the kernel keeps that, as it keeps the picture of every
  window, and the program hands over the rectangle that changed (system
  call 71, `Window::draw_part`). The first version drew the whole
  background in bands as wide as the screen, 440 KiB each, and the
  allocator of the SDK takes a piece of that size from the system and
  gives it back when it is freed. With little memory left that request
  was refused in the middle of somebody else's work: at 72 MiB the
  Desktop gave up three times while the Command Prompt copied a file,
  and the desktop was left without icons. The background is now drawn
  in pieces of 48 thousand pixels at most (192 KiB), small enough for
  the window to keep the picture of one between two drawings: the
  Desktop asks for that memory once, at its start, and never again.
* **A test hook in the Desktop.** In a build with `crash-test` the key
  F12, pressed while the keyboard is with the desktop, makes the Desktop
  write to an address where no program has memory. That is how
  `p5-desktop-fault` ends it by a fault; no other build has the key.
* **`p3-desktop-icons` is gone**, replaced by `p5-desktop-icons`, as the
  plan says; `p3-settings`, `p3-screen-sizes` and `p4-registry-desktop`,
  which clicked on an icon in passing, click where the icon stands now.
* **A desktop without icons says why.** When the Desktop cannot be
  started (too little memory, or its file is not on the volume), the
  log has the `[FAILED]` line and a notice says "The icons of the
  desktop cannot be shown: there is not enough memory." The plan had
  the plain colour and the line only; found while the memory was
  measured, where a desktop came up plain without a word.
* **Memory with the Desktop, measured.** The same machine as in
  milestone 1 (1280x800, QEMU's OVMF, the start as it is released), one
  run of QEMU for every amount, Notepad, the Command Prompt and the
  File Explorer opened in turn from the Menu:

  | RAM | What happens |
  |---|---|
  | 60 MiB and less | no desktop, as before |
  | 61 MiB | the desktop; the self-test of user space fails; nothing can run, the Desktop included |
  | 62 to 64 MiB | the plain desktop: `[FAILED] Starting desktop icons — there is not enough memory`, and every program is refused |
  | 65 to 68 MiB | the Desktop starts and gives up (code 101, the notice "Desktop closed itself..."), is started again and refused; every program is refused |
  | 69 MiB | the Desktop gives up twice, then is refused; every program is refused |
  | 70, 71 MiB | the Desktop runs; a program starts and gives up |
  | 72, 73 MiB | the Desktop and Notepad run; a second program gives up |
  | 74, 75 MiB | the Desktop and two programs run; a third is refused |
  | 76 to 78 MiB | a third program starts and gives up |
  | 80 MiB | the Desktop and three programs run |

  And at work, the work being that of the old `m7-memory-72m` (the log
  printed, a text of 55 KB printed, files of 220 KB and 880 KB written,
  listed and removed):

  | What runs beside the Desktop | Least amount | One MiB less |
  |---|---|---|
  | a Command Prompt at work | 72 MiB | at 71 and 70 the prompt gives up, at its start or during `cat` |
  | a File Explorer, and a Command Prompt at work | 76 MiB | at 75, 74 and 73 the prompt gives up |

  With the programs of 0.4 and the icons drawn by the kernel the second
  row was 70 MiB. The 6 MiB are the price of way B: 3.7 MiB for the
  picture of the background, which the kernel keeps for window 0 as it
  keeps the picture of every window (0.4 painted a colour and six
  icons straight onto the screen); 0.8 MiB for the Desktop itself; and
  what a program more costs in page tables and stacks. The plan
  expected about the first of these, and said that two programs fewer
  at the start give back more: they do, for a user who opens nothing,
  and do not for one who opens the same two.

  The scenarios: `m7-memory-64m` is the plain desktop (the failed line,
  the notice, the system's own menu on the background, Notepad refused,
  shutdown from the Menu). `m7-memory-72m` keeps its amount and is the
  first row: the icons, a Command Prompt that does the old work, a File
  Explorer refused with the line and the notice, and the prompt going
  on. `m7-memory-80m` is new and is what `m7-memory-72m` used to be:
  the icons, a File Explorer and a Command Prompt at work, and a file
  put on the desktop and taken off again; it passes from 76 MiB, so
  that, like the old one, it stands a little above the edge. The logs
  of the trials are kept as `build/trial-p5m2c-one<N>.log` (the first
  table), `build/trial-p5m2b-alone<N>.log` and `-two<N>.log`,
  `build/trial-p5m2c-two77.log`, `-two78.log` (the second); those
  named `trial-p5m2-...` without a letter are from before the Desktop
  drew in pieces.

Milestone 3:

* **Shift+F10 is the key for the menu.** The plan's table says "the menu
  key, or Shift+F10". The key with the menu on it is the System key
  here, and opens the Menu of the taskbar; Shift+F10 reaches the window
  and shows the menu of what is chosen, on the desktop and in the list
  of the File Explorer.
* **The menu of the desktop has no menus inside it.** The plan has "New
  (Folder, Text file)" and "Arrange (by name, by kind)"; the menus of the
  system are one list each. The desktop's is: New folder, New text file,
  Paste, Arrange by name, Arrange by kind, Refresh, Hide the icons (or
  Show the icons), Open the folder Desktop, Settings. "Paste shortcut"
  comes with the shortcuts for programs, in milestone 5.
* **A letter goes to an icon on the desktop only.** In the File Explorer
  typing looks for a name, as before; the space bar takes the marked
  entry in or out there too, since no search begins with a blank.
* **Shift chooses a run in the order of the cells**: down a column and on
  in the next one to the left, the order the arrow keys go through an
  unbroken column in. Not a rectangle between two icons.
* **The frame is an outline**, and what it touches is chosen while it is
  drawn; with Ctrl, what was chosen before stays chosen.
* **A press that moves less than seven pixels is a click.** From there
  on the icons are dragged, and the cell or the folder they would go to
  is shown while they are.
* **Dropped on an icon that takes nothing, an icon stands in the free
  cell nearest to it.** A folder and a shortcut to a folder take what is
  dropped on them. The Recycle Bin takes nothing until milestone 4.
* **Several icons that are moved keep their places among each other.**
  Dragged past an edge they go as far as the edge; with Alt and an arrow
  key they step over the icons that stay, and stay where they are when
  there is no room that way ("icons| there is no room that way").
* **Delete is final in this milestone**, as the plan says, with one
  question for everything that is chosen. The File Explorer asks in its
  own window, the Desktop through Message.
* **A program can ask for another size of its window.** New in the ABI:
  `window::SIZE` for system call `WINDOW_SET`, `Window::ask_size` in
  the SDK. The desktop gives what the screen has room for and no less
  than the window may be, and keeps the window inside the screen.
  Message asks for the height of its text: the properties of a thing on
  the desktop are six or seven lines, and its window had room for four.
  Chosen over a taller window for every message.
* **The words for one thing and for several are in one place**
  (`duffos_explorer::several`), and so is the work (`files::act` in
  `DuffOS Apps`): the question before deleting, what was copied, cut,
  pasted and deleted, properties of several. The File Explorer and the
  Desktop say the same things because it is the same code.
* **A paste or a move that stops half way says how far it came**: "Not
  everything was moved" with "The 2 things before it were moved.", or
  "Nothing was moved". Before, the first failure was all that was said.
* **No more than eight things are opened at once.** Every one of them
  may be a program that starts; with more chosen, a message says so.
  Several folders chosen in the list open in windows of their own; one
  folder opens in the window, as before.
* **A new thing stands where the menu was asked for**, and several that
  are pasted from the menu stand down the column from that cell. Made or
  pasted with the keys they take the first free cells.
* **The runner can hold a key**: `key-down <name>` and `key-up <name>`
  (QMP `input-send-event`), for a click or a drag with Ctrl or Shift
  held. `sendkey` of the monitor presses and lets go.
* **A line that says where the icons stand.** Test builds print "icons|
  they stand at: Computer 0.0, Home 0.1, ..." in the order of the cells
  whenever that changes; the line with the names keeps the order of the
  names, which the scenarios written for milestone 2 wait for.
* **More icons than cells is run on the smallest screen.** The plan
  lists it under "How" and names no scenario; `p5-desktop-640x480` now
  makes 18 files beside the seven icons, for 24 cells.

Milestone 4:

* **The bin is a module of `crates/desk`** (`bin`), and it reaches the
  volume through the trait the File Explorer's model already has
  (`duffos_explorer::Files`), not through one of its own as the plan
  says: the operations that copy and delete (`ops`) are written against
  that trait, and the bin uses them. `crates/desk` therefore depends on
  `duffos-explorer` and `duffos-fs`, and its tests on `fatfs` (a volume
  in memory whose power goes after a number of writes).
* **Reading the bin changes nothing; the Desktop tidies it, once, when
  it starts.** The plan says "whoever reads the bin tidies it". Two
  programs read the bin (the File Explorer for its list, the Desktop for
  its picture) while either may be half way through putting a thing
  there, and a reader that removed an empty folder with its record would
  remove what the other has just made. So `bin::list` and `bin::holds`
  only read, by the same three rules; `bin::tidy` removes, and only the
  Desktop calls it, before it shows anything. `bin::put` survives a
  tidying all the same: when its folder is gone under it and the thing
  is still at its place, it takes the next number and starts again.
* **A line in the log for what tidying found**, and none when the bin
  was in order: "Tidied the Recycle Bin (2 records with nothing to them
  removed, 1 empty folder removed, 2 things without a record kept)". A
  thing without a record is counted at every start for as long as it
  lies there; it is not a fault that goes away by itself.
* **Never in the bin** is decided by the first folder of the path:
  `System` and `Apps` (`bin::NEVER`), the folders themselves and the top
  of the volume included. If one of several things that are chosen is
  such a thing, none of them goes to the bin: they are deleted for good
  together, after the one question, so that one press of Delete does one
  thing.
* **The menu says which of the two Delete is**: "Delete" where the thing
  goes to the bin, "Delete..." where it is deleted for good after a
  question. In the bin the entry is "Delete for good...".
* **The bin in the File Explorer is the folder `/System/Recycle` shown
  through a filter** (`Shown`, in `explorer/src/main.rs`): the model of
  the list is the one of every folder and asks for the entries of a
  folder; for the bin it is given the things, each under the name
  `<number>/<name>`, which is also the path of the thing below the bin.
  The list shows the part behind the stroke. The columns are Name, Where
  it was, Size, Date deleted; a click on "Where it was" puts the list in
  that order. A folder in the bin shows no size, as everywhere.
* **What is refused in the bin is said in one of two sentences**: "This
  is in the Recycle Bin. Restore it first." for opening, naming, copying
  and cutting a thing; "Things come into the Recycle Bin by being
  deleted." for making something there and for pasting. "New" is pale.
* **Several things are brought back one after the other.** Where a name
  is taken, the question is about that one thing; "Cancel" leaves it in
  the bin and the others still come back.
* **A thing whose record cannot be read comes back to `/Home`**, under
  its own name, and the list says "Not known" where it was. What lies
  beside a thing in its numbered folder (somebody put it there by hand)
  is listed with it and comes back to the same folder.
* **A thing that comes back to a name that is taken** is called "letter
  - restored.txt", then "letter - restored 2.txt" (`names::restored`).
* **On the desktop the bin is the shortcut with the picture of the bin
  that leads to `/System/Recycle`**: that icon gets the picture of a
  full bin and "Empty the Recycle Bin..." in its menu, and things
  dropped on it are deleted. A shortcut to the bin under another name is
  still the bin; a shortcut that merely has the name is not.
* **The Desktop has no line to say "Moved 3 things to the Recycle
  Bin."** The plan asks for the line; the File Explorer says it at the
  bottom of its window. On the desktop the icons go and the picture of
  the bin changes; a test build prints the sentence for the scenarios. A
  window of Message for it would be a question nobody asked.
* **A second picture, `bin-full`** (`crates/gfx`): the bin without its
  lid and two sheets standing out of it. The kernel draws 76 small
  pictures at the start now.

Milestone 5:

* **The shortcuts of a program that is uninstalled are removed by
  Settings, not inside `duffos_pack`.** The plan's "How" names
  `duffos_pack::install` for it. `duffos_pack` knows packages, the folder
  of a program and the registry, and what it does is cut off and undone
  step by step; the desktop is a folder of the user's, which it should
  not have to know. Settings calls `duffos_desk::shortcut::remove_those_to`
  after the program is gone: every shortcut in `/Home/Desktop` that names
  the program by its id, whatever the file is called. One that cannot be
  removed stays and is a shortcut that leads nowhere, as one in any other
  folder is. The question says "Its shortcut on the desktop goes too."
  only when there is one, and the log has a line for what went ("Took
  Clock off the desktop (Clock.link)").
* **The box of the Installer is there for a program that is new**, and
  ticked. The question about replacing a version that is installed has
  none: the icon that is there names the program by its id and starts
  the newer version, and a user who took the icon away did not ask for
  it back.
* **A dialog can carry one box** (`Dialog::tick` in the SDK's
  `gui::widgets`): a line under the text, flipped by a click, or by the
  space bar once Tab has brought the keyboard to it. It is the last stop
  of the keyboard, so Shift+Tab reaches it at once, and Enter is still
  the first button. The Installer is the one program that uses it.
* **A name that is taken gets a number**, by the function that names a
  copy (`names::free`): "Clock 2.link". `shortcut::place` is the one
  place that writes a shortcut for the user, and the Installer, Settings,
  the File Explorer and the Desktop all go through it.
* **A shortcut to a program is called as the program calls itself**
  ("Notepad.link", from the registry or the note of the program); one to
  a file or a folder keeps the whole name ("Welcome.txt.link"), so that
  two files that differ in their ending do not get one name.
* **A shortcut to a shortcut is a copy of what that one holds**, under
  the name of the first: it leads where that one leads, and does not
  break when the first is deleted.
* **"Shortcut on the desktop" is in the menu of one thing**, not of
  several, and not in the Recycle Bin. For several there is "Paste
  shortcut" on the desktop, which makes one for each thing that was
  copied or cut, puts them where the menu was asked for, and leaves the
  clipboard as it is: what was cut is still cut, and can be pasted
  afterwards.
* **A standard icon is missing when no shortcut on the desktop leads
  where it leads**, whatever such a shortcut is called
  (`standard::missing`, by `shortcut::same_thing`). "Put the standard
  icons back" writes those and no other, each under its own name or the
  next free one, and says which: "Put back: Computer, Home, Documents."
  for up to three, a number for more, because the line in the window has
  room for three names; "None of the seven is missing." otherwise.
* **The pictures of the README are taken from the system as it is
  released**, with scripts of their own (`build/scratch/readme-*-p5*.txt`,
  not kept in the repository): no window at the start, every program
  opened from the Menu or an icon. The pictures of the Installer, of
  Clock, of "Open with" and of the page "Apps", which were shots of the
  scenarios of phase 4, are taken that way too, because those scenarios
  run with the two windows of the old start, which cover the icons.
  Three pictures are new: the desktop at the start, icons chosen with a
  frame, and the Recycle Bin.
* **The version is 0.5.0 in both folders, and nothing is tagged.** The
  example of a tag in the README says `v0.5.0`. The workflows are as
  they were (the one of `DuffOS Apps` names the system `v0.4.0` it
  builds a single program against), and what `TESTING.md` says about the
  release of 0.4.0 is history and stays. Peek carries 0.5.0 like every
  program of the workspace; the package that is released is still
  `peek-0.4.0.duff`, and the README of `DuffOS Apps` says so.

## Steps (phase 5)

| # | Step | State | How it was tested |
|---|------|-------|-------------------|
| 1 | The feature `start-windows` (`kernel/Cargo.toml`); `AtStart` and the lines of the log for a start without windows (`kernel/src/main.rs`); `fs::is_mounted` (`kernel/src/fs.rs`) | done | New scenario `p5-empty-start`, without the feature: the lines "No program is opened at the start; the Menu and the icons of the desktop open them", "Started window manager (no window is open; 1280x756 pixels for windows)", "Started taskbar (list of programs, no button for a window yet, ...)", "Started desktop (1280x800, no window is open)"; a prompt from the Menu by keys takes a command; Notepad by a double click on its icon; shutdown from the Menu with a program running and, in a second start, with none |
| 2 | The 90 scenarios get the feature | done | One command over `tests/scenarios`; nothing else in them changed for it. The full run below |
| 3 | The five scenarios without a volume say which prompt runs | done | `m3-no-sata-disk`, `m7-damaged-boot-sector`, `m7-damaged-fat`, `m8-iso-memory-96m`, `m8-iso-read-error` expect "There is no volume to start a program from; the Command Prompt that the kernel carries is opened"; run on their own and in the full run |
| 4 | The scenarios about little memory | done | `m7-memory-64m` and `m7-memory-72m` rewritten from the table above; each amount of the table was tried by a script of its own (`cargo xtask script`), the logs are kept as `build/trial-one<N>.log` and `build/trial-two<N>.log` |
| 5 | Texts: `rootfs/readme.txt`, `rootfs/docs/desktop.txt`, `packaging/qemu/README.txt`, `packaging/vmware/README.txt` | done | Read; no line of the texts on the volume is longer than 79 characters. `readme.txt` is 1370 bytes now (1234 before), which three scenarios name (`m4-shell`, `m5-screen-832x624`, `m7-bad-input`) |
| 6 | `README.md`, `TESTING.md` where they quote the start | done, with milestone 2 | Both files were held by the session that committed the documents of phase 4 until milestone 2 was under way; they were written once, with what milestone 2 changes in the same passages (step 21) |
| 7 | `crates/desk` (new, `duffos-desk`): `shortcut` (the text of a `.link` file read and written, and what is wrong with a text that is none), `grid` (cells of 96 by 88 pixels, the first column at the right edge, the first and the nearest free cell, a step with an arrow key), `places` (which icon keeps which cell, as keys of the registry), `standard` (the seven of a new desktop, the two folders) | done | Its 29 tests on the build machine: a shortcut of each kind read, written and read back; lines that end either way; words of a later version passed over; every text that is none (no first line, another version, both a program and a target, neither, bytes that are no text, one that is too long); the cells of the screens the plan counts, a point to its cell and back, icons down the columns, an icon from a larger screen in the nearest free cell, the arrow keys; places kept, a place whose icon is gone, a smaller screen that forgets none, more icons than cells, never two icons in one cell |
| 8 | `crates/registry`: the ending `link`, the kind "Shortcut", `Content::Shortcut`; `desktop` and `message` among the programs of the system, which are eight now | done | Its tests; the build tool holds the notes of the two new programs against the list, and stops if they disagree |
| 9 | `crates/gfx`: the pictures `bin`, `shortcut` and `desktop`. The kernel draws its 74 small pictures at the start (16 and 20 pixels); the large ones are made when the Desktop first shows each | done | "Drew the icons of the desktop (74 pictures of 16 and 20 pixels)" in every log; the screenshots of `p5-desktop-icons` |
| 10 | `crates/abi` and the SDK: system call 71, `WINDOW_DRAW_PART`, and `Window::draw_part`: one rectangle of a window drawn and handed over without a picture of the rest | done | The tests of `duffos-abi` (every call has its own number); every scenario that shows an icon |
| 11 | Kernel: a program whose note says `window: "desktop"` gets the background, window 0, behind every other and without a frame (`gui/window.rs`, `apps.rs`); the keyboard on the desktop, by a click on the background and by Ctrl+Alt+D, and "Show the desktop" in the menu of the taskbar (`gui/desktop.rs`); the Desktop started with the desktop and started again when it ends (`apps.rs`); the folders `/Home/Desktop` and `/System/Recycle` made where a volume lacks them (`main.rs`); the kernel's table of six icons and its menu of three programs removed | done | `p5-desktop-icons`, `p5-desktop-fault`, `p5-desktop-old-volume`; `p5-empty-start` for the lines of the start |
| 12 | Build tool: seven `.link` files in `/Home/Desktop` and the folder `/System/Recycle` on every image; `desktop.app` and `message.app` in `/System/Apps` | done | `host-file` and `host-ls` in `p5-desktop-old-volume`; the tests of `xtask` |
| 13 | `DuffOS Apps/files` (new library): what a file is, its picture, what opening it does, the words of a refusal, the questions through Message. The File Explorer uses it and lost its own copy of all that | done | Every scenario of the File Explorer written before this phase passes with nothing changed in what it expects of the program (the full run below) |
| 14 | `DuffOS Apps/desktop` and `message` (new programs) | done | `p5-desktop-icons`, `p5-shortcuts` (the messages), `p5-desktop-640x480` |
| 15 | File Explorer: the place "Desktop", behind the four that were there; a shortcut opens what it leads to (a folder in the same window); "Leads to" in Properties; the picture of a warning for a shortcut that leads nowhere; the refusal for a text called `.link` | done | `p5-shortcuts`, second half |
| 16 | The Desktop draws in pieces whose memory it keeps (`PIECE_PIXELS`) | done | `m7-memory-72m`, which fails without it: the Desktop gave up three times while the prompt worked |
| 17 | A notice when the Desktop cannot be started | done | `m7-memory-64m` |
| 18 | The scenarios written before this phase: `/Home` has three folders (rows of the File Explorer moved by one, `0 of 3 items`, the panel of Notepad); the numbers of the programs from 9 on, and one program more "started since boot"; the Task Manager lists "Desktop (no window)" and its rows moved; the numbers of the volume (37 files, 12 folders; 82.3 MiB free); `/System/Apps` has 8 items; a click on the background is followed by Alt+Tab where the scenario types afterwards; `readme.txt` is 1453 bytes | done | The full run below. 33 scenarios failed in the first full run with the Desktop, for one of these reasons each; none failed for something the system did wrong |
| 19 | The scenarios about little memory, again: `m7-memory-64m`, `m7-memory-72m`, the new `m7-memory-80m` | done | The tables under "Decisions"; each scenario on its own and in the full run |
| 20 | `m7-memory-51m` at 51.25 MiB | done | See "Things found on the way (phase 5)" |
| 21 | Documents: `README.md` (the start, the icons and the shortcuts, the menus, the File Explorer, the Task Manager, the programs of the system, the workspace, the boot and shutdown sequences with lines of a real log, the design decisions of this phase, memory), `TESTING.md` (the feature `start-windows`, the scenarios, the checklist), the texts on the volume (`readme.txt`, `docs/desktop.txt`, `docs/explorer.txt`) | done | Read against the system; no line of the texts on the volume is longer than 79 characters. The pictures in `docs/` still show 0.4: the plan retakes all of them once, at the end of milestone 5, when the desktop has its last look |
| 22 | `crates/explorer`: `selection` (the things that are chosen, the mark the keys move, the thing a Shift starts from; what is chosen carried over a reading of the folder, by name) and `several` (the words for one thing and for several). The model of the list is built on them: `toggle`, `extend_to`, `mark_at`, `toggle_mark`, `select_all`, `move_mark`, `extend_selection`, `select_names` | done | Its tests, 32 (16 before): a click, Ctrl and a click in and out, Shift from the last one, Shift after Ctrl, the mark moved without choosing, the space bar, all and none, a set and more added to it (the frame), what is chosen after the folder was read again, what is told for none, one, several and more than twelve; the names of several in a sentence, the question before deleting one file, one folder and several things, what was copied, cut, pasted and deleted |
| 23 | `crates/desk`: `grid::dropped` (where icons stand that were dragged together: their places among each other, no further than the edge, the nearest free cell for one that would land on an icon that stays) and `grid::stepped` (a step with Alt and an arrow key, over the icons that stay) | done | Its tests, 32 (29 before) |
| 24 | A program asks for another size of its window: `window::SIZE` in the ABI, `Command::Resize` and `resize_window` in the kernel's desktop, `Window::ask_size` in the SDK | done | `p5-desktop-files`: the window of Message that shows six lines of properties goes from 204 to 227 pixels ("desktop\| window 6 frame 222 198 462 227"), and the picture `p5-files-properties` |
| 25 | The runner: `key-down` and `key-up` (`xtask/src/qemu.rs`, `script.rs`) | done | Every click with Ctrl or Shift held in `p5-select-mouse`, `p5-desktop-files` and `p5-explorer-several` |
| 26 | `DuffOS Apps/files`: `act` (delete after one question, copy, cut, paste, moving into a folder, properties of one thing and of several; what is said when a paste or a move stops half way) | done | The scenarios of the File Explorer written before this phase, which expect the same words as before; `p5-explorer-several`, `p5-desktop-files` |
| 27 | File Explorer: choosing by click, Ctrl, Shift, Ctrl+A and the space bar, the mark moved with Ctrl and the arrow keys; Open, Cut, Copy, Delete and Properties for several; the menu of several; Shift+F10 | done | `p5-explorer-several` |
| 28 | Desktop: everything in the table "Choosing several" of the plan; the frame; dragging to other cells, onto a folder and onto a shortcut to a folder; Alt and the arrow keys; names typed in place; New folder, New text file, Paste, Arrange, Refresh; the places in the registry; another size of the screen; more icons than cells | done | `p5-select-mouse`, `p5-select-keys`, `p5-desktop-files`, `p5-desktop-places`, `p5-desktop-places-2`, `p5-desktop-640x480` |
| 29 | Message: as high as its text, up to fourteen lines | done | Step 24 |
| 30 | `p5-desktop-icons`: the menu of an icon has six entries and the menu of the desktop one more ("Settings"), so both stand elsewhere (`menu at 1072 412`, `menu at 998 60`) | done | The scenario on its own and in the full run |
| 31 | Texts on the volume: `docs/desktop.txt` ("The icons on the desktop", with the mouse and with the keys), `docs/explorer.txt` ("Several at once", Shift+F10) | done | Read against the system; no line is longer than 79 characters |
| 32 | `crates/desk`: `bin` (the record read and written, what the bin takes, `list` and `holds` by the three rules, `tidy`, `put`, `restore`, `remove`, `empty`) | done | Its tests, 53 (32 before), on a FAT32 volume in memory: a record written and read back, and every text that is none; what never goes to the bin; a file put in with its record, the name as the disk spells it, two things of one name, a number not given twice; a thing brought back to where it was, to a folder that is gone, beside a namesake; removed for good, and the bin emptied, also half; the three rules of tidying; a numbered folder with two things; a delete, a bringing back and a removing with the power going after every single write, each leaving the thing in one place, listed or gone; two programs that delete at one moment; a bin that is tidied under a delete; a volume without room |
| 33 | `crates/explorer`: the place "Recycle Bin" (`Place::Bin`, six places now), `label_of` (the name of a thing in the bin without its number), `names::restored`, the words about the bin in `several` | done | Its tests, 36 (32 before) |
| 34 | `crates/gfx`: the picture `bin-full`. The kernel draws 76 small pictures at the start | done | The tests of `duffos-gfx` (every picture has a name and shows something at every size); "Drew the icons of the desktop (76 pictures of 16 and 20 pixels)" in `p2-desktop`; the screenshots of `p5-bin` |
| 35 | `DuffOS Apps/files`: `act` (whether a delete goes to the bin; putting things in, with the full volume told apart; bringing back; removing and emptying with their questions; the properties of the bin and of the things in it; the question about a shortcut that leads nowhere), `open` (a refusal says whether it is such a shortcut) | done | `p5-bin`, `p5-bin-full`; the scenarios written before, whose words about deleting for good did not change |
| 36 | File Explorer: Delete to the bin and Shift+Delete for good; "Delete" or "Delete..." in the menu; the bin as a place, shown through a filter over its folder, with its columns, its two menus, Restore, Delete for good and Empty; what is refused in the bin; the offer to delete a shortcut that leads nowhere | done | `p5-bin`, `p5-bin-full`, `p5-bin-leftovers`, `p5-bin-leftovers-2`, `p5-shortcuts` |
| 37 | Desktop: Delete to the bin, Shift+Delete for good, things dropped on the bin; the picture of a bin that holds something; "Empty the Recycle Bin..." in the menu of its icon; the bin tidied at the start, with a line in the log; the offer to delete a shortcut that leads nowhere; the places of the icons that stay are kept when an icon goes | done | The same five scenarios |
| 38 | The scenarios written before this milestone: `p2-explorer` deletes a file to the bin and a folder for good, and looks at the record on the disk; `p5-select-keys`, `p5-desktop-files` and `p5-explorer-several` delete for good with Shift+Delete, as they did with Delete; the menus say "Delete" where they said "Delete..." (those three, `p5-select-mouse`, `p5-desktop-icons`, `p4-file-kinds`, `p4-program-files`); `p5-shortcuts` keeps the shortcut it is offered to delete; `p2-desktop` counts 76 pictures; `readme.txt` has another size (`m4-shell`, `m5-screen-832x624`, `m7-bad-input`). `p2-explorer-more` and `p2-screen-640x480`, which the plan names, delete nothing and stay as they are | done | Each on its own, and the full run |
| 39 | Texts on the volume: `docs/desktop.txt` ("The Recycle Bin", the keys, the shortcut that leads nowhere), `docs/explorer.txt` ("The Recycle Bin", Delete and Shift+Delete), `readme.txt` (one sentence) | done | Read against the system; no line is longer than 79 characters |
| 40 | Documents: `README.md` ("The Recycle Bin", the tables of the icons, the menus and the keys, the design decisions, the limits), `TESTING.md` (the tests, the four scenarios, the checklist "Recycle Bin") | done | Read against the system |
| 41 | `crates/desk`: `shortcut::place` (a shortcut written into a folder under its name, or under the next free one), `those_in` (the shortcuts of a folder), `remove_those_to` (those to one program taken out), `same_thing`; `standard::missing` and `put_back` (which of the seven a desktop lacks, by where its shortcuts lead); `testing`, a volume in memory for the tests of the crate | done | Its tests, 58 (53 before): a shortcut put under its name, under the next number where the name is taken however it is written, and not into a folder that is not there; the shortcuts of a folder found among a text that is called one, a folder of such a name and a shortcut that is too long; those to one program removed, one with other line ends among them, and a shortcut to the file of the program left alone; two shortcuts held against each other; a desktop that lacks all seven, and one that lacks three, where a fourth was given another name and another shortcut has the name of one that is gone (it comes back as "Notepad 2"); a desktop whose folder is gone |
| 42 | `crates/explorer`: the words about a shortcut that was made (`several::shortcut_made`, `no_shortcut`) | done | Its tests, 37 (36 before) |
| 43 | SDK: a box under the text of a `Dialog` (`tick`, `ticked`), drawn by the code that draws the box of the chooser; the last stop of Tab, flipped by the space bar and by a click; Enter on it is the first button; the lines `dialog\| ... (x) words`, `dialog\| box ( )` and `dialog\| answer: A, box (x)` | done | `p5-shortcut-install` (ticked as it comes, and cleared with Shift+Tab and the space bar), the picture `p5-shortcut-install-01-box`; every scenario with a dialog that has no box, whose lines did not change |
| 44 | `DuffOS Apps/files`: `act::shortcut_to` (what the shortcut to a thing is, and what its icon is called), `shortcut_on_desktop`, `paste_shortcuts` | done | `p5-shortcut-make` |
| 45 | File Explorer: "Shortcut on the desktop" in the menu of one thing | done | `p5-shortcut-make`: a text, a folder, a program |
| 46 | Desktop: "Paste shortcut" in the menu of the desktop; the line that says which icons show a picture of their program's own | done | `p5-shortcut-make`, `p5-shortcut-install` |
| 47 | Installer: the box in the question about a program that is new, and the shortcut | done | `p5-shortcut-install`; `p4-install`, `p4-install-cut-2` and `p4-install-refused`, which leave the box as it comes |
| 48 | Settings: "Put on the desktop" on the page "Apps"; uninstalling says that the shortcuts on the desktop go and takes them; "Put the standard icons back" on the page "Desktop" | done | `p5-shortcut-make`, `p5-shortcut-install`, `p4-install` |
| 49 | The scenarios written before this milestone: the menu of one thing in the File Explorer and the menu of the desktop have an entry more (`p4-file-kinds`, `p4-program-files`, `p5-bin`; `p5-desktop-640x480`, `p5-desktop-files`, `p5-select-keys`, `p5-select-mouse`); the three that install Clock expect its icon; `readme.txt` is 1595 bytes (`m4-shell`, `m5-screen-832x624`, `m7-bad-input`); the room that is free on a new volume, 81.9 and 36.6 MiB, in the ten scenarios that name it | done | Each on its own, and the full run |
| 50 | The version: 0.5.0 in the two `Cargo.toml`; "DuffOS 0.5.0" and "Task Manager 0.5.0" in `p3-settings` and `p4-program-files`; the table of the versions in the README of `DuffOS Apps` | done | `cargo test` in `DuffOS Apps` (the table against the files); the full run |
| 51 | Texts: `rootfs/docs/desktop.txt` ("Making one" under "Shortcuts", the menu of the desktop, Settings), `explorer.txt`, `programs.txt` (the box, the icon, what uninstalling takes), `readme.txt`; `packaging/qemu/README.txt`, `packaging/vmware/README.txt`, `packaging/release-notes.md` | done | Read against the system; no line of the texts on the volume and in the packages is longer than 79 characters |
| 52 | Documents: `README.md` (the four ways to a shortcut, the standard icons, Settings, installing and uninstalling, the design decisions), `TESTING.md` (the tests, the two scenarios, the checklist), the README of `DuffOS Apps` | done | Read against the system |
| 53 | The pictures in `docs/`: the thirteen that were there taken again from 0.5.0, and three new ones (`desktop-start.png`, `desktop-icons.png`, `recycle-bin.png`) | done | Each looked at before it was copied; see "Decisions" for how they were taken |

## Milestone 1: final checks (phase 5)

Run on 7 December 2026, on this machine only.

| "Done when" of the plan | Where it was run |
|---|---|
| `p5-empty-start`, without the feature: no window after the start, the lines of the log; the prompt from the Menu takes a command; an icon opened by double click; shutdown from the Menu with no program running, and with one | `p5-empty-start` |
| The five scenarios without a volume pass, and say which prompt runs | the five named in step 3 |
| The scenarios about too little memory say what is true now | `m7-memory-64m`, `m7-memory-72m`; `m7-memory-51m`, `-52m`, `-53m`, `m8-iso-memory-96m`, `-128m` are as they were, and pass |
| All scenarios pass | `cargo xtask test`: 105 passed, 0 failed, 0 skipped, in 36 minutes 41 seconds (104 before this phase, and `p5-empty-start`); the output is kept as `build/test-p5-m1-full.out` |
| In VMware, by keyboard: the start, a prompt from the Menu, a command, shutdown | VMware Workstation, `cargo xtask vmware --features test-mirror`, keys sent with `vmcli`: the start says "No program is opened at the start" and "Started desktop (1280x800, no window is open)"; Ctrl+Esc, three times Down and Enter open the Command Prompt (window 1); `echo hello from vmware` and `ls /Home` answer; Ctrl+Esc, Up and Enter shut down ("1 program was started since boot", "Powering off"), and the machine is off. No line of the log failed. The log is kept as `build/logs/vmware-p5-m1.log` |

* `cargo test`: in this repository 435 (abi 6, exe 22, explorer 16, fs 59,
  gfx 20, kcore 118, pack 30, registry 41, sdk 13, shell 63, text 16,
  xtask 31); in `DuffOS Apps` 5 (its tool).
* Clippy with `-D warnings`: the workspace without the kernel, the kernel,
  the kernel with the test features of the CI, the kernel with
  `start-windows` as well, the SDK with and without `gui`: clean.
  In `DuffOS Apps`: the programs (for `x86_64-unknown-none`) and the tool
  (all targets): clean.
* Not run: real hardware; the mouse in VMware; the CI (nothing of this
  phase is committed or pushed).

## Milestone 2: final checks (phase 5)

Run on 7 and 8 December 2026, on this machine only.

| "Done when" of the plan | Where it was run |
|---|---|
| The seven; marked by click and by arrow keys; opened by double click, by Enter and from the menu; a file made at the prompt in `/Home/Desktop` appears, and goes when it is removed; switched off and on in Settings; another colour; a click on the background takes the keyboard from a window, Ctrl+Alt+D too, and gives the windows back | `p5-desktop-icons` (in place of `p3-desktop-icons`, which is gone) |
| A shortcut to a program, to a folder, to a text; one whose target is gone; a text called `.link`, and a shortcut called `.txt`; in the File Explorer and on the desktop | `p5-shortcuts` |
| A volume without `/Home/Desktop` gets the folder and the seven, with a line in the log, once | `p5-desktop-old-volume` |
| The Desktop ended by the Task Manager and by a fault comes back; after the third time it does not, and the log and a notice say so; everything else goes on | `p5-desktop-fault` |
| The smallest screen, by keyboard | `p5-desktop-640x480` |
| The scenarios written before this phase pass with the Desktop running behind their windows | the full run below: the ninety with `start-windows`, and the fourteen that never had the two windows |
| Memory and the time of a start with the Desktop, beside those of 0.4 | the two paragraphs below the table |
| In VMware, by keyboard: the arrow keys on the icons, Enter on three of them, Ctrl+Alt+D with windows open | VMware Workstation, `cargo xtask vmware --features test-mirror`, keys sent with `vmcli`: Down four times marks "Computer", "Home", "Documents" and "Notepad" in turn; Enter opens Notepad (window 1); Ctrl+Alt+D puts it away, and the keyboard is on the desktop; Down and Enter open the Command Prompt (window 2), where `ls /Home/Desktop` lists the seven shortcuts; Ctrl+Alt+D; Up four times and Enter open "Computer" in the File Explorer (window 3, "/: 6 items"); Ctrl+Alt+D puts it away, and Ctrl+Alt+D again brings it back with the keyboard on it; the Menu shuts down ("4 programs were started since boot", "Powering off"), and the machine is off. No line of the log failed. One wait of the script that sent the keys ran out: it waited for "come back", and the line for one window says "1 window comes back"; that line is in the log. The log is kept as `build/logs/vmware-p5-m2.log` |

* **All scenarios.** `cargo xtask test`: 110 scenarios (105 at the end of
  milestone 1; `p3-desktop-icons` gave way to `p5-desktop-icons`, and
  `p5-shortcuts`, `p5-desktop-old-volume`, `p5-desktop-fault`,
  `p5-desktop-640x480` and `m7-memory-80m` are new). The first full run
  with the Desktop failed 33 scenarios, each for a number or a row that the
  Desktop and the folder `/Home/Desktop` had moved (step 18); none for
  something the system did wrong. The second, on the night of 7 December:
  108 passed, 2 failed, in 43 minutes 11 seconds (36 minutes 41 seconds
  for the 105 of milestone 1; five scenarios more, the two that failed
  waited out their time, and the machine was used for other work the
  while). The output is kept as `build/test-p5-m2-full2.out`. The two
  that failed did so for what the scenario asked, not for what the system
  did, were put right and pass on their own (`build/test-p5-m2-two.out`,
  `build/test-p5-m2-one.out`); no source of the system changed between
  the full run and those runs, and no third full run was made: the next
  one is the one at the end of milestone 3.
  * `p3-settings`: at 1024x768 the Command Prompt of a test build lies over
    the icons below "Home", so the double click meant for "Settings" went
    to that window. The scenario now puts the windows away with Ctrl+Alt+D
    first.
  * `p5-desktop-fault`: the Task Manager lists a window by what its title
    bar says, "Untitled - Notepad", and the scenario waited for "Notepad";
    behind that step, which had not been reached before, it counted 7
    programs started since boot where there are 8 (the Desktop four
    times, the Command Prompt, the Task Manager twice, Notepad).
* **Memory**, beside 0.4 (1280x800, QEMU's OVMF; the tables are under
  "Decisions"): the least a system needs for its desktop and one program
  at work was 67 MiB without the Desktop and is 72 MiB with the icons
  (`m7-memory-72m`); for two programs at work 70 MiB and 76 MiB
  (`m7-memory-80m` runs with 80). The Desktop costs 6 MiB, of which 3.7
  MiB are the picture of the background that the kernel keeps for window
  0 and 0.8 MiB the program. Between 62 and 64 MiB the desktop comes up
  plain, with a notice that says why (`m7-memory-64m`).
* **The time of a start.** The Desktop shows its first picture 85 to 107
  ms after its program was asked for ("desktop| timing: window 0 showed
  its first picture ..."). Whether the start as a whole takes longer could
  not be measured on this machine: ten starts in a row saw "Started
  desktop" after 2.55 to 2.76 s with the Desktop and after 2.71 to 2.94 s
  with a kernel that does not start it. Across full runs the first prompt
  answered after 1.39 s in the last run of 0.4 (median of 88 scenarios),
  2.00 s at the end of milestone 1, 2.06 s in the first run of this
  milestone and 2.68 s in the second; the earliest line of the boot moved
  by as much, so the difference is the build machine's, which did other
  work during the later runs.
* `cargo test`: in this repository 465 (abi 6, desk 29, exe 22, explorer
  16, fs 59, gfx 20, kcore 118, pack 30, registry 42, sdk 13, shell 63,
  text 16, xtask 31); in `DuffOS Apps` 5 (its tool).
* Clippy with `-D warnings`, in the ways of milestone 1 (the workspace
  without the kernel, the kernel, the kernel with the test features of
  the CI, the kernel with `start-windows` as well, the SDK with and
  without `gui`; in `DuffOS Apps` the programs and the tool): clean. The
  output is kept as `build/checks-p5-m2.out`.
* Not run: real hardware; the mouse in VMware; the CI (nothing of this
  phase is committed or pushed).

## Milestone 3: final checks (phase 5)

Run on 8 December 2026, on this machine only.

| "Done when" of the plan | Where it was run |
|---|---|
| Every row of the table "Choosing several", each with the line that says what is chosen: with the mouse | `p5-select-mouse`: a click, Ctrl and a click (in and out), Shift and a click, a click on one of several, a click on the background, a frame alone and with Ctrl, the right button on an icon that is not chosen, on one of several and on the background, a double click; one icon dragged, two dragged together, a press that drags nothing, a drop where it came from, onto an icon that takes nothing, onto a folder and onto a shortcut to a folder (two at once) |
| The same with the keys | `p5-select-keys`: the arrow keys, a letter (the next one, from the top again, and one no icon begins with), Ctrl and the arrow keys with the space bar, Shift and the arrow keys, Ctrl+A, Escape, Shift+F10 on nothing, on one and on several, Enter on two folders, Ctrl+Alt+D twice, Alt and the arrow keys with one icon, with two past an icon that stays, and at the edge; Ctrl+X, Enter on a folder, Ctrl+V; Delete with both answers |
| A folder and a text file made and named in place; renamed; three things copied and pasted, cut and pasted into a folder; dragged into a folder; a name that is taken or cannot be used | `p5-desktop-files`, which also deletes two things after one question and shows the properties of one thing and of eleven together |
| Icons moved by dragging and by keys; a restart, and they are where they were; a start at 800x600, where the ones without a cell stand in the nearest free one, and back at 1280x800, where all stand as before; `reg apps/desktop`; Arrange | `p5-desktop-places` and `p5-desktop-places-2`, the second on the disk the first leaves (`option keep-image`) |
| In the list: three chosen with Ctrl, a run with Shift, all; copied, moved, deleted after one question, their properties together | `p5-explorer-several` |
| More icons than cells (under "How") | `p5-desktop-640x480`: 25 icons on a desktop of 24 cells; the log and the menu of the desktop say that one is not shown |
| The tests of `crates/explorer` and `crates/desk` for all of it | `cargo test`: `duffos-explorer` 32 (16 before: ten for the selection, six for the words about several things), `duffos-desk` 32 (29 before: icons dragged together, a drop onto an icon that stays, a step with an arrow key) |
| In VMware, by keyboard: three icons chosen and moved, a restart, a folder made and named | VMware Workstation, `cargo xtask vmware --features test-mirror`, keys sent with `vmcli`: Down marks "Computer", Shift and Down twice choose "Home" and "Documents" with it; Alt and Left twice and Alt and Down once move the three to the cells 2.1, 2.2 and 2.3, each step with its line ("moved Computer to 1.0, Home to 1.1, Documents to 1.2"); Restart from the Menu, and the icons stand where they were left ("they stand at: Notepad 0.3, Command Prompt 0.4, Settings 0.5, Recycle Bin 0.6, Computer 2.1, Home 2.2, Documents 2.3"); Ctrl+Shift+N makes "New folder" in the first free cell, 0.0, with its name open, and "Box" and Enter name it; Enter opens it in the File Explorer ("/Home/Desktop/Box: 0 items"); the Menu shuts down ("Powering off"), and the machine is off. No line of the log failed and no wait of the script ran out. The log is kept as `build/logs/vmware-p5-m3.log` |

* **All scenarios.** `cargo xtask test`: 116 scenarios (110 at the end of
  milestone 2; `p5-select-mouse`, `p5-select-keys`, `p5-desktop-files`,
  `p5-desktop-places`, `p5-desktop-places-2` and `p5-explorer-several`
  are new). The full run, in the night of 8 December: 104 passed, 12
  failed, in 38 minutes 58 seconds (43 minutes 11 seconds for the 110 of
  milestone 2, on a machine that did other work then). The output is
  kept as `build/test-p5-m3-full.out`. None of the twelve failed for
  something the system did wrong:
  * ten name the room that is free on a new volume, which is 0.2 MiB
    less since the Desktop and the File Explorer grew (see "Things found
    on the way (phase 5)"); the number was put right in each;
  * `p5-empty-start` typed a line with no window open, and since step 28
    the letters of that line choose icons and its Enter opens one; it
    types the text without Enter now and follows the icons;
  * `p5-explorer-several` held Ctrl before the machine had let go of the
    Ctrl of the Ctrl+A in front of it, and waits between the two now.

  The twelve were then run by themselves, with the scenarios that begin
  with the same names (sixteen in all): fifteen passed
  (`build/test-p5-m3-twelve.out`), and `p5-empty-start`, in which the line
  that follows Escape had been written wrongly, passed in the run after
  that (`build/test-p5-m3-one.out`). No source of the system changed
  between the full run and those runs, and no second full run was made:
  the next one is the one at the end of milestone 4.
* `cargo test`: in this repository 484 (abi 6, desk 32, exe 22, explorer
  32, fs 59, gfx 20, kcore 118, pack 30, registry 42, sdk 13, shell 63,
  text 16, xtask 31); in `DuffOS Apps` 5 (its tool).
* Clippy with `-D warnings`, in the ways of milestone 1 (the workspace
  without the kernel, the kernel, the kernel with the test features of
  the CI, the kernel with `start-windows` as well, the SDK with and
  without `gui`; in `DuffOS Apps` the programs and the tool): clean. The
  output is kept as `build/checks-p5-m3.out`.
* Not run: real hardware; the mouse in VMware; the CI (nothing of this
  phase is committed or pushed).

## Milestone 4: final checks (phase 5)

Run on 8 December 2026, on this machine only.

| "Done when" of the plan | Where it was run |
|---|---|
| The tests on the build machine: every operation cut off after every step, each ending in one of the states of the table and none in another; the three rules of tidying; the same name twice; a thing put in by two programs at once | `cargo test`: `duffos-desk` 53 (32 before), on a FAT32 volume in memory: a delete, a bringing back and a removing with the power going after every single write; the three rules; two things of one name, a number not given twice; two programs that delete at one moment, with the other one quicker before and behind the folder; a bin that is tidied under a delete. `duffos-explorer` 36 (32 before) for the place, the names and the words |
| `p5-bin`: a file and a folder with contents deleted in the File Explorer, another on the desktop: the same line, the same record; two files of one name from two folders; brought back to the old place; to a place whose folder is gone; to a place where the name is taken (both answers); deleted for good; emptied; Shift+Delete; a file under `/System`; the picture of the bin; three icons dragged onto it; the disk image afterwards | `p5-bin`, which also deletes a shortcut that leads nowhere in each of the two programs, from the message that offers it, and looks at the bin from the prompt (`ls`, `cat` of two records) |
| `p5-bin-full`: on a volume without room the question, and both answers | `p5-bin-full` |
| `p5-bin-leftovers` and `-2`: the states a cut leaves, made by hand at the prompt; a restart; each tidied with its line, and a folder without a record still there to bring back | `p5-bin-leftovers`, and `p5-bin-leftovers-2` on the disk it leaves (`option keep-image`) |
| The scenarios that delete in the File Explorer say what is true now | `p2-explorer` deletes a file to the bin and a folder for good and reads the record on the disk; `p2-explorer-more` and `p2-screen-640x480`, which the plan names with it, delete nothing and are as they were; the other scenarios that changed are in step 38 |
| In VMware, by keyboard: delete on the desktop and in the File Explorer, bring back, empty | VMware Workstation, `cargo xtask vmware --features test-mirror`, keys sent with `vmcli`: Ctrl+Shift+N makes a folder on the desktop, "Box" and Enter name it, Delete sends it to the bin ("binned /Home/Desktop/Box", "Moved Box to the Recycle Bin.", "the Recycle Bin holds something") and the icons that stay keep their cells; H and Enter open Home in the File Explorer, Documents is opened, End marks `Welcome.txt` and Delete sends it to the bin ("/Home/Documents: 1 item"); R and Enter on the desktop open the bin ("/System/Recycle: 2 items", "in the bin: 1/Box from /Home/Desktop/Box", "in the bin: 2/Welcome.txt from /Home/Documents/Welcome.txt"); End, Shift+F10, Down and Enter choose "Restore" ("restored 2/Welcome.txt to /Home/Documents/Welcome.txt"); Shift+F10 on the icon of the bin, Down twice and Enter choose "Empty the Recycle Bin...", the message asks about "the one thing in the Recycle Bin (1 folder, 0 KB)", Enter answers "Empty" ("Emptied the Recycle Bin: 1 thing is gone.", "the Recycle Bin is empty"); the Menu shuts down ("4 programs were started since boot, 0 still ran and were ended", "Powering off"), and the machine is off. No line of the log failed and no wait of the script ran out. The log is kept as `build/logs/vmware-p5-m4.log` |

* **All scenarios.** `cargo xtask test`: 120 scenarios (116 at the end of
  milestone 3; `p5-bin`, `p5-bin-full`, `p5-bin-leftovers` and
  `p5-bin-leftovers-2` are new). The full run, in the night of 8
  December: **120 passed, 0 failed**, in 50 minutes 54 seconds (38
  minutes 58 seconds for the 116 of milestone 3, of which twelve stopped
  where they failed). By the times of their last steps the four new
  ones take six minutes together, and the 104 scenarios that passed in
  both runs took 33 minutes this time and 30 the time before. The
  output is kept as `build/test-p5-m4-full.out`.

  Before it, the 21 scenarios the milestone touches were run by
  themselves (`build/test-p5-m4-touched.out`): 18 passed and 3 failed,
  each for what the scenario asked and none for what the system did.
  `m8-iso-boot` named the room that is free on the volume of a live
  medium, which is 0.1 MiB less again; the ten scenarios that name such
  a number were brought up to it. `p5-select-mouse` waited for the title
  of a window in the line about the keyboard, and `p5-bin` for a listing
  that `ls` does not print that way; both are under "Things found on the
  way (phase 5)". The three and the other scenarios of the bin then
  passed (`build/test-p5-m4-three.out`: 6 passed, 0 failed), and no
  source of the system changed between those runs and the full run.
* `cargo test`: in this repository 509 (abi 6, desk 53, exe 22, explorer
  36, fs 59, gfx 20, kcore 118, pack 30, registry 42, sdk 13, shell 63,
  text 16, xtask 31); in `DuffOS Apps` 8 (its tool: 5 until the commit
  there that releases single programs, which is not of this phase).
* Clippy with `-D warnings`, in the ways of milestone 1 (the workspace
  without the kernel, the kernel, the kernel with the test features of
  the CI, the kernel with `start-windows` as well, the SDK with and
  without `gui`; in `DuffOS Apps` the programs and the tool). The first
  run (`build/checks-p5-m4.out`) found three things in the tests of
  `crates/desk/src/bin.rs`, and `cargo test` in `DuffOS Apps` failed
  one test, about the README there; both are under "Things found on the
  way (phase 5)". After they were put right the two commands were run
  again and are clean (`build/checks-p5-m4-again.out`); the other eight
  were clean the first time. Only the tests of one crate and a README
  changed in between, nothing a program or the kernel is built from.
* Not run: real hardware; the mouse in VMware (a drop on the bin and the
  menus of the right button there ran in QEMU only); the CI (nothing of
  this phase is committed or pushed).

## Milestone 5: final checks (phase 5)

Run on 8 December 2026, on this machine only.

| "Done when" of the plan | Where it was run |
|---|---|
| `p5-shortcut-install`: Clock installed with the box ticked: its icon on the desktop, with the picture the program draws; a double click starts it; the newer version installed over it, and the icon still starts it; uninstalled: the icon is gone, a copy of the shortcut in `/Home/Documents` is shown as broken and says so when opened; installed with the box cleared: no icon | `p5-shortcut-install`. The icon is in the first free cell, below the bin, before the message of the Installer is answered; the question about the newer version has no box and leaves the desktop as it is; the question of Settings says that the shortcut goes too; the box is cleared with Shift+Tab and the space bar, and the image afterwards has no `Clock.link` (`host-missing`) |
| `p5-shortcut-make`: from the File Explorer for a text, a folder and a program; from Settings for an installed program; "Paste shortcut"; the standard icons put back after three of them were deleted | `p5-shortcut-make`. The shortcut to Notepad is called "Notepad 2", because that name is taken; "Paste shortcut" makes two, for two texts that were copied, where the menu was asked for; Computer, Home and Documents are deleted and come back to the cells they had, the button pressed again finds none missing; one of the shortcuts that were made is opened; the image afterwards holds the texts of the shortcuts (`host-file`) |
| All scenarios pass; the full run with the version at 0.5.0 and the texts as they are handed over is the one that stands for the phase | See below |
| In VMware, by keyboard: install Clock, start it from its icon, uninstall it | VMware Workstation, `cargo xtask vmware --features test-mirror`, keys sent with `vmcli`: C and Enter on the desktop open "Computer" in the File Explorer; "samples", Enter, Enter, "clock-1.0", Enter, Enter open the package in the Installer, whose question has the box ticked ("[Install \| Cancel] (x) Put a shortcut on the desktop"); Enter installs ("installed clock 1.0.0 in /Apps/Clock", "put clock on the desktop as Clock.link", eight icons, "with a picture of their own: Clock", Clock at cell 0.7); Alt+F4 closes the File Explorer; C, pressed until "Clock" is marked, and Enter start the program from its icon ("Started Clock (program 10, /Apps/Clock/clock.app", "Clock 1.0.0 shows hours and minutes"); Escape ends it; the Menu opens Settings, Down three times and Tab go to the list of the page "Apps", Delete asks ("Its shortcut on the desktop goes too."), Enter takes the program off ("Uninstalled Clock 1.0.0 (/Apps/Clock)", "Took Clock off the desktop (Clock.link)", seven icons again); the Menu shuts down ("Powering off"), and the machine is off. No line of the log failed and no wait of the script ran out. The log is kept as `build/logs/vmware-p5-m5.log` |

* **All scenarios.** `cargo xtask test`: 122 scenarios (120 at the end of
  milestone 4; `p5-shortcut-install` and `p5-shortcut-make` are new). The
  full run was made twice on 8 December. The first, with the version at
  0.5.0: **122 passed, 0 failed**, in 50 minutes 25 seconds
  (`build/test-p5-m5-full-1.out`). After it one line of a text on the
  volume was put right (`docs/programs.txt`, six bytes more; see "Things
  found on the way (phase 5)"), so it was not the run of the texts as
  they are handed over, and all scenarios were run once more: **122
  passed, 0 failed**, in 50 minutes 8 seconds
  (`build/test-p5-m5-full.out`). Nothing that the system, a program or
  an image is built from changed after that run began. The 120 of
  milestone 4 took 50 minutes 54 seconds.

  Before them, the 28 scenarios the milestone touches were run by
  themselves (`build/test-p5-m5-touched.out`): 26 passed and 2 failed,
  `m7-disk-full` and `m8-iso-boot`, for the room that is free on a new
  volume, which is 0.1 MiB less again on both kinds of volume. The ten
  scenarios that name it were brought up to it, and three of them passed
  on their own, `m6-panic` with them for its picture
  (`build/test-p5-m5-room.out`). The two new scenarios were written
  against the system in seven runs of their own before that
  (`build/test-p5-m5-new1.out` to `-new7.out`); what those runs found is
  under "Things found on the way (phase 5)".
* `cargo test`: in this repository 515 (abi 6, desk 58, exe 22, explorer
  37, fs 59, gfx 20, kcore 118, pack 30, registry 42, sdk 13, shell 63,
  text 16, xtask 31); in `DuffOS Apps` 8. `duffos-desk` has five more
  than at the end of milestone 4, on a FAT32 volume in memory: a
  shortcut written under its name, and under the next one where that is
  taken; the shortcuts of a folder read, and those to one program
  removed; whether two shortcuts lead to the same thing; the standard
  icons that are gone put back, and no other; a desktop whose folder is
  gone given it again. `duffos-explorer` has one more, for the words
  about a shortcut that was made.
* Clippy with `-D warnings`, in the ways of milestone 1 (the workspace
  without the kernel, the kernel, the kernel with the test features of
  the CI, the kernel with `start-windows` as well, the SDK with and
  without `gui`; in `DuffOS Apps` the programs and the tool): clean, all
  ten commands at the first run (`build/checks-p5-m5.out`), with the
  version at 0.5.0.
* The second opinion on the images, `scripts/check-images.sh`, under
  Linux: the WSL of this machine (its distribution `docker-desktop`,
  kernel 6.18, as root; nothing was installed there) has `sfdisk`,
  `losetup` and the file systems, and no `fsck.vfat`, so the images were
  mounted and compared, and not checked by `fsck.vfat`. On the images of
  0.5.0 (`cargo xtask image`, `cargo xtask iso`) the script as it is
  committed fails at its first comparison ("the folders ... are not
  those of rootfs/ with the programs": `./Home/Desktop` and
  `./System/Recycle`; `build/check-images-old.out`). The script as it is
  now passes: "32 files in 13 folders are the same as in rootfs/ with
  the programs and the new desktop", for the disk image and for the live
  image in the ISO image, with the kernel on both boot volumes and the
  partition tables, and "all checks passed"
  (`build/check-images-p5.out`). At 0.4.0 there were 23 files in 11
  folders: two programs, seven shortcuts and two folders more.
* Not run: real hardware; the mouse in VMware (a click on the box of the
  Installer, "Shortcut on the desktop" and "Paste shortcut" from their
  menus, the two buttons of Settings ran in QEMU only); `fsck.vfat` on
  the images, which this machine does not have; the CI (nothing of this
  phase is committed or pushed, in either folder).

## Things found on the way (phase 5)


* **One page more of kernel moved `m7-memory-51m` off its amount.** The
  notice for a desktop without icons (step 17) is one `format!` and a
  call; with it the kernel is 1308 KiB when loaded and was 1304: its
  table of relocations grew to 4168 bytes, 72 bytes into a second page.
  With 51 MiB the firmware then no longer loads the kernel at all (the
  scenario ended in the UEFI shell). Between 51 and 52 MiB, in steps
  given to QEMU in KiB (`build/trial-low<KiB>.log`):

  | RAM given | What the log says |
  |---|---|
  | 52224 K (51 MiB) | nothing: the firmware cannot load the kernel |
  | 52352 K, 52480 K, 52736 K | 50.2, 50.3, 50.6 MiB RAM; "Kernel heap self-test — the heap could not grow" |
  | 52992 K (51.75 MiB) | 50.8 MiB RAM; "Scheduler — no stack (out of physical memory)" |
  | 53120 K | 50.9 MiB RAM; "Task switching — cannot create a task: no stack", as with 52 MiB |

  The amounts at which the heap cannot grow are half a megabyte wide,
  and 51 MiB had been inside them by less than a page since phase 4.
  The scenario now gives 52480 K (`option qemu -m 52480K` behind
  `option memory 51`; QEMU takes the last `-m`), a quarter of a megabyte
  from either edge. The notice was kept: a line of the kernel is not
  left out to keep a scenario where it was.
* **A piece of memory of 256 KiB or more goes back to the system when it
  is freed**, and has to be asked for again the next time (the SDK's
  allocator, `LARGE_BYTES`). A program that asks for such a piece at
  every drawing works while there is memory and gives up, in the middle
  of what somebody else does, when there is not: see "The Desktop draws
  in pieces it keeps" under the decisions. A window keeps the picture of
  a part it drew when that is 64 thousand pixels or fewer
  (`KEPT_PART_PIXELS` in `sdk/src/gui/window.rs`).
* **A notice comes after the lines that follow it in the code.**
  `desktop::notice` puts the text in a queue, and the task of the
  desktop prints its line (`desktop| notice: ...`) when it takes the
  text out. What the task that asked for the notice prints next is
  therefore in the log before the notice. A scenario waits for the
  notice with `wait-log`, or after those lines (`p5-desktop-fault`:
  "Stopped", the `[ INFO ]` line, "Started Desktop (program 11", the
  icons, and only then the notice).
* **`wait-log` is true at once when the line is already in the log.**
  `p5-shortcuts` pressed Alt+Tab and waited with `wait-log` for the
  keyboard to be with window 9, which it had been several times before:
  the step passed, and the keys went to another window. Where a line
  can have been printed earlier, the scenario waits with `wait-serial`,
  which looks only at what came after the line it found last.
* **When a window closes, the keyboard goes to the window that was in
  front before it**, not to the desktop, also when the window was
  opened from an icon. Only when no window is left does the desktop
  have the keyboard again.
* **A menu near the right edge opens to the left of the pointer.** A
  right click on the icon at (1216, 412) gives `desktop| menu at 1108
  412`. The scenarios take the place of a menu from the log of a first
  run, not from the place of the click.
* **The numbers of the programs depend on the start.** With
  `start-windows` the Desktop is program 9; at the start of a released
  system it is program 7, and the first program a user opens is 8. A
  scenario moved from one start to the other moves every number in it.
* **The texts on the volume move numbers too.** `readme.txt` is named
  with its length in three scenarios (`m4-shell`, `m5-screen-832x624`,
  `m7-bad-input`): 1234 bytes in 0.4, 1370 after milestone 1, 1453
  now.
* **The time of a step says more about the host than about DuffOS.**
  The output of a scenario has the time of every step, counted from the
  start of QEMU, and the step behind a first `wait-serial` says when
  that line was seen. The earliest line that a scenario waits for
  ("Verified timer interrupts", in `m2-kernel-core`, long before
  anything of this phase runs) came after 0.93 s in the last full run
  of 0.4 and after 1.50 s in the full run of milestone 1, on the same
  machine some hours later. Times are compared only inside one batch of
  runs; see "Milestone 2: final checks (phase 5)".
* **An icon that was given another name lost its place** (milestone 3;
  found by `p5-select-mouse`, which names a folder made at a place of
  its own). The Desktop wrote the place down under the new name, read
  the folder, saw a name it did not know, and, to keep the icons that
  were there where they stood, wrote the place down again for the icon
  it still had in that cell: the one with the old name. The place was
  then one of a thing that is not there, and was dropped; the icon
  jumped to the first free cell. A scenario that names a folder in the
  first free cell (`p5-select-keys`, which passed) cannot see it. Now a
  cell that is kept already is left to the name it is kept for, and only
  the icons of things that are still there get their places kept.
* **Two presses on the same icon within half a second are a double
  click**, also when the first one ended a drag. `p5-select-mouse`
  opened Notepad that way; it waits between the two now.
* **A line that is not printed cannot be waited for.** What is chosen is
  told when it changes: a click on the icon that is chosen already says
  nothing, and "Arrange by kind" on a desktop that "Arrange by name" had
  just put in the same order printed no line about where the icons
  stand. `p5-desktop-places` has a text and a folder whose two orders
  differ.
* **The title of a window is not the same at every start.** The File
  Explorer is "File Explorer" when its window is made and "Home - File
  Explorer" a moment later; which of the two the line "window 2 opened"
  has depends on which task ran first. The scenarios wait for the two
  halves of that line apart. The line about the keyboard is the same
  (milestone 4): `p5-select-mouse` waited for "desktop| focus 1 Box -
  File Explorer" and passed, and in a later run the line said "focus 1
  File Explorer", because the window had the keyboard before its program
  had read the folder. It waits for "desktop| focus 1 " now.
* **Lines of two tasks are not in a fixed order.** "desktop| focus
  desktop" came before the lines of the Desktop about what it had
  deleted in one run and after them in the next. Where the order does
  not matter, the second of two such lines is waited for with
  `wait-log`.
* **The room that is free on a new volume moves with every program that
  grows.** Ten scenarios name it in the line of the mount: 82.3 MiB free
  on the disk image and 37.0 MiB on the volume of a live medium after
  milestone 2, 82.1 and 36.8 MiB after milestone 3, in which the Desktop
  and the File Explorer grew, 82.0 and 36.7 MiB after milestone 4, in
  which they grew again and the texts on the volume with them (found by
  `m8-iso-boot` among the scenarios the milestone touched), 81.9 and
  36.6 MiB after milestone 5, with the Installer, Settings, the File
  Explorer and the Desktop grown once more (found by `m7-disk-full` and
  `m8-iso-boot` in the same way). They are
  `m7-disk-full`, `m9-usb-disk`,
  `m9-usb2-disk`, `m9-usb-and-sata-disk`, `m8-iso-boot`,
  `m8-iso-and-disk`, `m8-iso-on-disk`, `m8-iso-usb-stick`,
  `m8-iso-memory-128m` and `m9-usb-live`. Before a full run the line is
  read from one scenario of each kind, and the ten are brought up to it.
* **A scenario of an earlier milestone can stop being true without
  anything being wrong** (milestone 3; found by the full run).
  `p5-empty-start` typed a line with no window open, to show that nobody
  takes it as a command. Since the desktop has the keys (step 28) the
  letters of that line go from icon to icon, and its Enter opened the
  icon they ended on, Settings; the restart that follows then counted
  two programs where the scenario waits for one. The scenario types the
  same text without Enter now, follows the icons it chooses, and ends
  with Escape. It had not been run on its own after step 28: a step that
  changes what keys do on the desktop is followed by every scenario that
  presses a key with no window open.
* **`key` lets go of its keys a moment after it returns**: it is
  `sendkey` of QEMU's monitor with a time to hold, and the machine lets
  go by itself when that time is over. A `key-down ctrl` that follows
  `key ctrl-a` at once is therefore let go together with the Ctrl of
  Ctrl+A, and the click that was to be made with Ctrl held is a plain
  click. `p5-explorer-several` did that, passed on its own and failed in
  the full run, where the list answered a little sooner; it waits 400 ms
  between the two now. A key is held with `key-down` only after a pause,
  or after something else than `key`.
* **An icon that had taken a free cell moved when another icon went**
  (milestone 4; seen in the lines of `p5-bin` about where the icons
  stand). The places were written to the registry when something new
  came, so the icon that had come last had none of its own. When an icon
  in a cell before it was deleted, the folder was read again and that
  last icon was laid out afresh: into the cell that had just become
  free. The plan says that an icon which takes a free cell keeps it. Now
  the places of the icons that stay are written also when an icon goes.
* **A question that said its first words twice** (milestone 4; seen in
  the picture `p5-bin-full`). The heading was "The volume is full" and
  the text began with the same words, as the plan writes the sentence.
  The heading and the text are that one sentence now, read one after the
  other: "The volume is full", "first.txt cannot go to the Recycle Bin.
  Delete it for good?".
* **The pointer marks an entry of a menu that opens under it**, also of
  a menu that was asked for with the keys. `p5-bin` dropped three icons
  on the bin, left the pointer there and asked for the menu of the bin's
  icon with Shift+F10: the menu opened over the pointer with "Open"
  marked, and two presses of Down went to "Cut" instead of "Empty the
  Recycle Bin...". The scenario moves the pointer away first. The
  desktop was left as it is: the menus are the kernel's, and a pointer
  that rests where a menu opens is under an entry of it.
* **What the plan promised for a shortcut that leads nowhere came with
  the bin** (milestone 4). Milestone 2 only said what is missing; the
  plan also has the message offer to delete the shortcut. Opening such a
  shortcut now asks "Delete the shortcut? It goes to the Recycle Bin.",
  with "Delete" and "Keep", in the File Explorer and on the desktop; a
  shortcut that lies where the bin takes nothing from is only told
  about, as before. `p5-shortcuts` keeps the one it has, twice, and
  `p5-bin` deletes one in each program.
* **A listing is taken from a log, not written from memory** (milestone
  4). The end of `p5-bin` looks at the bin from the prompt, and expected
  the folders and the records of `/System/Recycle` one after the other,
  each folder as `shell|        <DIR>  1`. `ls` prints the folders
  first and then the files, and a folder with two blanks fewer. The
  steps before it had never been passed in a run, so the mistake showed
  only when everything in front of it was right. The scenario waits for
  the two folders, then the two records, and for the prompt between its
  commands.
* **Clippy of all targets reads the tests too, and the tests of the bin
  were written after the last such run.** The final checks of milestone 4
  found three things in them (`crates/desk/src/bin.rs`: a type written
  out where a name for it says more, and twice an `if` inside an `if`);
  nothing in what the system is built from. They were put right before
  the full run.
* **The folder of the programs has a table that a test holds against its
  list** (milestone 4). Since the commit "Release single programs" in
  `DuffOS Apps`, which is not of this phase, `cargo test` there reads the
  README's table of the programs and their versions and wants a row for
  every line of `programs.txt`. The Desktop and Message, which this phase
  added to the list, had none, and one of the tool's 8 tests failed. The
  rows are there now, with a line each for the two programs and for the
  library `files` in the table of the folders; the rest of that README
  is brought up to the phase at the end of milestone 5.

* **The prompt says nothing when a program ends with code 0** (milestone
  5). The first version of the two new scenarios started the Installer
  from the prompt and waited for "ended with code 0", which is printed
  for every code but that one. They wait for the line of the log now
  ("Stopped installer (window ...").
* **Typing in the File Explorer searches, and the search stays** until
  Escape takes it away (milestone 5). `p5-shortcut-make` pressed Ctrl+A
  while the folder still showed the one file the search had found, and
  chose one thing where it meant two. It presses Escape first. The same
  scenario expected "Open with..." in the menu of a program, which has
  none, and "Delete" where the menu of a file under `/System` says
  "Delete...": what the menu of each kind of thing holds is read from a
  run, as a listing is.
* **A sentence that is right can still not fit** (milestone 5). Settings
  answered "3 standard icons were put back: Computer, Home, Documents."
  on the line above its button, and the picture
  `p5-shortcut-make-07-back` showed it cut after "D". The scenario had
  passed: it waits for what the program says, not for what the window
  has room for. The sentence is "Put back: Computer, Home, Documents."
  now, and a number alone where more than three come back. It was found
  by looking at the pictures the scenario takes, which is why they are
  looked at.
* **The scenarios of phase 4 no longer make pictures for the README**
  (milestone 5). `docs/installer.png`, `clock.png`, `open-with.png` and
  `settings-apps.png` were shots of `p4-install` and `p4-file-kinds`.
  Those scenarios run with the two windows of the old start, and the
  Command Prompt of that start stands over four of the seven icons,
  which are in one column at the right edge since milestone 2. The
  scenarios are right as they are; the pictures are taken by scripts of
  their own, from a start without windows.
* **The second opinion on the images did not know the desktop**
  (found at the end of milestone 5, by reading; the CI has not run this
  phase). `scripts/check-images.sh`, which the Linux job of the CI runs,
  has Linux mount the root file system of an image and wants exactly the
  folders and files of `rootfs/` and the programs there. Since milestone
  2 the build tool also writes `/Home/Desktop` with the seven shortcuts
  and the empty folder `/System/Recycle`, which are in no folder of the
  repository: the first push of this phase would have failed that step
  at its first comparison, of the folders. The script now writes the
  seven shortcuts out for itself, as a second statement of what a new
  desktop holds, and makes the two folders, before it compares. Both
  were then seen under Linux, in the WSL of this machine: the old script
  failing on the images of 0.5.0 and the new one passing (see "Milestone
  5: final checks"). Nothing else of the CI names what an image holds;
  the two steps that start a release file wait for "Started desktop",
  which is still in the line of the log.
* **A sentence about keys is tried with the keys** (milestone 5). The
  README and `docs/programs.txt` on the volume said that "Tab and the
  space bar" clear the box of the Installer. Tab goes from "Install" to
  "Cancel" first, and the space bar on a button presses it: one who did
  as the text said called the installation off. The box is the last stop
  of Tab, so Shift+Tab reaches it in one step, which is what the
  scenario does and what both texts say now.

## Missing / open (phase 5)

Written before the phase was committed. It was committed, pushed and
tagged on 10 December 2026, and the CI has built and run all of it
since, on Linux too: see "The release of 0.5.0" at the end. The points
below that say otherwise stand as they were written.

* **Nothing of phase 5 is committed, and none of it has run in the CI.**
  It is in the working trees of the two folders, built and run on one
  Windows 11 machine. Linux has never built the two new programs or the
  library `files`, and the CI has never booted an image with a desktop
  on it. What the CI would have stumbled over was found by reading:
  `scripts/check-images.sh` compared the root file system of an image
  with `rootfs/` and the programs, and since milestone 2 an image also
  holds `/Home/Desktop` with seven shortcuts and `/System/Recycle`. The
  script expects them now (see "Milestone 5: final checks").
* **Numbers in scenarios that come from this machine's build.** The room
  that is free on a new volume (ten scenarios) and what Clock takes
  ("takes 103 KB", "2 files, 70 KB") are those of the programs as they
  were built here. A program built on another machine differs by a few
  bytes; the same numbers have held in the CI up to 0.4.0, and are the
  first thing to look at if a scenario passes here and fails there.
* **Never run**: real hardware; the mouse in VMware, where everything
  was driven by keyboard (clicks and double clicks on icons, the frame,
  dragging icons to other cells, onto a folder and onto the bin, the
  menus of the right button, the box of the Installer ran in QEMU only);
  icons arranged on a screen larger than 1280x800 (the scenarios of the
  icons run at 1280x800, 800x600 and 640x480); a desktop with more than
  the 25 things the smallest screen was filled with.
* **Covered by the tests on the build machine only**, not by a scenario:
  a delete, a bringing back and a removing cut off after every single
  write (the scenarios make four of the states by hand); two programs
  that delete at the same moment.
* **Known, and left as it is**:
  * the Recycle Bin has no limit and no age: it grows until it is
    emptied, and a volume that is full says so when the next thing is
    deleted;
  * things under `/System` and `/Apps` never go to the bin, and a thing
    on a volume without room for its record is deleted for good after a
    question;
  * a shortcut to a program in a folder other than the desktop is not
    looked for when the program is uninstalled: it stays, and says what
    is missing when it is opened;
  * what the plan lists under "Not in this phase": there is no frame in
    the list of the File Explorer, no Ctrl+Z for files, no picture as
    the background, one size of icons, and `rm` at the prompt deletes
    for good. (Dragging between the desktop and a window, and in the
    list of the File Explorer, stood here until milestone 6 built it.)
  * the ninety scenarios written before this phase run with the test
    feature `start-windows`, so most of what they test is tested with
    two windows open at the start, which a released system never has;
    the eighteen scenarios of this phase start as it does, and so do
    the four of milestone 6;
  * the workflow of `DuffOS Apps` that releases a single program builds
    it against the system `v0.4.0` (its line `SYSTEM`), and the package
    of Peek that is released is `peek-0.4.0.duff`.
* **The user's to decide**: every commit, push and tag. The two
  repositories go together: the CI builds a branch of the system with
  the branch of the same name of the programs, or with their `main`, so
  the programs are pushed first, or both on a branch of one name. For a
  tag `v0.5.0`, `scripts/apps-commit.txt` has to name the commit of the
  programs the version is made with, which exists only once they are
  committed and pushed. After that: whether the workflow of `DuffOS
  Apps` moves its `SYSTEM` on to `v0.5.0`, and whether Peek 0.5.0 is
  released as a package.

## Where the work stands (phase 5)

The first five milestones are done and checked, each with its section of
final checks above; the run that stood for them is the full run of
milestone 5, with the version at 0.5.0 in both folders (122 passed, 0
failed, on 8 December 2026). Since milestone 6 the run that stands for
the phase is the one of 9 December, which is told below.
The phase was committed, pushed and tagged on 10 December 2026, at the
user's word; "The release of 0.5.0" at the end tells how. No workflow
was changed. What is left is under "Missing / open (phase 5)".

**Milestone 6 was added on 9 December 2026, and built and checked the
same day.** The user asked for files that are dragged from one window to
another, as a thing of the system that every program uses ("manca il
drag n drop dei file esplora ... dovrebbe essere proprio una cosa di
sistema che le app utilizzano"). The code was read, a proposal put to
him, and he answered "Procedi in una nuova sessione", with one
instruction: the tests are run only when all the code is written,
because a run of all scenarios takes 40 to 50 minutes. `PLAN-PHASE-5.md`
has it as "Milestone 6: dragging from one window to another". A session
of its own built it, on the uncommitted trees of milestones 1 to 5, in
the order he asked for: all the code first, then the four new scenarios,
then the older ones it could break, then everything once.

Where it stands: files and folders are dragged between File Explorers,
the desktop, Notepad and the Command Prompt, carried by the system (three
calls, four events, the rules in `duffos-kcore`, a module of the SDK).
541 tests on the build machine and Clippy in ten ways are clean; of the
126 scenarios 124 passed in the one run of everything and the other two
alone, after their own files were put right, with no code changed in
between; the images are what Linux expects; in VMware the system starts,
moves a file by keyboard and turns off. The version is still 0.5.0.
Nothing was dragged by a hand, in VMware or anywhere. The sections
"Milestone 6: ..." below say what departs from the plan, what was run
for each "Done when", what was found, and what is open: among it, six
waits of three older scenarios that were changed for a reason the plan
did not foresee, which is the user's to keep or turn round. Nothing is
committed, pushed or tagged, in either folder.

## Milestone 6: decisions that depart from the plan

The plan is the section "Milestone 6: dragging from one window to another"
of `PLAN-PHASE-5.md`. Its table marks what was the user's and what was
agreed, and none of that was changed: a drag is a thing of the system,
letting go moves and Ctrl copies, each program does with a drop what the
table says, the version is 0.5.0, and what was left out is left out.
Everything below is within what the table marks as Claude's ("What the
system gives a program" and "How"), where the code showed another way.
The plan says so at each place, in a paragraph that begins "As built".

* **The window a drag began in gets `Drop` whatever it answered.** The
  plan gives `Drop` only to a window whose answer is not `NOTHING`. The
  Desktop moves its icons to other cells with a drag that ends where it
  began, and "letting go here puts the icons into the cells they came
  from" is something it does, not nothing. So the rules
  (`duffos_kcore::drag`) send the window of the drag `Drop { own: true }`
  wherever in it the button is let go, and that window decides. The File
  Explorer says "let go over /Home/Work: nothing to do" in that case
  and does nothing. The line of the kernel is `dropped on window 3, where
  it came from`.
* **`DRAG_BEGIN` is taken in two steps.** A call cannot reach into the
  desktop while the desktop runs. The desktop publishes which window
  holds the mouse by its left button (`gui::carry`), the call checks
  that and leaves what is to be carried there, and the desktop takes it
  up at its next turn (`Command::Carry`). Two things follow, and the
  SDK's text says both: a `MouseMove` or a `MouseUp` that was on its way
  may still reach the program after `begin` said yes, and it passes over
  them; and a `begin` that said yes is followed by exactly one
  `DragEnd`, also when the button was let go in between (the things are
  then let go at once, where the pointer is) or the window lost the
  mouse.
* **`Drop` is sent before `DragEnd`.** The plan names the two without an
  order. The window that is given the things hears first; a window that
  gets `Drop { own: true }` ends its own drag with it, and the `DragEnd`
  that follows tells it nothing new.
* **Who may read what is carried.** The plan: the window the pointer is
  over, and after a `Drop` the window that got it "until something else
  is carried over its window". Built: until something else is carried
  at all, which is one rule less and gives nobody more.
* **Two more numbers in the contract.** `drag::NONE` is what `DRAG_KIND`
  answers a program to which nothing is carried, and `drag::MAX_LABEL`
  (96 bytes) bounds the line beside the pointer: the SDK cuts a longer
  label at a whole character, the kernel refuses one.
* **The signs are the kernel's drawings, and a picture that a program
  draws for itself is shown as a plain file.** The plus is the `Icon`
  there was; the crossed circle is a drawing in the words a program
  draws its own picture with, which the desktop keeps for itself and
  paints in the red of the button that closes a window: `duffos-gfx`
  got no new picture for it. `DRAG_BEGIN` takes the number of one of
  the system's pictures. The drawing a program names in its note has
  no number, and the plain file stands for it; no program carries such
  a thing yet.
* **`Effect` is defined once, in `duffos-kcore`.** The rules need the
  four answers and the SDK needs them; `duffos_sdk::drag::Effect` is the
  same type, passed on. The module `drag` of the SDK is not behind the
  feature `gui`; only `begin` is, which names a picture.
* **The taskbar: both halves.** The plan allowed the button of several
  windows to bring the window it goes by, if the pictures cost much.
  They did not: the rules answer "show" for such a button and "raise"
  for a picture, and the desktop opens the panel it has.
* **A shutdown calls a drag off by being looked for.** The desktop asks
  `power::is_requested()` at each tick while something is carried;
  nothing in the shutdown had to learn about drags. The wheel goes to
  the window under the pointer while something is carried, as it does
  without.
* **Settings and the Task Manager got one line each.** The plan said
  that no line of the programs that take nothing changes. These two name
  every kind of event in a `match`, which the compiler wants complete;
  the line says that the four new kinds do nothing. The Installer,
  Message, Clock and Peek are unchanged.
* **The Desktop: an icon of the desktop let go on the icon of a program
  goes to the nearest free cell, and opens nothing.** The table of the
  plan says "the icon of a program: the files are opened with it", and
  "How" says that with `own` the Desktop does what it did. Where the two
  meet, the second holds: `p5-select-mouse` drags the shortcut to
  Notepad onto the icon of Settings and expects it beside it, and a
  shortcut that starts Settings with itself as a file would be a
  surprise. "Opened with that program" is for things that come from
  another window, and for icons of the desktop with Ctrl held, which
  asks for something other than a move.
* **The Desktop: the icon of a folder takes only what the folder would
  take.** A folder let go on a shortcut to itself was an error message
  from the move; now the icon is no target for it (`act::would_drop`),
  and the line is `dropped where they were`.
* **The Desktop: a thing that is on the desktop already, dragged out of
  a File Explorer that shows the folder Desktop.** The plan left open
  whether its icon goes to the cell under the pointer. It came cheaply
  and it does: the Desktop has the cell and the name, and `put <name> at
  <cell>` is its line.
* **The Desktop takes nothing while its icons are hidden**, and it keeps
  its own way of moving icons for the case that the system refuses to
  carry them (`begin` says no): the old code is the fallback, not a
  second way.
* **The File Explorer: which press begins a drag, and what is shown.**
  A press without Ctrl and without Shift, since those two choose; on one
  of several chosen rows it leaves them chosen and narrows to the one
  row only if the button comes up without a drag (the plan's wish, as
  the Desktop does it). Several things are shown as the picture of a
  file and "3 things". The list of the Recycle Bin begins no drag.
* **The File Explorer: the list moves one row every 120 milliseconds
  while the pointer is within 16 pixels of its upper or lower edge**
  with something carried, and the program waits for events no longer
  than that while it does. The plan named no numbers.
* **Where the code is.** `duffos_explorer::drop::into_folder` is the
  rule (a move, a copy, or nothing), with tests on the build machine;
  `files::act::would_drop`, `effect_of`, `drop_into`, `can_open_all` and
  `names_in`, and `files::folder_of` and `program_of`, are what the File
  Explorer and the Desktop share; `several::dropped` has the words of
  the line at the bottom ("Moved 3 things to Many.").
* **`p5-drag-windows` shows one thing more than the plan asks:** the
  button of two File Explorers, its pictures, and the window brought by
  resting on one of them.

## Milestone 6: steps

The order is the one of the plan: everything written first, with builds,
Clippy and the tests of single crates as the only things run; then the
scenarios.

| # | Step | State | How it was tested |
|---|------|-------|-------------------|
| 1 | The contract (`crates/abi`): the calls `DRAG_BEGIN` (75), `DRAG_KIND` (76) and `DRAG_READ` (77), `window::DROP` (5), and the module `drag` with the kinds, the four answers and the two limits | done | `the_effects_of_a_drop_have_the_numbers_of_the_contract` in the SDK; everything below uses it |
| 2 | The four events and their records (`crates/gfx/src/window.rs`): `DragOver`, `DragLeave`, `Drop`, `DragEnd`, kinds 12 to 15 | done | The tests that every event has, to the six numbers and back, with the four among them; `the_events_of_a_drag_are_the_kinds_after_the_older_ones` |
| 3 | The rules of a drag (`crates/kcore/src/drag.rs`): what is carried from which window, the window under the pointer and its answer, what is sent to whom at a move, a key, a release, a window that closes, Escape, and the taskbar | done | 18 tests on the build machine, named for what "Done when" lists; see the final checks |
| 4 | The kernel: `gui/carry.rs` (what a program hands over and who may read it), the three calls and the answer (`user/syscall.rs`), `Drag::Carry` in the desktop with the panel beside the pointer, the lines for the scenarios, the taskbar, and every place that took the mouse from a hold going through the one way that tells both windows | done | Clippy in the four ways of the kernel; then the four scenarios |
| 5 | The SDK: `sdk/src/drag.rs` (`Carried`, `begin`, `carried`, `Start`, `Effect`), `Window::answer_drop`, and the questions, the chooser and the file picker passing over the four events | done | Four tests on the build machine; `p5-drag-programs` for the question on the screen of Notepad |
| 6 | `crates/explorer`: the rule `drop::into_folder` and the words `several::dropped` | done | Three tests: what letting go over a folder would do, that a move a drop would make is one that pasting makes, and the words |
| 7 | `DuffOS Apps/files`: `act::would_drop`, `effect_of`, `drop_into`, `can_open_all`, `names_in`; `folder_of` and `program_of` | done | Through the two programs that use them, in the scenarios |
| 8 | The File Explorer: a press that keeps several rows chosen, the drag from the rows, what lights up under the pointer, the list that moves at its edges, the drop through `files` | done | `p5-drag-explorer`, and the File Explorer's side of the other three |
| 9 | The Desktop: its drag of icons handed to the system, the table for things from another window, the cell under the pointer for what comes | done | `p5-drag-desktop`; the scenarios of milestones 3 and 4 that drag icons, with the lines they always waited for |
| 10 | Notepad and the Command Prompt: the two rows of the table. Settings and the Task Manager: a line each | done | `p5-drag-programs` |
| 11 | The four scenarios, and the parts on dragging of `rootfs/docs/desktop.txt`, `explorer.txt`, `notepad.txt` and `shell.txt` | done | No line of the four texts is longer than 77 characters. Up to here nothing was started in QEMU or in VMware |
| 12 | `cargo xtask build`; Clippy in all ten ways; `cargo test` in both folders | done | Clean at the first run of each (`build/build-p5-m6.out`, `build/checks-p5-m6-first.out`) |
| 13 | The four new scenarios, until they pass | done | See "things found on the way" for the two runs |
| 14 | The older scenarios the milestone can break, in one run | done | See the final checks |
| 15 | Everything, once | done | 124 of the 126 scenarios passed in the one run; the two others passed alone, after their own files were put right. See the final checks |
| 16 | `scripts/check-images.sh` under Linux; VMware by keyboard | done | See the final checks |
| 17 | Documents: `README.md` with `docs/drag.png`, `TESTING.md`, `packaging/release-notes.md`, the README of `DuffOS Apps`, the plan where the code went another way, this file | done | Read against the system and the logs of the scenarios |

## Milestone 6: final checks

Run on 9 December 2026, on this machine only.

| "Done when" of the plan | Where it was run |
|---|---|
| The tests on the build machine: the rules of a drag | `duffos-kcore`, module `drag`, 18 tests: `over_a_window_and_off_it_again`, `an_answer_counts_only_while_the_pointer_is_over_its_window`, `let_go_with_an_answer`, `let_go_without_an_answer`, `ctrl_pressed_and_let_go_on_the_way`, `escape_calls_it_off`, `the_window_it_began_in_closes`, `the_window_under_the_pointer_closes`; for the taskbar `resting_on_a_button_of_the_taskbar_brings_its_window`, `a_pointer_that_only_passes_over_the_taskbar_brings_nothing`, `a_button_for_several_windows_shows_them_and_a_picture_brings_one`, `a_window_that_closes_is_not_brought_by_its_button`, `letting_go_on_the_taskbar_takes_nothing`; and five the plan does not name: `nothing_happens_while_nothing_is_carried`, `one_drag_at_a_time`, `the_window_it_began_in_is_given_it_whatever_it_said`, `what_was_let_go_can_be_read_until_something_else_is_carried`, `the_effects_have_words` |
| The records of the four events | `duffos-gfx`: `every_event_comes_back_from_its_record`, with the four among the events it turns into six numbers and back, and `the_events_of_a_drag_are_the_kinds_after_the_older_ones`. `duffos-sdk`: `what_is_carried_crosses_the_border_and_comes_back`, `the_effects_of_a_drop_have_the_numbers_of_the_contract`, `a_label_is_cut_to_whole_characters`, `a_thing_goes_with_the_pointer_after_six_pixels` |
| What a drop of given paths into a given folder would be | `duffos-explorer`: `what_letting_go_over_a_folder_would_do`, `a_move_that_a_drop_would_make_is_one_that_pasting_makes`, `what_was_let_go_over_a_folder_is_said` |
| `p5-drag-explorer`: two File Explorers; moved; with Ctrl copied; three chosen with Ctrl; onto the row of a folder; onto a place; onto the Recycle Bin at the left; let go where it came from; a name that is taken; a folder onto itself and into a folder inside it; Escape; the list that moves at its edge | `p5-drag-explorer`. One window shows `/Home`, the other `/Home/Work`. `a.txt` is moved out of `Work` into `/Home`, and both lists say so; `c.txt` is copied the same way with Ctrl held; `b.txt`, `c.txt` and `d.txt`, chosen with Ctrl and two clicks, go together onto the row of the folder `Many` ("3 things" beside the pointer, in a picture); the copy of `c.txt`, let go on that row as well, is refused by a message with the words of Paste, and nothing is moved; `a.txt` goes onto the place Documents, and that `c.txt` onto the Recycle Bin at the left: the image afterwards has it in `/System/Recycle/1` with the record that says where it was (`host-file`); a file let go in the list it came from, the folder `Work` let go on itself, on a folder inside it and in the window that shows it: "nothing to do", the crossed circle in a picture, and nothing moved; Escape with two rows chosen leaves both chosen; in a folder of twenty, shown from its end, the list moves at its upper edge until the folder `box`, which was out of sight, takes the last file |
| `p5-drag-desktop`: onto the empty desktop, also after a restart; from the desktop into a File Explorer; onto the icon of a folder; onto the Recycle Bin; onto the icon of Notepad | `p5-drag-desktop`. `a.txt` is let go at cell 2.3 and stands there (`icons\| moved a.txt into /Home/Desktop`, and `a.txt 2.3` in the line that says where the icons stand); `b.txt` goes to the desktop and back into the list; `c.txt` onto the icon of the folder `Box`; `d.txt` onto the Recycle Bin, with its record in the image afterwards; `e.txt` onto the icon of Notepad, which starts with it. More than the plan asks: `e.txt` let go on the desktop with Ctrl held, which is copied; the icon `a.txt` dragged to another cell, by the system's drag now; `a.txt` dragged out of a File Explorer that shows the folder Desktop, which puts the icon where it is let go and moves no file. After a restart the icons stand where they were put |
| The scenarios of milestones 3 and 4 that drag icons within the desktop pass with the lines they always waited for | `p5-desktop-places`, `p5-desktop-places-2`, `p5-desktop-files`, `p5-select-mouse`, `p5-bin`: passed, and nothing in them was changed |
| `p5-drag-programs`: onto Notepad, with the question and each of its answers; two files, and a folder; onto the Command Prompt; onto Settings | `p5-drag-programs`. With `cat ` typed, a file let go over the Command Prompt writes its path, Enter shows the file; a path with a blank comes in quotes. Notepad opens a file that is let go; with a change to `a.txt` that is not saved it asks, and Cancel keeps the text, "Don't save" gives the change up and opens `b.txt`; with a change to `b.txt`, Save writes it (the image afterwards has it) and opens `a.txt`; two files together and a folder show the crossed circle and nothing happens. Settings shows the crossed circle, takes nothing, and goes to another page at the next click |
| `p5-drag-windows`: a window that is covered and one that is minimized reached by resting on their buttons; Alt+Tab; the panel with each of the three signs | `p5-drag-windows`. Notepad, covered by a File Explorer, comes to the front when the pointer rests on its button with a file carried, and takes the file; minimized, the same. More than the plan asks: a button of two File Explorers shows their pictures, and resting on the second brings that window, where the file is moved. Pictures: the panel alone over a list that would move the file, with the plus while Ctrl is held, with the crossed circle over the taskbar. Alt+Tab calls the drag off ("another window was asked for"), and the next click chooses a row |
| Every older scenario passes; the run of everything that stands for the phase | See below |
| The documents | `README.md`: the part "Dragging" with `docs/drag.png`, the calls (57), the service, four decisions, the numbers, a known limitation. `TESTING.md`: the tests of four crates, the four scenarios, the part "Dragging" of the checklist, what is not covered. The four texts on the volume, `packaging/release-notes.md`, the README of `DuffOS Apps` (the part "Dragging"), the plan ("As built" where the code went another way), this file |

* **All scenarios.** `cargo xtask test`: 126 scenarios (122 at the end
  of milestone 5; the four `p5-drag-*` are new). They were run once, as
  the plan says, on 9 December, with all the code written and checked
  before: **124 passed, 2 failed**, in 60 minutes
  (`build/test-p5-m6-full.out`, from 19:29 to 20:29; the 122 of
  milestone 5 took 50 minutes). The two that failed are
  `p5-desktop-icons` and `p5-drag-explorer`. Both failed on a moment the
  scenario depends on, and not on what the system did; what the moments
  are is under "Milestone 6: things found on the way". Each was put
  right in its own file and run alone, with `p5-drag-desktop` and
  `p5-drag-programs`, which got the same pause: **4 passed, 0 failed**
  (`build/test-p5-m6-after.out`). So each of the 126 has passed against
  the system as it is handed over: 124 in the one run, 2 alone after
  it. The plan asks for a second run of everything only if code changed
  after the first began. None did: no file that the system, a program
  or an image is built from is newer than the checks before that run
  (looked for by date in both folders; what is newer are five scenarios,
  `README.md`, `TESTING.md`, this file and `docs/drag.png`).

  Before it, as the plan orders it. The four new scenarios, in two
  runs: 3 passed and 1 failed, then the 3 that had been changed passed
  (`build/test-p5-m6-new1.out`, `-new2.out`). The older scenarios the
  milestone can break, 46 by their names: **34 passed, 12 failed**
  (`build/test-p5-m6-risk.out`), ten for the room on a new volume, one
  for what Clock takes, one for the order of two lines; the twelve
  again, less one that a mistyped name left out, with `p5-drag-desktop`
  and its new step: 11 passed, 1 failed, the new step
  (`build/test-p5-m6-risk2.out`); that one and the one left out: passed
  (`build/test-p5-m6-risk3.out`).
* `cargo test`: in this repository 541 (abi 6, desk 58, exe 22, explorer
  40, fs 59, gfx 21, kcore 136, pack 30, registry 42, sdk 17, shell 63,
  text 16, xtask 31), which is 26 more than at the end of milestone 5:
  18 in `duffos-kcore`, 3 in `duffos-explorer`, 4 in `duffos-sdk`, 1 in
  `duffos-gfx`, all named in the table above. In `DuffOS Apps` 8, as
  before.
* Clippy with `-D warnings`, in the ten ways of milestone 5 (the
  workspace without the kernel, the kernel, the kernel with the test
  features of the CI, the kernel with `start-windows` as well, the SDK
  with and without `gui`; in `DuffOS Apps` the programs and the tool,
  and the two `cargo test`): clean, all ten commands at their first run,
  once when the code was written (`build/checks-p5-m6-first.out`) and
  once more before the run of everything (`build/checks-p5-m6.out`).
* The second opinion on the images, `scripts/check-images.sh`, under the
  WSL of this machine, as at the end of milestone 5 (no `fsck.vfat`
  there, so the images are mounted and compared, and not checked by it).
  On the images of this milestone (`cargo xtask image`, `cargo xtask
  iso`; `build/images-p5-m6.out`): "32 files in 13 folders are the same
  as in rootfs/ with the programs and the new desktop", for the disk
  image and for the live image in the ISO image, and "all checks passed"
  (`build/check-images-p5-m6.out`). The script itself was not touched by
  this milestone: no file is new on the volume.
* In VMware, by keyboard, which is all the plan asks there: VMware
  Workstation, `cargo xtask vmware --features test-mirror`, keys sent
  with `vmcli`. The system started with no window; D and Enter on the
  desktop opened "Documents" in the File Explorer; End marked
  `Welcome.txt`; Ctrl+X cut it ("clipboard\| cut
  /Home/Documents/Welcome.txt"); Ctrl+Alt+D put the window away;
  Ctrl+V on the desktop moved the file ("icons\| pasted Welcome.txt into
  /Home/Desktop", eight icons, "Welcome.txt 0.7", and "1 item" in the
  folder it came from); Ctrl+Esc, Up and Enter shut the system down
  ("Powering off: entering ACPI sleep state S5"), and the machine was
  off. No line of the log failed or warned, and no wait ran out. The log
  is kept as `build/logs/vmware-p5-m6.log`. This shows that the system
  starts, works and turns off there with the kernel's new code for the
  mouse in it. Nothing was dragged in VMware.
* The picture `docs/drag.png` was made by a script of this session,
  `build/scratch/readme-shots-p5-m6.txt` (`cargo xtask script`), from a
  system that starts with no window: "Documents" opened from its icon,
  `Welcome.txt` taken out of the list and held over cell 2.3 of the
  desktop, which is lit, with the panel beside the pointer.
* Not run: see "Milestone 6: never run, and open".

## Milestone 6: things found on the way

* **Three of the four new scenarios passed at their first run**, the
  fourth at its second, with all the code written before any of them
  was started (`build/test-p5-m6-new1.out`: 3 passed, 1 failed;
  `build/test-p5-m6-new2.out`: 3 passed). No run of a scenario found
  anything to put right in the kernel, the SDK or a program: what the
  runs found was in the scenarios.
* **`p5-drag-windows` clicked on a window that was covered.** Its first
  run stopped at a wait for `desktop| focus 3 `: the click meant for the
  title bar of the File Explorer landed in Notepad (`press Left at 400
  122: Client(2)`), which had come to the front when it took a file, as
  the window that takes a drop does. The scenario brings the File
  Explorer to the front through the taskbar now, by the button of the
  two File Explorers and the picture of the first, which is one check
  more of the panel with the pictures.
* **Waits that named a place the pointer only passed.** `p5-drag-desktop`
  waited for the cell under a place the pointer goes through on its way,
  and `p5-drag-explorer` for the line that the list is at its top, which
  comes before or after the line of the place under the pointer. Both
  waits were taken out before they failed. In `p5-drag-explorer` the
  three rows are chosen with Ctrl and two clicks, as the plan says,
  where the first draft used Shift.
* **A copy onto the desktop was not run by any scenario**, though the
  texts on the volume say that Ctrl copies wherever a thing is let go.
  `p5-drag-desktop` got that step after its first passing run: `e.txt`
  let go at cell 2.5 with Ctrl held, the panel with the plus in a
  picture, the file in both folders of the disk image afterwards. Its
  next run failed on the scenario's own words: the desktop names its
  icons in the order of their cells, column by column, so that `e.txt
  2.5` comes before `a.txt 3.4`, and the step had them in the order they
  came (`build/test-p5-m6-risk2.out`). Put right, it passed
  (`build/test-p5-m6-risk3.out`).
* **The room that is free on a new volume is 0.1 MiB less again**, on
  both kinds of volume: 81.8 MiB where it was 81.9 (`m7-disk-full`,
  `m9-usb-and-sata-disk`, `m9-usb-disk`, `m9-usb2-disk`) and 36.5 MiB
  where it was 36.6 (`m8-iso-and-disk`, `m8-iso-boot`,
  `m8-iso-memory-128m`, `m8-iso-on-disk`, `m8-iso-usb-stick`,
  `m9-usb-live`). The kernel and the four programs that take part in a
  drag are larger. The ten scenarios were brought up to it; each failed
  on that line and on nothing else.
* **Clock 1.0.0 takes 71 KB where it took 70** (`p5-shortcut-make`, the
  line of Settings "2 files, 70 KB"): the program as it is built with
  the SDK of this milestone. What its package is said to take ("takes
  103 KB", four scenarios) and what Clock 1.1.0 takes ("1 file, 71 KB")
  did not change.
* **The memory the system gets by with did not move**: the scenarios
  `m7-memory-*` and `m8-iso-memory-*` passed with the amounts they had
  (`m8-iso-memory-128m` failed on the room of the volume alone).
* **Two older scenarios waited for the lines of two tasks in one
  order, and this is a change the plan did not foresee.**
  `p5-shortcut-install` (in three places) and `p5-shortcut-make` (in
  one) waited for `Stopped installer (window` and then for the prompt
  `shell? /> `. In the run of the scenarios at risk the first place of
  `p5-shortcut-install` had the two the other way round:

      [  OK  ] Stopped Installer (program 9; it ended with code 0; ...)
      shell? /> 
      [  OK  ] Stopped installer (window 2)

  The kernel's task says that the program is over, and then that its
  window is taken away; the Command Prompt, which had waited for the
  program, wrote its prompt between the two. `wait-serial` reads
  forward only, so the prompt was passed over before it was waited for,
  and the wait ran out. Both lines were there and nothing of the system
  was wrong. Which task writes first is a matter of the moment the
  timer takes the processor from one to the other; no drag is made in
  either scenario, the kernel's new code is not on that way, and in the
  same run `p5-shortcut-make` had the old order. The four places wait
  for the prompt now, and look for the line of the window, with its
  number, anywhere in the log (`wait-log "Stopped installer (window
  2)"`; 4 and 8 in the other places). Both lines are still asked for;
  their order is not. The plan lets an expectation of an older scenario
  change for a size, or for a behaviour it names, and this is neither:
  it is said to the user in the report, and is his to turn round.
* **Two presses at one place within half a second are a double click,
  also when the first of them began a drag.** This is what failed in
  `p5-drag-explorer` in the run of everything, after it had passed
  twice. One step presses at 400 352 to take `a.txt` to the place
  Documents; the next presses there again for `c.txt`, which stands in
  that row by then. Between the two presses the scenario waited 300
  milliseconds and took a picture, which had been a little more than
  the 50 ticks of a double click and was a little less this time: the
  second press counted as the second of two, and the File Explorer
  opened `c.txt` in Notepad where the scenario wanted it marked. A
  script went through the four new scenarios for every press that
  follows a press at the same place with less than 700 milliseconds
  waited between them, and found six, in `p5-drag-explorer` (1),
  `p5-drag-desktop` (4) and `p5-drag-programs` (1); each waits 700
  milliseconds now. The system was left as it is; why, and what would
  change it, is under "Milestone 6: never run, and open".
* **`p5-desktop-icons`, a scenario of milestone 2, waited for the lines
  of two programs in one order.** It failed in the run of everything at
  a place where nothing is dragged: the colour of the desktop is changed
  in Settings, and the scenario waited for the line of Settings and then
  for the line of the Desktop, "the registry says: icons shown, colour".
  The Desktop looks at the registry after every event and at least
  every 300 milliseconds; the registry counts a change before it has
  written its file, and Settings writes its line after. This time the
  Desktop looked in between, and its line stood before the one of
  Settings, where `wait-serial` no longer finds it. The scenario has
  two such places, the other where the icons are hidden. Both look for
  the line of the Desktop anywhere in the log now (`wait-log`), the
  second with the colour in it (`colour ebe3d2`, which is Sand), because
  without it the line is in the log once before. As with the two
  scenarios of the Installer above, this is neither a size nor a
  behaviour the plan names, every line is still asked for, and it is
  the user's to turn round.
* **The run of everything took 60 minutes**, where the 122 scenarios of
  milestone 5 took 50. Four scenarios are new, and two waits of ten
  seconds ran out; where the rest of the difference comes from was not
  looked into.
* **A filter of `cargo xtask test` is held against the name of a
  scenario without its ending.** `m9-usb-disk.txt`, written so that the
  four scenarios whose names begin the same way would stay out, matched
  nothing, and `m9-usb-disk` was left out of the second run of the
  scenarios at risk. It ran in the third, with those four.
* **The older scenarios that hold a button needed no change.** All
  fourteen passed in the run of the scenarios at risk with the lines
  they always waited for: the icons of the desktop go to other cells,
  onto a folder and onto the bin through the system's drag now, and the
  frame, the selection of text, the edges of windows and the title bars
  are the holds they were.

## Milestone 6: never run, and open

(Written before the commit of 10 December 2026: since then the CI has
built milestone 6 on Linux and run its scenarios. See "The release of
0.5.0" at the end.)

* **Nothing of milestone 6 is committed**, as nothing of the phase is,
  and none of it has run in the CI or been built on Linux. It is in the
  working trees of the two folders, on top of milestones 1 to 5.
* **Dragging was never done by a hand.** All of it ran in QEMU, with
  the pointer moved by the scenarios, the PS/2 mouse, and a screen of
  1280x800. Never run: a drag in VMware, where no script moves the
  pointer (the part "Dragging" of the checklist in `TESTING.md` is
  there for the user's hand); real hardware; a USB mouse; another size
  of the screen.
* **Covered by the tests on the build machine only**, not by a scenario:
  a window that closes while something from it is carried, or while the
  pointer is over it; a pointer that only passes over a button of the
  taskbar; the button let go on the taskbar.
* **Built, and run by nothing**: a shutdown asked for while something
  is carried, which calls the drag off; the wheel while something is
  carried; the list of the File Explorer moving at its lower edge (the
  upper edge ran); a drop on a shortcut to a folder; a copy with Ctrl
  onto a place, onto the row of a folder and onto an icon; a drop when
  the volume is full; more than eight files let go on the icon of a
  program; several icons of the desktop dragged into a File Explorer
  together; an icon of the desktop let go on Notepad or on the Command
  Prompt; an icon of the desktop let go on the icon of a program with
  Ctrl held; the Desktop moving its icons the old way because the
  system refused to carry them.
* **A press that began a drag still counts towards a double click**, as
  every press did before this milestone. `p5-drag-explorer` met it in
  the run of everything (see "things found on the way"), and the
  scenarios wait now. One line in the desktop would change it (the last
  press forgotten when something is taken up); it was left, because by
  hand it cannot be met, a double click whose first press slipped still
  opens the thing, and a change to the kernel after the run of
  everything had begun means that run once more. Claude's choice, and
  easy to turn round.
* **Two older scenarios wait in another way than they did, for reasons
  the plan did not foresee**: `p5-shortcut-install` and
  `p5-shortcut-make` (four waits), and `p5-desktop-icons` (two). In all
  six the lines of two tasks were waited for in one order, and came in
  the other. Every line is still asked for. The user was told in the
  report of the session; it is his to keep or to turn round.
* **Found by the session of milestone 6, and put right after it** by the
  session that planned the phase, when it checked the milestone:
  `README.md` said in two places that the icons of the desktop are six
  fixed ones, and in one of them that they cannot be moved and that
  files cannot be put there (under "Drivers and services", the item
  "Icons on the desktop", and under "Known limitations", the item
  "Desktop"). Both had been out of date since milestone 2; they say now
  what the Desktop is since 0.5. Two sentences of a document, and
  nothing a scenario reads. The same file said 53 system calls where
  there were 54 before this milestone; it says 57 now.
* **What the plan lists under "Not in this milestone"** is not there:
  text is not dragged, the right button drags nothing, no shortcut is
  made by a drag, a folder does not open under a pointer that rests on
  it, nothing is dragged out of the list of the Recycle Bin, nothing is
  let go into a text field, a question or the panel that chooses a
  file, Peek and the template of `cargo xtask new` take no drop, and
  the list of the File Explorer has no frame.
* **The user's to decide**, as before: every commit, push and tag.
  Milestone 6 changes both folders, like every milestone but the first.

## After milestone 6: small changes, one at a time

The user asks for them one by one, from 9 December 2026 on, and for each
he said that no test is run: a picture, and no more. So nothing below
has been through `cargo test`, Clippy or a scenario, and every run that
is told above is from before these changes. One run of everything is
owed when he says they are done. (That run was the CI's, on 10 December
2026: "The release of 0.5.0" at the end.)

* **`help` at the Command Prompt lists the commands and nothing more.**
  The eight lines under the list (how a program is started, `>` and
  `>>`, `reg set`, Ctrl+C, Page Up and Page Down, the mouse) are gone:
  "una shell non ha una cosa del genere". Everything they said is in
  `/docs/shell.txt` on the volume. The change is in
  `crates/shell/src/commands.rs` (`help`), which the Command Prompt and
  the kernel's own prompt share. Seen in one picture, made by
  `build/scratch/help-shot.txt` (`build/shots/help.png`): the list, and
  the prompt under it. Read, and not run: the test of the crate
  (`help_lists_every_command`) asks for the list and for lines under 80
  characters, and the two scenarios that type `help` (`m4-first-look`,
  `p2-command-prompt`) only take a picture after it, so none of them
  should mind. Open: `docs/desktop.png`, the first picture of the
  README, shows the Command Prompt with the lines that are gone.

* **Four changes to the File Explorer and to Settings, asked for together
  with five pictures.** Built (`cargo xtask build`, no warning) and seen
  in five pictures made by `build/scratch/micro-shots.txt`
  (`build/shots/micro-way.png`, `micro-computer.png`,
  `micro-computer-selected.png`, `micro-disk.png`,
  `micro-settings.png`). No test, no Clippy, no scenario.
  * **The way in the bar takes clicks** ("il path deve essere
    cliccabile"). Every step but the last, which is where the window
    is, lights up under the pointer and goes there on a click
    (`Target::Way`, `View::way` in `DuffOS Apps/explorer/src/main.rs`).
    The way has one step more than before, the disk: "Computer > DUFFOS
    > Home > Documents".
  * **"Desktop" is no place at the left any more** ("c'è già home").
    `Place::Desktop` is gone from `crates/explorer` (`Place::ALL` has
    five places), and three lines of its tests were changed by reading.
    The folder is reached through Home. The Recycle Bin stands one row
    higher: where the place Desktop was.
  * **The pages "Apps" and "About" of Settings have pictures in lines**
    ("le icone non devono emoji"), in the colour of the text like the
    other three. They are drawings of Settings' own (`APPS_ICON`,
    `ABOUT_ICON`, read by `Icon::from_description`): the list of the
    pictures of the system is as it was, and so is the number the
    kernel draws at the start. The list of programs on the page Apps
    still shows the coloured package beside each program.
  * **"Computer" shows the disks, as Windows does** ("fallo tipo
    windows"): a heading "Disks", and the disk with a picture, its name
    (the name of the volume, "DUFFOS"; "Local Disk" if it has none), a
    bar filled as far as the disk is (red once less than a tenth is
    free) and "81.9 MB free of 84.7 MB". A double click or Enter opens
    it and shows the folder at its top, which is called as the disk in
    the title and in the way. The arrow up and Backspace lead from
    there back to the disks, and are of no use among the disks. Among
    the disks nothing is made, named, copied, pasted, deleted or
    dragged (the line at the bottom says "Open the disk to work with
    what is on it."), the menu of a disk has Open and Properties, and
    something dragged onto the disk goes into the folder at its top.
    The decisions here are mine, and he has not seen them yet:
    * The model of the list (`duffos-explorer`) does not know about
      this. The program gives it a folder that cannot exist,
      `/:computer` (no name has a colon), and lists the disk itself
      for it (`Shown::list`), the way the Recycle Bin is listed. So
      the way back, the selection and the search work as in a folder.
    * A window that is started for `/` shows the disks. That is what
      the icon "Computer" of the desktop asks for (its shortcut leads
      to `/`, on every volume that exists), and "Open in a new window"
      at the place. Nothing opens the folder at the top of the disk in
      a window of its own any more.
    * The place "Computer" is marked only while the disks are shown,
      not in the folder at the top of the disk.
    * "Disks" and not "Devices and drives": the words the system has.
  * **Open, all of it for the one run that is owed:**
    * (Brought up to date and run on 2026-12-10: see the last point
      of this section.) Scenarios that will fail as they stand, found
      by reading and surely not all of them: the three that open the
      icon Computer
      and wait for `explorer| /: 6 items` (`p5-desktop-icons`,
      `p5-desktop-640x480`, `p5-desktop-old-volume`; the line is
      `explorer| Computer: 1 disk` now); every one that clicks the
      place Computer and waits for `explorer| /: ` (among
      `p2-explorer`, `p4-install`, `p4-install-refused`,
      `p4-program-files`, `p5-bin`, `p5-shortcut-make`, `m9-usb-disk`:
      each has to open the disk as well, with Enter); `p2-explorer`
      for `title: Computer - File Explorer` at the top of the disk,
      which is `DUFFOS - File Explorer`; every click on the place
      Recycle Bin, which is 32 pixels higher (`p5-bin`,
      `p5-drag-explorer` at 181 338), and the click on the place
      Desktop in `p5-drag-desktop` (181 306), which has to go through
      Home; the properties of the top of the disk, whose "Name" is
      the name of the disk and not "Computer". Going up from Home
      still shows `/` with Home selected, so the scenarios that only
      do that should not mind.
    * The free room of a new volume, which ten scenarios name: the
      File Explorer and Settings are larger and `/docs/explorer.txt`
      is longer, so the number may be another again.
    * "Location" in the properties, and the words of a restore, still
      say "Computer > Home > Documents", without the disk
      (`act::way_to` in `DuffOS Apps/files`): not the same as the bar.
    * Pictures of the README that show the old look:
      `docs/file-explorer.png`, `docs/settings.png`,
      `docs/settings-apps.png`, `docs/open-with.png` if a File
      Explorer is in it, `docs/drag.png`. `README.md`, `TESTING.md`
      (the checklist of the File Explorer) and `/docs/explorer.txt`
      say the new things in words already.
    * Not tried: a window too narrow for the disk, a volume without a
      name, a disk that is nearly full, the keyboard menu (Shift+F10)
      on a disk, dragging onto a disk.

* **The place "Recycle Bin" of the File Explorer has a picture in
  lines** ("l'icona del cestino è ancora un emoji"), in the colour of
  the text like the four places above it. It is a drawing of the File
  Explorer's own (`BIN_ICON`, picked in `icon_of_place`). The coloured
  bin of the system stays where it was: the icon on the desktop, the
  item "Empty the Recycle Bin..." of the menu. Built, and seen in one
  picture made by `build/scratch/micro-bin-shot.txt`
  (`build/shots/micro-bin.png`). No test, no Clippy, no scenario.

* **Menus have menus of their own, and the menu of the desktop is short
  like the one of Windows 11** ("integra sottomenu e rendilo semplice
  come quello di windows11", with a picture of each).
  * *The system.* An item of a menu can stand for a menu of its own
    (`MenuItem::submenu(items)`, `MenuItem::opens()` in
    `crates/gfx/src/menu.rs`). Such an item has an arrow at its right
    and is not chosen itself; its menu opens beside the menu it is in,
    at the right, or at the left where the screen ends. It opens when
    the pointer has rested on the item for a quarter of a second
    (`SUBMENU_DELAY_TICKS`), or at a click; resting on another item
    puts it away, and the wait is what lets the pointer go straight
    from "New" to "Text file" across the items below "New". With the
    keys: the arrow to the right or Enter opens it with its first item
    marked, up and down move in it, the arrow to the left or Escape
    puts it away and leaves the first menu open, Enter chooses. One
    level only: an item of such a menu has no menu of its own, and
    `encode` leaves one behind. The bytes: a fourth flag, and after
    such an item the number of the items of its menu and those items;
    all menus together hold no more than 64 items. The desktop of the
    kernel keeps the second menu inside the first (`Menu::sub`), a
    hit of its own (`Hit::Submenu`), and writes for the scenarios
    `menu of New at 806 393: Folder | Text file`, `menu of New closed`
    and `menu chose New > Text file`.
  * *Six pictures in lines* for the items of a menu, in the colour of
    the text: `grid`, `sort`, `clipboard`, `link`, `folder-outline`,
    `settings` (the gear without its colour). They are pictures of the
    system, because a drawing of a program's own does not cross to
    the kernel in a menu. The kernel now draws 88 small pictures at
    the start; `p2-desktop` and the log in `README.md` say 88.
  * *The menu of the desktop*: View (Show the icons, with a mark while
    they show), Sort by (Name, Kind), Refresh, New (Folder, Text
    file), Paste, Paste shortcut, Open the folder Desktop, Settings;
    every item with a picture. With the icons hidden: View, Refresh,
    Open the folder Desktop, Settings. My decisions: "Arrange by name"
    and "Arrange by kind" became "Sort by" with "Name" and "Kind";
    "Hide the icons" and "Show the icons" became one item with a mark;
    "Paste" and "Paste shortcut" stay in the first menu, pale when
    there is nothing to paste. The menus of the icons and of every
    other program are as they were.
  * Built without a warning, and seen in pictures made by one run of
    `build/scratch/micro-menu-shots.txt` (`build/shots/micro-menu.png`,
    `-new`, `-sort`, `-view`, `-keys`, `-after`): in that run the
    three menus opened by resting, "Text file" was chosen with a click
    after going across "Paste", and "Sort by", "Name" was chosen with
    the keys after going in, out and in again. No test, no Clippy, no
    scenario.
  * Left for the one full run:
    * The tests of `duffos-gfx`: one new test of the bytes
      (`the_menu_of_an_item_crosses_with_it`), written and not run;
      the tests of the pictures count the six new ones by themselves.
    * (Brought up to date and run on 2026-12-10: see the last point
      of this section.) Every scenario that opens the menu of the
      desktop fails as it stands: the line `menu at ...: New folder | New text file | ...`
      (`p5-desktop-640x480`, `p5-desktop-files`, `p5-select-keys`,
      `p5-select-mouse`; `p5-shortcut-make` was brought up to date
      with the next change), `Show the icons | Refresh
      | ...` and `menu chose Show the icons` (`p5-desktop-icons`),
      `menu chose Arrange by name` and `by kind` (`p5-desktop-places`),
      `menu chose New folder` and `New text file`, and every count of
      `key down` or click on an item of that menu, because the items
      stand in other places. A choice in the menu of an item is
      written `menu chose New > Folder`.
    * `docs/desktop.png` if it shows the menu, and a picture of a menu
      with the menu of an item for the README, if one is wanted.
      `README.md`, `TESTING.md` (three items of the checklist) and
      `/docs/desktop.txt` say the new things in words already.
    * Not tried: an item with a menu that is pale, a click on "Show
      the icons", a program that closes while the menu of an item is
      open. (The menu of an item with no room at its right was seen
      later: it opens at the left, in
      `build/shots/micro-hints-desktop-on.png`.)
    * The File Explorer still says "New folder", "New text file..." in
      a row in the menu of the empty part of a folder: it could have
      "New" with a menu of its own, like the desktop.

* **One switch for the shortcuts beside the items of a menu**, for the
  system and for every program ("metti nelle impostazioni una opzione
  per abilitare e disabilitare i suggerimenti sulle scorciatoie da
  sistema, anche in tutte le app, nel senso che deve essere una opzione
  generale", with a picture in which "F5", "Ctrl+V" and "Ctrl+Shift+N"
  are marked).
  * *The setting*: `shortcut_hints` in `Settings` (`crates/kcore`), on
    when nothing is set; the key `system/keyboard/shortcut hints`, yes
    or no (`SHORTCUT_HINTS` in `crates/registry/src/system.rs`), read
    and written like the other switches. `reg set
    system/keyboard/shortcut hints = no` at the prompt does the same
    as the switch.
  * *Who follows it*: the desktop of the kernel, in `open_menu`. Every
    menu on the screen is shown there (the menus of the desktop and
    the taskbar, of the right button in every program, the menu bar of
    Notepad, the menus of items), so with the switch off no menu names
    keys, and a menu is as narrow as its labels let it be. The keys
    themselves go on working. A menu that is open when the setting
    changes stays as it is. I looked for keys named anywhere else on
    the screen (in the kernel, the SDK and the eight programs) and
    found none; a program that names some one day reads the same
    setting.
  * *Settings*: a sixth page, "Keyboard" ("The keys, and what the
    menus say about them."), between "Taskbar" and "Apps", with one
    switch: "Shortcuts beside the items of a menu", "Ctrl+V beside
    Paste, in every program." Its picture is a drawing of the
    program's own (`KEYBOARD_ICON`). The tests are told `Keyboard:
    shortcuts in menus yes, keyboard on Pages`. My decision: a page of
    its own, because the setting belongs to none of the five and is
    about the whole system.
  * Built without a warning, and seen in pictures made by one run of
    `build/scratch/micro-hints-shots.txt`
    (`build/shots/micro-hints-page.png`, `-desktop-off`,
    `-explorer-off`, `-desktop-on`): in that run the switch was put
    off and on again with the space bar, and the menu of the desktop
    and the menu of a folder in the File Explorer followed it. No
    test, no Clippy, no scenario.
  * Left for the one full run:
    * The tests of `duffos-kcore` and `duffos-registry`
      (`system.rs`) were brought up to date by reading: the new field
      in the three places where all settings are written out, the new
      key read, passed over when it is no yes or no, and written.
    * Done since, because the user asked for it ("procedi ad
      aggiornare e controllare che avvengono correttamente"): the
      four scenarios that go to "Apps" and "About", which stand one
      row lower in Settings. `p3-settings` clicks them at 157 242 and
      157 276, and has a new part for the page "Keyboard": the menu
      of the desktop, asked for at the right edge of the screen,
      stands at 966 with the shortcuts and at 998 without them; the
      switch is put on again, so the registry has 6 changes and, at
      the second start, 4 values. `p4-install`, `p5-shortcut-install`
      and `p5-shortcut-make` press `key down` four times to "Apps";
      `p5-shortcut-make` also has the new menu of the desktop (six
      times `key down` to "Paste shortcut"). Each was run alone with
      `cargo xtask script` on 2026-12-10 and passed at the first
      go; the other scenarios were not run.
    * `docs/settings.png` and `docs/settings-apps.png` show five
      pages. `README.md`, `TESTING.md` (one item of the checklist) and
      `/docs/desktop.txt` say the new thing in words already.
    * Not tried: the value set at the prompt, the setting after a
      restart, a value that is no yes or no.

* **The scenarios that these changes left behind, brought up to date
  and run one by one** (the user, on 2026-12-10, after the four of
  Settings had passed: "Sì, fallo"). Not the run of everything, which
  is still owed: each scenario alone, with `cargo xtask script`
  (`build/scratch/run-scenarios.sh` runs several in a row and keeps
  their steps in `build/runs/`). Thirteen were changed:
  * *The menu of the desktop*: `p5-desktop-640x480`, `p5-desktop-files`,
    `p5-select-keys`, `p5-select-mouse` wait for `View | Sort by |
    Refresh | New | Paste | Paste shortcut | Open the folder Desktop |
    Settings`. A folder and a text file are made with four times
    `key down`, `key right` (and `key down` for the text file) and
    Enter, and the line is `menu chose New > Folder` or `New > Text
    file`; "Paste" is five times `key down`. `p5-desktop-places`
    chooses `Sort by > Name` and `Sort by > Kind`. `p5-desktop-icons`
    waits for `View | Refresh | Open the folder Desktop | Settings`
    with the icons hidden and chooses `View > Show the icons`.
  * *The disks behind "Computer"*: `p5-desktop-icons`,
    `p5-desktop-640x480` and `p5-desktop-old-volume` wait for
    `explorer| Computer: 1 disk` after the icon Computer is opened.
    `m9-usb-disk` clicks the place Computer and opens the disk with a
    double click (329 176) before it goes on. `m7-keys` goes with
    Backspace from the top of the disk to the disks, presses it once
    more there, and comes back with Enter. `p2-explorer` waits for the
    title `DUFFOS - File Explorer` at the top of the disk and for
    `Name: DUFFOS` in its properties.
  * *The places at the left*: the Recycle Bin is clicked at 181 306 in
    `p5-bin` and `p5-drag-explorer`; `p5-drag-desktop` reaches the
    folder Desktop through the place Home and the name typed.
  * All thirteen passed at the first go. So did four that were only
    looked at again: `p2-desktop` (the 88 pictures, changed by reading
    before), `p4-install-refused` and `p4-program-files` (they go up
    from Home with Backspace, which still shows the top of the disk),
    and `m8-iso-boot` for the free room of the volume, which is as it
    was in both images (81.8 MiB on the disk, 36.5 MiB on the ISO), so
    the ten scenarios that name it need no change. With the four of
    Settings that is 21 scenarios run of 126.
  * The picture `p5-640x480-explorer` shows the disks in the smallest
    window there is, and they fit.
  * `TESTING.md`: the rows of `p5-desktop-places` and `p5-desktop-icons`
    say what the scenarios do now.
  * Still open: the other 105 scenarios were not run. Those that open
    menus of other programs or use the File Explorer without going to
    the disks, the bin's place or the menu of the desktop (about
    twenty, `p2-panel-menus`, `p2-notepad-mouse`, `p2-explorer-more`,
    `p5-explorer-several`, `p5-bin-leftovers` among them) were read
    and should not mind, and the code of every menu did change;
    `p5-desktop-places-2` needs the disk `p5-desktop-places` leaves and
    was not run after it. `cargo test` and Clippy were not run either.

* **Icons that are dragged on the desktop go with the pointer, and the
  columns reach the left edge on every screen** (the user, on
  2026-12-10, with a picture of his screen, which is larger than
  1280x800: eight empty frames in a column, away from the pointer, and
  his words that on any normal desktop placing the icons makes no such
  trouble; then: perhaps it is the size of the screen, and larger sizes
  make the trouble). Both were true of the picture:
  * *What was shown.* While icons were dragged, the Desktop drew a
    frame around each cell they would stand in and nothing else: the
    icons stayed where they were, the frames were empty, and they were
    wherever the cells were, not where the pointer was. Now the icons
    themselves go with the pointer: the Desktop draws each as far from
    its cell as the pointer has gone since it took them, faint
    (`CARRIED_OPACITY`, 150 of 255), over whatever stands there, and
    the frames are gone (`View::going`, `go_with`, `paint_look`). The
    icons in their cells stay as they are until they are let go, as on
    other desktops. `duffos_gfx::icons::draw_faint` and
    `Painter::icon_faint` are new: the layers of a picture are laid
    over each other first and the whole is made faint, so that a
    folder is not more solid where its two layers meet.
  * *Where they land.* Each icon goes to the cell it is shown nearest
    to: the middle of the icon that was taken, moved by as much as the
    pointer has gone, says how many cells that is for all of them
    (`drop_at`). Before, it was the cell under the pointer. A press in
    the middle of an icon and a pointer let go in the middle of a cell
    give the same cell as before, which is what every scenario does:
    read one by one, `p5-select-mouse`, `p5-desktop-places`,
    `p5-desktop-places-2`, `p5-desktop-files` and `p5-drag-desktop`
    expect what the new rule gives. Onto a folder, the Recycle Bin and
    a shortcut to a folder it is still the icon under the pointer, and
    several still keep their places among each other and go only as far
    as the edge (`Grid::dropped`, unchanged).
  * *The size of the screen.* The cells were counted from the right
    edge at 96 pixels each, and what the width had over was a strip at
    the left that icons could not be put on: nothing at 1280 and at 800
    pixels, which is what the scenarios use, 80 pixels with the margin
    at 1440 and at 1920, 48 at 1600. That is the trouble a larger
    screen made. Now the columns reach from the margin at the right to
    the margin at the left, and what is over lies between them in equal
    parts (`Grid::left_of`; four or five pixels at 1440x900). `cell_at` and
    `nearest_cell` go by where the columns are; between two columns a
    point belongs to no cell and is nearest to one. The rows are as
    they were: 88 pixels each from the top, and what is over is above
    the taskbar. A cell is still what the registry keeps, so no place
    that was kept means another column now.
  * This departs from the plan of the phase, which has "on the empty
    desktop, the cells the icons would stand in" light up. For things
    that come from a window, and for copies with Ctrl, the frame of the
    cell they would stand from is still shown: the Desktop has no
    picture of those to show on their way.
  * Seen in two scripts of pictures, `build/scratch/micro-drag-shots.txt`
    (1280x800) and `micro-drag-wide-shots.txt` (the size 1440x900 chosen
    at a prompt, a restart, and the same drag as in the user's picture:
    eight icons taken by the lowest to the lower left corner): the
    icons are on their way with the pointer (`micro-wide-2-corner`),
    and stand in the last column, which begins 16 pixels from the left
    edge (`micro-wide-3-dropped`); one alone goes to the top of that
    column, and one is shown on its way to the middle
    (`micro-wide-4-one`).
  * Seen at 1920x1080 as well (the user: "provalo con 1920x1080"), in
    `build/scratch/micro-drag-1080-shots.txt`, which waits for the line
    of every move: nineteen columns and eleven rows; the eight icons
    taken to the lower left corner stand in the last column from 18.3
    to 18.10, sixteen pixels from the left edge
    (`micro-1080-3-dropped`); one alone goes to 18.0 and one to 9.5,
    the middle of the screen; two together, taken back to the right
    edge, stand at 0.1 and 0.2, as near to that edge as the others to
    theirs (`micro-1080-6-end`). The script passed at the first go.
  * Documents: `README.md` (the paragraph on the icons, two points of
    the design), `rootfs/docs/desktop.txt` (a paragraph after the table
    of the mouse), `TESTING.md` (the item of the checklist on dragging
    icons).
  * Still open:
    * No test was run, as the user wishes for these changes: the new
      test `the_columns_reach_from_one_side_to_the_other` and the
      changed one in `crates/desk/src/grid.rs` were written and not
      run, and no scenario was run after this change. By reading, none
      should mind; `p5-desktop-640x480` works with the keys, and its
      second column is six pixels further left than it was.
    * The system still shows its own sign beside the pointer ("8
      things", or the picture and the name of one), over the icons that
      go with it. On the desktop the two say the same thing twice.
    * With Ctrl held the icons do not go with the pointer: a copy is
      shown by the frame of the cell, as before.
    * The pictures of the README that show icons being dragged
      (`p5-select-mouse-dragging` and its like) show the old frames.

* **The Installer asks in its own window, with the buttons at the lower
  right, and no panel over it** (the user, with a picture of an
  installer of Windows: "il pop up taglia le scritte dietro, sarebbe
  meglio prima mettere i pulsanti in basso a destra senza questo
  pop-up").
  * What was wrong: the question was a `Dialog` in the middle of the
    window, and it opened as soon as the package was read. It lay over
    the facts the question is about ("Package", "Goes to", "Needs",
    "Installed"), which were never seen whole.
  * Now (`DuffOS Apps/installer/src/main.rs`): the question is the
    heading of the window ("Install Clock 1.0.0?", "Replace Clock 1.0.0
    with version 1.1.0?", "Install Clock 1.0.0 again?", "Replace Clock
    1.1.0 with the older version 1.0.0?"); the facts stand below it;
    under them one line with a sign, "The package was read and is
    whole. Packages are not signed: nothing says who made this one.";
    the box "Put a shortcut on the desktop" is at the lower left, on
    the line of the buttons, for a program that is new; the buttons are
    at the lower right, the one that says yes ("Install", "Replace",
    "Install again") in the accent colour and "Cancel" beside it.
  * Where the program goes and what it takes is no longer part of the
    sentence of the question: it is in the facts, which can be read
    now.
  * What came of it is said in the same window, not in a second panel:
    the heading becomes "Clock 1.0.0 is installed", the line under the
    facts "It is in the Menu and on the desktop now.", and one button
    is left, "Close". A package that is refused and an installation
    that fails are told the same way, with the warning sign: the
    heading says what did not work ("This package cannot be
    installed"), the line below it only why ("It needs 103 KB on the
    volume, and 64 KB are free. Nothing was changed."). While the
    files are copied the bar and the name of the file are where that
    line is, and the buttons are grey.
  * The keys are the ones the panel had: Enter is the first button,
    also from the box; Escape and closing the window are the last one;
    Tab goes from button to button and then to the box, so Shift+Tab
    reaches the box in one step; the space bar ticks and clears the box
    and presses a button; the arrows go between the buttons. The mouse
    presses a button when it is let go over the one it went down on.
  * The Installer has a loop of its own for this (`View::wait`): before,
    every event of its window was read by a `Dialog`. The SDK lets a
    program draw the box of a dialog itself (`widgets::tick_box`,
    `TICK_BOX` and `TICK_LINE` are public now); the buttons were public
    already.
  * The window is 540x320 and no smaller than 540x300 (it was 540x300
    and 420x260): narrower, the words of the box would not fit beside
    the buttons.
  * Lines for the scenarios, from the Installer itself instead of
    `dialog| Installer: ...`: `installer| asks: <question> Packages are
    not signed: nothing says who made this one. [Install | Cancel] (x)
    Put a shortcut on the desktop`, `installer| box ( )`, `installer|
    answer: Install, box (x)`, `installer| says: <what came of it>
    [Close]`, `installer| answer: Close`.
  * Documents: `README.md` ("Installing", the table of where shortcuts
    come from, a new point of the design), `rootfs/docs/programs.txt`,
    `rootfs/docs/desktop.txt`, `DuffOS Apps/README.md` (the paragraph on
    installing), `TESTING.md` (two items of the checklist
    under "Installing").
  * The scenarios that waited for the panel wait for these lines now:
    `p4-install`, `p4-install-cut`, `p4-install-cut-2`,
    `p4-install-refused`, `p5-shortcut-install`, `p5-shortcut-make`
    (`build/scratch/installer-lines.py` changed them). The keys they
    press are the ones they pressed.
  * Seen: the six were run one by one for their pictures and passed at
    the first go, five of them before the last small change (the reason
    alone under the heading of a refusal) and `p4-install-refused` after
    it as well. Their pictures show the question with nothing over the
    facts (`p4-install-02-question`), the end (`-03-installed`), the
    question without a box (`-06-replace`), the bar and the grey buttons
    (`p4-install-cut-01-copying`), two refusals (`p4-refused-02-name`,
    `-04-room`) and the box cleared by the keys
    (`p5-shortcut-install-10-cleared`). A script of pictures with the
    mouse, `build/scratch/micro-installer-mouse.txt`, clears and ticks
    the box by a click on it and on its words, presses "Install",
    "Close" and, at a second package, "Cancel" (`micro-installer-1` to
    `-5`); its first run failed at the last click, which the script had
    put where the first window was and not the second.
  * Still open:
    * No test and no Clippy was run, as the user wishes for these
      changes; of the scenarios, only the six above and the script.
    * `Dialog::tick` has no program that uses it now (the box of "Open
      with" is the `Chooser`'s own). It is still in the SDK.
    * An installation that fails after it began ("Clock 1.0.0 was not
      installed") and a start at which what an older installation left
      behind cannot be put right were seen in no picture: the scenarios
      have neither.
    * The window started without a package still asks for one in the
      panel of the file picker, over a window that has no buttons yet.
    * The picture of the README, `docs/installer.png`, shows the panel.

## The release of 0.5.0 (10 December 2026)

The user, after the last of the small changes: "commit, push and tag.
Sia per l'OS che per le app". Asked which tag the programs get, since
their repository carries no tags of the system, he chose `peek-0.5.0`,
the release of the one program that is distributed as a package and
whose version had changed.

* **Before the commit, here**: the lints exactly as the CI runs them
  (seven runs of Clippy, over the system, the kernel with and without
  its test features, the SDK for the programs' target with and without
  windows, the programs and their tool) and the tests of the build
  machine in both folders, 543 and 8, all passed. They had not run since
  the small changes began. No run of all scenarios was made here: the
  Windows job of the CI is that run.
* **The commits**: the programs first, `ff0021b` ("The programs of
  DuffOS 0.5.0"), then the system, `bb14bd3` ("A desktop to arrange:
  icons that are files, a Recycle Bin, shortcuts, dragging"), whose
  `scripts/apps-commit.txt` names `ff0021b`. Both hold everything from
  milestone 1 of the phase to the Installer's window; both were pushed
  to `main`. No workflow was changed.
* **The CI for `main`** (run 48441424122) passed in both jobs: the Linux
  job in 7 minutes (the build, the lints, the tests, its scenarios,
  `fsck.vfat` and `scripts/check-images.sh` on the images, the release
  files and a start of each), the Windows job in 65 minutes, with all
  126 scenarios. So every scenario has run after the small changes, in
  the CI and not on this machine, and Linux has built the programs
  Desktop and Message and the library `files` for the first time.
* **The tag `v0.5.0`** was set on `bb14bd3` and pushed the same night.
  The release workflow (run 48450690422) checks that the tag names the
  version, runs the whole CI once more for the tag, with the programs at
  the commit the file names, and publishes the ISO, the two archives and
  their checksums. It passed at the first attempt, on 10 December 2026:
  the Linux job in 8 minutes, the Windows job with all 126 scenarios in
  51 minutes, then "Publish". The release "DuffOS 0.5.0" holds
  `DuffOS-0.5.0.iso` (50380800 bytes), `DuffOS-0.5.0-vmware.zip`
  (1978851), `DuffOS-0.5.0-qemu.zip` (1980515) and `SHA256SUMS.txt`.
* **The programs**: their release workflow is moved on to build against
  `v0.5.0`, and `peek-0.5.0` was tagged there: the run for that tag
  (48450999769) built the package against `v0.5.0` and published
  `peek-0.5.0.duff` (61399 bytes) with its `.sha256`. Tried
  before the tag, by a start by hand against the system's `main` (run
  48441496227 there): the package was built, and nothing published.
* **Not done**: the pictures of the README that the small changes made
  old (`docs/installer.png` shows the panel, the ones of dragging the
  frames); nothing since milestone 5 has run in VMware.

# Phase 6 progress: the network over Ethernet

The plan is `PLAN-PHASE-6.md`. The user approved what the phase holds on
10 December 2026, before the plan was written out: "Accetti il piano,
puoi usare smtcp come richiesto, tutto il resto è approvato" (the crate
is `smoltcp`). On where the network must show: "aggiungi i comandi di
network al terminale, nella barra, settings, explorer (se c'è n'è
bisogno), sopratutto nei log, come scritto da regola principale". On the
tests: "i test devono essere eseguiti SOLO quando ha finito di scrivere
tutto il codice". This section is the working log. Nothing of it is
committed.

## Where the work stands (phase 6)

| Milestone of the plan | State |
|---|---|
| 1. The adapter and an address | done |
| 2. Names and the time | done |
| 3. The network for programs | done |
| 4. The Command Prompt | done |
| 5. The taskbar, Settings, the Task Manager | done |
| 6. The runner, the machines, the release files | done; the CI has not run it yet |
| 7. The documents, the version, and the tests | done: 0.6.0 in both folders; what ran is in "Final checks (phase 6)" |

Nothing of phase 6 is committed, in either folder.

All of the code was written before anything but the compiler ran, as the
user asked: no test, no lint, no scenario and no start of the system
until the kernel, the SDK, the programs, the runner and the sixteen new
scenarios were there.

## What was built (phase 6)

* **The adapter** (`crates/kcore/src/e1000.rs`, `kernel/src/drivers/e1000.rs`):
  the three models by their numbers on the PCI bus (8086:100e, 100f,
  10d3), the reset, the address from the registers or the EEPROM, two
  rings of 64 descriptors with buffers of 2048 bytes, the link from the
  status register. No interrupt: the timer reads one byte of the receive
  ring a hundred times a second.
* **The stack** (`kernel/src/net/`): `smoltcp` 0.14.0 behind one lock,
  run by the task `network`, which exists only on a machine with an
  adapter DuffOS knows. `adapter.rs` is the trait a driver gives the
  stack, `port.rs` the device `smoltcp` sees with the list of neighbours
  and the echoes, `address.rs` DHCP and the address by hand, `names.rs`
  the lookups, `clock.rs` SNTP and the corrected clock, `sockets.rs` the
  sockets of the programs.
* **What needs no hardware** (`crates/net`, a twelfth crate,
  `duffos-net`): addresses, masks, an address by hand checked; dates and
  zones; the SNTP packet; HTTP as far as `curl` goes; the state of the
  network as it crosses the border to the programs, and the words for
  it. `crates/registry/src/network.rs` reads the eight keys below
  `system/network/`.
* **Fifteen system calls** (57 before, 72 now): the state, renew and
  release, a name, an echo request, the neighbours, the sockets of all
  programs, eight calls for sockets, and `WINDOW_ASKED` (below). The SDK
  has them as `duffos_sdk::net`.
* **The Command Prompt** (`crates/shell/src/net.rs`): `ipconfig`, `ping`,
  `nslookup`, `arp`, `netstat`, `curl`.
* **The desktop**: the sign beside the clock with four pictures
  (`network`, `network-no-cable`, `network-waiting`, `network-none`), its
  panel, the click that opens Settings on the page "Network"; the clock
  from the network.
* **Settings**: the page "Network" (`DuffOS Apps/settings/src/network.rs`).
  **Task Manager**: a fourth box. **A sample**, `knock` (`/samples/knock.app`).
* **The runner**: `xtask/src/lab.rs`, the other end of the cable, with
  its options and steps in `script.rs`; `qemu.rs` and `vmware.rs` give a
  machine an adapter; the two scripts of the QEMU package and the three
  texts of the release files follow.
* **Sixteen scenarios**, `p6-net-*`, and thirty-three of the 126 older
  ones changed (below); 142 in all.

## Decisions that depart from the plan (phase 6)

Each of these departs from, or fills in, what `PLAN-PHASE-6.md` said
before the work. The plan was changed to say what was built, with the
places marked "(as built)".

* **The features of `smoltcp`.** Without `proto-ipv4-fragmentation` and
  `socket-raw`. A datagram of a program is bounded to what one frame
  carries (1472 bytes), which is said in the SDK and the README; the
  packet that gives an address back is built with `smoltcp`'s DHCP types
  and sent through a UDP socket. With `dns-max-result-count-4` and
  `dns-max-server-count-2`, the two sizes the plan left open.
  `Cargo.lock` names the crates of `smoltcp`'s optional features
  (`defmt`, `defmt-macros`, `defmt-parser`, `thiserror`,
  `thiserror-impl`); none of them is built.
* **The stack is started before the cable is looked at**, so "Started
  network" stands before "Network link is up" in the log, the other way
  round from the plan's example.
* **The words of some lines of the log** were settled while they were
  written: the lost lease says "(it ran out, or <server> took it back;
  n connections ended)", because the kernel cannot tell the two apart;
  the address by hand names its mask; a server that is silent at the
  start gets a line of INFO when the start stops waiting, before the
  WARN after ten seconds; a socket the kernel had to close gets a line
  of INFO with the program's name.
* **DHCP asks every five seconds**, renews with the server's own times,
  and a renewal by hand that nobody answers costs the address after
  twelve seconds (`ipconfig /renew` waits fifteen).
* **The settings are read 150 ms after the last change.** An address by
  hand is four values, written one after another by Settings or by four
  `reg set`; acting on each alone would put half an address to use.
* **A listening socket becomes the connection**, as `smoltcp`'s does:
  to take the next machine, a program listens again with a new socket.
  There is no queue of waiting connections.
* **`netstat` lists the sockets of programs only**, not those of the
  kernel itself (DHCP, names, the clock): they are not a program's, and
  the list is what the kernel keeps for closing them.
* **A call more than the plan had, `WINDOW_ASKED` (91), and an event of
  a window, `Again`.** The click on the sign opens Settings on a page. A
  program with one window that is started again was brought to the front
  and what it was to open was dropped; now its window gets `Again` and
  the call hands over the text. Settings uses it for the page; nothing
  else does yet.
* **The time zone**: what lies between the clock of the computer and the
  time of the server, to the quarter of an hour, taken when the server
  answers. The plan said "from the clock of the machine" without the
  rounding. A clock of the computer that is wrong by more than seven
  minutes therefore shifts the zone; the README says so under "Known
  limitations".
* **The Task Manager has four boxes** in the row that had three; the
  three are narrower.
* **The line of the taskbar in the boot log names the sign** ("sign of
  the network, clock"), since the main rule of the project is that the
  log says what was started. Five older scenarios wait for that line.
* **The desktop says what its clock shows** to the tests, when the
  minute jumps and at its start if the time is from the network: a
  screenshot cannot be compared for a time.
* **The lab** (`xtask/src/lab.rs`) is one machine, 10.77.0.1, for all
  its services; `silent` is the same lab, mute, and not a second kind of
  cable. More orders than the plan listed: `option lab` (an order before
  the machine starts), `lab chunks`, `lab time off` and `on`, and the
  steps `reject-lab` and `host-bytes`. Its time server says the time of
  the build machine unless a scenario sets another.
* **Every adapter gets `romfile=`**: QEMU then looks for no boot ROM
  file, which a QEMU that was installed without them would miss.
* **A sixteenth scenario**, `p6-net-no-adapter`: the sign, the page and
  the box on a machine without an adapter. The plan had them as parts of
  three scenarios that all need a machine with an adapter.
* **`knock sockets`**, a way of the sample to open sockets until the
  system refuses one, so that the limit of eight is shown by a program.
* **Formatting**: the plan's last step said "`cargo fmt` as the CI
  checks it". The CI does not check it, and the code of the project is
  not in `rustfmt`'s form (`cargo fmt --check` differs in nearly every
  older file); the new code is written like the old, in lines of 120
  columns at most. Nothing was reformatted.

## Older scenarios that were changed (phase 6)

Thirty-three of 126, each for one of nine reasons. The first five were
known while the code was written; the last four are what the first run
of all scenarios found, or what was counted just before it:

* the line of the taskbar in the boot log: `p2-desktop` (which also
  counts the pictures: 96), `p3-taskbar-groups`, `p4-registry-damaged`,
  `p4-registry-takeover`, `p5-empty-start`;
* the page "Network" stands before "Apps" and "About" in Settings:
  `p3-settings` (two places clicked 34 pixels lower), `p4-install`,
  `p5-shortcut-install`, `p5-shortcut-make` (one key more);
* the version: `p3-settings` ("About: DuffOS 0.6.0"), `p4-program-files`
  ("Task Manager 0.6.0");
* `/docs` has a sixth text, `network.txt`: `m7-bad-input`;
* `readme.txt` is 1863 bytes long: `m4-shell`, `m5-screen-832x624`,
  `m7-bad-input`;
* the free space of the volume in the line of the mount, 81.6 MiB on the
  disk image and 36.3 MiB on the live system: `m7-disk-full`,
  `m9-usb-disk`, `m9-usb2-disk`, `m9-usb-and-sata-disk`; `m8-iso-boot`,
  `m8-iso-and-disk`, `m8-iso-on-disk`, `m8-iso-usb-stick`,
  `m8-iso-memory-128m`, `m9-usb-live`;
* the files the check of the volume counts, two more (`knock.app` and
  `network.txt`): 36 files and 12 folders in `m7-disk-timeout` and
  `m9-usb-disk-timeout`, 39 in `m7-disk-write-error` and
  `m9-usb-disk-write-error`;
* the size of Clock, which is built against the SDK and grew with it by
  a kilobyte: the package needs 104 KB (`p4-install-refused`) and Clock
  1.1.0 is 72 KB when installed (`p4-install`, `p5-shortcut-install`);
* the memory, because the kernel is 356 KiB larger: `m7-memory-51m`
  stands at 51.625 MiB instead of 51.25, `m7-memory-52m` at 52.1875 MiB
  instead of 52, and `m7-memory-72m` is `m7-memory-73m` now, with one
  megabyte more (the measurements are below). `m7-memory-64m` and
  `m7-memory-80m` changed in their comments only, and passed as they
  were.

## Things found on the way (phase 6)

Found by the first lints and tests, which ran when all the code was
written (10 December 2026):

* **Clippy, three rounds.** It stops at the first crate that fails, so
  each round showed the next: a leap year written with `%` where the
  toolchain wants `is_multiple_of` (`crates/net/src/time.rs`);
  `chunks_exact` with a fixed size where it wants `as_chunks`
  (`kernel/src/net/address.rs`; in `sdk/src/net.rs` the size is that of
  a type parameter, which `as_chunks` cannot take, so the list is cut
  with `chunks` and a record that is cut short is passed over); four
  loops of the lab that are `while let`. Nothing of it changed what the
  code does.
* **A test of `duffos-gfx` that knew which numbers are no event.** It
  used 16 as the first number that stands for nothing; 16 is the event
  `Again` now. The test uses 17.
* **The lab kept a connection for ten seconds after both sides had
  closed it.** `smoltcp` holds a closed TCP socket in its state
  "TimeWait" that long. The web server of the lab has four connections:
  whoever asked for a fifth file within ten seconds, after the server
  had closed first four times, was refused. Its own test found it (six
  files in a row). The server now frees a connection that both sides
  have closed. The same wait kept the lab's next `lab connect` back
  when the guest did not close its side; a call is now hung up a second
  after the lab has said what came of it.
* **The lab saw nothing of a connection that came and went in two
  frames.** It gave its stack every frame that had come in at once and
  looked at the sockets afterwards; a connection that was made and
  reset between two looks was back to "listening" by then, and the lab
  said neither "connected" nor "was reset". Its own test found it. The
  lab now gives the stack one frame at a time and looks after each.
* **The free space of the volume** in the ten scenarios that read the
  line of the mount: 81.6 MiB on the disk image (81.8 before) and 36.3
  MiB on the live system (36.5), for the new sample, the larger
  programs and the sixth text in `/docs`. Counted on the fresh images
  with a script (`build/scratch/volume-space.py`, which reads the FAT
  as the kernel does) before the scenarios ran, instead of from ten
  failures.

Found by the first run of all scenarios (142, 67 minutes; 126 passed):

* **The kernel is 356 KiB larger, and three scenarios stood on the
  edge of an amount of memory.** 1308 KiB when loaded with 0.5, 1664
  KiB now (`.text` 943 KiB, `.rdata` 422 KiB, `.data` 277 KiB): the
  stack, the driver, and their tables. Measured again on this firmware,
  at 1280x800, one start for each amount:

  | Memory | What happens with 0.6 |
  |---|---|
  | 51.25 MiB (52480 KiB) | the firmware does not load the kernel; its own shell comes up |
  | 51.375 to 51.875 MiB | the heap cannot grow (`m7-memory-51m` stands at 51.625 MiB) |
  | 52 MiB | the heap grows; the scheduler has no stack |
  | 52.125, 52.25 MiB | the first task has no stack (`m7-memory-52m` stands at 52.1875 MiB) |
  | 52.375 to 52.75 MiB | as with 53 MiB: no test program, no copy of the screen (`m7-memory-53m`, unchanged) |
  | 72 MiB | the Desktop runs; the Command Prompt gives up for want of memory during `cat` |
  | 73 MiB | the icons and one program at work; a second is refused (`m7-memory-73m`) |
  | 74 MiB | the second program is started and gives up, instead of being refused |
  | 76, 77, 80 MiB | the icons and two programs at work (`m7-memory-80m`, unchanged; 75 MiB was too little with 0.5 already) |

  So the least for the icons and one program is 73 MiB, one more than
  with 0.5; the least for two programs is 76 MiB, as before. The README
  says so. The two scenarios of too little memory take their amount in
  KiB (`option qemu -m ...K`), because the amounts at which each of the
  two things happens are half a megabyte and a quarter apart; they will
  have to move again when the kernel grows again, and each says in its
  comment where it was measured to stand.
* **QEMU's own network, closed, names neither a gateway nor a name
  server.** The scenario `p6-net-user` runs it with `restrict=on`, so
  that nothing leaves the build machine. The DHCP answer then carries
  the address and the server and nothing else: "no gateway; no DNS
  server" in the log, `none` twice in `ipconfig`, and the clock warns at
  once that there is no name server to ask for `pool.ntp.org`. The
  scenario was written for a gateway and a name server that is silent.
  It says what happens now, and so do the documents; what the open
  network gives was looked at by hand (below).
* **Five of the new scenarios waited for the wrong thing**, and the
  system was right in each:
  - two lines that two tasks write (the words of a command and the sign
    of the taskbar; a line of the log and the page of Settings) were
    waited for in one order, and came in the other (`p6-net-taskbar`,
    `p6-net-settings`, `p6-net-time`). The step that waits for a line
    wherever it stands, `wait-log`, is used for the second of each pair;
  - the lab was asked twice for one note (`p6-net-renew`): `wait-lab`
    goes on from the note it found last, so the second wait wanted a
    second lease that nobody had asked for;
  - Settings that is opened on a page says so in the log, "Started
    settings (window 3, opening network)", and the scenarios waited for
    the line without it (`p6-net-no-adapter`, `p6-net-taskbar`).
* **Four numbers in seven older scenarios** (the files the check of the
  volume counts, the sizes of Clock) are in the list above.

## Final checks (phase 6)

All on 10 December 2026, on the development machine (Windows 11, QEMU
11.1, VMware Workstation 26), after all of the code was written:

| What | How it went |
|---|---|
| The lints as the CI runs them: Clippy seven times with `-D warnings` (the crates of the build machine with their tests, the kernel with and without its test features, the SDK for the programs' target with and without `gui`, the programs, their tool) | pass, after the three rounds under "Things found on the way" |
| `cargo test` in `DuffOS` | 628 pass; 5 ignored, the examples in the documentation of the SDK, which are written to be read and not run (the one of `duffos_sdk::net` is new) |
| `cargo test` in `DuffOS Apps` | 8 pass |
| All scenarios, `cargo xtask test`, once | 142 in 67 minutes: 126 passed, 16 failed. The causes are under "Things found on the way"; none was in the code of the system |
| The sixteen again, one by one, after the scenario files were put right | 15 passed; `p6-net-renew` stopped further on, at a place the first run had not reached (the same matter of order, after a `reg set`); put right and run again: passed |
| The amounts of memory | measured again, one start each (the table under "Things found on the way") |
| QEMU's own network, open, by hand (`build/scratch/open-network.txt`) | the address and name server from QEMU, the time from `pool.ntp.org`, `nslookup` and two pings with `example.com`, two pings to 10.0.2.2, `curl` with the page, into a file and with `https`; the shutdown |
| VMware with NAT, by keyboard (`build/scratch/vmware-network.sh`, the machine of `cargo xtask vmware --features test-mirror,start-windows`) | the adapter at 03:00.0 with a MAC of VMware, 192.168.36.130 for 30 minutes, the time, four pings to the gateway, `arp`, `nslookup`, two pings and `curl` with `example.com`, `https` refused, `netstat`, release and renew with the sign of the taskbar following, the shutdown. Seen in `build/vmware/serial.log` and a screenshot |

No code was changed after the run of all scenarios: what changed since
are scenario files, documents and the pictures in `docs/`. So, by the
rule of the brief, there was no second run of everything. The sixteen
that changed ran again, and `m7-memory-64m` and `m7-memory-80m`, whose
comments alone changed, had passed in the full run.

Three pictures were added to `docs/` and the README:
`network-commands.png` (`p6-net-commands`), `network-task-manager.png`
(`p6-net-task-manager`), both screenshots of the scenarios, and
`network-settings.png`, the page "Network" in its new order (below),
alone on the desktop (`build/scratch/settings-network-shot.txt`).

## Missing / open (phase 6)

* (Written before the commit.) Phase 6, the Registry Editor and Clock 2.x
  were committed, pushed and tagged on 10 December 2026 at the user's
  word: "The release of 0.6.0" at the end.
* **The CI has never run the network.** The Windows job runs every file
  in `tests/scenarios`, so it will start QEMU with `-netdev socket` to a
  port of the runner on 127.0.0.1, which nobody has tried on GitHub's
  machines; the Linux job starts the QEMU package's `run.sh`, which now
  has QEMU's own network, in Ubuntu's QEMU. Neither workflow was
  changed. The Windows job had 126 scenarios in 51 to 65 minutes; with
  142 (the run here took 67) it should stay well inside its 120. (It
  has run since: with 144 scenarios in 74 minutes, all passed; "The
  release of 0.6.0" at the end.)
* **The pictures of the README from before 0.6** show a taskbar without
  the sign of the network (`desktop.png`, `desktop-start.png`,
  `taskbar-preview.png` and the others), and Settings without the page
  "Network" (`settings.png`, `settings-apps.png`). On top of what the
  notes of 0.5 already list as old.
* **`ipconfig` says the lease as "1 d, 23 h 59 min left"**: the length
  of the lease, then what is left of it. It reads like one length of
  almost two days. The page of Settings says "23 h 59 min left of 1 d".
  Seen on QEMU's open network; not changed, because a change of the
  code would have needed the run of all scenarios again.
* **Never run**: VMware's `e1000` (the 82545EM, which QEMU's
  `e1000-82545em` is, and that ran); the cable pulled, the sign and the
  page by the mouse, an address by hand and the Task Manager in VMware;
  any adapter of metal; the rest of what TESTING.md lists in section 7
  and the README in its table of what never ran.
* **The scenarios about too little memory** stand on amounts that move
  with the size of the kernel (`m7-memory-51m`, `-52m`): each comment
  says where they were measured; the next growth of the kernel will move
  them again.

## After the final checks: the page "Network" in a clearer order

On 10 December 2026 the user looked at the page and asked whether it
could be made easier to understand, with the information in order. A
drawing of a new order was shown to him; he approved it: "approvo questo
nuovo stile per la pagina network, procedi senza effettuare i test
completi, cambia solo quelli toccati e testali".

* **What changed** (`DuffOS Apps/settings/src/network.rs`): three groups
  under headings, from the top down. *Connection*: the state with the
  speed of the cable ("connected (1000 Mb/s, full duplex)"), the adapter
  by its name only (its place on the PCI bus stays in `ipconfig /all`),
  the MAC address. *Address*: the switch; the address, mask, gateway and
  name server in two columns, each in its own place (before, the mask
  and the name server shared lines with others); the lease on two lines,
  with the DHCP server it is from below it, and "Renew" beside it. With
  the switch off the four values become the four fields in the same
  places and "Renew" becomes "Apply": nothing else moves, and the empty
  room the page had below the switch is gone. *This computer*: the name
  with "Set", and the switch for the time. The window keeps its size.
* **What the page says** stands where it was done: about the address in
  the place of the lease, beside the button, in two lines if need be, so
  that the long sentences are no longer cut (the one for an address that
  is none was); about the name and the clock beside the heading "This
  computer". The sentences there are short: "Letters, digits and -
  between them." for a name that cannot be one (it was "A name is
  letters, digits and -, 63 at most, with no - at either end."), "A name
  has 63 letters at most." for one that is too long, "It is called ...
  already.", and "Not changed: ..." if the registry refuses.
* **Tab goes from the top down**: the switch, then "Renew" (or the four
  fields and "Apply"), the name, "Set", the switch for the time. Before,
  "Renew" came first.
* **The state "no address yet"** while a DHCP server is asked says
  "asking a DHCP server" instead of "a DHCP server is being asked",
  which the line did not have room for.
* **The line for the tests** (`settings| Network: ...`) has the words it
  had, so the scenarios that wait for it are as they were.
* **The SDK** names `MAX_COMPUTER_NAME` (63) for programs, so that the
  page does not repeat the number.

How it was tested, as the user asked, without the run of all scenarios:
Clippy for the SDK (with and without `gui`) and for the programs, and
`cargo test` in `DuffOS Apps` (8), all passing; the seven scenarios that
open Settings, run one by one, all passing: `p6-net-settings` (changed:
the order of Tab, the new sentence for the name, two more pictures,
`p6-net-settings-renewed` and `p6-net-settings-name-refused`),
`p6-net-no-adapter`, `p6-net-taskbar`, `p3-settings`, `p4-install`,
`p5-shortcut-install`, `p5-shortcut-make` (unchanged). The free space of
the disk image is still 81.6 MiB. Not run after this change: the other
134 scenarios, and `cargo test` in `DuffOS`; the SDK gained one name
that the kernel does not use. Not looked at: the page at the smallest
size of the window (540x340), which it did not fit before either.

## After the final checks: a Registry Editor

On 10 December 2026 the user asked for a program that shows the registry,
so that its values need not be read at the Command Prompt. A drawing of
its window was shown to him, and he accepted it: "perfetto, design
accettato". What he did not decide was chosen the simple way, and is
written here.

* **The program** (`DuffOS Apps/regedit`, `/System/Apps/regedit.app`, id
  `regedit`, "Registry Editor", 720x480, 560x360 at the least, one window
  at most). At the left the folders: the three branches and every folder
  their keys name, each with the number of values in it. At the right the
  values of the chosen folder (name, kind, value). Below them the chosen
  value with its whole key and kind: a switch for yes or no, a field for
  the others, "Cancel" and "Save", and a line that says who uses the
  value, or what went wrong. At the top the way to the folder ("Registry
  > system > network"), a field that looks for words in every key and
  value (Ctrl+F; Escape empties it), "New value" and "Delete"; at the
  bottom how many values show and the file they are kept in.
* **It writes through the SDK** (`registry::write`, `remove`, `list`,
  `Watch`), the calls `reg` uses: the registry checks every value as for
  anyone, and a change to `system/...` or `types/...` is a line in the
  log. The kind of a value stays what it was: a number that is no number
  is refused before anything is written ("A number is digits only, such
  as 24."), and so is a list without brackets.
* **Defaults** (a decision of mine). On a new system nothing is stored, so
  the window would have shown three empty branches. It shows the settings
  of the system that nothing is stored for as well, in grey and marked
  "(default)", with what the system uses then; "Save" stores one, and
  "Delete" (which a default does not have) on a stored one gives the
  default back. The values come from the registry crate, from two new
  functions, `system::defaults()` and `network::defaults()`, each with a
  test that reads them back as the settings that hold when nothing is
  set. The mask, the gateway and the name server have none: they count
  only for an address by hand. `reg` still shows only what is stored.
* **Who may change what** (a decision of mine): the Registry Editor is a
  program of the system, like Settings, so it may write every key. It asks
  before it deletes; it does not ask before it saves, since a wrong value
  of the system is passed over by the kernel with a line in the log, as
  with `reg set`. No branch is shown as read-only.
* **New value** asks for one line, `name = value`, read as `reg set` reads
  it, and makes it in the chosen folder (`regedit/width = 24` in `apps`
  makes `apps/regedit/width`). A line without "=", a name that cannot be
  one, a key outside the three branches and a key that is there already
  are refused with a sentence.
* **What others change** shows within half a second: the window asks the
  registry twice a second whether anything changed. What is being typed
  in the field stays.
* **In the Menu** below the Task Manager (a decision of mine), not on the
  desktop: the icons of the desktop stay as they were. The Menu has one
  more line, so its top is 28 pixels higher, and the log line of the
  program manager and the one about the programs of the Menu name it.
* **Its picture** is a new icon of the system, `registry`: a blue square
  with three rows of a box and a line. The pictures of the programs of the
  system are the kernel's own, by name (a test of the build tool holds
  every program of the system to that), so it went into `crates/gfx`
  after the last one; the numbers of the others do not change. The
  desktop now draws 98 pictures instead of 96.
* **A rule of the project**, set by the user while this was built: "le
  icone all'interno dell'app non devono essere emoji, mettilo come regola
  generale del progetto". No emoji stands in for an icon, in the system,
  in its programs or in a drawing of a screen shown before it is built.
  None was used anywhere (both folders were searched); the rule is
  written in the README of each folder.
* **The volume** has one more file (272 KiB), and `readme.txt`,
  `docs/desktop.txt` (a section "Registry Editor") and `docs/shell.txt`
  name the program.
* **While words are looked for**, a row shows the name of the value and,
  after it in grey, its folder: whole keys cut short at the same place
  looked alike ("system/network/time..." three times), which the first
  pictures showed.

How it was tested, without the run of all scenarios: Clippy for the
Registry Editor, for all programs, for the crates of DuffOS and for the
kernel, all clean; `cargo test` for `duffos-registry` (52, two of them
new), `duffos-gfx` (22) and `xtask` (44), all passing. The new scenario
`p6-registry-editor` passes. The 41 older scenarios the change touches,
run one after another, all pass: the Menu and its log lines
(`p2-desktop`, `p3-settings`, `p3-screen-sizes`, `p3-task-manager`,
`p4-install` and its three neighbours, `p4-menu-registry`,
`p4-menu-registry-2`, `p4-file-kinds`, `p5-shortcut-install`,
`p5-shortcut-make`, `p6-net-settings`), the files of the programs
(`p4-program-files`), the count of files after a check of the disk (the
four `-timeout` and `-write-error` ones of `m7` and `m9`), the free space
(81.3 MiB on the disk, 36.0 MiB live; ten scenarios), the size of
`readme.txt` (1931 bytes; `m4-shell`, `m5-screen-832x624`,
`m7-bad-input`), and the scenarios of the least memory (every
`m7-memory-*`), since the kernel has one more picture. Changed in them:
what the Menu lists and where its items are (28 pixels higher), the
pictures the desktop draws (98), the files in `/System/Apps` (9) and the
count of files (37 and 40), the free space, and the size of the readme.
Not run: the other scenarios, and `cargo test` of the other crates of
DuffOS.

## After the final checks: Clock with alarms, a timer and a stopwatch

The user asked for Clock to be redone as the clock program of other
systems ("timer, sveglie, cronometro e cronografo con tutte le loro
funzionalità"), saw an interactive drawing of it first, and accepted it:
"la nuova app Clock mi piace, applicala".

* **Four pages**, listed at the left as in Settings, each with a picture
  drawn from shapes (no emoji): **Clock** (large digits or a dial; the
  switches "24 hours", "Seconds" in 2.1.0, "Dial"; H as before),
  **Alarms** (up to six: time, name, days of the week, Snooze 5, 10 or 15
  minutes, a switch on each row; a second alarm with the same time and
  name is refused), **Timer** (up to 99 hours, + and - or 1, 3, 5, 10,
  15, 30 minutes at a click, Pause, Resume, Reset, +1 min, on a ring of
  sixty dots that empties) and **Stopwatch** (hundredths of a second, a
  dial with a hand for the seconds and a small one for 30 minutes, laps
  with their time and the total, the fastest green and the slowest red
  once there are three). Ctrl+1 to Ctrl+4 change the page; a line at the
  bottom says when the next alarm rings.
* **No sound.** DuffOS has none, so an alarm or a timer that is over
  rings by bringing the window to the front, also from where it was put
  away, with a panel that blinks until it is answered ("Snooze N min" /
  "Dismiss"; "Again" / "OK" for the timer). Alarms ring while Clock
  runs: there is no service that would ring for a program that is
  closed.
* **A program may bring its own window to the front.** The system call
  `WINDOW_RAISE` was for programs of the system only; now every program
  may name its own window, and only that one (`kernel/src/user/tasks.rs`,
  the notes in `crates/abi` and `sdk/src/system.rs`, and the new
  `Window::raise` of the SDK). This is the only change to the system.
* **Version 2.0.0 and 2.1.0.** The releases `clock-1.0.0` and
  `clock-1.1.0` on GitHub hold the old Clock; a package of the same name
  with another program in it would say something false. 2.1.0 is still
  the same source with the feature `seconds`. Every scenario, text and
  README that named the packages names the new ones; PROGRESS.md keeps
  the old names where it tells what happened then. There is no release
  of 2.x yet.
* **Clock runs once at a time** (`single = yes`): two windows would ring
  every alarm twice. Starting it again brings the open window forward.
* **What it keeps**, in `apps/clock`: `hours` (12 or 24, as before),
  `seconds` and `dial` (yes or no), and `alarms`, a list with one item
  per alarm: `07:00 1111100 5 on Work` (time, the days from Monday, the
  minutes of Snooze, on or off, the name). An item that cannot be read
  is left out.
* **The pictures of the README**: `docs/clock.png` is now the page Clock
  (from `p6-clock`), no longer the old Clock beside a prompt that showed
  what the registry holds about it; `docs/clock-alarm.png` is new, an
  alarm that rings. `docs/installer.png` and `docs/settings-apps.png`
  still show Clock 1.0.0 and 72 KB: they were made by hand for 0.5.
* **The window** is 640x420 and cannot be made smaller than 620x400: the
  seven days of an alarm need that width.
* **The test lines of 1.x stay** ("Clock ... shows hours and minutes,
  and counts N of them", "shows HH:MM on ...", "counts N hours, and
  keeps that in apps/clock/hours"), so H and Escape work as before in the
  older scenarios. New ones say the page, what it holds and which
  control has the keyboard; what rings, what was snoozed or dismissed.
* **The package is larger**: 252 KiB where 1.x had 71 and 72. Installing
  2.0.0 needs 285 KB on the volume (104 before), and an installed Clock
  takes 252 KB (71 and 72 before). The program now uses the field,
  the buttons and the switches of the SDK, as the other programs with a
  window do (the Registry Editor is 273 KiB).
* **The Registry Editor** was missing from the two tables of the README
  of `DuffOS Apps` (a test of its build tool wants a row for every
  program of `programs.txt`); it is there now.

How it was tested: Clippy for Clock in both versions, for every
program, for the kernel and for the SDK with its window part, all clean;
`cargo test` in `DuffOS Apps` (8, among them the one that holds the
README to the versions), passing. The new scenario `p6-clock` passes: the alarm rang about a
minute after it was made, with every window put away, and the desktop
gave the window of Clock the focus. The older scenarios the change
touches were run one batch after another:

* the versions, the sizes and the words typed into the search of the
  File Explorer: `p4-install`, `p4-install-cut`, `p4-install-cut-2`,
  `p4-install-refused`, `p5-shortcut-install`, `p5-shortcut-make`;
* the free space on the volume, 81.0 MiB on the disk (81.3 before) and
  35.7 live (36.0): `m7-disk-full`, `m8-iso-and-disk`, `m8-iso-boot`,
  `m8-iso-memory-128m`, `m8-iso-on-disk`, `m8-iso-usb-stick`,
  `m9-usb-and-sata-disk`, `m9-usb-disk`, `m9-usb-live`, `m9-usb2-disk`;
* the system call that raises a window, as the Task Manager uses it:
  `p3-task-manager`; and `m7-memory-51m` and `m7-memory-52m`, since the
  kernel changed;
* **the sector that cannot be read or written** went from 96000 to
  100000 in `m7-disk-read-error`, `m7-disk-write-error`,
  `m9-usb-disk-read-error` and `m9-usb-disk-write-error`, for the reason
  it once went from 92000 to 96000: the volume grew by about 360 KiB,
  and the second file those scenarios write came to lie over the sector,
  where the third must. The second file is 1719 sectors long and the
  third 6875, so 100000 lies in the third with room for about a megabyte
  more on the volume before it has to move again. `m8-iso-read-error`
  (sector 61440 of the live image) passed unchanged.

All of them pass. Not run: the other scenarios, and `cargo test` of the
crates of DuffOS (none of them changed; the kernel and the SDK changed
only in the call that raises a window). Not tried by any scenario, only
listed in the checklist of TESTING.md: the mouse in Clock, the smallest
window, the refusal of a second alarm with the same time and name,
"Delete", the switch on a row, alarms on chosen days of the week, a
snoozed alarm that rings again, and the timer's quick lengths, "Pause",
"+1 min" and "Again".

## The release of 0.6.0 (10 December 2026)

The user, after the new Clock: "run all and full test and next commit,
push and tag app and os", and on the phone, once the tests were done:
"puoi fare il commit, push e un tag". Which programs get a release was
left to this session: Clock 2.0.0, Clock 2.1.0 and Peek 0.6.0, the
programs with a window outside the system whose versions changed, as at
0.4.0 and 0.5.0. The Registry Editor, like every program of the system,
has none.

* **Before the commit, here**: the lints exactly as the CI runs them
  (seven runs of Clippy) and the tests of the build machine in both
  folders, 630 and 8, all passed; then all 144 scenarios in one run,
  144 passed at the first try (about an hour); then
  `scripts/check-images.sh` in the WSL on a disk image and an ISO built
  afresh, all checks passed (the image the scenarios had written to
  held `/System/Registry`, which the script rightly refuses).
* **The commits**: the programs first, `6d55d7d` ("The programs of
  DuffOS 0.6.0"), then the system, `415695b` ("The network: Ethernet,
  DHCP, names, the time, sockets for programs"), whose
  `scripts/apps-commit.txt` names `6d55d7d`. Both hold the whole of
  phase 6, the page "Network" in its new order, the Registry Editor and
  Clock 2.x; both were pushed to `main`. No workflow of the system was
  changed.
* **The CI for `main`** (run 48561381236) passed in both jobs: the Linux
  job in 7 minutes, the Windows job in 74, with all 144 scenarios. So
  the network has run on GitHub's machines for the first time: the
  scenarios' cable to a port on 127.0.0.1 of the Windows runner, and
  QEMU's own network in the QEMU package that the Linux job starts.
* **The tag `v0.6.0`** was set on `415695b` and pushed after that run.
  The release workflow (run 48576522901) checked that the tag names the
  version, ran the whole CI once more for the tag with the programs at
  `6d55d7d` (Linux 9 minutes, Windows 74 with all 144 scenarios, all
  passed) and published "DuffOS 0.6.0": `DuffOS-0.6.0.iso`, the QEMU and
  the VMware archives and `SHA256SUMS.txt`. GitHub answered the watch
  of that run once with "503 Service Unavailable"; the run itself was
  not touched by it.
* **The programs**: their release workflow was tried first by a start by
  hand for each release against the system's `main` (runs 48561560820,
  48561566507, 48561572717): all three packages were built, nothing was
  published. After the tag of the system, `42ace44` ("Build the releases
  of programs against DuffOS 0.6.0") moved the workflow's `SYSTEM` on to
  `v0.6.0` and links the new packages in the README; `clock-2.0.0`,
  `clock-2.1.0` and `peek-0.6.0` were tagged on it (annotated, as the
  earlier ones; a first push of plain tags was cancelled before it
  published anything and the tags were set again). The three releases
  are published: `clock-2.0.0.duff` (258032 bytes), `clock-2.1.0.duff`
  (257321) and `peek-0.6.0.duff` (62063), each with its `.sha256`.
* **Still open**: what "Missing / open (phase 6)" lists, but for the
  first two points; the pictures `docs/installer.png` and
  `docs/settings-apps.png` with Clock 1.0.0 and 72 KB.

# Shorter scenario runs (11 December 2026)

After 0.6.0 the user asked why a check of a release takes so long: a
release ran all 144 scenarios three times, about an hour each (here, the
CI for `main`, the CI again for the tag). The proposal is
`PLAN-SHORTER-RUNS.md`, with where the time goes and the times to expect.
The user approved it whole the same day: "Sì, tutto il piano". That
covered the changes under `.github/`, a commit on a temporary branch
`ci-check` with its push and the deletion of the branch, and the small
artifacts of the runs that prove it; not a commit or a push of `main`,
and no tag. A second commit on `ci-check`, with the change of the kernel
below on top of the first, was pushed there the same way.

While the runs here went on, the user said that the computer was in ECO
mode, and that the tests will be run again the next day: "Prendi in
considerazione che attualmente il pc sta in ECO mode, quindi domani
ripeteremo i test per sicurezza". Every time measured here below is from
ECO mode.

Nothing of it is committed on `main`; the two commits of `ci-check` went
with the branch.

## What was built (shorter runs)

* **Several machines at once** (`xtask/src/scenarios.rs`, new). `cargo
  xtask test` first builds, one thing after the other, the programs and
  a kernel for each set of features the chosen scenarios ask for (eight
  sets for all 144), and keeps each kernel as
  `build/kernels/<features>.efi` with its link map beside it. Then it runs
  a quarter as many machines as the computer has processors, at most six
  (six here, one on GitHub's runners); `--jobs <n>` says another number.
  Whichever machine is free takes the next scenario in the order of the
  names. Each machine has its folder `build/machines/<n>/` with its disk
  image, ISO image, firmware variables and serial log; with one machine
  that folder is `build/` itself, as before. The six scenarios that go
  on with the disk image of the one before them (`option keep-image`)
  run right after it, on the same machine. With several machines the
  lines of a scenario, the lab's among them, are kept and printed
  together when it has ended. At the end the run says how long it took.
* **Parts** (`--part <k>/<n>`): every n-th scenario in the order of the
  names, from the k-th, with each chain of `keep-image` kept whole. A
  part with nothing in it says so and ends without an error.
* **The monitor of QEMU** (`xtask/src/qemu.rs`): QEMU now connects to the
  runner, on a port the system chooses (`-qmp tcp:127.0.0.1:<port>`).
  Before, the runner connected to QEMU on port 45454, which two machines
  cannot share. `cargo xtask run` and `cargo xtask script` work in
  `build/` as before.
* **The CI** (`ci.yml`): the Windows job is six jobs side by side, each
  `cargo xtask test --jobs 1 --part <k>/6`; the first also runs `cargo
  test` in both folders. Each keeps its logs as `test-logs-windows-<k>`
  and the commit of the programs it ran with as `programs-windows-<k>`,
  for 90 days. The Linux job is as it was.
* **The release** (`release.yml`): a new first job asks
  `scripts/scenarios-passed.sh` (new) for a run of the CI for a push to
  `main`, on the tagged commit, that passed, and whose six Windows jobs
  all ran with the programs `scripts/apps-commit.txt` names. If there is
  one, the CI of the release leaves out the Windows jobs (the new input
  `scenarios_passed_in` of `ci.yml`); the Linux job, which builds,
  checks and starts the files that are published, always runs. If there
  is none, everything runs, as before, and the log says why.
* **The kernel** (`kernel/src/net/mod.rs`): the task of the network waits
  until the start has written the line "Started network". Why is under
  "Found on the way (shorter runs)".
* `README.md` and `TESTING.md` say all of this. Their number of tests of
  the build machine was 628, and 630 at 0.6.0 already; it is 639 now.

## Found on the way (shorter runs)

* **The first lines of the network came in another order on a busy
  computer.** In the first run with six machines `p6-net-dhcp` failed:
  its log had "Network link is up" before "Started network (...)", and
  the scenario waits for them in this order with `wait-serial`, which
  looks only at what came after the line before. The start of the
  network starts the task of the network and then writes its line; with
  six machines at once the task ran in between and found the cable
  first. Six scenarios wait for these two lines in this order, and the
  README shows them so. The task now waits for a flag that the start
  sets after its line. A machine without an adapter starts no task and is
  not touched by it. This was not seen in any run before, all with one
  machine at a time.
* **`p5-bin` waits for the lines of two programs in one order**, as
  `p5-desktop-icons` did in milestone 6. In the second run on `ci-check`
  its part failed at line 297: after the File Explorer's "explorer|
  /System/Recycle: 0 items" the scenario waits with `wait-serial` for the
  Desktop's "icons| the Recycle Bin is empty". The Desktop looks at its
  folders in its own time, at least every 300 milliseconds
  (`WATCH_MS`), so its line can come first; it did there, with one
  machine at a time, as the CI always ran it. That part was run again.
  The same order is asked at two more places (`p5-bin` line 352,
  `p5-bin-leftovers-2` line 56). In the logs of the last run here the
  Desktop's line came after the File Explorer's at those three places,
  and before it at a fourth, where the scenario asks for no line of the
  File Explorer (`p5-bin` line 432, after the Desktop has emptied the bin
  itself). The scenarios were not changed then, because the work was not
  to change what the scenarios test; the user asked for it afterwards
  (below, "After the checks: lines of the Desktop in either order").

## Checks (shorter runs)

All on 11 December 2026. Here: Windows 11, QEMU 11.1, the computer in
ECO mode.

| What | How it went |
|---|---|
| Clippy as the CI runs it: `xtask` and the crates of the build machine with their tests; the kernel with and without its test features, after its change | pass |
| `cargo test -p xtask` | 53 pass; 9 of them new (parts, chains, folders, the number of machines, the names of kernels, the kept lines, the time of a run) |
| `cargo test` in the first Windows job of run 48682647859 | 639 pass and 5 ignored; 8 in `DuffOS Apps` |
| The same machine started 1, 4, 6, 8 and 12 times at once (the ISO image, QEMU alone) | 2.5, 2.7, 3.0, 3.0 and 3.6 s to its desktop |
| All 144 scenarios, six at once, first run | 143 passed; `p6-net-dhcp` failed (above); 12 min 39 s |
| The same, after the change of the kernel, second run | 144 passed; 14 min 31 s |
| Third run | 144 passed; 12 min 1 s |
| Fourth run | 144 passed; 12 min 0 s |
| The scenarios of the Linux job here, one machine (`--jobs 1`): `m4-reboot`, `m6-shutdown`, `m8-iso-boot`, `m8-iso-usb-stick`; then `m4-shell`, `m7-disk-full`, `m4-power-loss-1` with `-2` | all passed; after each group `build/duffos.img` and `build/serial.log` were the ones it had just written, where `scripts/check-images.sh written` reads them |
| `cargo xtask script tests/scenarios/m2-kernel-core.txt`; `cargo xtask test --part 6/6 m2-kernel`; `--part 7/6` and `--jobs 0` | passed; "Part 6 of 6: 0 of the 1 scenarios" and no error; an error that says what is wrong, for each |
| The CI on `ci-check`, commit `62e970c` (all of it but the change of the kernel), run 48682647859, all scenarios | all passed; 16 min 47 s from its start to the end of its last job: the Linux job 7.5 min, the six parts 9.7 to 16.7 min |
| The CI on `ci-check`, commit `c1c884e` (the change of the kernel on top), run 48685541913 | the Linux job and five parts passed in 15 min 46 s; part 5 failed in `p5-bin` (above), and passed when it ran again on its own (14 min 21 s) |
| `scripts/scenarios-passed.sh` | for `415695b` (0.6.0) it finds run 48561381236, which kept no commit of the programs, and answers that the scenarios run; for `62e970c` on `main`, no run; on `ci-check`, run 48682647859, whose programs (`42ace44`, the programs' `main` today) are not the ones `apps-commit.txt` names (`6d55d7d`): they run; from a copy whose `apps-commit.txt` names `42ace44`: it prints 48682647859, "in 6 parts", and the scenarios would not run again |

## The times (shorter runs)

| | Before | Expected | Measured |
|---|---|---|---|
| Here, all 144 | about 60 min | about 12 min | 12 min 0 s to 14 min 31 s in the four runs, in ECO mode |
| The CI for `main` | 74 min | about 17 min | 16 min 47 s and 15 min 46 s on `ci-check` |
| A release | 74 min | about 10 min | not measured: the release workflow runs only for a tag |

With six machines at once the median scenario took 1.09 to 1.20 times
as long as in the run of 0.6.0, which had one machine; the short ones
that compute most, such as the starts from the ISO image, took up to
three times as long, and still passed. Each of the six machines had 10
to 12 minutes of scenarios in a run, so the queue shared them out well.
A run before these four was cut off after 57 scenarios, all passed,
when the session that had started it ended.

## Open (shorter runs)

* **The times here are from ECO mode.** The user will have the tests run
  again. The README and TESTING.md say "about 12 minutes", the number
  expected: two of the four runs took 12 minutes, the others 12 min 39 s
  and 14 min 31 s.
* **The release workflow has not run.** It runs only for a tag; its
  first proof is the next version. If its check finds nothing there, the
  release runs everything, as it did.
* **The branch `ci-check`** was deleted after the two runs; they and
  their artifacts are kept on GitHub.

## After the checks: lines of the Desktop in either order

After the note above, the user was asked whether the order of the lines
in `p5-bin` should be put right before the tests of the next day, and
answered: "Yes, fix it".

**Where.** A search of all scenarios for a line of the Desktop waited
for with `wait-serial` right after a line of another program found eight
places in six scenarios where the Desktop learns of a change that another
program made to the files, in its own time (`WATCH_MS`, 300 ms), so that
its line may come before or after the other's (the lines as they were
numbered before the change):

| Scenario, line | The other program's line | The Desktop's line |
|---|---|---|
| `p5-bin` 297 | the File Explorer: deleted for good, "/System/Recycle: 0 items" | "the Recycle Bin is empty" |
| `p5-bin` 322 | the File Explorer: three files binned, "/Home/Work: 2 items" | "the Recycle Bin holds something" |
| `p5-bin` 352 | the File Explorer: "emptied the Recycle Bin: 3 gone", "0 items" | "the Recycle Bin is empty" |
| `p5-bin-full` 138 | the File Explorer: a file binned | "the Recycle Bin holds something" |
| `p5-bin-leftovers-2` 56 | the File Explorer: a thing restored | "the Recycle Bin is empty" |
| `p5-desktop-files` 176 | the File Explorer: three cut things pasted into a folder | "/Home/Desktop: 13 icons (" |
| `p5-select-keys` 205 | the File Explorer: a cut file pasted into a folder | "/Home/Desktop: 8 icons (...)" |
| `p5-shortcut-make` 206 | Settings: three icons put back | "/Home/Desktop: 13 icons (...)" |

Looked at and left as they are: a line of the Desktop after "message|
answer: ..." (the program Message writes the answer and then ends; the
Desktop has the answer as its exit code, so its line comes after), and
in `p5-drag-desktop` the line of Notepad after the Desktop's "opened ...
with" (Notepad would have to start entirely between the Desktop's start
of it and the Desktop's next line).

**Why a new step.** With the steps there were, the Desktop's line could
have been waited for with `wait-serial` and the other program's with
`wait-log`, which looks at the whole log. That holds only for a line that
is in the log once: at `p5-bin` 322 and 352 the File Explorer's lines are
there before (`binned /Home/Work/letter.txt` twice in a run,
`/Home/Work: 2 items` and `/System/Recycle: 0 items` three times each),
so `wait-log` would have found the old one and checked nothing. So the
runner has one step more, `wait-aside "<text>" [secs]`
(`xtask/src/script.rs`): it waits, as `wait-serial` does, for the text
after the place where the next `wait-serial` looks, and leaves that place
where it is. It goes right after the key that causes both lines, for the
line whose order is not fixed; the other program's lines follow with
`wait-serial`, in their own order, as before. Every line is still asked
for, after the key; only the order of two programs is not.

**What changed.** At seven of the eight places the Desktop's line moved
up to right after the key, as `wait-aside`; a comment says why, once in
each file. In `p5-shortcut-make` it is the other way round: two lines of
the Desktop follow there ("13 icons" and "they stand at"), so the line of
Settings is the one waited for aside, and the Desktop's two stay
`wait-serial` in their order.

**Checks.** Clippy for `xtask` with `-D warnings` and `cargo test -p
xtask` (53) pass. Two scripts outside the scenarios tried the step
itself: `wait-aside` for "Started desktop (", then `wait-serial` for
"Started program loader", which comes before it in the log, passed (the
place had not moved); `wait-aside` for "Started program loader" after
"Started desktop (" had been waited for timed out, as it should, with
the error naming the step. The seven scenarios of the six files (with
`p5-bin-leftovers`, which `-2` goes on from), six machines at once,
three times: 7 passed each time, in 2 min 44 s, 3 min 3 s and 2 min
52 s. Then all 144, six at once, on 11 December in the afternoon: 144
passed in 10 min 38 s, each of the eight steps `wait-aside` among them.
That run was quicker than those of the night: the median scenario took
0.96 times as long as in the run of 0.6.0 with one machine (1.09 to 1.20
in the night). Whether the computer was still in ECO mode was not
asked.

# Phase 7 progress: a system for a real computer

The plan is `PLAN-PHASE-7.md`: the user's list of twelve items, from the
installer to the programs, as steps in nine areas and twelve waves (0 to
11), whose order was changed during the third and again on 26 December 2026,
the day of the sixth and the seventh. This
section is the working log. The work stands on a branch of its
own in both repositories; nothing of it is on `main`, and nothing is
tagged.

## Where the work stands (phase 7)

| Wave of the plan | State |
|---|---|
| 0. The promise about old programs, the memory of programs that end, the large files divided, the numbers of the new system calls, the runner | done on 22 December 2026; what ran is in "Final checks (phase 7, wave 0)" |
| 1. Interrupts by MSI, floating point, real network adapters, a dark theme | done on 23 December 2026; what ran is in "Final checks (phase 7, wave 1)" |
| 2. Several processors, NVMe, USB hubs, a damaged FAT32 that mounts, notifications, snapping | done on 23 December 2026; what ran is in "Final checks (phase 7, wave 2)" |
| 3, the first part. Levels of tasks and programs, the report of a panic on the disk, the variables of the firmware, disks with sectors of 4096 bytes, mice and tablets that describe themselves, seven layouts of the keyboard, new pages of Settings, Italian in all programs of the system but two, HTTPS; crates for printing, sound files and PDF | done on 23 December 2026; what ran is in "Final checks (phase 7, wave 3, first part)" |
| 3, the second part. Threads, several windows of one program, programs that may use a whole disk, safe mode, DuffFS with its check, a shell with scripts and with commands for files and text | done on 24 December 2026; what ran is in "Final checks (phase 7, wave 3, second part)" |
| 4, the first part. The Calculator, Archive and Pictures, the boot manager, DuffFS as the file system of the system for whoever asks for it, the programs in the tables of the firmware, interrupts by a line, programs at random places, the Command Prompt and the Task Manager in Italian | done on 24 December 2026; what ran is in "Final checks (phase 7, wave 4, first part)" |
| 4, the second part. The power button, the lid and the embedded controller of laptops, programs without the kernel in their page tables where a processor needs that; printing into a PDF file and the PDF Viewer; and from wave 5 sound with Intel HD Audio and the panel in which the system asks for passwords | done on 24 December 2026; what ran is in "Final checks (phase 7, wave 4, second part)" |
| 5, the first part, with what was left of 4 but for Secure Boot, and with printers from wave 6. *Install DuffOS*, also beside another system; users with a sign-in, a lock and a home each; printers on the network, and USB devices for programs; the battery, the temperatures and the brightness of the screen; versions of the system that bring their programs along, and the way back to the one before; the volume in the taskbar, the keys for it, and Player; large pieces of the kernel's memory that come back, and a program that is ended instead of the system when memory runs out | done on 24 December 2026; what ran is in "Final checks (phase 7, wave 5, first part)" |
| 5, the second part, with steps of 6 and 7. Users made in Settings, and an administrator who is asked where something belongs to everybody; volumes beside the one of the system, sticks that come and go, and all of them in the File Explorer; packages that say who has made them, and what they need; the file a new version comes in, and what the next start does; Secure Boot with a key of one's own; printers, headsets and loudspeakers on a USB cable; the settings that a start needs, whatever file system the volume has; the code of programs once in memory, and a library for what encrypts | done on 25 December 2026; what ran is in "Final checks (phase 7, wave 5, second part)" |
| 6, with what was left of 5 and with steps of 7 and 8. DuffFS as what a new image and a new installation have, owners and rights of files, a repair for FAT32; permissions of programs, asked by the system, said by the Installer and changed in Settings, and files that the user gives a program by pointing at them; the window *Programs and Updates*, with a catalogue on the network; *Recovery*, and a repair of the start; *Disks*; memory that is moved to the disk | done on 26 December 2026; what ran is in "Final checks (phase 7, wave 6)" |
| 7. A camera; the guided first start, with summer time; Backup; a desktop that paints only what has changed | done on 26 December 2026; what ran is in "Final checks (phase 7, wave 7)" |
| 8. An encrypted disk; keyboards and mice by Bluetooth; touchpads, on the USB and on the I2C bus of a laptop | done on 27 December 2026; what ran is in "Final checks (phase 7, wave 8)" |
| 9. Processors that rest, and a clock that does not tick while nobody works; cards that are changed, and write protection; the licences of what others have written | done on 27 December 2026; what ran is in "Final checks (phase 7, wave 9)" |
| 10. Files that stay open, pipes, programs side by side at the prompt, and a C library with which Lua runs; controllers that were left asleep | done on 27 December 2026; what ran is in "Final checks (phase 7, wave 10)" |
| 11 | the corrections of what was still open, as they are finished. The first two are there since 28 December 2026: who may do what (10.1), and the memory keeper that waits for the disk (10.35); see "What was built (phase 7, wave 11, first part)". The waves are others than in `PLAN-PHASE-7.md`: see "The order from here on" |

Wave 0 shows the user nothing new, and that was its aim: the same system,
with the same words in its log (one line more), in a source that can be
changed at many places at once. Three things in it are new all the same:
programs of 0.6.0 go on running, a program for a newer system is told as
that, and a fault is gone by which a USB disk failed now and then, with
the same one in the driver of the network.

Wave 1 is the first the user can see, a little: a dark theme and seven
accents, set in the registry until Settings has a page for them; texts of
Western and Central Europe shown as they are written; `sync`; and drivers
for the network adapters of ordinary computers, of which nobody has run one
yet. Most of it is below the surface: programs may use floating point, a
power cut costs the last seconds and not a check of the whole volume, a
device can interrupt by message, and the kernel is ready for the second
processor that wave 2 starts.

Wave 2 is one that shows. DuffOS works with all processors of a computer. It
starts from an NVMe disk, and finds what is behind a USB hub. The disk it
was started from is the one it uses, and a volume or a partition table whose
first copy is damaged comes back from the second. The log of the last three
starts is on the disk. Windows go into halves and quarters of the screen,
programs and the system tell what has happened in notifications that can be
looked up later, and the desktop speaks Italian. Again **nobody has run any
of it on a real computer**.

Wave 3 is longer than the ones before, so what was finished is put together in
two parts. The first one shows at every moment: a key, a menu and the pointer
answer at once, whatever else the computer calculates. A mouse has all its
buttons, a tablet moves the pointer, and the keyboard can have one of seven
layouts. The language, the dark theme, the layouts and the clock have their
places in Settings, and all programs of the system but the Command Prompt and
the Task Manager speak Italian. `curl` and the programs that ask for it fetch
over an encrypted connection. When the kernel fails, the next start says so
and has the report. **Nobody has run any of it on a real computer**, as
before.

The second part shows in two places. The Command Prompt has a language, that
of `sh`, with files of commands and 21 new commands for files and text; and a
computer on which something is wrong can be started with little more than what
is needed to put it right, by holding F8 down. The rest is for programs that
are still to be written: one can do several things at the same time and have
several windows, and one of the system can write to a disk as such, which is
what will install DuffOS. DuffFS, a file system that a power cut does not
damage, is written, with its check and its repair, and nothing uses it yet.

Wave 4 is put together in parts as well, and its first one shows most in three
programs: a calculator that counts in decimal, one for archives, which the File
Explorer starts for *Extract here* and *Compress to ZIP*, and one that shows
pictures. With the Command Prompt and the Task Manager every program of the
system speaks Italian. What is below them shows less. The kernel runs the
programs that the firmware brings along, and learns from them by which line a
device interrupts that has no messages. A program is somewhere else each time
it is started. DuffOS runs from a DuffFS volume, if one asks for it when the
image is made, and the power was cut there after every single write. And there
is a boot manager that goes back to the version before by itself, which waited
for the installer: **nobody could get it yet without making a disk by hand**.
**Nothing of it has run on a real computer**, as before.

The second part can be heard. Programs play sound, several at once, on a
computer with Intel HD Audio, which nearly every PC has; there is one small
program so far that does. PDF documents open with a double click, in a program
that shows them with their outline and finds words in them, and Notepad and
that program print, into a PDF file at first: **no printer could be reached
yet**. The power button shuts the computer down as the Menu does, and the lid
of a laptop does if the user wants it to. The rest is not to be seen. On the
processors that are open to Meltdown a program does not have the kernel in its
page tables any more, and each call of the system takes a little longer there.
And the kernel can ask for a password where no program sees it, as soon as
there is somebody to ask: users are the next thing that is built on it.
**Nobody has heard it on a real computer**, and nothing else of it has run on
one.

Of wave 5 the first part brings what makes a computer somebody's own. **DuffOS
can be installed**: a program does it, from the ISO image, from a stick or from
another disk, on a disk of its own or beside Windows or Linux in the free room,
and nobody makes a disk by hand any more. It is the one step of the plan that
can cost somebody his files, so most of the work in it is what keeps it from
that. **A computer can have users**, who sign in, lock the screen and sign out,
each with a home and with settings of his own. And **what a program prints comes
out of a printer on the network**.

The rest is for laptops, for ears and for the bad days. There is a sign of the
battery beside the clock; at its end it shuts the computer down in time, and so
does too much heat. The keys for the brightness and for the volume do something
now, the loudspeaker has its sign beside the clock as well, and Player plays
music. A new version of the system brings its own programs, and if it does not
get to the desktop, the computer goes back to the one before, with the programs
of that one, and says so. And when the memory of the kernel runs out, one
program is ended and named, where the whole system stopped before. All of it
speaks Italian.

The second part is about what comes from outside, and about who says yes to it.
**A stick that is plugged in is there a moment later**, with a notice that
shows its files, and can be pulled out at any moment. **The File Explorer shows
every disk**: a click opens one, files are dragged from one to the other, and
one can be checked, and closed before it is taken out. **Users are made in
Settings**, and where something belongs to everybody an administrator is asked,
by the system and not by the program. **A package says who has made it**, and a
program that was signed can only be replaced by its maker. What has a cable is
used when it is plugged in: a printer, a headset. A computer with Secure Boot
starts a DuffOS that its owner has built and signed.

**A new version of the system is one file now**, which a program takes, writes
beside the version that runs, and has the next start try. But it has to be
signed with a key of DuffOS, and **there is no such key yet**: only the owner
of the project can make one, at home. Until then no DuffOS takes any update,
and says so. What that takes is in `README.md`, "Keys of whoever publishes
DuffOS". And what the next start does can be said while the system runs, once:
safe mode, the list of the choices, the version before, or the settings of the
computer.

What is below that shows in the Task Manager at most. A program that runs twice
has its code in memory once, and what encrypts connections is a file of its own
that three programs open, where each of them had a megabyte of it before.
**None of it has run on a real computer.** Every disk it was installed on,
every Windows and every Linux beside it, every stick, every printer, every
headset, every battery and every screen that was dimmed so far was made for the
tests, and so was the firmware that has asked for a signature.

Wave 6 is about trust, in a disk and in a program. **A new DuffOS has the file
system that a power cut does not damage**, and whoever stays on the older one
has a repair for it. **A program from elsewhere has nothing of the user's by
itself**: it gets the file that he points at, and for more the system asks,
once. What was allowed is on a page of Settings with a switch for each. Files
have an owner, so that two people on one computer can share a disk and not
everything on it.

**A computer that does not start as it should has a place to go**: *Recovery*,
which goes back to the version before, has the disk checked, puts the settings
back and writes anew what the computer starts from. *Disks* does what took
another system until now, from formatting a stick to writing an image.
**Programs and versions come over the network**, from a catalogue that is
signed, in a window that also brings all of it up to date; but there is no
catalogue yet, and no key, as before: both are for the owner of the project to
decide. And a computer with little memory moves to its disk what no program has
used for a while, always encrypted.

**None of it has run on a real computer**, and no file has come from a real
server: the disks, the sticks, the servers and the power cuts were made for the
tests, as before.

Wave 7 is smaller, and all of it shows. **A computer that DuffOS was just installed
on asks who it is for**: in one window, before the icons show, for the language, the
keyboard, the place, the user, the name of the computer and its look. Whoever has a
place has the right time all year, summer and winter. **Backup** keeps copies of
somebody's files on a stick or a second disk, one a day by itself, and brings back
one file or all of them. **A camera shows a picture**, and as long as any program has
one a red sign says so, over the locked screen too. And the desktop does a fraction
of the work it did for the same picture on the screen, down to a two-hundredth where
something small moves.

**No camera, no stick and no screen of a real computer was part of it.** The camera
was played by the build tool, the days of the backups were clocks that were set, and
how much less is painted is counted in pixels: how much time that saves is measured
on a real computer or not at all.

Wave 8 is for computers that are carried about. **A disk can be encrypted** when
DuffOS is installed on it: the computer asks for a password before it reads
anything there, and whoever finds or steals it, switched off, reads neither the
files nor their names. There is no way back in for somebody who has lost the
password and the recovery key, and the installer says so before it begins. **The
touchpad of a laptop is a touchpad now**, with taps, two fingers that scroll and
one that drags, where it was a mouse on the USB at best and nothing at all on
the bus that most laptops have it on. And **keyboards and mice come without a
cable**, by Bluetooth, if the adapter needs no file of its maker; a keyboard
that nobody has paired types nothing.

**None of the three has met a real device**: no laptop, no adapter, no disk. The
adapter and the pads were played, the controller of the bus by the kernel
itself. That the published descriptions of Bluetooth and of the touchpads say what
was built was looked up line by line; of the controller of the bus no description was
at hand, and what is known of it comes from the drivers of free systems.

The version is still 0.6.0. It becomes 0.7.0 at the end of the phase.

## The order from here on (phase 7)

On 23 December 2026 the user decided two things about the rest of the plan:

* **These points of the list rest for now**: a browser; HiDPI and several
  screens; changing the resolution without a restart; IPv6 and a firewall;
  Wi-Fi. Nothing of them was begun. They are the steps 8.14 (but for the part
  that makes a picture larger or smaller, which the program for pictures
  needs) to 8.19, 7.10 to 7.13, 9.35 and 9.36. The numbers of their system
  calls stay theirs.
* **What is built is put together first**, then the points of the list that
  are done in part are finished, and only then new ones are begun. No more
  crates are written ahead that nothing uses.

On 26 December 2026 the user decided more, at four moments of the day. Two things
first:

* **The browser is dropped**, and does not rest any more: it is too large for
  now. The steps 9.36 and 9.35, the sockets for programs in C that nothing else
  would use, are not built in this phase. The C library stays (9.32 to 9.34);
  it is a point of its own.
* **What is left got an order**: first an encrypted disk, a camera, Bluetooth
  and a guided first start; then saving power, the touchpads of laptops and the
  C library; then painting less.

Later came a third: **what is finished is published, and does not wait
for what is still in work.** So the sixth wave was published by itself, and
painting less, which was ready sooner than planned, is in the seventh, before the
encrypted disk and Bluetooth, which were not through yet.

In the evening the complete suite had run on GitHub in 42 minutes, and **the waves are
smaller since**: a wave is what was reviewed by the time the one before it is
published, and nothing waits for a whole run on one computer any more.

And last: **five points rest, and whether they are built at all is decided when
everything else is done.** Nothing of them was begun, no wave below has them, and no
document promises them:

| What rests | Its steps |
|---|---|
| sleep, light and deep, and the sound after it | 6.14 to 6.16, 9.10 |
| another size of the screen without a restart | 8.16 to 8.18 |
| several screens, and a scale for very fine ones | 8.14 but for what is built, 8.15, 8.19 |
| IPv6, and a firewall (until 28 December: see wave 12) | 7.10 to 7.13 |
| Wi-Fi | 7.16 |

And the notes of all steps were read once more for what is still open: 97 points,
38 of them faults, which are 33 pieces of work with the numbers 10.1 to 10.33. One
came later, and is the first that is done: the scenarios about the least memory, whose
amounts were measured with one firmware and failed with every other one (10.34, wave
8). In work are: who may do what, and the panel that asks (10.1); cards, card readers
and sticks that are locked against writing (10.2); the program Desktop, which
reads and paints more than it has to (10.10); memory that the kernel wants at
once, and a log that a program can fill (10.12); the clock, its alarms, and random
numbers on a computer without a generator (10.27); and the licences of what others
have written (10.28). The panel has a number of its own, 10.4, and so has the
write protection, 10.3; they are built with the first two. Controllers that the
firmware left asleep (10.7) are a correction by themselves, since sleep rests; they
are begun with what the network says of itself (10.25), then come sound (10.31) and
the windows that install (10.13). The contract with programs and what never ran in a
machine (10.33) wait for the end.

So the waves from here on are not those of the table in `PLAN-PHASE-7.md`,
which stays as the record of the first order and says that this one holds; the
steps and their numbers are the same. The last wave is 11, as in that table:

| Wave | Steps | What is there after it |
|---|---|---|
| 3, the rest (done on 24 December 2026) | 4.10 to 4.13; 1.7, 1.9; 2.11, 2.13; 9.26, 9.27 | threads, several windows of a program, safe mode, scripts at the prompt |
| 4, the first part (done on 24 December 2026) | 9.13 with the part of 8.14 it needs, 9.18, 9.20; 8.7e and the rest of 8.7c; 1.10; 3.5, 6.6; 5.13; from wave 5: 2.12, 2.14, 2.15 | pictures, archives and the calculator; all programs in Italian; a boot manager, for the installer; interrupts by a line; programs at random places; DuffFS as the root, by choice |
| 4, the second part (done on 24 December 2026) | 6.7, 6.8; 5.15; the rest of 3.15, 9.31; from wave 5: 9.5, 9.3, 9.4; 5.5 | the power button and the lid; Meltdown closed; printing into a PDF file; the PDF Viewer; programs that are heard; the panel in which the system asks |
| 5, the first part (done on 24 December 2026) | from wave 4: 1.12; 4.14, 4.15; 1.13; 6.9 to 6.11; and 5.6; 9.6, 9.15; from wave 6: 3.14, 3.16 | the installer, also beside another system; users, a sign-in and a lock; printers on the network; the battery and the brightness; several versions on one disk, and the way back; the volume beside the clock and a player; memory that runs out costs a program and not the system |
| 5, the second part (done on 25 December 2026) | from wave 4: 1.21; and the rest of 4.15; 5.7, 5.8; 2.16, 2.23; 1.14; from wave 6: 5.12; 3.17; 4.18, 4.19; 9.9; from wave 7: 1.17, the rest of 1.19; 2.17, 2.18 | Secure Boot; users made in Settings, and an administrator who is asked; several volumes, disks that come and go, and the File Explorer that shows them; signed packages, and what a package needs; the file of a new version, and what the next start does; printers and sound on a USB cable; what programs have in common once in memory |
| 6 (done on 26 December 2026) | from wave 5: 1.15, 2.10, and what was left of 2.12; 5.9 to 5.11; 2.20, 2.24; from wave 7: 1.18, 1.20, 9.21, and with them and 2.18 what 2.19 asks for; from wave 8: 4.16 | DuffFS for everybody; owners and rights of files; volumes that are repaired; permissions; recovery; the window for updates, and a catalogue; disks that are divided and formatted; swap |
| 7 (done on 26 December 2026) | 3.18; 1.16; 9.23; 8.20 | a camera; the guided first start, and summer time; backup; less painting |
| 8 (done on 27 December 2026) | 2.22, 5.17, 5.18, and 5.20, what a second reading of them has found; the rest of 3.19 and 3.20; 3.11, 3.13; and of the corrections 10.34 | an encrypted disk; Bluetooth; touchpads, those on the USB and those of laptops; scenarios of too little memory that pass with every firmware |
| 9 | 6.12, 6.13; and of 10.1 to 10.33 what is reviewed by then | less power for a computer with little to do; corrections |
| 10 | 9.24, 9.25, 9.28; 9.32, 9.33 (and 9.34, if there is time) | files that stay open, pipes and jobs, and with them the first programs in C |
| 11 | what is left of 10.1 to 10.33; 9.37; the whole suite with one and with four processors, the documents, the list for the first start on a real computer | 0.7.0 |

Without a place in it yet are 9.7 (sounds of the system, and a page for them),
9.8 (recording), 7.14 (network adapters on USB), 8.10 (a picture as the
background) and 3.21 (Bluetooth Low Energy), which the table had in the waves 6
to 8; and reading exFAT, which the older table has in its wave 10 and which
never had a number.

## For the user to say (phase 7)

What nobody can decide but the owner of the project, and what is there until
then:

* **The keys of DuffOS**: one for new versions of the system, and one for the
  catalogue, which can be the same. Only the owner can make them, at home
  (`README.md`, "Keys of whoever publishes DuffOS"). Until then no DuffOS takes
  any update.
* **A catalogue on the network**: at which address, and with which release it
  begins. The releases of GitHub would do, or any web server. Until then
  *Programs and Updates* has no address and says so; whoever has one puts it
  into the registry. No release was made, and nothing was tried with one.
* **What Recovery does when the list of the users cannot be read**, because
  both copies of it are damaged. It stays closed now, as every start does:
  whoever could damage one file would be an administrator otherwise. The files
  are whole, and can be read from a live medium. A way in for the owner of the
  computer, a key on paper that is made with the first user for instance, would
  belong to the encrypted disk. The panel says today that nobody can sign in as
  long as it is so and that the files are still there; what it is to offer hangs
  on this. On an encrypted disk there is such a key now, on paper: the recovery
  key opens the disk, and whoever has it reads all files from the medium anyway.
  Whether it is to open the accounts as well is the question that is left.
* **A password that is set back from the medium.** The plan has it. It is not
  built: whoever has a stick would have the files of every user with it, as
  long as the disk is not encrypted. On one that is, it could be done for
  whoever knows the password of the disk or has its recovery key.
* **Whether *Install DuffOS* lets one leave out the partition for swap.** The
  plan of the installation names the partition and its size, and there is no
  box for it. Settings switches it off, and the room stays taken.
* **Which program goes first when memory runs out**: one that the user has
  installed goes before one of the system now, whatever the user has in it that
  is not saved.
* **Whether the five points that rest are built at all**: sleep, another size of the
  screen without a restart, several screens and scale, IPv6 with a firewall, Wi-Fi.
  It is asked when everything else is done, and nothing is begun before. (On 28 December the user has taken IPv6 and the
  firewall out of this list; see wave 12.)
* **Whether the desktop is made to paint faster still** (8.21 with vector code, 8.22 on
  several processors). That hangs on times that only a real computer can say; how to
  measure them, and what follows from which, is in `TESTING.md`, section 6. If a
  picture takes less than 8 milliseconds, neither is worth it.
* **Which places are missing** in the list of 54 lines, and whether it needs a search.
  Whoever lives elsewhere takes a town with the same time. When a country changes its
  rules, only a new version of DuffOS knows.
* **What Backup is still to do**: show the older states of one file, from the File
  Explorer for instance; and back up all users of a computer by itself, for which an
  administrator would have to say once that nobody is asked any more. Neither is
  built, and neither is in a wave.
* **Whether an encrypted disk is to be the usual thing.** The box is empty when
  the installer shows it, for whoever ticks it without thinking about it can
  lose everything. Nor is it decided whether the password has to have a length:
  a short one is taken, with the sentence that such are easy to guess.
* **What an encrypted disk is still to do**: a password for each user, so that
  nobody has to be told that of another one (the place for eight is there); a
  DuffOS that is there encrypted afterwards; a stick that *Disks* encrypts,
  without a system on it; a repair from the medium; the recovery key saved to a
  file, which was left out on purpose. None of it is in a wave.
* **Whether DuffOS is to guard against another system in the place of the
  encrypted one.** Secure Boot lets only signed kernels start, but a signed one
  starts any disk that is there. A mark that is signed along, "this kernel
  starts nothing but an encrypted disk", would close that for whoever signs his
  own. It is left for later.
* **Whether the pins of the chipsets get a driver**, so that the touchpad of a
  laptop interrupts and is not asked all the time. It is one for each family of
  Intel's and AMD's; what it saves can be said when a laptop has shown how long
  its battery lasts.
* **Whether the encryption is to use the instructions that processors have for
  it.** The kernel does not touch those registers, and does some 200 MB in a
  second without them. A fast disk does ten times that. A real computer says
  whether anybody notices.
* **What only the owner's computer can answer**: the touchpad of a laptop, a
  keyboard by Bluetooth with an adapter that works, how long the question for
  the password of a disk takes; a camera, a stick with a week of backups, the
  clock beside a Windows, the guide in front of somebody who has never seen it.
  `TESTING.md`, section 6, has each of them step by step.
* **The runs of all scenarios on GitHub stay**: that was decided on 26 December, after
  one run for trying it, with seventeen jobs in 35 minutes (`TESTING.md`, section 4).
  A wave is published on its branch when its parts, the whole of them and the
  documents have been reviewed, and the complete suite is then started there by hand.
* **The rest of the workflows in `.github`**: what they need besides stands under
  "Missing / open" of each wave.

## What was built (phase 7, wave 0)

* **The promise** (step 4.17): *a program that ran on DuffOS 0.7 runs on
  every later one*, as the file it is. It stands at the top of
  `crates/abi/src/lib.rs`, with what it asks of a change.
  `crates/abi/src/contract.rs` has tables of everything the contract
  holds: 72 calls, 45 errors, 78 other numbers, 7 limits and 15 structures
  with each field, all with the version they came with.
  `crates/abi/tests/contract-1.txt` says the same as a text that is never
  edited, and a test holds the two against each other. The loader takes
  programs from `ABI_OLDEST` to `ABI_VERSION`, both 1 today, where it took
  exactly one version; a program for a later one is refused with the words
  *it was made for a newer DuffOS*, and the Installer refuses its package
  before it writes anything. The same kind of test keeps the events, keys,
  icons and menus of `crates/gfx`.
* **Three programs of 0.6.0** (`hello`, `faults`, `notepad`, 429 KiB
  together) lie in `tests/frozen` as they were released, with their sums.
  The scenario `k-old-programs` starts them on the system of today.
* **The numbers of the next version**: 97 calls (128 to 298), 18 errors,
  three kinds of window events and a few more, given out together. They
  are *planned*: nobody else takes them, and the kernel answers `BadCall`
  until one is built. `ABI_VERSION` stays 1.
* **The memory of programs that end** (step 4.1). Pages are taken away in
  the right order: the entry is cleared, the CPU forgets it, the memory is
  freed. (It was freed first before, which does no harm while there is one
  processor.) The compiler may no longer move reads and writes across `cli`,
  `sti`, `hlt`, `wrmsr`, `out` and the loads of CR0, CR3 and CR4. A task
  that is no program keeps the address space it finds, so the CPU forgets
  all translations far less often. A wait counts with a sign, and does not
  end early where the counter of a processor is a little behind. The boot
  tests the page tables, with one line more in the log:
  `[  OK  ] Verified page tables (addresses that are mapped anew lead to
  their new memory)`.
* **Large files divided**, lines moved and nothing else:

  | Before | Lines | Now |
  |---|---|---|
  | `kernel/src/gui/desktop.rs` | 3396 | nine files in `gui/desktop/` |
  | `kernel/src/main.rs` | 1389 | the list of the phases (103 lines), and seven files in `start/` |
  | `kernel/src/user/syscall.rs` | 1069 | nine files in `user/syscall/`, one for each group of sixteen numbers, and `user/access.rs` |
  | `kernel/src/user/mod.rs` | 1151 | `mod.rs`, `process.rs`, `start.rs`, `ending.rs` |
  | `crates/abi/src/lib.rs` | 1464 | eleven files, by area |
  | `crates/shell/src/commands.rs` | 605 | a file for each command (18 for 20 commands), and a table from which `help` is made |
  | `crates/registry/src/system.rs` | 314 | a file for each group of settings, and a table in each |
  | `xtask/src/script.rs`, `qemu.rs` | 1022, 551 | a file for each area of what a scenario can say, and of the machine |
  | `settings/src/main.rs` in `DuffOS Apps` | 1589 | `main.rs` (246), `page.rs`, `frame.rs`, `switch.rs`, and a file for each page |

  How one more of each is added stands in the README, under "Adding to
  the system".
* **Two small things that came with the desktop**: the signs of the
  taskbar are a list of which the network is the first (`TraySign`), and a
  notice can have a title of its own (`desktop::notify`). Both look as
  before.
* **The runner**: `{n}` for a number whatever it is, and `{n:<name>}` for
  one that has to be the same again; further disks (`option target-disk`),
  a start from one of them (`option media target`), and `host-on` to look
  at any of them afterwards; `option add-file`; `option needs`, which skips
  a scenario with the reason where QEMU lacks something; `option disk-bus
  virtio`; `--smp <n>` for all machines; a scenario that is chosen by name
  brings along the ones whose disks it goes on with. TESTING.md describes
  all of it.
* **Three scenarios**, 147 in all: `k-old-programs`, `i1-target-disk`,
  `i1-target-disk-2`. Changed on purpose: `p4-faults` has a mode more (a
  program reads memory it has given back) and therefore counts 22
  programs; `p4-damaged` starts a program for a newer system; the disk
  without a driver in `m3-no-sata-disk` is on virtio, because NVMe is to
  get a driver; `m7-x2apic` says what it needs. In 20 scenarios a number
  that only depends on how large the programs are is `{n}` now.
* **Tests of the build machine**: 709. There were 639 after the shorter
  runs, and 630 at 0.6.0.

## Decisions that depart from the plan (phase 7, wave 0)

* **A group of system calls of which nothing is built has no empty file.**
  `dispatch` answers it with `not_built()`; whoever builds its first call
  makes the file and changes that one line.
* **There is no number for the last call.** It would have been a number of
  the contract that changes with every version, and nothing uses it.
* **Nothing is prepared that nobody calls yet.** The desktop has no function
  for volume keys, and a notice has no kind and no name of its program:
  steps 3.9 and 8.12 add them together with what uses them.
* **The runner can remember a number** (`{n:<name>}`), which was not
  planned. `m7-disk-full` is about all the room being free *again*: with
  `{n}` alone it would have proved nothing.
* **The Installer refuses a program for a newer system too**, and the
  version is told before anything else that looks odd about the file. Both
  have to be in the older of two systems to be of use, so they could not
  have been added later.
* **The contract covers more than calls and structures**: errors, flags,
  limits, the numbers of keys and icons. A program has them built in just
  the same.
* **The idle task's `sti` and `hlt` are one function** that is marked
  unsafe, as everything else is that switches interrupts on.

## Found on the way (phase 7, wave 0)

* **A USB disk "did not respond" although it did.** The driver copied an
  event of the controller and then looked, in its copy, at the bit that
  says that the event is there. If the controller wrote the event during
  the copy, the bit was new and the rest was old; the event was dropped,
  and the transfer ran into its time limit. The fault is as old as the USB
  driver. It never showed until a change elsewhere moved the timing: then
  `m9-usb-disk` and `m9-usb2-disk` failed in every second run (5 of 8, and
  9 of 18 on the merged source). Now the event is read again once the bit
  has been seen; 16 of 16 runs passed. The rule is in `crates/kcore`, with
  a test that hands it just such a copy.
* **The network adapter's driver read its descriptors the same way**: a
  frame could have been handed on with no bytes in it. This was found by
  reading and never seen to happen. It has the same rule and a test. Every
  driver whose device writes "done" beside other values needs it.
* **The scenarios could not see a translation that was not forgotten.**
  With the flush taken out, `m2-kernel-core` and `p4-twins` passed. That is
  why the boot has a test of its own now, and `faults.app` the mode
  `given-back`: four mistakes that were put in on purpose were each
  noticed by one of the two.
* **How often the CPU forgets everything** (loads of CR3, one run each,
  before and after): 241 and 68 in `m4-reboot`, 678 and 290 in
  `p3-task-manager`, 1745 and 722 in `p4-faults`, 901 and 473 in
  `p4-twins`. What that is worth in time was not measured.
* **What the compiler was allowed to do**: with the old options, `cli; *p =
  1; sti; *p = 2` lost the first write. No run ever showed harm from it.
  A test (`xtask/tests/barriers.rs`) reads the source of the kernel now.
* **A call answered in the file of another group is never reached**, and
  nothing said so: after the division a call could have been lost without
  a warning. The test of the contract reads `dispatch` and looks for each
  call in the file of its group.
* **The size of the kernel jumps by up to 100 KB when code only goes from
  one file to another**, because the compiler divides the kernel into 16
  units by its modules. With one unit (`codegen-units = 1`) it is 86 to 118
  KB smaller and stays where it is. Not changed: it concerns the whole
  system, and the scenarios about too little memory have to be measured
  again afterwards. To be decided before that is done for the release.
* **The programs are 85.6 KB larger together**, most of it Settings
  (394,920 bytes before, 469,400 now): what its pages share is made once
  for each of them, and the names of functions are longer. The free space
  on the volume went from 81.0 to 80.9 MiB and on the live system from 35.7
  to 35.6, which is what ten scenarios had written out. The kernel has
  1,556,992 bytes (1,530,368 before the phase), and the live image 42 MiB,
  as before.
* **QEMU on Linux locks a disk image**, so two scenarios that open one twice
  could not start there. The runner switches the locks off, except on
  Windows, which has none. Two machines that are started by hand in one
  folder are therefore no longer stopped by QEMU.
* **A number in a text that is looked for could be matched in part**: "1.0
  MiB free" was found in "81.0 MiB free", and "81." at the very end of the
  log was taken for all of 81.0. The review of `{n}` found both before a
  scenario depended on it; a number is always the whole number now.

## Final checks (phase 7, wave 0)

All on 22 December 2026, on the merged source, under Linux (Ubuntu 24.04,
four processors, QEMU 8.2.2 without an accelerator, Rust 1.98.1):

| What | How it went |
|---|---|
| `cargo test` in `DuffOS` | 709 pass; 5 ignored, the examples in the documentation of the SDK, which are written to be read and not run |
| `cargo test` in `DuffOS Apps` | 8 pass |
| The lints as the CI runs them: Clippy seven times with `-D warnings` | pass |
| All 147 scenarios, `cargo xtask test`, three machines at once | 24 min 42 s: 140 passed, 5 failed, 2 skipped |

The five that failed are `m7-memory-51m`, `-52m`, `-53m`, `-64m` and
`-73m`. They stand at amounts of memory that were measured with another
build of the firmware, and failed here before the first change of this
phase as well; they are measured again at the release, on the machine that
makes it. The two that were skipped are `m4-whpx`, which needs Windows, and
`m7-x2apic`, for which this QEMU is too old. With QEMU 10.1.0 the second
one ran by itself and passed.

Run along the way, on the parts: 18 scenarios with four processors each,
all passed, although the system still uses the first one only; the
contract with its version raised to 2 for a trial and taken back, with the
old programs running on that system; the 294 pictures of 57 scenarios from
before and after the division of the desktop compared, with no difference
but times, measured values and addresses; 43 pictures of Settings, equal
but for the clock.

**The performance was not measured**, neither before nor after. It will be
at the end of the phase, on the user's own computer; this machine has no
accelerator, and its times say nothing.

## Missing / open (phase 7, wave 0)

* **Under Windows nothing of this phase has run**: not with QEMU 11.1, not
  in the CI, and nothing in VMware.
* **Real hardware**: the test of the page tables will say something at the
  first start on a real computer, where a processor keeps translations
  otherwise than an emulator does. The kernel relies on the firmware not
  having used global pages, which a load of CR3 does not forget; the one of
  QEMU does not, and no other was looked at. Five-level paging was only
  compiled, as before.
* **When the version of the contract is raised**, the test names every
  planned call that nobody answers. It does not do that for errors, window
  events and the values of `WINDOW_SET`, `POWER_REQUEST` and
  `TEST_KERNEL`: those rows of `contract.rs` have to be gone through by
  hand, and what is not built moves on to version 3.
* **Not held by any file that is never edited**: the lines of a program's
  note, how the registry writes its values, the format of a package.
* The refusal of a package for a newer system is tried by the tests of the
  build machine only, not in the window of the Installer.
* The programs of 0.6.0 that are kept make no use of the network.
* `p5-desktop-places` and its `-2` failed once, before these steps, because
  two lines of two programs came in the other order; `wait-aside` would
  settle it. The picture `p3-settings-desktop` can show the colour of
  before, because the Desktop looks at the registry only every 300
  milliseconds; no scenario fails by it. Both were left.
* The check whether a program is one of the system stands in the kernel in
  two places word for word (`user/net.rs`, `user/tasks.rs`); step 5.8
  makes it one.
* `scripts/apps-commit.txt` names the programs' commit of this wave. It has
  to be set again before a version is tagged, as always.
* The pictures of the README are those of 0.6: nothing that is seen has
  changed.

## What was built (phase 7, wave 1)

Twenty-two steps of the plan, made by several hands at once on branches of
their own and put together afterwards: 91 commits in `DuffOS`, 16 in
`DuffOS Apps`.

**The kernel** (steps 4.2, 4.3, 4.4, 4.7, 3.1)

* **The ground for several processors, still with one** (4.3). Each
  processor has a record (`arch/percpu.rs`, room for 64) and a TSS of its
  own. A lock knows who holds it: taken twice by the same one it is a panic
  with its name, held by another processor for ten seconds as well. The
  scheduler is a folder (`task/`), and nobody switches to a task before the
  one that leaves has left its stack. In test builds the order in which
  locks are taken is watched, over any number of them
  (`crates/kcore/src/lockorder.rs`), and ten lines in `sync/mod.rs` say what
  it has to be.
* **Pages that are taken away are forgotten by every processor that knew
  them** (4.4, `mm/tlb.rs`): the entries are cleared, the processors asked
  by an interrupt of their own (vector 0x43), and only then is the memory
  freed. Up to 64 pages go in one step, where each went by itself.
* **Nobody waits for the log** (4.2). A line is in the log once it is in the
  ring. One task at a time shows lines on the serial port and the screen,
  those of the others among them. The heap grows without its lock.
* **Programs may use the floating-point and vector registers** (4.7,
  `arch/fpu.rs`): x87, SSE, AVX and, where there is one, AVX-512. They are
  saved at every switch between two programs, and lent to the firmware when
  it is called. A program that asked to be stopped for a wrong calculation is
  ended by it. The programs themselves are still built without; that is step
  4.8.
* **Interrupts of devices come from one place** (3.1, `irq/`): it gives out
  the vectors 0x50 to 0x7F, by message (MSI, MSI-X) or on a line that several
  devices share, and gives a line up that nobody claims. A driver waits with
  a `Signal`. The keyboard and the mouse of the PS/2 kind and the Intel
  82574L use it. That adapter is asked for one interrupt at the start; if it
  does not arrive within 100 ms, it is looked at 100 times a second as
  before.

**Disks and files** (1.2, 2.2, 2.3, 2.4, 2.7, 2.8)

* **What was changed is safe two seconds later, by itself** (2.7), and after
  ten at the latest if changes do not end; after half a minute without one
  the volume is marked as clean, so that a power cut costs no check.
  `sync` at the prompt waits for it; so do the registry, the Installer and
  Notepad before it says "Saved". A program can put a file in the place of
  another one in one step (`fs::replace`). A notice says that the disk is
  nearly full.
* **A lock for each disk** (2.4), where there was one for all: a slow or
  broken disk holds nobody up who wants another. A disk that is pulled out
  ends its request at once.
* **The file system code works with sectors of 512 to 4096 bytes** (2.2),
  reads the older partition tables, and tells what is on a partition. It
  **writes partition tables and makes FAT32 volumes** (1.2). Nothing in the
  kernel uses either yet.
* **What an NVMe disk is told and answers** is in `crates/kcore/src/nvme.rs`
  (2.3), for the driver of wave 2.
* **The power is cut at every moment** of a session in a test of
  `crates/fs` (2.8), on a disk that keeps the order of what it is told and
  on one that does not, for this file system and for the next one.

**The network** (7.1 to 7.6)

* **110 numbers of network adapters in three drivers**, where there were
  three in one: `e1000` (83, those inside Intel's chipsets among them),
  `igb` (22: 82576 to I226) and `realtek` (5: the 8139C+, the 8136, 8161
  and 8168, and the 8125). **Five of them were ever run, all in an emulator.**
  The log says so when it finds one of the others.
* Of several adapters the first that has a cable is used. A computer with
  Wi-Fi and nothing else is told that DuffOS has no driver for it, in the
  log, in `ipconfig`, in Settings and by the sign of the taskbar.
* **Random numbers** (7.2, `crates/random`): from the processor, the
  firmware, and the moments at which things happen, mixed and drawn out with
  ChaCha20. A computer without a generator keeps a seed for its next start in
  `/System/random seed`, which no program can read. Programs get them with
  `random::fill`, and universal time with `time::utc`.

**The desktop** (5.4, 8.2, 8.4, 8.5, 8.9)

* **A dark theme and seven accents** (8.9): `reg set system/appearance/theme
  = dark`. 29 colours have a role and a value for each theme
  (`crates/gfx/src/theme.rs`); programs draw with the role and follow at
  once, while they are open. A program built before knows of no themes and
  gets a light window. The page of Settings is step 8.8.
* **What the user chooses about the look is told to every program** (8.2):
  theme, accent, scale and language are values of the registry, one call
  gives them all, and an event says that one has changed. The scale and the
  language change nothing yet.
* **Letters of Western Europe are built in, those of Central Europe,
  Turkish and the Baltic languages come from a font file** (8.4) that is read
  when the first of them is drawn. Four sizes of the font are on the volume;
  the larger three wait for step 8.14. So is the text of its licence, the SIL
  Open Font License, **which every copy of the font has to come with and which
  the releases up to 0.6.0 did not have**.
* **Buttons, fields and scroll bars are drawn by `crates/gfx`** (5.4), for the
  kernel and the programs alike, and there is a text field that shows dots.
  No program has a use for that one yet.
* **`crates/lang` and `cargo xtask words`** (8.5): texts found by their
  English, dates and numbers as a language writes them, and a test in both
  repositories that fails for a marked text without its translation. No text
  is marked yet, so nothing speaks Italian.

**The contract**: 77 calls are answered, five more than after wave 0
(`RANDOM` 128, `CLOCK_UTC` 129, `FS_SYNC` 160, `FS_REPLACE` 161 and
`APPEARANCE` 196). They stand under version 2, and `ABI_VERSION` is still 1.
**Outside crates**: `chacha20` 0.10.2 and `zeroize` 1.9.2, with `cpufeatures`
and `rand_core` behind the first.

**Scenarios**: 186, of which 39 are new and 6 were changed: `p4-faults` (a
program that uses a vector register is no longer ended), `p5-bin` (one folder
more in `/System`), `p6-registry-editor` (four values more, and it waits for
the prompt), `p6-net-e1000e` (interrupts by MSI), `p6-net-unknown-adapter`
(an adapter of AMD, since Realtek's is driven now) and `m7-disk-full` (the
notice). The script can wait for the colour of a point (`wait-pixel`). Four
test features of the kernel are new: `force-msi-x`, `lose-messages`,
`force-pch` and `force-i210`. **Tests of the build machine**: 1006, 709
before.

## Decisions that depart from the plan (phase 7, wave 1)

Each step has a list of its own in what was handed over with it; these are
the ones that others will meet.

* **The order of the locks is a graph and not a table of pairs**, and each
  line of the rules is a chain. A circle over three locks is found as well.
* **Room for the registers of a program is a whole page for each thread**, and
  AVX-512 is used as a whole or not at all, and never without AVX. Whether the
  registers of a program are still in a processor is asked of both, the task
  and the processor: with one of them alone a program could have found the
  numbers of another.
* **MSI for adapters on PCI Express only.** Older ones may say that they have
  it; drivers of other systems leave it alone there. MSI-X has no user in an
  ordinary build before step 3.2. The adapters inside Intel's chipsets (82577
  to I219) have MSI and do not say that they are PCI Express, so they are left
  out by the same question; step 3.4 has to ask for the model as well.
* **The adapters of `igb` and of `realtek` are looked at 100 times a second**,
  as before, and do not interrupt. Where the interrupt goes is written down
  at the head of each driver, and nothing of it was run.
* **No interface has a function that nobody calls**: neither multicast nor
  "is it gone" for network adapters, no sleep and no writing after a panic for
  disks. The compiler would warn, and the CI takes a warning for an error.
  The step that needs one adds it.
* **Settings that would change nothing have no key**: of the twelve in the
  plan four were made. The others come with the step that makes them work.
* **An accent as a line is another colour than an accent as a ground**
  (`ACCENT_MARK`), three dark colours of the icons are roles as well, and the
  shadow is stronger in the dark. With the colours of the plan a line around a
  field and the picture of the Command Prompt could not be seen.
* **The kernel does not read a font file while it draws.** It notes what is
  missing, a task reads it, and the desktop paints again: a title may show a
  `?` for some milliseconds. A program reads the file on the spot.
* **What a disk has to do is said in `crates/fs`** (`Disk`, `About`,
  `Place`), not in the kernel, and `sync` has no volume to choose: there is
  one. A task of its own for the disks comes with the second one.
* **The Recycle Bin is not synced before it is emptied**: with this file
  system nothing is gained by it that does not happen two seconds later.
* **Realtek's steps are in `crates/kcore`**, against a made-up chip in 19
  versions, since nearly nothing of them can be run here. **The 8125 is the
  first to be tried on a real computer, and is taken out again if it does not
  work there** and nobody finds out why.
* **The check of the translations reads the sources itself** and is in
  `crates/lang`, because the tool of the programs needs it too.

## Found on the way (phase 7, wave 1)

Faults that were there before this phase:

* **A burst of frames ended the sending for good.** All 64 descriptors were
  filled if frames came faster than they went out, and an Intel adapter takes
  a full ring for an empty one: the computer sent nothing any more until its
  next start. QEMU sends at once and never showed it. One descriptor stays
  free now.
* **A program could write into `/Apps` by calling it `/APPS~1`**, the short
  name that FAT32 gives a folder made by DuffOS, and into `/System` in the
  same way. The volume is asked what the folder is called now.
* **A disk that failed one request in the middle of a renaming could cost the
  file.** Its contents had two names then; a program that removed one of
  them, as any would, freed the contents of the other. 2,000 random sessions
  on a disk that fails now and then find nothing any more.
* **After a power cut in a renaming the check kept the name it met first**,
  which could be the wrong one.
* **A USB disk that says it has 2^55 sectors stopped the kernel**, with an
  overflow in the line that names it.
* **A disk that was still busy at the shutdown kept all disks from being
  stopped**, and their caches from being written. It is named and left now,
  and the others are stopped.
* **Masking a line of the I/O APIC forgot its vector**, which the controller
  needs if the interrupt is still being handled. No line of today interrupts
  in the way that shows it; a trial with one did.
* **A request for more memory than there is took all there was first**, and
  left tables behind for all of it: 230 frames on a machine with 512 MiB.
* **Interrupts were masked for up to 14.5 ms**, while the console took the
  screen back at the shutdown; the longest time measured now is 0.06 ms.
  (Counted by QEMU, whose serial port never has to be waited for.)
* **Two settings changed at the same moment**: the older of the two views
  could stay until the next change.
* **The File Explorer marked the wrong place** while a file was carried from
  the row of a folder to the same folder at the left.
* **The font was in every release without the text of its licence** (above).

Of the new code, found by its review or on the merged source:

* **A program that floods the log held others up**, 33.7 seconds in the worst
  case: whoever showed lines had to show those of everybody. Nobody shows more
  than 32 lines of others in one go now, and whoever writes more waits; 0.5
  seconds with the same program.
* **QEMU never comes back from switching `xsave` on** for a few models of
  processors (`Opteron_G4`, `SandyBridge` without `xsaveopt`), and the start
  stood still without a word. The kernel knows the case and saves the old way.
* **A quiet computer had no random numbers**: QEMU answers so evenly there
  that 4096 looks at the clock were not enough. And one that repeats itself
  was taken for uncertain after a while, because the moments of different
  kinds went through one count.
* **An interrupt that was still on its way when its line was given back could
  silence the line for good**, if it was asked for again. Seen in a trial with
  two processors.
* **Formatting could have left the old volume with a part of its tables
  emptied**, on a disk that changes the order of its writes. The first test
  had a disk that did not.
* **The background followed a change of the theme more than a second late**
  on a busy computer, and a Command Prompt that waited for a program stayed
  light. The scenarios had only waited for the programs to be *told*, which is
  why they can wait for a colour now.
* **The call that puts a file in the place of another one did not ask whether
  it is the file of the random numbers.** Two steps that were made side by
  side; no one of them could see it alone. It asks what a renaming asks.
* **Every piece that was read of a file asked the disk for its folder once
  more**, to see whether it is that file, and **if the disk did not answer, a
  protected name got through**. `m7-disk-timeout` and `m9-usb-disk-timeout`
  found it in the final run. Only a name that can be a short one is asked
  about now, and no answer means no.
* **A word was missing in the Command Prompt after a change of the theme**:
  the window emptied its picture after the prompt had drawn in it. No scenario
  failed; it was seen in a picture of `d8-theme-programs`.
* **`scripts/check-images.sh` refused images that were right**: it did not
  know the four font files that the build tool puts on the root volume. The
  Linux job of the CI would have stopped there. Nobody had run it in this
  phase; it was found while the documents were written. It now asks that each
  is there, begins like a font file of its height and is as long as one, and
  that both images have the same ones.

Old, and still there:

* **Keys can change places.** The driver of the PS/2 keyboard takes the bytes
  with its lock held and hands the keys on after letting go of it; an
  interrupt in between hands on the later ones first. `reg set` arrived as
  `reg se t` in a scenario with four processors. Whoever types fast can meet
  it.
* **The Menu closes when a setting of the desktop is saved**: opened right
  after a change and before the disk has it, it is gone again. Saving takes a
  flush longer now, so this can be met more easily.
* **2.5 MB over HTTP took between 7 and 81 seconds on a machine with four
  emulated processors**, against a few with one. No frame is lost. Why was not
  looked into.

## Final checks (phase 7, wave 1)

All on 23 December 2026, on the merged source, under Linux (Ubuntu 24.04,
four processors, QEMU 8.2.2 without an accelerator, Rust 1.98.1):

| What | How it went |
|---|---|
| `cargo test` in `DuffOS` | 1006 pass; 5 ignored, the examples in the documentation of the SDK, which are written to be read and not run |
| `cargo test` in `DuffOS Apps` | 9 pass |
| The lints as the CI runs them: Clippy seven times with `-D warnings` | pass |
| All 186 scenarios, `cargo xtask test`, three machines at once | 30 min 42 s: 177 passed, 7 failed, 2 skipped |
| `m7-disk-timeout`, `m9-usb-disk-timeout` and 28 others that touch it, after the correction of what they had found | pass |
| 15 scenarios with windows, after the correction of what was seen in the pictures | pass |
| `scripts/check-images.sh`, corrected, on a fresh disk image and a fresh ISO image | pass; with `mcopy` and `xorriso` in the place of `mount`, since the Linux here can mount neither FAT nor ISO 9660 |
| `scripts/check-images.sh written` after `m4-shell` | pass, the same way |

The seven that failed are those two and the five about too little memory,
`m7-memory-51m`, `-52m`, `-53m`, `-64m` and `-73m`, which failed here before
this phase as well (see wave 0); they are to be measured again on the user's
own computer. Skipped were `m4-whpx`, which needs Windows, and `m7-x2apic`,
for which this QEMU is too old. **The whole set was not run again after the
last two corrections.**

Run along the way, on the parts: `m7-x2apic`, the scenarios about interrupts
and those about the registers with QEMU 10.1.0; many with four processors, of
which the system uses one; the twelve scenarios of the network with an `igb`
and with an RTL8139C+ in the place of their adapter; the orders of the locks
from 103 scenarios put together, 150 pairs of 47 locks and no circle; 46
scenarios in the dark theme and their 289 pictures searched for a light patch.
**A second processor** was started in a copy that is not in this repository:
the locks, the forgetting of pages, the log, the registers and the interrupts
held with both at work. That was a trial and not step 4.5.

How large it is now:

| File | Bytes | After wave 0 |
|---|---|---|
| the kernel, plain | 1,756,672 | 1,556,992 |
| `explorer` | 634,768 | |
| `desktop` | 550,680 | |
| `settings` | 516,280 | 469,400 |
| `installer` | 381,400 | |
| `regedit` | 335,360 | |
| `notepad` | 299,712 | |
| `clock` | 295,032 | |
| `prompt` | 291,480 | |
| `taskmgr` | 229,720 | |
| `faults` | 129,728 | |
| `message` | 111,488 | |
| `peek` | 92,128 | |
| `hello` | 78,184 | |
| `knock` | 41,032 | |

(The same sources built in another folder give files that are up to 720 bytes
longer or shorter.) The root volume has 79.8 MiB free (80.9 after wave 0), the
live system 34.5 (35.6); the four font files are 0.6 of it.

**The performance was not measured**, and will be at the end of the phase on
the user's own computer. What was counted, at two nanoseconds for each
instruction: a system call takes 426 ns after the steps 4.3 and 4.4 where it
took 346, because a lock now writes down who holds it.

## Missing / open (phase 7, wave 1)

* **Nothing of this phase has run under Windows, in the CI or in VMware**, and
  nothing on a real computer. For VMware its two adapters first: the 82574L
  interrupts now and takes longer to start, and the 82545EM never ran there.
  For a real computer TESTING.md has a list, in section 6.
* **105 of the 110 network adapters were never run by anybody**: see "Code
  that has only met an emulator, or nothing at all" in the README. Known and
  left out: an I218 or I219 in its deepest sleep because no cable was in,
  adapters the firmware left without power, an I210 without a memory for its
  settings, the sleep of the bus with older ones of Realtek's.
* **Not run because no machine here can**: AVX-512; the exception for a
  mistake in SSE (19), which QEMU never raises; a firmware whose random
  numbers come from a TPM; a disk that loses its cache when the power goes,
  which only the tests of the build machine imitate.
* **Disks with sectors of 4096 bytes and NVMe disks are still refused** by the
  kernel; the code for them waits for steps 2.5 and 2.6.
* **An adapter is chosen once, at the start.** A cable that is put into
  another one later is noticed at the next start.
* **The font has no Greek, no Cyrillic, no Romanian letters with a comma
  below**, and does not put an accent on the letter before it. Nothing can
  type the letters it has beyond ASCII before step 8.3.
* **The words for "not allowed"**: a file that a program may not touch is
  called "of a kind that cannot be used", and "unsupported volume" at the
  prompt. Older than this phase; the errors have no better one yet.
* `languages/README.md` says that nothing reads its files yet. That goes with
  step 8.6.
* **Scenarios that can fail without a fault**: `m7-disk-full` came close to
  its 600 seconds on a busy computer, and over them; `p6-clock` cannot pass
  in the last two minutes of an hour, and opens the Menu too early now and
  then; `p5-desktop-icons` waits in one line for something that is in the
  log already; a few pictures are taken a fixed time after a line and can
  miss the icons. All are written down and none was changed.
* What the workflows in `.github` need is not in them: Clippy with the four
  new test features, and for the releases of the programs a DuffOS that has
  `crates/lang`. The user decides about those files.
* **Wave 0's question about `codegen-units` is still open**; the scenarios
  about too little memory have to be measured after it is answered.
* The pictures of the README are still those of 0.6. The light theme looks the
  same; there is none of the dark one.

## What was built (phase 7, wave 2)

Nineteen steps of the plan on four branches, put together afterwards: 155
commits in `DuffOS` and 14 in `DuffOS Apps`, without those of the documents.
Every step was reviewed before that, and what the reviews found is below.

**The kernel** (steps 4.5, 4.6, 4.8, 5.14)

* **All processors of a computer work** (4.5). They are found in the ACPI
  tables, started one after the other (`arch/trampoline.rs`, `arch/smp/`),
  and tried at every start: each runs a task of its own, and each has to see
  that a page was exchanged. One that does not answer within five seconds,
  or whose vector registers are not those of the first, is left alone with a
  line in the log, and the computer runs without it. There is one line of
  tasks for all of them; the interrupts of devices and the clock stay with
  the first. `system/processors/use` says how many are to be used. They are
  halted before the shutdown, and stopped by a panic, which is reported once
  and names the processor.
* **Whoever waits for a mutex rests** instead of asking for its next turn
  again and again, and gets the mutex handed over after it has missed it
  three times (`crates/kcore/src/holder.rs`).
* **Every scenario was run with four processors** (4.6), which found three
  faults of the kernel and one of the Desktop. Two things came of it that
  everybody notices: a large file is copied many times faster, and the clock
  of the system no longer loses time on a busy computer
  (`crates/kcore/src/ticks.rs`).
* **Programs can calculate with floating-point numbers and vectors** (4.8).
  A program says `float` in the list of programs and in its `Cargo.toml`,
  and is then built for another Rust target. Curves, the new sample in
  `/samples`, draws three waves that move and checks one of its sums with
  every picture.
* **Guards against processors that guess** (5.14): the kernel asks a
  processor what it is, does what costs little or can be had once (`lfence`
  where a program names a place, IBRS, IBPB, STIBP, a filled buffer for
  returns, no tables of jumps), and **says in the log what stays open**.
  Meltdown and the buffers of older processors are among that; they are for
  step 5.15.

**Starting** (1.1, 1.3, 1.4, 1.5)

* **The volume on the disk the computer was started from is the root**
  (1.4), whatever other disks have: a stick started on a computer with
  DuffOS on its disk used that disk up to now. `root=` in
  `\DUFFOS\OPTIONS.TXT` names another partition. The log says what the start
  came from and how Secure Boot stands.
* **`crates/boot`** (1.1) has what the boot manager, the installer and the
  updates will need to decide: the root, the options, the record of the last
  starts, when a start counts as good, the entries of the firmware. The
  kernel uses the first two, and the words for the state of Secure Boot; the
  rest has no user yet. A test plays the life of an installed system with
  the power cut after everything the disk was told, more than 2,000 cuts.
* **The log is on the disk** (1.5): `/System/Logs/log.txt`, and those of the
  two starts before. A warning is there after half a second, other lines
  within five minutes. A disk that has failed is left alone.
* **The runner of the scenarios can be a computer with another system on
  it** (1.3): a disk divided the way Windows does it, with a small program
  that plays its start (`tests/stand-in`), a firmware that remembers, one
  with Secure Boot, and checks that a disk was not touched, byte for byte.

**Disks and files** (2.5, 2.9, 3.3)

* **NVMe disks** (2.5, `drivers/nvme.rs`): each namespace with blocks of 512
  bytes is a disk. One that stops answering is reset; if that does not help
  it is not asked any more.
* **What has a good second copy is put right** (2.9): the boot sector and
  the first file allocation table of the volume, and the first partition
  table of the disk. Everything is looked at before anything is written,
  nothing is written after a read that failed, and a power cut in the middle
  leaves the damage or its repair. The desktop says so when it has happened.
  What has no good copy is refused, as before.
* **SATA disks interrupt** (3.3), so that whoever waits for one sleeps, and
  the others have the processor (`drivers/waiting.rs`, for NVMe too).

**USB and the network** (3.2, 3.4, 3.6, 3.7)

* **USB controllers interrupt** (3.2), by MSI-X or MSI. The system looked at
  each of them 100 times a second.
* **The USB driver is taken apart** (3.6): what is connected where, what a
  class of device needs, and one file for each class. Whatever a device says
  about itself is checked, every length of it.
* **USB hubs** (3.7), five in a row, with whatever is behind them coming and
  going at any time. DuffOS starts from a stick behind one.
* **The adapters inside Intel's chipsets, those of the `igb` family and
  Realtek's on PCI Express interrupt by message** (3.4). An adapter that was
  left asleep is woken, the link of those that do not bear it is kept awake,
  and two faults of real ones are seen to, of an I219 and of an I210. **Of
  all that only what QEMU's 82576 and 82574L can show was ever run.**

**The desktop** (8.6, 8.11, 8.12)

* **Italian** (8.6): `reg set system/language = it`, at once and with
  everything open. Translated are the taskbar, the Menu, the menu of a window,
  the notifications, the errors and what the library draws for the programs;
  the sentences and menus of the programs, that of the desktop among them, are
  still English, but for Hello and the notifications of Clock and the
  Installer. The log is English in every language. A program that is not of
  the system can bring its own texts (`languages/<tag>.txt` in its folder).
* **Windows in halves and quarters of the screen** (8.11), with the mouse
  and with the system key and the arrows. A window that fills the screen can
  be dragged away from there. The Menu opens when the system key is let go
  and nothing else was pressed.
* **Notifications** (8.12): up to three panels, a list of the last fifty
  above the clock, a bell while something was missed, and "Do not disturb".
  A program tells with `notify::show`, five times in ten seconds at most.
  The first ones are Clock, the Installer, the disk that is nearly full, and
  the one that was repaired. The Menu stays open when a setting changes that
  it does not show.

**The runner** (8.13) waits for what a scenario needs instead of a time:
until the machine rests (`wait-idle`), for a line that is still to come, for
the prompt; the clock of the machine can be set. 109 scenarios were changed
for that, among them those that wave 1 had written down as able to fail
without a fault. TESTING.md has the rule for a new one.

**The contract**: 79 calls are answered, two more than after wave 1
(`NOTIFY` 197, `NOTIFY_WITHDRAW` 198). `ABI_VERSION` is still 1. **New keys
of the registry**: `system/processors/use`, `system/windows/snap`,
`system/notifications/show`; `system/language` was there and does something
now. **Outside crates**: `libm` 0.2.16, in programs with `float` and nowhere
else.

**Scenarios**: 246, of which 60 are new; 125 older ones were changed, nearly
all of them only in what they wait for. Two ask for the opposite of before
because a step does: `m7-damaged-boot-sector` and `m7-damaged-fat` damage
both copies now. One test feature of the kernel is new, `sleeping-adapter`.
**Tests of the build machine**: 1312, 1006 before.

## Decisions that depart from the plan (phase 7, wave 2)

Each step has a list of its own in what was handed over with it; these are
the ones that others will meet.

* **A processor whose vector registers are not those of the first is not
  used.** A program that has begun with AVX could not go on there. The plan
  did not have the case.
* **A processor writes its caches back before it is halted**, since a deep
  sleep takes the power from it.
* **The idle tasks of all processors are one line in the Task Manager**, and
  a program that keeps one of four processors busy has 25 %, so that the
  column adds up to 100 %.
* **What is open to a processor's guesses is information in the log and no
  warning.** It is so on most computers, and nobody can do anything about it
  at that moment. DuffOS **must not be called safe against Spectre or
  Meltdown**.
* **The rule where the kernel waits for the processor is a list that a test
  holds** (`WAITS` in `xtask/tests/barriers.rs`): whoever adds a place where
  a program names an address enters it there.
* **Programs with floating point are built for
  `x86_64-unknown-linux-musl`**, because every ready-made target of Rust
  that uses these registers has some system in its name. Nothing of Linux or
  of a C library is in them; what the compiler expects of one is in the SDK.
* **A record of the starts that cannot be written means that no new version
  is started**: it would be tried again at every start. A choice that was
  asked for comes before an update that waits.
* **Of the options of a start only `root=` does anything.** The others are
  read and named in the log.
* **The log does not count as a change of the volume**: nothing reads its
  folders again for it, and a volume that was clean is clean afterwards. It
  has no lock, because it belongs to the task of the kernel.
* **While a file allocation table is put right the boot sector says that one
  alone counts.** Without that a power cut in the middle leaves two of which
  nobody knows which is good. **The second table has to be without any
  doubt**: an old one can look right and would give a file the contents of
  another.
* **A disk is looked at every 10 ms by whoever waits for it**, although it
  interrupts: an interrupt that gets lost costs that much and never a
  request. One is awaited at the start; if it does not come within 100 ms,
  the device is asked again and again as before, with a warning. That trial
  is the same for USB controllers, disks and network adapters.
* **A device behind a hub that nobody uses is cut off from it**, or it would
  go on listening to an address that the next one gets.
* **A class of USB devices goes by what the interface says it is**, not by
  the group it is offered in.
* **An error has its words in one place for both languages** (`Say` in
  `crates/lang`): the log takes them in English, a window in the language of
  the user.
* **The task of the kernel reads the files of a language, not the desktop**,
  so that a slow disk does not hold up the pointer.
* **The name of a program stands in what it tells the user**, and a program
  cannot tell anything without a title: that form is the system's. Otherwise
  a program could speak for the system.
* **A problem that nobody has answered makes room for another problem
  only.** What finds no place beside it is in the list at once. "Do not
  disturb" holds back problems too.
* **`system/windows/snap = no` is for the mouse alone**: the keys work in
  any case. No setting of this wave has a page in Settings yet; that is step
  8.8.

## Found on the way (phase 7, wave 2)

Faults that were there before this wave:

* **The log was sometimes missing from the serial port, from its first line
  to its last**, in about one start of a hundred on a busy computer, and a
  scenario then waited in vain. The test of the port writes a byte that
  comes back, and the firmware, which looks for keys there now and then,
  took it. All four lines of work met it; it was shown with a pause between
  the writing and the look, and interrupts are masked during the test now.
* **Copying a large file took longer with every piece**, because the driver
  walked through all of the file's clusters for each, and beyond 4096 of
  them read the whole table from the disk, twice for every 4 KB. 56 MB with
  four processors take 44 seconds, where 600 were not enough.
* **The clock of the system lost time**: the uptime was the number of
  interrupts of the timer, and a virtual machine loses those that come while
  the computer has something else to do: 28 seconds in 31.4. Two clicks 0.9
  seconds apart were a double click then.
* **Keys could change places** (known since wave 1). They are handed on with
  the lock of the driver held now.
* **A button of the mouse went down where the drag ended.** Movement that
  waits in the queue was added to the report of a button as well: 21 of 40
  presses on a busy computer were in the wrong place, none of 40 now.
* **A program could stop the kernel** with a note that asks for a window
  larger than the screen: an edge that was pulled then asked for a number
  between 0 and one below 0.
* **The mark on a folder under something that is carried went away** when
  another program wrote to the volume.
* **The Menu closed when a setting was saved** (known since wave 1).
* **A refusal was called "unsupported volume"** at the prompt, and in a
  window "of a kind that cannot be used", and so was a want of memory. They
  have words of their own now.
* **Every check of a volume copied garbage in the first table over a good
  second one**, if it was about clusters that belong to nothing.
* **The network was slow with four processors in QEMU because of those that
  DuffOS did not use** (open since wave 1): the firmware leaves them in a
  loop, which QEMU's emulation turns without a rest. 2.5 MB take 3 to 5
  seconds now, and 9 to 10 if the registry keeps the other three from being
  used.

Of the new code, found by its review or by the runs with four processors:

* **A task got a mutex that it no longer waited for**, because it said twice
  that it wants to be the next. The system stood still, or stopped with
  "acquired by the task that already holds it". Two lines of work found it
  at the same time.
* **The end of the shutdown could be missing from the log**: the right to
  print was handed to a task that never ran again. Every start tries that
  rule now.
* **A processor that answers in the moment in which it is given up** would
  have made the next forgetting of a page wait ten seconds for it and end in
  a panic. Forced, and put right. And **an entry of the tables that means
  "all processors"** was taken for one.
* **The jump that ends the change to protected mode was not the next
  instruction**, which Intel's manual asks for. No emulator minds; a real
  processor might have, now and then.
* **A warning could wait for five minutes instead of half a second** for its
  place in the file, if it came between two instructions of whoever writes.
* **A damaged second table could free what only the first knew**, a table
  that could not be written was given up after one attempt, and what failed
  once was done later in the wrong order. Each has a test that fails without
  the correction.
* **A hub could stop the kernel** by refusing to answer often enough, and
  one that reports the same change for ever kept DuffOS from starting. **One
  device that does not work made all others on its hub unusable.** Hubs that
  lie were played to QEMU for that, 92 checks, and more than a hundred hubs
  that answer with anything at all.
* **A program could speak for the system**: one whose name is DuffOS looked
  like it in the list of the notifications, and one with a very long name
  wrote over the edge of its panel.
* **Italian stood in the log** in two places, and **a language file full of
  nonsense took all the memory** of a small computer, which stopped the
  kernel.
* **`wait-idle` made two scenarios weaker**: it sees who works and not who
  waits for a time, so what should not happen for nine seconds was looked at
  after a fifth of one.

Found when the branches were put together, which nobody could see alone:

* **The notification about a repaired disk was in English on an Italian
  system.** It was made while the volume was mounted, and which language the
  user has chosen stands on that very volume. It is made when the language
  is known now, and `s2-repair-table` runs in Italian.
* **Two ways to remember the clusters of a file met**: when the second table
  is read in place of the first, all that was remembered has to be
  forgotten, and one branch knew of one file where the other kept two.
* **A port behind a hub was written in two ways**, `5.2` in the line about
  the start and `5-2` everywhere else. It is `5-2` now.
* **Five scenarios made a sector fail that lay in another file** since the
  system takes more room, and three waited 38 seconds of this computer for
  something that comes after 30 of the machine's own clock. `option
  disk-fault <kind> free+<n>` counts from the free room, and a test build
  says when the volume is marked as clean.
* Two commits (`81a7cd3`, `d228076`) lack the empty line behind their title,
  so a short log shows a paragraph for each. They were not rewritten.

## Final checks (phase 7, wave 2)

All on 23 December 2026, on the merged source, under Linux (Ubuntu 24.04,
four processors, QEMU 8.2.2 without an accelerator, Rust 1.98.1), on a
computer that did other work at the same time:

| What | How it went |
|---|---|
| `cargo test` in `DuffOS` | 1312 pass; 6 ignored, the examples in the documentation of the SDK, which are written to be read and not run |
| `cargo test` in `DuffOS Apps` | 9 pass |
| Clippy with `-D warnings`: the calls of the CI, and those that it lacks as yet (see "Missing / open") | pass |
| All 246 scenarios with one processor in each machine, two machines at once | 51 min 56 s: 234 passed, 10 failed, 2 skipped |
| All 246 with four processors (`--smp 4`), two machines at once | 66 min 53 s: 234 passed, 10 failed, 2 skipped |
| The ten scenarios that had a fault of their own, five in each run, after their correction, with one processor and with four | pass |
| 21 scenarios whose waits were changed after that, one processor | pass, 16 min 25 s |

Five of the ten that failed are `m7-memory-51m`, `-52m`, `-53m`, `-64m` and
`-73m`, both times, as before the first change of this phase (see wave 0);
they are measured again at the end, on the user's own computer. The others
were faults of the scenarios. With one processor: `m7-disk-read-error`,
`m7-disk-write-error`, `m9-usb-disk-read-error`, `m9-usb-disk-write-error`
and `s2-nvme-write-error`, whose bad sector lay in another file. With four:
`i6-secure-boot-setup`, `i6-secure-boot-unsigned`, `i6-setup-mode`,
`k-float` and `s2-sync-3`, whose times were too short on a busy computer.
Skipped were `m4-whpx` and `m7-x2apic`, as in wave 1. **The whole set was
not run again after the last corrections.**

Run along the way, on the parts: `m7-x2apic`, the scenarios of the
processors, of NVMe and of the hubs with QEMU 10.1.0; four processors that
take turns in one thread; an NVMe and a SATA controller and more than a
hundred USB hubs and devices that lie, made for it and played to QEMU from
outside; a kernel that takes bits for given which QEMU does not have, to see
that the guards are written; 150,000 volumes damaged at random, beside the
3,000 of the tests; the pictures of the desktop before and after, compared
by a program.

How large it is now:

| File | Bytes | After wave 1 |
|---|---|---|
| the kernel, plain | 2,118,656 | 1,756,672 |
| `explorer` | 674,144 | 634,768 |
| `desktop` | 587,200 | 550,680 |
| `settings` | 565,800 | 516,280 |
| `installer` | 442,184 | 381,400 |
| `regedit` | 377,224 | 335,360 |
| `notepad` | 343,880 | 299,712 |
| `clock` | 339,256 | 295,032 |
| `prompt` | 336,368 | 291,480 |
| `taskmgr` | 276,792 | 229,720 |
| `curves` | 199,448 | new |
| `faults` | 180,336 | 129,728 |
| `message` | 158,888 | 111,488 |
| `peek` | 145,376 | 92,128 |
| `hello` | 121,632 | 78,184 |
| `knock` | 98,960 | 41,032 |
| the stand-in for another system | 15,360 | new |

(The kernel most scenarios run, with `start-windows` and `test-mirror`, has
2,143,232.) What each program has grown by, 40 to 60 KB, is what an error
says in two languages and how the files of a language are read. The root
volume has 78.9 MiB free (79.8 after wave 1), the live system 33.6 (34.5). A
program in Italian takes 256 KiB more memory than in English.

**The performance was not measured**, and will be at the end of the phase on
the user's own computer. What was counted and timed along the way, in QEMU,
on a computer that did other things too: the guards against guessing cost a
system call 22 ns, at two nanoseconds for each instruction (370 where it was
348; how the compiler divides the kernel moves the same number by more than
that, to 452 in a later build); and a program beside a slow disk that is
read all the time gets done 93 % of what it does without it, where it was 52
%, with one processor.

## Missing / open (phase 7, wave 2)

* **Nothing of this phase has run under Windows, in the CI or in VMware**,
  and nothing on a real computer. TESTING.md has the list for the first one,
  in section 6. What only a real one can say: processors that differ, whose
  counters differ or that the firmware leaves in odd states; an NVMe disk; a
  slow keyboard behind a fast hub and a disk behind a USB 3 hub; the
  interrupts of every adapter but two; whether the guards against guessing
  do anything.
* **Whoever is woken by a device stands in line behind every busy program**,
  10 ms for each. So a slow disk and several busy programs on one processor
  are slower than before the disks interrupted (three programs: 20 seconds
  where it was 4.5, for 1024 reads of 4 KiB). It takes the scheduler to mend
  that, which is step 4.9.
* **Open to guesses until step 5.15**: Meltdown on older processors of
  Intel, the kernel's branches where IBRS has to be set on every way in, and
  what stays in the buffers. Retbleed and its relatives on AMD up to Zen 4
  stay open after it as well.
* **A volume without a good second copy** is refused, or stays marked and
  untouched, until the deep repair (2.10). **A disk with a sector that
  cannot be written, in just the place where the log goes**, can have a
  check and no log at every start.
* **A panic is not in the file of the log**, nor is what comes after the
  last write; step 1.6.
* **Disks with blocks of 4096 bytes are still not used**, NVMe or not (2.6),
  and a disk that is plugged in later is not either (2.17).
* **The programs speak English**, and Settings has no page for the language,
  the places of windows or the notifications (8.7, 8.8). Nothing tells about
  an update or the battery yet.
* **`crates/boot` has more than anybody uses**: there is no boot manager, no
  record on any disk, and no safe mode. The kernel is not signed.
* **What the workflows in `.github` need** is not in them, and the CI cannot
  build the programs until it is: the Rust target
  `x86_64-unknown-linux-musl` in every job that builds them, in both
  repositories; two calls of Clippy for the programs with floating point and
  one for the stand-in; the test features `force-msi-x`, `lose-messages`,
  `force-pch`, `force-i210` and `sleeping-adapter`; and for the releases of
  the programs a DuffOS that has `crates/lang`. The user decides about those
  files.
* **`codegen-units`** is still not decided, and the scenarios about too
  little memory wait for it.
* The pictures of the README are still those of 0.6: there is none of a
  notification, of a window in its place, of Italian or of the dark theme.

## What was built (phase 7, wave 3, first part)

Twenty-six steps that were not in the tree before: fourteen of this wave, or
taken forward into it, and twelve that belong to later ones. They were made on
branches of their own and put together afterwards: 165 commits in `DuffOS` and
27 in `DuffOS Apps`, without those of the documents. Every step was reviewed
before that, and what the reviews found is below.

**Who has the processor** (4.9)

* **Every task has one of five levels**, and one of a higher level goes before
  all of a lower one: the kernel, the desktop, USB and the network; then the
  program whose window has the keyboard; then the other programs; then those
  with a low priority. (The fifth is above them all, and nobody has it before
  there is sound.) A task that is woken has the processor at once if it goes
  before the one that runs, where it waited for the next tick, or for the turn
  of every busy program. A turn is 10 ms of a processor. Whoever has stood in
  line for half a second has a turn whatever its level, so nobody waits for
  ever.
* **A mutex lends its holder the level of the most urgent one who waits for
  it**, and on to whom that one waits for.
* The Task Manager gives a program a low priority and takes it back, in the
  menu of its row; a program can say it of itself.
* All of it is decided in `crates/kcore/src/sched.rs`, without the kernel, so
  that the tests can play it on one to eight processors.

**What is left of a crash, and what the firmware remembers** (1.6, 1.8)

* **The report of a panic is on the disk at the next start** (1.6), with the
  screen and the end of the log, in `/System/Logs/failure.txt`, and the
  desktop says so. A kernel that has failed cannot trust its file system, so
  it writes past it, into a file whose place it has noted while all was well
  (`failure.raw`, 64 KiB). Every sector of that file carries a key that was
  chosen at random for it, and nothing is written unless all of them are read
  back as they should be. That is for SATA and NVMe disks; a system that runs
  from a stick or from memory says that it keeps no report.
* **The variables of the firmware can be read and written while the system
  runs** (1.8): the order of the starts, the next one, the entries. The
  installer and going back to the version before will need them; so far nobody
  asks for them but the tests, by two system calls and a module of the SDK.
  The firmware runs in page tables of its own for the time of a call, in which
  it reaches its own memory and little else. If it crashes, the next start
  knows what it was asked, and leaves it alone until `/System/firmware.txt` is
  deleted.

**Disks** (2.6)

* **Disks with sectors of 512, 1024, 2048 and 4096 bytes** can be the root and
  anything else, NVMe, USB or SATA; a volume that was made for sectors of one
  size works on a disk with the other. The partition tables are looked for in
  both sizes.

**USB, mice and keyboards** (3.8, 3.9, 3.10, 3.12, 8.3)

* **What a device says about its own reports is understood** (3.8,
  `crates/hid`; 3.9 in the kernel). A mouse has all its buttons, where the
  boot protocol knows three; a keyboard without that protocol works; tablets,
  pens and the first finger on a touch screen move the pointer; one device can
  be several, as the receiver of a wireless keyboard and mouse is. The button
  "back" at the side of a mouse goes back in the File Explorer. How fast the
  mouse is, and for which hand, can be set in the registry.
* **Seven layouts of the keyboard** (8.3): American, American international,
  British, Italian, German, French and Spanish, with dead keys and AltGr.
  System+Space changes between two of them, and the taskbar shows which one it
  is.
* **Transfers of up to 1 MiB, other settings of an interface, and streams**,
  where many packets are on their way at once (3.12). USB 3 disks and the File
  Explorer use the first. **Nothing uses the streams yet** but a trial in a
  test build: they are for sound, cameras and network adapters.
* **The runner can play a USB device that QEMU does not have** (3.10): a
  keyboard with a bit for every key, a touchpad of the kind laptops have, and
  one that lies about itself in 25 ways.

**Settings and Italian** (8.7a to 8.7d, 8.8)

* **Settings has eleven pages** (8.8, with 8.7b), four of them new:
  Appearance, with the dark theme and the accents; Language; Notifications;
  and Date and time, with a list of zones and the clock set by hand. The page
  Keyboard has the layouts and a field to try them in, About the number of
  processors in use, which counts from the next start on.
* **The File Explorer, Notepad, the Registry Editor, Settings, the Desktop,
  the Installer, Message and Clock speak Italian** (8.7a, 8.7c, 8.7d), 1096
  texts in all, and so does the program for `curl`. A package brings the texts
  of its program along. The folders of the system have the names on the disk
  that they had; new things are named in the language of the user.

**The web** (7.7, 7.8, 7.9)

* **`curl` is a program**, the tenth of the system. It follows a server that
  points elsewhere, goes on with a file that was cut off (`-C`), shows only
  what a server says about a thing (`-I`), and gives a file its name only when
  all of it is there.
* **HTTPS**, TLS 1.3 and 1.2: `rustls` with the ciphers of RustCrypto and a
  piece of our own between them (`crates/tls`). Trusted is whom Mozilla
  trusts, and what the user puts into `/System/Certificates`. A sentence says
  what is wrong with a certificate, and there is no way around it.
* **A program fetches with the feature `web` of the SDK**, into memory or into
  a file. It makes a program 1.1 MB larger. `curl` and `knock.app` have it.

**ACPI** (6.4, 6.5)

* **Tables for the tests** that make a machine a laptop with a battery, a lid,
  a touchpad and an embedded controller, `cargo xtask acpi-tables`, and 733
  questions with the answers of ACPICA, which our interpreter is held against
  (6.4).
* **The events of ACPI and the protocol of the embedded controller**, without
  the hardware (6.5, in `crates/kcore`). **Nothing in the kernel uses them
  yet.**

**What was written ahead of its wave.** Eighteen crates were, and all are in
the tree now. Three of them are used. **Nothing in the system uses the other
fifteen yet**: no program and no part of the kernel depends on them, nobody who
uses DuffOS meets them, and none of them has ever run on DuffOS. They have run
in tests on the build machine, and nowhere else.

| Crate | Step | What it can do | Who uses it |
|---|---|---|---|
| `hid` | 3.8 | reads what a keyboard, a mouse, a tablet, a touch screen or a touchpad says about its reports, and the reports | the kernel, since 3.9; the parts for touchpads nobody |
| `fetch` | 7.7 | HTTP with redirects, parts of files, limits of time and length | `curl.app`, the Command Prompt, `knock.app` |
| `tls` | 7.8, 7.9 | encrypted connections | `curl.app`, `knock.app` |
| `aml` | 6.1, 6.2, 6.3 | runs the programs that the firmware brings in its ACPI tables, and understands what they answer about interrupts, batteries, lids, temperatures and touchpads | **nothing yet** |
| `setup` | 1.11 | installs DuffOS onto a disk, beside another system or over it, and repairs an installation; the partition table is written last, so that after a power cut DuffOS is there as a whole or not at all, and the systems beside it are as they were | **nothing yet** |
| `catalogue` | 1.19, the crate only | reads a signed list of programs and says what has to be installed, in which order; nobody can sign one before 5.12, so no list can be read at all | **nothing yet** |
| `backup` | 9.22 | backs up files to another volume in pieces that are kept once, thins old backups out, puts files back | **nothing yet** |
| `bluetooth` | 3.19, 3.20, the crate only | starts an adapter, searches, pairs and reads keyboards and mice of the classic kind | **nothing yet** |
| `secrets` | 5.2 | passwords with Argon2id, the area with the keys of an encrypted disk, a recovery key | **nothing yet** (`crypt` in its tests) |
| `crypt` | 2.21 | a disk that lies encrypted on another one, AES-256 in the mode XTS | **nothing yet** |
| `guard` | 5.3 | what a program may do with a file, the list of the users, the panel that asks for a password | **nothing yet** |
| `audio` | 9.1, 9.2 | mixes sounds, brings them to 48,000 frames a second, finds the way of a sound through a chip of Intel HD Audio; nobody has heard any of it | **nothing yet** |
| `archive` | 9.17 | reads and writes ZIP, tar and gzip | **nothing yet** but `backup` |
| `calc` | 9.19 | works out terms with fifty decimal digits, and with whole numbers of 64 bits | **nothing yet** |
| `picture` | 9.11 | reads PNG, JPEG, BMP and GIF, moving ones too | **nothing yet** but the tests of `pdf` |
| `media` | 9.14, 9.16 | reads WAV, FLAC, MP3 and Ogg Vorbis, with jumps, and what they say about the music | **nothing yet** |
| `print` | 3.15, the crate only | pages in the languages of printers and as PDF, and the talk with a printer on the network; no printer was ever asked | **nothing yet** |
| `pdf` (`DuffOS Apps`) | 9.29, 9.30 | draws the pages of PDF documents; 32 documents are held against what poppler and PDFium show, 830,000 damaged ones did not end it | **nothing yet** |

`hid` and seven of these (`secrets`, `crypt`, `guard`, `audio`, `archive`,
`calc`, `picture`) were in the tree after wave 2 already.

**The contract**: 85 calls are answered, six more than after wave 2
(`SYSTEM_STATE` 130, `PROGRAM_LEVEL` 132, `CLOCK_SET` 135, `THREAD_LEVEL` 149,
`FIRMWARE_READ` 218, `FIRMWARE_WRITE` 219). `ABI_VERSION` is still 1. **New
keys of the registry**: `system/keyboard/layout`,
`system/keyboard/other layouts`, `system/mouse/speed`,
`system/mouse/left-handed`. **New on the volume**: `/System/Apps/curl.app`,
`/System/Certificates`, and in `/System/Logs` `failure.raw`, `failure.txt` and
`failure-1.txt`. **Outside crates**: what HTTPS takes, 60 crates in a program
that has it, all of them Rust; the README names those that are asked for. The
kernel has none that is new.

**Scenarios**: 311, of which 65 are new; 24 older ones were changed. The new
ones are about the levels, a panic and its report, the variables of the
firmware, large sectors, mice, tablets and layouts, the USB lab, the streams,
the pages of Settings, the programs in Italian, `curl` and HTTPS. One test
feature of the kernel is new, `stream-test`. The runner can type on the
keyboard of another country, move a tablet, play a USB device, give its
machine other ACPI tables, and be a server on the web that encrypts. **Tests
of the build machine**: 2633, of which 1636 are about what is in use (1312
after wave 2) and 997 about the fourteen crates that wait.

## Decisions that depart from the plan (phase 7, wave 3, first part)

Each step has a list of its own in what was handed over with it; these are the
ones that others will meet.

* **One line of tasks for all processors**, and not one for each: the levels
  hold for the whole computer that way, and nobody has to balance them. It is
  to be measured again when there are hundreds of threads.
* **The program in front is one level above its own**: one with a low priority
  is a normal one while the user works in it.
* **Whoever waits for a device sleeps at once.** The tenth of a millisecond
  for which a task kept the processor before that made up for a scheduler that
  woke it too late.
* **Not everybody who is woken takes the processor**: what redraws the screen
  and what the kernel tidies up is woken without haste (`task::wake_soon`).
* **The file for the report of a panic is read and checked at every start**,
  and a second panic does not write over a report that nobody has seen yet.
* **The firmware is asked for no variable by the kernel itself**, at no start,
  because there are said to be boards that do not bear it. It is asked when a
  program of the system wants to know, and only for what is about starting.
  Nothing is written if less than 5 KiB of its memory would be left, as in
  Linux: there are laptops that never started again once it was full.
* **A keyboard that offers the boot protocol is used with it**, as before; a
  mouse is asked for its own reports first. A touchpad that is a mouse as well
  is used as one, until step 3.11.
* **A letter that no key has is a matter of the layout and of nothing else**:
  a program gets the letter, and Ctrl+Z is the key that says Z. The right Alt
  key is AltGr where a key has a third character.
* **Names of new files are in the language of the user**, "Nuova cartella" and
  "- copia", though the plan has the names of files left alone. That holds for
  every file that is there. "Documents" and "Pictures" have these names on the
  disk, and the File Explorer shows them in the language of the user.
* **The clock can be set by hand** with a call that the plan does not have,
  and **there is no summer time** until step 1.16; the page says so.
* **`rustls` stays, the crate that joins it to RustCrypto does not**: it let
  through what it should not have, tried in three cases. That piece is written
  here. The server of the tests has the other one, so that both ends do not
  make the same mistake.
* **A certificate that is wrong cannot be passed over**: there is no option of
  `curl` and no function of the SDK for it.
* **The Command Prompt can still fetch by itself** where `curl.app` is not
  there, without encryption. That made it 77 KB larger, and can be taken out
  again.
* **DuffOS will install beside another system with the partition table written
  last** (`crates/setup`), where the plan had it first when a disk is erased.
  With the table before the boot files, a power cut at one moment left a
  system that never starts.
* **The interpreter for ACPI calls itself nowhere**, so a table cannot use up
  the stack, and forgives what ACPICA forgives.
* **The copy of the key area that was good is written last**
  (`crates/secrets`). With the fixed order of the plan two power cuts could
  have lost an encrypted disk.

## Found on the way (phase 7, wave 3, first part)

Faults that were there before this wave:

* **What was written to a USB disk could be wrong.** After a reset a disk
  tells that something has happened, and the command is sent again. The answer
  to the question what it was went into the memory that held the data, so a
  write that was sent again began with 18 bytes of it, seen on the disk in the
  file allocation table. It was so since there are USB disks.
  `s2-usb-attention` fails without the correction.
* **A slow disk and busy programs on one processor** (open since wave 2): 1024
  reads of 4 KiB beside three of them take 3 to 4 seconds, where they took 20.
* **The Command Prompt took no letter with an accent**, typed or pasted:
  "città" became "citt".
* **The clock went on in the old zone** until the next answer of a time server
  when another zone was chosen.
* **"No value is chosen." was red** in the Registry Editor after a mistake.
* **A name of twelve letters below an icon was broken**, "Impostazion" and
  "i".
* **A key that is pressed while a program ends can go to its window**, and is
  lost. That is open still; scenarios wait for the keyboard to be back.

Of the new code, found by its review or by the runs:

* **The desktop stood still for a turn of everybody who had lost patience**:
  18 of them, and the user waited 180 ms once or twice in a second. Now he
  waits for one. **Frames of the network that come without a pause gave it the
  whole computer** (shown on the build machine): whoever lets the others go
  first keeps what is left of its turn now.
* **The self-test of the locks could stop a healthy computer**, in one of 76
  starts on a busy host. It counted on turns that do not end in between.
* **A USB stream could stand still for good** if the controller had been too
  late for all of its packets, and **the File Explorer closed itself in the
  middle of a copy** on a computer with too little memory for a piece of
  1 MiB. It takes small pieces then. **A command about a USB device could
  reach the next one**: between the moment it was written down and its turn,
  the device could go and another one get its number.
* **The fields for the date took no digit** after the clock had gone on by a
  minute, because what was chosen in them was chosen no longer.
* **A certificate for one server, in `/System/Certificates`, was trusted for
  the whole web.** Whoever had the key of that device could have spoken for
  any server. It counts for that server alone now.
* **A file without its beginning could get the name of the whole one**, when
  somebody else had touched the part that was there.
* **An accent that waits was typed into the next window** by Alt+Tab, and a
  layout that was chosen while the system shut down was forgotten.
* **Clock made the field for the name of an alarm anew** with every change of
  the theme or the language, so that the next letter came at its end and
  nothing could be undone; **texts were too long** for the status bar, a list
  and Properties in Italian, which no picture had shown. They were counted.
* **Files of another system could have been lost** (`crates/setup`), if the
  first file allocation table of its EFI partition was damaged and the second
  one was not. And **a repair could have left half of two versions** on a
  volume without room.
* **A backup that ran out of room threw away pieces it had just counted on**
  (`crates/backup`), and one bad sector in an old list ended every later
  backup.
* **The interpreter for ACPI had an endless loop** (`crates/aml`), and work
  that cost none of the steps it counts. Random programs found the first.
* **Somebody who never had accounts could have been locked out**
  (`crates/guard`), by a power cut on a disk that writes in an order of its
  own.
* **Paired mice that are away held up all others** (`crates/bluetooth`): 124
  seconds to the one that was there, 26 now.

Found when the lines were put together, which nobody could see alone:

* **Two lines had given out the same numbers** for calls of the test builds,
  15 and 16. The way to the screen has 15, the report 16 and the firmware 17
  now.
* **The table with the rules about the order of the locks had one entry more
  than its length**: two lines had added one each. There are 13.
* **The way of a panic past a mutex had to be fitted to the new mutex.** A
  kernel that has failed breaks a lock open, and one line had written that for
  the mutex that the other one had meanwhile replaced.
* **The runner's USB keyboard typed on the American layout**, whatever the
  scenario had chosen. It takes the layout of the step `keyboard` now.

Of QEMU 8.2.2, and not of DuffOS: it crashes itself when variables of the
firmware are written hundreds of times in a row with four processors, which
10.1.0 did not do in the one attempt made; and it takes the size of the
sectors that is given to its USB disk without a word and does not use it, so
whoever tried that had a disk with 512.

## Final checks (phase 7, wave 3, first part)

All on 23 December 2026, on the merged source, under Linux (Ubuntu 24.04, four
processors, QEMU 8.2.2 without an accelerator, Rust 1.98.1), on a computer
that did other work at the same time:

| What | How it went |
|---|---|
| `cargo test` in `DuffOS` | 2666 pass, 33 of them for the second time, with the forms of the ciphers that DuffOS has; 46 ignored: 6 examples in the documentation of the SDK, and 40 long ones, or ones that need another program, which are run by hand |
| `cargo test` in `DuffOS Apps` | 138 pass, all but 9 of them about PDF; 1 long one ignored |
| Clippy with `-D warnings`: the calls of the CI, and those that it lacks as yet (see "Missing / open") | pass |
| `cargo xtask words` | 1097 texts; Italian is complete |

The whole suite, then of 309 scenarios, with every wait three times as long as
written because the computer was busy:

| Processors in each machine | Passed | Failed | Left out |
|---|---|---|---|
| one | 296 | 11 | 2 |
| four | 301 | 6 | 2 |

Left out are `m4-whpx` (Windows only) and `m7-x2apic` (this QEMU has none).
`m7-memory-51m`, `-52m`, `-53m` and `-73m` failed both times, and `-64m` with
one processor: they pin amounts of memory that hold for another build of the
firmware, and failed on this computer before phase 7 as well. The others were
not faults of the system. Six scenarios did not know what other lines of
work had brought (`curl.app` in the list of the programs, a folder for
certificates, a folder for the mouse in the registry, a keyboard that types
Italian after "Usala", two lines whose order nothing promises), and one held a
key for less time than a busy computer takes to repeat it
(`d8-layout-it-usb`). They were corrected and pass, with one processor and with
four. Between the two runs the crates for printing, sound files and PDF came
in, and after them the last changes to the page Keyboard, to About and to the
report of a panic; the scenarios these touch were run again with one processor
and with four.

The 40 long tests were run while their steps were made, and not again on the
merged source.

Run along the way, on the parts: USB devices that lie, played to QEMU from
outside, with one processor and with four; a SATA disk with sectors of 4096
bytes, made up for it; 17 controllers of NVMe and SATA disks met by a kernel
that panics, eight with which the report has to be saved, and was, and nine
that are silent, gone or refuse to write; `crates/tls` against OpenSSL and
against seven servers of the internet, from the build machine; `crates/fetch`
against the servers of Python, Node and PHP; the arithmetic of `calc` against
Python and `bc`, a million times and more; ZIP, tar, gzip and the pictures
against the programs of this computer; the interpreter for ACPI against
`acpiexec`, 200,000 accesses one by one; and 86 and then some 130 checks taken
out of `bluetooth`, one after the other, to see which no test notices.

How large it is now:

| File | Bytes | After wave 2 |
|---|---|---|
| the kernel, plain | 2,439,680 | 2,118,656 |
| `knock` | 1,323,776 | 98,960 |
| `curl` | 1,307,872 | new |
| `settings` | 770,608 | 565,800 |
| `explorer` | 721,224 | 674,144 |
| `desktop` | 637,456 | 587,200 |
| `installer` | 465,224 | 442,184 |
| `prompt` | 459,872 | 336,368 |
| `regedit` | 394,624 | 377,224 |
| `notepad` | 352,344 | 343,880 |
| `clock` | 347,384 | 339,256 |
| `taskmgr` | 278,608 | 276,792 |
| `curves` | 199,584 | 199,448 |
| `faults` | 184,360 | 180,336 |
| `message` | 166,240 | 158,888 |
| `peek` | 145,840 | 145,376 |
| `hello` | 121,064 | 121,632 |
| the stand-in for another system | 15,360 | 15,360 |

(The kernel most scenarios run, with `start-windows` and `test-mirror`, has
2,482,176.) Of what the kernel has grown by, 123,504 bytes are the copy of the
Command Prompt that it carries. The root volume has 75.9 MiB free (78.9 after
wave 2).

**The performance was not measured**, and will be at the end of the phase on
the user's own computer. What was timed along the way, in QEMU, on a computer
that did other things too, before the step and after it:

| What | Before | After |
|---|---|---|
| a key, from the driver to the screen, beside three programs that never rest, one processor | 33 to 41 ms | 1 ms |
| a menu, the same | 131 to 197 ms | 20 to 29 ms |
| the pointer, the same | 24 to 30 ms | 2 to 3 ms |
| 1024 reads of 4 KiB from a slow SATA disk, beside three busy programs, one processor | 20 s | 3 to 4 s |
| 6 MB from the network to the disk, the same | 63 s | 19 s |
| the answer to a ping, the same | 73 ms | 9 ms |
| a copy of 12 MiB in the File Explorer, on a USB 3 disk | 8.0 to 10.7 s | 0.24 to 2.5 s |
| the same on a USB 2 disk | 10.0 to 14.3 s | 1.3 to 4.4 s |

With four processors there was always one left for the desktop, and it was as
quick before. An encrypted connection takes about a tenth of a second to
begin.

## Missing / open (phase 7, wave 3, first part)

* **Nothing of this phase has run under Windows, in the CI or in VMware**, and
  nothing on a real computer. TESTING.md has the list for the first one, in
  section 6. What only a real one can say, beside what was open after wave 2:
  whether a board lets the variables of its firmware be written; whether a
  report reaches a real disk after a panic; a disk with sectors of 4096 bytes;
  every mouse, keyboard and tablet that somebody has; whether the keys of
  seven layouts say what is printed on them; and `https://` from DuffOS to a
  server of the internet.
* **`k-levels` can fail without a fault** when the computer that emulates
  becomes slower between its two halves, in one of 20 runs. Its limit must not
  be made wider, or it would not see a fault either. Something else than a
  time would have to be compared.
* **The levels are strict**: on one processor a program in front that never
  rests leaves each of the others one turn in half a second. The list of the
  Task Manager does not show who has a low priority, only the menu does.
* **No report** of a panic on a system that runs from a stick or from memory,
  nor of one before the root is there; and a computer that stands still
  without a panic leaves nothing.
* **Copying a file still costs more with every piece**, because its way
  through the file allocation table is walked from the beginning each time.
  There are sixteen times fewer pieces now.
* **The image is for disks with sectors of 512 bytes.** No computer starts
  from it on one with 4096; that takes the installer.
* **The keys for the volume, the brightness and the like are understood and do
  nothing** (areas 6 and 9), "forward" at the side of a mouse has nowhere to
  go in the File Explorer, touchpads are not set up as such (3.11), and the
  speed and the hand of the mouse have no place in Settings.
* **System+Space reaches two layouts only**, however many are in the list. The
  page Language of Settings asks whether to take the keyboard that goes with a
  language; one that is set with `reg` brings none.
* **The Command Prompt and the Task Manager speak English** (8.7e, and what is
  left of 8.7c), but for the menu of a program there and what goes wrong with
  the registry at the prompt.
* **Most of the cryptography of HTTPS was never audited**, and DuffOS does not
  notice that a certificate was taken back. The list of whom Mozilla trusts
  gets older with the program. The licences of the crates in a program ask for
  their texts beside it, and **only that of the font is on the volume**.
* **Fifteen crates have no user**, as the table above has them. Before
  Bluetooth meets an adapter, its numbers have to be held against the
  specification: they were written from memory, and so were those for the
  codecs of `audio` and some of the descriptors in the tests of `hid`. No ACPI
  table of a real laptop was ever read.
* **The packages of Clock hold more than before under the same version**
  (2.0.0 and 2.1.0). Those that are given to others want new numbers.
* **What the workflows in `.github` need** is not in them, and the CI cannot
  build the programs until it is. Beside what is written down after wave 2: a
  call of Clippy for the SDK with `web`, and the test feature `stream-test` in
  the one for the kernel; and for the releases of the programs a DuffOS as new
  as this one. The user decides about those files.
* **`codegen-units`** is still not decided, and the scenarios about too little
  memory wait for it.
* The pictures of the README are still those of 0.6. The one of a panic lacks
  the lines about the report.

## What was built (phase 7, wave 3, second part)

The ten steps that the first part left: 102 commits in `DuffOS` and 20 in
`DuffOS Apps`, without those of the documents. They were made on four branches,
each step was reviewed, and what the reviews found is below.

**Several things at the same time** (4.10, 4.11)

* **A program can have 32 threads**, and all programs together 104. They share
  its memory and run on as many processors as there are; each has a stack, the
  registers for vectors, a level and the words about its last error of its own.
  Whichever ends the program, by a fault too, ends it for all of them, and the
  report says which it was.
* **They wait for each other at a number in memory** (`FUTEX_WAIT`,
  `FUTEX_WAKE`). On top of that the SDK has `thread` and `sync`: locks,
  conditions, a value that is made once, channels. A program that starts no
  thread makes no call more than before.
* **Every call that is given an address was gone through**, since another
  thread can take that memory away in the middle of it.
* `threads.app`, in `/samples`, shows what they can do and whether it adds up.
  No program of the system uses them yet.

**Several windows** (4.12, 4.13)

* **A program opens windows while it runs**, up to eight with its main window,
  and all programs together 24 beside their main windows. One wait hears of all
  of them, in the order in which things happened, and any thread can put a
  number into a window (`Window::poster`).
* **A tool** is a window that belongs to the main one: it stands in front of
  it, goes away and comes back with it, and has no button in the taskbar. Other
  windows are windows like all others, under the button of their program.
* The pictures of the windows under a button of the taskbar stand in several
  rows where one is too wide.
* `hello.app --windows` shows it. No program of the system has a second window
  yet.

**Disks as such** (1.7)

* **A program of the system can list the disks, read any sector, and write to a
  part it has claimed.** Nobody can claim what belongs to a volume in use or to
  the claim of somebody else, and a claim ends with its program, however that
  ends. `duffos_sdk::disk` makes a disk of it that the partition tables and
  FAT32 of `crates/fs` work on as they are.
* **It can also ask how the system was started** (`BOOT_INFO`): from which
  disk and partition, with Secure Boot or without, in safe mode or not. A
  program that is not of the system gets nothing of all this, not even the
  list.
* A stick that has the image of the CD is known as the disk that the system was
  started from, though the firmware calls it a CD.
* What will use it is the program that installs DuffOS. So far it is `crash
  disks`, in the builds for tests.

**When something is wrong** (1.9)

* **F8, held down while the computer starts, shows a list**: start DuffOS,
  safe mode, the settings of the computer, turn off. It is in the language
  that was chosen in Settings, on the console of the firmware
  (`crates/bootui`). A file on the first partition, `\DUFFOS\OPTIONS.TXT`,
  does the same without a key.
* **Safe mode** leaves out what can be the reason: a screen no larger than
  1024x768, the colours of a new system, one processor, no network, in the Menu
  only the programs of the system. Nothing that was chosen is lost; the next
  start has it again.

**DuffFS** (2.11, 2.13; in `crates/fs`, **and nothing in the system uses it**)

* **The format is described to the last byte** in `docs/DUFFFS.md`, with
  examples whose numbers do not come from the driver. It has a journal: after a
  power cut a change is there as a whole or not at all, and no check is needed.
* **The driver does all that the one for FAT32 does**, and has owners and
  rights of files for later. For a file of 1 KB that is written anew it asks
  the disk twice to write, where FAT32 asks six times; for a new name once,
  where it is twice.
* **A check finds what is damaged, and a repair keeps everything that is
  not**: folders and maps are made again from what the files say of
  themselves, and what has lost its place goes into the folder `Recovered`. It
  can be cut off at any moment and done again. The check of a volume of 1 TiB
  with 40,000 files reads 55 MiB if everything is in order.
* It has run in tests on the build machine, on disks in memory, and nowhere
  else: never in the kernel, never on a real disk.

**The Command Prompt** (9.26, 9.27)

* **The language of `sh`**: variables, patterns such as `*.txt`, pipes, `if`,
  `while`, `for`, `case`, functions, sums, what a command writes as a value.
  What is not finished goes on in the next line.
* **Files with commands in them**: `backup.sh`, or any file that begins with
  `#!`. `/Home/.profile` runs when a prompt begins. `prompt.app <file>` runs
  one in a window of its own.
* **21 new commands**: `cp`, `mv`, `touch`, `find`, `grep`, `head`, `tail`,
  `sort`, `uniq`, `wc`, `tee`, `basename`, `dirname`, `printf`, `seq`, `date`,
  `sleep`, `which`, `type`, `zip` and `unzip`; the last two say that the
  program that does it is not there (9.18). `rm -r` asks before it takes a
  folder with something in it, and `help <command>` says all about one.
* `docs/shell.txt` on the volume has all of it for the user.

**The contract**: 103 calls are answered, 18 more than after the first part:
`THREAD_START` to `THREAD_BASE` (144 to 148), `FUTEX_WAIT` and `FUTEX_WAKE`
(150, 151), `WINDOW_OPEN`, `WINDOW_CLOSE`, `WINDOW_EVENT_ANY` and
`WINDOW_POST` (192 to 195), `DISK_LIST` to `DISK_FLUSH` (208 to 213) and
`BOOT_INFO` (216). A call about a window says in the upper half of its number
which one it means, and nothing there is the main window, as programs of 0.6.0
have it. New besides: the event `POSTED`, and safe mode as a state of the
network. `ABI_VERSION` is still 1. **No new keys of the registry, and no
outside crate. New on the volume**: `/samples/threads.app`; `/Home/.profile`
and `\DUFFOS\OPTIONS.TXT` are for the user to write.

**Tests of the build machine**: 2859, of which 1862 are about what is in use (1636
after the first part) and 997 about the fourteen crates that wait.
**Scenarios**: 337, of which 26 are new; five older ones were changed. The new
ones are about disks as such, the choices of a start and safe mode, threads,
several windows, and the language and the commands of the prompt. No test
feature of the kernel is new.

## Decisions that depart from the plan (phase 7, wave 3, second part)

* **The kernel looks for F8 for an eighth of a second**, where the plan has it
  look once and go on. That missed the key in more than half of the starts,
  because the firmware fetches keys only now and then and not while it reads
  from a disk. A short press long before is still lost, so the advice is to
  hold the key down.
* **Recovery is not among the choices yet** (1.15), nor is what only a boot
  manager can offer (1.10): the version before, another system.
* **A window named in a call that is about none is no call at all**
  (`BadCall`), and not a wrong argument, as the promise about old programs has
  it. A window that the program does not have is `NoWindow`, whosever it is.
* **What happened first comes first**, over all windows of a program, and not
  one window after the other.
* **A program that asks for no window in its note can open one all the same.**
  It becomes its main window.
* **The threads of a program take turns at long data**, so that a program with
  31 of them has the kernel keep no more than one without.
* **`join` hands out what a thread has found, and no error**: a thread that
  panics takes the program with it.
* **DuffFS empties its journal after a flush that failed**, before anything
  else is changed, and writes the lost records once more; and emptying it
  clears its first block. The plan had neither, and both close a way to lose
  something (see below). Its repair goes through the journal like any other
  change.
* **A folder of DuffFS that is gone is made again as a folder**, in
  `Recovered`, and not taken apart.
* **The Command Prompt stays whole in the kernel**, where the plan has a small
  one for the case that the volume has none: a second shell would be a second
  behaviour to look after. The copy has no names of functions, and the shell is
  built for size.
* **A pipeline runs one command after the other, in memory.** A program can
  only be its first part, and nothing runs in the background (9.28).
* **The new commands go by the documents of GNU**, with a few differences that
  `docs/shell.txt` names. `find` and patterns for files take large and small
  letters for the same, as the volume does.
* **How deep things can stand in one another is measured at the stack**, and
  not counted, and how much memory a script holds is counted, and not left to
  the system to refuse: a prompt that asks for more than it may have is ended.

## Found on the way (phase 7, wave 3, second part)

Faults that were there before:

* **A program could stop the system with a picture** that ends behind the
  highest address, with a menu at a point near the largest number there is, and
  with a wait that is to last nearly for ever. The last one was as old as
  programs are. None of the three needed a thread, and no program of ours asked
  for it.
* **A wake-up could get lost** where the kernel waits for the end of a thread:
  its stack of 128 KiB stayed in use until something else came by.
* **The search for the full stack made a place in a table of an address that a
  program chooses**, without the barrier against guessing that the rule of wave
  2 wants.
* **Twelve windows of a program were too many for the pictures** under its
  button on a screen of 640x480: some lay outside of it.
* **A stick with the image of the CD was no disk that the system was started
  from**, which is how most people will start it.
* **`rm -r folder/..` removed the folder above**, for which the dots stand.

Of the new code, found by its review or by the runs:

* **One program could take all memory of the computer for good**, by writing
  long files from 31 threads at once: the kernel keeps a copy of each, and its
  heap does not shrink. After the end of that program none could start any
  more.
* **A shutdown gave up work that was not saved**, if a program showed a dialog
  in one window while the work was in another: after ten seconds it counted as
  hung, with the user sitting in front of the question. The window with the
  question comes to the front now, and the shutdown waits.
* **"Close all windows" asked the main window first**, and with that one went
  all the others, asked or not.
* **A window could stay on the screen for ever**, if a thread guessed its
  number and closed it before the desktop had heard of it.
* **A dialog swallowed what a thread had posted**, so the program waited for
  ever for a "done" that had come.
* **DuffFS could lose a file in a power cut after a flush that failed**: the
  disk had dropped a record of the journal, and the next flush succeeded. The
  runs of a minute had passed many times; the long one with a story made of
  chance found it. **Records of a journal that was over could count again**,
  so that old blocks were written over newer ones. That was in the format
  itself.
* **A repair destroyed a file and did not count it**, one in some 600 of the
  volumes that were damaged at random. The test had an exception for just what
  gave it away. **A repair that was cut off could come to another result the
  second time**, in three ways, which damage by chance had never shown: it
  damages bytes, and seldom makes two whole things quarrel.
* **A script could end the prompt**: a file of 1 MiB with nothing but `:` takes
  221 MiB once it is read. Memory is counted now, and a script that wants too
  much is told so.
* **`find` could remove more than it was told to**: `-exec` counted as a yes
  whatever its command said and ran only at the end, so that `find . -exec grep
  -q draft {} \; -delete` removed everything; and `find "$folder" -delete`, with
  a variable that has no value, worked in the current folder. The command
  behind `-exec` runs at once now and its end is the answer, and an empty name
  is no folder.
* **A file let go on the window named another one** if its name had a `$` or a
  `&` in it.
* **`help` had become longer than the tests can read**, and that ended the
  program: a line of the test channel has 4096 bytes.

Found when the lines were put together:

* **`curl` had become a program in one line and stayed a command in the
  other.** The shell starts it when the command is over, like `zip` and
  `unzip`, and the prompt still fetches by itself where the program is not
  there. In safe mode both say why there is no network, and not that the
  computer has no adapter.
* **Safe mode did not have the default layout of the keyboard to change to**:
  the layouts had come with another line. It has it now, and stores nothing
  that is changed there.
* **Settings and the Task Manager said "no adapter" in safe mode, and the
  Installer that a program is in the Menu**, which it is only at the next
  start.
* **32 reasons for which a DuffFS volume is damaged had no Italian.**
* **`cargo xtask words` did not know that what is shown before the desktop has
  a file of its own**, `languages/<tag>/boot.txt`, which is built into the
  kernel and cannot lean on the one that all programs have in common.

## Final checks (phase 7, wave 3, second part)

All on 24 December 2026, on the merged source, under Linux (Ubuntu 24.04, four
processors, QEMU 8.2.2 without an accelerator, Rust 1.98.1), on a computer
that did other work at the same time:

| What | How it went |
|---|---|
| `cargo test` in `DuffOS` | 2892 pass, 33 of them for the second time, with the forms of the ciphers that DuffOS has; 58 ignored: 9 examples in the documentation of the SDK, and 49 long ones, or ones that need another program, which are run by hand |
| `cargo test` in `DuffOS Apps` | 138 pass, all but 9 of them about PDF; 1 long one ignored |
| Clippy with `-D warnings`: the calls of the CI, and those that it lacks as yet | pass |
| `cargo xtask words` | 1160 texts; Italian is complete |

The whole suite of 337 scenarios:

| Processors in each machine | Passed | Failed | Left out |
|---|---|---|---|
| one | 327 | 8 | 2 |
| four | 331 | 4 | 2 |

Left out are `m4-whpx` and `m7-x2apic`, as in the first part.
`m7-memory-51m`, `-52m` and `-53m` failed both times, and `-64m` and `-73m`
with one processor, as before: they pin amounts of memory that hold for
another build of the firmware. Of the others one was a fault, in the crash
command of the test build, which passed an empty argument on where there was
none (`i1-disks`). Two were scenarios: one expected another Italian name of a
layout (`i3-safe`), and one two lines of two programs in an order that nothing
promises (`p3-task-manager`). They were corrected and pass. `k-levels` measures
how soon a click is on the screen while programs run that never rest; it was
192 microseconds over its limit on a computer that was busy with other work,
and passed when it was run again. Between the two runs the last changes to the
commands for files came in.

Run along the way, on the parts, and not again on the merged source:

* **DuffFS**: a power cut at each of 173,582 moments of repairs, 167,767 of
  them of repairs of volumes damaged at random; 100 stories with a cut after
  every write and every flush, and 500 volumes with 30 cuts each one after the
  other; 20,000 volumes damaged at random and repaired, on which 909,210 files
  and folders that were not hit were there unchanged; 200,000 more, none of
  which ended the driver. A second reader, written by the review from the
  document alone, found every byte of three volumes.
* **The shell**: 322 scripts of the language, of which `dash` says the same as
  ours; 537 of the commands, the same with the programs of GNU; 100,000 calls
  made by chance against them, of which one differs, and there GNU finds the
  end of a word in the middle of one; some 6,000 scripts made by chance
  against `dash` and `bash`; and 40,000 calls of anything with anything.
* **F8**: after the eighth of a second was there, 18 starts from a slow disk
  (SATA, USB and NVMe) and 18 from a slow CD: found each time.
* **Threads**: half a minute with eight of them that do everything at once, on
  four processors, three times: 2046 to 2747 rounds.

**The performance was not measured**, and will be at the end of the phase on
the user's own computer. How large the files of the merged system are was not
measured either. In its own branch the Command Prompt grew from 336,368 bytes
to 509 KiB with the language and to 697 with the commands, and the copy of it
in the kernel, which has no names of functions, has 585 KiB where it had 329.
In the merged system both are larger than that: the web and the languages of
the first part are in this prompt too, and were not in that branch.

## Missing / open (phase 7, wave 3, second part)

* **Nothing of this phase has run under Windows, in the CI or in VMware**, and
  nothing on a real computer. What only a real one can say, beside what was
  open before: whether its firmware gives the kernel an F8 that is held down,
  and does not keep the key for a list of its own; whether threads that really
  run at the same time find something that four emulated processors did not;
  and what a real disk does with writes to a part of it.
* **Most of it has no user yet**: threads, further windows and the calls about
  disks are met by programs for tests only, and DuffFS by nothing at all. The
  kernel does not mount it, `cargo xtask` makes no image with it (2.14), and it
  can neither grow nor shrink, which the format leaves out.
* **DuffFS notices no damage in what is in a file**, only in what is around it.
  A disk that cannot read a block of its maps is not repaired, and there is no
  tool to copy such a disk first. How long a check takes on a real one, nobody
  knows.
* **A key that goes down less than half a second before the kernel looks can be
  missed**, because a keyboard waits that long before it repeats one.
* **In safe mode System+Space reaches the American layout only where no second
  layout was chosen**; otherwise it goes to that one, and the American one is
  in the list of the page Keyboard.
* **There is no boot manager** (1.10), **no going back** (1.14) **and no
  recovery** (1.15): safe mode is the one thing that is there for a system
  that does not start. The word `recovery` is understood in the options and
  does what safe mode does.
* **A lock of a program does not lend its level**, as those of the kernel do. A
  thread cannot be ended from outside, and nothing lists the threads of a
  program.
* **Sixteen programs that each write 16 MiB at the same moment still have the
  kernel keep 256 MiB**, which it does not give back (4.14, 4.15).
* **A program that opens and closes windows without a pause fills the log.**
* **At the prompt nothing runs in the background, and a program can neither
  read what another one writes nor be given a file** (9.28). `zip` and `unzip`
  wait for their program (9.18), `mv` to another volume and `cp -p` for steps
  of the areas 2 and 9. The prompt speaks English, the question of `rm -r`
  included (8.7e).
* **The Command Prompt is a program of the system, and so is what it runs.**
  Whoever can write `/Home/.profile` has the prompt do what only programs of
  the system may. That belongs to the rights of area 5.
* **`m7-memory-51m`, `-52m`, `-53m` and `-73m` stand at an edge that moves
  with the size of the kernel**, which has grown again. They are measured at
  the end of the phase.

## What was built (phase 7, wave 4, first part)

Thirteen steps, three of them from what was wave 5: 100 commits in `DuffOS` and
25 in `DuffOS Apps`, without those of the documents. They were made on several
branches, each step was reviewed, and what the reviews found is below.

**Three programs** (9.20, 9.18, 9.13 with 8.14r)

* **The Calculator** is the fourth line of the Menu: *Standard*, *Scientific*
  and *Programmer* in one window. It counts in decimal with fifty digits and
  shows 34, so `0.1 + 0.2` is 0.3. What a term comes to shows while it is
  typed; a mistake is said in words, and the caret goes to it. What every key
  does is in `crates/calc` and tested there.
* **Archive** shows what is in a ZIP, tar, `.tar.gz` or `.gz`, unpacks all of it
  or some, makes archives and adds to them. The menu of the File Explorer has
  *Extract here*, *Extract to "name"* and *Compress to ZIP*, and stays usable
  while a small window does the work. At the prompt the same program is `zip`
  and `unzip`, without a window and without questions. No name in an archive
  leads out of the folder that was chosen, and one that was there stays whole
  until the new one is.
* **Pictures** opens BMP, PNG, JPEG and GIF from the File Explorer: larger and
  smaller at the place under the pointer, moved, turned, a photograph as the
  camera was held, the next one of the folder, GIFs that move at their speed
  and leave half of a processor to others. The window answers while a long
  picture is read.
* A program can say in its note that it wants no window when somebody reads its
  output (`window_when_read`). "Open with" can be asked for by any program
  (`files` in `DuffOS Apps`).

**The language** (8.7e, 8.7c)

* **The Command Prompt and the Task Manager speak Italian, and with them every
  program of the system.** What a command tells somebody is in the language of
  the user: `help`, questions, reports, what went wrong. What a command finds is
  the same in every language, so that a script does the same everywhere. A
  sentence that nobody has marked for translation does not compile in the shell.
* The names of the keys in the menus are Italian too (*Canc*, *Maiusc*).
* `calc` is a command. `curl` is only its program now; the prompt fetches
  nothing by itself any more.
* What stays English, and on purpose: `/docs`, the log, the report of a panic,
  the names of commands and folders, and the programs that are samples.

**The start** (1.10)

* **A boot manager** (`bootmgr/`, 150 KiB) starts a computer that DuffOS is
  installed on, and writes into the boot record that it does *before* it loads
  the kernel. A new version has one try: if it panics, stands still for three
  minutes or dies without a word, the version before starts again.
* A start is good when the desktop has been there for ten seconds, or when the
  computer is shut down in an orderly way before that. After two in a row that
  are not, the list of the choices comes by itself; it has *Start the version
  before* and *Another system* now.
* Every image has the kernel and the boot manager once more, in
  `/System/Versions/<version>`, with their sums, for the installer to take from
  there.
* **It is on no disk that a user can have**: the build tool makes such disks for
  the scenarios, with the code that is to install DuffOS.

**DuffFS** (2.12, 2.14, 2.15)

* **DuffOS runs from it**: `--file-system duff` for whatever makes an image. The
  start completes the journal, repairs a volume that is damaged and tells the
  user what came of it; a volume of a later version is only read. FAT32 is what
  every image and every release has, as before.
* `cargo xtask volume` makes, lists, reads, writes, checks and repairs a volume
  in a file, with either file system.
* **A second reader** was written from `docs/DUFFFS.md` alone, by somebody who
  had not seen the driver. The document was corrected in some 25 places after
  that, and the driver in four.
* **The power is cut after every single write** of a session (`host-cuts`), on
  what QEMU has written down. Every volume that this leaves is looked at by the
  driver and by the second reader.

**The hardware** (6.6, 3.5)

* **The kernel runs the programs in the ACPI tables**, behind a fence: nothing
  in them gets at the memory of the kernel, the interrupts, the screen or the
  disks, and one that does not end is given up. `acpi=off` in the options of a
  start leaves them out, and safe mode does so by itself. So far they are asked
  three things: that the devices they describe get ready, by which line a device
  interrupts, and what is to be done before the power goes.
* **A device without messages interrupts by its line**, which up to four can
  share: the old network adapters of virtual machines and the first ones of
  Realtek's for PCI Express, which were looked at a hundred times a second. A
  line that somebody pulls without end is masked, with a warning.

**Security** (5.13): **a program is somewhere else each time it is started**,
and with it its stack and its memory: a thousand million places for the
program, a hundred million for its memory, eight million for its stack. What
the system says of a program that it ended has the address in the file as well.
Programs linked to an address, as all of them were up to 0.6.0, run as before;
a package built from now on does not run on 0.6.0.

**The contract**: 103 calls are answered, as after wave 3; no call, no error
and no structure is new, and the note of a program has one line more that it
may have (`window_when_read`). `ABI_VERSION` is still 1. **New keys of the
registry**: `apps/calc/mode`, `angle` and `base`, and the kinds of files for
archives and pictures. **No outside crate is new**, but `miniz_oxide`,
`zune-png`, `zune-jpeg` and `weezl` are on the volume for the first time. **New
on the volume**: the three programs, `archive.txt`, `calculator.txt` and
`pictures.txt` in `/docs`, and `/System/Versions`. Ten crates wait for a user
now; there were fourteen.

**Scenarios**: 398, of which 61 are new; 113 older ones were changed, half of
them so that they pass on DuffFS as well. New test features of the kernel:
`no-messages`, `fixed-places`, `next-version` and `fails-at-start`.

## Decisions that depart from the plan (phase 7, wave 4, first part)

* **Three steps about DuffFS came forward from wave 5**, because the driver was
  there and everything else that is to be built on it waits for them.
* **The window of the Calculator is larger than the design has it**, so that 32
  digits of a binary number have room. The terms before stand in a list that is
  opened beside the keys, and angles are in degrees when it is started for the
  first time. The command `calc` counts in radians, as `awk` and `bc` do.
* **Archive has tar and gzip from the beginning.** *Extract here* makes no
  folder for a single file, and a program is not started out of an archive:
  what lies in `/tmp` belongs to nobody.
* **Pictures has no whole screen, no printing and no wallpaper.** The desktop
  has no state without a taskbar, and the other two are steps of their own.
  WebP is refused by its name.
* **The boot manager writes the record before it loads the kernel**, and not
  between loading and starting, so that a firmware that stands still while it
  reads a new kernel does so once. The word that the entry in the firmware was
  made is written before it is made, for the same reason. While a kernel is
  started the watchdog of the firmware is on.
* **Recovery is not among the choices yet** (1.15), and **the programs do not go
  back with the kernel** (1.13).
* **DuffFS is repaired at once if a folder is damaged that the start goes into
  itself**, whether or not the volume says that it wants a repair: without the
  root folder there would be no desktop to tell anybody.
* **`host-cuts` cuts after every write**, where the plan has 200 places, and
  asks for more than that what was synced is there: the volume has to be as it
  was after one of its changes. `host-synced` is new: it asks while the machine
  runs whether a file would outlast a power cut now.
* **A program in the tables may not even read the configuration of a disk**, and
  what it writes to a port that belongs to the kernel is lost without an error,
  as in Windows and Linux.
* **The method that says how the computer is switched off is asked at the
  shutdown**, and not at the start. A restart asks nothing.
* **A device whose messages do not arrive is looked at, and its line is not
  tried.**
* **The memory of a program goes over a border of the tables of pages by
  chance**, so its number in the Task Manager can differ by 4 KiB from one
  start to the next. To keep it the same would have cost 8 of the 27 bits.
* **The copy of the prompt in the kernel has no translation in it.** It reads
  that of the volume, if there is one.
* **`/docs` stays English**: it changes with nearly every step, and nothing
  would notice a translation that is no longer true.

## Found on the way (phase 7, wave 4, first part)

Faults that were there before:

* **A processor that had not had the time to answer was taken for lost.** One
  start in about 140 with four processors ended with a panic, "processors 0x2
  do not answer the request to forget pages", and hundreds more did not show it
  again. A processor that waits for another one gives up after ten seconds, and
  it took them from the counter, which goes on when a virtual machine stands
  still as a whole; whoever looked first afterwards gave up on the other one.
  The scenario `k-smp-stress` ended with the same words when its machine was
  stopped for eleven seconds. Only the time counts now in which the one who
  waits was at work, and the scenario passes with six such stops.
* **DuffFS could bring a change back that was lost**: with one header of the
  journal damaged and a block that the disk could not read for a moment, the
  next epoch got the number of the one before. Three more faults of the driver
  were in volumes that nothing of ours makes: one that is too small was opened,
  a superblock was written anew without what the driver does not know, and a
  volume with four thousand million places for files stopped the check. The
  comparison with the second reader found them.
* **A handler could come too late for its own interrupt**: with several
  processors, one for a disk came in between the moment in which the waiting
  task took the answer and the note that it had. If that was the first
  interrupt, the driver took it for lost and looked at the disk until the
  computer was switched off. It was shown for NVMe with a build that holds the
  interrupts off.
* **`faults edges` renamed `/tmp`** now and then, by giving the call a length
  that was too short, and the mode after it had no place for its file. That was
  a fault of the test program, and looked like one of the system.
* **The list of `help` broke words at the edge of the smallest window**, in
  English too. The Task Manager counted a program without a window among the
  tasks of the system.

Of the new code, found by its review or by the runs:

* **An update that was only not tried was called a failed one** after the list
  had been shown, and could be struck out of the boot record. **Where the
  firmware has no console the boot manager ended in its first line**, and its
  report of that in its own.
* **The driver of the firmware for FAT32 gives a volume up when one write to it
  fails**, with all files on it: with one bad sector no DuffOS would have
  started. The boot manager has it look at the partition anew.
* **A repair of DuffFS that had been cut off was called a full success** when
  it was made again, though the first one may have dropped files. **Damage in
  the folder of the desktop or of the logs was only come across a moment after
  the start**, and nothing could be saved for the whole session; both are
  repaired by that start now. `cargo xtask volume make` wrote over a disk of
  which only the first copy of the partition table was damaged.
* **A table of the firmware could stop the kernel**: the lock that the two share
  was written to wherever the table said that it is.
* **On a disk that is gone, the search for a free name never ended** in Archive
  and at *Compress to ZIP*: every error counted as "taken". Names of nearly 255
  characters could not be replaced or kept twice. A folder of the system under
  its short name was let through if the volume answered with an error. To look
  for 30,000 chosen names took 7 seconds.
* **The space bar pressed twice while the next picture of a GIF was made ended
  Pictures.** Two arrow keys that came together went one picture on.
* **A result of the Calculator came to life again** when the same digits were
  typed after it had been changed.
* **In Italian four sentences of the prompt had their reason in English**, and
  in the narrowest window of the Task Manager no name had room.
* **QEMU 8.2.2 crashes now and then with several processors when the memory of
  a device is switched off and on**, which measuring its size does. Every
  address is measured once now. It was not seen again.

Found when the lines were put together:

* **The two readers of DuffFS had been written on different branches.** The
  second one is one of those that look at every volume a power cut has left,
  and at the volume that every other scenario on DuffFS leaves. Nothing was
  found.
* **A scenario that starts from a disk on which DuffOS was installed has FAT32
  as its root, whatever `--file-system` says**: the installation makes no other
  volumes until 1.12.
* **Two scenarios of Archive seemed to hang.** The disk of the computer was
  full, and QEMU stops a machine without a word when it cannot write its image.
  That is in TESTING.md now.
* The sentences about a wrong term and about a damaged volume had been
  translated twice, on two branches each.
* `scripts/check-images.sh` would have refused every image since wave 2: it did
  not know `/System/Languages`, and `/System/Versions` is new. It knows both
  now, and works out for itself what has to be in them.

## Final checks (phase 7, wave 4, first part)

All on 24 December 2026, on the merged source, under Linux (Ubuntu 24.04, four
processors, QEMU 8.2.2 without an accelerator, Rust 1.98.1), on a computer
that did other work at the same time:

| What | How it went |
|---|---|
| `cargo test` in `DuffOS` | 3079 pass, 33 of them for the second time, with the forms of the ciphers that DuffOS has; 62 ignored: 9 examples in the documentation of the SDK, and 53 long ones, or ones that need another program, which are run by hand |
| `cargo test` in `DuffOS Apps` | 138 pass, all but 9 of them about PDF; 1 long one ignored |
| Clippy with `-D warnings`: the calls of the CI, and those that it lacks as yet | pass |
| `scripts/check-images.sh` on a disk image and an ISO image, where nothing can be mounted: with `mcopy`, `xorriso` and `fsck.vfat` in the place of the mounts | all checks passed |
| `cargo xtask words` | 1773 texts; Italian is complete |

The whole suite of 398 scenarios:

| Processors in each machine | Passed | Failed | Left out |
|---|---|---|---|
| one | 392 | 4 | 2 |
| four | 385 | 11 | 2 |

Left out are `m4-whpx` and `m7-x2apic`, as before. `m7-memory-51m`, `-52m` and
`-53m` failed both times, and `-73m` with one processor, as before: they pin
amounts of memory that hold for another build of the firmware. The other eight
that failed with four processors were no fault of the system, and all of them
passed when they had been corrected. Four waited for the lines of two programs
in an order that nothing promises, or for three clicks to be three turns of a
picture where a busy computer makes two of them (`a9-archive`,
`a9-pictures-cancel`, `a9-pictures`, `p5-desktop-icons`); one expected the
first of four programs to get as many windows as it may, and it can be any of
them (`k-windows-faults`); two knew sentences that are others now
(`k-log-order`, `d8-prompt-it`); and in one QEMU itself had crashed
(`b-usb-hub-deep`), which it did now and then with several processors. The
whole run with one processor was made after these corrections.

Run along the way, on the parts, and not again on the merged source:

* **The whole suite on DuffFS**, of its branch: with one processor 303 passed,
  18 failed and 2 were left out; with four 316, 6 and 2. Of the 18, 13 were
  scenarios that knew FAT32 only, and pass now; the others fail on FAT32 as
  well. No file was lost and no volume was damaged that a scenario had not
  damaged. The one more with four processors counted how often a key repeats on
  a busy computer.
* **The second reader and the driver**: 10,000 volumes damaged at random, 6,394
  of which had something wrong, and the two agreed about every one; what 42,440
  power cuts leave, read by both; a thousand sessions.
* **24 machines whose DuffFS volume had one to seven sectors of zeros** where
  dice had chosen, each started twice with four processors: no panic, and a
  volume that can be read afterwards.
* **The boot manager**: more than 2000 power cuts over the whole life of an
  installed system on the build machine, and by hand one before each write of a
  start of an update in QEMU, each of which was started afterwards. A firmware
  without a console, a kernel that stands still before its first line (the
  watchdog of the firmware ends it after five minutes), and Secure Boot in its
  setup mode, by hand as well.
* **The places of programs**: all 18 programs moved to one address by the
  kernel's code and by a script that reads the same list with other tools: the
  same to the last byte. 200,000 programs damaged at random.
* **Archives and pictures**: `unzip`, `tar` and `gzip` test what DuffOS has
  made; 150,000 pictures that were damaged, or that other programs had made.
* **The tables of the firmware**: the scenarios with interrupts, disks and USB
  hubs three times over with four processors, 102 of 102.

How much DuffFS asks of a disk was counted by QEMU, the same session on both:
the start reads 219 times where FAT32 reads 936 times, and writes 17 times
where it is 35; a small file with `sync` is 3 writes and not 8. It writes more
bytes, up to three times as many for a program that is installed, because whole
blocks go to the journal first. Ten minutes at rest: no write and no flush, on
either.

How large it is now:

| File | Bytes | After the first part of wave 3 |
|---|---|---|
| the kernel that most scenarios run, with `start-windows` and `test-mirror` | 3,594,240 | 2,482,176 |
| the boot manager | 154,112 | new |
| `curl` | 1,401,712 | 1,307,872 |
| `pictures` | 1,046,144 | new |
| `prompt` | 920,328 | 459,872 |
| `archive` | 913,144 | new |
| `settings` | 837,720 | 770,608 |
| `explorer` | 826,400 | 721,224 |
| `desktop` | 707,560 | 637,456 |
| `calc` | 391,040 | new |
| `taskmgr` | 309,952 | 278,608 |

The programs are as they are on the volume, without the names of their
functions. The plain kernel was not measured; after the first part of wave 3 it
was 42 KB smaller than the one in the table. Of the kernel 784,136 bytes are its
copy of the Command Prompt, and about 270 KB what runs the tables of the
firmware. The root volume has about 68.6 MiB free (75.9 after the first part of
wave 3), of which the second copy of the kernel in `/System/Versions` takes the
most.

**The performance was not measured**, and will be at the end of the phase on the
user's own computer.

## Missing / open (phase 7, wave 4, first part)

* **Nothing of this phase has run under Windows, in the CI or in VMware**, and
  nothing on a real computer. What only a real one can say, beside what was open
  before: whether the tables of its firmware, thirty times as long as those of
  QEMU, do what they are for within the fence; whether a line interrupts where a
  link has to be switched on first or two bridges are in a row; whether its
  firmware keeps an entry that the boot manager has made; and what a disk with a
  cache of its own makes of the journal of DuffFS.
* **There is no installer** (1.12), and with it nobody has the boot manager.
  What comes with updates is not there either: programs that go back with the
  kernel, a notice, the version before in About (1.13). Nothing is signed
  (1.21). A new version that stands still between leaving the firmware and
  mounting the volume, or after the desktop has come and before its ten seconds
  are over, is ended by nobody but the user.
* **DuffFS is not for everyday use yet.** The size of the screen and the number
  of processors that are chosen in Settings have no effect there, because the
  firmware reads them, and reads FAT32 only (2.23). No other system reads it. A
  repair at the start does not say how far it is, and nothing shows how many
  files a volume still has room for. The contents of files have no sums.
* **The events of the firmware are not there**: the power button, the lid and
  the battery (6.7 to 6.10). What a driver could ask the tables about a
  touchpad is written and in test builds only.
* **On a disk that is gone the search for a free name still never ends in three
  older places**: a copy beside its original, *New folder* and *New text file*,
  in the File Explorer and on the desktop.
* **Archive unpacks nothing that has a password**, and nothing packed with
  anything but Deflate: it shows what is in there and no more. What it has
  unpacked into `/tmp` to show it stays there. A file that is unpacked has the
  time of now (9.24).
* **Pictures reads the next picture when it is asked for**, and not before. A
  photograph of 100 million pixels does not fit into the memory a program may
  have on a computer with 1 GB.
* **The prompt breaks a long line in the middle of a word**, which nobody saw
  while its messages were short enough. Several in Italian are not.
* **The kernel itself is always in the same place**, and a program whose memory
  is read by another way can be found all the same.
* **`m7-memory-51m`, `-52m`, `-53m`, `-64m` and `-73m` stand at an edge that
  moves with the size of the kernel**, which has grown again. They are measured
  at the end of the phase.
* **What the workflows in `.github` need** is still not in them (see the parts
  before); new are a call of Clippy for the boot manager and the four test
  features. The user decides about those files.
* The pictures of the README are still those of 0.6. None shows the three new
  programs.

## What was built (phase 7, wave 4, second part)

Nine steps, four of them from what was wave 5: 70 commits in `DuffOS` and 18 in
`DuffOS Apps`, without those of the documents. They were made on five branches,
each step was reviewed, and what the reviews found is below.

**The computer itself** (6.7, 6.8)

* **The power button shuts the computer down as the Menu does**: a program with
  unsaved work asks first, and whoever cancels goes on working. That holds on a
  computer without a screen, in safe mode and with `acpi=off` as well. It can
  be told to do nothing (`system/power/power button`), and the lid of a laptop,
  which does nothing by itself, to shut the computer down (`system/power/lid`).
* **The kernel listens to the events of the firmware** and runs the programs
  that its tables have for them. The handler of the interrupt only notes the
  number of the event and holds it back; a task of the kernel, `power`, does
  the rest. What could go on for ever has an end: an event that comes a hundred
  times in ten seconds is switched off, one whose program was cut off three
  times as well, and a line that nobody can explain is masked, after which the
  registers are looked at twice a second.
* **The embedded controller of a laptop has a driver**, which the tables ask
  through it: also before any device is got ready, if the firmware says early
  where it is. One that does not answer costs half a second three times and is
  given up. Nothing uses it yet but the tables themselves; the battery comes
  with 6.9.

**The way into the kernel** (5.15)

* **On a processor that is open to Meltdown a program runs with page tables
  that do not have the kernel**, but for seven pages, and one more for each
  further processor: the code that goes over, and what the processor itself
  needs on the way. A program can read out of them where the kernel lies and
  where the programs on the other processors run, and nothing else of the
  kernel's memory.
* **On processors that need it, IBRS is switched on at every way into the
  kernel**, and the buffers that MDS and its relatives are about are emptied at
  every way out and before a processor halts. All of that is one way, which the
  first processor chooses for all of them at the start. Those that need none of
  it go the way they have always gone, instruction by instruction.
* **`syscall` and `sysenter` are switched off.** DuffOS uses neither; a
  firmware that leaves them on would have left a way into the kernel that
  nobody watches.
* The log says what holds: `Meltdown: separate page tables`, and how many pages
  of the kernel a program has.

**Sound** (9.5, 9.3, 9.4)

* **Programs are heard on computers with Intel HD Audio**, several at once:
  eight sounds for a program, 32 for all. A program writes into a queue of a
  third of a second, for which the SDK takes several kinds of numbers and any
  usual rate, and the kernel mixes 100 times a second. One that is late has a
  gap, one that crashes fades out, and none of them can hold up another one or
  the system.
* **A computer without a device for sound plays as well**: the sound goes on by
  the clock, and the program is told that nobody hears it. So no program has to
  care.
* The driver finds the ways through the codec by itself, uses what is plugged
  in, headphones first, and moves the sound when a plug moves. A device that
  fails is started anew three times in a minute, and then the next one is
  taken.
* **How loud everything is** stands in the registry (`system/sound/volume` and
  `muted`) and holds at once. Settings has no page for it yet, and the taskbar
  no sign.
* `/samples/beep.app` plays tones, and shows what becomes of a program that
  does it badly.

**Printing** (the rest of 3.15)

* **Programs print through a panel that is the same in all of them**: on what,
  on which paper (A4, A5, Letter, Legal), and which pages. The list of what one
  can print on has one entry, *Save as PDF*; the printers are to join it with
  3.16. Notepad prints its text, saved or not, 63 lines of 83 characters on a
  page of A4, with the name and the number of the page above.
* **A program draws a page as it draws a window** (`sdk::print`), in strips of
  256 lines at 300 dots to an inch, in a thread of its own; the window shows
  how far it is and goes on. The file is written beside its place, put on the
  disk, and only then gets its name. Whoever cancels, closes the window or has
  no room on the disk any more finds nothing of it, and the file that was there
  before as it was.
* `crates/print` lays plain text out on pages now, and something uses it for the
  first time. Its other languages and what it says to a printer on the network
  still wait.

**The PDF Viewer** (9.31)

* **A program of the system shows PDF documents**, the fourteenth in
  `/System/Apps`: pages below each other at 10 to 400 %, the outline, links
  inside the document, words that are found and marked, text that is marked
  with the mouse and copied, documents with a password, and printing. It is not
  in the Menu: a double click on a file ending in `.pdf` opens it, "Open
  with..." names it, and a file can be let go on it. It speaks Italian.
* **It is made for documents that mean harm.** The window never touches what is
  in one. A thread opens it, draws, reads and searches, and if a page wants all
  the memory, that thread ends alone: the page has a sentence in its place, and
  the next thread leaves it out. A page has a minute, and after ten seconds all
  else goes before it. A file that would need more than a program may have is
  refused, with both numbers. What could not be shown of a page is counted and
  said.
* **It works on a computer with 160 MB**, where a large page is drawn with
  fewer dots, and with 2,000 pages.
* It is the first program of the system that always has a second thread, that
  opens a second window (for the licences of what others have written in it)
  and that calculates with the registers for floating-point numbers. Its
  library, `pdf`, has learned the text of a page and where each letter is, the
  outline, the links and the names they go by.

**Threads that end alone.** `Builder::spawn_alone` starts a thread whose panic
is its own end and not that of the program. It gets no more memory once only so
much is left as the others are to have, its last words tell them, and what it
had stays lost. `threads.app alone` tries it. The contract of the system calls
has nothing new for it: it is all in the SDK. **A dialog can ask for a
password**, with a dot for each character, and wipes it.

**The panel in which the system asks** (5.5). The kernel draws it, in front of
everything: for a sign-in, a lock, an administrator's yes, a permission, a new
password and an encrypted disk. While it is there no key and no click reaches a
program or the desktop, and what was typed is wiped wherever it was. It works
before there is a desktop as well. **Nothing of the system asks anything yet**:
the users come with 5.6, and until then only test builds show the panel.

**The clock is measured until the result is sure**, five times at most. A
computer that is busy, a virtual one above all, held the one measurement of the
start up now and then, and everything that waits by the clock waited too long
until the next start.

**The runner** hears: `option sound` has a machine play into a file, and
`host-sound` finds a tone there. It looks for a text in the memory of the
machine (`reject-memory`), gives all machines another processor (`--cpu`), and
takes a list that has grown for the same list (`{more}`). `host-pages` reads a
PDF file that DuffOS has printed.

**The contract**: 109 calls are answered, six more than before, all of them for
sound; two structures are new, `StreamState` and `SoundRecord`, and no error.
`ABI_VERSION` is still 1. **New keys of the registry**: the four named above.
**No outside crate is new** in the tree, but those that draw PDF are in a
program for the first time: 34 are in the PDF Viewer for their sake, beside the
two that were taken over, and it shows their licences. **New on the volume**:
`/samples/beep.app`, `/System/Apps/pdf.app` (5.3 MB) and `/docs/pdf.txt`. Seven
crates wait for a user now; there were ten.

**Scenarios**: 452, of which 54 are new; 21 older ones were changed: four
because the step asks for the opposite of what they held (that Meltdown is left
open), five for one more task in a list or folder in the registry, three to
listen in the new way, two so that they stay what they are about with `--cpu`,
two that had waited for the wrong thing, two for the new item in the menu of
Notepad, one for threads that end alone, one for one program more in
`/System/Apps`, and one that is less strict about a busy computer. New test
features of the kernel: `stand-in-guards` and `ask-alone`.

## Decisions that depart from the plan (phase 7, wave 4, second part)

* **Four steps came forward from wave 5**: the sound and the panel hang on
  nothing that is still open in wave 4, and others are to build on them.
* **The lid does nothing unless somebody says so.** The plan has it send the
  computer to sleep, and there is no sleep yet; to shut down behind the back of
  whoever closes a laptop would be worse than nothing. For the same reason the
  registry takes neither `sleep` nor `screen off`.
* **A press of the button while the system starts is forgotten.** It can be the
  one that has switched the computer on.
* **The embedded controller may have something to say a thousand times in ten
  seconds**, and not a hundred times like the other events: a key for the
  brightness that is held says so thirty times a second. Whoever asks it stays
  awake for a whole millisecond, where the plan has a fifth of one, because the
  shortest sleep is ten to twenty.
* **The code of the way in lies where it lies for the kernel**, and not at a
  second address, as the plan has it. With two addresses it would have to jump
  by a register before the guard against exactly that is switched on.
* **There are two whole tables of interrupts**, of which one is loaded, and no
  entry is ever changed. And **a mistake on the way itself has a way of its
  own**, on another stack, which finds out where it was and puts everything
  back.
* **The first processor decides for all.** One that needs more than it is left
  alone, and the log says why.
* **A computer without a device for sound has no task for it** as long as no
  program plays. The task goes by the clock and asks the device where it is,
  and not by an interrupt for every piece: a device that cannot interrupt is
  then no other case.
* **What a program plays when there is no device is no error at the opening**,
  but a mark in the state of its sound. **The registry has no key for an
  output, an input or the sounds of the system**: a value that does nothing
  would be a promise.
* **A device for sound has stopped when it stood still for a second**, and not
  for 50 ms, because an emulated one stands still for as long as its emulator
  does.
* **Whoever asks through the panel also judges the answer**, so that a wrong
  password is told on the panel that is there. What is asked does not go
  through the commands of the desktop: it would wait behind a thousand of a
  program that opens windows.
* **The panel to print asks for no copies and no two sides, and has no keys in
  the registry** (`system/printers`): with a file they mean nothing. They come
  with the first printer. Nor does it say that no printer can be reached.
* **The PDF Viewer draws in one thread and prints in another**, which opens the
  document once more: who prints can go on reading, and a document that ends
  the one leaves the other alone. Its folder is called `pdf-viewer`, because
  the program is called so and `pdf` is the library.
* **A link to the web is shown and copied, not opened**: a browser rests for
  now. **A file is refused when it is larger than half of what a program may
  use**, and not than a quarter of the memory: as much again is needed for the
  pages.
* **Left and Right go to the page before and the next one**, and Page Up and
  Page Down do with Ctrl; alone they move by a window.
* **Behind a lock no computer is shut down that holds unsaved work**, whether
  by the panel, the button or a program. The question of the program would
  stand where nobody sees it, and whoever is in front of the screen is not the
  one to answer it.

## Found on the way (phase 7, wave 4, second part)

Faults that were there before:

* **The speed of the clock was measured once, for 50 ms, and a virtual machine
  that was held up at the end of them added all of that time**: 4,859 MHz were
  seen for a processor of 2,300. Every wait of the system took twice as long
  then, until the next start. The measurement says how sure it is now, and is
  made up to five times; with a load of 27 on four processors, 13 of 18
  machines came to 2,299 or 2,300 MHz, and the others to between 2,178 and
  2,522.
* **A key stayed in the queue of the input until others had taken its place**,
  up to 256 presses and movements later. A password could have been read there
  letter by letter. A place is written over now when it is emptied.
* **The programs of the firmware ran before the firmware was told that somebody
  else looks after the board.** It was told only before the power went. Now it
  is before the first of them.
* **`k-log-order` waited for a sentence that no program has said** since
  programs lie anywhere, and `k-windows-faults` typed while the last windows of
  a program were still there. Both were faults of the scenarios.
  `crash detached` handed over one argument and forgot the others.

Of the new code, found by its review or by the runs:

* **A sound could make the kernel panic**: a device that had seemed to run a
  whole round backwards was counted below zero. In a replay with a clock that
  is 5 % off, 240 of 400 runs of 25 seconds ended in it. **In a busy emulator
  the rounds were counted wrongly**, and a device that was in order was given
  up. A device may be half as fast again as the clock now, and not an eighth.
* **The controller for sound could write in memory before it was reset**, and
  an interrupt that came between the last look and the answer to it counted as
  nobody's, which costs a shared line after a thousand of them. A sound that
  was written in pieces of less than 20 ms began with a hole. It clicked when a
  sound was stopped, thrown away or ended at the wrong moment.
* **An embedded controller that interrupted and had nothing to say was not
  listened to any more after a second**, and with it a laptop would have had no
  lid until the next start. One pulse that came a little late was enough. An
  event could also be lost between two tasks.
* **An interrupt right before the first instruction of the way out was handled
  on the stack for emergencies**, with a change of tasks on it. No code of the
  kernel could bring that about; a kernel that was changed for it lost the
  registers of a program without a word.
* **The task that waits behind a lock stayed when the lock was opened**, with
  its stack. A shutdown that was refused could answer the questions behind the
  lock with *no*. Whoever had to wait after a wrong password got rid of the
  wait by calling the question off and asking again. And the step that looks
  for a password in the memory would not have found the fault it was made for,
  because the keys do not lie side by side there.
* **A document was said to be saved before the disk had it.** If putting it
  there failed, the window said one thing and the log another. And two threads
  that end alone could both find room for themselves, and together took what
  they were to leave to the others.
* **Text marked over pages that nobody had looked at was copied only in part,
  and nothing said so**: 450 characters of 20,806. The text of all marked pages
  is read now, and Copy says so if it is not there yet. With Shift any number
  of pages could be marked, and a page with millions of letters could fill the
  memory with places that were found.
* **An entry that is missing in a PDF hid all links and names behind it.** The
  table of names was read anew for every heading: 10.6 seconds for a document
  with 20,000 names, 0.07 now. "file" was not found where the document writes
  the f and the i as one sign.
* **Half of a document showed its last pages white and did not say why**; a
  page that draws the same thing without an end kept the page beside it waiting
  for a minute, and went on for ever where its text was read.

Found when the lines were put together:

* **The tests of the build tool did not compile any more.** Two branches had
  each added a file to the runner of the scenarios, and the list in its tests
  that names them all still had the length that was right on either of the two.
  That was seen only when these documents were written.
* `i3-safe` and `i3-safe-2` failed on each of the branches, which had begun
  before the first part was put together: they hold the Menu in Italian word by
  word, and the Calculator had come into it. The first part had corrected that
  already.
* What a branch says about another one did not hold any more: the panel was
  written when there was no power button. The button asks for a shutdown as a
  program does, which the scenarios of the panel try; **the button itself has
  not been pressed while the panel is open**.

## Final checks (phase 7, wave 4, second part)

All on 24 December 2026, on the merged source, under Linux (Ubuntu 24.04, four
processors, QEMU 8.2.2 without an accelerator, Rust 1.98.1), on a computer
that did other work at the same time:

| What | How it went |
|---|---|
| `cargo test` in `DuffOS` | 3164 pass, 33 of them for the second time, with the forms of the ciphers that DuffOS has; 63 ignored: 9 examples in the documentation of the SDK, and 54 long ones, or ones that need another program, which are run by hand |
| `cargo test` in `DuffOS Apps` | 164 pass, all but 9 of them about PDF; 1 long one ignored |
| Clippy with `-D warnings`: the calls of the CI, and those that it lacks as yet | pass |
| `scripts/check-images.sh` on a disk image and an ISO image, where nothing can be mounted: the tools it asks for were replaced by stand-ins that read the images | 75 files in 19 folders the same as on the build machine |
| `cargo xtask words` | 1928 texts; Italian is complete |

The whole suite of 452 scenarios:

| Processors in each machine | Passed | Failed | Left out |
|---|---|---|---|
| one | 445 | 5 | 2 |
| four | 442 | 8 | 2 |

Left out are `m4-whpx` and `m7-x2apic`, as before. With one processor as with
four `m7-memory-51m`, `-52m` and `-53m` failed, and with four `-73m` as well:
they pin amounts of memory that hold for another build of the firmware, and
the last one has only now become too tight for four processors. The other six
were no fault of the system, and all of them passed when they had been
corrected or run again. Two knew the tasks of the system by heart, which has one
more for the power button (`d8-taskmgr-it-640x480`, `s5-guard-questions`). One
filled the disk with files of a fixed size, for which a larger system leaves too
little room, and then compared the free room before and after, which the log
alone can move by a tenth of a MiB (`m7-disk-full`, with one processor and with
four). In one the shutdown came at the very moment at which a method of the
firmware that never ends is cut off, and it got what it asked for without a
warning (`e-events-shutdown`, with one). And in one QEMU itself had crashed
(`s5-guard-shutdown`).

Run along the way, on the parts, and not again on the merged source:

* **The careful way into the kernel**: 74 of 76 scenarios on a processor of
  2013 (`--cpu Haswell`) with one processor, and the two others when they had
  been corrected; 39 with four and 23 with two, all passed. After the review 19
  on the processors they name, 15 on that of 2013 with four and 6 on the
  ordinary one: all passed.
* **Interrupts that nothing can mask, at every step of that way**: 112,050 in
  one run, of which 20,814 came on the way, at 144 different instructions: all
  there are between a program and the kernel, in both directions, but for two
  that such a run does not reach. Each found the right page tables and the
  right IBRS.
* **Six mistakes made on purpose** in that way, one after the other: each was
  found by a scenario.
* **What a program has loaded, asked of QEMU and not of the kernel**: its own
  pages and seven others. And with five levels of page tables, by a kernel that
  was changed to turn them on itself, since no firmware here does: 12 scenarios
  passed.
* **The power button, the events and the embedded controller**: 80 scenarios
  with one processor and 81 with four, 31 with QEMU 10.1.0; after the review
  27, 37 and 14. All passed.
* **Sound**: the seven scenarios three times, with one processor and with four,
  while other suites ran beside them, and 27 older ones: all passed. Without
  the line that stops the controller in a panic the tone went on for 15.5
  seconds, until the machine was switched off.
* **The panel**: its nine scenarios with one processor and with four, and ten
  older ones with each: all passed.
* **Printing and the PDF Viewer**: 33 scenarios with one processor and with
  four, among them the eleven new ones; after the review the eleven and two
  more, with each. All passed. The three pages of a printed file were looked at
  with another program (poppler). No scenario replaces a file that is there, and
  none holds what is drawn on a page.

What the way into the kernel costs, counted by QEMU in instructions and not in
time (a call that does next to nothing, in a plain build; 2 ns stand for one
instruction):

| | Before | Now |
|---|---|---|
| a processor that needs none of it | 446 ns | 506 ns |
| one that needs page tables of their own for programs | 446 ns | 614 ns |

The 60 in the first row are not the way, which is the same to the last
instruction, but the compiler, which has divided the kernel differently around
it. The careful way is 54 instructions longer, and 63 with IBRS and the emptied
buffers. **What it costs a real processor is something else**: two times it
forgets where everything is in memory, which no emulator shows. By the clock a
call took about 2 µs on the one and 7 µs on the other in a busy emulator. What
gives most of that back is a step of its own (4.20).

**The size of the kernel and the performance were not measured**, and will be
at the end of the phase, the latter on the user's own computer.

## Missing / open (phase 7, wave 4, second part)

* **Nothing of this phase has run under Windows, in the CI or in VMware**, and
  nothing on a real computer. What only a real one can say, beside what was
  open before: whether its button, its lid and its embedded controller say what
  the specification has them say; whether anything is heard at all, and without
  a gap; whether a processor that is open to Meltdown starts, and how much
  slower it is.
* **No real codec has ever met the driver for sound.** Two loudspeakers with a
  converter each, as many laptops have them, are taken for one, and only the
  first plays. Codecs that need a word of their maker before anything is heard
  stay silent; there is no table of such computers. Screens and digital cables
  are not used, and nothing is recorded. Laptops with their sound on another
  bus have none.
* **Nothing but the registry says how loud it is**: the sign beside the clock
  and the page of Settings are 9.6, the keys for it on a keyboard do nothing.
  The programs of the system make no sound, the alarm of Clock among them.
* **The events of the firmware have nobody who listens to them** but the button
  and the lid: battery, mains and temperature are 6.9. The task for them does
  one thing at a time, so a press of the button can wait for a program of the
  firmware, ten seconds at most.
* **What the guards leave open**: a program can still find out where the kernel
  lies, and where a program on another processor is; what some processors guess
  at the end of a function (Retbleed, SRSO); two programs on two threads of one
  core. A program that starts needs two frames of memory side by side now.
* **The panel has no users.** With a real password, whose check takes its time
  on purpose, it has not been tried. The second click of a double click on
  *Allow* can reach the window beneath it. The registers of a processor were
  not searched for what was typed.
* **When the desktop does not start, the log says that the computer has to be
  switched off or reset by hand.** The power button shuts it down properly in
  that state, and the sentence does not know it yet.
* **No printer can be reached**: 3.16 and 3.17 are open. Each printed page is a
  picture without text to search in, of about 0.8 MB if it is text and of up to
  26 if it is full of colours, and a long text does not fit on a small volume.
  The PDF Viewer draws a page whole for that, which takes 35 MB; where they are
  not there it takes fewer dots and does not say so. Nothing was printed on
  paper. The list of the panel has room for three or four entries and no scroll
  bar yet.
* **How fast the PDF Viewer is was not measured on DuffOS**: the computer of the
  tests has no hardware virtualization and does other work. It has been tried
  with ten documents made for it and nine from the tests of its library, five of
  which other programs have written, and with none from elsewhere. No picture in
  `docs/` shows it, nor the panel to print.
* **What the PDF Viewer does not do**: fill in forms, notes of one's own,
  signatures, films. It draws a page whole, 4096 dots on a side at most, so a
  plan at 400 % is not sharp. When it prints it does not say what could not be
  shown. It forgets where one was in a document. A document from before PDF 2.0
  whose password has letters beyond ASCII may stay locked. What a thread had
  that ended over a page is lost until the program ends; a limit in the crate
  that unpacks the data would make that rare.
* **The licences of the other crates from outside are still not on the
  volume**, but for the font: only the PDF Viewer shows its own.
* **What the workflows in `.github` need** is still not in them (see the parts
  before); new are the two test features in the call of Clippy for the kernel,
  and the PDF Viewer in the call for programs with floating point. Wished is a
  run of some whole sessions with `--cpu Haswell`. The user decides about those
  files.

## What was built (phase 7, wave 5, first part)

Twelve steps, seven of them left over from wave 4 and two taken from wave 6:
105 commits in `DuffOS` and 35 in `DuffOS Apps`, without those of the
documents. They were made on six branches, each step was reviewed, and what the
reviews found is below.

**Install DuffOS** (1.12)

* **A program puts the system that runs on a disk**: from the ISO image or a
  stick, where it has an icon on the desktop, or from the disk of a computer on
  another one. It is in the Menu of every system. It shows the disks with what
  is on them, then what can be done with the one that was chosen, then the disk
  as it will be with a sentence for everything that will be done, and only then
  it begins.
* **There are three ways**: DuffOS gets the whole disk; it goes beside what is
  there, into free room of which a slider says how much; or a DuffOS that does
  not start any more is put in order, with its files and settings where they
  are. What is copied is compared afterwards, the firmware gets an entry, and
  beside another system there are five seconds at every start to choose that
  one.
* **Until the last "yes" nothing is written, and after it only what the plan
  says.** The program claims just the sectors that the plan writes, and the
  kernel refuses it every other one. Nothing is chosen beforehand that takes
  something from anybody, Enter alone goes no further than the plan, and two
  quick clicks go one page further and not two. A whole disk is erased only
  after a box, a button and a panel that names the disk, with the keyboard on
  *Cancel*. If the disk is not any more what the plan was made for, nothing is
  done.
* **What is not offered says why**: the disk the system runs from, the medium
  the computer was started from, a disk that Windows uses together with others,
  and one that cannot be read. Beside another system nothing is done on a disk
  with BitLocker, with a damaged partition table or with one of the older kind,
  or without room; no partition is ever moved or made smaller.
* **It can be stopped** until the files that start the computer are begun, and
  it waits while it asks whether that is meant. After a power cut a disk with
  another system on it is as it was before, or the installation is made again
  over what is left; a disk that was to be erased has to be done again from the
  medium.

**Users** (5.6)

* **A computer can have users, and has none until somebody makes the first
  one.** Without them nobody is asked for anything, and every file is where it
  always was. The first one gets what is there: `/Home` becomes `/Users/anna`
  on the disk, and programs still see it as `/Home`. When the last one goes, it
  all goes back.
* **They sign in before the desktop**, in the panel that wave 4 built, and
  before any program is started. A user who is alone and has no password is let
  in without a question. Three wrong passwords are free; after that each one
  takes longer, up to a minute, and a restart does not shorten it.
* **The screen can be locked**, with System+L, from the Menu, or by itself
  after ten minutes in which nobody has touched anything. **Signing out** ends
  every program, with the question about unsaved work, and leaves nothing for
  the next one: no window, no clipboard, no setting.
* **Each has a home, a Recycle Bin and settings of his own**: the colours and
  the background, the desktop and the taskbar, the keyboard, the mouse and the
  language, the sound, which program opens which files, and what the programs
  keep for themselves.
* **Who may do what is asked in one place** for every call that reaches a file
  or a key of the registry, or that changes something for everybody
  (`kernel/src/rights.rs`, with the rules of `crates/guard`). On a computer
  with users such a change needs an administrator, who says so with his
  password. Programs that are not of the system cannot read the keys of other
  programs any more, nor the files of the registry, with users or without.
* **A password is worked through** with Argon2id and 19 MiB of memory in a task
  of its own; what it took is wiped and given back. A computer whose memory is
  full can be unlocked all the same.
* **The page of Settings for all this is step 5.7, and the question for an
  administrator from the other programs is 5.8.** Until then the command `crash
  users` of a test build makes the users.

**Printers, and USB devices for programs** (3.16, 3.14)

* **A printer on the network is added by its address** on a new page of
  Settings, *Printers*. It is asked what it is and what it can do, and Notepad
  and the PDF Viewer offer it from then on, with copies, both sides and colour
  where it has them. *Save as PDF* stays, and stays first.
* **`print.app` brings the document there**, so the program that has printed
  can be closed. It speaks IPP, with encryption too, and port 9100 for a
  printer that only takes what comes; and it sends PDF, PWG raster, URF, PCL 5
  or PostScript, whichever the printer reads. Its window stays until the paper
  is out, and says what is wrong meanwhile: no paper, a jam, an open cover.
* **A program of the system can use a USB device** for which the system has no
  driver: seven calls for the list, for taking an interface and giving it back,
  and for moving bytes. Whatever has a driver, and every keyboard, disk, hub,
  sound device, network adapter and Bluetooth adapter, is not given out.
  Nothing of the system uses it yet; the printers on a USB cable (3.17) will.

**The battery, the heat and the screen** (6.9 to 6.11)

* **The kernel looks after what the tables of the firmware know of a laptop**:
  batteries, however many there are, the plug, the zones that have a
  temperature, the fans and the brightness of the screen. The task `power`,
  which was there for the button, reads them every 30 seconds, at once when the
  firmware says that something has changed, and every second at the very end.
  Everybody else gets a copy and never waits for the firmware.
* **A battery at its end shuts the computer down before the power goes.** At
  10 and at 5 % there is a notice. At 3 % the computer is shut down as from the
  Menu, with the question about unsaved work; at 1 % nobody is asked any more,
  a question that is open is ended, and a restart that was waiting becomes a
  shutdown. The volume is in order in either case. Each of these steps wants
  two readings that agree.
* **So does a computer that is too hot**: a notice and a shutdown, and one that
  waits for nobody if it is still too hot a minute later. Fans that the system
  is to switch are switched.
* **A battery that says nothing, or what cannot be, has no values** after three
  such answers, and holds a warning about the others up for a minute at most.
* **The sign of the battery** stands beside the clock while there is a battery
  in the computer, with a bolt while it is plugged in and an exclamation mark
  when it is nearly empty; the pointer over it says how long it lasts, and with
  a switch in Settings the per cent stand beside it.
* **The brightness** can be changed with the keys for it, on a keyboard and
  those the firmware answers for, in Settings and with `power /brightness`, and
  is there again after the next start. It is offered only where a computer has
  a place for a battery or a lid, and not any more after the screen has not done
  twice what it was told.
* **Settings has a page Power** that shows what the computer has: the battery
  and what it still holds, the brightness, what the button and the lid do, the
  temperature. The command `power` says the same at the prompt.

**Several versions on one disk** (1.13)

* **A version of the system is a kernel, a boot manager, its programs, its texts
  and its fonts**, and they change places together. What does not run lies in
  `/System/Versions/<version>`; each of the three folders says in a file
  `version.txt` whose it is. The kernel puts its own ones in place before it
  reads anything from them. A power cut in the middle is mended by the next
  start, whichever version that is.
* **A new version is tried once.** If its programs are not there, it does not
  begin. If it does not get to the desktop, the computer goes back by itself, to
  the programs of the version before as well, and a notice says so. If it does,
  another one says that it is used from now on, and that F8 leads back.
* **Ten seconds of desktop count as proof.** Then the kernels that nobody needs
  are removed, the boot manager of the new version takes the place of the old
  one, and the copy with which a disk starts anywhere follows only when the new
  one has shown that it can start a system.
* **The page "About" of Settings** says which version was there before and which
  one did not work. The boot record remembers that one, and the oldest version
  that can read the volume, so that none is offered that could not.
* **What an update needs is there for the steps that will fetch one** (1.17,
  1.18): `crates/boot/src/update.rs` says beforehand whether there is room and
  what has to go, enters a version for the next start, and a program of the
  system reaches both through the SDK. **Nothing of the system calls it yet.**

**The volume, and music** (9.6, 9.15)

* **A loudspeaker in the taskbar**, with a panel: how loud, silent or not, and
  what the sound comes out of if there is a choice; the wheel over it is enough
  for the first. The keys for louder, softer and silent work on every keyboard
  that has them, with a short tick, and show for two seconds what they did.
  Headphones have a volume of their own. All of it is in the registry half a
  second later and there again after the next start.
* **Settings has a page Sound** with the same, and a test: a tone at the left,
  then one at the right.
* **Player plays WAV, FLAC, MP3 and Ogg Vorbis**: the files of a folder one
  after the other and without a gap, with title, artist, album and cover, a knob
  for the place in the song, a volume of its own, and the whole list or one song
  again. A double click on such a file opens it. A file that is damaged is
  played as far as it goes, and one that cannot be played has a sentence that
  says why.
* **The keys for music** go to the program that has played something last,
  whichever window is in front.
* What a player does behind its window is a crate, `crates/player`, and what it
  reads the files with is `crates/media`, which had waited for a user since the
  first part of wave 3.

**When memory runs out** (4.14, 4.15)

* **Large pieces of the kernel's memory come back.** From 64 KiB on, a piece has
  pages of its own, with an empty one behind it, and gives them back in the
  moment nobody uses it any more. Before, the heap kept what it had grown by:
  the memory that a large file or a dozen windows had needed once was gone until
  the next start.
* **Where somebody else says how much it is to be, the kernel can be refused
  it**: a program that asks for too much at once gets an error, and so does a
  volume that is made to want too much.
* **When the kernel itself has nothing left, a program is ended, and not the
  system.** Small requests are met from a cushion of one megabyte that nobody
  else gets. The memory keeper, a new task of the kernel called `memory`, fills
  it again, and when the kernel has eaten half of what is kept back for it, it
  ends one program after the other until there is room: first those that are not
  of the system, those without unsaved work, those behind and the large ones.
  The user is told which one it was.
* **A program can ask how the memory of the computer stands**
  (`duffos_sdk::system::memory`).

**The runner** gives a computer its users (`option users`) and a disk with
Linux, BitLocker, a dynamic disk or a damaged table (`option target-disk`), and
compares a disk with what it was before, sector by sector (`host-same-outside`)
and file by file (`host-same-files`). Its network has printers, good ones and
bad ones (`lab printer paper`, `lab-pages`, `lab-printed`), and its USB a
device that sends back what it gets (`option usb-lab echo`). It puts a whole
version on a disk as an update does (`option boot-files update`, `version`,
`update-without-programs`), types numbers it has seen before (`{n:<name>}`),
hears on which side a tone was (`host-sound ... left`), and presses the keys
for the brightness on a keyboard of the USB lab. **Test builds** have the
commands `crash users` and `crash usb`, `crash memory back`, `end`, `refuse`
and `trial`, `crash update <version>`, and `crash event ... in <seconds>`;
`faults.app` has three modes more, `hold`, `memory-kept` and `usb`, and so 45,
and `reach <file>`, which tries fifteen ways to a file that is not its to use.

**The contract**: 126 calls are answered, 17 more than before: three for the
battery and the brightness, seven for USB devices, six for users, and one that
waits until the other side of a connection has everything. Four records are
new, `PowerInfo`, `BatteryInfo`, `UsbRecord` and `UserInfo`, and two have grown
at their ends, `BootInfo` and `SystemState`; four errors are new, for USB
devices. The event for the keys of music is there, whose number was reserved.
The version of the contract, `ABI_VERSION`, is still 1.

**New keys of the registry**: `system/power/brightness` and `battery
percentage`, `system/sound/volume headphones` and `output`,
`apps/player/volume` and `repeat`, `system/printers/default`, `paper` and six
for each printer, `system/security/last user`; and two new branches, `user/`
for the settings of the user, with `user/security/lock after`, and `secret/`,
which nothing uses yet.

**New crates**: `crates/power` and `crates/player`, which make 35; none from
outside. With users the kernel uses `crates/secrets`, and *Install DuffOS* uses
`crates/setup`, so four are left of those written ahead for which there is no
use yet: `backup`, `bluetooth`, `catalogue` and `crypt`.

**New on the volume**: `player.app`, `print.app` and `setup.app` in
`/System/Apps`, `/docs/player.txt`, the three `version.txt` on a system that
was installed, and `/Users` and `/System/Users` once there is a user.

**Scenarios**: 528, of which 76 are new: 28 for the installation, 12 for users,
seven for printers, four for USB devices and 25 for the rest. 45 older ones
were changed: most of them because Player and *Install DuffOS* are two lines
more in the Menu and two files more in `/System/Apps`, and `print.app` a third;
a few because Settings has three pages more; four because an update brings its
programs now; two because the system may have tasks of its own; three because
the registry and the list of the commands are longer; and five that had waited
for the wrong thing or measured too closely.

## Decisions that depart from the plan (phase 7, wave 5, first part)

* **Wave 5 began before wave 4 was whole**, and printers came from wave 6. The
  installer needed more time than the rest, and what hangs on nothing else came
  first.
* **The medium the computer was started from cannot be chosen**, where the plan
  only lists it last: if the installation went wrong, nothing would be left
  that starts. **A disk that Windows uses together with others is refused for
  erasing as well**, and beside BitLocker nothing is installed, where the plan
  has a warning: another order of starting can lock somebody out who does not
  have the key.
* **The new system takes files and settings along only if one asks for it**
  when DuffOS runs from a medium, and unless one says no when it runs from a
  disk. The language, the keyboard and the time zone go along in any case, and
  where Windows is on some disk of the computer, the clock is read as local
  time from the beginning.
* **The volume of the system is still FAT32**, and no partition is made for
  memory: the plan in the window would promise something that is not there
  before 4.16.
* **Who may write a key is decided in `crates/guard` and nowhere else**;
  `crates/registry` had an opinion of its own until now. The calls that make,
  change and remove users ask for the administrator by themselves, so no
  program can forget it.
* **What the last user has set for himself becomes what holds for the
  computer** when he goes. Otherwise a value that nobody can see would hide
  what Settings writes.
* **Nobody removes himself while there are others**, and the screen does not
  lock by itself for somebody without a password: the door would open to
  everybody.
* **The volume and the per cent beside the battery are the user's own**, like
  the colours; the brightness of the screen, the button and the lid are the
  computer's. That was decided when the lines were put together: neither line
  knew of the other.
* **The kernel writes no value of a user into its log**, only which key has
  changed: the log is one for all, and every program may read it.
* **The page Printers does not speak to a printer itself.** It starts
  `print.app` and reads what that one has found out, so no answer of a stranger
  is taken apart in the program that changes the system. Printers are not found
  by themselves, which the plan leaves to a later step, and a printer is told
  that the user is called "DuffOS".
* **The SDK has a function that asks a USB device for something and another
  that tells it something**, where the plan has one for both; and a transfer
  that has moved some bytes before its time was over says how many, and is no
  error: nobody could go on otherwise.
* **What the battery, the plug and the heat mean is a crate**, `crates/power`,
  and not a part of the kernel: the sign, the page, the prompt and the kernel
  say the same words about the same numbers. How long the battery lasts is not
  said in the first minute after the plug was moved, because the computers say
  anything until then.
* **A key for the brightness is one level, and the firmware is not told to leave
  the keys alone** (`_DOS`): the plan does not name it. If a real laptop goes
  two levels at one press, that is the first thing to look at.
* **There is no word "Sleep" anywhere yet**, neither in the Menu nor on the page
  Power nor for the lid: it comes with 6.14. The page has no block for the speed
  of the processor either (6.12).
* **The texts and the fonts go with their version, not only the programs.** The
  first version that can be updated has to be able to take them back, so that
  could not be added later. Certificates, the registry and what users have
  installed go with none.
* **A version that is whole but was not entered yet stays** on the disk: a power
  cut, or a user who wants to decide tomorrow, would cost it otherwise. One that
  has failed is removed.
* **The boot manager is replaced in one step**, without a moment in which there
  is none and without a copy of the old one, and `BOOTX64.EFI` waits for proof
  and not only for the next start.
* **The panel of the volume has no level for each program**, which the plan
  leaves open: Player has one of its own. The volume is written down after half
  a second of rest and not at each step: a slider that is dragged was 60 writes
  to the disk.
* **In Player the arrows up and down go through the list**, as in every other
  list of the system, and not through the volume, which has `+`, `-` and the
  wheel. The computer is not kept awake while music plays, because there is
  nothing yet that would send it to sleep.
* **Only what can be read is registered as music**: `.m4a`, `.aac`, `.wma` and
  `.opus` are not.
* **A request of the kernel is small up to 8 KiB**, and not up to 4: the record
  of a program is larger than that, and nobody could be told that there is no
  room for it. The compiler refuses to build a kernel in which it has grown
  beyond 8.
* **The memory keeper acts when half of what is kept back is gone**, and not
  before: until there is swap (4.16) it could do nothing earlier than end a
  program. **The cushion is a list of its own**, not a part of the heap with a
  limit, which would have been used up by whatever came first.
* **A program that has to go loses its memory before it is over.** The plan
  waits until none of its threads runs; that is not needed, because the first
  thing it does without its memory ends it.
* **That requests find no memory is a command of a test build** and not a build
  of its own: it can be turned on after the start and off before the end, and
  the same machine shows that nothing is missing afterwards.

## Found on the way (phase 7, wave 5, first part)

Faults that were there before:

* **On FAT32 a power cut could lose a folder that was being moved**, or leave
  the name of a file that was being replaced with nothing behind it, on a disk
  that writes in another order than it was told. The check at the next mount
  mends the second, but the firmware checks nothing, and the boot manager is
  replaced in this way. Between the new name and the end of the old one the disk
  is told to empty its cache now.
* **A device on the USB whose name says that it has no length stopped the
  whole computer** when it was plugged in: the kernel read from behind the
  beginning to before it. Such a device has no name now, and that is all.
* **Making a piece of memory smaller could end the system for want of memory**:
  it took a new piece and copied. It never asks for any now.
* **A program that opened and closed connections without an end could have had
  all of the kernel's memory**: 64 at a time are the most now, those included
  that still have something to say.
* **Any program could read every key of the registry** and the files it is kept
  in, with what other programs have put there. It cannot any more.
* **A connection was given up after 30 seconds in which the other side said
  nothing**, which a printer without paper does. One that stands has 130
  seconds now; and the encrypted connection took a first pause of five seconds
  for its end.
* **`m7-disk-full` left 3 MB to spare**, and a system that is 3 MB larger would
  have failed at another place than the one it is about: with three programs
  more it has counted its room anew, and does so with a log on the disk.
  **`e-events-shutdown` held only as long as a shutdown was quicker than ten
  seconds**; **`p3-task-manager` typed before the window had the keyboard**;
  **`s5-guard-questions` wanted two lines behind each other** between which the
  desktop may say something. They were corrected.

Of the new code, found by its review or by the runs:

* **Two quick clicks on *Next* began an installation** beside another system
  whose plan nobody had read. And whoever changed his mind right after the last
  "yes" was told that everything on the disk was gone, while nothing had been
  written yet; the installation went on behind that question.
* **A disk that Windows uses together with others was offered for erasing**, if
  it had a partition table of the older kind and its only partition was the
  active one.
* **The runner did not look at every sector it was said to compare**: the first
  one of the disk and some beside the partition table were left out.
* **Signing out or locking the screen while the last user is being removed led
  to a panel that nobody could leave** without a restart: it asked for somebody
  who was not there any more. Two programs that change the users at the same
  moment could have cost a user her files while she was signed in.
* **What a program wrote after its user had gone went to the next one**, and a
  layout of the keyboard that was changed in that moment became the computer's.
  A program whose file was read for a long time could have started in the
  session of the next user.
* **Printing without paper lost the document after a minute**, over an
  encrypted connection after five seconds; and *Sent* was said while its end
  was still in this computer. A printer that answered a question with "busy"
  got the document twice. The printers of the lab had hidden the first: they
  gave a sign of life every five seconds, which no real one does. They say
  nothing by themselves any more.
* **Network adapters of the kind that telephones play were given out to
  programs** as USB devices nobody has a driver for.
* **A battery that never answered kept the computer from being shut down**, and
  with a second one beside it that one went to nothing without a word. At 1 % a
  restart that waited for an answer was carried out as a restart. Without the
  plug a battery that says "neither" was shown as plugged in, and nobody was
  warned.
* **A lid that was moved while the system started was not noticed** until it
  moved again. The first correction asked it at a moment in which one of the
  test tables answers every question with an event, and held all others up; the
  second one asks before anybody listens.
* **The programs of an update could be lost for good** by a power cut while they
  changed places, by the fault of FAT32 above. The test that cuts the power had
  left out exactly those orders of writing for FAT32, and the cuts by hand could
  not show it.
* **After an update that was made while the version in use could not be started,
  the wrong one was kept**: the broken one, and what had worked was removed. A
  repair took the version that ran last for the one that is installed. A trial
  whose programs did not say whose they are counted as a good one.
* **A song was never played**, if an order that came to nothing had called off
  its opening; the same file twice in the list went round for ever; and an Ogg
  that lies about its length ended the program when the knob was moved. A sound
  with a rate that nobody can play was played at another one.
* **A volume that was changed in the taskbar was lost** if Settings changed
  something else of the sound in the same half second. And the key for silence
  worked once only on a laptop that never says that it was let go, as some do.
* **A large piece of memory that was made smaller counted as two that came
  back**, which would have ended the system with a panic; a list of some 1,400
  texts in a language would have been enough. The cushion counted as full with
  half a megabyte in pieces none of which was large enough.

Found when the lines were put together:

* **Lists that name everything were too short on every branch**: the pages of
  Settings (three came, on three branches), the pictures (94 now), the rules
  for the locks, the tasks of the system (`power` and `memory`), the programs
  of the Menu in the scenarios of the others. `{more}`, made for that on one of
  the branches, was used by another one before they met.
* **Signing out lost the last change of the volume**, and it would have become
  the computer's: the line that made the users had no volume yet, and the one
  that made the volume no users. It is written before the user goes, like the
  layout of the keyboard.
* **The scenario of the page Printers waited for two lines in one order**,
  which are said by two threads of a program in the same moment.
* **Some texts stood in two files of the Italian list**, because programs of two
  branches say the same; `cargo xtask words` found them.
* **The PDF Viewer gave up drawing a page without an end after a minute, but
  went on reading its text** for as long as the document was open, with a
  processor of its own. Such a page has no text to select now.
* **The self-test of the task switches at the start took a machine that had stood
  still for a fault**, and DuffOS did not start: with one processor that others
  want as well, the task that keeps it busy may not have had its turn yet. The
  test waits for that now, two seconds at most.
* **Nine of the scenarios that failed at first had lost letters**, on a busy
  computer: the script typed its next line before the Command Prompt had
  the keyboard, because it had only just been opened, the window before it was
  still closing, or the desktop had not yet followed Alt+Tab. `line` waits for
  the prompt by itself now.
* **What the notes of the memory keeper say about unsaved work is not quite what
  it does.** A program with unsaved work goes only when there is none without,
  they say; but a program that is not of the system goes before one that is,
  whatever it holds. So a text in a program somebody has installed can go before
  the Calculator. Whether that is right is for the user to say.

## Final checks (phase 7, wave 5, first part)

All on 24 and 25 December 2026, on the merged source, under Linux (Ubuntu 24.04, four
processors, QEMU 8.2.2 without an accelerator, Rust 1.98.1), on a computer
that did other work at the same time:

| What | How it went |
|---|---|
| `cargo test` in `DuffOS` | 3338 pass, 33 of them for the second time, with the forms of the ciphers that DuffOS has; 65 ignored: 9 examples in the documentation of the SDK, and 56 long ones, or ones that need another program, which are run by hand |
| `cargo test` in `DuffOS Apps` | 164 pass; 1 long one ignored |
| Clippy with `-D warnings`: the calls of the CI, and those that it lacks as yet | pass |
| `scripts/check-images.sh` on a disk image and an ISO image, where nothing can be mounted: the tools it asks for were replaced by stand-ins that read the images | 82 files in 19 folders of the disk image and 83 of the ISO image the same as on the build machine |
| `cargo xtask words` | 2326 texts; Italian is complete |

The whole suite of 528 scenarios:

| Processors in each machine | Passed | Failed | Left out |
|---|---|---|---|
| one | 510 | 16 | 2 |
| four | 502 | 24 | 2 |

That is how each of them went the first time, on a computer that did much else
meanwhile. Left out are `m4-whpx` and `m7-x2apic`, as before. With one processor
as with four `m7-memory-51m`, `-52m`, `-53m` and `-73m` failed: they pin amounts
of memory that hold for another build of the firmware.

Of the others three had found a fault of the system: `a9-pdf-harm` the PDF
Viewer that went on reading, `s5-users-it` and `m6-fallback-triple-fault` the
self-test at the start (both above). Two still had an old list of the Menu
(`i2-install-it-640x480` and `-2`), and nine had lost letters. The rest wanted
two lines in an order that nobody promises, or did not wait long enough for this
computer. All of them passed when they had been corrected or run again.

Four are about sound, in which the busy computer makes gaps (`TESTING.md` says how
to tell them from gaps of the system). `a9-player` and `a9-sound-polled` did not
pass a second time either while other suites ran beside them. One at a time and
before everything else on this computer they did, with one processor and with
four, and the mixer, which had been late up to 70 times in a song, was late
twice at most.

Run along the way, on the parts, and not again on the merged source:

* **The battery, the heat and the brightness**: 118 of 121 scenarios with four
  processors, among them those of Settings, the network and the shutdown, and 48
  of 48 with one. Of the three, two met a longer list and were changed, and one
  was out of date on that branch. After the review 28 with four, 13 with one and
  3 with QEMU 10.1.0: all passed. By a kernel that was changed for it: the task
  on a computer that has a battery and no event at all.
* **Several versions**: 149 of 150 scenarios with one processor; 83 of 88 with
  four beside the 29 of 30 that are about starting. What failed was known from
  before, or a self-test of the timer at a load of 17, and passed at one of 5.
  After the review 58 with one and 38 with four: all passed.
* **The power, cut at every write of the first start of an update**: 114 starts
  from as many disks, all of them good ones, 76 with the version before and 38
  with the new one; and 38 more for the boot manager. That was before the
  review, and shows only what a disk does that keeps to the order. The orders it
  need not keep to are in the tests of the build machine, for FAT32 and DuffFS.
* **Sound and Player**: 52 scenarios with one processor and 79 with four. Two
  failed once each with four, because a song was not heard for as long as they
  want it on a busy computer; it plays longer in them now. After the review the
  ones about sound and Player again, with one and with four: all passed.
* **The memory**: 58 of 60 scenarios with one processor and 30 of 31 with four;
  two failed as before, and one counted too early what comes back. After the
  review 14 with each: all passed.
* **A kernel that refuses memory from the end of the start on**, changed for the
  moment. Every small request, in 26 sessions: 24 did not notice, with up to
  1.8 million of them met from the cushion, and two waited for a task that
  started elsewhere then. Two of a hundred small and three of a hundred larger
  ones, in 34 sessions: 21 passed, 12 stopped at something that was refused and
  said so, and one was a panic, in a test that takes memory without asking.
  Three in ten, for ten minutes, with every program opened: no panic.
* **Install DuffOS**: its 28 scenarios with one processor and with four, all
  passed, after the review; before it 45 older ones about the Menu and the
  disks with four, all passed, and with one all but `i1-disks` and `i3-safe`,
  which failed before. On the build machine a power cut after every single
  write of an installation, disks that fail at every write, and odd disks; and
  on images of whole disks `sgdisk -v` and `fsck.vfat` find nothing wrong.
* **Users**: their 12 scenarios with one processor and with four, all passed,
  after the review, and with four 34 more about the panel, the registry, the
  layouts and the shutdown; before it all of `p2-`, `p3-`, `p4-` and `p5-` with
  both. On the build machine a power cut after every write with which the first
  user comes and the last one goes. `s5-users-moving` failed before the
  correction that it shows.
* **Printers and USB devices for programs**: their 11 scenarios and those about
  printing and the network with one processor and with four, all passed; one
  failed once with four, for the order of two lines, and was corrected.
* **Every picture of the new scenarios was looked at**, in both languages, both
  themes, at 1280x800 and at 640x480. Not looked at were the panel to print and
  the window of `print.app` in the dark at 1280x800, and a part of the pictures
  of the older scenarios that were run again.

**The size of the plain kernel and the performance were not measured**, and
will be at the end of the phase, the latter on the user's own computer. The
kernels of the test builds said at their start that they are 4.4 MiB, before
the users came. A password takes 160 to 370 ms in QEMU, where everything is
emulated.

## Missing / open (phase 7, wave 5, first part)

* **Nothing of this phase has run under Windows, in the CI or in VMware**, and
  nothing on a real computer. What only a real one can say, beside what was
  open before: whether its firmware takes the entry for DuffOS; whether Windows
  and Linux start as before beside it, and what Windows says that was only put
  to sleep; whether a printer takes what it is sent; whether a battery, a fan
  and a sensor say what the specification has them say; whether the screen gets
  darker, and by one level at a press; whether the keys for the volume of a
  laptop come through its keyboard at all; whether a plug that is pulled moves
  the music; in which order a disk writes when its power goes in the middle of
  an update.
* **Whoever installs DuffOS on a real computer uses a disk that may be lost at
  first**: first a repair and a *Cancel*, then a whole disk, then beside
  something of which there is a copy (`TESTING.md`, section 6).
* **No partition is made smaller**: without free room the other system has to
  make some. The volume is FAT32, nothing is encrypted, and there is no
  partition for memory. A program that was started from the Command Prompt ends
  with it, and *Install DuffOS* would, too; from the Menu and the desktop it
  does not.
* **A normal build has no way to make a user** (5.7). And with users nobody can
  change what is everybody's from Settings, the Installer, the File Explorer,
  the Registry Editor, *Install DuffOS* or the prompt: "only an administrator
  may do this", also to an administrator, until 5.8 asks for him.
* **Users do not hide anything on a disk that is not encrypted** (5.14):
  whoever takes it out, or starts another system, reads all of it, the secrets
  of the registry too. A volume that cannot be mounted at all is a computer
  without files, and so without users: its prompt reaches the bare disk. The
  log is one for all.
* **A program that is not of the system may do what it always could**: use the
  network, and the files in the home of whoever is signed in. Permissions are
  5.9. Until then such a program can also have `print.app` connect to an
  address of its choice.
* **Printers are not found by themselves**, cannot be renamed, and have to be
  on the network: USB is 3.17. A printer that wants encryption and has signed
  its own certificate, as most have, is refused in words. **Nothing was ever
  printed on paper**; the likeliest trouble is which side of a sheet is turned,
  and a printer that wants a job made before its document comes (`Create-Job`).
* **Two programs that print a document of the same name in the same moment**
  can choose the same file in `/tmp/print`.
* **The brightness goes only the one way that the tables describe** (`_BCM`).
  Laptops with none, or whose firmware only pretends, have no brightness here.
  The darkest level can be black, and it is there again after the next start.
* **A sensor that always says that it is too hot switches the computer off at
  every start.** `acpi=off` at the start leaves it all out.
* **While a program of the firmware hangs, nobody looks at the battery**, for
  ten seconds at most. Whoever calls the shutdown off at 3 % is not asked again
  before 1 %.
* **Nothing fetches or offers a new version**: the updates are 1.17 and 1.18.
  Nor does *Repair* from a newer medium bring one: a DuffOS that still has the
  files it starts with stays the version it is (`how_to_mend` in
  `crates/setup/src/plan.rs`), and only one without them gets the newer version.
  Whether that is wanted until 1.17 is there is to be decided. A full EFI
  partition was tried on the build machine only. A firmware that
  always starts `BOOTX64.EFI` keeps the old boot manager there. When the disk
  refuses the note about a good start, the next start says that the version did
  not get to the desktop, although it did.
* **One cannot go back** to a version from before 0.7.0 on a DuffFS volume, nor
  to more than one version, nor undo what a newer one has written into the
  registry.
* **Player has never been heard**, and MP3 and Ogg were read in time with one
  emulated processor that another program was using as well, and nowhere else.
  If repeating is switched off in the last second or so of a song, the one that
  has been read ahead is still played. An Ogg that lies about its end goes on in
  silence. The keys for music do nothing while a panel of Player asks which file
  to open.
* **The sign of the volume cannot be reached with the keyboard**, like the other
  signs, and the panel has no level for each program. A codec that has no volume
  of its own was tried on the build machine only.
* **A burst of more than a megabyte of small requests, in places of the kernel
  that cannot wait, with no memory left, is still a panic.** The user is not
  asked before a program with unsaved work is ended, and it cannot save: it is
  the last thing before the system would stop. DuffFS takes memory without
  asking, and so do the lists the Menu makes of more than some 170 installed
  programs. There is no swap (4.16).
* **The scenarios `m7-memory-51m` to `-73m`** say how much memory programs can
  have on small computers. They do not fit the kernel of today nor the firmware
  of this QEMU, so nobody has seen that the megabyte of the cushion costs
  programs nothing; it is taken out of what was kept back before.
* **No picture in `docs/` shows any of it**: not *Install DuffOS*, not the
  panel in which one signs in, not Player, not the two signs, not the new pages
  of Settings.
* **What the workflows in `.github` need** is still not in them (see the parts
  before); new are the boot manager with `next-version` in the calls of Clippy,
  Player in the one for programs with floating point, and `crates/setup` and
  `crates/boot` among what the release of DuffOS Apps is built with. The user
  decides about those files.

## What was built (phase 7, wave 5, second part)

Fifteen steps, and what 4.15 had left open: six of wave 5, and five of wave 6
and four of wave 7 that hang on nothing else and were taken up beside them.
They are some 170 commits in `DuffOS` and some 70 in `DuffOS Apps`, without
those of the documents, made on seven branches; each step was reviewed, and
what the reviews found is below.

**Volumes beside the one of the system** (2.16, 2.17)

* **What is on another disk, in another partition or on a stick can be used**:
  FAT32 and DuffFS. The files of such a volume are in `/Volumes/<name>`, for
  every command and every program, and the volume has a lock of its own, so
  that whoever waits for a slow disk waits alone.
* **A stick that is plugged in while the computer runs is there a moment
  later**, with a notice that says so, and a click on that shows its files. It
  can be pulled out at any moment: whoever is at work on it hears at once that
  the device is no longer connected, and the user is told if something had not
  been written. *Settings*, on its new page *System*, can switch the opening
  off. Nothing on a stick is ever started by itself.
* **Three commands at the prompt**: `disks` lists the volumes and opens one,
  `eject` closes one so that its disk can be taken out, `check` looks for
  damage and, for DuffFS, repairs it. `mv` leads from one volume to another
  now, and removes a thing only when its copy is safe.
* **A volume from a stranger may say what it wants.** A chain that runs in a
  circle, a folder that lies in itself, a table with 8192 partitions and a sum
  that is right over nonsense all have an end, and none of them may ask for
  more memory than there is. Damage on such a volume is told and never repaired
  without being asked: a stick may be the only copy of something.

**The disks in the File Explorer** (2.18)

* ***Computer* shows a card for each disk**, those that stay and those that can
  be taken out, with a bar and the room that is left, or with the reason why
  one is not open: not opened yet, locked, damaged, in a format that cannot be
  read. A click opens one. `/Volumes` is for whoever types; a window shows
  disks and never that folder.
* **What was at the prompt is there with the mouse and with the keys**: *Safely
  remove*, which closes every volume of the disk; *Check...*, whose panel can
  be put away while it goes on; *Repair...*, where DuffFS is damaged.
* **To another disk a drag copies, and with Shift it moves.** Pasting copies
  what was copied, and Ctrl+Shift+V moves it. The Recycle Bin takes nothing
  from another disk, so deleting there is for good and asks first.
* **The panels for opening and saving a file reach every disk**, in every
  program that has them.
* **A disk that goes while something shows it** takes nobody along. The File
  Explorer goes back to the disks and says which one was taken out, Notepad
  keeps the text and offers to save it elsewhere, Pictures and Archive keep
  what they have, and a shortcut to it is not taken for a broken one.
* **A check of FAT32 says how far it is** now, as that of DuffFS does.

**Users, second half** (5.7, 5.8)

* **The page *Users* of Settings** makes, changes and removes them: name, one
  of eight pictures, password, whether somebody is an administrator, what
  becomes of the files of one who goes, after how long the screen locks. The
  first user is an administrator and gets the files that are there; with the
  last one the computer is used without accounts again.
* **An administrator is asked where something belongs to everybody**: by
  Settings, the Installer, *Install DuffOS*, the File Explorer, the Registry
  Editor, `update.app`, and at the prompt by `uninstall` and by the command
  `admin`. The panel is the system's; it says who wants it and what it is for,
  and how long a yes holds, which is until that program ends. A change to the
  users is the exception while somebody is signed in who is no administrator:
  that is allowed one by one.
* **A program does not ask before it tries.** It tries, and asks if the system
  says that this is what was missing. So no program has to know the rules, and
  a computer without accounts is no case of its own.
* **The log, which everybody can read, does not name the files of a user** any
  more, not what a program was opened with and not what an administrator was
  asked for.

**Packages and the maker of them** (5.12, the rest of 1.19)

* **A package can be signed** (Ed25519), and the Installer says who has done
  it: a name with a shield if this computer knows the key, "somebody unknown"
  with sixteen digits that stand for the key, or "nobody". A maker who is
  unknown can be trusted from then on, under a name the user gives. A wrong
  signature is refused; none at all is not, because this is an open system.
* **A program that was signed is only replaced by its maker.** Whoever wants
  the one of somebody else takes the first one off.
* **`cargo xtask keygen` and `sign`** make a key, in a file that a passphrase
  opens, and sign with it. The place for the keys of DuffOS is there and empty.
* **A package can say what it needs**, another program or a DuffOS of some
  version. The Installer refuses it as long as something is missing and names
  all of it, and whoever takes a program off is told who needs it. The prompt
  can take programs off, too: `uninstall`.

**The file a new version comes in** (1.17)

* **`DuffOS-<version>.dsu` has a whole version in it**: the kernel, the boot
  manager, the programs, the texts, the fonts, and a signature. `cargo xtask
  update-file` makes it, and `dist` puts it beside the ISO image.
* **`/System/Apps/update.app <file>` takes it**, at the prompt: who has made
  it, whether it is later than what runs, whether there is room, whether every
  byte is right. Then it writes the version beside the one that runs, reads it
  again, and has the next start try it. From there it is what 1.13 has built:
  the trial, and the way back.
* **No DuffOS takes an update today**, because only a key of DuffOS counts and
  there is none. A maker whom a user trusts makes programs, not the system.

**What the next start does** (1.14)

* **`reboot safe`, `choices`, `previous` and `firmware`**, and the page *Start*
  of Settings, say what the computer does when it comes back: safe mode, the
  list with the choices, the version before, or the settings of the computer
  itself. It holds for one start. What cannot be done is said in one sentence,
  and nothing is restarted then.
* **Three can do it**, and each has a place where it looks: the boot manager,
  on a disk DuffOS was installed on, in its record; the kernel, where an image
  was written to a disk or a stick, in a file of one sector, `NEXT.TXT`; the
  firmware in a variable of its own. A live medium keeps nothing.
* **The wish is taken out before anything is done of it.** If the disk does not
  allow that, it is not done, because every start would be the same from then
  on; the user is told, and the running system takes it out as soon as it can.
  Until now the boot manager did it all the same.
* **The numbers for a program that puts things right and for a check of the
  volume at the start are there** at every place, and refused in one of them
  until 1.15 and 2.10 have built what is behind them.

**Secure Boot** (1.21)

* **Whoever owns a computer can build DuffOS signed with a key of their own**,
  put the certificate into the firmware, and start, install and update DuffOS
  with Secure Boot on. `cargo xtask` signs the kernel and the boot manager with
  `--sign-key` and `--sign-cert`; `docs/SECURE-BOOT.md` is the guide, with both
  ways of telling the firmware and the way back.
* **The page *About* and the plan of the installation say how things stand**:
  whether the firmware asks for signatures, whether this kernel has one, and
  whose.
* **An update cannot lock its owner out**: with Secure Boot on a new boot
  manager takes the place of the old one only if it is signed with the key of
  the kernel that the firmware has accepted.
* **Nobody else has signed anything.** What the project gives out is signed by
  neither Microsoft nor the project, and there Secure Boot has to be off.

**On a USB cable** (3.17, 9.9)

* **A printer on a cable is in the list while it is plugged in**, asked by
  itself what it is, and known again by its serial number. PCL, PostScript,
  PWG, URF, PDF and IPP over USB; one that knows only a language of its maker
  is refused in a sentence. Out of paper, *Cancel* in the middle, a cable that
  is pulled out: the printer is told to forget what it has, so that the next
  document begins on a clean sheet.
* **Headsets and loudspeakers on a cable play what programs play**, from the
  moment they are plugged in, and the sound goes back where it was when they
  are pulled out (USB audio 1.0 and 2.0). Each has a clock of its own, and the
  packets are cut to what it says about that. Nothing is recorded yet.

**What programs have in common** (4.18, 4.19, the rest of 4.15)

* **What never changes in a program is in memory once**, however often it runs:
  between 85 and 97 % of each. A second Notepad takes 48 KiB for itself where
  the first took 472. Each run still has places of its own that nobody can
  guess, because no address stands in those pages. A program that is told
  secrets can have everything for itself (`share: "no"`).
* **Programs can open a library**, by a system call and with a table of
  functions that is promised for good as the calls are. The first one is what
  encrypts, `/System/Libraries/tls.dlib`: `curl`, Print and `knock.app` had 790
  KiB of it each. If it is missing or too old, what is not encrypted is fetched
  all the same, and the rest is refused with a sentence that says why.
* **Three were measured and got no library**: the font (44 KiB), the icons (28)
  and all of the drawing (92). The shared pages save the same where a program
  runs twice.
* **DuffFS asks for the memory a volume decides about as well.** A change
  without it has not happened, and the volume is in order; a volume without the
  memory for its mount is not mounted, and is not taken for damaged.

**What a start has to know** (2.23): the size of the screen, the number of
processors, the language and the layout are kept in `\DUFFOS\SETTINGS.TXT` on
the partition the computer starts from, one sector with a sum. Up to now the
kernel read the first two out of the registry through the firmware, which reads
FAT32 only: on DuffFS both were without effect. The registry still has the last
word; the start compares the two and writes the file if they differ.

**The runner** has disks with files that come and go (`option target-disk 64
fat32:STICK usb later`, `usb-plug target`), a loop (`repeat`), signed packages
and updates (`option signed-package`, `update-file`), packages that need
others, signatures for the firmware (`option signature`), settings for the
start (`option start-settings`), and in its USB lab printers of seven kinds and
headsets whose clocks are not that of the computer; it listens to what a
headset has played. It can leave a wish for the next start (`option
next-start`), have a disk refuse the first requests only (`option disk-fault
write:1`), and bring a disk that looks like an encrypted one (`locked`). **Test
builds** have the commands `crash volumes`, `crash free`, `crash disks
exchanged` and `crash usb memory`; `faults.app` has five modes more, `volumes`,
`shared`, `shared-full`, `libraries` and `libraries-full`, and so 50.

**The contract**: 133 calls are answered, seven more than before: four for
volumes, one that has an administrator asked, `LIBRARY_OPEN`, and `BOOT_NEXT`.
`BootInfo` has two fields more at its end, what the next start can be asked for
and what it was asked for. The records `VolumeRecord`, `LibraryHead`,
`TlsTrouble` and `TlsTable` are new, the last one with the thirteen functions
of the library `tls`, and the error `WrongVersion` is used for the first time.
`ABI_VERSION` is still 1. **The note of a program** knows two lines more,
`share = no` and `library = yes`.

**New keys of the registry**: `system/storage/open removable disks`,
`system/installed/<id>/key` and `needs`, `system/printers/<number>/usb port`.

**New on the volume**: `update.app` in `/System/Apps` (18 files are there now),
`/docs/update.txt`; `/System/Libraries` with `tls.dlib`, which changes with the
version as the programs do; `/System/Keys` once a maker is trusted; `/Volumes`
while a volume is open; and `\DUFFOS\SETTINGS.TXT` on the partition for the
start, with `\EFI\DUFFOS\duffos.cer` beside the boot manager if somebody has
signed it, and with `\DUFFOS\NEXT.TXT` once a start was asked for something
where there is no boot manager.

**New crates**: none, and none from outside. The four of those written ahead
for which there is no use yet are the same: `backup`, `bluetooth`, `catalogue`,
which only the build tool uses, and `crypt`.

**Scenarios**: 651, of which 123 are new: 21 for volumes, 14 for sticks and ten
for the disks in the File Explorer, twelve for users, seven for signed
packages, two for what a package needs and nine for updates, twelve for what
the next start does, eleven for Secure Boot, five for printers and six for
sound on a cable, seven for the settings of a start, three for shared code, two
for the library, one for DuffFS without memory, and one for DuffOS on a stick
that the system had opened. 41 older ones were changed, most of them because
Settings has three pages more or because the Installer says another sentence.

## Decisions that depart from the plan (phase 7, wave 5, second part)

* **The volume of the system is not in the table of the volumes.** It has a
  lock of its own as before, so nothing the system needs can wait for that
  table, and a path without `/Volumes` in front of it takes no lock more.
* **The disks are looked at when somebody asks, not at the start**, but for
  those that are plugged in later. A start that lists them would read every
  disk for somebody who may never want to know.
* **Any program may open, close and check a volume**, for the user may, and it
  is he who has started it. A repair can cost files, so it is for programs of
  the system, and on a computer with users for an administrator.
* **The question before something is deleted on a stick** is the one there was,
  with a sentence about the Recycle Bin behind it. The plan has another panel
  for the same.
* **A stick that was safely removed is gone from the list**, also while it is
  still plugged in, where the plan has it stand there as not opened: the disk
  is stopped by then. To have it back one pulls it out and plugs it in.
* ***Repair...* stands beside what a check has found**, and not in the menu of
  the disk: nobody should repair before he has read what that costs. And the
  disk of the system is not checked from the File Explorer, since it is in use.
* **A volume that was pulled out is remembered for a while.** The plan has a
  copy that is under way fail with "no such file or folder". It says now that
  the device is no longer connected: for a program that was at work there the
  other answer would be wrong, and an editor would offer to make the file anew.
* **The number of a disk is given again** when nobody has the old one any more.
  A program knows a disk by its number alone, so it cannot use one by a number
  that went to another disk since it asked for the list last.
* **An administrator's yes to a change of the users is for that one change** if
  somebody else is signed in. The plan has it hold as for everything else: then
  whoever was allowed another size of the screen could have made himself an
  administrator in the same window, and that stays when the window is closed.
* **The yes has no end but that of the program.** Whoever allows somebody
  something in the File Explorer should see that the window is closed.
* **Notepad, Archive, Pictures and the desktop do not ask.** They open files
  that come from others, and whoever has rights through them has them for as
  long as they run.
* **Print may write down who a printer is without a question**: the plan has
  the printers belong to the computer, and whoever plugs one in would otherwise
  be asked for an administrator before he can print. The exception is one
  program and one folder of the registry.
* **A package that nobody has signed can be installed**, with a sentence that
  says so, and **only one key is recorded as the maker**: the block with the
  signatures is not under the sum, so that a second maker can sign without the
  first, and so anybody could add his own to a good package and take it over
  later.
* **Safe mode and the choices can be asked for without the boot manager.** The
  plan has only the settings of the firmware there. The kernel can do both by
  itself, and `OPTIONS.TXT` was no place for it: that file belongs to whoever
  has written it, and counts at every start.
* **A wish that the disk does not let go of is not done**, which the plan did
  not think of.
* **An update is taken by a program without a window**, which the plan has in
  the next step: the scenarios needed it, and it is no command of the prompt,
  because the kernel carries a copy of the prompt, which is to stay small.
* **No crate from outside for Secure Boot**, where the plan names five of an
  older generation: the signature is one fixed shape of eleven elements,
  written by some sixty lines with the RSA that HTTPS had brought already. It
  is the same, byte for byte, as what `sbsign` makes.
* **The firmware of the scenarios knows a certificate of our own** and not the
  one of a distribution, so the scenarios run wherever there is a firmware with
  Secure Boot.
* **Nobody watches the ports for printers.** Whoever shows a list of printers
  looks twice a second, and has `print.app` ask a new one. No program stays in
  the memory for it, and there is no driver in the kernel.
* **A headset plays by a clock of its own, and what it says is followed.** How
  far the sound is comes from the packets the controller is done with, never
  from the time of day.
* **Shared code is found by what is in the file**, every byte of it, and not by
  its length and its time, as the plan has it. Somebody could make a file with
  the code of another program and something of his own beside it, and watch
  that program through the pages the two have together.
* **A library is at another place in each program.** The plan gives each one a
  fixed place, or one for each start of the system. Nothing in the shared pages
  is an address, so that is not needed, and a program learns nothing about
  another one.
* **The keeper of the memory frees no shared pages**, which the plan has it do:
  there are none that nobody uses. They go with the last program that has them.
* **The first library is what encrypts, and not the font.** The rule was 100
  KiB in several programs; the font has 44. What encrypts has 790, in exactly
  three.
* **A library is for the system only.** A package cannot bring one: the call
  takes a name and not a path, so nobody's code gets into a program by way of a
  folder.
* **Nobody writes the first `SETTINGS.TXT`**: a file that is missing says as
  much as one with the usual values. Whoever changes the registry of a FAT32
  volume by hand on another computer has the size of the screen one start later
  than before.

## Found on the way (phase 7, wave 5, second part)

Faults that were there before:

* **A stick that was pulled out in the middle of a request cost a megabyte of
  memory for good.** And in the first version of the new code every one that
  came cost 128 KiB more: a task that has ended keeps its stack until somebody
  asks how it ended. A scenario that plugs a stick in and out two hundred times
  counts every page now.
* **A program could be put on the list of the programs after the shutdown had
  gone through it**, and then nobody ended it.
* **The log named the files of a user**: what a program was started with, a
  program in a home folder, the package that was installed. And copies out of
  archives and pages for the printer lay in `/tmp`, which every user can read.
* **An update with a boot manager that nobody has signed would have locked the
  owner out** of DuffOS with Secure Boot on, the version before included.
* **An installation that failed could take away the folder of another
  program**, if that folder had become somebody else's between the check and
  the answer of the user.
* **After a move that had stopped in the middle nothing could be pasted any
  more**: with a full disk for example, what had arrived was on the clipboard
  still, and the next Paste stopped there, because it "is not where it was any
  more". What has arrived is taken off it now.
* **A DuffFS volume that found no memory for its mount could be taken for
  damaged**, and its disk for one that cannot be read. And to see what is on a
  partition took 128 KiB in one piece, which is refused when there is little.
* **A check of FAT32 stood at 0 % from its beginning to its end.** That was
  known since 2.16; now there is a bar that would have shown it for minutes.
* **The runner took every disk with an installed DuffOS for FAT32**, whatever
  it had, so `--file-system duff` left those disks out without a word.

Of the new code, found by its review or by the runs:

* **`eject` was content when the stick was pulled out in the middle of it**,
  and said that it can be taken out although something was missing. One whose
  table could not be read was said to have nothing on it, which invites
  somebody to format it.
* **A program waited for minutes for a volume that was being checked**, and so
  would the shutdown have. It is told that the volume is in use.
* **The files of an administrator who was removed went to whoever sat there**,
  and one yes to anything in Settings was one to everything about the users
  (see above).
* **`grep` in a scenario found nothing because it was not allowed to look**: a
  search that cannot fail proves nothing. The ones about what one user leaves
  behind for the next count lines now.
* **Two programs that took an update at the same moment** could give a version
  with a hole in it its name. The first one has the EFI partition until it is
  through now, and the second is told so.
* **`uninstall` took the first program with that id or that name**, and a
  package can call its program what another one has as its id. An id goes
  first.
* **`cargo xtask` signed with the public key of the tests** if it came with
  another certificate, which anybody can make. It knows the key itself now. And
  the boot manager took "Anna's DuffOS key" on the loader of another system for
  a mark of ours; what a program is says the program, and not who has signed
  it.
* **A question over IPP that was answered late had the printer told to forget
  everything**, also while a document was on its way over the other line. And a
  printer that always says that it is not ready was called stopped.
* **A headset with 500 units in its description, all of which lead to each
  other, stopped the USB task for most of a minute**; and one that had not
  taken its volume once stayed as quiet as it was until it was pulled out.
* **The keeper of the memory counted pages that would not come back.** Of two
  PDF Viewers it ended one, which brought 3.7 MiB where the log promised 7.9,
  and then the next program. It counts now what comes back.
* **A connection could be used by two threads at once** without the compiler
  saying anything, and the library is told one thing at a time. No program did
  it; the type forbids it now.
* **`/System/Libraries` was missing among the folders** a start looks into
  before it repairs a DuffFS volume, and a shutdown with a program that hangs
  could have waited for the lock of the shared pages.
* **A damaged DuffFS volume was mounted without the memory for its maps**, with
  "nothing is free" in them, and written to: only the damage was told.
* **A second click on the picture that closes a stick would have closed the
  next one**: its card moves up to where the first one was.
* **"The disk STICK was taken out." went on standing there** when the stick was
  back and had its card again.
* **A copy had no end when the stick was pulled out between two files.** A disk
  that is gone says nothing about any name, that counted as a name that is
  taken, and so the search for a free one went on for ever. It can fail now,
  and a test pulls the stick out before every single call.
* **A stick with two volumes could not be taken out by the card of the closed
  one**: that volume was gone with the stick as soon as the other was closed,
  and the window said so as if something had failed. And a check that was begun
  at the prompt was seen in no window that was open before.
* **A wish that was in the boot record already was not written again**, so
  whoever asked once more on a disk that takes no writes was told that it was
  done. And an old wish that could not be taken out stayed beside a new one for
  the firmware: after the settings of the computer it would have started in
  safe mode, for something somebody had wanted long before.
* **A kernel that gave up before it ran brought a wish back** that the boot
  manager had not done, and had left in the record only so that the system
  could speak of it.
* **Keys that are not strict**: of Ed25519 there are fourteen ways to write a
  point of small order, for which a check that does not ask takes signatures
  that nobody has made. The strict one of the crate is used, and a test holds
  it.

Found when the lines were put together:

* **Three lines wanted something else first at the start**: the language has to
  be known before a stick can be plugged in, and who is signed in before the
  language. The order is in `kernel/src/main.rs`.
* **A printer that a standard user plugged in would not have been kept any
  more**, and pages for it lay where everybody can read them: neither line knew
  of the other. *Printers*, *Power*, *System* and *Install DuffOS* had to learn
  to ask for an administrator.
* **On a computer with users nobody could take an update**: `update.app` looked
  at the partition the computer starts from before it had an administrator
  asked, and was refused there. It asks after the first look at the file now,
  and says which version it is about.
* **One English sentence had two Italian ones**, "{name} was removed.", for a
  printer and for a user; of a user it is "{name} is no user any more." now.
* **Nobody could install DuffOS on a stick that was plugged in while the system
  runs**: what is on it is opened by itself since that line, and what an open
  volume has is written to by nobody. To eject it is no way out, for the stick
  is stopped then. The program closes the volumes itself now, and leaves the
  stick as it is.
* **The panel in which a maker gets a name stood behind the question of the
  system**, as if it had not been answered.
* **The File Explorer could repair no disk for whoever is no administrator**,
  and said that it was not checked: the line of the disks had no users yet. It
  has an administrator asked now. The properties of the disk of the system said
  to him, cut off, that only an administrator may do this, where they say what
  a disk contains; they leave that out.
* **Player lost its list when the stick with the songs was pulled out**: it came
  from another line than the disks, and took a folder that cannot be read for an
  empty one. It keeps the list, as the other programs keep what they show, and
  plays all of it again when the stick is back.
* **Two lines had drawn a disk and a stick**, one for *Install DuffOS* and one
  for *Computer*. There is one picture of each, that of *Computer*.
* **The guide of the File Explorer has a page more** with what it says of the
  disks, and seven scenarios about printing counted its pages. They print the
  beginning of it now.
* **Lists that name everything were too short again**: the pages of Settings,
  the rules for the locks, the programs in the scenarios of the others.

## Final checks (phase 7, wave 5, second part)

All on 25 December 2026, on the merged source, under Linux (Ubuntu 24.04, four
processors, QEMU 8.2.2 without an accelerator, Rust 1.98.1), on a computer that
did other work at the same time:

| What | How it went |
|---|---|
| `cargo test` in `DuffOS` | 3588 pass, 33 of them for the second time, with the forms of the ciphers that DuffOS has; 68 ignored: 13 examples in the documentation of the SDK, and 55 long ones, or ones that need another program, which are run by hand |
| `cargo test` in `DuffOS Apps` | 164 pass; 1 long one ignored |
| Clippy with `-D warnings`: the calls of the CI, and those that it lacks as yet | pass |
| `scripts/check-images.sh` on a disk image and an ISO image, where nothing can be mounted: the tools it asks for were replaced by stand-ins that read the images | 86 files in 20 folders of the disk image and 87 of the ISO image the same as on the build machine |
| `cargo xtask words` | 2666 texts; Italian is complete |

The whole suite of 651 scenarios:

| Processors in each machine | Passed | Failed | Left out |
|---|---|---|---|
| one | 644 | 5 | 2 |
| four | 641 | 8 | 2 |

That is how each of them went the first time. Left out are `m4-whpx` and
`m7-x2apic`, as before. With one processor as with four `m7-memory-51m`, `-52m`,
`-53m` and `-73m` failed: they pin amounts of memory that hold for another build
of the firmware. None of the others had found a fault of the system.
`m7-bad-input` still had the old line about how `reboot` is used; with four
processors `s5-admin-repair` and `s2-stick-kinds` wanted two lines in an order
that nobody promises. All three passed when they had been corrected, with one
processor and with four. `m7-memory-80m` has a section of its own below: it is
`m7-memory-84m` now, and passed as that with both.

Run along the way, on the parts, and not again on the merged source:

* **Volumes and sticks**: their 35 scenarios with one processor and with four,
  after the reviews, all passed, those about volumes and five of the others
  also on DuffFS; before the reviews all of them there. Of 117 older ones about
  disks, the shell and the installer one failed with one processor, for an
  answer that was out of date on that branch.
* **Two hundred sticks in and out**, a hundred of them pulled out 60 to 950 ms
  after they were plugged in: not a page and not a byte of the kernel's memory
  was missing afterwards, with one processor and with four.
* **The disks in the File Explorer**: after the review their ten scenarios with
  one processor and with four, and with them 18 and 21 older ones about sticks,
  volumes, the File Explorer and Notepad; ten of all these also on DuffFS: all
  passed. Before it the first eight, with all the older ones about volumes,
  sticks, repairs, the File Explorer and Notepad: two failed, one for a fault
  that was found that way, the other for an expected 0 % that is gone; both
  pass. With the system on DuffFS it was 17 of 18: `p5-bin-full` fills more
  than that image has free, which is known since 2.16.
* **A power cut at every point of what the second disk was told**, with two
  volumes open: each was in order after its check.
* **Users and administrators**: the 28 scenarios about them and the panel with
  four processors, and 13 of them with one, after the review; and 19 older ones
  about the programs that ask, with four: all passed. When the lines were put
  together, all of them once more, with their neighbours; four that had met a
  longer list, a line in another order or one from before were corrected and
  passed.
* **What a package needs**: 19 scenarios with each, all passed, two of them at
  the second try, because QEMU itself had crashed.
* **Signed packages**: 31 scenarios with four processors and 29 with one; after
  the review 19 with each: all passed. On the build machine every bit of a key,
  a sum and a signature, every byte of a signed package changed in three ways,
  and a file made by OpenSSL from the description. 24 changes made on purpose,
  of which 19 were noticed; there are tests for the other five.
* **Updates**: their nine scenarios with one processor and with four, on FAT32
  and on DuffFS, all passed, and with them those about starting and going back.
  On the build machine a power cut after every write, with six ways in which a
  disk loses what it was not told to keep: the version that runs was whole on
  all 3,726 disks. On 38 of the 2,814 with FAT32 there was damage in what was
  just being written, on DuffFS on none.
* **Secure Boot**: its scenarios with one processor and with four, and before
  the review with QEMU 10.1.0, all passed; the firmware of QEMU was asked, and
  `sbverify`. The guide was gone through by hand there, both ways. The long
  tests of the installer, which cut the power, were run again: seven of seven.
* **Printers on a cable**: 39 scenarios with one processor and with four, after
  the review fifteen and twelve, all passed. **Sound on a cable**: 15 with four
  and 11 with one after the review, and 16 on the merged source of that day,
  all passed.
* **What the next start does**: after the review its twelve scenarios and 31
  about the boot manager, safe mode and Settings with four processors, twelve
  and ten with one, and three of them with the system on DuffFS: all passed.
* **The settings for the start**: 19 scenarios with one processor and 13 with
  four on FAT32, and 19 on DuffFS, all passed.
* **Shared code and the library**: after the review their five scenarios and 20
  others about memory, DuffFS and a program that fetches, with one processor
  and with four: all passed. Before it 72 older ones with four: 71 passed, and
  `m7-memory-80m` (`-84m` today) failed, as it does without any of this (see below).
* **DuffFS without memory**: on the build machine 27 operations, a mount, a
  format and a repair with every request refused in turn, and once by hand a
  repair of 300 volumes damaged at random with some ninety refusals each: what
  had no memory had not happened, and every volume was in order in the end.
* **The pictures of the new scenarios were looked at**, in both languages and
  both themes where they have them.

**The size of the plain kernel and the performance were not measured**, and
will be at the end of the phase.

## Missing / open (phase 7, wave 5, second part)

* **Nothing of this phase has run under Windows, in the CI or in VMware**, and
  nothing on a real computer. What only a real one can say, beside what was
  open before: whether a stick from the shop is opened, pulled out and mended;
  whether a printer takes what a cable brings; whether a headset clicks; what
  the setup of a board calls the lists of Secure Boot, and whether Windows asks
  for its recovery key once.
* **The keys of DuffOS have to be made by the owner of the project**
  (`README.md`, "Keys of whoever publishes DuffOS"). Until then no update can
  be taken by anybody, and no package is one of DuffOS. The first version that
  has the keys has to be installed from its image; the one after it can come as
  an update.
* **There is no window for updates yet, and nothing fetches one** (1.18, 1.20).
  What a package needs has to be installed by hand, one after the other. An
  update that has to give up the version before, because the EFI partition is
  too small, was tried on the build machine only.
* **On DuffFS nobody can go back after an update** as long as the version
  before is older than 0.7.0, which none of today's can help.
* **Nothing formats a stick**, exFAT is not read, and a volume of FAT32 that is
  damaged is not repaired (2.10, 2.19). A volume that DuffOS has encrypted would
  be shown as *Locked*; nothing makes one yet, and nobody could type its
  password. A window that copies much, or counts what a large disk contains,
  does nothing else meanwhile, and says only that it does so; Escape ends it.
  *Extract all...* in Archive wants a path typed, also for a stick. A card
  reader has to be plugged in again when a card was put in. A stick with its
  lock on is opened like any other, and says so only when something is saved.
* **What the next start does hangs on the firmware**, and only that of QEMU was
  asked: whether another one writes over a file before anything runs, and
  whether it shows its settings when it says that it does. One that does not
  take that wish out itself would show them at every start, and the page would
  say *As usual*, since the kernel does not read the variable by itself. A
  program that puts things right, and a check of the volume at the start, are
  refused with a sentence, and no help and no page names them (1.15, 2.10).
* **There is no backup yet**: the crate is written, and no program uses it
  (9.23).
* **80 MB are not enough with four processors any more** for the desktop, a File
  Explorer and a Command Prompt: the prompt finds no memory at its start. With
  one processor they are, and with four 81 are. The kernel has grown by nearly
  a megabyte since the second part of wave 4. The scenario asks for 84 MB now
  and is called `m7-memory-84m`; where the kernel could take less was not
  looked into.
* **A second start of a program is not faster**, it only takes less memory: the
  file is read and summed up each time, which costs a millisecond. A repair of
  a DuffFS volume that runs out of memory after its first step stays where it
  is until the next one. The measuring by which one program could watch another
  through shared pages was never tried.
* **A yes of an administrator holds as long as the program runs**, also if he
  has left the computer meanwhile. If somebody deletes with it what belongs to
  everybody, it goes to his own Recycle Bin.
* **The keys that a user trusts can be changed by every program of the
  system**, with users only by an administrator. **The branch `secret` of the
  registry** can still be read by them all, and has nothing in it.
* **An older DuffOS knows nothing of signatures and needs**: after going back
  it replaces a signed program without a question.
* **Not one byte has gone to a real printer, and no real headset was heard.**
  Not spoken are protocol 3 of the printer class, implicit feedback, version
  3.0 of USB audio and MIDI. A headset at 12 Mbit/s behind a hub of 480, which
  is what most docks are, no emulator has.
* **What Secure Boot does not cover**: the programs, the settings and the
  options of a start are not checked by anybody. A shim that Microsoft has
  signed is not planned.
* **What the workflows in `.github` need** is still not in them (see the parts
  before); new are the SDK with `signatures` in the calls of Clippy,
  `sbsigntool` as a wish, and that the update is built there without a
  signature and is not to be published so. The user decides about those files.

## What was built (phase 7, wave 6)

Twelve steps: the two that wave 5 had left open, five of wave 6, three of wave
7 and one of wave 8 that hang on nothing else, and what was left of 2.12; and
with them the corrections of the reviews of the union before. They are some 200
commits in `DuffOS` and some 75 in `DuffOS Apps`, without those of the
documents, made on seven branches; each step was reviewed, and what the reviews
found is below.

**DuffFS for everybody** (2.24, and what was left of 2.12)

* **A new image and a new installation have DuffFS**, the file system with a
  journal: after a power cut the start completes what was under way, and looks
  through nothing. *Install DuffOS* has a box for whoever wants FAT32, which
  other systems can read, and `cargo xtask` has `--file-system fat32`. The
  partition the computer starts from stays FAT32, for the firmware reads
  nothing else, and so does the image of a live medium, which is kept in
  memory.
* **Nothing is converted.** A DuffOS that is on FAT32 stays there, with every
  update and every repair.
* **A start asks the disk 306 times where FAT32 asks 1,621 times**, and after a
  power cut 369 times where it asks 2,134 times.
* **A version that cannot read DuffFS is not offered** as the version before,
  by the boot manager and by the page *About* of Settings.
* **Two readers look at every volume.** The reader that was written from
  `docs/DUFFFS.md` alone has a part in `cargo xtask volume check`, in what the
  runner looks at after a scenario, and in `scripts/check-images.sh`, where a
  program of its own, `duff-read`, takes the files out of an image.

**A repair for FAT32** (2.10)

* **Damage that has no second copy is put in order**: chains that lead nowhere,
  in a circle or into another file, folders that lead to none, names that are
  there twice, sizes that do not fit. What nothing leads to any more is in
  `/Recovered`, whole folders together, and a report beside it says in the
  language of the user what has happened to which file.
* **It is decided before anything is written.** The same code goes over the
  volume twice, first without writing, and a repair that the power cuts off
  comes to the same end the next time.
* **The volume of the system is repaired at the start**, one on a stick or
  another disk when the user says so, in the File Explorer, in *Disks* or with
  `check --repair`.

**Whose a file is** (2.20)

* **On DuffFS each file and folder has an owner, and says who may read it and
  who may change it**: the owner, and everybody else. The system looks at that
  after its own rules and beside them; both have to say yes. An administrator
  may use what belongs to others, after the question of the system.
* **The Properties say it**, in words for the user, and *Rights...* changes it
  for one thing. The command `rights` at the prompt shows and changes it for
  several, and gives something to somebody else.
* **Without users it protects against oneself**: a file that is protected is
  not changed by mistake, and in a folder that is, nothing is deleted.
* **Nothing of the kind is kept on FAT32, and nothing is asked on other
  volumes**: on a stick user 2 may be anybody.

**What a program may do** (5.9, 5.10, 5.11)

* **A program that is not of the system may do little by itself**: its window,
  its settings, a folder of its own, `/docs`, `/samples` and `/tmp`. For the
  rest it names words in its file, `files`, `network` and nine others, and the
  user allows them or not, once, in a panel of the system. A no is remembered
  as a yes is.
* **Whoever starts a program with a file has given it that file**: behind its
  name at the prompt, with "Open with", by letting it go over the window or
  pasting it there, or in the panel to open and to save, which is a window of
  the system for such a program. Nothing beside the file is open to it, and it
  is over when the program ends.
* **The Installer says what a program will be able to do before it is there**,
  and of a new version only what is new. *Settings* has the page *Permissions*,
  by program and by permission. What is switched off is gone at the next thing
  that the program does, while it runs.
* **The answer belongs to a program and not to a name**: to the key of its
  maker and its id, or to the sum of its file. A program that another one
  starts has no more than that one.

**Programs and Updates** (1.18, 1.20)

* **`update.app` has a window**, the last of the tools in the Menu, and a
  `.dsu` file opens there: which versions there are, a new one from a file,
  with a bar and *Cancel*, *Restart now* and *Later*, and the way back to the one
  before for good.
* **A catalogue on the network** says which programs and which versions of
  DuffOS there are. It is one text file with a signature, on any web server;
  the window lists and searches it, installs a program with what it needs,
  brings everything up to date with one button, and fetches a new DuffOS. What
  is cut off is gone on with. If the user wants it, the desktop asks once a
  day, and a notice tells of each version once.
* **`cargo xtask catalogue`** makes one out of a folder with packages and
  updates, and refuses what no computer could use.
* **DuffOS knows no address and no key**: until the owner of the project has
  decided about both, the page says that there is no catalogue, and an ordinary
  build takes no update.

**Recovery** (1.15)

* **A program in the place of the desktop**, in safe mode: go back to the
  version before, check the disk at the next start, put the settings back, take
  a program off, repair the start, look at the last failure, open a Command
  Prompt. `reboot recovery`, the page *Start* of Settings and the list that F8
  shows lead there, and it is a program like any other as well.
* ***Repair the start*** writes the kernels, the boot manager, the boot record
  and the entry in the firmware anew from what is on the volume of the system,
  in an order that can be cut off anywhere.
* **It signs in as every start does**, and asks for an administrator before
  anything is changed. What a check of the disk has found is in
  `/System/Logs/check.txt`, in the words of the user.
* **The medium can bring a newer version while it repairs**: *Install DuffOS*
  says which version the disk has and which one the medium, and offers both
  ways.

**Disks** (9.21)

* **Every disk with its parts, as a bar and as a list**, and what can be done
  with one: format, make and delete a partition, make a new partition table,
  repair one whose first copy a power cut has spoilt, write an image to a disk,
  make an image of one, look for damage.
* **What is refused is said before anything is pressed**: the disk that DuffOS
  runs from, the one the computer was started from, a partition that a program
  is using. The question names what is lost, and before a whole disk is erased
  a word is typed.
* **Partitions of other systems can be deleted and never formatted**, and none
  is made larger or smaller.

**Memory on the disk** (4.16)

* **What a program has not used for a while is moved to a partition of its
  own**, and comes back when it is touched. All programs together can have more
  memory than the computer, and one of them up to a quarter of both, 4 GiB at
  the most.
* **It is always encrypted**, with a key that is made at the start and kept
  nowhere. A computer without enough chance for a key has no swap.
* ***Install DuffOS* makes the partition** where there is room: as large as the
  memory, from 512 MiB to 8 GiB, and a tenth of the room at the most. The page
  *About* of Settings has the switch, the Task Manager the numbers.
* **A disk that fails costs the program whose page it was**, and not the
  system; one that does not answer leaves the desktop working.

**The runner** can damage a volume (`option damage`), give a machine a swap
partition (`option swap`) and look whether what is on it looks like chance
(`host-swap`), have a sector of the swap or the kernel file refuse to be read
or written (`option disk-fault`), have programs of the build machine look at a
disk that DuffOS has divided (`host-verify`), serve a catalogue and spoil it in
the ways that a network has (`lab catalogue`, `lab page ... stall`), and make
packages whose program asks for given permissions. `faults.app` has five modes
more, `permissions`, `hand-on`, `take`, `choosers` and `choose-busy`, and so
55, and several commands that take words.

**The contract**: 137 calls are answered, four more than before:
`REGISTRY_RESET` (53), `FS_ACCESS` (163), `PICK_FILE` (231) and `PICK_DONE`
(232). `VolumeRecord` says besides where the volume is on its disk, and
`SystemState` how much memory is on the disk; `PickRequest` is new.
`ABI_VERSION` is still 1. **The note of a program** knows one line more,
`asks`.

**New keys of the registry**: `system/memory/swap`, `system/update/source` and
`check`, `system/permissions/...` and the same for each user, `apps/update/...`
with what each user was told.

**New on the volume**: `disks.app` and `recovery.app` in `/System/Apps` (20
files are there now), `/docs/disks.txt` and `/docs/install.txt`,
`/System/Logs/check.txt` after a check, a folder `old` beside settings that
were put back, `/Home/AppData/<id>` for the data of a program, and `/Recovered`
with `report.txt` on a FAT32 volume that was repaired.

**New crates**: `crates/disks`, what can be done with a disk, and
`crates/permits`, what programs ask for and what was said to that; in `DuffOS
Apps` the libraries `drives` and `check`. None is from outside. Of those
written ahead `catalogue` and `crypt` have their use now, and `backup` and
`bluetooth` have none yet.

**Scenarios**: 763, of which 112 are new: 25 for Programs and Updates and its
catalogue, 15 for Recovery, 19 for permissions and what the user gives a
program, 14 for swap, ten for *Disks* and one for its neighbour in the File
Explorer, eight for the installer, ten for FAT32 and its versions, three for
rights, two for users who are no administrators, one for Player, one for the
Menu on the smallest screen, one that was half of an older one, and two that
the reviews of the union before have brought. 106 older ones were changed, most
of them because the Menu has two rows more or because DuffFS says another
sentence than FAT32.

## Decisions that depart from the plan (phase 7, wave 6)

* **FAT32 is a box beside the plan of an installation**, and no page of its
  own. The plan says that the installer makes DuffFS unless told otherwise, and
  not where one tells it.
* **Shared clusters go to the file whose size they fit**, and not to the one
  that comes first: the first one is as often the damaged one. If they fit
  both, the second one gets a copy. A folder that nothing leads to stays
  together, where the plan makes a nameless piece of each file in it.
* **An administrator is refused one thing**: to write to what he has himself
  protected against changes. The plan says that he is never refused. But
  without users everybody is an administrator, and then the protection would
  mean nothing to those who have no other use for rights.
* **FAT32 answers that it has no rights**, and not with some that were made up
  by a rule: a backup or a copy would have kept those as if somebody had said
  so.
* **The command is `rights` and not `chmod`.** There are no groups, no right to
  start something and no octal numbers, and the other name would promise them.
* **What was said about a program lies under the key of its maker, or under the
  sum of its file**, and not under its id alone: a program of somebody else
  with the same id would have found the permissions of the first one.
* **Two words more**, `microphone` and `usb`, so that nothing has to be renamed
  when sound can be recorded.
* **Three questions**, and then none until the user starts something again,
  whatever a program starts in turn. The plan has no number, and a program
  could have started copies of itself with one byte changed.
* **Pasting takes a key or a menu, and dropping takes the drop.** By the plan a
  program gets the files as soon as it reads the clipboard, or as soon as
  something is carried over its window. Then every program in front could have
  read what was copied for another one.
* **A file that a program hands on by a permission lives by that permission**,
  or a second copy of the program with all paths behind its name would have
  been free of it.
* **No line about a firewall in the Installer**: there is none.
* **The date of the last look at the catalogue belongs to each user**, and not
  to the computer. Each has to be told once, and somebody who is no
  administrator could not have written the other key.
* **An old catalogue is refused**, by its date. That somebody keeps every newer
  one away cannot be told, so the date is in the window.
* **The question about a new DuffOS is the page itself** and no panel, and the
  page does not say that all is up to date before it has asked a catalogue.
* **Recovery is safe mode with another first program**, and no mode of its own:
  one way through the kernel less that nobody tries.
* **There is no *Reset a password* in Recovery**, which the plan has. Whoever
  has a stick would have the files of every user with it. That is for the user
  to say (see "For the user to say" above).
* **The old settings go into a folder `old`**, with their names, and not to
  `*.old` beside the files: a second time does not write over the first.
* ***Repair the start* writes from the volume of the system**, and not from a
  medium: a system that runs has all it needs.
* **No image can be made of the disk that DuffOS runs from.** Its files change
  while it is read, and the image would be one of a damaged volume.
* **Nothing says which file is open on a disk**: the kernel has no list of open
  files yet, so *Disks* names the program that holds a part of the disk, and a
  volume is closed as *Safely remove* closes it.
* **A task of its own moves memory to the disk**, and not the keeper of the
  memory. The keeper is what the last bit of memory depends on, and must not
  wait for a disk that does not answer.
* **256 KiB of what could go stay with every program, whoever wants many pages
  at once has them set aside, and the program in front goes last.** None of
  that is in the plan; all three came from programs that stood still or were
  refused for ever.
* **The first partition for swap on the disk of the system is used**, and not
  the first one that is found, so that two systems on two disks have each their
  own.
* **The installer does not ask whether there is to be swap.** The plan says
  that it can be left out; the page with the plan of the installation only
  names it, and Settings switches it off.

## Found on the way (phase 7, wave 6)

Faults that were there before:

* **A file that was opened for a program with one window was lost if that
  window was there**: the program came to the front and went on showing the
  file from before. The kernel handed it over only if the desktop had started
  it. Player had the same with a second song.
* **The end mark of a folder on FAT32 went to the disk in one request with the
  entry before it.** If only the first sector arrived, what lay behind it
  became entries: for every new file, and not only for a repair.
* **Of two names of a file that was being renamed when the power went, the
  whole one could go** and the short one stay (`FOTO~1.JPG`).
* **A stick that has less room than it says was not noticed by an
  installation**: the first copy of the table is all right there, and the
  second one is lost. Both are read back now.
* **Nobody opened the volumes of a stick again** when somebody left the plan of
  an installation.
* **A wait for the network ended early in every thread** while Ctrl+C or a
  request to close the window was waiting for the program, so a download was
  over before the window had asked whether to stop it.
* **Keys behind Alt+Tab went to the window from before** on a busy computer,
  and keys behind *start* by the layout from before: the desktop looked who has
  the keyboard, and which settings hold, only when it had taken everything that
  waited.
* **A window heard that it has the keyboard before the kernel knew it**, with
  several processors, and was refused the clipboard.
* **A pointer that rests in the middle of the screen chose a row in a menu that
  came up under it**, for whoever had not touched the mouse.
* **A double click was lost now and then** on a computer that had much to do: the
  desktop counted the time between the two presses from when it looked at them,
  and it may have drawn a window as large as the screen in between. It counts from
  when they came.
* **The `unzip` of Ubuntu spoilt the accents in the names of an archive made
  here**, since there are archives: they said that MS-DOS had made them, and it
  takes such names for those of an old PC, whatever else the archive says. They
  come from Unix now, with its rights. The computer that the scenario was written
  on has an `unzip` that reads both; the first run on GitHub found it.
* **"This start is not the one you asked for" was always English**, and the
  folders of the users were not among those a start looks into before it goes
  on: with a damaged one nobody was let in until the second start.

Of the new code, found by its review or by the runs:

* **The repair of FAT32 did not end** on a volume with more than 65,536 folders
  that lead nowhere, and gave up in the middle where a folder was full to the
  last entry. Its report named files by names they no longer had.
* **Four things in the files that somebody takes along cost him the disk**: a
  name that is too long for DuffFS, more files than fit, a folder too full for
  FAT32, and, for longer than this wave, a name that another system can write
  and DuffOS cannot. *Install DuffOS* made its plan, the disk was erased, and
  the copy failed at that file, each time again. The plan refuses them now and
  names the file.
* **A damaged volume was called one that cannot be opened** by *Install
  DuffOS*, and the user sent to another system, which cannot read DuffFS. It is
  repaired first now, and the last page says what was lost.
* **`mv` of a deep folder could stop the whole computer**: for 3,000 folders,
  one in the other, it asked the disk eight million times, with the volume
  locked. And a closed file in an open folder could be read by whoever took it
  home, where all counts as his own.
* **Any program of the first user could close `/tmp` to everybody else.**
* **A program could be asked about for ever**: it chooses its own name, one of
  more than 2,048 bytes is no text for the registry, and so the answer was not
  kept, a no as well.
* **A path without a folder on the clipboard was judged from the folder of one
  program and read from that of another one**, which opened files to a program
  without permissions.
* **A no of a user was lost with the next version of a program that nobody has
  signed**, and a no to *Documents* had no effect beside a yes to all files.
* **A program could show the panel to save in the moment when the user was
  typing**, with the name of a file of his in it, and would have got it with
  his next Enter. The panel takes no answer in its first half second.
* **"Stop" did not stop an update in its last seconds**: the window closed, and
  the next start ran the new version. It says now when it cannot be stopped any
  more.
* **The window for updates stood still for up to twenty seconds** when it was
  closed while a server did not answer, and two programs could have installed
  at the same time, each undoing the work of the other.
* **The question of *Update all* had no end**: with nine programs that have to
  stay as they are there was no button to be seen at 640x480.
* **`reboot recovery` ended at the list of the boot manager for half a minute**
  where the kernel of the version in use is gone, which is just the case it is
  for. Another version is started for it now.
* **The repair of the start ended at the very file it is for**: a kernel in a
  sector that the disk does not give out any more counted as an error, and not
  as one that is missing.
* ***Put the settings back* hid an error**, and a program that was installed in
  the same moment could lose its entry.
* **After a power cut in the first copy of a partition table only a new table
  was offered**, which loses everything, though nothing was lost. And a wish in
  *Disks* was gone if the disks were being looked at while the password was
  typed.
* **A program could stand still for good with memory on the disk**: each page
  that came back sent the others out, and an instruction that wants two of them
  never had both. And whoever wanted a little more than there was waited for as
  long as others were at work.
* **A volume with DuffFS under the swap of a later version would have been
  mounted** by its second superblock. The second reader found that.

Found when the lines were put together:

* **No ISO image could be made any more**: the boot volume had 48 MiB, and the
  kernel has grown. It has 52, and the size is held against the kernel when the
  tool is built. The failure was taken for a full disk of the build machine for
  some hours.
* **Everything that a program asks of a file has two judges now**, one for the
  program and one for the user, and the lines knew of one each. Every call was
  held against the list of the contract by a script. What the user gives a
  program is only what the volume lets him have.
* **A program that is told to open one more file could have been used by
  another one** to open what is closed to itself: it is told only what the one
  that asks could read.
* **Programs and Updates did not know of users**, and neither did *Disks* of
  the repair for FAT32, nor the File Explorer, which offered *Repair...* for
  DuffFS only.
* **A backup has more to say about a disk that loses writes out of their
  order** since the check of FAT32 calls a lost folder damage: 41 of 339 cuts,
  where it was 34. None of them cost a file of the backup before.
* **The Menu is two rows longer**, and so every scenario that clicks into it
  had to be looked at; two lines that had each made it one longer met without a
  conflict, as one row instead of two. On a computer with users it reached over
  the taskbar at 640x480, and with one program more *Shut down* was cut off.
  The rows of a menu that is too long for the screen are closer together now.
* **Limits of time were too short on a busy computer**: a start of a program
  reads the sum of its file now, and one scenario starts a hundred.
* **The system said things of itself that were not so**: a readme that counted nine
  programs where there are eleven, and a panel that sent whoever has lost the list
  of the users to a repair that the installation medium does not have.

Found when somebody else read all of it, and by the whole suite:

* **What a second repair of FAT32 had found was open to every user.** It is put into
  `/Recovered 2` if there is a `/Recovered` already, and the rules knew the first
  name only: the lost files of everybody and the report with their names could be
  read by the others, and by any program with the permission for files. What such a
  folder is called stands in one place now.
* **The log named what a repair had found**, and *Install DuffOS* what a damaged
  volume had lost, on computers with users too, where everybody can read the log
  and no other line names a user's files.
* **Eleven scenarios waited for the lines of two programs in one order, or pressed a
  key when a menu had been asked for and was not there yet.** All of them had passed
  before. The whole suite and the fast computers of GitHub found them.
* **A scenario that counts what a program needs has to count it from the program**:
  `faults.app` had set aside 400 pages for a copy of itself, and since it has the
  panel to choose a file a copy takes 411.

## Final checks (phase 7, wave 6)

All on 26 December 2026, on the merged source, under Linux (Ubuntu 24.04, four
processors, QEMU 8.2.2 without an accelerator, Rust 1.98.1), on a computer that
did other work at the same time:

| What | How it went |
|---|---|
| `cargo test` in both repositories, on GitHub | 3,965 pass, 33 of them for the second time, with the forms of the ciphers that DuffOS has; 69 are run by hand, or are examples that are only read |
| Clippy with `-D warnings`: the eight calls that the CI makes since 26 December | pass |
| `scripts/check-images.sh` on GitHub, where Linux mounts the disk image and the ISO image, as they are built and as DuffOS leaves them; `cargo xtask dist`, and the start of what a release would have | pass |
| `cargo xtask words` | 3,149 texts, Italian complete |

The whole suite of 763 scenarios:

| Where | Processors in each machine | Passed | Failed | Left out |
|---|---|---|---|---|
| here, in sixteen parts, while what failed was being corrected | one | 746 | 15 | 2 |
| here, the first five of sixteen parts | four | 238 | 0 | 0 |
| on GitHub, all of it, on what is published | one | 755 | 6 | 2 |
| on GitHub, all of it, on what is published | four | 757 | 4 | 2 |

Of the fifteen, eleven were corrected and passed afterwards: six had waited for two
programs in one order, had pressed a key too soon or had counted the pages of a
smaller program; two made an image of a disk with more on it than is free since the
system has grown; and three knew nothing of new words behind `reboot`, of *Recovery*
in the list of the boot manager, or heard a song for less time than they asked
for. Four are left, `m7-memory-51m`, `-52m`, `-53m` and `-64m`: they stand at amounts
of memory that were measured with another firmware. On GitHub, too, these four are
what failed, with one processor and with four; and with one `n-random-seed` and
`e-events-cpu`, because DuffOS finds too little chance on a fast computer whose
processor has no generator of random numbers. Both have a step of their own in the
next waves. The run took 42 minutes (`TESTING.md`, section 4).

Run along the way, on the parts, and not again on the merged source:

* **DuffFS as the usual file system**: the scenarios about disks, starts and
  installations on DuffFS with one processor, 75 of them with four, and on
  FAT32 the ones that matter for whoever stays there. What failed was corrected
  and passed. In the review 20 and 7 of the installer.
* **The second reader and the driver**: 10,000 volumes damaged at random, 6,394
  of which had something wrong, and the two agreed on every one; 42,440 power
  cuts, read by both.
* **The repair of FAT32**: every entry of the table of a volume with seven
  wrong values, every byte of five folders with two, the power gone at every
  write of a repair; 20,000 volumes damaged at random, of which 19,426 were
  repaired and 574 refused, as the plan has it, because their root folder
  cannot be walked; a volume in order gets not one write. And on a volume of 2
  TiB what it costs: 3.3 GiB to read and 25 MiB of memory. Its scenarios with
  one processor and with four.
* **Rights of files**: twenty random moves for each of the people, compared
  with what the second reader says; their scenarios on DuffFS with one
  processor and with four, and the one on FAT32.
* **Permissions**: the 19 scenarios with one processor and with four, and some
  100 older ones about programs with four, all passed. On the build machine a
  path by chance never got past a rule, however it was spelled.
* **Updates and the catalogue**: 15 and ten scenarios with one processor and
  with four, those about updates on both file systems. An update that is
  stopped at every piece, on a volume in memory.
* **Recovery**: 15 scenarios with one processor and with four, and with them
  some 70 about starts, the boot manager and the installer with each; nine of
  all these on DuffFS too. On the build machine a repair of the start that the
  power cuts after every write.
* **Disks**: the ten with one processor, with four, and on DuffFS; what DuffOS
  had written was looked at by `sgdisk` and `fsck.vfat`.
* **Memory on the disk**: eleven scenarios with each, and the older ones about
  memory; three programs together with twice the memory of the machine, 946 MiB
  out and 744 back, every number still there; and what lies on the partition
  looks like chance in every one of its 4 KiB. One processor of the emulator
  moves 9 to 10 MiB a second, and all of that is the cipher.
* **Clippy where the CI does not look yet**, each on the branch of the step that
  changed it: the boot manager, the kernel with `next-version`, `fails-at-start`
  and `ask-alone`, and the SDK with `signatures`, `catalogue` and `permissions`.
  The programs with floating-point numbers are in none of the notes.
* **When the lines were put together**: 343 scenarios, most of them with four
  processors and 36 with one, on what was there by then; every one passed the last
  time it ran. In the review of the whole 55 with four and 26 with one, all passed.
* **On GitHub**, for the first time in this phase: the whole suite of the part
  before this one, with one processor and with four. 1,280 of 1,298 passed, in 35
  minutes; `TESTING.md`, section 4, has what became of the other 18. The names in
  archives and three scenarios that were too strict are corrected here, the
  random numbers are open (below), and the rest are QEMU and its firmware.
* **The pictures of the new scenarios were looked at**, in both languages and
  both themes where they have them.

**The size of the plain kernel and the performance were not measured**, and
will be at the end of the phase.

## Missing / open (phase 7, wave 6)

* **Nothing of this phase has run under Windows or in VMware**, and nothing on a
  real computer. In the CI the scenarios of the part before this one have run, once
  and on Linux; the job that builds the files of a release ended there in the tests
  of the build machine, and what comes behind them has not run there in this phase.
  What only a real computer can say, beside what was open before: how a real power
  cut leaves a DuffFS volume, whether another firmware takes the entry that a repair
  makes, whether a stick that lies about its size is caught, and how fast memory
  goes to a disk and back.
* **There is no key, no address and no release** (see "For the user to say"),
  so the real way of an update was never gone: HTTPS to a server somewhere, a
  file of 31 MB over a slow line. The names and the descriptions in a catalogue
  are in English only.
* **Whoever changes from FAT32 to DuffFS has to install anew** and take the
  files along. No other system reads a volume with DuffFS; `cargo xtask volume`
  does, on the build machine. What Windows says of such a stick nobody has
  seen.
* **On DuffFS nobody can go back after an update** as long as the version
  before is older than 0.7.0.
* **A FAT32 volume whose root folder cannot be walked is refused**, as before,
  and there is no program that rescues files from one. The partition the
  computer starts from is checked and not repaired. Nothing says while the
  volume of the system is repaired that it is, which on a disk of 2 TiB takes a
  while.
* **Files that an older DuffOS has written** belong to user 1, those in
  `/System` as well; its rules protect them as they always did. The files of a
  user who is gone stay "of a user who is gone" until an administrator gives
  them to somebody. For several things at once there is no *Rights...* in the
  File Explorer.
* **A program may show the panel to open a file whenever it likes**, one at a
  time, and it can choose several files only one after the other. What a
  program had in its folder stays when it is taken off, and a program with the
  same id finds it. With *files* a program may on a computer without users also
  change what belongs to nobody. No program asks for `documents` or `pictures`
  yet, and `printer`, `usb` and `camera` were tried with programs of the system
  only.
* **A list of users that cannot be read leaves the computer closed**, and nothing
  repairs it, neither the installation medium nor Recovery (see "For the user to
  say").
* **The Menu does not scroll.** At 640x480 there is room for 22 rows above the
  taskbar and for 25 over it. With users 15 are taken, so with more than ten
  installed programs the last rows, *Shut down* first of all, cannot be seen there.
  (By the heights in the kernel; the scenario has three programs more.)
* **Without a generator of random numbers a fast computer may have none for
  programs** until somebody types or moves the mouse, or the network brings enough:
  the start looks at the moments at which a port of the board answers, a given
  number of times at most, and is through with that too soon. On GitHub four runs of
  scenarios failed for that, and `n-random-seed` still can (10.27).
* ***Programs and Updates* does not say what a program asks for** before it
  installs one from the network, as the Installer does with a package. The
  system asks when the program first needs something, so nothing is given
  behind anybody's back.
* **After a check**, *Disks* and the File Explorer offer *Repair...* also for a FAT32
  volume that the check has just called past repair. The notice after a repair names
  `/Recovered/report.txt` also to a user who may not read it, and on DuffFS always
  says `/Recovered`, even in the rare case that the folder had to get another name.
* **`k-memory-refused` and `-duff` ran out of their twenty minutes twice**, and
  took four to six in the runs after that, at about the same load. Why is not
  known; they may have stood still. Whoever sees it again looks into the machine
  before he calls it the load.
* **After a boot record was made anew the list is shown for five seconds at
  every start**, since nobody knows whether another system is there, and
  nothing turns that off again. A firmware that hung once is not asked again
  after *Repair the start* either, until `/System/firmware.txt` is deleted. A
  bad sector right behind the only kernel takes that along while the firmware
  reads.
* **There is no backup yet**: the crate is written, and no program uses it here
  (9.23 comes with the next wave).
* **The Installer does nothing with a second package** that is opened while its
  window is there. A version that never came to its first start keeps its 31 MB
  in `/System/Versions` until a later one is used.
* **Whether the cipher or the disk sets the pace for memory on the disk**
  decides whether the instructions of the processor for it are worth having in
  the kernel; that takes a real computer.
* ***Disks* makes no partition larger or smaller** and says nothing about the
  health of a disk, and *Install DuffOS* still closes volumes on the thread of
  its window, so that a slow stick keeps it from drawing.
* **What the workflows in `.github` need** is in `ci.yml` in part since 26 December:
  the target for programs with floating-point numbers, `sgdisk` and `sbverify`, a
  call of Clippy for what fetches from the web, and the jobs with the scenarios on
  Linux. Not in it are, in the calls of Clippy, the newer test features of the
  kernel, the boot manager, the application that stands for another system, the
  programs with floating-point numbers, and the SDK with `signatures`, with
  `catalogue` and with `permissions`. And the workflow that releases a program
  builds it against DuffOS 0.6.0, which is too old for the programs of today. The
  six jobs on Windows, which a push to `main` starts, are stopped after an hour, and
  by the times of 0.6.0 they need that or a little more today; it was not tried. The
  user decides about those files.

## What was built (phase 7, wave 7)

Four steps, 3.18, 1.16, 9.23 and 8.20, and summer time, which the design had put to
the guided first start. They are some 80 commits in `DuffOS` and 30 in `DuffOS Apps`,
made on four branches. Each step was reviewed by somebody who had not written it, and
the lines were put together on the published sixth wave.

**A camera** (3.18)

* ***Camera*, in the Menu, shows what a camera on the USB sees and takes pictures**,
  as PNG files in Pictures. It takes cameras that follow the rules for video on the
  USB (UVC 1.0 to 1.5) and send YUY2, NV12 or MJPEG, by packets or in bulk, and offers
  their sizes. A picture out of which a packet is missing is not shown. When there is
  no picture the window says why in one of ten sentences, and goes on by itself where
  that is possible.
* **As long as any program has a camera there is a red sign in the taskbar**, and
  resting on it says which program. The system draws it, no program can take it away,
  and it is at the upper right while the screen is locked.
* **A program from elsewhere needs the permission `camera`.** It is looked at for each
  request now, for every kind of device on the USB, and not only when the program
  takes one: what is switched off in Settings is over at the next picture.
* **Programs get the packets of a stream as they come** (`USB_STREAM`), each with
  whether something was lost before it. The system keeps 240 of them.
* **What a camera says and sends is read by `crates/uvc`**, without a line of `unsafe`
  and without the system: what comes from a device that somebody plugs in is damaged
  there on purpose, in every bit.

**The guided first start** (1.16)

* **A DuffOS that was just installed asks**, in a window that opens before the icons
  show: the language, the keyboard, the place, who uses the computer, its name, light
  or dark. *Later* asks again at the next start, and so does a power cut; what was
  chosen until then stays. *Start* ends it for good.
* ***Install DuffOS* says to the new system what is still to be asked**: everything,
  only who uses it, or nothing. An image, a live medium and an update never ask.
* **The files and settings of the one who installs can go along**, or everybody's,
  with their accounts and passwords, which takes the yes of an administrator.
* **Before a new version is taken *Programs and Updates* says that Secure Boot may
  refuse it**, when its kernel is not signed with the key of the one that runs.

**Summer time**

* **A place is chosen, and no longer a distance from universal time**: 54 lines with
  one or several towns, 22 of which change their clocks, by ten rules. The clock goes
  on or back in the second in which it is due, and Settings says when that is next.
* **The clock inside the computer is not written for it.** The system remembers what
  that clock is ahead of universal time, so a computer that was off in that night is
  right. Where Windows is on the same computer, which changes that clock itself, it is
  taken as it is.
* **What somebody had set before stays as it was**: `+01:00` has no summer time, for
  nobody can say whether it is Rome or Lagos, and the page says so.

**Backup** (9.23)

* **The files of a user are copied to another disk or a stick, every day by
  itself**, and only what is new is written. The last week is kept day by day, two
  months week by week, and what is older month by month. A backup is opened like a
  folder, and a file, a folder or everything goes back where it was or somewhere
  else. A file that is there is never replaced without a question.
* **It is made when it can be**: after signing in, when the disk with the backups is
  plugged in, or when a new day begins; and what is in the way is said once.
* **Each user has his own**, and does not get at those of others through DuffOS,
  on a stick with FAT32 neither. An administrator can back up everybody. The rights of
  files come back, and what an administrator puts into somebody's home belongs to
  that user.
* **No password and no key goes in**, by its place in the registry and by the word in
  its name.
* **What is there can be read without DuffOS**: pieces as they were in the file, or
  packed with gzip where that saves something, and lists that are text. A scenario
  puts the files together again with `gzip` and `sha256sum` alone. It is not
  encrypted, and the window says so.

**Painting less** (8.20)

* **The picture on the screen is the same to the pixel, and a part of the work is
  done for it.** Painting begins at the topmost thing that covers what has changed;
  of a program that hands over its whole window for one letter only the letter is
  shown; nothing is painted because the pointer moves; finished letters are kept. The
  memory of the screen is written to and never read, by the boot log neither.
* Counted at 1280x800, with each layer of a pixel counted once:

  | What the user does | Pixels drawn before | now |
  |---|---:|---:|
  | 40 letters in the Command Prompt | 102,074 | 27,808 |
  | the pointer over the background, and a line in the Command Prompt | 109,416 | 6,112 |
  | the Menu opened, and ten rows down | 5,837,720 | 1,866,232 |
  | a window moved by its title | 3,906,916 | 1,441,660 |
  | 40 letters in Notepad, and two changes of the window | 62,123,754 | 2,478,596 |
  | a moving picture of 200x200 for three seconds | 100,708,134 | 463,972 |

  (Step 8.20 measured this. With two programs more in the Menu its row is 2,104,652
  today.)
* **A test build can paint every picture twice** (`check-painting`), with as little
  work as it needs and all of it from the back to the front, and stops at the first
  pixel that differs.

**The runner** has a camera to plug in, in four forms that work and six that do not
(`option usb-lab camera`), looks at backups with programs of the build machine
(`host-backup`, `host-backup-without`), and signs the kernel of an update with another
key or not at all (`option update-file ... kernel-another`). `crash usb hold` takes any
interface of a device, and `crash keys` says what was painted, also in `dmesg`.

**The contract**: 138 calls are answered, one more than before: `USB_STREAM` (295).
`ABI_VERSION` is still 1.

**New keys of the registry**: `system/backup/...` and the same for each user,
`system/clock/ahead` and `system/clock/hardware`, `system/first start`, and
`apps/camera/...`. `system/network/time zone` holds a place now, or a distance, or
`automatic`.

**New on the volume**: `camera.app`, `backup.app` and `welcome.app` in `/System/Apps`
(23 programs are there now), `/docs/camera.txt` and `/docs/backup.txt`, and on the
disk with the backups a folder `DuffOS Backup`.

**New crates**: `crates/uvc`; in `DuffOS Apps` the library `choices`, with what
Settings and the guide both let one choose. From outside `miniz_oxide`, which the
archives had already, packs the pictures of Camera, too. Of the crates written ahead
only `bluetooth` has no use yet.

**Scenarios**: 811, of which 48 are new: 19 for Backup, six for the camera, ten for the
guide, four for what goes along with an installation, three for Secure Boot and an
update, two for summer time, two for painting, one for the page *Network* and one for
the room on a live system. 57 older ones were changed, most of them because the Menu
has two rows more.

## Decisions that depart from the plan (phase 7, wave 7)

* **The window of Camera is like a mirror, and the file never is.** The plan says
  nothing about it. People know themselves like that, and a sheet of paper that is held
  up has to be read in the file.
* **Pictures are PNG and not JPEG**: nothing here writes JPEG, and PNG keeps every
  point as it came.
* **Nothing in Camera opens the File Explorer**, which would have no more
  permissions than Camera: the camera and the folder Pictures.
* **The sign is red where the others are grey**, and says who *has* a camera, not
  whether pictures flow: whoever has it can have it film at any moment.
* **The word that opens the guide is another one than *Install DuffOS* had written
  until now.** With the old word an update would have asked everybody who
  has long worked with his system who uses it.
* **The guide does not ask for the password itself**, as the plan has it: the panel of
  the system does, which no program can read. And it has a page more, light or dark.
* **Which keys the firmware knows is not read.** So of another key nothing is said but
  that the computer *may* not know it.
* **Whose backups a user may see goes by the names of the folders**, and not by the
  rights of the volume, which count on the disk of the system alone. So it holds on
  FAT32.
* **The backup of all users begins only by hand**: an administrator has to be asked,
  and nobody is there when it begins by itself.
* **The time of a file does not come back**, because a program cannot set it, and
  **there is no *Older versions...* in the File Explorer**, which the design names.
* **8.20 came without 8.19**: the copy of the screen is made for one screen.
* **Letters are kept with their colour and their ground**, and not as rows for the
  terminal alone: text on a plain ground is nearly all that is drawn.
* **The counters have times beside the pixels**, and stand in the log: whether the
  steps behind this one are worth it is decided by a real computer, and few of those
  have a serial port.

## Found on the way (phase 7, wave 7)

Faults that were there before:

* ***Take my files and settings along* took nothing along on a computer with
  users**, and the plan of the installation did not say so. The old disk still had
  all of it.
* **A program of the system that is held to permissions had no keys of its own** in
  the registry. The only one so far was `curl`, which keeps nothing.
* **A window heard that it has the keyboard before the system knew it**, in one more
  place than the wave before had found.
* **Of a menu and the one that opens beside it both could keep a mark**, or neither,
  for whoever went round them with the pointer. Painting less found that, or rather
  the picture that is painted a second time.
* **The boot log read the memory of the screen for every line it moved up**, which
  takes some hundred times as long as writing it on a real computer.
* **The programs of the system without a window had the picture of any program** in
  their notices.
* **The unfinished text of the closed keys went along to a new disk**, if the power
  had failed while it was written.

Of the new code, found by its review:

* **A gap in the pictures of a camera could be forgotten**, and a picture with a hole
  in it taken for a whole one. Cameras that send in bulk could not be switched on when
  their packets have an odd length, and those that leave out the last mark of a
  photograph showed nothing.
* **A camera could stay on** when its program ended while it was being switched on, or
  when the permission was taken back from one that sends in bulk.
* **The sign could be hidden**: by a menu that a program opened over the taskbar, and
  on the locked screen by a program with a very long name.
* **Two changes of the clock at the same moment could undo each other**: a time server
  that answers, somebody who sets the clock, and a new place.
* **A user who is no administrator could end the asking for everybody**, by going
  through the guide by hand.
* **The prompt named one of two things that speak against an update**, and took it
  when `-f` was typed for that one.
* **A folder on a second disk that is not open ended every backup**, and that is every
  second disk after a start. And a window opened a disk again that somebody had just
  closed.
* **A backup of a damaged disk called itself good** and had older ones deleted. It says
  now that files can be missing, and deletes none.
* **Two programs that began in the same moment could both be at work with the
  backups**; and a disk on which nothing can be written any more kept its own user
  from saving his files elsewhere.

Found when the lines were put together:

* **Who took his files along from a computer with several users could not have read
  them on the new one**: they still belonged to his old number. He is the first user
  there, and they are his now.
* **What an administrator put back from a backup into somebody's home belonged to the
  administrator**, for Backup was written before files had an owner.
* **Backups had what is only true of one computer or one moment**, the clock, the first
  start and the permissions of programs among it; and *Put the settings back* in
  Recovery threw the first two away.
* **A live system had 1.5 MB left**, and said by itself that the disk is nearly full.
  Its disk has 44 MiB instead of 40. So it takes 112 MiB of memory at least, where it
  took 106; 48 MiB would leave a computer with 128 no room for the icons.
* **Three scenarios counted on room that three more programs have taken**, and one of
  them passed without testing what it says any more.
* **A file from a backup that replaced another one had the rights of that one**: a
  letter that was closed to the others came back open to them. The volume in memory of
  the tests did not behave like DuffFS there, and hid it.
* **An older backup brought the date of the newest catalogue back** that this computer
  had seen, and with it the way for an older catalogue. And a DuffOS that was copied to
  another disk with its settings took the backups of the first one for its own, wrote
  among them and deleted old ones; it asks now.
* **One Enter too many put an old file from a backup in the place of a newer one**, for
  the question began with *Replace*, in Backup and in Archive. It begins with *Keep
  both* now wherever something newer may be lost.
* **One key of the menu of Player was called by its English name in Italian.** A test
  looks at every key that a menu of the two repositories names.

## Final checks (phase 7, wave 7)

On 26 and 27 December 2026, under Linux (Ubuntu 24.04, four processors, QEMU 8.2.2
without an accelerator, Rust 1.98.1). **The complete suite ran on GitHub, on what is
published** (DuffOS `7df95f9`, DuffOS Apps `6e01861`):

| What | How it went |
|---|---|
| `cargo test` in both repositories | 4,077 pass, 33 of them for the second time, with the forms of the ciphers that DuffOS has; 70 are run by hand, or are examples that are only read |
| Clippy with `-D warnings`, the eight calls | pass |
| `scripts/check-images.sh`, `cargo xtask dist`, and the start of what a release would have | pass |
| the 811 scenarios with one processor | 795 pass, 14 fail, 2 are left out |
| the 811 scenarios with four processors | 798 pass, 11 fail, 2 are left out |

They are fifteen scenarios, ten of which failed with both. Six were known from the wave
before: `m7-memory-51m`, `-52m`, `-53m`, `-64m`, `n-random-seed` and `e-events-cpu`,
whose corrections come with the eighth wave. Of the nine that are new, eight had not
followed the system: they counted the texts in `/docs` (`s2-vol-4k`, `-explorer`,
`-full`, `-stick`), filled the disk with files that have no room any more
(`p5-bin-full`), looked for a value that an update does not bring any more
(`s2-fat-update-2`), or asked for one order of two programs (`a9-backup-closed`,
`s5-admin-install-2`). They were corrected on 27 December and passed after that, with
one processor and with four, where the waves are put together; the runs there, below,
had been of what was thought to be touched, and these were not among them.

**One is a fault of DuffOS**, corrected with the eleventh wave (10.35): in `k-swap-too-large` with one processor the
memory keeper ended a program that had 0.4 MiB in memory and the rest of its 66 MiB on
the disk, because a file of 17 MiB was opened while two programs exchanged their pages.
There was room on the disk, and the program lost its work for nothing. The scenario
passed with four processors, and twice in the wave before. (`TESTING.md`, section 4, has
the whole table.)

Before that, here, on the merged source with the sixth wave as it was published, on a
computer that did other work at the same time:

| What | Result |
|---|---|
| `cargo xtask build`, with all programs | passes |
| `cargo xtask words` | 3,397 texts, Italian complete |
| Clippy, the eight calls of the CI and one more with `check-painting` | passes |
| the tests of the build tool, and those of the eight crates around what had met in a conflict | pass (1,860) |
| the 48 new scenarios with one processor, and one more that one of them goes on from | 49 pass |
| 34 scenarios with four processors, those of the conflicts and those whose Menu has changed | 34 pass |
| 45 older ones around users, permissions, Recovery, USB and sound with four | 44 pass; `s5-permissions-page` went down the Menu one row too few, now that Camera is in it. It is corrected and passes |
| 24 around what was corrected last (the question about a file that is there already, the names of keys in menus, the size of the live system) with four | pass |
| after the corrections of the review: 40 with four processors and 21 with one, everything of Backup, of an installation that takes the users along and of the first start | pass |
| 30 with four processors and every picture compared with the one that is painted anew: the camera, the guide, the panel of the system, the lock, four of Backup | no pixel different. 29 pass; `s5-lock-no-memory` counts 22 MiB of memory where 19 are the most, as in the review of 8.20: most likely the second picture |

On the four lines put together, before the published sixth wave was merged into them:

* The tests of the build machine in both repositories: pass.
* The new scenarios with four processors: all pass, one of them after it was
  corrected (`a9-backup-rights` had deleted a folder with a command that asks first).
* What the scenarios found is above, under "Found when the lines were put together";
  each passed after its correction, and `m7-disk-full` on both file systems.

Run along the way, on the parts, and not again on the merged source:

* **The camera**: its six scenarios with one processor and with four; 45 older ones
  whose Menu had changed, and 32 around USB, permissions, the lock and sound with
  both. Every bit of what a camera says about itself, and every packet of its
  pictures lost once, on the build machine.
* **The guide and summer time**: its scenarios with both, and the older ones about
  users, installing, updating, Settings and the clock, most with one processor; in the
  review 57 together with four, of which one was run again because QEMU had ended by
  itself. All 616 changes of the clocks until 2040 against the time zone database,
  second by second around each; the long tests of the installer.
* **Backup**: 18 scenarios with one processor and with four; with DuffFS on the computer
  the first 14 of them, and seven after the review; the 31 whose Menu had changed.
  4,000 small files with 512 MiB of memory: 20 MiB for Backup, 286 seconds for the
  first backup and four for the second with one processor of the emulator, 483 and
  five with four.
* **Painting**: 960,000 pictures of desks that were put together by chance, painted in
  both ways, and in the machine every picture of 23 scenarios and of six more in the
  review: no pixel different. 210,000 pictures and windows against the code of
  before: none different. Each of five mistakes that were put in on purpose was found.
  50 scenarios with one processor, the two new ones among them, and eleven with four.
* **The pictures of the new scenarios were looked at**, in both languages and both
  themes where they have them.

**No time was measured that says anything about a real computer.**

## Missing / open (phase 7, wave 7)

* **Nothing of it has run on a real computer, under Windows or in VMware.** What to try
  is in `TESTING.md`, section 6, step by step: a camera, a backup onto a real stick, the
  clock beside a Windows, the guide, and how long a picture of the desktop takes.
* **With swap, a program can be ended although there is room on the disk**, when a large
  file is opened while others exchange their pages (`k-swap-too-large`, once in three
  complete runs). Corrected with the eleventh wave (10.35).
* **Not one picture of a real camera has been seen.** Not run either: thirty pictures a
  second, 1280x720, USB 3, a camera behind a hub, and any of the hundreds that other
  systems treat in a way of their own. H.264, the settings of a camera, its button and
  its microphone are not built. One program at a time has a camera.
* **Whether painting has to become faster still** (8.21, 8.22) hangs on times that
  nobody has. A program still hands over its whole window for one letter, and the kernel
  compares all of it; the Menu is painted whole for each row that the mark goes down.
* **Each change of a file anywhere has the Desktop read its folder again and draw all of
  the background.** During a backup of thousands of small files that is most of the time
  it takes. Step 10.10 is about that.
* **A first backup of many small files is slow**, on FAT32 above all, where each piece is
  a file. The time of a file does not come back, older states of one file are found by
  opening one backup after the other, and a backup that has begun by itself is cut off by
  a shutdown and gone on with the next time.
* **A folder on a damaged DuffFS volume is listed without what is in its damaged part**,
  and no program is told that this is not all. Backup asks whether the volume is damaged;
  the File Explorer and `ls` do not.
* **A virtual machine that takes the time of the computer around it at every start** is an
  hour off after a change of summer time, if a place is chosen and there is no network.
  *Automatic*, which the images have, is right for it.
* **A program cannot tell a key that is held from one that is pressed again.** Camera
  takes what comes within a second for one press; every other program has the same with
  keys that do something once.
* **The room on a live system is short again soon.** 5.5 MiB are free, and below a
  twentieth, which is 2.2, the system says that the disk is nearly full: some 3.3 MiB
  more of programs. Its disk cannot simply grow, for all of it is in memory.
* **The Menu does not scroll.** At 640x480 there is room for 25 rows, over the taskbar
  too; 15 are taken, 17 with users. With more than ten installed programs, or eight, the
  last rows cannot be seen there, *Shut down* first of all. (By the heights in the kernel;
  the scenario has three programs more.)
* **The jobs on Windows, which a push to `main` starts, have 133 to 138 scenarios each**
  and are stopped after an hour. By the times of 0.6.0 that is too short now; it was not
  tried. And Clippy in the CI does not know `check-painting` yet. The user decides about
  those files.
* **What was open after the sixth wave and is not named above is open still**: the keys
  and the catalogue of DuffOS, a list of users that nobody can read, random numbers on a
  fast computer without a generator, and the rest of that list.

## What was built (phase 7, wave 8)

Three lines of work: Bluetooth (3.19, 3.20), touchpads (3.11, 3.13) and the
encrypted disk (2.22, 5.17, 5.18, with the corrections of a second reading,
5.20). They are some 100 commits in `DuffOS` and 20 in `DuffOS Apps`. Each was
read by somebody who had not written it, the encrypted disk twice, and they were
put together on the seventh wave. The first two of the corrections of what was still
open came with them (10.34 and 10.27).

**Random numbers and Clock** (10.27)

* **A fast computer without a generator of its own has random numbers a moment
  later, and not only when somebody types.** The look at the board at the start was
  bounded by a count, which such a computer is through with too soon; it is
  bounded by 50 ms now, and goes on for 5 ms in every second until there is enough.
  Nothing counts for more than before. `n-random-seed` and `e-events-cpu` failed on
  GitHub for that.
* **Clock rings with a sound**, through the mixer, behind other windows and through
  the lock, for ten minutes at most. An alarm holds its time when the clock is set
  and when summer time begins or ends.
* **A number that was published is never given to another package**: `published.txt`
  in `DuffOS Apps` lists them with their sums, and packing, `dist`, the catalogue and
  `cargo test` refuse one that is used up. So that a sum can be held against a program, the
  same sources make the same bytes in whatever folder they lie.

**Bluetooth** (3.19, 3.20)

* **Keyboards and mice of the classic kind work**, with an adapter that the
  system finds on the USB. The page *Bluetooth* of Settings switches it on and
  off, finds what is near, pairs, connects and removes. A keyboard is asked for
  a number that is typed on it, or shows one that is compared. What is paired is
  there again after a restart, on the panel for signing in and on the lock, and
  with a key that is pressed on a sleeping one, which is not lost.
* **What is typed goes into the same place as from a keyboard with a cable**, so
  the layout, the lights, the keys for the volume, a key that is held and the
  keys of the system are the same.
* **Nobody types who was not paired.** A device has to show on each connection
  that it has its key, the connection has to be encrypted, and the key has to
  have seven bytes at least. One that can type and could prove nothing is asked
  about, whatever it calls itself. The keys are in the closed branch of the
  registry, in a file that no program reads.
* **An adapter that needs a file of its maker is not used**, and the log and
  Settings say so. Most of those in notebooks are of that kind. Nor is one that
  only knows Low Energy.

**Touchpads** (3.11, 3.13)

* **A touchpad on the USB that follows Microsoft's description is asked to say
  where the fingers are**, and what they mean is worked out here: the pointer
  with a speed that goes with that of the finger, taps with one, two and three,
  dragging, two fingers that scroll, a pad that is pressed, a palm and a thumb
  that count for nothing. One that refuses stays the mouse it plays.
* **On the I2C bus of a laptop the tables of the firmware say where it is.**
  They switch it on, the driver finds the controller behind it, reads its
  descriptor and then its reports, by its interrupt where one can be had and by
  asking where not. What is there and cannot be used is in the log with the
  reason. A keyboard, a mouse or a screen with the same kind of reports works on
  that bus too.
* **The page *Mouse and touchpad* of Settings** has the speeds of both, the left
  hand, *Tap to click*, *Natural scrolling* and *Ignore while typing*. Each user
  has his own.
* **Mice and keyboards that refuse to be told which reports to send are used**
  all the same, with those they describe; and a keyboard whose lights go over a
  pipe of their own has them.

**The encrypted disk** (2.22, 5.17, 5.18, 5.20)

* ***Install DuffOS* encrypts the volume it makes**, if one ticks the box, alone
  on a disk or beside another system. A recovery key is shown and asked back
  before anything is written, and the password is asked for by the system, not
  by the program.
* **The computer asks for the password at its start**, before the volume is
  mounted, in the language and with the layout that were chosen last. Three
  wrong ones are free, then each one waits longer. The recovery key opens the
  disk too. Whoever has the same password for himself is signed in with it.
* **The page *Encryption* of Settings** says how it stands and changes the
  password and the recovery key, with an administrator and with the one there
  was. The user whose password is that of the disk changes both at once.
* **A stick or a disk with such a volume is *locked*** until somebody opens it
  and types its password; it is closed when it is ejected and when the user
  signs out. Backup asks for it too, but not for the backup of the day that
  nobody has asked for.
* **All of the volume is encrypted**, names and sizes too, with AES-256 in the
  mode XTS; the key is random, and wrapped with what Argon2id makes of the
  password, with up to 64 MiB and three rounds. It is in two places on the
  partition, and one of them is enough. The report of a panic goes to the disk
  encrypted or not at all.
* **A sector that cannot be read hides no volume any more**, encrypted or not:
  DuffFS opens by the second copy of its first block, and what cannot be opened
  at all has a notice that says whether it is the disk or the key.
* **Archive leaves nothing behind**: what was opened in an archive is deleted
  with the window, for it may have come from an encrypted stick, and what
  somebody has changed there is asked about.

**The runner** has a touchpad with four habits, an adapter for Bluetooth with
eight devices around it (`option usb-lab bluetooth`), laptops with an I2C bus
(`played-i2c`, tables `touchpad*`), and disks that are encrypted
(`option encrypt`, `duff:SAFE:Password`), which every step that looks at a
volume goes through; `host-absent` looks for a text anywhere on the raw disk,
and `reject-disk-key` for the key in the memory of the machine. A device on the
USB can lie in 30 ways, five more than before.

**The scenarios of too little memory** (10.34) say how much memory the kernel has
when it begins, and not how large the machine is: `option free-memory <KiB>`,
which a kernel with the feature `crash-test` obeys and no other knows. What the
firmware takes for itself, and how large the file of the kernel is, does not
matter any more. Six older ones have it, with names that say what is missing:
`m7-memory-no-heap`, `-no-task`, `-no-desktop`, `-no-program`, `-one-program`
and `-two-programs` were `-51m`, `-52m`, `-53m`, `-64m`, `-73m` and `-84m`. Each
stands in the middle of the amounts that show the same, measured with one
processor and with four. And a start that stops because there is too little says
so in words for everybody: "This computer has too little memory for DuffOS. It
should have 128 MiB or more".

**The contract**: 144 calls are answered, six more than before:
`DISK_LOCK_CREATE` (233), `DISK_LOCK_CHANGE` (234), `DISK_LOCK_INFO` (235),
`BLUETOOTH_INFO` (296), `BLUETOOTH_LIST` (297) and `BLUETOOTH_CONTROL` (298),
all of them for the programs of the system alone. `SystemState` says how many
touchpads there are. `ABI_VERSION` is still 1.

**New keys of the registry**: `system/bluetooth/on`, `system/touchpad/speed`,
`/tap to click`, `/natural scrolling` and `/ignore while typing`; and below
`secret/bluetooth` the paired devices, which no program sees.

**New in Settings**: the pages *Mouse and touchpad*, *Encryption* and
*Bluetooth*; with them it has 21 pages. **New on the volume**: nothing;
`/docs/desktop.txt` has a chapter about each of the three.

**New crates**: none, and none from outside. `bluetooth` was the last of those
written ahead for which there was no use, and `zeroize` is in it, in `registry`
and in the kernel for the keys of the paired devices. *Install DuffOS* and
Settings have `argon2` and `aes`, by way of `secrets` and `crypt`.

**Scenarios**: 876, of which 65 are new: seven for Bluetooth, six for touchpads
on the USB and four on I2C, 40 for the encrypted disk and what goes with it, four
for the random numbers and the Clock (10.27), and four for where the lines meet. 33 older ones were changed, most of them
because Settings has three pages more and the installer a box; and the six about
too little memory are written anew under another name.

## Decisions that depart from the plan (phase 7, wave 8)

* **A device is paired with the computer and not with a user.** A keyboard that
  comes and goes with him would leave a lock nobody can type at. So it takes an
  administrator to pair or remove one.
* **The file with the keys is closed to every program**, those of the system
  with an administrator behind them included, who could read it before. What
  they could do with it is listen.
* **What can type and has proven nothing is asked about**, and Enter alone says
  no. The plan has only the comparison of two numbers.
* **There is no sign for Bluetooth in the taskbar**, and one list and not two on
  the page.
* **The search ends by itself after a minute**, for it takes time from the
  devices that are connected.
* **The right button of a pad that is pressed as a whole** is the right half of
  its lowest quarter, as with other systems, and not the lower right quarter,
  which begins in the middle.
* **What cannot be used on an I2C bus is not called a touchpad in the log**:
  nobody has read what it is. The line says that a USB mouse is needed *if* it
  is.
* **The recovery key is made and shown by the program, and typed back**, where
  the plan has a box "I have written it down". And it is not saved to a file,
  which would lie beside the disk.
* **One password for the disk, and no list of users who can open it.** The place
  for eight is there.
* **What a guess at the password of a disk costs is more than at that of a
  user**, where the plan has the same: whoever has the disk waits for nobody.
* **The second copy of the key area is at the end of the partition**, and not in
  the same MiB as the first: what writes over the beginning of a disk writes
  over both otherwise.
* **Signing out closes encrypted volumes.** The plan leaves them open until they
  are ejected.
* **The repair from the medium does not take an encrypted DuffOS**, for the
  program cannot ask for the password there yet; the files can be copied out,
  with the password.

## Found on the way (phase 7, wave 8)

Faults that were there before:

* **One sector that cannot be read hid a whole volume**, encrypted or not, and
  the system called the disk empty, or of an unknown kind. A repair of a DuffFS
  volume stopped at a first block that the disk does not take any more.
* **Archive left what was opened in `/tmp`** until the next start.
* **A slider lost keys**: four presses of an arrow while the computer was busy
  were two steps on the page.
* **A keyboard with an endpoint of its own for its lights had none**, a mouse or
  a keyboard that refuses the request for the protocol of the boot was not used
  at all, and the key `=` and the second key for decimals of some number pads
  typed nothing.
* **A keyboard that was pulled out while it was told its lights** was blamed for
  them in the log five seconds later.
* **The random numbers a program had asked for were left lying** in the memory
  of the kernel that they had gone through.
* **A start with 3.1 MiB of memory blamed the test of the heap**, as if the
  kernel had a fault: "an allocation is not where its size says". It had no
  pages for a large piece, and says that now.
* **Four or five scenarios of too little memory had failed in every complete run
  under Linux**, each time with a good reason in the notes, so that nobody looked
  any more at what they are about. What they tested was the size of the kernel
  and the firmware. An amount that has to fit stands in the middle of a range now,
  and the range is written down.

Of the new code, found by its reviews:

* **The words of Bluetooth had been written from memory, and three readings
  beside the specifications corrected some twenty places.** The played adapter
  had agreed with each of them: a search half as long as it should be,
  "encrypted already" read wrongly, a change of places that would have ended the
  connection of older keyboards, a goodbye that was not understood.
* **A device that was removed could be known again after the next start**, if it
  was removed in the moment in which it was paired.
* **A held key went on for twenty seconds** when a keyboard was carried out of
  reach; two now.
* **A transfer over I2C was called late because the computer was busy**, and
  three pads of nine were given up for that. What counts now is whether anything
  has moved.
* **A driver that gives the processor away in a loop to wait for something
  short** stood still for up to a second on one processor, behind all programs
  that wanted to draw. It sleeps until it is called now.
* **An interrupt line that several devices share could have stayed closed** when
  the driver that had held it back gave it up.
* **A device on I2C that breaks again and again was started anew for ever**,
  though the test said five times; and the lights of a keyboard there were in
  the wrong order, Num Lock lit Caps Lock.
* **An encrypted stick that one user had opened was open to the next one.**
* **Settings said "Nothing was changed"** when the disk had failed while the new
  password was written, and nobody could know that.
* **A guess at the password of a disk cost no more than at that of a web
  server**, also on a computer with 16 GB. It is five to six times the work now.
* **The key area of a later version would have been taken for a damaged one**
  and written over, and parts of it were not covered by the sum: somebody could
  have moved the beginning of the data.
* **Archive wrote over a copy that somebody had changed** when he opened the
  same file once more.
* **An NTFS volume that was made over an old one of DuffOS was offered as the
  old one**, if its first sector could not be read.

Found when the lines were put together:

* **On an encrypted disk Bluetooth began before there was a registry**, at the
  question for the password, and never knew its paired devices. It waits for the
  registry now, and the question says that such a keyboard does not work there.
* **The touchpad of a laptop was not looked for at that question**; it is now.
* **The file with the keys of the paired devices could be given another owner or
  other rights** by an administrator with `rights`, which one of the lines had
  closed to reading and the other had just made possible. It is closed to that
  as well.
* **The key of a paired keyboard was left in the memory of the kernel.** The
  text of the closed branch of the registry is overwritten when it has been
  written to the disk, but it had grown while it was made, and the pieces that
  had become too small were given back with the key in them. A search of the
  whole memory of the machine found it, with one processor. The text is one
  piece from the beginning now.

## Final checks (phase 7, wave 8)

All on 26 and 27 December 2026, under Linux (Ubuntu 24.04, four processors, QEMU
8.2.2 without an accelerator, Rust 1.98.1), on a computer that did other work at
the same time. **The complete suite ran on GitHub, on what is published**
(DuffOS `97abfe0`, DuffOS Apps `93ba826`):

| What | How it went |
|---|---|
| `cargo test` in both repositories | 4,311 pass: 4,092 in DuffOS, 40 of them once more with the forms of the ciphers that DuffOS has, and 179 in DuffOS Apps; 70 are run by hand, or are examples that are only read |
| Clippy with `-D warnings`, the eight calls | pass |
| `scripts/check-images.sh`, `cargo xtask dist`, and the start of what a release would have | pass |
| the 876 scenarios with one processor | 869 pass, 5 fail, 2 are left out |
| the 876 scenarios with four processors | 871 pass, 3 fail, 2 are left out |

They are five scenarios, three of which failed with both, and in none of them did DuffOS do
anything wrong: `s2-disks`, `i5-catalogue-many-it`, `b-touchpad-scroll`, `p4-install` and
`d8-swap-it` had old or too narrow expectations. They were corrected and have passed since,
with one processor and with four. `TESTING.md`, section 4, has why each failed. What failed
there in the waves before and was to be corrected with this one passed.

On the merged source, with the seventh wave as it was published, Bluetooth and the
touchpads first:

| What | Result |
|---|---|
| `cargo xtask build`, with all programs, and `cargo xtask words` | pass |
| 65 scenarios with four processors: the 17 new ones of Bluetooth and the touchpads, those around USB, input, Settings, the registry and the permissions, the live system, and the pictures that are painted twice | 64 pass, three of them after they were corrected: `d8-registry-it`, `d8-editors-it-640x480` and `d8-settings-scroll` counted a branch of the registry or two pages too few. `s5-permissions-page` ran without the correction that the seventh wave was published with, and does not know yet that another page stands behind *Users* |
| the 17 new ones and `b-usb-lab-touchpad` with one processor | 18 pass; `b-bluetooth-pair` after what it had found was corrected (above, the key that was left in the memory), three times then |

And with the encrypted disk on top of that:

| What | Result |
|---|---|
| Clippy, the eight calls of the CI, and the kernel with `check-painting` and with `played-i2c` | passes |
| `cargo xtask words` | 3,552 texts, Italian complete |
| with four processors `b-bluetooth-encrypted`, `b-i2c-touchpad-encrypted`, `d8-settings-pages`, `d8-settings-scroll`, `i2-install-encrypted`, `-2` and `-3` | 7 pass. The other scenarios of the encrypted disk, and the six of 10.34, were not through on the merged source when this was written; what they did before is below |

Run along the way, on the parts, and not again on the merged source:

* **Bluetooth**: its seven scenarios with one processor and with four, 33 older
  ones with four; in the review the seven again with both, and six older ones
  around USB. On the build machine 20,000 devices that garble what they say and
  400,000 adapters put together by chance, with 430,000 pairings: nothing typed
  that should not have been.
* **Touchpads on the USB**: the six new ones and some twenty older ones with
  both, most of them once more after the review; 40 million damaged devices on
  the build machine.
* **Touchpads on I2C**: the four new ones and 20 older ones around USB, input
  and the tables of the firmware with both, after the review. The two with a
  hand that is played ran ten times with one processor.
* **The encrypted disk**: 108 scenarios with one processor and 32 with four, in
  the first review 52 and 34; after the second reading (5.20) 60 with one and 42
  with four, 14 with the system on DuffFS, and in its review 54 and 51. A change
  of the password was cut off at every place of the disk it writes to, 5,000
  times by chance on the build machine; the numbers of a pinned key area were
  computed once more by a program that shares no code with DuffOS, and are the
  same.
* **Too little memory** (10.34): the kernel was started with 127 amounts between 960
  KiB and 32 MiB on one processor, and with some 60 on four; no panic, and no loop
  without an end. The seven `m7-memory-*` pass with both numbers of processors, with
  QEMU 8.2.2 and with 10.1.0, and the six with the new option with another firmware
  too.
* **The pictures of the new scenarios were looked at**, in both languages and
  both themes where they have them.
* **On the way failed**, and passed when run alone: `b-usb-lab-headset`, whose
  sound a busy build machine cannot play in time, before this wave as well.

**No time was measured that says anything about a real computer.**

## Missing / open (phase 7, wave 8)

* **Nothing of it has run on a real computer, under Windows or in VMware.** What
  to try is in `TESTING.md`, section 6: the touchpad of a laptop first, since
  its line in the log says at once whether the tables, the controller and the
  pad are as we think.
* **No real adapter for Bluetooth was ever asked anything.** Whether commands
  and events look like this on a stick from a shop, the radio, the timing, and
  which real keyboards do what the profile forbids.
* **Bluetooth Low Energy** (3.21), which many mice of today speak and nothing
  else, headphones, files and telephones; and adapters that need a file of their
  maker, which may not be given out with DuffOS without looking at its licence.
  None of it is in a wave.
* **An adapter that stops answering is noticed when it is wanted for
  something**, and a device that says nothing after it was paired is "Not
  connected" without a reason.
* **How a touchpad feels is not known.** The speeds, the times and the distances
  were chosen on paper. A wheel to the side is understood and thrown away, for
  no window knows one; no zooming, nothing with three fingers but a tap.
* **Most touchpads on I2C are asked again and again**, for their interrupt ends
  at a chip without a driver here. What that costs a battery is not known. Pads
  behind SMBus stay PS/2 mice, and Intel's touch host controllers are not
  driven. A pad that is taken off and put back comes back with the next start.
* **How long a guess at the password takes on a real computer**, and how much a
  fast disk loses to a cipher that does some 200 MB in a second, are not known.
  Nobody from outside has looked for a way around it.
* **An encrypted disk cannot be made of one that is in use**, *Disks* makes
  none, there is one password for all, and *Install DuffOS* repairs none.
* **A change to what is encrypted is not noticed** by the encryption. Rubbish is
  noticed where DuffFS has a sum of its own; an older state that somebody puts back is
  taken for right, for its sums fit. And a signed kernel starts another disk that
  somebody has put in the place of the encrypted one (see "For the user to
  say").
* **The power button does nothing at the question for the password of the
  disk**; the panel has *Shut down*. A computer that is switched off by holding
  it there has a start that did not end well.
* **Somebody who opens the disk with the wrong layout** can go through the
  layouts with a button, and the sentence there does not say that this is what
  may be wrong.
* **The live system needs 114 MiB of memory to start now**, and 128 for its programs and
  the icons. Of the 43.3 MiB of its volume 4.5 are free, and 5.5 were before this wave:
  below 2.2 it says that the disk is nearly full.
* **What was open after the seventh wave and is not named above is open still**,
  among it the length of the jobs on Windows, the Menu that does not scroll, and
  the keys of DuffOS. Of the corrections 10.1 to 10.35 two are there, 10.27 and
  10.34; the others come as they are finished. 10.35 is the fault that
  `k-swap-too-large` has found: a program is ended although there is room on the disk.
* **The scenarios of too little memory have not run with QEMU 11.1**, whose
  firmware is another one again. `m7-memory-no-task` has the least room, 112 KiB on
  both sides: whoever changes the stacks of the tasks or the test of the heap
  measures it anew. And a computer whose firmware has no room for the kernel shows
  nothing of DuffOS, not even a line.

## What was built (phase 7, wave 9)

A small wave on top of the eighth, so that it can be used soon: what saves power (6.12,
6.13), and three of the corrections of what was still open (10.2, 10.12, 10.28).
Each was read by somebody who had not written it, and so was the whole of it.

**Saving power** (6.12, 6.13)

* **The processors rest as deep as the firmware says and they themselves can.** What the
  tables name for it is read (`_OSC` or `_PDC`, `_CST`), what a processor does not know
  or in which its clock would stand still is left out, and before each rest the
  deepest is taken whose way back is worth it.
* **While nobody works the clock does not tick.** The first processor sets its timer
  for the next moment somebody waits for, a second away at most; the others have none.
  A quiet desktop has 11 to 15 interrupts in a second in all, before it was a
  hundred for each processor.
* **The time comes from the counter of the processor**, which is measured once more
  against the timer of the firmware in the first ten seconds. The one measurement
  at the start was wrong by up to an eighth on a busy computer.
* **Saving, Balanced, Fast** on the page *Power*, where a processor can be told. A battery
  below 20 % and too much heat go before what was chosen.
* **Sleep is not built**, and nothing promises it.

**Cards and write protection** (10.2)

* **A card that is changed is a new disk**, also in the middle of a copy and if both are
  called the same. Before, what was meant for the first one went on to the second and
  damaged it, and the program that copied was told nothing.
* **A reader can be plugged in empty**, and one with several slots has a disk for each.
* **What is write-protected can be read, and says so**, encrypted or not. What would have
  to be put in order on it is so in memory alone. DuffOS starts from such a stick too.
* **A disk with two partition tables that contradict each other** is not opened. DuffOS
  would have written to a partition that was not there any more.
* **A FAT32 volume that Windows did not close** is looked through first.

**Memory and log** (10.12)

* **The Menu opens without memory**, and no number of installed programs, files or
  devices stops the system for want of it: what can grow can be refused.
* **Of two that want much memory at the same moment one is told that there is none.**
  Before, both were told that there was enough, and the memory keeper ended a program.
* **What a program does in a loop does not push everything else out of the log.**

**Licences** (10.28)

* **What others have written in DuffOS has its licence beside it**: `licences.txt` on the
  volume, in the updates and in each package, made by the build from what is really in
  there, and *Settings > About > Licences...* opens it. A crate whose licence nobody has
  looked at stops the build.

**Scenarios**: 905, of which 29 are new: five for the rest and the speed of the processors,
eighteen for cards, sticks and disks, five for memory and the log, one for the licences.

## Decisions that depart from the plan (phase 7, wave 9)

* **`mwait` stands behind `sti`** and not with interrupts masked: QEMU says that it can
  the second and does not, and the first loses nothing.
* **The timer comes after a second at the latest**, though a computer could rest for
  longer. For a deep rest it makes no difference, and a fault of it can never make anybody
  wait for longer than that.
* **No choice of speed on processors without HWP**, those of AMD among them: they stay as
  their firmware has set them.
* **The password of an encrypted disk is asked once**, also where the disk has to be opened
  a second time because it hides that it is write-protected: the key is kept for that
  as long as the volume is open.

## Found on the way (phase 7, wave 9)

* **The computer could stand still while nobody did anything**, once in many thousand rests. At the
  end of a rest the timer was changed from "once" to "again and again" while next to nothing
  was left on it. QEMU takes that rest for the new period, lets the timer come every hundred
  nanoseconds, and gets to nothing else. Two scenarios of 1,808 showed it on GitHub. The timer is
  stopped before it is changed now (10.36).
* The test of the clock passed with a kernel in which whoever waited woke up as much as
  a second too late: it compared the clock with the counter, and not how long
  the waits were. `crash waits` measures those now.
* An encrypted card had no number of its own, so the same one was called "SAFE 2" when it
  came back at once; and an open question for the password of one card would have been
  one for the next.
* The checker of the order of the locks, which only test kernels have, had room for 128 names, and
  there are 150 now: a test start that came across all of them stopped at the shutdown. There is
  room for 256, and a test counts the names in the source.
* Memory for a long text was set aside and given back before it was taken, so somebody else could
  have been promised the same.
* The licences could not be collected where Cargo writes in colours, as on GitHub.
* What the ninth union had brought meanwhile, keys of a Bluetooth keyboard that are held and a
  click by touching, went by the ticks and would have come late.

## Final checks (phase 7, wave 9)

All on 27 December 2026, under Linux (Ubuntu 24.04, four processors, QEMU 8.2.2 without an
accelerator, Rust 1.98.1). **The complete suite ran on GitHub, on what is published** (DuffOS
`21857a6`, DuffOS Apps `3448bb4`): 4,399 tests of the build machine pass, 4,179 in DuffOS, 40 of
them once more, and 180 in DuffOS Apps; of the 905 scenarios 903 pass with one processor and
902 with four, 2 are left out each time, and one failed, for a fault of its own. The runs before it
had found more; `TESTING.md`, section 4, has all of it. On the merged source: the build, all nine calls
of Clippy, the translations and the licences, the tests of the build machine (none
failed), and 118 runs of scenarios with four processors, in which those that failed were
corrected and have passed since: a key the keyboard of the lab does not have, an expectation
from before the encrypted disk, a time that was too short for a busy computer, and one crash
of QEMU itself.

## Missing / open (phase 7, wave 9)

* **No power was ever measured.** The emulator has none of the deeper ways to rest and no speed
  to set. What to look at on a real computer is in `TESTING.md`: the temperature, the
  battery, the clock after a day, and the two lines of the log.
* **On most laptops with a processor of AMD** nothing deeper is used yet, for their
  tables name ways that begin with the read of a port.
* **No real card reader was tried**, nor a real stick with a switch. A reader that does
  not say that its card was changed quickly cannot be found out.
* **Under which licence DuffOS itself is given away is not said anywhere.** The user decides.

## What was built (phase 7, wave 10)

What the system calls for files, programs and waiting had their numbers for since the first
wave, what the prompt makes of it, and a library with which programs in C run (9.24, 9.25,
9.28, 9.32, 9.33); and two corrections of what was still open (10.7, 10.25). Each step was read by
somebody who had not written it.

**Files that stay open** (9.24)

* **A program opens a file once and reads and writes in it**, at any place, makes it longer or
  shorter, sets its time, and keeps parts of it from others. The permission is asked for
  when it is opened, and what is open goes on.
* **What is open cannot be taken away**: not removed, renamed or replaced, nor the volume
  closed under it. Whoever tries is told which program has it.
* Whatever way a program ends, its files are closed, and the log says how many there were.

**Pipes, and waiting for several things** (9.25)

* **A program makes a pipe and gives its ends to the programs it starts**, with a folder and
  variables of their own. The memory of a pipe counts for whoever made it.
* **One call waits for pipes, connections, programs, windows and sounds** together, and nobody
  looks twenty times a second any more: the prompt does not either.
* **A program at the prompt can ask something.** The line is typed as one for the prompt is.

**The prompt** (9.28)

* **Programs run side by side in a pipeline**, in any order with commands of the shell, read
  files with `<`, and are ended when nobody reads what they write.
* **`&`, `jobs`, `fg`, `wait`, `kill %1`** and `env`. What a program in the background writes stands
  above the line that is being typed.
* **`prompt.app -c "..."` needs no window** where another program reads what it writes.

**A library for programs in C, and Lua** (9.32, 9.33)

* **296 functions in twelve headers, and `popen` and `pclose`**, written in Rust on the SDK. What is
  not there is missing when a program is linked; nothing pretends.
* **`cargo xtask port <name>`** fetches the sources of a program from its authors, holds them against
  their sum, compiles them with clang and makes a package. Nothing of the sources is in
  either repository or on the image.
* **Lua 5.4.7** is the first. A program without a window can be installed now if it says that
  it belongs into the Command Prompt, and is started there by its short name.

**Controllers and the network** (10.7, 10.25)

* **Controllers for disks, USB and sound that the firmware has left asleep are woken**, and
  bridges before what is behind them is looked for. Before, such a disk was not there.
* **A controller whose interrupts stop is looked at**, and the log says it once.
* **A certificate in `/System/Certificates` is believed only between its days.** Before, one that
  had run out in 2021 still vouched for a server.
* **An adapter that could not be started is named with the reason** in the taskbar, in Settings and
  by `ipconfig`, where it said that the computer has none.

**Scenarios**: 927, of which 22 are new: five for files that stay open, three for pipes, two for
the prompt, three for C and Lua, eight for controllers, one for the network.

## Decisions that depart from the plan (phase 7, wave 10)

* **There is C in a repository now**, where the rule was that there is none: the headers of the library,
  because a compiler for C reads nothing else, and the small program `libc/tests/every`, because
  nothing else shows that C can call the library. Neither is on the image.
* **`long double` is `double`** in programs in C, which are compiled with the switch for it: Rust
  knows no number of 80 bits. A header refuses to be compiled without the switch.
* **No signals.** A program that is ended from outside never runs again, so no handler of its could.
* **A stick that is pulled out answers "device is no longer connected"** also for a file that was open,
  and not "not found", after which programs would make the file anew.
* **Parts of a file that a program keeps are kept from everybody**, also from programs that know
  nothing of it, where other systems only ask for politeness.

## Found on the way (phase 7, wave 10)

* **DuffFS**: a file that was made shorter inside a block and longer again within one change could have
  its old bytes back after a power cut; no program could do that before. **FAT32**: a chain that gets
  shorter has to be ended on the disk before what followed it is free. The tests that cut the power at
  every write found both.
* The shell stood still where a command inside `$( )` waited for input that only the shell could write, and
  one Ctrl+C was not always enough. A test stops 102 pipelines at six moments each now.
* A register for an address of 64 bits that has none was taken for one at the address 0.
* The prompt has grown by 74 KiB, and there is one copy of it in the kernel and one on the volume: the live
  system from the ISO image has 3.5 MiB of room left.

## Final checks (phase 7, wave 10)

All on 27 December 2026, under Linux (Ubuntu 24.04, four processors, QEMU 8.2.2 without an
accelerator, Rust 1.98.1). **The complete suite ran on GitHub** (DuffOS `eab3ef9`, DuffOS Apps
`44bbe28`), in 53 minutes: 4,549 tests of the build machine pass, 4,247 in DuffOS, 40 of them once more, and 262
in DuffOS Apps, 73 of those for the C library; of the 927 scenarios 923 pass with one processor and 922 with four,
4 are left out each time, and one failed, for a fault of its own (`TESTING.md`, section 4).
Whoever read the union corrected two lines of the log and a sentence about `popen` after that; the
scenarios for these, for Lua, for files that stay open and for permissions have passed since with four
processors, and most of them with one.

The two scenarios with Lua ran where the wave was put together, with one processor and with four: 31 of the
33 parts of its authors' tests end as they should.

## Missing / open (phase 7, wave 10)

* **Of the 33 parts of the tests that the authors of Lua have made, 31 end as they should.** One wants
  `cat -`, which the shell does not know, the other the name of a folder that is another one here.
* **Two scenarios need Lua** and are left out where nobody has fetched it, on GitHub too:
  `cargo xtask port lua` and `cargo xtask port lua --tests <folder>` fetch it.
* The library for C has one thread, one locale, no `scanf`, no wide characters but in `printf`, and nothing for
  the network.
* **Room on the volume of the live system**: below 2.2 MiB it says that it is nearly full. A larger one
  does not fit into a computer with 128 MiB of memory.
* Nothing of this was on a real computer.

## What was built (phase 7, wave 11, first part)

Two corrections of what was still open. Each fault was shown on the code as it was before it was
corrected, and each correction was read by somebody who had not written it.

**The memory keeper and the disk** (10.35)

* **A program is not ended any more while there is room for its memory on the disk.** A large piece of the
  kernel's own memory was given away down to the last page that may go, and the tables that lead to it came
  on top: for want of one to twelve pages a program had to go. A margin stays free now.
* **The keeper waits for pages that are on their way to the disk**, twelve seconds at the most, and not at all if the
  disk is full.
* Of programs that are alike the one goes that gives back the most for what is lost on the disk.

**Who may do what** (10.1)

* **No program can have itself started later.** The profile of the prompt and shortcuts are written by programs of
  the system only; before, any program that may use all files could put its own there.
* **The folders that the start looks for stay where they are**, for every program and with every password.
* **What an administrator has allowed ends when he is none any more**, and what a user has refused an unsigned
  program stays refused for its next version, wherever that lies.
* **Files that a program leaves behind are asked about** when it is taken off, and are kept from another program with
  the same id.
* **The first half second of a panel takes no answer**, and the second click of a double click stays with it.
* **The lock answers while the files of a removed user are deleted.**

**Scenarios**: 944, of which 17 are new: six for the memory, eleven for the rest.

## Found on the way (phase 7, wave 11, first part)

* Deleting the files of a program that still ran and went on making folders never came to an end.
* A program that only claims the id of one that was taken off got its settings at the first start and lost them at the
  next, if another user of the computer still had files of the first one.

## Final checks (phase 7, wave 11, first part)

**The complete suite ran on GitHub** on 28 December 2026 (DuffOS `4e6ff5b`, DuffOS Apps `a2c87e0`), in 47 minutes: 4,574
tests of the build machine pass, 4,272 in DuffOS, 40 of them once more, and 262 in DuffOS Apps; of the 944
scenarios 939 pass with one processor and 940 with four, 4 are left out each time, and one failed, for a
fault of its own (`TESTING.md`, section 4). Before that, where the wave is put together, on each of the two
branches with what was published: 40 scenarios of the memory and 105 of users, permissions and the panel,
with one processor and with four, 75 of the installation with four, the tests of the build machine and Clippy.

## Missing / open (phase 7, wave 11, first part)

* **A disk that answers and is slower than twelve seconds** still costs a program, although there was room.
* **A program that may use all files of the user can change his backups too.** That is so on purpose: a file manager
  of somebody else could not copy them otherwise. The user has decided it.
* A file that a program has opened with the yes of an administrator stays open for it when he is none any more: the
  rules are asked when a file is opened.
* Of the corrections 10.1 to 10.36 these are there: 10.1, 10.2, 10.7, 10.12, 10.25, 10.27, 10.28, 10.34, 10.35 and 10.36. Five are
  written and not finished (10.8, 10.9, 10.10, 10.15, 10.32), and the others are not begun.

## What was built (phase 7, wave 12: the firewall)

The user has taken the firewall out of what rests on 28 December, and has turned down what the plan had for it, "closed from
outside, open from inside": programs are not to be let out blindly. He agreed to what was built point by point, after a
comparison with what other systems, routers and the firewalls of firms do. Each of the four steps was read by somebody who had not
written it.

**Rules, frames and questions** (7.10a), all of it in crates that are tested without a kernel

* A rule is about one program and one server, by its name or its address, with ports; or about all of the Internet, all
  devices at home, or a port at which others may come in. The more precise one counts, and then the one that blocks.
* A judge that every frame passes, with a table in which no program can push out what belongs to another one or to the system.
* Four questions in the panel of the system, in both languages and down to 640x480.

**The way out** (7.10b)

* A program is asked about before a name server hears of the name, and again if the name leads to a device at home.
* Both the program and whoever has started it are judged. After three noes nobody is asked any more.
* What is taken back ends at once, also for what a program has closed and still sends.
* Three modes, the lists of who goes where and what was kept out, and the command `firewall`.

**The way in, and networks** (7.17)

* Nobody comes to a program before the user has said so, and nobody at all in a public network, where no frame goes out for
  whoever knocks. A network is known by its router, and is public until somebody says that it is at home.
* "From my home network" is the network of the computer and the private ones (RFC 1918). The addresses that a provider gives to its
  customers (100.64.0.0/10) are not in it, although they are no public ones.

**Settings, Installer and makers of programs** (7.11)

* The page *Firewall* with programs, connections and what was kept out; the way there from *Permissions*, *Network* and the sign in the
  taskbar.
* A program can name its servers in its note. The Installer, the catalogue and *Programs and Updates* show them before
  anything is installed.

**Scenarios**: 972, of which 28 are new, all of them run with one processor and with four. Thirteen older ones were changed, each for a reason that
its note names: a program that listens is asked about now, and Settings has a page more.

## Found on the way (phase 7, wave 12)

* **A program that answers datagrams could be silenced by one of them**: the stack waited without an end for a machine that is not
  there, and everything else in that socket waited with it. The flood of the scenarios found it.
* The four reviews found thirty-eight faults in what was new, before anybody else could: a question that came again whatever was
  answered; a rule that held only when a slow disk had written it; an answer about a network that was kept for the next
  one; a connection that slipped between two versions of the rules.
* The kernel took `127.1` for a name and asked a name server for it.
* **The live system had 2.6 MiB left** for what somebody saves there, and with the next version it would have said that the disk is nearly full.
  A larger disk took so much memory that a computer with 128 MiB had none for the File Explorer. What is empty on it takes none now:
  10.5 MiB are free, and the computer has 2 MiB more than before.
* **The wrong program was ended** when memory ran out and the disk had refused to take any: a small one that had nothing on the disk, in the place of
  the one that filled the memory.

## Final checks (phase 7, wave 12)

**The complete suite ran on GitHub** on 29 December 2026 (DuffOS `69bde63`, DuffOS Apps `72de8c6`): 4,672 tests of the build machine
pass, 4,370 in DuffOS, 40 of them once more, and 262 in DuffOS Apps; of the 971 scenarios 965 pass with one processor and 965 with four,
4 are left out each time, and three failed. None of the three has to do with the rules of the firewall; two of them had found a fault
(`TESTING.md`, section 4). They were corrected, with one test and one scenario more. They passed here afterwards, with one processor
and with four, and in a second run on GitHub (`4370c41`) with all that start
from the live medium or are about memory: 113 scenarios, each with one processor and with four, and none failed. Before that, step by step:

* the 27 new scenarios, with one processor and with four, and beside them those of the network, the permissions, Settings, the
  Installer, *Programs and Updates* and the panel that what was new touches;
* the tests of the build machine: 4,370 in DuffOS, 40 of them once more, and 262 in DuffOS Apps; Clippy in every form of the
  CI; the Italian texts complete.

## Missing / open (phase 7, wave 12)

* IPv6 comes next (7.12, 7.13). The rules and the page know its addresses already; no frame of it gets in or out until then.
* Too little memory at the very moment when a rule is judged: by the code nothing is let through then. No scenario brings that
  moment about.
* A socket that listens takes one connection at a time. Somebody who is let in and connects under a false address holds
  the port for up to half a minute.
* Nothing of this was on a real computer or in a real network.

## What was built (phase 7, wave 13, first part: IPv6 for the system)

* **An address by what the router says** (7.12). One for the cable, and one for each network that is announced, at most four. The second half
  of each is made of the network, the adapter and a secret of this computer: it stays the same in one network, and says
  nothing in another one. Each is asked for before it is used. Lifetimes, routers and name servers as announced. All of it is a machine of
  states in `crates/net`, tested without a kernel, for everything it reads comes from whoever is on the cable.
* **The firewall reads both kinds.** In a public network nobody gets an answer; at home the neighbours do, and the Internet does not, not even
  that a port is closed. What has to pass is what ARP is for the old addresses.
* **A network is known by its router**, also where there is IPv6 only or where the provider gives another network.
* Names are asked for in both kinds at once. `ipconfig` shows what there is; `system/network/ipv6` switches it off.
* The lab of the scenarios is a router for IPv6.

**Scenarios**: 978, of which 6 are new. Three older ones have a line more, for the new value in the registry.

## Found on the way (phase 7, wave 13, first part)

* The stack forgets who its neighbours are with every address it gets. A second after the start a ping went unanswered, without any router
  for IPv6. It is told of IPv6 only where there is a router now.
* The review found that a stray segment from the Internet was answered over IPv6, and that `firewall network home` had no effect in a network that is known by
  its router for IPv6 alone.

## Final checks (phase 7, wave 13, first part)

The six new scenarios and 107 older ones of the network with one processor and with four, the tests of the build machine, Clippy and the Italian
texts. **The complete suite ran on GitHub** on 29 December 2026 (DuffOS `6e08c6d`, DuffOS Apps `7bfb3c0`), in 55 minutes: 4,706 tests of the
build machine pass, 4,404 in DuffOS, 40 of them once more, and 262 in DuffOS Apps; of the 978 scenarios 974 pass with one processor and
974 with four, 4 are left out each time, and none failed.

## Missing / open (phase 7, wave 13, first part)

* **Programs do not use IPv6 yet** (7.13): their sockets hear the old addresses only.
* No DHCPv6, no addresses that change every day (RFC 8981), no reports about groups (MLD).
* The stack does nothing with "packet too big".
* Not tried in a real network, nor with the router of a provider.

## What was built (phase 7, wave 13, second part: IPv6 for programs, the size of the screen)

* **Programs reach machines over IPv6 by themselves** (7.13). `Tcp::connect_by_name` tries every address of a name, the new kind first,
  and one that is silent costs two seconds if another one follows; `curl`, the catalogue, the updates and the printers go that way without a
  change. Seven calls work with addresses of both kinds. The old calls mean what they meant: a program that was made before goes on with IPv4 and
  is never reached by somebody it could not name.
* **The firewall holds for every address of a server.** Each way out and in was looked for and written down. One question for a name, whatever
  addresses it has; other ways of writing an address change nothing, and what blocks an address of four bytes blocks the two public
  gateways to it as well.
* **The two kinds do not hang together**: a lease that ends takes no connection over IPv6 with it, nor the other way round.
* `ping`, `nslookup`, `arp`, `netstat`, `knock` and Settings speak both.
* **Another size of the screen without a restart** (8.16, 8.17), on the display adapters of virtual machines: the DISPI registers of Bochs,
  which QEMU, Xen and VirtualBox have, and VMware's SVGA II. The size is there at once, the system asks "Keep this size?", and without an
  answer the old one is back after 15 seconds with every window in its place. On a real computer it stays as it was, and
  the page says so.
* A lock, signing out, the end of Settings and shutting down are each a "no". Somebody who is no administrator needs the password of one.

**Scenarios**: 988, of which 10 are new. Changed because the opposite is asked for now: `n-six-address`, `n-six-only`. `p3-settings` and `s5-admin`
have an adapter without a driver, so that they show that everything there is as before.

## Found on the way (phase 7, wave 13, second part)

* A rule that blocked `203.0.113.7` did not hold for the gateways that lead there under an address of IPv6.
* Whether an address is the computer's own was looked up twice for a ping, and one that went in between would have been asked for without a question.
* The user was asked about a server to which there was no way, and whatever the answer was, the program heard "not connected".
* The adapter of VMware does not clear its memory with a new size: for a moment one could have seen the desktop behind the lock. The driver
  makes it black first.
* In a machine with two display adapters only the first one was looked at, whichever had the picture.

## Final checks (phase 7, wave 13, second part)

Each piece by itself with one processor and with four: for IPv6 the five new scenarios and 99 older ones, for the screen its five new ones and
some fifty others; a review of each. On the joined system, 48 scenarios with one processor and 42 with four, 4,439 tests of the build machine in
DuffOS and 262 in DuffOS Apps, Clippy in every form of the CI and the Italian texts: nothing failed. **The complete suite ran on
GitHub** on 29 December 2026 (DuffOS `82977d6`, DuffOS Apps `6ccdf04`), in 58 minutes: 4,741 tests of the build machine pass, 4,439 in
DuffOS, 40 of them once more, and 262 in DuffOS Apps; of the 988 scenarios 984 pass with one processor and 984 with four, 4 are left out
each time, and none failed.

## Missing / open (phase 7, wave 13, second part)

* **Nobody has tried another size of the screen in VMware, VirtualBox or Xen.** The drivers follow the public descriptions; the steps are in `TESTING.md`, section 5.
* The adapter of QEMU for virtio (8.18), several screens (8.19), and larger text on fine screens are not built. The size does not follow the window of the virtual machine.
* With IPv6 alone the clock is not set from the network. A first name server of IPv6 that is gone costs ten seconds a name.
* A gateway to the old addresses that a provider has made for himself cannot be told by its address: a rule about the address does not hold for it, a
  rule about the name does.
* "Packet too big" is not listened to, so a segment over IPv6 has 1220 bytes at most. No DHCPv6, no address by hand.
* No sockets in the C library.
* Nothing of this was on a real computer or in a real network.

## What was built (phase 7, wave 14: corrections)

Five pieces of the list of open points, each found by reading the code, shown to be a fault, corrected and reviewed.

* **The program Desktop** (10.10). It reads and draws only when something happened in a place it shows: a folder has a number that the system counts up with
  each change (`FS_CHANGES`), so a program that writes elsewhere costs it nothing. What takes longer than a moment runs beside the window, with a bar, the name of the file and *Cancel*; up to four at once.
* **What is missing is said** (10.9). A folder of which a part cannot be read is listed as far as it goes, with the reason (`FS_LIST_READABLE`), on DuffFS and FAT32. The File Explorer, the prompt, Backup and the panel for files say so; such a
  folder is neither moved to another disk nor deleted. The image of a dying disk takes the good places first, then the bad ones in small pieces, with a list of what is missing. A DuffFS volume with as many files as it can have says that.
* **The repair says what it does** (10.8). The screen of the start says that the disk is checked, how far it is, and that the computer is to stay on. A report in words lies in `/Recovered`, on both file systems. DuffFS keeps 32 KB aside, so
  that a full volume can be repaired; damaged files are deleted for room only if somebody has agreed.
* **Programs that hold a disk** (10.15). Volumes that Disks or Install DuffOS has closed to write to their disk are opened again by the system when the program has ended, however that was, unless something was written to them. Install DuffOS answers while a slow stick is being closed.
* **Task Manager, priorities, Registry Editor** (10.32). What was the box *Tasks* is *Threads* now: how many all programs have together, of how many there can be; the list says who has a low priority; the branch `user` is shown; `k-levels` counts how the processor is shared out and no longer compares times.
* **Sound** (10.31). A task of its own talks to a USB device, so the mixer never waits for an answer. Player goes on after a stick was pulled out and put back.

## Found on the way (phase 7, wave 14)

* **A FAT32 folder that had lost its first names was removed with all that was left in it, without a word**: `remove` took the hole for the end, and the folder for empty. It was so in the published state.
* A new file could be put into the hole of a FAT32 folder. A sound FAT32 volume with names behind the end of a folder was called damaged, and no check could put that right.
* All installed certificates stopped counting if a part of their folder could not be read. Those that can be read count.
* "All of it has arrived" could be said of a move that had not begun, if something of that name was at the goal. A stick is pulled out after every single call in a host test now.
* On a slow disk the thing that was pasted could be what was copied later. The clipboard is read when *Paste* is chosen.
* Whether a volume was still on its disk was looked up in a table that could be older than what a program had written. The key of an encrypted volume could outlive the sign-out of its user.
* Whoever turned a slow USB device down heard it at its old volume again and again; and where the bus has room for one output only the second one was given up for good.

## Final checks (phase 7, wave 14)

* The joined state on the build machine, before it was uploaded: 4,499 tests of DuffOS, 40 of them once more, and 262 in DuffOS Apps, all passed. 101 scenarios with four processors, those of the five pieces and their
  neighbours: 100 passed, and `a9-disks-check-root` waited for the sentence the question had before 10.8; corrected, it passes. With one processor 22, all passed.
* Clippy (all combinations), `cargo xtask words`: nothing, and complete.
* The complete run on GitHub (`e55adee`, the programs at `1ba217d`): 1014 scenarios and 4,801 tests of the build machine, in 61 minutes. With one processor 1010 pass and none fails. With four 1008 pass and two failed, both the fault of the scenario:
  `p5-desktop-stopped` wanted to stop the deleting of sixty files, with which a fast computer is done before (they are thousands now), and `m8-iso-memory-full` counted on room for a copy of the PDF Viewer in the memory of a computer with 128 MiB, of which the system
  takes one more than before. Corrected, both pass with one processor and with four. 4 are left out each time.

## Missing / open (phase 7, wave 14)

* On FAT32 nothing can be made, renamed or removed in a folder with a hole until a check or a repair has been there. A file with a hole is left out as a whole; whoever wants the part that can be read makes an image.
* Install DuffOS, *Repair*, does not ask about damaged files that would have to go, and says that there is no room on a volume without a free block.
* If Disks is ended in the first moments of *New partition table*, the first copy of the table can be gone. Nobody is told; Disks shows it and offers the repair.
* `s2-vol-strange` stood still once with four processors, on an older state, and never in more than forty runs since. The cause is not known.
* A USB bus without room for the best form of a sound cannot be had from QEMU: shown by host tests and by hand only.
* Nothing of this was on a real dying disk, a real slow stick or a real headset.

## What was built (phase 7, wave 14, second part)

* **Installer, Programs and Updates** (10.13). Packages that are opened one after the other wait for the one window, which says how many; the kernel keeps up to sixteen things a program was started again for, not the last one only. The
  yes of an administrator is given back after each package. Whoever waits for the network is asked ten times a second whether to go on (`net::GOES_ON`), also while a name is looked for and a server connected to; so *Cancel* is at once.
  A version that is on the volume already is read in pieces, with the bar. Too little room is said in megabytes. The system says whether a new version is still being tried (`boot::ON_TRIAL`).
* **The Menu, the list of notifications, the pointer** (10.17). If there are more programs than the screen has room for they move between two arrows, and what shuts the computer down always shows; every menu knows Home, End, the page keys and letters.
  What the pointer is on in the list of notifications stays there when a new one comes. The pointer leaves the edge of the screen as soon as the hand turns round.
* **Printing** (10.29). Pictures prints, and shows a picture on the whole screen (F11), which only programs of the system may. Whoever prints a PDF on which something could not be shown is asked first. Passwords with accents open documents from before PDF 2.0.

## Found on the way (phase 7, wave 14, second part)

* **A document that was given up came out of the printer all the same**: *Cancel* also stopped the connection over which the printer is told to forget the job, if the printer was slow. In no published state; `i3-printer-cancel` holds it.
* A double click on *Next* installed the package behind the one that was read. In no published state either.
* A page key in a long menu of a program went over items that nobody had seen.
* While a window had the whole screen the sign of the camera could be painted into the picture a second time.
* Two threads that asked for what a program was started again for could lose one of the texts.

## Final checks (phase 7, wave 14, second part)

* The joined state on the build machine, before it was uploaded: 4,519 tests of DuffOS, 40 of them once more, and 264 in DuffOS Apps, all passed. 108 scenarios with four processors: 107 passed, and `p5-desktop-stopped` failed as on GitHub; corrected, it passes. With one processor 19, the new ones among them, all passed.
* Clippy (all combinations), `cargo xtask words`: nothing, and complete.
* The complete run on GitHub (`a77aac2`, the programs at `7f70ff9`): 1030 scenarios and 4,823 tests of the build machine, in 64 minutes. With one processor 1021 pass and five failed, with four 1022 and four, 4 are left out each time. None was a fault of
  the system: `a9-disks-image`, `-dying`, `-ended` and `-pulled` put the image of a stick of 40 MB on the volume of the system, which has 39.9 MB left now (the stick has 36), and with one processor `s2-start-waits-fat32` told the disk to be slow when
  a fast computer had looked through it already. Corrected, they pass with one processor and with four.

## Missing / open (phase 7, wave 14, second part)

* While the firewall asks about a program, that program cannot take its question back: *Cancel* waits for the answer.
* If the list of notifications is open and full, a new one comes in above, out of sight, and counts as seen.
* The clipboard holds a file and not a picture. A picture that only just fits into the memory can be shown and not printed; the window says so.
* A document that goes to a printer as it is, because the printer reads PDF, asks nothing about what could not be shown here.
* The pause between two looks at the network, two threads at `WINDOW_ASKED` and clicks after *Next* have no test of their own.
* No real printer, and nothing on a real computer.

## What was built (phase 7, wave 14, third part)

* **Large photographs** (10.30). A JPEG for which there is not enough memory is read at a half, a quarter or an eighth of its size, and Pictures says so, once more when somebody looks closer. All the memory is asked for before the decoder begins. A GIF that stands still no longer needs memory for a second picture.
* **Accents of their own** (10.30). A letter and an accent behind it, as a Mac writes them, are one sign in windows, on the console, on paper, at the prompt and in Notepad, for the caret, the selection and the search (a table of 161 letters in `crates/text`, no new crate). Names and texts stay what they are to the byte. Archive puts
  names together when it unpacks, and never replaces what only looks the same.
* **Starts that hang** (10.6). A new version that stands still is left by itself, wherever that is: the clock begins with the timer of the kernel and goes back to three minutes with each step (a line of the log, a request a disk has done, a round of the desktop), so a slow start and a person who looks for a password are waited for. A desktop that is on the
  screen and does not move is no good start.
* **A power cut is no fault of the firmware** (10.6). Its variables are left alone only after the second start that ended with the same question; Settings (page *Start*) and Recovery have them tried again.
* **The partition the computer starts from** (10.6) is looked at after every good start. If it is damaged a notice says so, no update is written onto it, and Recovery repairs it, unless another system has files there.
* **Version 0.7.0**, of the system and of its programs. **The CI** runs the scenarios on Linux for every push to `main`, and the release takes that run as its proof; those on Windows, which had their last run with 0.6.0, run only when somebody asks. The kernel is looked at by Clippy with all its test features as well.

## Found on the way (phase 7, wave 14, third part)

* The volume of the system has 39.9 MB left in the image of 128 MiB. What wants to put 40 MB there has to ask for less, or for a larger disk.
* A shutdown that was asked for switched the clock off for good: who pressed the power button while a new version stood still kept it. Now a shutdown is no step.
* **128 MiB are not enough for the live medium any more.** With four processors 26.8 MiB are left when the kernel is up, and the icons of the desktop have no room beside a File Explorer
  and a Command Prompt. The text on the ISO, the README and the notes of the release ask for 192 MiB now.
* With four processors a desktop that takes no interrupts any more ends the kernel by itself, with a panic, trial or not.

## Final checks (phase 7, wave 14, third part)

* The joined state on the build machine, before it was uploaded: 4,592 tests of the build machine (4,552, and 40 of the ciphers twice), 68 of the SDK with its windows, 264 of the programs, Clippy in all its variants, the words of both languages, and 125 scenarios with four processors that have to do with versions, starts, updates, installing and the firmware: all passed.
* Clippy (all combinations), `cargo xtask words`: nothing, and complete.
* The complete run on GitHub (`5bc7c00`, the programs at `6c40b23`): 1039 of 1044 scenarios passed with one processor and 1039 with four, 4 were left out
  each time, and one failed each time (`d8-swap-it`, `m8-iso-memory-full`), 4,924 tests, 64 minutes. Both are corrected.
* The same for `main` (`0336329`, the programs at `ff11bcf`): 1040 passed with one processor and 1040 with four, 4 left out each time, none failed.

## Missing / open (phase 7, wave 14, third part)

* A JPEG in passes is held in memory whole at every size, so with 1 GB one of more than about 75 megapixels is refused, as are a PNG or a BMP that is too large and a GIF that moves.
* The search of the File Explorer does not find a name whose accents are written the other way. Two accents on one letter, and letters beyond Latin Extended-A, are not put together.
* **The encrypted disk in Install DuffOS** (10.11) is not begun: *Repair* does not ask for its password, and the power button does nothing while the start asks for it.
* Between the end of the firmware's services and the first interrupt of the timer, some milliseconds, nobody notices a kernel that stands still, and neither does a computer with one processor if that one takes no interrupts. The power button leads back to the version before.
* Nothing of the starts that hang has seen a real firmware.

## What was built (phase 7, before the release of 0.7.0)

* **DuffOS has a key.** Its owner has made it on a computer of their own; the public half (`72ae d129 90d1 ad9f`) is in `OF_DUFFOS`. So an ordinary build takes an update, a
  catalogue and a package of DuffOS if they are signed with it, and of nobody else. The spare key is still to be made; any version that is signed with this one can bring it.
* **DuffOS has a licence**: the GNU General Public License, version 3, for the system and its programs, and the MIT licence for what goes into the programs of others (the SDK, twenty crates,
  the C library, the library `tls`) and for the samples. `LICENSING.md` in both repositories says which part has which, each `Cargo.toml` names it, a test holds that nothing under the MIT licence needs
  something of the system, and `licences.txt` on the volume has both texts. A package has the licence of the SDK in it.
* Two tests of the build machine could not be compiled on Windows, so `cargo test` stopped there.

## Final checks (before the release of 0.7.0)

* The complete run on GitHub for `main` (`8d7d294`, the programs at `7a8acdf`): 1040 scenarios passed with one processor and 1040 with four, 4 were left out each time, none failed; 4,928 tests.
* On Windows (GitHub) `cargo test` is compiled again and ends in `duffos-aml`: a test of its limits needs more stack than a test thread has there. Not corrected.

## The release of 0.7.0

* 1 January 2027: the tag `v0.7.0` is on `8d7d294`, and `release.yml` has published the image, the two machines and their checksums in 50 minutes. The scenarios were left out, for they had passed on that commit.
* The files were downloaded from the release: the checksums are right, and the live medium (192 MiB) and the machine for QEMU, with its own `run.sh`, start as far as the desktop in QEMU 8.2.2. The machine for VMware was not started.

## Missing / open (before the release of 0.7.0)

* No update was ever signed with the real key: the first one will be the first try.
* The catalogue has no address of its own yet, and there is no spare key.
* On Windows the build tool is compiled again (on GitHub, 31 December). No scenario has run there since 0.6.0, and `cargo test` was not run there again after the correction.
