# Starting an installed system

**Code:** `bootmgr/`, `crates/boot/`, `crates/bootui/`, `kernel/src/proof.rs`, `kernel/src/versions.rs`, `kernel/src/next_start.rs`, `DuffOS-Apps/settings/src/pages/start.rs`

On a disk that DuffOS was [installed](installing.md) on, a small program, the boot manager, starts DuffOS. It keeps the
version before, tries a new one, and goes back by itself if the new one does not start. It also lets you choose what to start.

## Choosing at the start

Hold F8 or the space bar down during the first half second. The list has the choices of
[safe mode](safe-mode-and-recovery.md#the-list) and two more:

| Choice | What it does |
|---|---|
| Start the version before | starts it once |
| Another system | starts Windows or another system that the firmware knows |

The list also comes by itself:

* for five seconds at every start, if there is another system on the disk,
* with *Safe mode* marked, if two starts in a row did not get to the desktop,
* if the boot record is damaged or the version that is used cannot be started.

If you choose nothing, the computer goes on by itself.

## The next start

You can say while DuffOS runs what the next start does, without holding a key. It holds for **one start**.

| At the prompt | Settings, page *Start* | What the next start does |
|---|---|---|
| `reboot` | *As usual* | a usual start (`reboot` alone keeps what you chose on the page) |
| `reboot safe` | *Safe mode* | starts in [safe mode](safe-mode-and-recovery.md) |
| `reboot recovery` | *Recovery* | starts with [Recovery](safe-mode-and-recovery.md#recovery) |
| `reboot check` | *Check the disk* | checks and repairs the whole volume, then starts as usual. The report is `/System/Logs/check.txt` |
| `reboot choices` | *Show the choices* | shows the list and waits half a minute |
| `reboot previous` | *The version before* | starts the version before, once |
| `reboot firmware` | *The settings of the computer* | shows the setup of the firmware |

`reboot` with a word restarts at once. On the page, choose a line and press **Restart now**, or restart later. A new choice
replaces the old one, and *As usual* takes it back. If you call the restart off because a program has work that is not
saved, the wish of `reboot` is taken back too.

With [users](users.md) this needs an administrator: the page asks for one, and at the prompt you type `admin` first. A plain
restart needs none.

What you can choose depends on how the computer was started:

| Started from | Safe mode, Recovery, check, list | The version before |
|---|---|---|
| a disk DuffOS was installed on | yes | yes, after an update that worked |
| a disk or a stick that an image was written to | yes | no |
| a live medium | no | no |

The setup of the firmware is there if the firmware offers it. If two starts ended while DuffOS talked to the firmware, DuffOS
leaves it alone; *Try the firmware again* on the page changes that.

* If the disk cannot be written during the start, you get a usual start and the notice "This start is not the one you asked
  for".
* If the boot record is damaged, nothing can be chosen. Use *Repair the start* in Recovery first.
* If a new version waits for its first start, your choice goes first, and the new version is tried at the next usual start.

## What happens with a new version

You install a new version with [Programs and Updates](updates.md). It is written beside the one that runs.

1. **The next start tries it, once.** It counts as good when the desktop has been there for ten seconds, or when you shut
   the computer down properly before that.
2. **If it works,** a notice says "DuffOS 0.8.0 is used from now on". Versions older than the one before are deleted.
3. **If it does not,** the computer restarts with the version before, and a notice says "DuffOS 0.8.0 did not get to the
   desktop". This happens after a panic (the report shows for ten seconds), after a kernel that dies without a word, and if
   nothing has moved on for three minutes. A slow start does not count, nor does the time you take to type the password of
   the disk.

**You can go back to the version before, and to no other.** To go back for good, use [Programs and
Updates](updates.md#going-back) or Recovery. The registry, your files, the installed programs and the certificates stay as
the newer version left them. A version that cannot read the volume is not offered: none before 0.7.0 can read DuffFS or an
encrypted disk.

## Where it all is

| Where | What |
|---|---|
| `\EFI\DUFFOS\bootmgr.efi` on the EFI partition | the boot manager |
| `\EFI\DUFFOS` | the kernels, each with its version in its name, and the boot record `start.txt`: which version is used, and how the last starts went |
| `\EFI\BOOT\BOOTX64.EFI` | the copy of the boot manager with which the disk starts on any computer |
| `/System/Apps`, `/System/Libraries`, `/System/Languages`, `/System/Fonts` | what belongs to the version that runs |
| `/System/Versions/<version>` | what belongs to the other version |

How the start works inside is in [Boot sequence](../internals/boot.md).
