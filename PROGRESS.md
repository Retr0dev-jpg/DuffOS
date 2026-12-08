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
| 3 | Window manager: move, resize, minimize, maximize, close, focus, shortcuts (`gui/desktop.rs`) | done | `build/scratch/p2-wm.txt` (keyboard start of Notepad, drag by the title bar, resize at a corner, maximize and restore by double click, Alt+Tab, Alt+F4) and `build/scratch/p2-prompt-wm.txt` (minimize button, menus of the title bar and of the desktop, 12 windows open, the notice when a 13th is asked for) in QEMU; `desktop|` lines of the serial log and screenshots `p2-wm-*.png` |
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
| 21 | A program does not run before its start is in the log (`user/mod.rs`) | done | `p2-command-prompt` failed once because `notepad| opened /readme.txt` came before `Started notepad (window 4, opening /readme.txt)`: the task of the new program could run before the one that started it had written its lines. It waits for them now; the scenario, which waits for the two in that order, is the test |
| 22 | Test builds measure how quickly windows react (`kernel/src/gui/timing.rs`) | done | The lines `desktop| timing: ...` in the log of every scenario with `test-mirror`; the same code in a copy of the last commit for the numbers of 0.3 (final checks) |
| 23 | The build tool: where a program goes on the volume (`Program::is_at`) | done | Host tests: `xtask` 29 (1 new) |
| 24 | The registry crate knows programs and kinds of files: `programs` (the five of the system, `system/programs/<id>`, ids) and `types` (ending, name of the kind, picture, content, program; `types/<ending>/...`) | done | Host tests: `duffos-registry` 41, of which 12 new (the list with and without keys, keys that name nothing or one of the system's programs, ids; every kind with and without the registry, values that cannot be used, a program for programs refused) |
| 25 | Pictures by name or as a drawing (`crates/gfx/src/icons.rs`: `Drawing`); the note of a program read by parts (`duffos_exe::read_note`); the keys `icon`, `single`, `opens` in `program!` | done | Host tests: `duffos-gfx` 20 (6 new: every shape, layers, what is wrong with a description and where), `duffos-exe` 22 (4 new: the note found in a file that is read in pieces, a file cut inside it, a note that is too long), `duffos-sdk` 13 (1 new) |
| 26 | Kernel: programs by what their files say (`apps.rs`: `Identity`, `refresh`), the Menu from the registry (`gui/desktop.rs`), call 89 for the picture of a running program (`user/tasks.rs`) | done | `p4-menu-registry` and `p4-menu-registry-2`; every scenario starts programs from the Menu, the taskbar or the desktop icons; `p3-task-manager` (the pictures in the list) |
| 27 | The build tool holds the notes of the system's programs against `SYSTEM` (`xtask/src/programs.rs`: `check_note`) | done | Host tests: `xtask` 30 (1 new: a note that agrees, each of the four ways it can differ, a picture that cannot be read) |
| 28 | SDK: `programs` (what a file says about its program, the programs the system knows, the kind of a file), the chooser of "Open with" (`gui/widgets.rs`: `Chooser`) | done | `p4-file-kinds` (the lines `chooser| ...`) |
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
| A `.txt` is opened by the program the registry names | `p4-file-kinds`: `notes.txt` opens in Notepad while the registry says nothing (`explorer| opened /Home/notes.txt with /System/Apps/notepad.app`); after `reg set types/txt/program = peek` the same Enter opens it in Peek |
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
| Scenarios install `clock` by double click | `p4-install`: in the File Explorer `/samples/clock-1.0.0.duff` is a "Package" with the picture of one; a double click starts the Installer (`explorer| opened /samples/clock-1.0.0.duff with /System/Apps/installer.app`), which says what the package holds (`Clock 1.0.0 (clock), 2 files, for /Apps/Clock`) and asks: "Install Clock 1.0.0? It goes to /Apps/Clock and into the Menu, and takes 104 KB on the volume. Packages are not signed: nothing says who made this one."; after "Install" the log has `[  OK  ] Installed Clock 1.0.0 in /Apps/Clock (from /samples/clock-1.0.0.duff)` |
| ... find it in the Menu, start it | `p4-install`: the Menu lists Clock between the Command Prompt and Settings and starts it (`clock| Clock 1.0.0 shows hours and minutes, and counts 24 of them`); the key H makes it count 12 hours and keep that in `apps/clock/hours` |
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
