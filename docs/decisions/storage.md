# Decisions: disks, file systems, swap and backup

**Code:** `kernel/src/drivers/`, `kernel/src/volumes/`, `kernel/src/mm/swap.rs`, `crates/fs/`, `crates/disks/`, `crates/backup/`, `DuffOS-Apps/disks/`, `DuffOS-Apps/backup/`

Why DuffOS treats disks and files the way it does. How it works is in [Disks and volumes](../internals/storage.md), what you see
of it in [Sticks and disks](../guide/sticks-and-disks.md), [DuffFS](../guide/file-system.md), [Swap](../guide/swap.md) and
[Backup](../guide/backup.md).

## Drivers and disks

### One command at a time

**Question:** AHCI and NVMe take many commands at once. Does DuffOS use that?

**Choice:** No. One command is easy to be right about, and easy to take back when a controller falls silent.

**What follows:** Speed can be gained here later. How much was never measured.

### Everything counts in units of 512 bytes

**Question:** Who has to know that a disk has sectors of 4096 bytes?

**Choice:** Only one piece of code in front of the disk, which makes whole sectors of the units.

**What follows:** File systems and programs do not care. The partition table is looked for in both sizes, so a disk that was filled
through another adapter can still be read.

### A program claims the part of a disk it writes to

**Question:** How can Disks or *Install DuffOS* be kept from writing to the wrong place?

**Choice:** They claim a part first, and the kernel refuses every write outside of it. What an open volume has cannot be claimed.

**What follows:** A wrong number in a program does no harm elsewhere. Disks also refuses what *Install DuffOS* refuses, with the same
words, since both use the same rules.

### Whoever erases a whole disk types a word

**Question:** Is a button enough?

**Choice:** Not in Disks: a button is pressed out of habit.

**What follows:** The word is "erase", in the language in use.

### No image of the disk DuffOS runs from

**Question:** Can Disks make an image of a disk that is in use?

**Choice:** No. It would have one half from before a write and the other from after it.

**What follows:** For that, start from another medium.

## File systems

### DuffFS is what you get, FAT32 what you ask for

**Question:** Which file system does a new installation have?

**Choice:** DuffFS, because a power cut happens to everybody, and reading the disk from another system is what only some want.
Early on FAT32 was the usual one.

**What follows:** FAT32 is a box on the page with the plan, which says what each costs. The partition the firmware starts from stays
FAT32, for the firmware reads nothing else.

### The FAT32 driver is written here

**Question:** Why not take a crate for FAT32?

**Choice:** All programs depend on it, and it has to order its writes so that a power cut leaves a consistent volume.

**What follows:** The crate `fatfs` is used on the build machine only, to make images and to hold the driver against.

### Nothing is converted

**Question:** Does an update or a repair turn FAT32 into DuffFS?

**Choice:** No. It would write every file anew without a copy, perhaps on a disk that somebody has just found out he needs.

**What follows:** To change, you install or format again.

### The volume is written out after two seconds, ten, and thirty

**Question:** When does a change have to be safe from a power cut?

**Choice:** Two seconds after the last change, and at most ten after the first. A disk that empties its cache after every write
would crawl, and one that does so only at the shutdown loses a session.

**What follows:** After thirty quiet seconds the volume is marked as clean, so that a computer nobody uses can lose its power without
a check. Who has to know at once calls `sync`, as Notepad does when it saves.

## Repairs

### A repair decides everything before it writes

**Question:** How does one repair a volume without making it worse?

**Choice:** The same code goes through it twice: first to say what would become of what and whether there is room, then to do it.
Earlier versions repaired only what was there twice.

**What follows:** Until it is through, the volume says that it is under repair, and whoever finds that begins at the beginning. A
disk that fails to read is not written to: it needs a copy and not a repair.

### A lost folder stays together

**Question:** What becomes of files that have lost their place, or that share a piece with another one?

**Choice:** A folder without a place is kept as a folder in `/Recovered`, because as single pieces its files would have no names. Of
two files that share a piece, their sizes say whose it is, not which comes first.

**What follows:** A report in words says what became of everything.

### The system repairs its own volume, and nobody else's

**Question:** Is a damaged stick repaired when it is plugged in?

**Choice:** No, its damage is only told. It may be the only copy of something, and a repair gives up what it cannot save. The volume
of the system is repaired at the start, because there would be no desktop otherwise.

**What follows:** A damaged stick can be read, but not written to, until somebody asks for the repair. The start looks only at the
folders it needs; other damage in the volume of the system is repaired at the next start.

## Other disks

### What is plugged in is opened, what was there is not

**Question:** Which volumes does DuffOS open by itself?

**Choice:** Those of a disk that is plugged in while it runs, because somebody wants what is on it. The other partitions of the
computer mostly belong to other systems.

**What follows:** They stay closed until somebody clicks them, and the start does not have to read every disk.

### A slow stick makes nobody else wait

**Question:** What if a disk takes ten seconds to say that it is broken?

**Choice:** Each volume has a lock of its own, and that of the system is in no table with the others. Windows ask for the disks in a
thread.

**What follows:** Only whoever wants something from that disk waits. New code must not hold the table of volumes while it asks a disk.

### Disks are not a folder

**Question:** Where does somebody find a stick?

**Choice:** In *Computer*, a list of its own in the File Explorer and in the panels for files. Disks have a size, can be closed and
can be damaged; a folder has none of that.

**What follows:** `/Volumes` is there for programs and for whoever types a path, and the File Explorer does not lead to it.

### To another disk a drag copies, and deleting there is for good

**Question:** Do moving and the Recycle Bin work across disks?

**Choice:** No. A stick is taken away, and what was moved to it is gone with it, so moving needs Shift. The Recycle Bin would have to
copy everything to the disk of the system, where there may be no room.

**What follows:** Deleting on another disk asks first and cannot be undone.

### Taking out closes the whole stick

**Question:** What does *Safely remove* close if a stick has several volumes?

**Choice:** All of them, for it is the stick that is taken out.

**What follows:** The user is told only when the last one is closed.

## Swap and backup

### Swap is an encrypted partition

**Question:** Where does the memory of programs go, and who could read it there?

**Choice:** To a partition on a disk that stays in the computer, so that no file system stands in between. It is always encrypted,
with a key that is made at each start and never written.

**What follows:** There is no switch for the encryption, and nothing to wipe when the computer goes off. An installation without such a
partition cannot get one later.

### Each backup is complete, and nothing is stored twice

**Question:** Should later backups hang on a first one?

**Choice:** No. Each lists all its files, and a piece is called by the sum of what is in it, so what has not changed is there already.

**What follows:** Any backup can go without harm to the others, and a damaged piece is noticed. With `gzip` and `sha256sum`, files can
be put together on another system.

### A backup is not encrypted, and says so

**Question:** Should a backup have a password?

**Choice:** No. Whoever loses the password loses everything.

**What follows:** The window says it for every disk that is not encrypted itself. Whoever wants it secret takes an encrypted disk.

### Whose a backup is, its folder says

**Question:** How are the backups of several users kept apart on a stick, where files may have no owners?

**Choice:** By the names of the folders, which DuffOS guards whatever format the disk has.

**What follows:** Those folders cannot be renamed. On another system anybody can read them.

### Nothing is replaced or thrown away without a question

**Question:** What happens if a file is there already, or the disk is full?

**Choice:** Restoring asks before it replaces something else. A full disk is reported, and no older backup is deleted to make room.

**What follows:** Backups go only by the rule of how long they are kept, so somebody has to look after a full disk himself.
