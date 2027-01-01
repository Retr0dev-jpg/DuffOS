# Safe mode

A start in safe mode runs only what is needed to put something right: when the
desktop does not come, when nothing on the screen can be read, or when a
program that was installed gets in the way. There are three ways to it:

* **Hold F8 down while the computer starts**, until a list appears. Pressing
  it again and again does the same; one short press does not, for the firmware
  throws away what was pressed before it looks for a system. The kernel looks
  for the key for an eighth of a second.
* **Ask for it while the system runs**: `reboot safe` at the prompt, or the
  page *Start* of Settings. Both hold for one start, and `reboot choices`
  brings the list without a key held down (see [The next
  start](starting.md#the-next-start)).
* Write the word `safe` into the file `\DUFFOS\OPTIONS.TXT` on the first
  partition of the disk or the stick, on another computer: from then on every
  start is one in safe mode, until the word is taken out. This way does not
  need the keyboard of the firmware. The word `choices` shows the list at
  every start.

The list is in the language of the system, on the text screen of the firmware:

| Choice | What it does |
|---|---|
| Start DuffOS | a start like any other |
| Safe mode | see below |
| Recovery | safe mode, with one window in place of the icons that puts things right: see [Recovery](#recovery) |
| Settings of the computer | the computer starts again and shows the setup of its firmware. The line is only there if the firmware offers that |
| Turn off | turns the computer off |

Up, Down, Home and End choose, Enter starts. Without a key for thirty seconds
DuffOS starts by itself, as it would have without the list.

In safe mode this is different, and everything else is as always:

| Part | In safe mode |
|---|---|
| Screen | the largest size up to 1024x768 |
| Look | the colours and the theme of a new system. What is chosen in Settings, the size of the screen too, stays stored and shows at the next start |
| Processors | one |
| Network | not started: no adapter is touched. The sign in the taskbar is crossed out, and `ipconfig`, `curl` and the others say *The network is not started in safe mode* |
| Sound | not started: no device for it is touched, on a USB cable neither. A program that plays goes on as if it were heard |
| Menu | the programs of the system alone. What was installed can still be started from the File Explorer and at the prompt; what it has no permission for yet it does not get, for nobody is asked |
| Swap | not used |
| USB devices for programs | none is given to a program, so no printer on a cable is in the list, and there is no camera |
| Bluetooth | not started, so a paired keyboard does nothing: one with a cable is needed |
| Backup | none is made by itself. The program can be opened, and puts back what one chooses |
| Keyboard | the layouts that were chosen, and the American one besides, in case the wrong layout is what went wrong: System+Space changes to it where no other was chosen, and otherwise it stands in the list on the page *Keyboard* of Settings. What is changed with the key is not kept |
| Taskbar | the words *Safe mode* beside the clock |
| Tables of the firmware | the programs in them are not run (see [Drivers and services](../internals/drivers.md)). An adapter or a controller that can only interrupt by a line is looked at a hundred times a second instead. The power button works, and does what was chosen for it; nothing else that the firmware reports is listened to, the lid included, and there is no battery, no brightness and no temperature; the processors rest in the simplest way, and the clock ticks on. A touchpad on I2C is not found without them, so a mouse is needed then |

The disks, their check and repair, the keyboards, mice and disks on the USB,
the notifications and the log are what they always are; and on a computer with
[users](users.md) one signs in as always. The start after it is a usual one,
unless the file says `safe`.

This is the list of a start without the boot manager, from an image or a stick.
The boot manager shows the same one with more in it.

# Recovery

For a computer that starts, and not as it should. Recovery is one window, alone on
the screen in place of the icons, in safe mode. Three ways lead to it: the row
*Recovery* in the list that F8 brings, `reboot recovery`, and the page *Start* of
Settings. If the kernel of the version that is used is gone, the boot manager
starts another one for it.

| Row | What it does | Grey when |
|---|---|---|
| Go back to DuffOS 0.6.0 | the version before is used again, for good; the one that runs stays, and the same way leads back | there is none; the system runs from a medium or from an image without the boot manager |
| Check the disk | the next start looks through the whole volume of the system and puts it in order; a notification says what was found, and so does `/System/Logs/check.txt`. `reboot check` is the same | the system runs from memory |
| Put the settings back | the settings of the computer, and of whoever is signed in, are those of a new one. The old files go into a folder `old` beside them. What stays: the programs that were installed, the language, the keyboard, the time zone and what is known of the clock, where the backups are, the devices that are paired by Bluetooth, and what the first start has still to ask | never |
| Take a program off | one that was installed from a package goes, with its icon | none was installed |
| Repair the start | what the computer starts DuffOS with is written again where it is missing, damaged or cannot be read: the kernels, the boot manager, the boot record and the entry in the firmware; also a damaged partition, if no other system has files there. Every good start looks whether that partition is in order: if not, a notice leads here, and no update is taken until it is repaired | the system runs from a medium or from an image without the boot manager |
| Look at the last failure | shows the report of it (see [The log](log.md)) | there is no report |
| Command Prompt | | never |

*Restart* and *Shut down* are at the lower right. A row that is grey says why.
Everything that changes something asks first and says what stays. When the window
is closed the icons come, and the system goes on in safe mode.

**What it cannot do.** It signs in like every other start, and nothing in it gets
around a password; what changes something asks for an administrator. It writes from
the volume of the system, so it needs one that can be opened:

* If the volume cannot be used, there is only a window with the Command Prompt that
  the kernel carries, and a notice: "The disk with DuffOS cannot be used. Start
  the computer from the medium you installed it from, and choose Repair in Install
  DuffOS." If it is the disk that gives an error, the notice is "The disk with DuffOS
  cannot be read" instead, and says to have the files copied before anything is
  installed on it. If the disk is encrypted and both copies of its keys are damaged, it
  is "The disk with DuffOS cannot be opened", and nobody can read the files any more.
* If DuffOS does not start at all, or the files it would write from are damaged
  too, it is the medium as well: *Repair the DuffOS that is there* (see [Installing
  DuffOS](installing.md)). An encrypted DuffOS it does not repair.
* If the list of the users cannot be read, nobody is let in (see
  [Users](users.md)).

After the boot record was made anew the list of the choices is shown for five
seconds at every start, because nobody knows any more whether another system is
there. Nothing takes that back yet.
