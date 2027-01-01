# Installing DuffOS

*Install DuffOS* is a program of the system that puts DuffOS on a disk of the
computer. What it copies is the system that runs, so it needs nothing but that:
DuffOS started from the ISO image in a CD drive or on a USB stick (see [Real
hardware](real-hardware.md) for how it gets there), or a DuffOS on one disk that
is to go to another one.

**It has never run on a real computer**, and no real Windows and no real Linux
has ever stood beside it: the disks, the systems on them and the firmware were
those of the tests. Whoever tries it takes a disk that may be lost, or has a
copy of everything on it. In which order it is best tried is in
[TESTING.md](../testing/README.md), section 6.

1. Start the computer from the medium. The live system has the icon *Install
   DuffOS* on its desktop; every system has the program in its Menu.
2. *Where should DuffOS go?* shows each disk with its size, how it is
   connected, and what is on it: "Windows, 2 more partitions", "empty".
3. *What should be done with this disk?* has the ways of the table below. One
   that cannot be gone is grey and says why.
4. *Ready to install* shows a picture of the disk as it will be, and below it a
   sentence for everything that will be done. What is lost comes first, in red.
   Nothing has been written until here, and *Cancel* ends the program. The boxes
   are here: *Take my files and settings along*, below it *And the accounts of all
   users, with their files* where others use the computer as well, *Use FAT32,
   so that other systems can read the files*, and *Encrypt the disk: nobody reads it
   without its password, you included* (see "What is on the new disk" below).
5. Only with that last box: *The recovery key of the disk* shows 40 letters and
   digits to be written down, *Type the recovery key* wants them back, and the
   system asks in a panel of its own for the password, twice.
6. While it works, a bar shows how far it is, and one can go on in other
   windows. *Cancel* stops it, after a question, until the files that start
   DuffOS are written; from there on it goes to its end.
