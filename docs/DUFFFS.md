# DuffFS, version 1

**Code:** `crates/fs/src/duff/`, `crates/fs/tests/duff_reader/`

The file system of DuffOS, as it is on the disk. This document is meant to be enough: whoever reads
it can write a program that reads a volume, checks it or changes it, without looking at the driver
(`crates/fs/src/duff`). Where the two differ, one of them has a fault. The reader and checker in
`crates/fs/tests/duff_reader` was made in this way, and the tests hold the two against each other.
Whoever changes the format changes this document first, and then each of them from it.

The words **must** and **may** are meant literally. "Writer" is whatever changes a volume, "reader"
whatever does not.

## 1. What it is for

* After a power cut the volume holds what it held after *some* change, never something between two
  changes, and everything from before the last sync is there. No check is needed to get there.
* Every block that says where something is carries a checksum, and the checksum says which block of
  which volume it was meant to be. A block that was damaged, that was written to the wrong place or
  that is left from an older volume is noticed. The contents of files have no checksum of their own.
* The nodes, one for each file and folder, hold everything there is to know. Folders and the maps of
  what is free can be made again from them.

Not in the format, on purpose: links of any kind, holes in files, compression, snapshots, attributes
that programs make up, growing or shrinking a volume, more than 16 TiB.

## 2. How things are written down

* A volume is a partition, or anything else that can be read and written in sectors of 512 bytes.
  Every place is counted from its first byte.
* A **block** has 4096 bytes. Block `n` begins at byte `n * 4096`. The partition must begin at a
  multiple of 4096 bytes on its disk. Block numbers have 32 bits.
* All numbers are little-endian. `u8`, `u16`, `u32` and `u64` have no sign, `i64` has one (two's
  complement).
* Bytes that this document calls zero, and those it does not speak of, are written as zero and not
  looked at by a reader.
* Tables give the offset of each field in bytes from the beginning of its structure.

### 2.1 Checksums

**CRC-32** is the one of Ethernet, of ZIP and of GPT: polynomial `0x04C11DB7` with bits reflected
(`0xEDB88320`), beginning with all ones, all bits turned over at the end. The CRC-32 of the nine
characters `123456789` is `0xCBF43926`.

The **sum** of a structure is the CRC-32 of these bytes, one after the other:

1. the 16 bytes of the volume id (from the superblock),
2. a `u32`, the *number* of the structure: for a node the number of the node, for everything else
   the number of the block it begins in. For the head of a record that is the block of the log. The
   image of a block, which lies in the log as well, has the sum with the number of its home (section
   7), because that is where it will be written as it is,
3. the bytes of the structure, with the four bytes of the sum itself taken as zero.

The sum always is the first field. A structure whose sum is wrong is damaged, and nothing in it
counts.

Two examples, with the volume id `00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F`:

| Structure | Sum |
|---|---|
| a block of zeros with the number 5 | `0x5E2A923C` |
| a folder block with the number 325 that has at offset 4 `DFLD`, at 8 the `u32` 1, at 12 the `u32` 1, at 16 the `u32` `0x12345678`, at 20 the `u32` 3, and is zero otherwise | `0xDF9C126B` |

### 2.2 Time

Seconds since the beginning of 1970, as `i64`, of the clock on the wall where the volume was used:
there is no time zone and no leap second in it. 23 December 2026, 13:05:07 is 1,798,031,107.

## 3. The parts of a volume

`B` is the number of blocks of the volume. It is at least 2048 (8 MiB) and at most 4,294,967,295.
Whoever makes a volume takes all the whole blocks of the partition, or the copy of the superblock at
the end would not be found; and does not make one if they are more than that. A reader accepts a
partition that is longer than the volume, and none that is shorter.

| Blocks | What is there |
|---|---|
| 0 | superblock |
| 1, 2 | two journal headers |
| 3 ... | journal log, `J` blocks |
| then | block map, `ceil(B / 32640)` blocks |
| then | node map, `ceil(N / 32640)` blocks |
| then | node table: `N` nodes of 512 bytes, eight in a block, `ceil(N / 8)` blocks |
| then | data: contents of files, folder blocks, extent blocks |
| `B - 1` | superblock, the same again |

The parts follow each other without gaps, in this order. Two sizes are free to choose when a volume
is made; whoever makes one takes these:

* `J` = `B / 128`, but at least 256 and at most 8192. (A reader accepts no other `J` than one from
  256 to 8192.)
