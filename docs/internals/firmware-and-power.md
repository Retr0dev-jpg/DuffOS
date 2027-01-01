# Firmware and power

**Code:** `kernel/src/acpi/`, `kernel/src/firmware.rs`, `kernel/src/economy.rs`, `kernel/src/next_start.rs`, `kernel/src/crash.rs`, `kernel/src/drivers/rtc.rs`, `kernel/src/arch/idle.rs`, `kernel/src/arch/speed.rs`, `crates/aml/`, `crates/kcore/src/acpi_reach.rs`, `crates/boot/src/next.rs`, `crates/power/`

What DuffOS asks the firmware while it runs: buttons, battery, temperature, brightness, how the processors save power, and
what the next start is to do. **None of it was ever asked of a real computer.** Switching off is in
[Shutdown](shutdown.md), what the user sees in [Power](../guide/power.md).

## The tables of the firmware

ACPI has two kinds of tables:

* Tables with numbers (such as MADT and FADT) are read early in the start.
* Tables with programs (DSDT, SSDT) say which devices there are, and how one asks them and switches them on. `crates/aml`
  runs these, with a limit for time and memory. `kernel/src/acpi/firmware.rs` is how a driver asks them.

They run with the rights of the kernel, and nobody here has seen those of a real computer. So
`crates/kcore/src/acpi_reach.rs` keeps them away from what is not theirs:

| What | They can |
|---|---|
| Memory of the kernel and of programs, interrupt controllers, screen, disk controllers | neither read nor write |
| Memory of the firmware's services, the tables, the date in the clock | read |
| Ports that Windows and Linux keep from them too | nothing: a read gives 0, a write is lost |

What fails is a line in the log, and the start goes on. To leave these programs out, start in safe mode or write
`acpi=off` into `\DUFFOS\OPTIONS.TXT`. Then there is no battery, brightness, lid, or touchpad on I2C. Switching off still
works: the kernel looks for the one number that it needs (`_S5`) in the table itself.

## Events

The firmware has one interrupt for everything: power button, lid, battery, plug. The handler only makes it go away, and
the task `power` finds out what it was (`kernel/src/acpi/events.rs`, `kernel/src/acpi/task.rs`). Mistakes in the tables
must not keep the computer busy:

* An event that comes a hundred times in ten seconds is switched off, and so is one whose method had to be cut off three
  times in a row.
* If the line is pulled and nobody says why, it is masked after a thousand interrupts. The registers are then looked at
  twice a second.

On most laptops a small computer on the board, the **embedded controller**, looks after battery, fans, lid and brightness
keys (`kernel/src/acpi/ec.rs`). One that does not answer for half a second, three times, is given up with a line in the
log.

## Battery, heat and brightness

The task `power` looks after them (`kernel/src/acpi/devices/`). Who wants to know gets a copy of what was read last and
never waits for the firmware.

* Batteries and plug are read every 30 seconds, after an event at once and again 3 seconds later, and every second at 3 %
  and below.
* A battery that gives nothing of use three times in a row has a line in the log and no values.
* Brightness goes to the nearest level that the screen offers. A screen that does not follow twice is left alone.

## How the processors save power

* **Rest** (`crates/kcore/src/idle.rs`): the firmware names the ways (`_CST`). The deepest is taken whose way back costs at
  most a third of the time expected.
* **Speed** (`crates/kcore/src/speed.rs`): the processor chooses it itself (HWP) and is told what matters more, by
  `system/power/processor`. Without HWP it stays as the firmware has set it. A battery that is nearly empty, or heat, goes
  before the setting.
* **The clock** does not tick while nobody has anything to do: the first processor wakes for the next moment somebody waits
  for, a second later at most. It ticks on where a device has to be looked at again and again.

In safe mode and with `acpi=off` all of this stays as the firmware has set it.

## Calls to the firmware

Two things only the firmware can do while the system runs (`kernel/src/firmware.rs`): keep the variables that say what the
computer starts, and turn the power off where nothing else does.

* A call has page tables of its own, interrupts masked, and is the only one at its time. Outside of it the memory of the
  firmware can be neither written to nor run.
* The kernel asks for nothing by itself. Programs of the system can read and write the variables about starting, and no
  others.
* 5 KiB of the memory for variables are left free, because some computers do not start with a full one.
* **If the firmware crashes the kernel:** before the first call the file `/System/firmware.txt` says what is asked for. It is
  removed two seconds after the last call. A start that finds it takes it for a power cut. The second time the variables
  are left alone until somebody chooses in Settings or Recovery to try again (`FIRMWARE_AGAIN`).

## What the next start does

Somebody can ask for safe mode, Recovery or the settings of the computer, once (`kernel/src/next_start.rs`). There is one
wish at a time, and it is written down where the one who fulfils it looks:

| Who | Where |
|---|---|
| The boot manager | `once` in its boot record |
| The kernel, if the firmware starts it directly | `\DUFFOS\NEXT.TXT` |
| The firmware, for its own settings | a bit in the variable `OsIndications` |

Who fulfils it removes it first, and does nothing that cannot be removed: so it holds for one start only. Several write
the boot record, and each claims the partition from reading to writing.

## The report of a panic

At the start the kernel makes a file with room for a report and notes where on the disk it lies. If it panics, it writes
there without the file system, interrupts or locks, and only if the note and every sector of the file prove to be right
(`kernel/src/crash.rs`). It cannot do that on a USB disk. On an encrypted volume the report is encrypted too. See
[The log](../guide/log.md).

## The clock of the computer

It is read at the start and written when somebody sets the time by hand, which is refused while the time comes from the
network. A clock that does not keep the time gets a `[ WARN ]` line. It is not changed for summer time: the system
reckons with the difference ([The network](../guide/network.md)).
