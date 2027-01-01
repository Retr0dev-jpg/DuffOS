# Decisions: starting, installing, updates and recovery

**Code:** `bootmgr/`, `kernel/src/start/`, `kernel/src/boot/`, `crates/boot/`, `crates/bootui/`, `crates/setup/`, `crates/catalogue/`, `DuffOS-Apps/setup/`, `DuffOS-Apps/update/`, `DuffOS-Apps/recovery/`, `DuffOS-Apps/welcome/`

Why DuffOS starts, installs and updates itself the way it does. What you see of it is in
[Starting an installed system](../guide/starting.md), [Installing DuffOS](../guide/installing.md),
[Programs and Updates](../guide/updates.md) and [Safe mode and Recovery](../guide/safe-mode-and-recovery.md).

## Starting

### The live system is a disk image in memory

**Question:** How does DuffOS start from a CD or a stick without a driver for optical drives?

**Choice:** The firmware, which has to read the medium anyway, reads one more file into memory, and a RAM disk stands in for the
disk.

**What follows:** The kernel is the same for disk and medium. The price is the memory for the image, 54 MiB at most, and that
changes are gone after a restart.

### The build tool writes the ISO image itself

**Question:** Should an external program make the ISO file?

**Choice:** No. For a few files it is a few hundred lines in `xtask/src/iso.rs`, and Windows has no such program.

**What follows:** The build needs nothing but Rust. Whoever wants more on the medium has to extend that code.

### The system comes from the disk it was started from

**Question:** Which partition is used if several disks have a DuffOS?

**Choice:** The one that the options name (`root=`), else the one on the disk the kernel came from, else the first. Up to 0.6 it was
always the first, so a stick could start with the files of the disk.

**What follows:** The choice is made once, at the start; a disk that comes later is never the system. The log says which one was
taken and why, and warns if there is a doubt.

### The options of a start are words in a text file

**Question:** How does somebody change the start of a computer that does not start?

**Choice:** With any editor on another computer, in `\DUFFOS\OPTIONS.TXT` on the partition the firmware reads.

**What follows:** No tool of DuffOS is needed for it. Unknown words are passed over.

### What the start has to know is kept twice

**Question:** Where are the screen size and the language before the registry can be read?

**Choice:** In a small file on the partition the computer starts from, because the firmware reads FAT32 and nothing else.

**What follows:** The registry is right if the two differ, and the file is written again.

### The list of choices comes only for a reason

**Question:** Should every start show a menu?

**Choice:** No. It comes if somebody holds a key, if two starts have failed, or if there is another system. It uses the text screen
of the firmware, which every computer has and which needs no driver.

**What follows:** An installed system waits half a second for a key. A kernel that is started directly waits an eighth, so there F8
has to be held down.

### The kernel asks the firmware for nothing by itself

**Question:** The services of the firmware are code that fails on some computers. When are they used?

**Choice:** Only when a program of the system needs a variable about starting, or when nothing else turns the power off. A file on
the disk says so beforehand.

**What follows:** After a second crash in such a call DuffOS leaves the variables alone until somebody chooses to try again.

### What is asked of the next start holds once

**Question:** Is safe mode a setting?

**Choice:** No, a wish for one start. Whoever fulfils it removes it first, and what cannot be removed is not done; otherwise a disk
that takes no writes would start in safe mode for ever.

**What follows:** A power cut in that start makes the next one a usual one. If a wish cannot be fulfilled, `reboot safe` says why
and leaves the computer on.

## Safe mode, Recovery and the log

### Safe mode leaves out what can be the reason

**Question:** What is missing in safe mode?

**Choice:** What can keep a start from working: network, sound, further processors, the look, and programs of others in the Menu.
Disks, their repair, the log and notifications stay.

**What follows:** No setting is changed. What is wrong with one is put right by the user.

### Recovery is safe mode with another first window

**Question:** Should Recovery be a small system of its own?

**Choice:** No. That would be one more way through the kernel, which nobody tries before he needs it.

**What follows:** Recovery needs a volume that can be opened. For everything else there is *Repair* on the installation medium.

### Recovery does not get around a password

**Question:** What if the list of users is lost?

**Choice:** Nobody can sign in, not even to Recovery. Otherwise the users would protect from nobody who can damage a file.

**What follows:** Whoever loses the list cannot get back in from within DuffOS.

### A repair of the start never makes it worse