* `N` = `min(B, 262144) / 4 + max(0, B - 262144) / 64`: a node for 16 KiB in the first GiB, and for
  256 KiB behind it. (A reader accepts every `N` of at least 8 whose table leaves room for data.)

Divisions round down where `ceil` does not say otherwise.

| Volume | `B` | log | block map | node map | node table | `N` | first data block |
|---|---|---|---|---|---|---|---|
| 8 MiB | 2,048 | 3, 256 blocks | 259, 1 | 260, 1 | 261 | 512 | 325 |
| 86 MiB | 22,016 | 3, 256 | 259, 1 | 260, 1 | 261 | 5,504 | 949 |
| 1 GiB | 262,144 | 3, 2,048 | 2,051, 9 | 2,060, 3 | 2,063 | 65,536 | 10,255 |
| 4 GiB | 1,048,576 | 3, 8,192 | 8,195, 33 | 8,228, 3 | 8,231 | 77,824 | 17,959 |
| 1 TB | 244,140,625 | 3, 8,192 | 8,195, 7,480 | 15,675, 119 | 15,794 | 3,876,137 | 500,312 |

### 3.1 Superblock

One block. Its number, for the sum, is 0 or `B - 1`, so the two copies differ in the sum and in
nothing else. It is written when the volume is made and never changed.

| Offset | Type | Contents |
|---|---|---|
| 0 | `u32` | sum |
| 4 | 8 bytes | `DUFFFS01` |
| 12 | `u32` | features that a reader must know |
| 16 | `u32` | features that a writer must know |
| 20 | `u32` | bytes in a block: 4096 |
| 24 | `u32` | `B` |
| 28 | `u32` | first block of the log: 3 |
| 32 | `u32` | `J` |
| 36 | `u32` | first block of the block map |
| 40 | `u32` | how many blocks it has |
| 44 | `u32` | first block of the node map |
| 48 | `u32` | how many blocks it has |
| 52 | `u32` | first block of the node table |
| 56 | `u32` | `N` |
| 60 | `u32` | first data block |
| 64 | 16 bytes | volume id |
| 80 | `i64` | when the volume was made |
| 88 | `u8` | bytes in its name, at most 64 |
| 89 | 64 bytes | its name, in UTF-8; it may be empty, or is a valid name (section 5.1) |

Version 1 has no features: both words are zero. A volume with a bit in the first word that is not
known must be refused. One with a bit in the second word that is not known may be read, and must not
be written to, not even to complete the journal (section 7.4 says what to do then).

The volume id has to be another one for each volume that is ever made on the same disk. It need not
be secret. It is what tells the blocks of this volume from those of an older one, so a volume that
is made anew must not keep the old id.

**Finding it.** If the sum and the mark of block 0 are right, that is the superblock. Otherwise the
last whole block of the partition is looked at, whose number for the sum is its place. A copy there
counts if its sum and mark are right and `B - 1` is that place. But first look whether the partition
begins with another file system: that was made over this volume, and need not have touched the copy.
(The driver knows FAT, exFAT, NTFS, ext, swap, and what BitLocker, LUKS and DuffOS encrypt.)

A writer that opens a volume puts back the one of the two that is damaged, with the sum for its
number. If the disk cannot read block 0 at all, the volume is opened by its copy in the same way, for
the copy is there for that. Whoever does so has to look the more carefully for another file system,
since its mark may be in the very sector that cannot be read: at what can be read of the block, and
at the copies that others keep. Block 0 is written again then; most disks put a good sector in the
place of the bad one.

### 3.2 Block map and node map

| Offset | Type | Contents |
|---|---|---|
| 0 | `u32` | sum |
| 4 | 4 bytes | `DMAP` |
| 8 | `u32` | which block of its map it is, from 0 on |
| 12 | `u32` | 0 for the block map, 1 for the node map |
| 16 | 4080 bytes | 32,640 bits |

Bit `i` of a map is in its block `i / 32640`, there at bit position `p = i % 32640`: byte `16 + p /
8`, value `1 << (p % 8)`. Bit `i` stands for block `i`, or for node `i`. It is 1 if that is in use.

Always in use: in the block map every block in front of the first data block, and block `B - 1`; in
the node map the nodes 0, 1 and 2. The bits behind the last block or the last node are 1.

## 4. Nodes

