# Decisions: Desktop, windows, languages and looks

* **Icons are drawn, never emoji** (a rule of the project, set by its
  author on 10 December 2026). Every icon of the system and of its
  programs, in a window, in the Menu, on the taskbar or on the desktop, is
  one of the system's pictures (`crates/gfx/src/icons.rs`, by name) or a
  drawing made of the same shapes (a program's `icon` line). No emoji, and
  no other character, ever stands in for one. The pictures then have one
  look across the whole desktop, and the font of the system has no such
  characters anyway. A picture that is missing is drawn and added to
  `icons.rs`, as `registry` was for the Registry Editor. The same holds for
  drawings of DuffOS screens made to show a design before it is built.
* **Window placement.** Every window that is opened is placed a step
  down and to the right of the last one, and is made smaller if the
  screen is. The smallest screen the desktop is meant for is 640x480.
  (Up to 0.4 the desktop started with two windows, a File Explorer and a
  Command Prompt, side by side where the screen had the room. A test
  build can still start that way; see the feature `start-windows` in
  [TESTING.md](../testing/README.md).)

The desktop of phase 2 (windows, taskbar, mouse, Notepad, the new File
Explorer) left more to decide. Again the simplest option that matches what
was asked for was taken:
* **Twelve windows at most.** Every window owns the pixels of its client
  area, and every program is a task with a stack. A fixed limit keeps
  both bounded and gives the taskbar a number of buttons it can show; a
  thirteenth window is refused with a notice. (Since phase 7 this is the
  number of programs with a window, and their further windows have a limit of
  their own; see below.)
* **Questions and the choice of a file are panels inside the window**, not
  windows of their own. A question belongs to one window, which waits for
  the answer while every other window goes on working. That needs no rule
  for windows that block other windows.
* **Menus are drawn by the desktop**, not by the programs, so that every
  menu looks and behaves the same and can reach beyond its window. An
  item is chosen when the button goes down on it.
* **Alt+Tab without a panel.** It brings the window that was in front
  before straight to the front; with Alt held down, further presses go
  further back. There is no list of windows to look at meanwhile: the
  taskbar shows the same thing.
* **A maximized window fills the screen above the taskbar.** The taskbar
  stays visible and usable.
* **One font of fixed width**, with smooth edges, regular and bold, at 16
  pixels. Text layout stays grid arithmetic in the whole system, in the
  terminal as in a menu, and the kernel needs no floating-point numbers.
  Since phase 7 the volume has the font in three larger sizes as well, for
  the day the desktop can be scaled; the largest is used on paper already.
* **Another screen size needs a restart**, on a real computer. Only the firmware can change
  the size there, and it is gone once the kernel has taken the machine over; a
  video driver of DuffOS's own would be one per graphics chip, each of thousands of lines. So the size
  is decided at boot, and Settings says what it will be after a restart
  and offers to restart. The adapters of virtual machines are simple, and since phase 7 DuffOS
  drives them itself (`kernel/src/drivers/screen/`): there the size changes at once. `reg set` stays for
  the next start everywhere, because it writes the value before anybody has seen the size.
* **Automatic means the screen's own size, within reason.** Text has one
  size, 8 by 16 pixels, and gets hard to read on anything finer than
  1920x1200. A screen with more pixels than that gets the largest size of
  its shape below that limit, unless a size is chosen in Settings. Where
  the firmware passes on nothing about the screen, the rule of the first
  versions stays: the largest size offered up to 1280x800.
* **One button per program**, as in the picture that came with the
  request: a button for several windows shows their number and opens a
  panel with a small picture of each. The pictures are what the windows
  show at that moment. The panel opens on a click and when the pointer
  rests on the button; only after a click does it take the keyboard.
* **Settings and Task Manager have one window each.** There is one set of
  settings and one list of tasks; opening either again brings its window
  to the front.
* **The icons on the desktop were fixed**, up to 0.4: six of them, in two
  columns at the right edge, drawn by the kernel from a table. They could
  not be moved, added or removed, only hidden all at once, and the
  desktop was not a folder. Phase 5 changed that; see below.

Phase 4 (a user space and a kernel space, a registry, a place for the
programs, a way to build and to distribute them with an installer, kinds
of files) was planned in `PLAN.md` before any of it was tried. Where the
code showed a simpler or safer way than the plan proposed, that way was
taken:
* **One crate draws for both sides** (`crates/gfx`), so that a program
  looks like the desktop without a second copy of the look to keep in
  step.
* **A picture is a name or a drawing.** A program names one of the
  system's pictures or describes its own with a few shapes on a grid of
  64 by 64, inside its note. No picture file format had to be invented.
* **An alarm rings by bringing its window to the front.** There was no sound
  in DuffOS when this was decided, and there were no notices of programs
  that stay. The system call that brings a window to the front was for
  programs of the system; now every program may call it for its own window,
  and only for that. Since phase 7 a notification says it as well, which is
  still in the list if the window was closed over it. That it is heard, too, is
  to come.

Phase 5 (a desktop that can be arranged like the desktop of any system,
and a system that starts with no program open) was planned in
`PLAN-PHASE-5.md` and agreed before it was built:
* **The system opens no program at its start.** The two windows of the
  first versions were there to show that something works. The scenarios
  that were written against them keep them through a feature of test
  builds, `start-windows`, which a release cannot have; the scenarios of
  this phase start as the system of a user does.
* **The desktop is a folder**, `/Home/Desktop`, and an icon is a file or
  a folder in it. Nothing about an icon is kept anywhere else but the
  cell it stands in, so every program that can write a file can put
  something on the desktop, and what the desktop shows cannot disagree
  with what the File Explorer shows of the same folder.
* **A shortcut is a text file** with the ending `.link`: a first line
  that says what it is, and one line that names a program or a path. A
  program is named by the id the registry knows it by, not by the path
  of its file, so the shortcut still leads to it after an update has
  put the file elsewhere. Like the registry, it can be read and written
  with `cat` and `echo`.
* **The icons are drawn by a program**, the Desktop, not by the kernel.
  Reading folders, reading what users wrote into shortcut files and
  working out what opens what is exactly the kind of code phase 4 took
  out of the kernel. The kernel gives the Desktop the background of the
  screen in place of a window (it is window 0, lies behind every other
  and has no frame), and keeps what it had: the windows, the taskbar,
  the menus. A Desktop that falls takes the icons with it for a moment,
  not the system: it is started again, up to three times within a
  minute.
* **The Desktop has no picture of the background.** A program draws in
  its own memory and hands over what changed, and the kernel keeps the
  picture of the window. For a window as large as the screen that is
  3.7 MiB on each side, and the program's half is more than a system
  with little memory can spare. A second drawing call takes one
  rectangle without a copy of the rest, and the Desktop draws in pieces
  of 192 KiB at most, whose memory it asks for once and keeps: drawing
  the icons again never needs memory that another program may have
  taken in the meantime.
* **What the Desktop has to say, another program shows.** A question of
  a program is a panel inside its window, and the Desktop has no window
  that could not lie behind another. It starts Message, a program of
  the system with a window of its own, which ends with the number of
  the button that was chosen.
* **The File Explorer and the Desktop share one library** (`files`, in
  `DuffOS Apps`): what a file is, which picture it has, what opening it
  does and in which words a refusal is said. An icon on the desktop and
  a row of the list are the same thing shown twice.
* **A click on the background takes the keyboard**, away from the
  window in front, so that the arrow keys and Enter work on the icons.
  Up to 0.4 such a click changed nothing.
* **Where an icon stands is a cell, kept in the registry** under the
  Desktop's own keys (`apps/desktop/places/2.5 = Settings.link`: the
  third column from the right edge, the sixth cell down). A cell and not
  a point, so that a place means the same on every screen; and a screen
  that is too small for a place forgets nothing: the icon stands in the
  nearest free cell for as long as that screen is used, and its key
  stays as it is. The columns reach from one side of the screen to the
  other: where the width is more than the cells of 96 pixels need, what
  is over lies between the columns in equal parts (four or five pixels
  at 1440x900, none at 1280x800), and no strip is left at the far side
  that icons cannot be put on. The rows are not spread: what is over
  there is above the taskbar.
