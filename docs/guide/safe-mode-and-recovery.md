# Safe mode and Recovery

**Code:** `DuffOS-Apps/recovery/`, `crates/bootui/`, `crates/boot/src/options.rs`, `crates/registry/src/reset.rs`, `kernel/src/boot/choices.rs`, `kernel/src/start/`, `bootmgr/`

Safe mode starts only what is needed to put something right: when the desktop does not come, when you cannot read the
screen, or when an installed program gets in the way. [Recovery](#recovery) is a window in safe mode that repairs things.

## Getting there

* **While DuffOS runs:** open **Settings**, page **Start**, or type `reboot safe` or `reboot recovery` at the prompt. This
  holds for one start (see [The next start](starting.md#the-next-start)).
* **While the computer starts:** hold F8 down, or press it again and again, until a list appears. One short press is often
  too early. On an installed system the space bar works too.
* **Without a keyboard that the firmware knows,** on a stick or disk that an image was written to: write the word `safe`
  into the file `\DUFFOS\OPTIONS.TXT` on its first partition, on another computer. Every start is then in safe mode until
  you take the word out. The word `choices` shows the list at every start.

If two starts in a row do not get to the desktop, the list comes by itself, with *Safe mode* marked.

## The list

| Choice | What it does |
|---|---|
| Start DuffOS | a usual start |
| Safe mode | starts only what is needed |
| Recovery | safe mode with the [Recovery](#recovery) window instead of the icons |
| Settings of the computer | restarts into the setup of the firmware, if the firmware offers that |
| Turn off | turns the computer off |

Up, Down, Home and End choose, Enter starts. Without a key for thirty seconds DuffOS starts by itself. On an installed
system the list has more: see [Starting an installed system](starting.md#choosing-at-the-start).

## What is different in safe mode

| Part | In safe mode |
|---|---|
| Screen | the largest size up to 1024x768, in the colours of a new system. Your own settings stay stored |
| Taskbar | shows *Safe mode* beside the clock |
| Menu | only the programs of the system. You can start installed ones from the File Explorer or the prompt, but they get no new permissions |
| Network, sound, Bluetooth | not started. **A Bluetooth keyboard does nothing**: use one with a cable |
| Printers on a cable, cameras | not there |
| Processors | one |
| Swap | not used |
| Backup | none is made by itself. You can open the program and put files back |
| Keyboard | your layouts and the American one; the Windows key with the space bar changes the layout |
| Battery, brightness, temperature, lid | not there. The power button works |
| Touchpad on I2C | not found: use a mouse |

Disks, USB keyboards and mice, notifications and the log work as always, and on a computer with [users](users.md) you sign in.
The next start is a usual one, unless `OPTIONS.TXT` says `safe`.

## Recovery

Recovery is for a computer that starts, but not as it should. You get there [as to safe mode](#getting-there). Everything
that changes something asks first, says what stays, and with users needs an administrator. A row that is grey says why.

| Row | What it does |
|---|---|
| Go back to DuffOS ... (the version before) | uses the version before again from the next start on. The one that runs stays, and the same way leads back |
| Check the disk | the next start looks through the whole volume and repairs it. If the disk is too full for that, damaged files may be deleted. A notification and `/System/Logs/check.txt` say what was found. The same as `reboot check` |
| Put the settings back | the settings of the computer and your own are as on a new one. The old ones go into a folder `old` beside them |
| Take a program off | removes an installed program |
| Repair the start | writes again what is missing or damaged of what DuffOS starts with: kernels, boot manager, boot record, entry in the firmware |
| Look at the last failure | shows the last report (see [The log](log.md)) |
| Command Prompt | opens the prompt |

*Put the settings back* keeps your files, the installed programs, the language, the keyboard, the time zone, the place of the
backups and the paired Bluetooth devices. All else goes: printers that you added, a network address set by hand, the firewall, and
what you allowed to programs, which ask again.

*Go back* and *Repair the start* work only on a DuffOS that was installed on a disk, not on a medium or an image. After a
repair that makes the boot record new, the list comes at every start for five seconds. Nothing takes that back yet.

*Restart* and *Shut down* are at the lower right. If you close the window, the icons come and the system goes on in safe mode.

### When Recovery cannot help

Recovery needs a volume that can be opened. Otherwise only a window with the Command Prompt comes, and a notice:

| The notice says | What to do |
|---|---|
| The disk with DuffOS cannot be used | start the computer from the medium you installed it from, and choose *Repair* in [*Install DuffOS*](installing.md#the-ways) |
| The disk with DuffOS cannot be read | the disk gives errors. Have the files copied before you install anything on it |
| The disk with DuffOS cannot be opened | the disk is encrypted and both copies of its keys are damaged. Nobody can read the files any more |

* If DuffOS does not start at all, use *Repair* from the medium too. It cannot repair an
  [encrypted DuffOS](encrypted-disk.md).
* If the list of users cannot be read, nobody can sign in, not even to Recovery; see [Users](users.md#limits).
* Recovery does not get around a password.