A node is a file or a folder. Node `n` has 512 bytes and is in block `node table + n / 8` at byte
`(n % 8) * 512`.

| Offset | Type | Contents |
|---|---|---|
| 0 | `u32` | sum; the number for it is the number of the node |
| 4 | `u32` | the number of the node |
| 8 | `u32` | generation |
| 12 | `u8` | kind: 0 free, 1 file, 2 folder |
| 13 | `u8` | zero |
| 14 | `u16` | mode (section 6) |
| 16 | `u32` | owner (section 6) |
| 20 | `u32` | parent: the node of the folder it is in |
| 24 | `u64` | size in bytes |
| 32 | `i64` | when it was made |
| 40 | `i64` | when its contents were last changed |
| 48 | `u32` | first extent block, 0 if there is none |
| 52 | `u32` | how many extents it has in all |
| 56 | `u8` | how many of them are in the node: the first 14, or all if there are fewer |
| 57 | `u8` | bytes in the name |
| 58 | 6 bytes | zero |
| 64 | 14 times 8 bytes | extents |
| 176 | 255 bytes | the name, in UTF-8 |
| 431 | 81 bytes | zero |

* Node 0 is never used: the number stands for "none".
* Node 1 is the root folder. Its parent is 1 and its name is empty.
* Node 2 is the *attic* (section 5.3), a folder. Its parent is 2 and its name is empty.
* A node whose bit in the node map is 0 is free. What is at its place is a node of kind 0, or it was
  never written and is anything at all. So the sum of a free node means nothing. But a node that
  *was* in use must be written with kind 0, a right number and a right sum when it becomes free:
  whoever has lost the node map finds what is in use by the sums and the kinds alone. What else is
  in such a node means nothing.
* *Generation* is a number that is another one each time the node is taken into use, so that whoever
  has remembered a node can tell that it is something else now. Nothing on the volume refers to it,
  but a repair takes a higher one for a later one (section 8.1). So a writer takes the low 32 bits
  of `epoch * 4096 + sequence % 4096`, of the record that is the next when the change begins
  (section 7.2). On a new volume the nodes 1 and 2 have 0.
* The time of the last change of a folder is that of its making. Entering something does not change
  it. That of a file is not moved by bytes that are changed in place (section 7.5, rule 5). A program
  may set either to any time.
* Behind the name there are zeros, and behind the extents that there are as well, also if there were
  more before.

### 4.1 Extents

An extent is a run of blocks: `u32` first block, `u32` number of blocks. The contents of a node are
its extents, one after the other, and `size` bytes long. Together the extents have exactly
`ceil(size / 4096)` blocks. None is empty, and each lies in the data part. Two neighbours in the
list may be neighbours on the disk as well.

What is in the last block behind the end of the contents means nothing.

The first 14 extents are in the node, all others in extent blocks:

| Offset | Type | Contents |
|---|---|---|
| 0 | `u32` | sum |
| 4 | 4 bytes | `DEXT` |
| 8 | `u32` | the node it belongs to |
| 12 | `u32` | which of its extent blocks it is, from 0 on |
| 16 | `u32` | the next extent block, 0 if this is the last |
| 20 | `u32` | how many extents are in it: 509, or what is left in the last one |
| 24 | 509 times 8 bytes | extents |

Extent blocks are taken from the data part. They do not count for the size.

## 5. Folders

The contents of a folder are folder blocks, so its size is a multiple of 4096. A folder that never
had anything in it has none.

| Offset | Type | Contents |
|---|---|---|
| 0 | `u32` | sum |
| 4 | 4 bytes | `DFLD` |
| 8 | `u32` | the node of the folder |
| 12 | `u32` | how many places in it are taken |
| 16 | 510 times 8 bytes | places: `u32` hash of a name, `u32` node; a place with node 0 is free |

The order of the places has no meaning, and free ones may be anywhere; their hash is zero. The name
itself is in the node. Everything that is in use, but for the nodes 1 and 2, stands in exactly one
place: in the folder that its node names as its parent.

A folder does not get shorter when something is taken out of it. All its blocks go when it is
removed. It must not get longer as long as a place in it is free, so it has at most `N / 510 + 1`
blocks. A reader takes one with more for damaged, and need not go through it.

### 5.1 Names

A name has 1 to 255 bytes of UTF-8, and with that at most 255 units of UTF-16. It is not `.` or
`..`, does not begin with a space, does not end with a space or a dot, and has none of the
characters U+0000 to U+001F, U+007F and `" * / : < > ? \ |`.

