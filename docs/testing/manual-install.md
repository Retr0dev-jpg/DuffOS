# Checklist for installing and disks

**Code:** `DuffOS-Apps/setup/`, `DuffOS-Apps/disks/`, `DuffOS-Apps/backup/`, `DuffOS-Apps/update/`, `DuffOS-Apps/recovery/`, `crates/setup/`

What a person tries with disks, other systems and new versions, in a virtual machine first and then on a computer.
The scenarios do all of it in QEMU, with a Windows and a Linux that were made up.

**Nothing of this was ever done to a real disk. Use one that may be lost, or a copy of the machine.** How each thing works
is in [Installing DuffOS](../guide/installing.md), [Sticks and disks](../guide/sticks-and-disks.md) and
[An encrypted disk](../guide/encrypted-disk.md).

Keep `/System/Logs/log.txt` of the new system in any case, and `dmesg` from the medium before the restart.

## Look first, change nothing

- [ ] *Install DuffOS* from the ISO image or the stick: every disk is in the list, with its right name, its size and what is really on
      it. **If one is described wrongly, stop and take a photo.**
- [ ] The second page for each disk: what it offers, and its reason for what it does not. Read one plan to its end, then
      *Cancel*. The other system starts as before.
- [ ] *Disks* shows the same disks, and its reasons for grey buttons are right.

## A whole disk

- [ ] *Use the whole disk*, best on a disk alone in the computer. The last page says whether the firmware took the entry.
- [ ] Without the medium the computer starts DuffOS, also after a minute without its plug. If not: is there a *DuffOS* in the boot
      menu of the firmware, and does the disk start from there?
- [ ] The guide of the first start, given to somebody who has never seen it: which question is not understood? Is their
      town or one with the same time in the list?
- [ ] *Repair the DuffOS that is there*: it starts afterwards, with its files.
- [ ] An installed DuffOS from before 0.7.0: *Repair it and bring DuffOS 0.7.0* keeps its files, and FAT32.
- [ ] A long copy, and the power cut in the middle: the next start takes no longer, and everything else is in order.

## Beside Windows

1. Turn BitLocker off (also *device encryption*), make some gigabytes free with *Shrink Volume*, and *Restart* Windows.
   Do not shut it down.
2. *Install beside what is there*. The plan has to name Windows and the free piece.

- [ ] DuffOS starts first and shows a list for five seconds. Windows starts from it, with everything, without a repair and without
      asking for a key.
- [ ] The clocks of both are right, whichever started first, with and without network, and after a night in which the
      clocks change.
- [ ] After a few restarts of Windows and its next large update DuffOS still comes first. Some firmwares and updates put
      Windows in front.
- [ ] Windows does not offer to format the partition with DuffFS, nor an encrypted one.

## Beside Linux

- [ ] The list of the five seconds has it under its name, and it starts.
- [ ] Its tools find nothing wrong with the partition table.

## An encrypted disk

- [ ] *Encrypt the disk*, with the recovery key on paper. Every key arrives at the question: of a keyboard with a cable, of a laptop,
      behind a hub. Mouse and touchpad work there.
- [ ] How long does it say *Checking...*? Half a second would be right, more than two too much.
- [ ] Three wrong passwords, then the recovery key.
- [ ] The disk in another computer with less memory: it opens, or says how much memory is missing, and the recovery key opens it.
- [ ] A file of some gigabytes, and a start, with and without encryption: how much slower?

## Swap

*Install DuffOS* makes it where there are 5 GB of room or more; the log has `Started swap (...)`.

- [ ] `/samples/faults.app pattern <MiB> 2` in several prompts, together more than the memory. Meanwhile move a window, open the Menu, type
      in Notepad. Can the computer still be used?
- [ ] The line `Stopped swap (...)` at the shutdown says how much went out and came back. Note it with the kind of disk and the
      time it took.

## Disks and images

- [ ] A stick formatted with FAT32 in *Disks*, and one with *New partition table...*: another computer, a camera or a television
      reads and writes them.
- [ ] *Write an image to this disk...* with the ISO image of DuffOS: **a computer starts from that stick**. How long did it take?
- [ ] A stick that says it is larger than it is: making a partition ends with a message about that.
- [ ] *Check...* on a large stick: how long does it take?

## Backup

- [ ] Some gigabytes of photographs and documents onto a stick with FAT32, and onto one with DuffFS: how long do the first backup
      and the second one take? Can you work meanwhile?
- [ ] The stick pulled out in the middle and put back: the next backup goes on, and *Check...* finds nothing damaged.
- [ ] A day later one is made by itself when the stick is plugged in. During a week without it you are told once, not every day.
- [ ] On Linux, a file put together from the pieces in `objects` that its list in `snapshots` names (those with `.gz` unpacked) is the
      same as the original.
- [ ] *Restore everything...* on another computer.

## New versions, catalogue and Recovery

- [ ] A signed update file from a stick: *Programs and Updates* takes it, the new version starts, and a notification says so about ten
      seconds after the desktop. *Go back...* returns to the one before.
- [ ] The same on a slow stick, or on a disk that is repaired at the start: the new version is not given up while the disk works.
- [ ] A [catalogue](../guide/updates.md#with-a-catalogue) on a real web server, with a slow line and one cut in the middle.
- [ ] `reboot recovery`: *Repair the start*. Afterwards the boot menu of the firmware has one *DuffOS*, not two.

An update that is signed with the key of DuffOS can only be made by whoever has it. Others sign with the key of the tests and take a build
for tests: see [Keys](../building/keys.md).

## Secure Boot

Last of all, and only with a key of your own: [Secure Boot](../SECURE-BOOT.md) has the steps, and what to save before.

- [ ] Can the setup of the computer take a certificate beside those that are there (*db*, *Custom*)? Note the model either way.
- [ ] A stick you signed starts with Secure Boot on, and *About* in Settings names the key. The same after an installation,
      with Windows beside it.
- [ ] An image that nobody has signed is refused by the firmware.
