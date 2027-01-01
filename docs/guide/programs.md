# Programs

**Code:** `DuffOS-Apps/installer/`, `DuffOS-Apps/clock/`, `DuffOS-Apps/hello/`, `DuffOS-Apps/peek/`, `crates/pack/`, `crates/registry/src/programs.rs`, `kernel/src/installer.rs`, `kernel/src/apps.rs`

A program is a file whose name ends with `.app`. You start it from the Menu, with a double click in the File Explorer, or
with its path at the Command Prompt. To keep a program you install its package, a file whose name ends with `.duff`.

A program that did not come with DuffOS may only do what you allow; see [Permissions of programs](permissions.md).

## Installing a program

1. Open the package in the File Explorer. The Installer reads all of it and shows the program, its version, who signed it
   and the folder it goes to.
2. Read what stands under *This program will be able to:*. With *Install* you allow that, for everybody who uses the
   computer.
3. Clear *Put a shortcut on the desktop* if you want the program in the Menu only.
4. Press **Install**. On a computer with [users](users.md) an administrator has to agree.

The program gets a folder of its own, such as `/Apps/Clock`, and a line in the Menu. If you open several packages, they
come one after the other.

Two packages to try are in `/samples`: `clock-2.2.0.duff` and `clock-2.3.0.duff`.

**Another version.** The Installer asks before it replaces a program. Settings and files of the program stay. If the new
version wants to do more, the Installer marks that with *New:*; if you do not agree, the older version stays. What you
refused before stays refused.

**When it is refused.** The Installer says why and changes nothing if

* the package is damaged, or was changed after it was signed,
* a file in it would land outside the folder of the program,
* there is not enough room,
* the program was made for a newer DuffOS, or needs another program that is missing. The Installer names it but does not
  fetch it; [Programs and Updates](updates.md) can, if it has a catalogue,
* the installed version was signed by somebody else, or the new one is not signed. Uninstall the old one first.

If the computer goes off in the middle, the next start undoes what was begun.

## Who made it

| *Signed by* says | What it means |
|---|---|
| a name with a shield | this computer knows the key of the maker |
| *somebody unknown*, and sixteen digits | it is signed, but this computer does not know by whom |
| *nobody* | nothing says who made it. The two packages in `/samples` are like that |

You can install all three. **A signature says who made a program, not that the program is good.**

For an unknown maker you can tick **Trust this maker from now on** and give a name, which the Installer then shows with
every later package of that maker. First compare the sixteen digits with those that the maker publishes somewhere else than
where the package came from. To stop trusting a maker, delete the file with that name in `/System/Keys`. This trust is for
packages only, never for updates of DuffOS.

## Uninstalling

Open **Settings**, page **Apps**, mark the program and press **Uninstall** or the Delete key. At the prompt,
`uninstall clock` does the same. This removes the folder of the program, its line in the Menu, its shortcuts on the
desktop, its settings and its permissions.

* The files it keeps in `/Home/AppData` stay, for when you install it again. To delete them too, tick *Delete its files as
  well*, or use `uninstall -d clock`. If a program of another maker with the same id is installed later, they are put aside
  as `AppData/<id>.old`.
* If another program needs this one, the question says so.
* A window that is open stays until you close it. Shortcuts in other folders stay too, and say that the program is gone.

*Put on the desktop*, on the same page, makes a shortcut to the marked program.

## Programs without installing

Any `.app` file runs from where it is. Those in `/samples` show what programs can do:

```
/> cd samples
/samples> hello.app numbers.txt > /tmp/said.txt
/samples> peek.app /readme.txt
```

| Sample | What it shows |
|---|---|
| `hello.app` | writes files to the prompt; `hello.app --windows` opens three windows |
| `peek.app` | a window that shows any file as text or as numbers |
| `beep.app 440 1000` | a tone of 440 Hz for a second |
| `curves.app` | moving curves, made with floating-point numbers |
| `threads.app` | several things at the same time; `threads.app load 10` does all of them at once for ten seconds |
| `faults.app` | does forbidden things on purpose, one for each argument |

If a program does what no program may do, such as reading the memory of the kernel, the system ends it at that
instruction. The prompt or a notice says what it tried, [the log](log.md) has a line, and everything else goes on.

Programs keep working when DuffOS gets newer. The other way round, a program that was made for a newer DuffOS is not
started, and you are told so.

The programs of the system are in `/System/Apps`. Some are not in the Menu, because something else opens them: Archive,
Pictures, the PDF Viewer and the Installer open with a file, and [Recovery](safe-mode-and-recovery.md#recovery) has
a start of its own.

## Clock

![Clock 2.3.0, installed from its package: the page Clock, and its icon on the desktop](../pictures/clock.png)

Clock is the program in the two sample packages. Ctrl+1 to Ctrl+4 go to its pages:

| Page | What it does |
|---|---|
| Clock | the time in digits or on a dial, with 24 hours or twice 12; version 2.3.0 can show the seconds |
| Alarms | up to six, each with a time, a name, the days of the week, and 5, 10 or 15 minutes for *Snooze* |
| Timer | counts down from up to 99 hours |
| Stopwatch | counts up, with laps |

**Alarms ring only while Clock runs**, so it asks before you close it. An alarm rings for ten minutes at most, also while
the screen is locked. `/Apps/Clock/clock.app Timer` opens Clock on that page.

## Programs in C

Programs that others wrote in C, such as Lua, can be made into packages on the computer that builds DuffOS. None of them is
on an image. See [Programs in C](../sdk/c-programs.md). To write your own program, start with [the SDK](../sdk/README.md).