No two names in a folder may be the same but for large and small letters. To compare two names, each
character is replaced by its lower case as the Unicode Character Database has it, without regard to
language or to what is beside it: `Lowercase_Mapping` of the character alone, which is one character
for all but U+0130 (two: U+0069 U+0307). Names whose replaced characters are the same, one after the
other, are the same name.

### 5.2 The hash of a name

Characters are replaced as above. Then each character below U+0080 gives one byte, itself; each
*run* of characters from U+0080 on gives one byte, `0xFF`, however long the run is. The hash is
FNV-1a over these bytes, with 32 bits: begin with `0x811C9DC5`; for each byte, exclusive or, then
multiply by `0x01000193`.

So the hash does not depend on which letters outside ASCII a version of Unicode has a small letter
for. Two names with the same hash are common enough: the name in the node decides.

| Name | Hash |
|---|---|
| `a`, `A` | `0xE40C292C` |
| `System` | `0x491E0A9C` |
| `readme.txt`, `README.TXT` | `0x966DCB41` |
| `café`, `CAFÉ` | `0x2108A226` |
| `k`, and U+212A (the sign for kelvin) | `0xEE0C38EA` |
| `éè.txt`, `Ж.txt` | `0xBB4A30E8` |
| `aébé` | `0xE7B667AA` |
| `İstanbul` (the first letter is U+0130) | `0x1F421788` |

### 5.3 The attic

A file can have so many extents that its blocks cannot all be given back in one change (section 7.5,
rule 9): the change has an image of each block of the block map that they are in. So can an empty
folder that was very large. Such a thing is moved into the attic first, folder 2, to which no path
leads. That is when it is gone. Further changes then take away its blocks from the end, with extents
and size always fitting together, and the last one the node.

* Where a file is only made shorter and too much is cut off for one change, that part goes into the
  attic: as the contents of a new node, a file with the name of the one it was cut off from.
* A thing in the attic keeps its name, so two of them can have the same name.
* Nothing is in a folder that is in the attic.
* The attic has one folder block from the beginning, so that something can be removed from a volume
  that is full.
* Whoever finds something in the attic when a volume is opened, and may write, goes on with it.

## 6. Owners and rights

*Owner* is the number of a user; 0 is the system. *Mode* has four bits:

| Bit | The right |
|---|---|
| 1 | the owner reads |
| 2 | the owner writes |
| 4 | all others read |
| 8 | all others write |

To read something, or the list of a folder, takes the right to read it and every folder on the way
to it; to see that it is there, the right to read the folders on the way alone. To change a file
takes the right to write to it. To make, remove or rename something takes the right to write to its
folder, and to take it to another folder the right to write to both. Whoever puts a file in the
place of another one also needs the right to write to that one, and the right to read the one he
puts there, which has the rights of the other one from then on. All of them take the right to read
the folders on the way.

Who asks is one of these:

| Who | What the mode says for him |
|---|---|
| the system | nothing: it may do everything |
| the owner | the bits 1 and 2 |
| an administrator, for as long as he has said that he wants to be one | nothing for what is not his. What is his own he can always read, and whether he can write to it is bit 2: whoever protects a file from being changed by mistake wants that from all of his programs |
| everybody else | the bits 4 and 8 |

The mode of something is changed by its owner or by an administrator, whatever the mode says, and
the owner by an administrator alone.

Something new gets the mode of the folder it is made in, and belongs to whoever makes it. What the
system or an administrator makes belongs to the owner of the folder, for they make it for him; only
in the root folder is it theirs, the system's (0) or the administrator's own. What stands in the
place of another file afterwards keeps owner, mode, time of making and the spelling of the name of
that one. What is taken to another folder keeps its owner and its mode.

### 6.1 Where the numbers count

What the numbers of the owners mean is not on the volume. Two computers give the same number to two
people, so the rights count only on the volume that the system runs from, whose users they are of.
On every other one, a stick or a second disk, everything may be read and changed by everybody who
may use the volume at all. Its owners and modes stay as they are, and something new gets those of
its folder.

Nor does the volume know what becomes of a number. A user can be removed, and the number be given to
somebody else later. So DuffOS counts the home folder of a user and everything in it as his own,
whatever number it has, and the folders on the way to it let him through, whatever their modes say:
to it and to what is in it, and to nothing beside it. His Recycle Bin counts as his own in the same
way, and nothing in it is closed to him at all: what was thrown away can be thrown away for good.

