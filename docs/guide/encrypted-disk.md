# An encrypted disk

*Install DuffOS* can encrypt the partition that DuffOS and the files of its users are
on: a mark in the box *Encrypt the disk* on the page that says what will happen, or in
*Encrypt the new partition* where other systems stay on the disk. **It is done then or
not at all.** A DuffOS that is there already is not encrypted later, and nothing else
makes an encrypted volume, neither *Disks* nor the prompt. A stick is encrypted in the
same way: by installing DuffOS on it.

Before anything is written the program shows a **recovery key**, 40 letters and
digits in eight groups, and wants it typed on the next page, so that it is certain
that it was written down. It is shown this once. Then the system asks for the
**password of the disk**, twice, in its own panel, where no program hears what is
typed. Any password will do but an empty one; the panel says of a short one that it
is easy to guess.

**Whoever loses both has lost the files.** Without the password and without the recovery
key nobody can read them any more: no administrator, no installation medium, nobody
who has made DuffOS. There is no other way in. The paper with the recovery key opens
the disk like the password does, so it does not belong beside the computer.

**At every start** the computer asks before it reads anything of the system or of
the files, in the language and with the layout of the keyboard that were chosen
last. The sign in the field shows the layout, and a click on it goes to the next
one, for a password that was chosen with another. *Use the recovery key* is for the
day on which the password is forgotten; blanks and small letters make no difference
there, and a letter that is mistyped is said to be one. *Restart* and *Shut down*
are there too, and neither counts as a start that has failed. Three wrong passwords
cost nothing; from the fourth on there is a wait, of 2 seconds, then 4, 8 and so on up
to a minute, and a restart begins the count anew. **A keyboard by Bluetooth does not work
here**, for what it is paired with lies on the disk that is still closed. Safe mode,
Recovery and the version before ask in the same way.

**The password of the disk and that of a user are two.** The one of the disk is that of
the first user as far as the system is concerned: if he has taken the same for both, he
types it once, and whoever has opened the disk with it is signed in. If he
changes his own, that of the disk goes with it as long as both were the same. When he
is removed, his password still opens the disk, until an administrator gives it another.
There is one password for the disk, and all who use the computer have to know it, or
somebody has to start it for them.

**The page *Encryption* of Settings** says whether the disk is encrypted, and has
*Change the password...* and *New recovery key...*. Both take an administrator, and the
present password or the recovery key. What was there before opens the disk no more. A
new recovery key is shown first and asked back, as the first one was. If the disk fails
while that is written, the page says that the change is not complete, and that both, the
old one and the new one, have to be kept: at every moment one of the two opens it.

**A stick or another disk with such a volume** is *locked* when it is plugged in,
and a notification says so. **Open** in the File Explorer, `F5` in Backup or
`disks -o` at the prompt has the system ask for its password. It is closed when it
is ejected and when somebody signs out. (If it does not take what is still to be
written to it, it cannot be closed: then a notification tells whoever signs in next
that it is still open.) A [backup](backup.md) on it is as closed as the stick is.

**What is encrypted, and how.** The whole volume, from its first byte to its last:
the contents of the files, their names, their sizes, the folders, the journal, the
registry, the logs. The cipher is AES-256 in the mode XTS, in pieces of 4096 bytes.
Its key is made of random numbers when the volume is made and never changes; it is
kept in front of the volume and once more at the end of the partition, wrapped once
with the password and once with the recovery key (XChaCha20-Poly1305). What unwraps
it is made of the password with Argon2id, which takes much memory on purpose, so
that guessing is dear: 64 MiB, three times over, where the computer in which the
password was made has 2 GiB or more, 32 MiB from 1 GiB on, and 19 MiB or less below
that. A computer that opens the disk needs as much of it free. If it has not, it
says so, and the recovery key opens the disk there, for that takes 7 MiB everywhere;
it is random, so nobody guesses it. [Swap](swap.md) has a key of its own that is
forgotten with every start, and the report of a panic is written to the disk
encrypted, or not at all.

**What can be read all the same**, by whoever has the computer or its disk in his hands
while it is switched off:

* that there is an encrypted DuffOS, how large it is, how many passwords and recovery
  keys open it, and on a disk that was new, which places of it were ever written to. That
  says about how many files there have been at most at one time: DuffFS keeps what it knows
  of them in a row, at a place that follows from the size of the volume;
* everything on the small partition that the computer starts from (EFI partition): the
  kernel, the boot manager and its record of the versions, the language, the layout of
  the keyboard, the size of the screen and how many processors are used;
* where something was changed between two looks, by somebody who can copy the disk
  twice, though not what: the same text at the same place is encrypted to the same
  bytes;
* what other systems have on the same disk, and what was on it before: the
  place is not overwritten, so parts of that are found until DuffOS needs the room.

Not the files, not their names, not who uses the computer, and not which programs are
installed.

**What it does not do.**

* **It protects a computer that is switched off.** While it runs the key is in the
  memory, also behind a locked screen.
* **It does not notice a change.** The cipher hides what is written and has no sum
  over it. Somebody who can write to the disk cannot choose what a file says then,
  but he can turn a piece of 4096 bytes or a part of it into rubbish, or put back
  what was at the same place before. DuffFS notices rubbish in its own structures, which
  have checksums, and not in the contents of a file. **What was put back it takes for
  right**, for an old piece has a checksum that fits. So somebody who has copied the disk
  earlier can give a file, or the whole disk, the state it had then.
* **It does not check who asks for the password.** Somebody who has had the computer
  in his hands can put a kernel on the EFI partition that writes the password down.
  [Secure Boot with a key of one's own](../SECURE-BOOT.md) is against another
  kernel, and not against another system that he has put onto the disk: if the
  computer asks in another way than ever, or the files are not there, somebody was
  at it.
* **A new password does not reach old copies.** The key of the volume stays the
  same. Whoever has copied the disk earlier and knows the password it had then opens
  that copy, and with the key in it a later copy too. If a password has become
  known, the way is to install once more and to copy the files back.
* **What leaves the disk is as readable as the place it goes to**: a file on a stick, a
  backup, and what is copied from an encrypted stick to a disk that is not.
* **A short password can be guessed.** Whoever has the disk guesses on computers of
  his own, where nothing makes him wait.

If one of the two places with the wrapped key is damaged or cannot be read, the
other one is used and the first is written anew. If both are gone, the files are
lost, whatever one knows; so an encrypted disk needs a [backup](backup.md) more than
another one does. An update to a version before 0.7.0 is refused on such a disk,
because that could not open it.

All of this was tried in QEMU, and nobody from outside has looked for a way around
it. **No real computer has started from an encrypted disk**, and how long the
question takes there, and how much slower a fast disk becomes, was not measured: the
cipher does about 200 MB in a second on one processor of the build machine, which is
less than a good SSD can.
