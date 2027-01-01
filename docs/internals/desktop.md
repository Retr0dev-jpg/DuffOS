# Desktop

* **Windows**: a window is a pixel surface (its client area) that the
  kernel keeps for a program, and a queue of at most 64 events: keys,
  mouse presses, moves and releases with the count of clicks, the wheel,
  a new size, focus gained and lost, a menu choice, the request to close.
  The values that threads put there have room of their own, 32 of them, and
  none gets lost: whoever comes with one more is told that there is no room.
  The program draws whenever it likes and hands over the part that
  changed. Many hand over all of the window for one letter, so the kernel
  compares what comes with what is there while it copies it, and keeps up to
  eight parts that are different: only those are painted. When the user changes
  the size, the desktop gives the window a new surface and the program draws it
  again.
* **Window manager** (part of the desktop task): the frame around each
  client area, with the title bar and its three buttons; the order of the
  windows from back to front; focus; moving, resizing from the eight edges
  and corners, maximizing, minimizing; halves and quarters of the screen, by
  the mouse and by the keys (which place it is and what each key makes of it
  is code without a screen, `duffos_kcore::places`); Alt+Tab and Alt+F4. A
  new window is placed a step down and to the right of the one before it.
* **Taskbar**: the list of programs, a button per program (or per window, by
  a setting), the signs (the network, drawn from its snapshot and again when
  its task says that something changed, the sound, the battery, the bell, the
  layout of the keyboard, and the camera, as long as a program has an interface of
  that class), and the clock (counted on from the answer of a time server or from
  the real-time clock, and shown by the place that is chosen). For a button
  that stands for several windows the desktop makes a small picture of each
  window from the window's own pixels, every pixel of the picture being the
  mean of up to sixteen of the window's, and makes the pictures again once a
  second while they are shown. Where they do not fit side by side they stand in
  several rows, and get smaller if those would not fit on the screen.
* **Notifications**: the desktop keeps the last fifty, of the kernel and of
  the programs. Which are on the screen, for how long, which make room for a
  new one, and how many a program may tell, is code without a screen
  (`duffos_desk::notices`), with tests. One can have a folder behind it, which
  a click shows: that of a stick that was plugged in.
* **Languages**: the texts are read at the start, before anything can be
  plugged in that the user is told about, and again when `system/language`
  changes. What the desktop draws is marked in the source like the texts of the
  programs.
* **Icons on the desktop**: no service of the kernel since 0.5. The
  kernel gives the background of the screen to the program Desktop
  (`/System/Apps/desktop.app`) in place of a window, starts that program
  at boot and again if it falls, and the program draws an icon for every
  file and folder of `/Home/Desktop`, in the cells of a grid from the top
  right corner.

* **Registry**: a service that holds every value in memory, reads the files in
  `/System/Registry` at boot and writes the file of a branch at every change:
  the new text beside the file, then in its place in one step, so that an
  interruption leaves the old text or the new one. The value holds from the
  first moment; the call that sets it comes back when the medium has it. The
  branches of a user come and go with him: their files are read when he signs
  in and forgotten when he signs out, and the log says which of his keys was
  changed but not to what. It counts its changes; a program that follows a part
  of it asks whether anything at or below a key has changed since a count, and
  may hear of it before the medium has it. The desktop is told of a change to
  the settings it acts on and applies it at once, and the kernel's task makes
  the list of the programs again when a key under `system/programs` changed.
* **Packages**: `crates/pack` reads and checks a package, installs it (a
  journal, the files in a folder beside their place, the old version moved
  aside, one rename, the keys, the journal gone) and takes a program off again.
  The Installer, Settings and the command `uninstall` use it through the SDK;
  the kernel uses the same code at boot, right after the registry is read, to
  undo an installation whose journal is still there. The signatures (Ed25519)
  are checked by the programs, with the crate that HTTPS has as well; the
  kernel has none of it. `install::check` is the one way to an installation,
  and the one place that says no to a wrong signature, to another maker, and to
  a program that needs something that is not there.
* **The file of a new version** is made like a package and begins with another
  word, so that nobody takes one for the other. It may have only the files that
  belong to a version of the system, and only who has made this system may sign
  it (`crates/pack/src/system.rs`). It is written into
  `/System/Versions/<version>.new`, read again against the sums, and gets its
  name last; from there on it is what [Starting an installed
  system](../guide/starting.md) says. The partition the computer
  starts from is held all the time, so that two cannot do this at once.
