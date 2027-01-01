# Starting an installed system

How DuffOS gets onto a disk is in [Installing DuffOS](installing.md).
A newer version comes in one file, and what takes it is below. A newer medium
brings it as well: *Repair* offers that, beside the repair that leaves the version
that is there.

On a disk that DuffOS is installed on, the firmware does not start the kernel
but a small program beside it, the boot manager
(`\EFI\DUFFOS\bootmgr.efi`). It is there for the moment in which a new kernel
does not start: whoever has changed the only one there is has a computer that
does nothing any more.

* **It keeps the version before.** The kernels stand beside each other in
  `\EFI\DUFFOS`, each with its version in its name, and a small file, the boot
  record (`start.txt`), says which one is used and how the last starts went.
* **Each version has its own programs**, libraries, texts and fonts, and they
  change places with it. Those of the version that runs are in `/System/Apps`,
  `/System/Libraries`, `/System/Languages` and `/System/Fonts`, where a file
  `version.txt` says whose they are; those of the other one lie in
  `/System/Versions/<version>`, beside its kernel and its boot manager. The
  kernel moves its own ones into place before it reads anything from there. If
  the power goes in the middle of that, the next start puts it right, whichever
  version it is.
* **A new version has one try.** It counts as good when the desktop has been
  there for ten seconds, or when the computer is shut down in an orderly way
  before that. If it panics, the report is shown and saved as always, the
  computer restarts after ten seconds, and the version before starts again. It
  does the same if nothing has moved on for three minutes, from the first moments of the kernel to a desktop that
  goes on. How long the start takes does not matter, and whoever looks for the password of the disk is not hurried. A kernel that dies without a word, before its first line even, has
  had its try as well: the record says *tried* before the kernel is loaded. One
  that does not find its own programs goes back at once.
* **The user is told.** After a good start a notice says "DuffOS 0.8.0 is used
  from now on", and that the version before can be started with F8; after a
  start that went wrong, "DuffOS 0.8.0 did not get to the desktop. The computer
  went back to DuffOS 0.7.0." The page *About* of Settings names both versions
  afterwards.
* **What nobody needs any more goes** after a good start: the kernels and the
  versions but for the one that is used and the one before it, and one that has
  failed. The boot manager of the new version takes the place of the old one.
  The copy of it with which a disk starts anywhere (`\EFI\BOOT\BOOTX64.EFI`)
  follows one start later, when the new one has shown that it can start this
  computer.
* **Two starts in a row that do not get to the desktop** bring up the list of
  the choices with a sentence that says so, and with *Safe mode* marked.
