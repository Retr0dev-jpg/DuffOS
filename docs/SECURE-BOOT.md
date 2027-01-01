# Secure Boot with a key of your own

**Code:** `xtask/src/secure_boot.rs`, `xtask/src/secure_boot/`, `tests/secure-boot/`

A computer with Secure Boot starts only programs that are signed with a key it knows. As
it comes from the shop it knows keys of Microsoft and of its maker. **DuffOS has no
signature of either of them.** Nobody but you can say that your computer is to trust it.

So there are two ways:

* Switch Secure Boot off in the setup of the firmware. DuffOS then starts as it is, and so
  does everything else.
* Keep it on, sign DuffOS with a key that you have made, and tell the firmware to trust
  that key. This document says how. It takes a visit to the setup of the firmware, a
  computer with OpenSSL, and the source of DuffOS, because the system is signed while it is
  built.

Both ways of telling the firmware were gone through by hand in QEMU, in the setup of OVMF
(version 2024.02), up to a DuffOS that started with Secure Boot on. Neither has been tried on
the board of a real computer, where the menus have other names, nor with a real Windows
beside DuffOS. Read [What can go wrong](#what-can-go-wrong) before you begin.

## What it protects, and what it does not

The firmware checks the kernel and the boot manager of DuffOS before it starts them. If
somebody has changed one of them on the disk, or has put something else in its place, the
computer refuses to start it.

It ends there. DuffOS does not check what it reads afterwards: the programs in
`/System/Apps`, the settings, your files, the boot record and the options of the start
(`\DUFFOS\OPTIONS.TXT`). Whoever can write to the disk can change those, with Secure Boot
or without. The signature also says nothing about whether DuffOS is without faults; it says
that this is the DuffOS you have built.

**With an encrypted disk** the two go together. The encryption keeps others from reading
the files while the computer is off, and from choosing what a changed one says ("An
encrypted disk" in the README). But the kernel that asks for the password lies on the EFI
partition, which is not encrypted: without Secure Boot somebody who has had the computer
in his hands can have put one there that writes the password down. With it, and with a key
that only you have, the firmware refuses such a kernel. What it does not notice: another
disk or another partition with a DuffOS that is not encrypted, or with another system that
the firmware trusts, which then asks for a password and looks like yours. Signed is the
kernel, and not what it finds. So if the computer asks in another way than ever, or your
files are not there, do not type the password again anywhere, and take it for known. The
boot record, the language and the layout of the keyboard can be changed by anybody as
well; they say nothing about you and open nothing.

And it is worth as much as your key is kept secret. Whoever has it can sign a program that
your computer trusts.

## 1. Make a key

OpenSSL makes the key and its certificate at once. It is part of Linux and macOS; on
Windows, Git for Windows brings it along (open *Git Bash*).

```
openssl req -x509 -newkey rsa:2048 -sha256 -days 7300 \
    -subj "/CN=Anna's key for Secure Boot" -keyout secure-boot.key -out secure-boot.crt
```

* `secure-boot.key` is the secret half. OpenSSL asks for a passphrase and keeps the key
  behind it. Put the file where nobody else reads it, not into the folder of the source:
  the build refuses a key that lies in a folder kept by Git.
* `secure-boot.crt` is the certificate, which anybody may see. It has the name you give it
  behind `CN=`, and the firmware and DuffOS show that name. Choose one by which you know it
  again in a list in ten years.

It has to be RSA with 2048 bits: some firmware knows nothing else. The date on which the
certificate ends does not matter to most firmware, and twenty years are long enough for the
rest.

Git Bash on Windows takes the name for a path, because it begins with a stroke. There, put
`MSYS_NO_PATHCONV=1` and a space in front of the command.

## 2. Build DuffOS signed

`cargo xtask` signs the kernel and the boot manager if it is told the key and the
certificate. OpenSSL asks for the passphrase and passes the key on, so that it is never on
the disk without it:

```
openssl pkey -in secure-boot.key | cargo xtask iso --sign-key - --sign-cert secure-boot.crt
```

This works with `build`, `image`, `iso`, `run`, `vmware`, `update-file` and `dist`. A key
without a passphrase can be named directly (`--sign-key secure-boot.key`), and the
environment variables `DUFFOS_SECURE_BOOT_KEY` and `DUFFOS_SECURE_BOOT_CERT` take the place
of the two options. The build says whose key it has used and the SHA-256 of the certificate:

```
Signed the kernel and the boot manager with the key of "Anna's key for Secure Boot"
SHA-256 of its certificate: 5b0c…
```

`openssl x509 -in secure-boot.crt -noout -fingerprint -sha256` shows the same number. Many
setups of firmware show it as well, or its beginning.

The certificate lies on the medium as `\EFI\DUFFOS\duffos.cer`, in the form that a firmware
reads (DER, not PEM). To put it on any other stick with FAT32:

```
openssl x509 -in secure-boot.crt -outform DER -out duffos.cer
```

## 3. Tell the firmware

Four lists in the firmware decide what starts:

| List | What is in it |
|---|---|
| **PK**, platform key | one certificate: whoever has the key to it owns the computer and may change KEK |
| **KEK**, key exchange keys | who may change the two lists below; Microsoft is in it, for Windows Update |
| **db** | what starts: certificates, and sums of single programs |
| **dbx** | what never starts, whoever has signed it |

Only **db** decides whether DuffOS starts. The first way changes nothing else and is the
one to try first.

Before either of them: if Windows is on the computer and its disk is encrypted, have the
recovery key of BitLocker at hand
([account.microsoft.com/devices/recoverykey](https://account.microsoft.com/devices/recoverykey)).
Windows notices that the lists have changed and may ask for it once. DuffOS does not: the
password of its disk is not bound to the firmware, so a disk that DuffOS has encrypted
opens as before, whatever the lists say.

### Way 1: add your certificate to db

Everything that starts now goes on starting.

1. Put the stick with DuffOS, or one with `duffos.cer`, into the computer. Restart it and
   open the setup of the firmware (often Del, F2, F10 or F12 while it starts; in Windows:
   *Settings, System, Recovery, Advanced startup*, then *UEFI Firmware Settings*). From a
   DuffOS that runs: `reboot firmware` at the prompt; while an installed one starts: hold F8,
   then *Settings of the computer*.
2. Look for *Secure Boot*, often under *Security* or *Boot*. If its lists are closed, set
   *Secure Boot Mode* from *Standard* to *Custom* (also *OS Type: Other OS*, *Expert Key
   Management*). If it asks whether to delete all keys: **no**.
3. Open *Key Management*, there *Authorized Signatures* or *db*, and choose *Append* or
   *Add*, not *Set* or *Replace*, which take everything else out.
4. Choose the disk or stick, then `EFI`, `DUFFOS`, `duffos.cer`. If the setup asks what kind
   of file it is: *Public Key Certificate*. If it asks for a GUID of the owner, any will do;
   leave it as it is.
5. Save, leave the setup, and see that *Secure Boot* is on.

In the setup of OVMF, the firmware of QEMU, the way is: *Device Manager*, *Secure Boot
Configuration*, *Secure Boot Mode: Custom Mode*, *Custom Secure Boot Options*, *DB Options*,
*Enroll Signature*, *Enroll Signature Using File*, the disk, the folders `EFI` and `DUFFOS`,
the file, then *Commit Changes and Exit*, and *Reset* on the first page.

### Way 2: make the computer your own

If the setup can only replace whole lists, or if you want to be the only one who changes
them, put the computer into **setup mode** and give it a new PK, KEK and db. Setup mode means
that the PK is gone; until there is a new one, anybody can put keys in and everything
starts. The setup calls it *Reset to Setup Mode*, *Clear Secure Boot Keys* or *Delete PK*.

**Keep the certificates of Microsoft.** Without them Windows does not start any more, nor the
common Linux systems, nor the programs in the memory of many graphics cards and network
adapters. A computer whose graphics card is refused shows no picture, not even that of its
setup. Before you delete anything, see that the setup has *Restore Factory Keys*, and save
the lists to a stick if it can (*Save all Secure Boot variables*).

1. Delete the PK, or choose the entry for setup mode. Restart, and open the setup again.
2. **db**: add your `duffos.cer`, and see that the certificates of Microsoft are there. If
   the list is empty, *Restore Factory Keys* for this list alone brings them back; so do the
   files *Microsoft Windows Production PCA 2011*, *Windows UEFI CA 2023*, *Microsoft
   Corporation UEFI CA 2011* and *Microsoft UEFI CA 2023*, which Microsoft publishes for the
   makers of computers. Leave **dbx** as it is.
3. **KEK**: add your certificate beside the one of Microsoft (*Microsoft Corporation KEK CA
   2011*, *KEK 2K CA 2023*). With Microsoft's there, Windows goes on putting programs that
   are known to be dangerous on dbx.
4. **PK**: your certificate, and last of all, because with it setup mode ends.
5. Save, and see that *Secure Boot* is on and the mode is *User*.

One certificate for all three is enough for a computer of your own. In OVMF the three are
under *DB Options*, *KEK Options* and *PK Options*, in this order.

### Then

Give the setup of the firmware a password. Without one, anybody at the keyboard can switch
Secure Boot off again.

Start DuffOS. The first lines on the screen, and the log, say how it stands:

```
[ INFO ] Secure Boot is on; the signature of this kernel was accepted
```

The page *About* of Settings says it as well. If the firmware refuses the start instead, it
says so in words of its own (*Security Violation*, *Access Denied*, *Invalid signature
detected*) or goes on to the next system without a word: then the certificate is not in db,
or this DuffOS is signed with another key. A DuffOS that is refused cannot say anything
itself.

## A DuffOS on the disk

The program *Install DuffOS* copies the kernel and the boot manager of the medium that runs,
with their signatures, and puts the certificate beside them. Its plan says how Secure Boot
stands and whether what it installs is signed.

**An update has to be signed with the same key.** The firmware is asked about every kernel,
also when the boot manager starts it. If a new version is not signed or signed with another
key, the computer goes back to the version before by itself and says so. DuffOS cannot read
which keys the firmware knows, but it compares: before a version is taken that nobody has
signed for Secure Boot, *Programs and Updates* says that the computer will most likely refuse
it, and of one that is signed with another key than the version that runs, that it may. At the
prompt `update.app <file>` takes one that nobody has signed only with `-f`. A new boot manager
is put in the place of the old one only if it has the signature of the kernel that runs.

The certificate comes with the boot manager: after the first good start of an update,
`\EFI\DUFFOS\duffos.cer` on the disk is the one that this update is signed with. If you
make a new key, add its certificate to db before you update, from the medium you have built
or as section 2 says, and take the old one out when no version on the disk needs it any
more.

So a DuffOS that starts with your key takes its updates from you: the files of a release are
signed with another key or, today, with none, and their kernel would be refused. An update
of your own is `cargo xtask update-file` with the two options above. It also needs the other
kind of signature, by which DuffOS itself knows who may update it and which has nothing to
do with the firmware: "Keys of whoever publishes DuffOS" in the README says how that key is
made and where the source has to name it.

**Repairing the start keeps to the key as well.** *Repair the start* in Recovery writes the
kernels and the boot manager anew from the disk, with their signatures. With Secure Boot on
it refuses files that are signed with another key than those the computer has started, and
says so, because the firmware would refuse them.

## Getting back

* **To what was before**: *Restore Factory Keys* (*Install Default Secure Boot Keys*, *Reset
  to Standard Mode*) in the setup of the firmware. It puts the lists of the maker back.
  Your certificate is gone then, and a DuffOS on the disk is refused until you switch
  Secure Boot off or add it again.
* **Only your certificate**: *Delete Signature* in db, where it stands under the name you
  gave it or under its GUID.
* **If you have lost the key**: nothing breaks. What is signed goes on starting. Make a new
  key for the next build.
* **If somebody else has it**: take the certificate out of db at once, or put it on dbx.

## What can go wrong

* **No picture after way 2.** The graphics card has a program that is signed by Microsoft,
  and Microsoft is not in db. Take the card out or use the picture of the processor, and
  restore the keys of the maker; or clear the settings of the board (the jumper *CLR_CMOS*,
  or its battery). A laptop may have no such way back: use way 1 there, or none.
* **Windows asks for a recovery key.** See above. It asks once.
* **The setup does not find the file.** It reads FAT32 only, and some ask for a name that
  ends in `.cer`, `.crt` or `.der`. Try a stick with nothing but `duffos.cer` in its root.
* **The setup has no such lists.** Some makers leave them out. Then Secure Boot off is the
  only way for DuffOS.
* **Another system on the disk does not start.** Its certificate is missing in db. *Restore
  Factory Keys* brings those of Microsoft back.

## Why not shim

Linux systems have a small program, *shim*, that Microsoft has signed. It starts the rest if
that is signed with a key in a list of its own (MOK, *machine owner key*), so nobody needs to
visit the setup. DuffOS does not use it. Its boot manager has the firmware load the kernel,
and the firmware asks db, not the list of shim. A shim for DuffOS would have to be
examined and signed by Microsoft first. A certificate that you have put into MOK for a Linux
system is therefore of no use here.

## The keys in the source

`tests/secure-boot` has two keys with certificates, *DuffOS TEST KEY, everybody has it* and
*Another TEST KEY, everybody has it*. The scenarios in QEMU use them. The secret halves are
public, so `cargo xtask` refuses to sign an image with them. Never put one of these
certificates into the firmware of a real computer: anybody could sign a program for it.
