# Decisions: desktop, windows, languages and looks

**Code:** `kernel/src/gui/`, `kernel/src/apps.rs`, `kernel/src/lang.rs`, `crates/net/src/summer.rs`, `crates/gfx/`, `crates/desk/`, `crates/lang/`, `languages/`, `DuffOS-Apps/desktop/`, `DuffOS-Apps/files/`

The choices about the desktop, each with its question and what follows from it. How it works is in [The
desktop](../internals/desktop.md).

## Looks

### Icons are drawn, never emoji

**Question:** Where do the pictures of programs, files and buttons come from?

**Choice:** From the system's own pictures in `crates/gfx/src/icons.rs`, or from a drawing of the same simple shapes
in a program's `icon` line. No emoji and no other character stands in for one.

**What follows:** All pictures have one look, and no picture format was needed. A picture that is missing is drawn and
added to `icons.rs`.

### One crate draws for both sides

**Question:** How do programs look like the desktop?

**Choice:** The kernel and the programs draw with the same crate, `crates/gfx`.

**What follows:** There is no second copy of the look to keep in step.

### A colour is what it is for

**Question:** How can there be a light and a dark theme?

**Choice:** Code that draws names a role, such as the ground of content, and only the palette knows the colour.

**What follows:** The dark theme is a second column in one table, and a test finds what would be hard to read.
Programs of 0.6 have the light colours built in, so their windows stay light.

### One font of fixed width

**Question:** How much can text vary?

**Choice:** There is one font, 8 by 16 pixels on the screen, regular and bold. Text stays a grid everywhere, and the
kernel needs no floating-point numbers.

**What follows:** Text is small on a very fine screen. The larger sizes on the volume are used for paper only.

### Common letters built in, others in files

**Question:** Which characters does every program carry?

**Choice:** Those of Western Europe. Others are read from `/System/Fonts` by whoever needs one.

**What follows:** What cannot be read is shown as `?`, and never keeps a program from starting.

## The screen

### A new size needs a restart on a real computer

**Question:** Can the size of the screen change while DuffOS runs?

**Choice:** Only on the simple adapters of virtual machines, which DuffOS drives itself. On a real computer only the
firmware can change it, before the kernel takes over; a driver for each graphics chip would have thousands of lines.

**What follows:** Settings offers the restart. `reg set` always counts for the next start, because it writes the value
before anybody has seen the size.

### *Automatic* stops at 1920x1200

**Question:** Which size does the screen get if nobody chose one?

**Choice:** Its own, up to 1920x1200, because text has one size and gets hard to read beyond that. If the firmware
says nothing about the screen, it is the largest size up to 1280x800.

**What follows:** On a finer screen the picture is not as sharp as it could be. You can choose a larger size in
Settings.

### Painting is checked to the pixel

**Question:** How can painting be made quicker without new faults?

**Choice:** What is covered is not painted, and what a program hands over is compared with what is there. Desks put
together by chance are painted both ways and compared, in the tests and in a test build.

**What follows:** Programs may hand over their whole window for one letter. Whoever changes painting has the same
proof.

### Measure before making it faster

**Question:** What is to be made quicker next?

**Choice:** What the counters in the test builds say, and not what feels slow. They also go into the log, because
hardly any computer has a serial port.

**What follows:** Nobody knows yet how fast a real screen is, so nothing was built that only helps if painting is the
slow part.

## Windows

### Twelve programs with a window

**Question:** How many windows can be open?

**Choice:** Twelve programs, and a smaller number of further windows for each. Every window costs memory for its
pixels, and the taskbar has room for so many buttons.

**What follows:** A thirteenth program is refused with a notice.

### The main window is the program

**Question:** What are the other windows of a program?

**Choice:** The first window has the number 0 and stands for the program: it is asked last when everything closes, and
the program ends with it. A window that is only a tool has no button on the taskbar.

**What follows:** Programs of 0.6 leave the number empty and go on working, without knowing that there can be more
windows.

### Questions are panels in the window

**Question:** Where does a program ask something?

**Choice:** In a panel inside its own window, which waits while all others go on.

**What follows:** No rule is needed for windows that block others. The Desktop has no such window, so it starts the
program *Message* for its questions.

### The system draws the menus

**Question:** Who draws the menu of a program?

**Choice:** The desktop; the program only names the items.

**What follows:** All menus look and work alike and can reach beyond the window.

### The taskbar shows the windows

**Question:** How does one find a window?

**Choice:** Each program has one button; if it has several windows, the button shows their number and opens small
pictures of them. Alt+Tab goes straight to the window before, without a list.

**What follows:** A maximized window leaves the taskbar free. Settings can give every window a button of its own.

### Windows take places when they are let go

**Question:** How does a window get half or a quarter of the screen?

**Choice:** It is dragged to an edge, and an outline shows the place before it is let go. The keys do the same as the
mouse, and the mouse can be told not to.

**What follows:** The window remembers its own size and gets it back when it is dragged away.

### The system key acts when it is let go

**Question:** When does the Windows key open the Menu?

**Choice:** When it is let go, and only if nothing was pressed with it. It is also the first half of combinations such
as Windows key+D.

**What follows:** A new combination with this key needs no care for the Menu.

### No program opens at the start

**Question:** What does a user see first?

**Choice:** The icons and no window.