What is his own there he can open. So to take something into one of these two that was in neither
takes the right to read it, and if it is a folder everything in it, however deep: without that,
whoever may write to a folder would get at a file in it that is closed to him.

On a computer without accounts there is one user, with the number 1, and all that does not belong
to the system counts as his own: any other number is that of somebody who is gone.

The rights change nothing in where things are, so a version of DuffOS that knows nothing of them
reads and writes a volume that has them, and leaves them as they are. It lets everybody do
everything with it, as far as it is concerned.

## 7. The journal

Everything but the contents of files goes through the journal: a change of any block of the maps,
the node table, a folder block or an extent block is written to the log first, as an **image** of
the whole block, and only later to the place where the block belongs, its **home**.

One change of the volume (a file is written, something is renamed) is one **record** in the log. A
record either counts, with everything in it, or it does not. It counts only if all of it has arrived
on the disk, and that includes the contents of the file it is about: the record has the checksums of
what was written. That is why a writer need not wait for the disk between the contents, the record
and the next record.

### 7.1 Journal header

One block, twice: in the blocks 1 and 2. The one with epoch `e` is written to block `1 + e % 2`.

| Offset | Type | Contents |
|---|---|---|
| 0 | `u32` | sum |
| 4 | 4 bytes | `DJHD` |
| 8 | `u64` | epoch |
| 16 | `u32` | flags |
| 20 | `u32` | zero |
| 24 | `i64` | when the volume was checked last, 0 if never |

The flags are added up; the other bits are zero, and a reader does not look at them. Flag 1:
something on the volume was found to be damaged. It must not be changed until it was repaired.
Whoever finds that empties the log twice, so that both headers say so. Flag 2: a repair is under
way, of which only a part is done. What it writes goes through the log like any other change, so the
volume is no more damaged than it was; but it must not be changed until the repair was done again
from the beginning (section 8.1).

No volume lives long enough for its epoch to come to the end of 64 bits. The driver changes nothing
on one that says that it has.

### 7.2 Record

A record begins at the beginning of a block of the log. Its head fills whole blocks; the images
follow, one block each.

| Offset | Type | Contents |
|---|---|---|
| 0 | `u32` | sum over all blocks of the head; the number for it is that of the first |
| 4 | 4 bytes | `DJRC` |
| 8 | `u64` | epoch |
| 16 | `u32` | sequence: 0 for the first record of an epoch, then 1, 2, ... |
| 20 | `u32` | bytes of the head: `64 + 8 * images + 16 * pieces` |
| 24 | `u32` | images |
| 28 | `u32` | pieces |
| 32 | 32 bytes | zero |
| 64 | `images` times 8 bytes | `u32` home of the image, `u32` CRC-32 of its 4096 bytes |
| then | `pieces` times 16 bytes | `u64` first byte on the volume, `u32` length in bytes, `u32` CRC-32 of these bytes |

* The head has `ceil(bytes / 4096)` blocks, the rest of the last one is zero.
* The CRC-32 of an image is over the block as it stands in the log, with its own sum in it and
  nothing in front.
* The home of an image is a block of the maps, the node table or the data part, and no two images of
  a record have the same one.
* A **piece** is a run of bytes that were written to the data part as contents of a file for this
  record. It is exactly those bytes: a piece can begin and end in the middle of a sector. No two
  pieces of a record have a byte in common.

### 7.3 Opening a volume

1. **The epoch.** Read both headers. If both are right, the one with the higher epoch counts. If one
   of them is damaged it may be the one that counted. A record is only written when the header of
   its epoch is on the disk, so the epoch is that of the header that is right, or the highest of all
   whole record heads in any block of the log, whichever is higher; the flags are those of the
   header that is right. If both are damaged the volume can be opened in the same way, from epoch 0,
   but nothing is known about the flags: take it for a volume with flag 1.
2. **The walk.** Begin at the first block of the log with sequence 0. A head is *whole* if its mark
   and its sum are right, its lengths agree and do not lead out of the log, its homes and pieces lie
   where they may, and the pieces have together no more bytes than the data part. A record *fits* if
   there is a whole head with the expected epoch and sequence. It *counts* if besides all its images
   and all its pieces have their CRC-32. (Two images with the same home, or two pieces with the same
   byte, are the fault of a writer. A reader need not look for them, and takes the later image.)
   After one that counts, the next begins behind its last image, with the next sequence. The first
   that does not count ends the walk, as does the end of the log. What is behind it never happened.
