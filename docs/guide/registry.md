# Registry

**Registry Editor**

![The Registry Editor: the folders of the registry, the values of the network with their defaults, and the chosen value below](../pictures/registry-editor.png)

The registry (see [The registry](#the-registry)) in a window, so that it can be
read and changed without the Command Prompt. At the left the folders: the
branches `system`, `types` and `apps`, and `user` with what somebody has set for himself on a
computer with [users](users.md), and the folders their keys name, each with the number of values in it. At the right the values of
the chosen folder, with their kind. Below them the chosen value, to change: a
switch for yes or no, a field for the others, *Cancel* and *Save*. A line below
says who uses the value, or what went wrong. At the top the way to the folder,
a field that looks for words in every key and value, *New value* and *Delete*;
at the bottom how many values show and the file they are kept in.

A setting of the system that nothing is stored for is shown all the same,
in grey and marked *default*: it is what the system uses then. Beside a setting of the computer
it says if you have one of your own that holds in its place. *Save*
stores it; *Delete* on a stored one gives the default back. `reg` at the
Command Prompt shows only what is stored.

| To | Do this |
|----|---------|
| change a value | choose it, change the field or the switch, then **Save** or Enter; **Cancel** or Escape puts back what is stored |
| make a value | **New value** asks for a line such as `width = 24`, which goes into the chosen folder; `name = value` is read as `reg set` reads it |
| take a value away | choose it and press Delete, or use **Delete**; it asks first |
| look for words | Ctrl+F, or a click on the field at the top; Escape there empties it |

The Registry Editor is a program of the system, so it may write every key;
the registry checks each value as it does for anyone, and a number that is
no number is refused before that, with a line that says so. A change to
`system/...` or `types/...` is a line in the log, as with `reg set`. What
another program changes shows half a second later; what is being typed in
the field stays.


## The registry

The settings of the system and of the programs are kept in one place. A
key is a path of names, a value is a text, a number, yes or no, or a list
(`[a, b, c]`).

| Branch | What it holds |
|--------|---------------|
| `system/...` | what Settings shows (`system/desktop/colour`, `system/taskbar/date`, `system/display/screen size`, `system/keyboard/shortcut hints`, `system/keyboard/layout`), the look (`system/appearance/theme`, `system/appearance/accent`), the language and the scale (`system/language`, `system/display/scale`), the mouse (`system/mouse/speed`, `system/mouse/left-handed`), whether windows take places at the edges and whether notifications come up (`system/windows/snap`, `system/notifications/show`), how many processors are used (`system/processors/use`), what the power button and the lid do and how bright the screen is (`system/power/...`), how loud everything is and what it comes out of (`system/sound/...`), the settings of the network (`system/network/...`, see [The network](network.md)), the printers (`system/printers/...`), whether disks that are plugged in are opened (`system/storage/open removable disks`), whether there is swap (`system/memory/swap`), what is known of the clock of the computer (`system/clock/...`), what is backed up (`system/backup/...`), the touchpad (`system/touchpad/...`), whether Bluetooth is on (`system/bluetooth/on`), what the first start has still to ask (`system/first start`), where new versions come from (`system/update/...`), what programs may do for everybody (`system/permissions/...`), the programs of the Menu (`system/programs/<name> = <path of the file>`) and what was installed (`system/installed/<name>/...`, with the key of its maker and what it needs) |
| `types/...` | which program opens the files of an ending (`types/txt/program = notepad`) |
| `apps/<name>/...` | what a program keeps for itself; no other program reads or writes it but those of the system, and uninstalling the program removes it |
| `system/left/<id>` | that a program with this id was taken off and has left files in `AppData`: the key of its maker, or `nobody` |
| `user/...` | what the user has said about programs (`user/permissions/...`, see [Permissions of programs](permissions.md)); and on a computer with [users](users.md) what he has set for himself, under the name it has in `system/` (`user/desktop/colour`), and after how many minutes the screen locks (`user/security/lock after`) |
| `secret/...` | what only programs of the system may read. The keys of the devices that are paired by Bluetooth are there (`secret/bluetooth`), and those not even such a program reads, only the system itself |

```
/> reg system/taskbar
system/taskbar/date = no
/> reg set system/desktop/colour = Sage
/> reg rm system/desktop/colour
/> reg set system/programs/peek = /samples/peek.app
```

A change counts at once: the desktop takes the colour while the command
returns, and the last line puts Peek into the Menu without an installation. A
key that is taken away gives back what holds when nothing is set. Every change
is on the disk before the command returns (the disk is told to empty its write
cache, too), in `/System/Registry`, one text file for each branch
(`system.txt`, `types.txt`, `secret.txt`, `apps/<name>.txt`), which can be read
and repaired by hand, but for `secret.txt`; with users the branches that are each one's
own are in his folder. They are plain text, those of `secret/` too. A line that says
nothing is passed over and a file that cannot be read is left out, each with a
line in the log, and what holds when nothing is set holds in their place. Only
the programs of the system may write there but for a program's own branch, and
only they may read the files, or the branches of other programs; `system/...`
and `types/...` everybody may read. On a computer with users a change to
`system/...` needs an administrator besides. **The file `secret.txt` no program
reads or writes at all**, an administrator's neither, and what is below
`secret/bluetooth`, the keys of the paired devices, no program can read, list, change
or remove by its name: whoever has the key of a keyboard can read what is typed on
it. An administrator can delete the file, and then every device has to be paired
again. A program that an administrator lets read the disk itself, block by block, gets
past that, and so does whoever takes the disk out: against the second an [encrypted
disk](encrypted-disk.md) helps. The Registry Editor (see [Using
DuffOS](desktop.md)) shows and changes the rest in a window.

What Settings shows can be set at the prompt and in the Registry Editor as well.
The keys that its pages for the mouse and the touchpad, the power, the sound, the
disks and Bluetooth have are these:

| Key | What it holds | When nothing is set |
|-----|---------------|---------------------|
| `system/mouse/speed` | how far the pointer goes when the mouse is moved: `1`, slow, to `9`, fast | `5`: as far as the mouse says |
| `system/mouse/left-handed` | whether the mouse lies in the left hand, and its two buttons change places: `yes` or `no`. It holds for mice, not for tablets, touch screens and touchpads | `no` |
| `system/touchpad/speed` | how far the pointer goes when a finger moves on a touchpad: `1`, slow, to `9`, fast | `5` |
| `system/touchpad/tap to click` | whether touching the pad for a moment is a click: `yes` or `no` | `yes` |
| `system/touchpad/natural scrolling` | whether what is in a window goes the way two fingers go (`yes`), or the view does (`no`) | `yes` |
| `system/touchpad/ignore while typing` | whether the pad does nothing while somebody types, and 0.4 seconds after: `yes` or `no` | `yes` |
| `system/bluetooth/on` | whether an adapter for [Bluetooth](bluetooth.md) is used: `yes` or `no` | `yes` |
| `system/power/power button` | what a press of the power button does: `shut down` or `nothing` | `shut down` |
| `system/power/lid` | what closing the lid of a laptop does: `shut down` or `nothing` | `nothing` |
| `system/power/processor` | what matters more where a processor can be told: `saving`, `balanced` or `fast` | `balanced` |
| `system/power/brightness` | how bright the screen is, `0` to `100`, or `automatic`: as the firmware has it | `automatic` |
| `system/power/battery percentage` | whether the per cent stand beside the sign of the battery: `yes` or `no` | `no` |
| `system/sound/volume` | how loud everything together is, `0` to `100` | `60` |
| `system/sound/volume headphones` | the same while the sound comes out of headphones | `60` |
| `system/sound/muted` | whether nothing is heard at all: `yes` or `no`. The volume stays what it is, and holds again afterwards | `no` |
| `system/sound/output` | what the sound comes out of: `automatic`, or the name that Settings shows, such as `Speaker of Intel HD Audio`. While it is not there, or nothing is plugged into it, the system chooses | `automatic` |
| `system/storage/open removable disks` | whether a stick or another disk that is plugged in while the computer runs is opened: `yes` or `no` | `yes` |
| `system/memory/swap` | whether memory of programs goes to the partition for [swap](swap.md), if there is one: `yes` or `no`, from the next start on | `yes` |

And these are those of [Programs and Updates](updates.md):

| Key | What it holds | When nothing is set |
|-----|---------------|---------------------|
| `system/update/source` | the address of the folder with the catalogue. No window sets it yet | nothing is asked for |
| `system/update/check` | whether the computer looks for new versions once a day: `yes` or `no` | `no` |
| `apps/update/last check`, `last catalogue`, `told` | when there was a catalogue last, in UTC; the date of the newest one, for none that is older is used; and the versions the user was told of. With users each has his own | |

What [Backup](backup.md) keeps. On a computer with users each has his own, under
`user/backup/`, and those here are for the backup of all of them:

| Key | What it holds | When nothing is set |
|-----|---------------|---------------------|
| `system/backup/target` | the top of the volume that the backups are on: `/Volumes/STICK` | there is no backup |
| `system/backup/every` | how often one is made by itself: `day`, `week`, `month` or `never` | `day` |
| `system/backup/folders` | the folders that are backed up, as a list | the home folder |
| `system/backup/id`, `name` | the number by which the backups of this computer are known again, whatever the volume is called; and what the computer is called among them, if that is not its name | |
| `system/backup/last`, `told` | when the last one was made, and what the user was told of one that could not be made | |

What *Camera* keeps:

| Key | What it holds | When nothing is set |
|-----|---------------|---------------------|
| `apps/camera/camera` | the camera that was used last, by its maker, its product, its interface and its port: `1209:0020:1 5` | the first one there is |
| `apps/camera/size` | how large its picture is to be: `640x480` | one of about that size in which the picture moves |
| `apps/camera/mirror` | whether the window shows it like in a mirror: `yes` or `no`. A file never has it like that | `yes` |

And three that nobody has to set. The first is written by *Install DuffOS* alone
and says what [the first start](installing.md#the-first-start) is to ask, `everything` or `user`;
the word `pending`, which *Install DuffOS* wrote before there was a guide, asks
nothing. The other two are about the clock (see [The network](network.md)):

| Key | What it holds |
|-----|---------------|
| `system/first start` | what the guide has still to ask. It takes the key away on its last page |
| `system/clock/hardware` | `local`, where another system looks after the clock of the computer. *Install DuffOS* writes it beside a Windows |
| `system/clock/ahead` | what the clock of the computer is ahead of universal time, as `+01:00`. The system writes it by itself |

The printers, which the page *Printers* writes, are numbered from 1 to 50:

| Key | What it holds |
|-----|---------------|
| `system/printers/default` | the number of the printer that is chosen beforehand; `0`, or nothing, is *Save as PDF* |
| `system/printers/paper` | the paper all programs begin with: `A4`, `A5`, `Letter` or `Legal` |
| `system/printers/<number>/name`, `address` | what the printer is called and where it is. Without the two it is none. One on a USB cable has an address such as `usb:03f0:1234:MXL0123456`: the maker, the model and the serial number |
| `system/printers/<number>/usb port` | where one on a cable was seen last |
| `system/printers/<number>/language` | what it reads: `pwg`, `urf`, `postscript`, `pcl` or `pdf`. One that can be asked is asked again each time |
| `system/printers/<number>/colour`, `both sides`, `pdf` | whether it can print in colour and on both sides, and whether it takes a PDF document as it is: `yes` or `no` |

And, for example, how everything looks and which layouts the keyboard has:

```
/> reg set system/appearance/theme = dark
/> reg set system/keyboard/layout = it
/> reg set system/keyboard/other layouts = [us, de]
```

The desktop, the taskbar and the windows follow at once, and so does every
program that is open. A program that was built for an older DuffOS knows only
the light theme: what it shows stays light, in a frame that follows the theme.

One more key is kept and handed to the programs, and nothing follows it:
`system/display/scale` (`100`, `125`, `150`, `200` or `automatic`), how
large everything is to be drawn.

**The language** is chosen in *Settings*, on the page *Language*, or with
`reg set system/language = it`, and everything turns to it at once. In
Italian are: the taskbar with its menus, the signs and the date; the names
of the programs and what the system tells in notifications; every program of
the system, with its menus and its questions, and the names of the keys in
them (*Canc*, *Maiusc*); the Command Prompt with its help and what its commands
tell; Clock and Hello; the choices of a start; and what every program takes
from the system's library, such as the window that chooses a file and the
reasons why something did not work.

Still in English are the samples other than Hello, the texts in `/docs`, the
log, the report of a system that has failed, and what the firmware shows. Names
stay as they are wherever they are part of a path: the folder *Documents* is
called that on the disk in every language, and only the place at the left of
the File Explorer that leads to it says *Documenti*; a new folder, and what is
added to the name of a copy, are named in the language in use. The keys of the
registry stay English, and so does the log, whatever is chosen, so that one
that is sent to somebody can be read. A text that has no translation is shown
in English.

The texts are files on the volume, in a folder for each language
(`/System/Languages/it`). They come from the folders `languages/` of the two
repositories; the README in the one of this repository says how such a file
is written, and `cargo xtask words` lists what a language lacks. Another
language needs no code, but for one line: what is shown before there is a
volume, the [choices of a start](safe-mode-and-recovery.md), stands in a file of its own
(`boot.txt`) that is built into the kernel.

**The files on the disk.** `Home` holds what belongs to the user (with
[users](users.md) it is a folder of `/Users`), with the folders `Desktop` (what is in
it is on the desktop), `Documents` and `Pictures` and a few files to try things on;
`/Home/.profile`, which is not there until somebody writes it, is for the Command
Prompt. `/readme.txt` and the texts in `/docs` (`desktop.txt`, `notepad.txt`,
`explorer.txt`, `archive.txt`, `pictures.txt`, `camera.txt`, `player.txt`,
`pdf.txt`, `calculator.txt`, `shell.txt`, `programs.txt`, `network.txt`,
`disks.txt`, `backup.txt`, `install.txt`, `update.txt`) describe the system from the
inside, and `/samples` has
files for the commands of the Command Prompt, seven programs and the two packages.
`/Volumes` is there while a stick or another disk is open, and has a folder for
each; it is on no disk itself, and nothing else can be put there. `/System/Apps`
holds the programs of the system and `licences.txt`, which says what others have
written in it (see [Dependencies](../building/dependencies.md)), `/System/Libraries` the code that several of them
share, `/System/Registry` the registry, `/System/Fonts` the font in four sizes with
its licence, `/System/Languages` the texts of the other languages,
`/System/Certificates` the certificates of this computer (see [The
network](network.md)), `/System/Keys` (once there is one) the makers of packages
that the user trusts, `/System/Versions` the kernel and the boot manager of this
version, with their sums (and, on a disk that DuffOS is installed on, whole versions
that are not in use, see [Starting an installed
system](starting.md)), `/System/Logs` the log of this start and of
the two before it, the reports of a system that has failed (see [The log](log.md))
and that of a check that was asked for (`check.txt`), and `/Apps` (once something
was installed) a folder for each installed program. `/Recovered` is there after a
repair that has found something without a folder. The next repair puts more into it on
DuffFS, and makes a `/Recovered 2` on FAT32 if the first is still there. With
[users](users.md) only an administrator gets into either. `/Home/AppData` has a folder
for each program that is not of the system and keeps files for itself. What such a
program may read and change is in [Permissions of
programs](permissions.md). It counts by whatever name a file is called:
on FAT32 a folder can have a short one beside its own (`/APPS~1`), and that is the
same folder.

Some things are there for moments only, and at the latest the next start takes
them away: `/System/Installer` with what is being installed or fetched, and
`/System/Versions/<version>.new` while an update is written. What was put aside
when the settings were put back is in the folders `old`, `old 2` and so on beside
the files of the registry, until somebody deletes it.

On a computer where neither the processor nor the firmware has a generator
of random numbers there is one more file, `/System/random seed`: what the
random numbers of the next start are made from, among other things. It is
the only file no program can read, not even one of the system, and none can
put another in its place. It may be deleted; the next start does without it.

One more small file is not on this volume but on the partition that the
computer starts from: `\DUFFOS\SETTINGS.TXT` has the four settings that the
start needs before it can read the registry, which are the size of the screen,
the number of processors, the language and the layout of the keyboard. The
system writes it two seconds after one of them was changed, or at the shutdown.
The registry has the last word: if the file is missing, damaged or says
something else, the start notices, says so in the log and writes it anew, and
the next start is right. A live medium has none.

Beside it there can be `\DUFFOS\NEXT.TXT`, on a disk or a stick that an image
was written to: what the next start does, for once (see [The next
start](starting.md#the-next-start)). The start takes it out before it does it. If this
file is damaged, the start is one like any other, and the system puts it in
order.

One file is there only for moments: `/System/firmware.txt`, from just before
the firmware is asked for one of its variables (what the computer starts) until
two seconds after the last time. If it is there after a start, the computer did
not come back from such a question. The first time that is taken for a power cut, and
`/System/firmware-once.txt` remembers what was asked for until the firmware has come back from it. Only if a
second start ends with the same does DuffOS ask the firmware for no variable any more: the log says so, and the
page *Start* of Settings and *Recovery* have it tried again. It asks when
*Install DuffOS* makes the entry that starts the new system, when the next start
is to show the settings of the computer (see [The next
start](starting.md#the-next-start)), and at the Command Prompt of a test build.