**What follows:** Older scenarios that need a File Explorer and a Command Prompt use the feature `start-windows` of
test builds, which a release cannot have.

## Icons on the desktop

### The desktop is a folder

**Question:** What is an icon?

**Choice:** A file or folder in `/Home/Desktop`. Only its place is kept elsewhere.

**What follows:** Every program that can write a file can put something there, and the File Explorer always shows the
same things.

### Icons are drawn by a program

**Question:** Who reads the folder and the shortcuts?

**Choice:** The program Desktop, which has the background of the screen in place of a window. Reading what users wrote
does not belong in the kernel.

**What follows:** If it falls, the icons are gone for a moment and the kernel starts it again, three times a minute at
most. It keeps no picture of the whole background, which would take megabytes, and draws in pieces.

### A place is a cell

**Question:** How is the place of an icon kept?

**Choice:** As a column from the right and a row, in the registry under `apps/desktop/places`, and not as a point.

**What follows:** It means the same on every screen. On a screen that is too small the icon stands elsewhere, and its
real place is not forgotten.

### A shortcut is text and names a program

**Question:** What does a `.link` file hold?

**Choice:** One line that says what it is, and one with a path or the id of a program. An id still leads to the
program after an update has moved its file.

**What follows:** You can write one with `echo`. The same code makes every shortcut, whoever asks for it.

### Standard icons are the user's files

**Question:** When does the system put its icons on the desktop?

**Choice:** Once. After that it writes them again only if the user asks, and only those that are missing.

**What follows:** An icon that was deleted stays away, also after an update.

### Uninstalling takes only the desktop's shortcuts

**Question:** What happens to shortcuts of a program that is gone?

**Choice:** Those on the desktop go with it. Others are files of the user in folders of the user, and the system does
not search for them.

**What follows:** A shortcut that is left says by itself what is missing.

### One code for the desktop and the File Explorer

**Question:** How do both behave alike?

**Choice:** Opening, choosing several things, copying, deleting and refusing are in `DuffOS-Apps/files/` and
`crates/explorer/`, and both use them.

**What follows:** A change there changes both. Do not write such a thing a second time.

## Dragging

### The system carries a drag

**Question:** How do two programs agree about a drag?

**Choice:** They do not have to: the program hands over what was taken, and the desktop does the rest. The window it
is dropped on does the work, with its own rights and the code that pastes.

**What follows:** A drop asks and says what *Paste* does. A program that knows nothing of dragging takes nothing. The
window where the drag began is asked like any other.

### Only the user's hand begins a drag

**Question:** Can a program misuse dragging?

**Choice:** The kernel takes things only from the window that holds the mouse by its left button, and only the program
under the pointer can read them.

**What follows:** No program can begin a drag by itself or watch one elsewhere.

### Letting go moves, and copies to another disk

**Question:** What does dropping a file do?

**Choice:** On the same disk it moves, and to another it copies, as on other systems; Ctrl always copies and Shift
moves. On a program it is only used and stays where it is.

**What follows:** A file on a stick is not lost from the disk by a careless drag.

## Languages and settings

### Languages are text files

**Question:** How is the system translated?

**Choice:** The kernel reads the texts of the desktop from files, and each program its own. The key of a translation
is the English text, which can be read in the source.

**What follows:** A translator needs no compiler, and can begin with one line: what is missing is shown in English. If
an English text changes, its translation has to follow.

### The log and the folders keep their names

**Question:** What is not translated?

**Choice:** The log, for whoever helps may speak another language. Folders such as *Documents* keep their names too,
because paths and programs rely on them.

**What follows:** Only things that are made new, such as *New folder*, are named in the language of the user.

### Looks for each user, the computer for all

**Question:** Whose is a setting?

**Choice:** How the desktop looks and works is each user's: colours, keyboard, volume. What the computer is belongs to
everybody: size of the screen, network, clock.

**What follows:** Each new setting has to go on one of the two sides; the second needs an administrator.

### Some settings are not in a backup

**Question:** Which settings does a backup leave out?

**Choice:** Those that are true for a moment or for this computer only, and what programs were allowed.

**What follows:** Others can write to a stick, and nobody should be able to allow a program something that way.

### Notifications come from the kernel

**Question:** How can a user trust a notification?

**Choice:** The program gives only the words; name and picture are those of its file. More than five in ten seconds
are refused.

**What follows:** The list is in memory only and empty after a restart. What must not be missed belongs in the window
of the program.

## Time

### The clock has one master

**Question:** Who sets the clock?

**Choice:** The user or the network, never both; a switch chooses.

**What follows:** What was set is read again, so a clock that keeps nothing, for want of a battery, is noticed.

### A place instead of a number

**Question:** How is the time zone chosen?

**Choice:** By a place, because `+01:00` is Rome in winter and Lagos all year and says nothing about summer time.

**What follows:** A number that somebody set earlier stays what it is and has no summer time.

### Summer time is not written to the clock

**Question:** Does DuffOS change the clock of the computer twice a year?

**Choice:** No. It remembers how far that clock is ahead of universal time and reckons. Two systems that both write
would be an hour off.

**What follows:** Where Windows writes it, DuffOS lets it.

### Rules and not a database

**Question:** Where do the dates of summer time come from?

**Choice:** From a few rules in the source. The tests hold them against the usual database.

**What follows:** When a country changes its law, you need a new DuffOS.