3. Each image of each record that counts replaces the block at its home, in the order of the
   records.

That the first block of the log is cleared when an epoch begins (section 7.5, rule 6) is what makes
this right when a header is damaged. If records of an epoch are at the beginning of the log, no
later epoch has begun, and what they have may be newer than what is at the homes. If one has begun,
the walk ends at once, and what is at the homes counts.

A part that the disk *cannot read* is something else than one that is damaged: it may be there the
next time, and what it has may have been synced. If that is a header, a block of the log or contents
a record has the sum of, the volume can be opened with what could be read, but nothing must be
written to it. (If neither header is whole and one of them cannot be read, the driver does not open
the volume.) A home that cannot be read does not matter if the log has an image of it. Nor does a
block of the log that only the search for the epoch comes across: but it may have a record of the
epoch whose header is damaged, which is at most one more than that of the other header. So a writer
leaves that one out, and empties the log twice before its first record.

4. If there was a record that counts, or a header was damaged, or anything with the mark of a record
   is in the first block of the log, a writer now does what section 7.5 says about emptying the log:
   once, or twice if there is still one header that is damaged afterwards. A reader that must not
   write, or cannot, keeps the images in memory and uses them in place of what is at their homes.
5. If something is in the attic, a writer goes on with it, but not on a volume that needs a check.

### 7.4 A volume that must not be written to

It is opened as above and nothing is written: no home, no header. That is so for unknown bits in the
second word of features, and if a part of the journal cannot be read; and after flag 1 or 2 for
everything but emptying the log, putting back a superblock, and repairing the volume.

### 7.5 What a writer has to do

*On the disk for good* means: a flush of the disk has succeeded after it was written.

1. **A new epoch.** Before the first record of an epoch is written, the header of this epoch must be
   on the disk for good. A writer that has opened a volume must begin a new epoch before its first
   record, even if the log was empty. (Records that were behind one that was lost are still there.
   Under the old epoch they would fit behind the first new record as soon as that has the length of
   the lost one.)
2. **The contents first.** Contents of files are only written to blocks that are free, or behind the
   end of the file in its last block. There, whole sectors are written; the bytes that count already
   are written again as they are, so that it does not matter whether the sector arrives. Contents
   that are changed inside of a file go to free blocks as well, together with what stays as it is in
   these blocks, and the change sets the old ones free.
3. **Then the record**, right behind the last one. It has an image of every block that the change
   alters and a piece for all contents written for it. Pieces may be left out for contents that are
   on the disk for good before the record is written.
4. **A free block may have to wait.** A block that a change has set free is marked as free in the
   map at once, but must not be written to before the next epoch. A record of this epoch may have
   its sum: of contents that were in it, or of the image of the block.
5. **No byte that a piece in the log is about may be changed in place** before the next epoch. This
   is also about contents that are changed by somebody who knows only where the file lies on the
   disk. And if a file was given an end in the middle of a block, nothing may be written behind this
   end, in that block, before the next epoch: a piece may be about what was there, and the bytes
   count again if the record that has cut them off turns out to be missing.
6. **Homes** are written when the log is emptied, never before: (a) flush, if a record is not on the
   disk for good, which is not known of records that were found when the volume was opened (the
   machine may have started again while the disk had power all the time); (b) write the last image
   of each block to its home; (c) flush; (d) write the header of the next epoch, and zeros over the
   first block of the log, in any order; (e) flush. If (b) or (c) fails, begin again, or go on with
   records behind the last one. After (d) was tried and it is not certain that it succeeded, no home
   and no record may be written any more until (d) and (e) have succeeded: the disk may have the new
   header, or the zeros, and the log is empty for either.
7. **If a flush fails, or the writing of a record**, no further change may follow in this epoch. The
   log is emptied first.
8. **What a flush that fails has lost** does not come back with the next one that succeeds. Every
   record written since the last flush that succeeded may be missing then, and a log with a gap
   could not repair the homes if the power went while they are written. So between (a) and (b) of
   rule 6 the log is mended: if there are two such records or more, the first block of the second
   one is overwritten with zeros, and flush; then one record is written in the place of the first of
   them, with its sequence, and flush. It has the last image of every block that any of them had an
   image of, but for blocks that are free by now, and no pieces: the contents may be missing as
   well. (Without the zeros the old second record could follow the new one, if that is as long as
   the old first one.) The records in front of them are not touched, for they may have been synced.
   Contents of files that are lost in this way are lost, and the volume does not show it.
