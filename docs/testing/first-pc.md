# A first try on a PC

**Code:** `kernel/src/boot/`, `kernel/src/start/`, `kernel/src/drivers/`, `kernel/src/acpi/`

The order in which to try DuffOS on a real computer, and what to write down.

**DuffOS has never run on a real computer, so nobody has gone through this list.** What a computer needs, how to set its
firmware and how to write the stick is in [Real hardware](../guide/real-hardware.md).

## Prepare

- [ ] A computer without data you need. Secure Boot off.
- [ ] The disk image on a stick. Not the ISO image: that one keeps no log.
- [ ] Stick, keyboard and mouse in sockets of the computer itself, not in a hub.
- [ ] A telephone: until the desktop runs, a photo is the only copy of the screen.

## What the log should say

Choose the stick in the boot menu, in its "UEFI" entry. The log has these lines, not always in this order; `dmesg` shows
them again.

| Line | What to look at |
|---|---|
| (black screen, or the firmware comes back) | The kernel was not started. Note the model, and whether Secure Boot is off |
| `Started from partition 1 of a USB disk on port ...` | If it ends with `DuffOS does not know`, note the line behind it |
| `Loaded the ACPI namespace (...)`, `Started the devices of the firmware (...)` | The programs of the firmware. If the computer stops here or misbehaves afterwards, try [`acpi=off`](#if-it-does-not-start) |
| `Guarded against speculation (...)`, `Left open to speculation: ...` | Different for each processor, so worth a note. With `Meltdown: separate page tables` also: does it run for an hour? |
| `Started ... further processors (...)`, `Verified the processors (...)` | As many as the computer has, less one; two threads of a core count as two |
| `Started random numbers (seeded by ...)` | Which generators the computer has |
| `Initialized USB controller at ... (xHCI ...)` | `is not used: only xHCI controllers are supported` names an older one |
| `Detected USB device on port ...` | One line each for stick, keyboard and mouse. If one is missing, try another socket and note which failed. A port like `5-3` is behind a hub |
| `Initialized NVMe controller ...`, `Detected NVMe disk ...` | Name and size. `The disks may be behind the RAID controller` says what to change in the firmware |
| `The system was started from disk ...; its volume is used`, `Mounted DuffFS volume "DUFFOS" as /` | It has to be the stick, also if the computer has a DuffOS of its own |
| `Started USB keyboard driver ...`, `Started USB mouse driver ...`, or the PS/2 ones | A `[ WARN ]` about a report descriptor: note it, with the numbers of the device |
| `Started embedded controller driver (...)` | On laptops only |
| `Started ACPI events (...)` | No `[ WARN ]` that an event comes too often or a method was cut off |
| `Started processor power management (...)` | Which ways to rest it names, and whether it says `speed by HWP` |
| `Started desktop (...)` | You are there |

A device that does not answer makes the start wait, 5 seconds at most for each request.

## Use it

- [ ] Typing with Shift, with a key held down, and Caps Lock with its light. The mouse: clicks, double clicks, the wheel, a window dragged.
- [ ] `echo test > /tmp/pc.txt`, and `cat samples/numbers.txt samples/numbers.txt > /tmp/big.txt`.
- [ ] Mouse and keyboard into another socket: the log has `was removed` and a new `Detected USB device`, and they work.
- [ ] `/samples/threads.app load 600`: ten minutes on all processors, and at the end `everything adds up`.
- [ ] `/samples/faults.app vector` and `x87` find nothing wrong. `/samples/faults.app sse` is ended, because it
      "did a floating-point calculation that it had asked to be stopped for"; only a real processor shows that.
- [ ] `/samples/curves.app` twice beside each other for some minutes: the line at the bottom stays grey.

## The choices of a start

- [ ] F8 held down from the moment the computer is switched on: does the list appear, and do the arrows and Enter work? Which
      keys does the firmware keep for itself? If it does not come, the word `choices` in `\DUFFOS\OPTIONS.TXT` shows it.
- [ ] *Safe mode* from the list: the desktop comes, in 1024x768 or smaller.
- [ ] `reboot safe`: safe mode once, and then the usual start. If not, a notification and the log say why; note both.
- [ ] `reboot firmware`: the computer shows its settings, **once**. If it does so at every start, choose *The settings of the
      computer* and then *As usual* on the page *Start* of Settings.

## Shutdown

- [ ] `reboot` ends with `Stopped USB controller` and `Restarting`, and `/tmp/pc.txt` is there afterwards.
- [ ] `shutdown` turns the computer off. The next start does not say that the volume was not unmounted cleanly.
- [ ] The power button pressed for a moment does the same, once, and asks about a Notepad that is not saved.
- [ ] `echo test > /tmp/cut.txt`, `sync`, then pull the plug: the file is there at the next start. No real disk was ever asked
      whether it keeps what it says it has.

## What comes next

1. [Devices](manual-hardware.md) and [laptops, power and speed](manual-laptops.md), in any order.
2. [Installing and disks](manual-install.md), with a disk that may be lost.
3. With a build for tests, the [parts that only a test can reach](#with-a-build-for-tests).

## If it does not start

Try these in the file `\DUFFOS\OPTIONS.TXT` on the first partition of the stick, which every computer can read:

| Word | What it leaves out |
|---|---|
| `acpi=off` | the programs in the tables of the firmware: battery, lid, touchpad on I2C, temperatures |
| `safe` | network, sound, the further processors and more: [Safe mode](../guide/safe-mode-and-recovery.md) |

If it then starts, note which of the two it was.

## What to write down

* The model of the computer or the board, and its processor.
* The lines with `[FAILED]` or `[ WARN ]`, the line of the USB controller, and those that begin with `PCI`.
* If the start hangs: the last line.
* The log of the stick, `/System/Logs/log.txt`. Other systems cannot read it there; copy it to a second stick with FAT32
  (`cp /System/Logs/log.txt /Volumes/STICK`), or see
  [Reading the stick on another computer](../guide/real-hardware.md#reading-the-stick-on-another-computer).

Photos and logs can show serial numbers and the names of your networks and devices. Look before you publish them.

## With a build for tests

`cargo xtask image --features crash-test` gives the prompt the command `crash`.

- [ ] `crash stress 1800 10`: half an hour in which all processors work against each other, and nothing is lost.
- [ ] `crash disks`: every disk with its size, and the one DuffOS was started from. `crash disks refused <disk>` writes nothing.
      **`crash disks write` destroys what it writes over.**
- [ ] `crash firmware`: what the computer can start, and which entry this start came from. `crash firmware next <number>`, then
      `reboot`: that system starts, once. If the computer stops instead, the next start of DuffOS has to say so. After the
      second time it leaves the variables alone, and the page *Start* has a button to try again.
- [ ] Installed on a SATA or NVMe disk that may be lost: `crash`, `crash fault`, `crash disk`, `crash writing`. After each, the next start
      has the report in `/System/Logs/failure.txt` and finds the volume in order. From a stick no report is saved.