* **Menus**: every menu on the screen (the list of programs, the menus of
  the right mouse button, the menu bar of Notepad) is shown by the
  desktop. A program only names the items; the desktop follows the pointer
  and the keys and sends the choice back as an event. That is why they all
  look and behave the same and can reach beyond the edge of their window,
  why the rows of a menu that is too long for the screen are closer together,
  and why one setting (`system/keyboard/shortcut hints`) takes the keys
  named beside the items out of the menus of every program at once.
* **Clipboard**: one for the whole system. It holds either text or the
  names of files and folders that were copied or cut, never both.
* **Dragging**: what the mouse carries from one window to another, the
  desktop carries. A program hands over paths, with a picture and one
  line, while the user holds the left button down in its window. The
  desktop shows them beside the pointer, tells the window under the
  pointer where the pointer is, shows a sign for what that window
  answers (nothing, a move, a copy), and tells both windows how it
  ended. The window the things are let go on does the work. Who is told
  what, and when, is code without a screen (`duffos_kcore::drag`), with
  tests on the build machine.
* **Program manager**: knows the programs there are (the twenty-one of the system
  that have windows by a fixed list, what was installed by a key of the
  registry, each by what the note of its file says), starts one on request and
  makes its window, cleans up after it has ended, and ends one the user wants
  ended (see [Tasks](tasks.md)).
* **Composition** (`kernel/src/gui/desktop/paint.rs`, `crates/gfx/src/scene.rs`):
  the desktop draws the background, the windows with
  their shadows, the taskbar, the menus and the pointer into a copy of the
  screen in ordinary memory, and copies the rectangles that changed to the
  framebuffer, so nothing is ever seen half drawn. (It does not wait for the
  screen: while something moves, the upper part can be one picture newer than the
  lower one for a moment.) All that can be seen is a list of layers, from the back
  to the front, and each says how far it reaches and what of that hides everything
  below it.
  * What has changed are up to 32 parts that never overlap. For each of them
    painting begins at the topmost layer that covers it, and what lies behind is
    not painted at all; where a layer covers only a piece of the part, that is
    painted by itself.
  * What changes in a window that others lie over is painted as far as it can be
    seen. While a window is moved or resized only what the movement uncovered and
    covered is drawn again.
  * The pointer is laid on the finished picture, and what was below it is kept and
    put back, so nothing is painted because it moves.
  * What that saves was counted in pixels: typing in Notepad draws 4 % of what it
    took before, a moving picture of 200 by 200 half a per cent, the open Menu a
    third. **How long it takes on a real screen is not known** (see [Real
    hardware](../guide/real-hardware.md)).
  * A test build with `check-painting` paints every picture once more, all of it and
    from the back to the front, and stops at the first pixel that is another one.
    The same is done without a kernel, with desks that are put together by chance
    (`crates/gfx/tests/scene.rs`).
* **Drawing**: everything is drawn by the CPU with whole numbers: text
  from a font whose characters come as 8-bit coverage values, which gives
  smooth edges on any background; rounded rectangles, soft shadows and the
  icons (described by a few lines, circles and rounded rectangles, and
  turned into pixels when they are first needed) with edges smoothed by
  sampling each pixel at several points. All of it is the crate
  `crates/gfx`, which the programs draw with as well; one file of it,
  `theme.rs`, holds all colours and measures. A letter that was drawn once in a
  colour on a plain ground is kept, 256 of them at most in 136 KiB, and copied the
  next time (`glyphs.rs`); on a computer with little memory there are fewer, or
  none. A colour there is a role
  (the ground of content, text that matters less), and a palette says what
  each of the 29 looks like in the light theme and in the dark one; a test
  holds every pair that is written on each other to the contrast it needs
  to be read, in both themes and with every accent.
* **Font**: Noto Sans Mono, regular and bold. The kernel and every program with
  a window carry the characters Western Europe writes with, at 16 pixels; the
  euro sign, dashes, quotation marks and a few more are drawn by hand
  (`crates/gfx/src/extra.rs`). The files in `/System/Fonts` have those of
  Central Europe, Turkish and the like as well, each at one of four sizes, 16,
  20, 24 and 32 pixels; whoever has to draw a character that is not built in
  reads the one for 16 pixels then. The largest is what a text is printed with;
  on the screen nothing uses the larger ones yet. What no file has either is
  shown as `?`; the text itself stays as it is, also when it is saved.