* **Icons that are dragged on the desktop are shown on their way**: the
  Desktop draws them as far from their cells as the pointer has gone,
  faint (`icons::draw_faint`, which lays the layers of a picture over
  each other before it makes the whole faint), and lets each go to the
  cell it is shown nearest to. Nothing marks the cells beforehand.
* **Choosing several things is written once**
  (`duffos_explorer::Selection`, with the words that name several things
  in a question or a line of the status). The list of the File Explorer
  and the icons of the desktop use the same code, and so do deleting,
  copying, pasting and the properties of both (`files::act`): a click
  with Ctrl means the same in the two places because it is the same.
* **A program may ask for another size of its window**
  (`window::SIZE`). The system still makes the window, and the desktop
  decides what becomes of the wish: it keeps the window inside the
  screen. Message uses it, to be as high as the text it shows.
* **A shortcut that is made for the user is made in one place**
  (`duffos_desk::shortcut::place`), whoever asks: the File Explorer, the
  Desktop, the Installer or Settings. It names a program by its id and
  calls the icon as the program calls itself, and it gives a name that
  is taken its number.
* **Uninstalling takes the shortcuts on the desktop, and no others.**
  They lead nowhere without the program, and the desktop is where the
  system itself puts them. A shortcut elsewhere is a file of the user in
  a folder of the user: the system does not search the volume for it,
  and it says by itself what is missing. Settings removes them, the one
  place a program is taken off, after the program is gone: the package
  crate knows folders and keys of a program, not the desktop.
