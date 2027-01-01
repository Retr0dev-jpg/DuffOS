# Programs

A program is a file whose name ends with `.app`. The thirteen in the Menu are in
`/System/Apps`, and so are ten that are not in it: Archive, Pictures, the PDF
Viewer and the Installer, which open with a file, Desktop, which draws the
icons of the desktop, Message, which shows in a window of its own what the
Desktop has to say or to ask, and the panel in which a file is chosen for
another program, Print, which brings a document to a printer,
[Recovery](safe-mode-and-recovery.md#recovery), Welcome, the guide of [the first
start](installing.md#the-first-start), and one without a window, `curl.app`, the command
`curl`.
Any other program runs from wherever its file is: a double click in the File
Explorer starts it, and so does its path at the Command Prompt. It may do what
it has asked for and the user has allowed (see [Permissions of
programs](permissions.md)).

```
/> /samples/hello.app /samples/hello.txt
/> cd samples
/samples> hello.app numbers.txt > /tmp/said.txt
/samples> peek.app /readme.txt
```

`hello.app` writes to the prompt; `peek.app` has a window, and shows any
file as text or as numbers. A program that does what no program may do,
such as reading the memory of the kernel, is ended at that instruction.
The prompt (or, for a program with a window, a notice on the desktop)
says what it tried, the log has the line, and everything else goes on.
`/samples/faults.app` does every such thing on purpose, one per
argument.

`hello.app --windows` opens three windows: a main window, another one, and a
tool. What happens to them it says at the prompt; N opens another window, T
another tool, D a dialog, and with U a window has work that is not saved.
`threads.app` does several things at the same time, on as many processors as
there are, and says of each whether it came out right; `threads.app load 10`
does all of them at once for ten seconds, and with `threads.app alone` one
thread takes all the memory it gets, another one panics, and the program goes
on.

`beep.app` plays a tone (see [Sound](sound.md)): `beep.app 440 1000` is the A
above the middle C, for a second. It also shows what the system does with a
program that brings its sound too late (`late`), hangs (`hang`) or crashes
(`crash`) in the middle of it.

`curves.app` shows a sine, a cosine and a wave that is made of eight sines.
They move, and every point is calculated anew for each picture, with
floating-point numbers in the registers of the processor. For each picture
it also adds up the same numbers once more, and a line at its bottom says so
if the sum is ever another one: that would mean that the system had let one
program's registers get into another's.

A program goes on running when the system gets newer, as the file it is.
The other way round it is refused: a program that was built for a later
DuffOS is not started, and the prompt or the notice says so (*it was made
for a newer DuffOS*).

**Installing.** A program is distributed as a package: one file whose
name ends with `.duff`. Two are in `/samples`, `clock-2.2.0.duff` and
`clock-2.3.0.duff`. Opening a package starts the Installer, which reads
all of it first and says what it holds. It asks in its own window, the
way the installers of other systems do: the question at the top, what
is known of the package below it, and the buttons at the lower right.
Nothing lies over what there is to decide about. Several packages can be opened at once: they come one after
the other, the window says how many wait, and the yes of an administrator is for one of them.

![The Installer asking whether to install Clock](../pictures/installer.png)

(The picture is older than the permissions, which stand between the facts and
the question now.)

* **Install** copies the program to a folder of its own, `/Apps/Clock`,
  and puts it into the Menu.
* **"This program will be able to:"** is followed by a line and a picture for
  each permission that the program asks for, or there stands "It asks for no
  permissions." Whoever presses *Install* allows them, for everybody who uses the
  computer, and the program does not ask any more when it runs. A newer version
  that asks for more than the one that is installed shows only that, marked
  "New:"; without a yes the older version stays, with what it had. What was
  refused before stays refused.
* The box at the lower left, *Put a shortcut on the desktop*, is ticked:
  the program gets an icon on the desktop, in the first free cell, with
  the picture it draws for itself. A click on the box, or Shift+Tab and
  the space bar, clears it, and the program is in the Menu alone. (The
  box is the last stop of Tab, behind the two buttons, so Shift+Tab
  reaches it in one step.)
* When it is done the same window says how it went ("Clock 2.2.0 is
  installed", and below the facts "It is in the Menu and on the desktop
  now."), with one button, **Close**. In safe mode it says that safe mode does
  not show the program in the Menu; the next usual start does.
* A package that is damaged (a file in it does not have the sum the
  package names), one with a file that would land outside the folder of
  its program, one that needs more room than the volume has left, and one
  whose program was made for a newer DuffOS are refused. The Installer
  says which it is, and writes nothing.
* If another window is in front when the installation is over, a
  notification says how it went.
* **Signed by** is a line among what is known of the package:

  | The line says | What it means |
  |---|---|
  | a name with a shield | this computer knows the key. A maker whom the user trusts stands there under the name the user has given, with sixteen digits behind it: "Anna's programs (fe81 2c12 f3ab 4ce6)" |
  | "somebody unknown (dbc2 9825 1c51 321b)" | the package is as its maker has signed it, and this computer does not know who that is |
  | "nobody" | it has no signature: nothing says who made it |

  All three can be installed, for whoever wants to write a program and give it
  to others needs nobody's leave. A package whose signature is wrong is
  refused: it was changed after it was signed.
* **Trust this maker from now on** is a second box, for a maker who is unknown,
  and never ticked beforehand. The Installer then asks for a name, and shows it
  with every later package of that maker. The sixteen digits are what is to be
  compared before, with those that the maker says somewhere else than where the
  package comes from. Each such maker is a small text file in `/System/Keys`;
  whoever deletes it does not trust them any more. It holds for packages only:
  nobody whom a user trusts can sign an update of DuffOS.
* A package can say that it needs another program, or a DuffOS of some version
  or later. As long as something is missing the Installer refuses it and names
  all that is; it fetches nothing. [Programs and
  Updates](updates.md) does, where the catalogue has it.
* On a computer with [users](users.md) the system asks for an administrator when
  *Install* is pressed, once for the program and for a maker who is to be
  trusted.
* A program that is installed already is replaced after a question ("Replace
  Clock 2.2.0 with version 2.3.0?"). One that was signed is replaced only by a
  package of the same maker; for that of somebody else it has to be uninstalled
  first. What the program kept for itself stays, and so does the desktop: that
  question has no box, no icon is added, and the one that is there starts the
  newer version.
* If the computer goes off in the middle, the next start undoes what was
  begun, with a line in the log: the program is there whole, or nothing
  of it is.
* **A signature says who, and not that a program is good.** What an installed
  program can do is what was allowed to it, whoever has signed it. **There is no
  key of DuffOS yet**, so no package today is one of the project (see [Keys of
  whoever publishes DuffOS](../building/keys.md)). The two in
  `/samples` are signed by nobody.

![Clock 2.3.0, installed from its package and started from the Menu: the page Clock, and its icon on the desktop](../pictures/clock.png)

**Clock** is the program these packages hold. It has four pages, listed
at the left as in Settings (Ctrl+1 to Ctrl+4 go to them):

* **Clock**: the time in large digits, or on a dial, and the date below
  it. Switches choose 24 hours or twice 12 (or the key H), the seconds
  (in 2.3.0 only) and the dial.
* **Alarms**: up to six, each with a time, a name, the days of the week
  it rings on (none: once, and then it is off) and how long *Snooze*
  puts it off (5, 10 or 15 minutes). A switch on each row turns it off
  without deleting it; the line at the bottom says when the next one
  rings.
* **Timer**: counts down from up to 99 hours, set with + and - or with
  a click on 1, 3, 5, 10, 15 or 30 minutes, on a ring of sixty dots that
  empties. *Pause*, *Resume*, *Reset*, and *+1 min* while it runs.
* **Stopwatch**: counts up to the hundredth of a second, on a dial with
  a hand for the seconds and a small one for 30 minutes. *Lap* keeps the
  time of each lap and the total; the fastest and the slowest are
  marked.

An alarm, or a timer that is over, rings: with a sound, also behind other windows
and while the screen is locked, and with a panel in the window of Clock that blinks
until it is answered (*Snooze* or *Dismiss*; *Again* or *OK* for the timer; the
keys Stop and Play/Pause do as well), and brings that window to the front, also
from where it was put away. An alarm grows louder and rings for ten minutes at
most; where the sound is off or there is no device, Clock says so beforehand. A
notification says it too, and is in the list afterwards. Alarms ring while Clock
runs, so closing it asks first. After the clock was set, or in the night in which
summer time begins, what is up to an hour late rings, and what is older is told. `/Apps/Clock/clock.app
Timer` at the prompt opens it on that page, and the names of the other three
do the same. What it keeps (12 or 24 hours, the seconds, the dial, the
alarms) is in `apps/clock`.

![Clock: an alarm that rings](../pictures/clock-alarm.png)

**Programs in C, and Lua.** What others have written in C can be made into a package on
the computer that builds DuffOS: `cargo xtask port lua`, in the folder of the programs, fetches the
sources of Lua 5.4.7 from its authors (www.lua.org), compiles them with clang and makes
`lua-5.4.7.duff`. It is installed like any other package. `lua` at the Command Prompt then waits for lines
and `lua sums.lua` runs a script; chosen in the Menu it opens a prompt in which it runs. **Nothing
of Lua is in these repositories, nor on an image.** What a program in C finds here, and what is not like elsewhere,
is in the readme of [DuffOS Apps](https://github.com/Retr0dev-jpg/DuffOS-Apps#programs-in-c).

**Uninstalling.** Settings, on the page **Apps**, lists what was
installed, each program with its version and with what its files hold on
the volume. *Uninstall* (or Delete) asks, and then removes the folder of
the program with everything in it, its line in the Menu, its shortcuts on
the desktop (the question says that they go too), what the program
kept in the registry, and what was allowed to it. The files it has in
`/Home/AppData` stay, unless the box *Delete its files as well* is ticked. Those that stay are found again
by the same program if it is installed once more by the same maker; for a program of anybody else with
that id they are put aside, as `AppData/<its id>.old`, and the Installer says so. A window of the program that is still open stays
until it is closed. A shortcut to the program in another folder is not
looked for: it stays, is shown with a warning, and says when it is opened that
the program is not there. If another program needs this one, the question names
it; that one stays, and may not work any more. The command `uninstall clock` at
the prompt does the same, and `uninstall -d clock` deletes the files too. **Put on the desktop**, beside *Uninstall*, makes a
shortcut to the program that is marked.

![The page "Apps" of Settings with Clock on it](../pictures/settings-apps.png)

Writing a program, and making its package, is described in the README of
the folder `DuffOS Apps`.
