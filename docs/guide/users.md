# Users

A computer has no users at first. Whoever sits before it uses it, nobody is
asked for anything, and that is how the rest of this file describes it. The
first user who is made changes it, and when the last one is removed, everything
is as before.

**The page *Users* of Settings** makes them, changes them and removes them:

| To | Do this |
|----|---------|
| make the first user | *Create a user...*: the page asks for a name, and then the system asks for a password in a panel of its own, twice. An empty one is none |
| make another one | *Create...*: a name, and the box *Administrator, who may change the computer* |
| change one | the switch *Administrator* beside the name, *Name...*, *Picture...* (eight to choose from), *Password...* |
| remove one | *Remove...*, with *Keep files* or *Delete files*. The only administrator cannot be removed while there are others, nor somebody who is signed in, unless it is the only user |
| have the screen lock | *Lock after...*: 5, 10 or 30 minutes, or never; *Lock now* |

After an installation the guide of [the first start](installing.md#the-first-start) offers to
make the first user, with the same questions. An image and a live system have none.

**Where the files are:**

| Without users | With users |
|---|---|
| `/Home` | a folder for each: `/Users/anna`, `/Users/bruno`. Whoever is signed in sees his own as `/Home`, in every program and in every path |
| `/System/Recycle`, the Recycle Bin | `/System/Users/<number>/Recycle`; it shows as `/System/Recycle` |
| `types.txt`, `user.txt` and `apps` in `/System/Registry` | the same in `/System/Users/<number>/Registry` |
| | the list of the users, `/System/Users/users.txt`, and a copy of it, `users.old`. In place of a password it has what Argon2id makes of one |

The first user is an administrator and gets the files that are there, in one
step for each folder; an Explorer that shows them, or a prompt that stands in
one, goes on. A power cut in the middle is mended by the next start. When a
user is removed, his files are deleted, or go into the documents of the
administrator who has allowed it (of another one, if it is he who is removed);
those of the last one become `/Home` again.

**Signing in.** Before the desktop, and before any program is started, a panel
asks who uses the computer and for his password. It has *Restart* and *Shut
down* as well, and the sign of the layout, which a click or the Windows key
with the space bar changes. Up and Down choose the user. Somebody who is the
only user and has no password is let in without a question; without a password
everybody can sign in as him. Three wrong passwords cost nothing. After that
each one takes longer, 2, 4, 8, 16, 32 and then 60 seconds, for signing in, for
the lock and for an administrator together, and a restart does not make it
shorter. In the first half second of a panel none of its buttons works, *Restart* and *Shut down* among
them, so that nobody presses one that has come under his finger; and the second click of a double click on
it does not reach the window behind it.

**The lock and signing out.** The Windows key with L locks the screen, and so
does *Lock* in the Menu; after ten minutes in which nobody has touched the
keyboard or the mouse it locks by itself, but not for somebody without a
password. The key `user/security/lock after` has the minutes, and 0 is never.
Everything goes on behind the lock and nothing of it can be seen, but for the
titles of notifications. *Sign out* ends the programs, with the question about
work that is not saved, and nothing stays for the next user: no window, no
clipboard, no notification. One user is signed in at a time; *Change user* on
the lock signs the first one out, and is refused while he has work that is not
saved.

**Who asks for an administrator, and what a yes holds for.** What is
everybody's is changed by a program of the system that an administrator has
allowed it. The program does not say so beforehand: it tries, and if that is
what is missing, the system puts a panel over everything. It says who wants to
do what, "Settings wants to change this computer. Change the size of the
screen", and how long the answer holds. An administrator who is signed in gives
his own password (or only presses *Allow*, if he has none); for somebody else,
an administrator is chosen there and types his. *Cancel* changes nothing, and
the program goes on where it was.

| Who asks | When |
|---|---|
| Settings | the size of the screen, the processors, swap, the clock and the zone, the network and the name of the computer, *Uninstall*, the printers, the power button and the lid, whether sticks are opened, what the next start does, what programs may do for everybody, Bluetooth on or off, a device that is paired or removed, the password and the recovery key of the disk; and the users |
| the Installer | *Install* |
| *Install DuffOS* | at its start, to look at the disks |
| *Disks* | before the first change. Everybody can look |
| *Programs and Updates* | before something is installed, before going back, before the box *once a day* is ticked |
| *Recovery* | for everything that changes something |
| the File Explorer | when files of the system, of an installed program or of another user are to be changed, or somebody else's folder is to be opened; when the rights of such a file are to be changed; and before a disk is repaired |
| the Registry Editor | when a key of everybody's is changed |
| *Backup* | before the files of all users are backed up or put back, and before the settings of the computer are put back. One's own files take none |
| *Welcome* | before it changes something of the computer, such as its name, and only if there is a user. Whoever has just made the first one there has given his password a moment ago and is not asked again |
| the Command Prompt | for `uninstall`; for anything else only if one asks for it, with the command `admin` |

* **The yes is for this one program, until it ends**, or until whoever gave it is no administrator
  any more. It is not asked again,
  and no time runs out: whoever allows something should see that the window is
  closed afterwards. A program that is started from it asks for itself.
* **A change to the users is asked about each time** while somebody is signed
  in who is no administrator, and the yes is for that one change. Otherwise
  whoever was allowed another size of the screen could make himself an
  administrator in the same window.
* Notepad, Archive, Pictures and the desktop do not ask. They open files that
  come from others, and whoever got into them would have the rights as well. To
  change a file of the system, change a copy and move it there with the File
  Explorer.
* Nobody is asked for a stick that is plugged in or taken out, for the printer
  on a cable, for a camera in the program *Camera*, for the volume and for the
  brightness.
* A program that is not of the system cannot ask.
* **Some things nobody is asked about, for no program can do them**: to move, rename or remove a folder that the
  start looks for (`/Home`, `/Apps`, `/tmp`, `/System` and what it needs in there, `/Users` and the homes). And
  what says what is started, `/Home/.profile` and shortcuts (`.link`), is written by programs of
  the system only, whatever else a program may do with the files of the user.

**What is each one's own, and what is everybody's:**

| | |
|---|---|
| each one's own | the home folder and the Recycle Bin; which program opens which files; what the programs keep in the registry, and what they may do; and of the settings the colours and the theme, the desktop, the taskbar, the keyboard, the mouse and the touchpad, the language, the notifications, what is heard and how loud, the per cent beside the battery, and what is backed up, where to and how often. What a user has not set is as the computer has it |
| everybody's: it needs an administrator | the size of the screen, the network, the clock, the number of processors, swap, what the power button and the lid do, what the next start does, the printers, the devices that are paired by Bluetooth; the programs that are installed, and the version of the system; every file that is in no home, but for `/tmp`; disks as such, and with them *Install DuffOS*, *Disks* and the repair of a stick; the users themselves. A user can change his own name, picture and password without one |

Everybody can switch the computer off, restart it and choose the brightness of
the screen. A program that is not of the system can do no more than whoever has
started it, and of that only what it was allowed (see [Permissions of
programs](permissions.md)); it gets at nothing of another user, not by
any name of a file.

**Whose files are whose.** On a volume with [DuffFS](file-system.md), which is what a new
installation has, each file and folder has an owner, and says what he and what all
others can do with it.

* What is in a home folder belongs to its user, and nobody else gets there but an
  administrator.
* A new file belongs to whoever makes it, and is as open as the folder it is in:
  in `/tmp`, which is there for everybody, others can read and change it until its
  owner says something else, in the Properties of the File Explorer or with
  `rights`.
* An administrator can use the files of the others, once he was asked, and give
  them to somebody else (`rights -u`). What he has protected himself he does not change by
  mistake either, until he has taken the protection away.
* What is copied is a new file. What is moved keeps its owner and its rights; and
  into his own home nobody takes a file that he cannot read.
* **FAT32 has no owners.** On a system that runs from it the homes, the system and
  the programs are closed to others all the same, by the folder they are in, and so
  is what a repair has found without a folder (`/Recovered`), which may be
  anybody's. For a file anywhere else nothing can be said, and `rights` answers so.
  The log says at the start which of the two it is. On a stick or a second disk
  nobody's rights count, whatever format it has.

**What users do not protect from.** The passwords of the users keep others out of
the system that runs, and out of nothing else. Unless the [disk is
encrypted](encrypted-disk.md), whoever starts another system on the computer, or
takes the disk out, reads and changes everything on it, the registry and what the
programs keep there included; only [swap](swap.md) is encrypted in any case. Nobody
can bring back a password that is forgotten; if it is that of the only
administrator, there is no way yet to give him another one, but his files can still
be copied from the installation medium, on an encrypted disk with the password of
the disk or its recovery key. A [backup](backup.md) on a stick is not encrypted,
unless the stick is: in DuffOS nobody gets at that of another user, and on another
computer everybody does. The log is one for all. It names the programs that were
started and who has allowed what, and of the files of a user it says only that they
are "a file of a user". Safe mode and [Recovery](safe-mode-and-recovery.md#recovery) ask for the password
like any other start.

**If neither of the two lists of users can be read**, the computer says "The list
of users cannot be read. Nobody can sign in as long as it is so. The files on the
disk are still there.", with *Restart* and *Shut down*, and lets nobody in, Recovery
neither: whoever could damage a file would otherwise be let into all of them. The
installation medium does not repair the lists; what one can do there is to
copy the files. What it is to do is still to be decided.