9. A change has at most `J / 4` images and 1024 pieces. The record of rule 8 and those of a repair
   can have more images, and a reader takes records of any size.
10. **The last eight blocks and the last node** are left free by whoever writes files: he says that
    the volume is full, or has as many files as it can have, when there is no more than that. They
    are there for a repair (section 8.1), and for removing something: that can need a block for a
    larger attic. Nothing on the volume says which blocks these are, and a volume that was filled by
    a writer that did not know this rule has none left. That is no damage.

**Sync** is one flush. After it every record written so far is on the disk for good, and so are the
contents. If a flush or the writing of a record has failed in this epoch, sync is emptying the log,
up to and with the header of the next epoch: a record that the disk said it could not write may be
there all the same, and would count until then.

The driver empties the log when it is three quarters full, when 16 MiB of contents have been written
since the last time, when a block is needed and only blocks that have to wait are left, when
something is added behind an end as rule 5 has it, and when the volume is settled or unmounted. A
change with more than 16 MiB of contents, or with too many pieces, has none: there is a flush before
its record.

## 8. What a check looks at

On a volume whose log is empty, or with the images of the log in their places, all of this is true
after every change:

1. All sums and marks are right: both superblocks, which are otherwise the same; the journal header
   that counts, which has neither of the two flags; every block of the maps, with its index and its
   map; every node in use; every folder block and extent block that a node leads to.
2. Each node in use has its own number, kind 1 or 2, none but the four bits of section 6 in its
   mode, and a valid name. The nodes 1 and 2 are in use, are folders, have no name and are their own
   parents.
3. The extents of each node have together `ceil(size / 4096)` blocks, none of them is empty, and
   they lie in the data part. The first 14 are in the node. There are as many extent blocks as the
   others take, and they have the right node, index and number of extents. The size of a folder is a
   multiple of 4096.
4. No block is used twice, and the bits of the block map are 1 for exactly the blocks that are in
   use: by the volume itself, by extents, as extent blocks. The bits behind the last block are 1.
5. Each node in use, but for 1 and 2, stands in exactly one place of a folder, that folder is its
   parent, and the hash there is that of its name. The folder blocks name the folder they belong to.
   No place leads to a node that is free, or to node 1 or 2. The bits of the node map are 1 for
   exactly the nodes in use, node 0, and those behind the last node. No folder has more than
   `N / 510 + 1` blocks, and the attic has one at least.
6. The number of places taken in each folder block is right.
7. From each node the parents lead to node 1, but for node 2 and what is in the attic itself.
8. No two names in a folder are the same (section 5.1), but for the attic.
9. No node that is free by the node map, and that no folder leads to, says under a right sum that it
   is of another kind than 0. A check need not look for this, for all free nodes would have to be
   read, and most of the node table is free. It does not harm: the next use of the node overwrites
   it. (The driver looks at all nodes when it has found something else, and sees those that are in
   one block with a node in use.)

A name of the volume that cannot be one, in a superblock with a right sum, is the fault of whoever
made the volume. A reader shows what there is, and a check says nothing.

### 8.1 Putting a volume in order

A repair goes by the nodes. A node has its name, its folder and the places of its contents under one
sum. What folders and maps say is all in the nodes as well, so folders and maps are made to agree
with the nodes, whatever is wrong with them.

What is there, and what becomes of it:

| Found | Becomes |
|---|---|
| a node whose sum is wrong, and the map or a folder says that it is in use | it is lost, and counted |
| a node that says it is free, and both the map and a folder say that it is in use | the same: the disk has lost a write |
| a node of an unknown kind | free, and counted as lost if the map says that it is in use |
| a list of extents that is damaged at some place, or leads out of the data | it ends there. If that is less than the size says, the size is what is left, and the file is counted as shortened |
| a size that needs fewer blocks than there are | the rest of the blocks is free |
| unknown bits in a mode, a wrong number in a node | right |
| a block that two nodes have | see below |
| a parent that is a free or damaged node | this node is a folder again, with its number, called `folder 17` (the number) and in `/Recovered`. Its owner and mode are those of the child with the lowest number |
| a parent that is a file, no node at all, or in the attic itself | the child is moved to `/Recovered` |
| node 2 as the parent, but no folder block of the attic leads to the node | the same. A removal writes both in one change, so nobody has removed it |
| folders in a circle | the one with the lowest number is moved to `/Recovered`, with the others in it |
| a name that cannot be | `folder 17` or `file 17` |
| two of the same name in a folder | one keeps it: rather one that was not moved, that has a place in the folder with the hash of this name, that has the lower number. The others are called `plan 2.txt`, `plan 3.txt` and so on, in the order of their numbers |
| node 1 or 2 damaged | an empty node with what it has to have: node 1 belongs to the system, with all four rights for everybody |