* **The standard icons are put back one by one**, by where they lead.
  A new volume gets its seven from the build tool and an old one from
  the kernel, once; after that they are the user's files, and nothing
  writes them again unless the user asks.
* **A drag is carried by the system, not by the programs.** The kernel
  gives the mouse to the window it was pressed in, and no other window
  hears of it: that is why dragging between windows was first left out
  of 0.5, and why it became a thing of the system when it was asked for.
  A program hands over what the user took hold of (three calls beside
  those of the clipboard), and the desktop does everything that two
  programs would otherwise have to agree on: the panel beside the
  pointer, which window is under it, the sign for that window's answer,
  Escape, the taskbar. The window that is dropped on does the work, with
  its own rights and its own questions, through the code that pastes: a
  drop asks what Paste asks and says what Paste says. A program that
  knows nothing of all this takes nothing, by doing nothing, because the
  answer of a window is "nothing" until the program says otherwise.
* **A drag begins by the user's hand, and is nobody else's business.**
  The kernel takes what is to be carried only from the program whose
  window holds the mouse by its left button at that moment, and only the
  program whose window the pointer is over can read what is carried: a
  program can neither begin a drag by itself nor watch what is dragged
  elsewhere.
* **Letting go moves, and Ctrl copies**, everywhere on one volume. There was
  no other for a long time; since phase 7 a drag to another disk copies, as on
  other systems, and Shift moves (see below). What is let go on a program (its
  icon, Notepad, the Command Prompt) stays where it is: that is a third
  answer, "use", which has no sign.
* **The window a drag began in is asked like any other**, and is given
  the drop whatever it answered. So the File Explorer moves a file onto
  a folder of its own list with the code that takes a file from another
  window, and the Desktop puts its icons into other cells with it.
* **A colour is what it is for.** What draws names a role (*the ground of
  content*, *text that matters less*), and only the palette knows what that
  looks like. So a dark theme is a second column in one table, and nothing
  that draws had to learn of it; what is hard to read is found by a test and
  not by an eye. A program of 0.6 has the light colours built in, and may
  leave the ground of its window as it finds it: so that window stays light,
  or dark letters would stand on a dark ground.