**Question:** In which order are boot manager, kernels and boot record written again?

**Choice:** So that everything that started before still starts after every step. If the record is lost, the version that runs is the
one to be used, for it has just shown that it starts.

**What follows:** What belongs to another system is not touched.

### The log on the disk must do no harm

**Question:** The log matters most when something is wrong, which is when writing is most dangerous. How is it written?

**Choice:** By a task that holds no lock and that nobody waits for. After the first write of it that fails it writes no more, and it
leaves the last MiB of the volume free.

**What follows:** The last lines before a crash can be missing in the file. A panic has [a place of its
own](kernel.md#the-report-of-a-panic-goes-to-one-file-and-nowhere-else).

## New versions

### A version is everything that belongs to it

**Question:** What changes places when another version starts?

**Choice:** The kernel together with its programs, libraries, languages and fonts. A kernel with the programs of another version is
a system that nobody has tried.

**What follows:** The registry, the certificates, the installed programs and all files belong to no version and stay as the newer
one left them.

### The kernel that runs decides whose programs are used

**Question:** Who puts the right programs in place, the update or the start?

**Choice:** The start, before the kernel reads any program.

**What follows:** Each version finds its own programs, also after a power cut in the middle or when somebody chose the older one
from the list.

### A new version has one try, and that is written down first

**Question:** How does a computer get back from a version that does not start?

**Choice:** The new kernel is marked as tried before the firmware has even read it. It counts as good when the desktop has been
there for ten seconds, because a version whose desktop falls over is no better than one that does not start.

**What follows:** A start that ends in the dark needs nobody to report it: the next one takes the version before.

### The boot manager is replaced last

**Question:** What if the new boot manager itself is broken?

**Choice:** The entry of the firmware leads to the new one, and the copy that every firmware falls back to (`BOOTX64.EFI`) stays the
old one until the new one has started a system on this computer.

**What follows:** For a while there are two versions of it on the disk. One without the signature that the firmware asks for is not
put in place.

### One moment decides whether an update can still be stopped

**Question:** Until when does *Cancel* work?

**Choice:** Until the kernel goes to the partition the computer starts from. After that the window has no *Cancel*.

**What follows:** Nobody is promised a stop that does not come. When the version is ready, the keyboard stands on *Later*, so that a
key that comes too late does not restart the computer.

### Nothing is fetched or installed by itself

**Question:** Should DuffOS look for updates on its own?

**Choice:** Only if somebody ticks the daily look, and then it tells of each version once. No address is built in, because there is
none yet.

**What follows:** Without an address DuffOS asks nobody, and new versions come as files.

### An old catalogue is refused

**Question:** What can somebody do who stands between the computer and the server?

**Choice:** Keep newer catalogues away, and nothing else. One that is older than the last is not taken.

**What follows:** The window shows the date of the catalogue it has, for that is the only sign of such an attack.

## Installing

### What is shown is what is done

**Question:** How can somebody trust a program that writes partition tables?

**Choice:** It makes a plan, shows it as a picture and in sentences, and then does only that. The kernel lets it write to the sectors
of the plan and to no others.

**What follows:** A mistake in the program reaches no further than the plan. If the disk has changed since, it stops before the first
write.

### Nothing that erases is chosen beforehand

**Question:** How much does one have to confirm?

**Choice:** With Enter alone nobody gets further than the plan. Whoever erases a disk ticks a box, presses a button and answers a
question that names the disk.

**What follows:** No way through the program is quick, and that is meant.

### What is not known for sure is left alone

**Question:** Should it install beside BitLocker or a damaged partition table, which might go well?

**Choice:** No. The price of being wrong is somebody's files. Nor does it move a partition or make one smaller: the other system can
do that, and knows its own volume.

**What follows:** Free room has to be made before, in Windows or Linux.

### The other system keeps starting

**Question:** In which order is DuffOS written beside another system?

**Choice:** What starts DuffOS comes last: first the files on the EFI partition, then the partition table, then the entry in the
firmware.

**What follows:** After a power cut on the way the computer starts as it did before.

### The guide of the first start can be put off

**Question:** What if somebody closes the guide, or the power goes?

**Choice:** Then the desktop comes, and the next start asks again. Only *Start* on its last page ends it for good.

**What follows:** Only an installation leaves the wish for it, so images, sticks and updates ask nothing. Its lists come from the
library `choices/` that Settings uses too, so a new language needs no change in the guide.
