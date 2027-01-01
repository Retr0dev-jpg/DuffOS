# Decisions: users, permissions, keys, encryption and the firewall

**Code:** `crates/guard/`, `crates/permits/`, `crates/secrets/`, `crates/crypt/`, `crates/pack/src/keys.rs`, `crates/net/src/firewall.rs`, `kernel/src/rights.rs`, `kernel/src/rights/`, `kernel/src/users.rs`, `kernel/src/password.rs`, `kernel/src/disklock.rs`

The choices about who may do what, each with its question and what follows from it. How to use it is in
[Users](../guide/users.md), [Permissions of programs](../guide/permissions.md), [An encrypted
disk](../guide/encrypted-disk.md) and [Firewall](../guide/firewall.md).

## Passwords

### Only the system asks for a password

**Question:** How does the user know that no program is listening?

**Choice:** The desktop shows the panel itself and darkens the whole screen, which no program can. Until it is gone,
no key and no click gets to a program.

**What follows:** No program is ever told a password, the installer and Settings included. They say what they want,
and the system asks.

### What was typed is forgotten

**Question:** Where could a password be left in memory?

**Choice:** Nowhere: the queue of the keys forgets each key as soon as it was taken out. A scenario looks through the
whole memory for the password.

**What follows:** Code that handles keys must not keep copies.

### Who types wrongly waits

**Question:** What happens after wrong passwords?

**Choice:** Three are free, then each takes longer, up to a minute. Closing an account would be a way to lock somebody
else out.

**What follows:** Nobody is ever locked out for good.

## Users and administrators

### No users until somebody wants them

**Question:** Does a new computer need an account?

**Choice:** No. Most computers at home have one person at them, who should not have to think of a password first.

**What follows:** Without users the rules ask for nothing, and no file is moved.

### `/Home` is always one's own

**Question:** How do programs find the folder of the user?

**Choice:** The kernel turns `/Home` into the folder of whoever is signed in, at the one place where paths come from
programs.

**What follows:** Programs need to know nothing about users.

### An administrator says yes, and has no other rights

**Question:** What is different about an administrator?

**Choice:** Only that the password of this user can say yes. A program of the system tries first, and asks if an
administrator is what is missing.

**What follows:** The rules stand in one place, and no program runs with more rights from its start.

### A yes holds until the program ends

**Question:** How long does the yes of an administrator last?

**Choice:** As long as the window, which everybody can see. But a change to the users stays when the window is closed,
so somebody who is no administrator gets leave for each one.

**What follows:** Close such a window when you are done.

### Programs that open strangers' files never ask

**Question:** May Notepad change a file of the system?

**Choice:** No. Notepad, Archive and Pictures do not ask for an administrator, because a mistake in reading a file
would then have those rights too.

**What follows:** To change such a file, change a copy and move it with the File Explorer.

### Signing out closes what was opened

**Question:** What about a stick that Anna has unlocked?

**Choice:** It is locked again when she signs out.

**What follows:** Bruno, who signs in next, needs its password.

## Files and their owners

### Two questions, one library

**Question:** Where is it decided whether a file may be touched?

**Choice:** The crate `guard` says whether this program may go there, and the file system whether this user may. Both
have to say yes, and the kernel first finds out what a name really leads to.

**What follows:** No call can forget to ask. New rules go into the library, with a test.

### Rights are four yes or no

**Question:** How fine are the rights of a file?

**Choice:** Reading and changing, for the owner and for all others. There are no groups and no right to run, and so
the command is `rights` and not `chmod`.

**What follows:** What needs groups cannot be said.

### No owner is made up

**Question:** Whose are the files on FAT32 or on a stick?

**Choice:** Nobody's. FAT32 has no place for an owner, and on a stick user number 2 is somebody else on every
computer.

**What follows:** Whoever has the stick can read it, whatever its format, if it is not encrypted.

## Permissions of programs

### The system asks, not the program

**Question:** Who puts the question whether a program may do something?

**Choice:** The system, where no program can paint, with the file and the maker beside the name. It asks at the moment
the program needs it; for a package, all at once before it is installed.

**What follows:** The program only waits for the answer.

### A no is remembered

**Question:** Is a program that was refused asked about again?

**Choice:** No, a no is kept like a yes. Otherwise the program that asks most often would get everything in the end.

**What follows:** The user changes his mind in Settings.

### Who a program is, its maker or its bytes say

**Question:** To whom does an answer belong?

**Choice:** To the key and the id, if a signed package brought the program, and otherwise to exactly that file. The
name is only what a program calls itself.

**What follows:** An unsigned program that changes is asked about again.

### Nobody lends more than he has

**Question:** Can a program have another one do what it may not?

**Choice:** No. Whoever is started may not do more than who started him, or a program without the network would have
`curl` fetch for it.