`/Recovered` is only made when it is needed. If there is a folder of that name in the root folder it
is used, and of several with that name (or `Recovered 2` and so on) a folder keeps it rather than a
file, whether anything is moved there or not. If only a file has the name, the folder is
`/Recovered 2`. A new one belongs to the system, which alone may read and write it (mode 3): there
are things in it of every user, and the folder that was closed to the others is gone. What is in
the attic is removed after the repair, as ever.

**A block that two have** goes to one of them, and a file that does not get it ends in front of it:

1. first to a node that has it as an extent block, or a folder that has it as a folder block, if the
   block says so itself, under a right sum;
2. then to files, one after the other: first those that both the node map and their folder know of,
   then those that one of them knows of, then the others, and last those that are in the attic, for
   they are gone in the end; among these the one that was changed last, then the one with the higher
   generation, then the one with the lower number;
3. never to a folder for which the block does not say so. A folder loses nothing by that.

**Room.** Something that is made again takes a block, or a node: a folder with its first block,
`/Recovered` with its own, one more block of a folder with many names. Free for that are all blocks
and nodes that, after the repair, belong to nobody, whatever the maps say, with those that rule 10
of section 7.5 keeps aside. If they are not enough

1. what is in the attic goes with the repair, and not after it;
2. then files go that are damaged anyway: those that would be shortened, and one that would lose
   nothing never. This is only done if the person has agreed to it, who has been told which files
   these are. Of the files that would make enough room alone the smallest goes; if there is none,
   the largest, and then everything is found out anew. (Without that file, another one may be whole
   that had a block in common with it.) Which one it is depends on nothing but what is on the
   volume, so a repair that was cut off comes to the same files again. The report names them.

If there is still too little room, nothing goes, and there is no repair.

**Nothing is written until all of this is decided.** If the disk cannot read something, or there is
no room for what has to be made again, the volume stays as it is. Only a part of the log that cannot
be read is given up and overwritten with zeros, because what it had cannot be brought back by
waiting. Nor does a superblock hold up the rest: if the disk does not take one of the two any more,
the other one is enough, and the next writer that opens the volume tries again.

**What is written goes through the log.** A repair whose images fit into the log is one record,
which counts or does not. A longer one is several, after a header with flag 2. It can end after any
of them, and the next repair has to come to the same end. That is so if the order is this: first the
nodes of what goes to make room are written as free, before one of their blocks is used again; then
the node of `/Recovered`, before anything is in it; then the files, while the folders and the node
map still say who was known to them, and first of all those that end in front of an extent block of
another file, which may not need it any more when it was written itself; then the folders, each node
before its blocks; then nodes of an unknown kind; the maps last, for they know what was in use.

In the end the log is emptied, with a header without flags and with the time of the check.

What a repair does not do: it does not look for contents whose node is lost, although extent blocks
say whose they are; and it does not notice damage in the contents of files, of which there is no sum
once the log was emptied.

## 9. Making a volume

1. The blocks 0 and `B - 1` are filled with zeros. Flush.
2. The block 3 and those that follow it up to the end of the first MiB of the volume are filled with
   zeros, so that no mark of what was there before is left where programs look for one. The maps are
   written; the first block of the node table with the nodes 1 and 2, and zeros for the others; the
   folder block of the attic, which is the first data block; a journal header with epoch 0 in block
   1 and one with epoch 1 in block 2, both without flags. Flush.
3. The superblock is written to block `B - 1` and block 0. Flush.

The root folder belongs to the user who is named when the volume is made, with all four rights. The
attic belongs to the system, with none. The rest of the volume is left as it is: nothing that is
there counts before it was written, because no sum in it is right with the new volume id.
