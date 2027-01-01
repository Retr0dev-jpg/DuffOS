# An encrypted disk

**Code:** `crates/crypt/`, `crates/secrets/`, `crates/setup/src/lock.rs`, `kernel/src/disklock.rs`, `kernel/src/disklock/`, `DuffOS-Apps/settings/src/pages/encryption.rs`

DuffOS can encrypt the partition that holds the system and your files. Without the password of the disk or its recovery key
nobody can read them while the computer is switched off.

**Whoever loses both the password and the recovery key has lost the files.** There is no other way in. Keep a
[backup](backup.md), and keep the paper with the recovery key away from the computer, for it opens the disk like the password.

**No real computer has started from an encrypted disk yet**; it was tried only in QEMU, and nobody from outside has checked
it.

## Encrypting a disk

You can only do it when you install DuffOS, and only with DuffFS, not with FAT32.

1. In [*Install DuffOS*](installing.md), tick *Encrypt the disk*, or *Encrypt the new partition* beside another system.
2. Write down the **recovery key**, 40 letters and digits in eight groups. It is shown this once.
3. Type the key on the next page.
4. Type the **password of the disk** twice. Take a long one: whoever has the disk can guess on another computer, where nothing
   makes them wait.

To encrypt a stick, install DuffOS on it. *Disks* cannot make an encrypted volume, and a DuffOS that is already there cannot
be encrypted later.

## Starting the computer

The computer asks for the password at every start, also for safe mode, Recovery and the version before.

* It uses your language and your keyboard layout. Click on the sign in the field for another layout.
* *Use the recovery key* is for when you forgot the password. Blanks and small letters make no difference.
* After three wrong passwords you wait 2 seconds, then 4, 8 and so on up to a minute.
* **A Bluetooth keyboard does not work here.** You need one with a cable, or a built-in one.
* If there is too little free memory to try the password, the panel says so. The recovery key needs only 7 MiB.

## The password of the disk and your own

There is one password for the disk, and everybody who uses the computer has to know it or have somebody else start it.

If the first [user](users.md) has the same password as the disk, they type it once and are signed in. When they change their
own, that of the disk changes with it. After that user is removed, the password still opens the disk until an administrator
changes it.

## Changing the password or the recovery key

Open **Settings**, page **Encryption**: *Change the password...* or *New recovery key...*. Both need an administrator, and the
present password or recovery key. The old one then no longer opens the disk.

If the page says that the change is not complete, keep both the old and the new one, and try again.

**A new password does not reach old copies.** Whoever copied the disk earlier and knows the old password can open that copy, and
with the key in it later copies too. If your password became known, install again and copy your files back.

## An encrypted stick or second disk

It is *locked* when you plug it in, and a notification says so. Press **Open** in the File Explorer or `F5` in Backup, or
type `disks -o <name>` at the prompt, and give its password. It is closed when you eject it or sign out, but not when the screen locks.

## What it protects, and what it does not

Everything on the volume is encrypted: files, names, sizes, folders, registry, logs. Whoever has the disk can still see

* that there is an encrypted DuffOS, how large it is, how many passwords and keys open it, and about how much was ever written,
* the partition that the computer starts from: the kernel, language, keyboard layout and size of the screen,
* where something changed, but not what, if they can copy the disk twice,
* other systems on the same disk, and remains of what was on it before.

It does not protect against this:

| Danger | Why |
|---|---|
| somebody at the running computer | the key is in memory while it runs, also behind a locked screen |
| somebody who changes the disk | they can turn parts of it into rubbish, or put back an older state of a file or of the whole disk, without DuffOS noticing |
| somebody who replaces the kernel | another kernel could write your password down. [Secure Boot with a key of your own](../SECURE-BOOT.md) helps against that, but not against another system on the disk. Be careful if the computer suddenly asks in another way |
| what leaves the disk | a file or backup on a stick is only encrypted if the stick is |

## When something is damaged

The keys are kept in two places. If one is damaged, the other is used and the first is written again. If both are gone, the
files are lost. *Install DuffOS* cannot repair an encrypted DuffOS.

You cannot go to a version before 0.7.0 on an encrypted disk, because it could not open it.

## How it works

| Part | How |
|---|---|
| The volume | AES-256 in XTS mode, in units of 4096 bytes, with a random key that never changes |
| That key | kept in front of the volume and at the end of the partition, wrapped once with the password and once with the recovery key (XChaCha20-Poly1305) |
| The password | goes through Argon2id with 64 MiB of memory if the computer that made it has about 2 GiB or more, 32 MiB from about 1 GiB, 19 MiB or less below |
| [Swap](swap.md) | has its own key, new at every start |
| The report of a panic | is written encrypted, or not at all |

The speed on a real computer was not measured. On one processor of the build machine the cipher does about 200 MB in a second,
less than a good SSD.
