# DuffFS

DuffOS has a file system of its own, and **a new installation has it, and so has
every disk image**. FAT32 is what the partition has that the firmware starts from,
for the firmware reads nothing else, and the medium with *Install DuffOS*, which is
a disk in memory. Besides it is there for whoever asks for it, with the box in
*Install DuffOS* or with `--file-system fat32` when an image is built, and for a
DuffOS that was installed on it before: nothing is converted.

What it is for is what happens when the power goes. On FAT32 a change is many
writes, and what a cut leaves in between has to be looked for on the whole
volume at the next start. DuffFS writes a change into a journal first, with
one flush, and to its place later: the next start completes what is in the
journal and is done. Every block that says where something is carries a sum,
so that a damaged one is noticed and not believed. It also asks the disk for
far less: a start reads from the disk 306 times where it reads 1,621 times with
FAT32, counted by QEMU on the same image, and an idle system writes nothing on
either. And it has a place for the owner and the rights of a file, which FAT32 has
not (see [Users](users.md)).

What is wrong with a volume the start says in the log, and the user hears of
it in a notification once there is a desktop:

| What was found | What is done |
|---|---|
| the power went | the changes in the journal are completed, with a line in the log. Nothing is checked |
| one of the two superblocks is damaged | it is written again from the other one |
| something else is damaged, in one of the folders the start goes into | the volume is repaired at once. Where the entry of a file is gone the file is lost; what has lost its folder is put into `/Recovered`. The log names up to ten files of each kind, unless the volume has [users](users.md): then those of a user are "a file of a user" there. The notification says that there is something to read |
| damage that shows while the system runs | nothing is changed on the volume any more, a notification asks to restart the computer, and that start repairs it |
| somebody has asked for a check (see [The next start](starting.md#the-next-start)) | everything on the volume is looked at, and what is wrong is repaired |
| it was made by a newer version of DuffOS | it can only be read, or not even that, and nothing on it is changed |

**FAT32 is repaired as well.** After a power cut the start looks through the
volume, and if something on it is damaged it is put in order there and then: a
file that leads nowhere ends before that, one of two that share a piece gets a
copy, a folder that nothing leads to any more is in `/Recovered` with everything in
it, or in `/Recovered 2` if there is one from an earlier repair. A report in words,
`report.txt` in the same folder, says what became of what. If the
power goes in the middle, the next start begins the repair again. The partition the
firmware starts from is only put in order as after a power cut, for it may belong
to another system too.

What does not work on DuffFS:

* No other system can read it, so nobody can put a file on such a stick from
  another computer, or read the log from it. `cargo xtask volume` can, on Linux and
  with an image anywhere (see [Building](../building/building.md)). Another DuffOS can, too (see
  **Sticks and other disks** in [Using DuffOS](desktop.md)); and a second stick
  with FAT32 goes to and fro between all of them.
* After an update there is no way back to the version before as long as that
  one is older than 0.7.0, for none of those can read it.
* It has room for a limited number of files, one for every 16 KiB of the volume
  (5,504 on that of the image), and nothing shows how many are left.
* The contents of files have no sums: a damaged block in the middle of a
  picture is not noticed by the file system.
* A repair at the start does not say how far it is. On the image it takes a
  moment; on a large disk nobody has seen one.

The format is written down in [docs/DUFFFS.md](../DUFFFS.md), so that one can
write another reader from the document alone. There is one, among the tests:
it was made that way, without a look at the driver, and the two are held
against each other. It is a program as well, `duff-read`, with which the images are
looked at that are published.