**What follows:** A helper may be refused something that it could do by itself.

### To point at a file is to give it

**Question:** Does a program need a permission for the file the user opens with it?

**Choice:** No: dropping or choosing a file is the yes, for that file and until the program ends. The panel for
choosing belongs to the system, because a program could show one file and take another.

**What follows:** Most programs need no permission for files at all.

## Signatures and keys

### A signature may be missing, but not wrong

**Question:** Can an unsigned package be installed?

**Choice:** Yes, and the user is told, for everybody may write programs without asking. A wrong signature says that
something was changed, and the package is refused whoever else has signed it.

**What follows:** A signature says who made a program, and not that it is good.

### The first maker stays the maker

**Question:** Who may replace an installed program?

**Choice:** Only the one key that was recorded with it. Anybody can add a signature to a package, so the others in it
do not count.

**What follows:** A maker who loses the key cannot update those programs any more.

### Only built-in keys replace the system

**Question:** Can a user trust somebody else's DuffOS?

**Choice:** Not for updates: these need a key that came with the system. Trust in a maker holds for packages only.

**What follows:** There is one key now, and the spare is still to come. An update can take a key out of use; see
[Keys](../building/keys.md).

### The CI has no key

**Question:** Who signs a release?

**Choice:** Its owner, at home. The CI builds what is published and signs nothing, because whoever can change a
workflow could read a key there.

**What follows:** A release always has one step by hand.

### Secure Boot belongs to the owner of the computer

**Question:** Is DuffOS signed for Secure Boot?

**Choice:** No, and it says so. Who wants Secure Boot makes a key of their own.

**What follows:** Then nobody else's DuffOS starts there either, and updates have to be built at home; see [Secure
Boot](../SECURE-BOOT.md).

## The encrypted disk

### The volume and not each file

**Question:** What is encrypted?

**Choice:** The whole volume, so names, sizes and the journal are hidden as well and no file can be forgotten.

**What follows:** The EFI partition stays readable, and nothing about a user may be written there.

### Decided when the volume is made

**Question:** Can a disk in use be encrypted later?

**Choice:** No. It would take long, and a power cut must do no harm in all that time.

**What follows:** Whoever wants it installs anew and takes the files along.

### It hides and does not vouch

**Question:** Does encryption notice that somebody changed the disk?

**Choice:** No. Sums would need room, a second write each time and a place that a power cut cannot tear.

**What follows:** This is said wherever the encryption is offered.

### The password opens the key

**Question:** What does the password of the disk do?

**Choice:** It opens a random key, which encrypts the volume. So it can be changed in a moment, and there can be a
recovery key too.

**What follows:** An older copy of the disk still opens with the older password.

### The recovery key is typed back

**Question:** How is it made sure that somebody has it?

**Choice:** It has to be typed before anything is written.

**What follows:** What nobody wrote down is noticed then, and not on the day it is needed.

### A guess at the disk is expensive

**Question:** What stops somebody who has the disk and guesses elsewhere?

**Choice:** Only the work for each guess, so it is made larger than for the password of a user.

**What follows:** Unlocking takes a noticeable moment, and a long password matters.

### Disk and user are checked one after the other

**Question:** Does the password of the disk sign somebody in?

**Choice:** Only if it is also the password of that user. That somebody can open the disk is no reason to open an
account.

**What follows:** With two different passwords both are asked for.

## The firewall

### It asks on the way out

**Question:** Should a program reach any server it likes?

**Choice:** No, this was asked for: programs are not to be let out blindly. Whoever is asked too often says yes to
everything, so a program can name its servers beforehand, one yes can hold for all of the Internet, and after three
times no the questions end.

**What follows:** Programs of the system are not asked about, but can be blocked.

### It judges the name first

**Question:** When is the question put?

**Choice:** Before the name server hears the name. A question for `the-password-is-1234.example.com` would already
tell somebody the password.

**What follows:** Names are judged in the system calls, and not at the cable.

### The Internet is not the home

**Question:** Does "all of the Internet" contain the router?

**Choice:** No. A program that shows web pages has no business with the devices at home.

**What follows:** Those are asked about separately.

### Taking back works at once

**Question:** When does a changed rule count?

**Choice:** Immediately, and open connections end.

**What follows:** All that is open is judged again at every change.

### A network is public until somebody says otherwise

**Question:** When is the user asked whether a network is at home?

**Choice:** When it matters, and not when the cable is plugged in.

**What follows:** Whoever has opened nothing is never asked, and nobody can reach the computer.

### A blocked listener is not told

**Question:** Does a program learn that nobody can reach it?

**Choice:** No. It could only ask the user to switch the firewall off.

**What follows:** The page *Firewall* shows what was kept out. The log names no server, because every program can read
it.
