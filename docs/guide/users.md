# Users

**Code:** `crates/guard/`, `kernel/src/users.rs`, `kernel/src/users/`, `kernel/src/rights.rs`, `kernel/src/password.rs`, `DuffOS-Apps/settings/src/pages/users.rs`

A computer with DuffOS has no users at first: whoever sits in front of it uses everything and is asked for nothing. As soon
as you make a user, everybody signs in, has files and settings of their own, and needs an administrator for what concerns
the whole computer. When the last user is removed, all is as before.

**Passwords of users do not protect the disk.** Who takes the disk out or starts another system reads everything on it,
unless the [disk is encrypted](encrypted-disk.md).

## Making and changing users

Open **Settings**, page **Users**. After an installation, [the first start](installing.md#the-first-start) offers to make
the first user too.

| To | Do this |
|----|---------|
| make the first user | *Create a user...*: type a name, then a password twice in a panel of the system. An empty one means no password |
| make another one | *Create...*: a name, and the box *Administrator, who may change the computer* |
| change one | the switch *Administrator*, *Name...*, *Picture...*, *Password...* |
| remove one | *Remove...*, with *Keep files* or *Delete files*. Files that are kept go into Documents of the administrator who allows it |
| set when the screen locks | *Lock after...*: 5, 10 or 30 minutes, or never; *Lock now* |

The first user is an administrator and gets the files that are there. There can be 16 users. You cannot remove the only
administrator while there are others, nor the user who is signed in, unless it is the only one. You can change your own
name, picture and password without an administrator.

**Nobody can bring back a forgotten password.** An administrator can give you a new one. If it is that of the only
administrator, there is no way to set another; the files can still be copied when you start the computer from the
installation medium (on an encrypted disk, with the password of the disk or its recovery key).

## Signing in, locking and signing out

* **Signing in:** choose the user with Up and Down, and type the password. Click on the sign of the keyboard layout, or press
  the Windows key with the space bar, to change the layout. A user without a password who is the only one is let in without a
  question.
* **Wrong passwords:** three are free. Then you wait 2, 4, 8, 16, 32 and at last 60 seconds after each. A restart does not
  make that shorter.
* **Locking:** press the Windows key with L, or choose *Lock* in the Menu. After ten minutes without a key or the mouse the
  screen locks by itself, but not for a user without a password. Programs go on behind the lock, and only the titles of
  notifications can be seen.
* **Signing out:** *Sign out* in the Menu ends all programs and asks about work that is not saved. One user is signed in at a
  time; *Change user* on the lock signs the first one out, and is refused while there is work that is not saved.

## When an administrator is asked

If a program of the system needs an administrator, a panel comes over everything and says who wants to do what. An
administrator who is signed in types their own password, or presses *Allow* without one. Otherwise an administrator chooses
their name there and types it. *Cancel* changes nothing.

**The yes holds for this one program until it ends.** No time runs out, so close the window afterwards. A change to the users
is asked about each time while the user who is signed in is no administrator.

| Program | Asks |
|---|---|
| Settings | for what is [everybody's](#what-is-yours-and-what-is-everybodys) |
| the Installer, *Programs and Updates* | before something is installed, and before going back to another version |
| *Install DuffOS* | at its start |
| *Disks* | before the first change |
| *Recovery* | for everything that changes something |
| the File Explorer | for files of the system, of an installed program or of another user, and before a disk is repaired |
| the Registry Editor | for keys that are everybody's |
| *Backup* | for the files of all users and the settings of the computer, not for your own files |
| *Welcome* | before it changes something of the computer |
| the Command Prompt | for `uninstall`. For anything else type `admin` first; that holds for this window |

Notepad, Archive, Pictures and the desktop never ask. To change a file of the system, change a copy and move it there with the
File Explorer. Programs that do not belong to the system cannot ask at all.

Some things no program can do, whoever allows it: move, rename or remove the folders that the start needs (`/Home`, `/Apps`,
`/tmp`, `/System`, `/Users` and the homes).

## What is yours, and what is everybody's

| Yours | Everybody's: needs an administrator |
|---|---|
| your home folder and your Recycle Bin | files that are in no home folder, but for `/tmp` |
| colours and theme, desktop, taskbar, keyboard, mouse, touchpad, language, notifications, sound | size of the screen, number of processors, swap, clock and time zone, network, printers, power button and lid, Bluetooth devices |
| which program opens which files | which programs are installed, and the version of DuffOS |
| what programs may do for you | what programs may do for everybody |
| what is backed up, where to and how often | disks, their password and recovery key, and what the next start does |

What you have not set is as the computer has it. Everybody can switch the computer off, restart it, set the brightness, use
sticks, and use the camera in *Camera*.

## Where the files are

| Without users | With users |
|---|---|
| `/Home` | `/Users/anna`, `/Users/bruno`. Each user sees their own as `/Home`, in every program |
| `/System/Recycle` | `/System/Users/<number>/Recycle`, shown as `/System/Recycle` |
| `types.txt`, `user.txt` and `apps` in `/System/Registry` | the same in `/System/Users/<number>/Registry` |
| | the list of users, `/System/Users/users.txt`, and its copy `users.old`. Of a password they hold only an Argon2id hash |

## Whose files are whose

On [DuffFS](file-system.md), which a new installation has, every file has an owner and says what the owner and all others can
do with it.

* Nobody gets into your home folder but an administrator, who is asked first.
* A new file belongs to who makes it, and is as open as its folder. In `/tmp` others can read and change it until you
  change its rights.
* Change rights in the Properties of the File Explorer, or with `rights` at the [Command Prompt](command-prompt.md). Only an
  administrator can give a file to somebody else (`rights -u`).
* A copy is a new file. A file that you move keeps its owner and rights.

**FAT32 has no owners.** There only the homes, the system and the programs are closed to others. On a stick or a second disk
nobody's rights count, whatever its format.

## Limits

* A [backup](backup.md) on a stick that is not encrypted can be read by everybody on another computer.
* The log is one for all. It names programs and who allowed what, but of the files in a home folder it says only "a file of a
  user".
* Safe mode and [Recovery](safe-mode-and-recovery.md#recovery) ask for the password too.
* If you see "The list of users cannot be read", both lists are damaged, and nobody can sign in, not even to Recovery. The
  files are still there: start the computer from the installation medium and copy them. Nothing repairs the lists yet.