7. *DuffOS is installed*: take the medium out, and *Restart now*. The new system
   asks for the password of the disk first, if it has one, and begins with a few
   questions (see [The first start](#the-first-start)).

| Way | What it does |
|---|---|
| *Use the whole disk* | Everything on it is erased. DuffOS makes an EFI partition, one for itself, and one for [swap](swap.md) if the disk has 5 GB or more. The disk needs 512 MB at least |
| *Install beside what is there* | DuffOS goes into a free piece of the disk, and a slider says how much of it is taken; where there are several, *Another place* goes to the next one. Every partition stays as it is. A piece of 5 GB or more has room for swap as well. Later the computer starts DuffOS first, and at every start there are five seconds to choose the other system |
| *Repair the DuffOS that is there* | A volume that is damaged is put in order first; the plan says so, and the last page names what is gone and the folder with what has lost its place. Then the files that start it are written again. If it is the version of the medium, the files of the system are compared with those there as well, and the ones that differ are replaced. Another version stays what it is, and starts again with the files that are kept on its own volume; only if those are gone it becomes the version of the medium, and never an older one. Files, programs and settings stay, as far as the damage has left them. It cannot be stopped |
| *Repair it and bring DuffOS 0.7.0* | Is there only if the medium has a later version than the disk. The one that is there is repaired, the later one is written beside it, and the next start tries that; if it does not get to the desktop the computer goes back by itself, as after an [update](starting.md). It needs room for a whole version. If there is none, the DuffOS from before is repaired, and the last page says that it has not become newer, and why |

**What is on the new disk.** The volume of the system has [DuffFS](file-system.md), the
file system of DuffOS: a power cut does it no harm, and each file has an owner,
so that users can be kept apart. No other system can read it. Whoever wants that
Windows or a Linux beside it reads the files ticks *Use FAT32, so that other
systems can read the files*. Then there are no owners, and the plan says what a
power cut can cost. This is decided once: nothing changes a volume from one to the
other afterwards, neither an update nor a repair, and a DuffOS that was installed
on FAT32 before stays there.

**Encrypted or not** is decided once as well. The box *Encrypt the disk* (*Encrypt the
new partition*, where others stay on the disk, for those are not encrypted by it) goes
with DuffFS and not with FAT32: a mark in one takes that in the other away, since what
is encrypted no other system can read. It is never ticked beforehand. What it does is
in [An encrypted disk](encrypted-disk.md).

If the room is large enough, a partition for [swap](swap.md) goes behind it: as large
as the memory of the computer, with 512 MB at least and 8 GB at most, and never
more than a tenth of the room. With less than 5 GB of room there is none. The plan
says "A new partition of 2 GB is made for memory that is not in use for a while."
It cannot be left out in the program; that nothing is written there can be chosen
later, in Settings.

The box *Take my files and settings along* decides whether the new system gets
the files in `/Home`, the installed programs and the registry of the one that
runs. It is ticked when DuffOS runs from a disk, and not when it runs from the
medium. The language, the keyboard and the time zone go along in any case, so
whoever has read all this in Italian gets a system in Italian. The number by
which a computer knows its [backups](backup.md) again does not: the new system asks
before it takes the backups of the old one for its own.

On a computer that has [users](users.md) *my* means the one who is signed in: his
files and what he has set go along, and are those of the whole computer on the
new system, for that has no accounts yet. The plan says so ("The accounts are not
taken along: the new DuffOS asks at its first start who uses it."). If others use
the computer as well, there is a second box below the first one as long as that is
ticked: *And the accounts of all users, with their files*. It is never ticked
beforehand. With it the new system has the same users, who sign in with their
passwords as before, and each has his files, his settings and his Recycle Bin. What
the system keeps closed, keys and passwords for something else, stays behind in any
case, since a new disk that is not encrypted can be read in any computer.

**What is never touched.** Before the last "yes" nothing is written anywhere.
Then the program gets from the kernel the right to write to just those sectors
that the plan names, and every other write is refused, whatever goes wrong in
it. Beside another system these are the free piece, the partition table, and
the EFI partition: there it adds the folder `\EFI\DUFFOS`, and
`\EFI\BOOT\BOOTX64.EFI` only if there is none. No partition is moved, made
smaller or made larger, and no other file is changed. If the disk is not what
it was when the plan was made, nothing is done.

**Nobody erases a disk by mistake.** The program chooses nothing beforehand
that takes something from anybody. For a whole disk, an empty one as well, it
wants three things: a mark in the box *I understand that everything on this
disk is erased*, a click on *Erase and install*, and *Erase* in a panel that
names the disk and what is on it, where the keyboard is on *Cancel*. Pressing
Enter again and again goes no further than the plan, and two quick clicks go
one page further, not two.

**What is refused**, each with a sentence that says why:

| What | Beside what is there | The whole disk |
|---|---|---|
| the disk DuffOS is running from, and the medium the computer was started from | no | no |
| a disk that Windows uses together with others (a dynamic disk, a storage space) | no | no |
| a disk that cannot be read | no | no |
| a disk with BitLocker on it: Windows can ask for the recovery key when another system starts first | no; turn BitLocker off in Windows before | yes |
| files that go along and that the new volume cannot take: a name that is too long for DuffFS or that DuffOS allows nowhere, a file of more than 4 GB or a folder that is too full for FAT32. The sentence names the file | no | no |
| a partition table of the older kind (MBR), or one that is damaged in both its copies | no | yes |
| no free piece that is large enough: *Shrink Volume* in the Disk Management of Windows makes one, and the program for partitions of a Linux does | no | yes |
| less than 512 MB in all | no | no |

An encrypted DuffOS is not repaired from the medium: that would take its password, and
the program has no way to ask for it yet. The way *Repair the DuffOS that is there* is
grey then and says so.

**A disk that is open need not be closed before.** What is on a stick is opened
when it is plugged in. So with the plan the program has the volumes closed that
lie where it would write, and leaves the stick as it is; if somebody goes back or
closes the program, it opens them again. If another program has a part of the
disk, the plan says which one, and nothing is done.

Windows must not be asleep while DuffOS is installed beside it. With its fast
start it is, after every *Shut down*: start it once more and choose *Restart*
there. It keeps the local time in the clock of the computer and changes it twice
a year; where the program finds a Windows on any disk, the new DuffOS takes that
clock as the time of the place, in summer too (see [The network](network.md)).
No real Windows has stood beside it, so this is reckoned and not tried.

**When something goes wrong.** Beside another system the partition table is
written after the files, so until then a power cut leaves the disk as it was,
and what is left of a try later is not in the way of the next one. A disk that
was to be erased has no way back: what was on it is gone, and the medium
installs once more. If the disk is pulled out or fails, the last page says what
became of it. If the firmware does not take the entry that starts DuffOS, the
page says that too; the boot manager makes it at its first start. What was done
is in the log, a line for each step.

**On a computer that has [users](users.md)** the system asks for an administrator
as soon as the program starts, for it has to look at the disks ("Look at the
disks, and install DuffOS on one"). So whoever has come as far as the box for the
accounts of all users may read their files.

**Secure Boot.** The plan says how it stands: whether the firmware asks for
signatures, and whether what is installed has one. If it does and nobody has
signed this DuffOS, the computer will not start it until Secure Boot is off,
and the plan says that too. A certificate that the medium has goes along, as
`\EFI\DUFFOS\duffos.cer` (see [docs/SECURE-BOOT.md](../SECURE-BOOT.md)).

How the computer starts afterwards is in [Starting an installed
system](starting.md).

## The first start

A DuffOS that has just been installed knows nothing about the one who uses it, so
it asks. A window with the title *Welcome* (the program `welcome.app`) opens in the
middle of the screen **before the icons of the desktop show**, and has a page for
each question:

| Page | What it asks |
|---|---|
| *Welcome to DuffOS* | the language; the window speaks it at once, and the keyboard that goes with it is proposed |
| *Which keyboard do you have?* | the layout, with a field below the list that shows what the keys type |
| *Where are you?* | the place, or *Automatic*, with the time that the clock will show (see [The network](network.md)) |
| *Who uses this computer?* | *I want an account*, with a name, a picture, and the password, for which the system asks in a panel of its own; or *Go on without an account*. The first user is an administrator |
| *What is this computer called?* | its name on the network; from *Anna* it makes `anna-duffos` |
| *Light or dark?* | the look of the windows |
| *DuffOS is ready.* | shows what was chosen, and has the button **Start** |

*Back*, *Next* and *Later* always stand in the same place, and dots say which page
it is. Every answer holds as soon as its page is left, and all of it can be changed
in Settings afterwards.

***Later* asks again at the next start.** So does the Escape key, so does the
button that closes the window, and so does a computer that is switched off in the
middle: what was chosen until then stays, and an account that was made is there.
Its user signs in, and the guide goes on for him without the page about the user.
Only *Start* on the last page ends the asking for good. Whatever becomes of the
guide, the icons of the desktop come when it has ended.

**Who is asked, and who is not.** *Install DuffOS* leaves a wish behind on the new
disk, and nothing else does:

| What was taken along | What the guide asks |
|---|---|
| nothing, or the files of a system that runs from the medium | everything |
| the files and settings of the one who is signed in, on a computer with users | only who uses the computer |
| the accounts of all users, or everything of a computer without accounts | nothing: whoever set that up has answered already |

Where the old system had still something to ask, because somebody had said *Later*
there, that goes along with the settings, and the new one asks it.

So an image and a live medium ask nothing, and neither does a system that was
there before and is brought up to date. On a computer with users the guide opens
for an administrator only, once he has signed in, since what it asks concerns the
whole computer; in safe mode it does not open. The wish is the key `system/first
start` of the registry. The program is no entry of the Menu. Whoever starts it
from `/System/Apps` goes through the same pages, without the one about the user if
there are accounts.

If the disk is full, the guide says on the page what could not be written down; the
answer holds until the computer is switched off, and the next start asks again.
