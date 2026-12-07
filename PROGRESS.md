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
