# Firmware and power

* **ACPI**: the tables with numbers (RSDP, XSDT or RSDT, MADT, FADT, MCFG), and
  the programs that the firmware brings in others, the DSDT and the SSDTs
  (AML). `crates/aml` runs them, with a limit for how long one may take and how
  much memory it may have. The system asks them that the devices they describe
  get ready (`_INI`) at the start, by which line a PCI device interrupts
  (`_PRT`), what an event means and whether the lid is closed (see the next two
  entries), and at a power-off what the chipset wants to be told (`_S5`) and
  what is to be done before (`_PTS`). The touchpad of a laptop on its I2C bus is
  found by them, switched on by them (`_PS0`) and asked where its descriptor is
  (`_DSM`). If the tables have no `_S5`, or are not run, the kernel reads the
  package out of the DSDT by pattern, the way small kernels commonly do.
* **The events of the firmware** (`kernel/src/acpi/events.rs`, `task.rs`): the
  firmware has one interrupt for everything it reports, and registers that say
  what it was. The power button of most computers is one of the events; for the
  others there is a method in the tables that finds out what has happened and
  says about which device it was: another kind of power button, a lid, a
  battery. The interrupt handler only sees to it that the interrupt goes away,
  and the task `power` does the rest, with the level of an ordinary program.
  Mistakes in the tables must not keep the computer busy for ever: an event
  that comes a hundred times in ten seconds is switched off, and so is one
  whose method had to be cut off three times in a row; if the line is pulled
  and nobody says why, it is masked after a thousand interrupts, and the
  registers are looked at twice a second instead. Each of that is a line in the
  log. What the firmware reports and DuffOS has no use for is there once.
* **The embedded controller** (`kernel/src/acpi/ec.rs`,
  `crates/kcore/src/ec.rs`): the small computer on the board of most laptops
  that looks after the battery, the fans, the lid and the keys for the
  brightness. The programs in the tables read and write its 256 bytes, and when
  it reports something the system asks it what, and runs the method for the
  answer. Where it is, a table of its own says (ECDT), or its device in the
  tables. One that does not answer half a second, three times, is given up,
  with a line in the log; the start does not wait for it any further.
* **The rest and the speed of the processors** (`kernel/src/economy.rs`, `idle.rs` and
  `speed.rs` in `kernel/src/arch/`, `acpi/processors.rs`; what is decided stands in
  `crates/kcore`: `idle.rs`, `speed.rs`, `ticks.rs`). The firmware names the ways to
  rest (`_CST`); before each rest the deepest is taken whose way back costs at most a
  third of the time that is expected. Deeper than the first one only where the timer
  and the counter of the processor go on in it. The speed is left to the processor
  (HWP), which is only told what matters more; without HWP it stays as the firmware
  has set it. While nobody has anything to do the timer of the first processor
  is set for the next moment somebody waits for, a second at most, and the others have
  none; the time is worked out from the counter, which is measured once more
  against the ACPI timer in the first ten seconds. Where a device has to be looked
  at again and again, or while a key is held, the clock ticks on.
* **The battery, the heat and the brightness** (`kernel/src/acpi/devices/`,
  `battery.rs`, `heat.rs` and `power.rs` in `crates/aml/src/`): found before the
  desktop comes, and looked after by the task `power`. Batteries and the plug
  are read every 30 seconds, at once and again after three when the firmware
  reports something, and every second at 3 % and below; the temperatures as
  often as the tables want it. Whoever wants to know gets a copy of what was
  read last and never waits for a method. A battery that gives nothing of use
  three times in a row has a line in the log and no values, and holds warnings
  about the others up for a minute at most; whether the computer runs from its
  plug is believed before what a battery says of itself. The brightness goes to
  the nearest level of `_BCL`, by `_BCM`, and `_BQC` is asked whether it is so;
  a screen that does not follow twice is left alone. Nothing here was ever asked
  of a real computer.
* **What those programs are kept from** (`crates/kcore/src/acpi_reach.rs`). They
  run with the rights of the kernel, and nobody here has seen those of a real
  computer. So the memory of the kernel and of the programs, the controllers of
  the interrupts, the screen, and the controllers of the disks with their
  settings are closed to them, by every way there is; the memory of the
  firmware's services, the tables themselves and the date in the clock can only
  be read; and a write to one of the ports that Windows and Linux keep from them
  too is passed over. What fails is a line in the log, and the start goes on.
  The word `acpi=off` in `\DUFFOS\OPTIONS.TXT` leaves them out, and so does safe
  mode.
* **The firmware, while the system runs** (`kernel/src/firmware.rs`): its
  variables, which say which system the computer starts, and the last of the
  ways to turn the computer off. Its code runs with the rights of the kernel,
  so it has page tables of its own, with interrupts off and one call at a time;
  outside of such a call its memory can be neither written to nor run. The
  kernel asks for nothing by itself. A program of the system can read and write
  the variables about starting and no others, and what it writes has to look
  like what belongs there; 5 KiB of the memory of the firmware are left free,
  since there are computers that do not start with a full one. One more the
  kernel writes when somebody asks for the settings of the computer: a bit in
  `OsIndications` has the firmware show them at the next start. Before the
  first call `/System/firmware.txt` says on the disk what is asked for, and is
  taken away when nothing was asked for two seconds. A start that finds the
  file takes it for a power cut once; the second time it leaves the variables alone until
  somebody has them tried again (`FIRMWARE_AGAIN`).
* **What the next start does** (`kernel/src/next_start.rs`,
  `crates/boot/src/next.rs`): the wish is written down where the one looks who
  does it. The boot manager has a line for it in its record, `once`; the
  kernel, where the firmware starts it by itself, a file of one sector beside
  the settings of the start, `\DUFFOS\NEXT.TXT`; the firmware its variable.
  There is one wish at a time, so another one takes the place of the first
  wherever that stands. Whoever does it takes it out first, and does nothing
  that he cannot take out; the running system then finds it still there, takes
  it out itself if the disk is all right by then, and tells the user. The boot
  record is written by several (a start that has proved itself, an update, a
  wish), and each claims the partition from reading it to writing it.
* **The report of a panic** (`kernel/src/crash.rs`, `crates/fs/src/report.rs`):
  a file in one piece is made at the start, and the kernel notes where it
  lies. A kernel that panics writes there without the file system, without
  interrupts and without any lock, if the note still has its checksum and
  every sector of the file says that it is one. See [The log](../guide/log.md).
* **Real-time clock**: read at the start, and written when a program of the
  system sets the clock by hand, which is refused while the time comes from
  the network. The clock is read again after that; one that does not keep the
  time gets a `[ WARN ]` line. For summer time it is never written: the system
  knows what that clock is ahead of universal time and reckons with it (see [The
  network](../guide/network.md)). A task looks at the second in which a change is due
  (`kernel/src/net/zone.rs`); what a time server says, what somebody sets and a
  change of the place can come at that very moment, and each changes the clock as
  it is then (`Keeper` in `crates/net/src/clock.rs`, tested without a kernel).
