# Installing DuffOS

**Code:** `DuffOS-Apps/setup/`, `DuffOS-Apps/welcome/`, `crates/setup/`, `kernel/src/installer.rs`, `kernel/src/first_start.rs`

*Install DuffOS* is a program of the system that puts DuffOS on a disk of the computer. It copies the system that runs,
so it has to be started from the ISO image, from [a stick](real-hardware.md), or from another disk.

**It was never run on a real computer, nor beside a real Windows or Linux.** Take a disk that may be lost, or have a
copy of everything on it. [Checklist for installing and disks](../testing/manual-install.md) has the order in which to try
things.

![Install DuffOS asks for the disk: an empty one, and the one the system runs from, which cannot be chosen](../pictures/install-duffos.png)

## Step by step

1. Start the computer from the medium. The live system has the icon *Install DuffOS* on its desktop; every system has
   the program in its Menu. If the computer has [users](users.md), the system asks for an administrator.
2. *Where should DuffOS go?* Choose the disk. Each one is shown with its size, how it is connected and what is on it.
3. *What should be done with this disk?* Choose one of the [ways](#the-ways) below. One that cannot be used is grey
   and says why.
4. *Ready to install* shows the disk as it will be and says everything that will be done; what is lost comes first, in
   red. Tick the [boxes](#the-boxes) you want. Until here nothing was written, and *Cancel* ends the
   program.
5. Only if you encrypt the disk: write down the recovery key of 40 letters and digits, type it again, and choose the
   password.
6. Wait for the bar. *Cancel* works until the files that start DuffOS are written.
7. *DuffOS is installed*: take the medium out and press *Restart now*. [The first start](#the-first-start) asks a few
   questions.

To erase a whole disk, even an empty one, you have to tick *I understand that everything on this disk is erased*,
press *Erase and install*, and press *Erase* in a panel that names the disk.

## The ways

| Way | What it does |
|---|---|
| *Use the whole disk* | Erases everything. Needs a disk of at least 512 MB |
| *Install beside what is there* | Uses a free piece of the disk. A slider says how much of it, and *Another place* goes to the next piece. No partition is moved or resized. Afterwards the computer starts DuffOS, and at every start you have five seconds to choose the other system |
| *Repair the DuffOS that is there* | Repairs the volume if it is damaged, and writes the files that start it again. If the medium has the same version, system files that differ are replaced. Files, programs and settings stay, as far as the damage has left them. It cannot be stopped |
| *Repair it and bring DuffOS 0.7.0* | Only if the medium (here 0.7.0) is newer than the disk. Repairs, and writes the newer version beside the one that is there. If that does not get to the desktop, the computer goes back by itself (see [Starting an installed system](starting.md)) |

An encrypted DuffOS cannot be repaired from the medium: the program has no way to ask for its password.

## The boxes

| Box | What it means |
|---|---|
| *Take my files and settings along* | Your files, the installed programs and the registry come along. Not ticked if DuffOS runs from the medium. Language, keyboard and time zone come along in any case |
| *And the accounts of all users, with their files* | Only where others use the computer as well. Without it the new system has no accounts. Saved keys and passwords for other things stay behind |
| *Use FAT32, so that other systems can read the files* | Instead of [DuffFS](file-system.md). Files then have no owners, and a power cut can cost some |
| *Encrypt the disk*, or *Encrypt the new partition* beside another system | See [An encrypted disk](encrypted-disk.md). Not together with FAT32 |

**FAT32 and encryption are decided once.** No update and no repair changes them later.

With 5 GB of room or more, the program also makes a partition for [swap](swap.md): as large as the memory, from 512 MB
to 8 GB, and at most a tenth of the room. You cannot leave it out here, but you can switch swap off in Settings.

## When it is refused

| What | Beside what is there | Whole disk |
|---|---|---|
| The disk DuffOS runs from, or the medium the computer was started from | no | no |
| A disk that is write-protected or cannot be read | no | no |
| A disk that Windows uses together with others (dynamic disk, storage space) | no | no |
| Less than 512 MB | no | no |
| A file to be taken along that the new volume cannot hold, for example one over 4 GB on FAT32. The sentence names it | no | no |
| BitLocker on the disk. Turn it off in Windows first | no | yes |
| An old partition table (MBR), or a damaged one | no | yes |
| No free piece that is large enough | no | yes |

To make free room, use *Shrink Volume* in the Disk Management of Windows, or a partition program of Linux.

## Beside Windows or Linux

* **What is changed:** the free piece, the partition table, and the EFI partition, which gets the folder
  `\EFI\DUFFOS`, and `\EFI\BOOT\BOOTX64.EFI` only if there is none. The kernel refuses this program every write
  outside the plan.
* **Windows must not be asleep.** With its fast start it is, after every *Shut down*. Start it once more and choose
  *Restart* there before you install.
* **The clock:** Windows keeps local time in the clock of the computer. If the program finds a Windows, the new DuffOS
  takes the clock that way (see [The network](network.md)).
* **Secure Boot:** the plan says whether the computer will start this DuffOS. If not, switch Secure Boot off, or
  [sign DuffOS with a key of your own](../SECURE-BOOT.md).

## When something goes wrong

* Beside another system the partition table is written last. A power cut before that leaves the disk as it was; start
  the installation again.
* A disk that was to be erased has no way back: install once more.
* The last page says what failed, and each step has a line in [the log](log.md).

## The first start

A DuffOS that was just installed opens a guide, *Welcome*, before the icons of the desktop show:

| Page | What it asks |
|---|---|
| *Welcome to DuffOS* | the language |
| *Which keyboard do you have?* | the layout, with a field to try it |
| *Where are you?* | the place, for the clock, or *Automatic* |
| *Who uses this computer?* | *I want an account*, with name, picture and password, or *Go on without an account*. The first user is an administrator |
| *What is this computer called?* | its name on the network |
| *Light or dark?* | the look of the windows |
| *DuffOS is ready.* | nothing; **Start** ends the guide |

An answer holds as soon as you leave its page, and you can change all of it later in Settings. *Later*, the Escape key
or closing the window ends the guide for now, and it comes back at the next start. Only *Start* ends it for good.

What you took along decides what it asks:

| Taken along | The guide asks |
|---|---|
| nothing, or the files of a live system | everything |
| the files and settings of the user who is signed in | only who uses the computer |
| the accounts of all users, or everything of a computer without accounts | nothing |

On a computer with users it opens for an administrator only, and in safe mode not at all. Only *Install DuffOS* leaves the wish to
ask, as the registry key `system/first start`. To go through the pages again, start `/System/Apps/welcome.app`.