* **F8 or the space bar**, held or pressed during the first half second, brings
  the list up too. It is that of [safe mode](safe-mode-and-recovery.md) with two rows more:
  *Start the version before*, which `reboot previous` does without the list
  (see [The next start](#the-next-start); to go back for good is in [Programs and
  Updates](updates.md) and in [Recovery](safe-mode-and-recovery.md#recovery)), and *Another system* where the
  firmware has the entry of one, Windows for example. DuffOS then asks the
  firmware to start it next and restarts, so that the other system starts as if
  there were no DuffOS. On a disk that has another system as well the list
  comes at every start, for five seconds.
* It speaks the language that is chosen in Settings, and takes a damaged boot
  record, or a disk that cannot be written, for no reason not to start.

**What there is no way back from.** One can go back to the version before, and
to no other. What belongs to no version stays as the newer one has left it: the
registry, the files in `/Home`, the programs that were installed, and the
certificates. A version that cannot read the volume is not offered, and before
0.7.0 none can read DuffFS, which a new installation has. If somebody has taken the programs of a version
away that has proved itself, it runs with those that are there, and a notice
says so.

**The file a new version comes in** is called `DuffOS-<version>.dsu` and has
all of the version in it, some 30 MB: the kernel, the boot manager, the
programs and their library, the languages and the fonts. [Programs and
Updates](updates.md) takes it in a window, wherever the file came from,
and so does the same program at the Command Prompt:

```
/> /System/Apps/update.app /Home/DuffOS-0.8.0.dsu
DuffOS 0.8.0 of 2027-01-15, signed by Test maker: 57 files, 31.4 MB.
Writing it...
Reading it again...
DuffOS 0.8.0 is ready. It is used from the next start.
```

* **Only who makes DuffOS can sign it.** The
  system knows a maker of updates by a key that is part of it, since version 0.7.0
  (see [Keys of whoever publishes
  DuffOS](../building/keys.md)). What is above is a build for tests. A
  maker of packages whom the user trusts does not count here, and there is no
  way around it.
* It looks at the signature, whether the version is later than the one that
  runs and can be taken by it, whether there is room on the volume and on the
  partition the computer starts from, and at every byte. What is not taken gets
  one sentence, and nothing was changed then.
* The version is written beside the one that runs, and read again. One can go
  on working, and if the power goes, nothing has happened. The next start tries
  it, as above.
* If the kernel of the version before has to go so that the new one has room,
  or if Secure Boot is on and nobody has signed the kernel of the new one for it,
  it says so and does nothing without `-f`; in the window it is said before
  *Install* is pressed.
* On a computer with [users](users.md) it has an administrator asked.
* A system that runs from the ISO image or from the image for a stick is
  replaced with its medium.

`/docs/update.txt` says the same for the user.

**No update between two versions that were published was ever taken**; what there
was came from the build tool, in the scenarios.

# The next start

What a computer does when it starts can be said while DuffOS still runs,
without a key that has to be held down at the right moment. It holds for **one
start**: the one after it is like any other, also if the power goes in between.

| At the prompt | On the page *Start* of Settings | What the next start does |
|---|---|---|
| `reboot` | *As usual* | what every start does. (`reboot` alone leaves standing what was asked for on the page) |
| `reboot safe` | *Safe mode* | it starts in [safe mode](safe-mode-and-recovery.md) |
| `reboot recovery` | *Recovery* | it starts with [Recovery](safe-mode-and-recovery.md#recovery) in place of the icons |
| `reboot check` | *Check the disk* | it looks through the whole volume of the system and puts it in order, and then it is a start like any other. A notification says what was found, and `/System/Logs/check.txt` has it in words |
| `reboot choices` | *Show the choices* | it shows the list that F8 brings, and waits half a minute for a choice |
| `reboot previous` | *The version before*, with its number | it starts the version of DuffOS before this one, once. The one that is used every day stays the same |
| `reboot firmware` | *The settings of the computer* | the computer shows the setup of its firmware before it starts anything |

`reboot` with a word restarts at once. On the page a click, or Enter, asks the
system for it, and **Restart now** does the rest; whoever restarts or shuts
down later gets it then. There is one wish at a time: another one takes its
place, and *As usual* takes it back. If the restart is called off, because a
program has work that is not saved, `reboot` takes its wish back too, and what
was asked for before it holds again.

**What can be asked for** depends on who starts the computer. The page lists
what there is, with the reason below it if this computer cannot do the rest.
(That there is no version before this one it does not say: most computers have
none.) The prompt says why not in one sentence, and restarts nothing.

| Started from | Safe mode, Recovery, the check, the choices | The version before |
|---|---|---|
| a disk DuffOS was installed on, by the boot manager | yes | yes, if there is one: after an update that proved itself |
| a disk or a stick that an image was written to | yes | no |
| a live medium | no: it keeps nothing | no |

The settings of the computer are there wherever its firmware offers them. With
[users](users.md) it takes an administrator to say what the next start does,
because it concerns everybody who uses the computer: the page has one asked,
and at the prompt `admin` does. A plain restart is everybody's.

**Nothing is done that cannot be taken out again.** Whoever starts the computer
takes the wish out before he does it. If the disk does not let him, every start
would be the same from then on, so this one is a usual one, and a notice says
so: "This start is not the one you asked for". Only the boot manager shows the
list of the choices all the same, for there somebody chooses. When a new
version waits for its first start, the wish goes first and the new version
waits for the next usual start. If the boot record is damaged, nothing can be
asked for: the prompt and Recovery say so, and *Repair the start* there comes
first.