* **The common letters are built in, the others are a file.** Every program
  with a window carries the characters of Western Europe; those of Central
  Europe, and the larger sizes, are read from the volume by whoever needs
  one. What cannot be read is `?`, never a program that does not start.
* **The English text is the key of its translation.** No numbers and no
  names for texts, which nobody could read in the source. What has no
  translation is shown in English, so that a language can be begun with one
  line.

The second wave brought the further processors, NVMe, hubs, disks and USB
that interrupt, the log on the disk, the start from the right disk, damaged
volumes that are put in order, programs with floating-point numbers, Italian
on the desktop, places for windows and notifications. What was decided in
it:
* **The desktop knows its languages as text files.** The kernel reads those
  of the desktop, each program its own. No program has to be built again for
  a language, and somebody who translates needs no compiler. The log stays
  English: it is for whoever helps, who may speak another language than the
  user.
* **A window takes a place when it is let go**, and an outline shows which
  before that. The window remembers the size it had, and has it back when it
  is dragged away. The keys do the same as the mouse, and the mouse can be
  told not to.
* **The system key opens the Menu when it is let go**, and only if nothing
  was pressed with it. It is the first half of combinations now (with an
  arrow, D or N), and a Menu that opened when it goes down would be in their
  way.
* **A notification comes from the kernel's hand.** A program gives the
  words; the name and the picture are those of its file, and a program that
  tells more than five things in ten seconds is refused. They are for what
  the user would want to know at that moment or later; what must not be
  missed belongs into the window. The list is in memory only: what it says
  is old after a restart, and what others have told is nobody's business on
  the disk.
* **The clock is set by the user or by the network, never by both.** A switch
  chooses, and what was set is read again: a clock whose battery is empty is
  said to be one that keeps nothing.
* **What a file is called stays, what is made is named in the language.** The
  folder *Documents* is one folder in every language, and paths and programs
  rely on that. A new folder is a new name anyway, so it is one the user can
  read.
* **A window has a number, and zero is the first one.** The number stands in
  the half of the register that every older program leaves empty, so nothing
  had to be asked twice, and a program of 0.6 does not know that there can be
  more.
* **The main window is the program.** It is asked last when everything closes,
  and the program ends with it. A window that belongs to it alone, a tool, has
  no button on the taskbar, because it leads nowhere by itself.
* **The settings that say how the desktop looks and works are each user's**,
  those that say what the computer is are everybody's: the colours, the layout
  of the keyboard and the volume on one side, the size of the screen, the
  network, the clock and the brightness on the other.
* **A place, and not a number.** `+01:00` is Rome in winter and Lagos all year, so no
  number says when the clocks are changed. For the same reason a number that somebody
  has chosen before is not taken for a place, and stays what it is.
* **The clock of the computer is not written for summer time.** Whoever does that
  twice, two systems on one computer or one that lost its power in the middle, is an
  hour off. DuffOS remembers what that clock is ahead of universal time and reckons.
  Where Windows writes it, DuffOS lets it.
* **Rules, and not a database.** Ten rules are enough for the places in the list, and
  the tests hold them against the database that all others use, for fourteen years.
  The price is that a new law needs a new DuffOS.
* **Settings that are true for a moment or for this computer only are not in a
  backup**: what is known of the clock, when the last backup was made, what a program
  was allowed. The last one because others can write to a stick, and nobody should be
  able to allow a program something there.
* **What is covered is not painted**, and what a program hands over is compared with
  what is there. The programs did not have to learn anything: most of them hand over
  all of their window for one letter, and that is where nearly all of it went.
* **The picture has to be the same, to the pixel.** That can be proven, and "it looks
  right" cannot: desks that are put together by chance are painted both ways and
  compared, in the tests and in the running system. Whoever makes painting quicker
  later has the same proof.
* **How long it takes decides what comes next, and not how it feels.** The counters
  are in every test build, and go into the log, because hardly any computer has a
  serial port. What they say on a real screen nobody knows yet, so nothing was built
  that only helps if painting is what takes long.

The eighth wave brought keyboards and mice by Bluetooth, and the touchpads of
laptops:
