# Interrupts, the clock and the screen

**Code:** `kernel/src/drivers/`, `kernel/src/irq/`, `kernel/src/display.rs`, `kernel/src/bootfile.rs`, `kernel/src/arch/`, `kernel/src/time.rs`, `crates/kcore/src/display.rs`, `crates/kcore/src/vectors.rs`

What all drivers share, and the devices that have no page of their own. The others:

| Devices | Page |
|---|---|
| Disks | [Disks and volumes](storage.md) |
| Keyboard, mouse, touchpad, USB, Bluetooth, sound | [Input, USB, Bluetooth and sound](input-and-usb.md) |
| Network adapters | [Network](network.md) |
| Battery, temperature, brightness, clock chip | [Firmware and power](firmware-and-power.md) |

A driver here touches the device. What is calculated from its registers goes into `crates/kcore/`, where it is tested
without the device. [Adding to the system](adding-to-the-system.md#keyboards-and-devices) says where a new driver is
entered, [Untested hardware](../testing/untested-hardware.md) which ones have never met a real device.

## Interrupts of devices

A driver asks for the interrupt of its device with `irq::attach` and is told how it comes:

| How | When |
|---|---|
| By message (MSI-X, or MSI) | the usual way for devices on the PCI bus |
| By a line | the PS/2 ports (1 and 12), the firmware (mostly 9), and a PCI device that has nothing else |
| Not at all | the driver looks at its device a hundred times a second, or all the time while somebody waits |

* The vectors 0x50 to 0x7F are given out in `kernel/src/irq/` and nowhere else. All go to the first processor.
* Where the line of a PCI device ends is known only to the programs in the tables of the firmware (`_PRT`). In a start
  that leaves them out, such a device is looked at instead.
* Up to four devices share a line, so a handler asks its own device first. A line that interrupts a thousand times without
  anybody having pulled it is masked.
* **Never rely on an interrupt.** A driver that hears nothing from its device looks for itself, says so with a `[ WARN ]`
  line and goes on without.
* At the shutdown the log says how many interrupts each device had.

## Time

* Each processor has the timer of its local APIC, at 100 Hz. That of the first one is the clock of the system. The
  others only end the turns of tasks.
* The timer is measured against the PIT, or the ACPI timer where there is no PIT, up to five times until the result is
  sure: a virtual machine can be held up in the middle.
* Ticks that were lost on a busy computer are made up for from the time-stamp counter. Short delays come from it too.
* Local APICs work in the mode the firmware left them in, xAPIC or x2APIC. The old interrupt controllers are masked.

## The screen

The firmware gives a linear framebuffer of 32 bits per pixel. It is only ever written to, because reading goes over the
bus pixel by pixel; `duffos_gfx::Screen` has nothing to read with.

**The size at the start** is chosen while the firmware still runs. The first that fits is taken:

1. the size from Settings, if the firmware offers it,
2. the size the screen names as its own (EDID), up to 1920x1200, or the largest offered one that fits into both, of the
   same shape if there is one,
3. if the screen says nothing, the largest size offered up to 1280x800.

Safe mode takes the largest up to 1024x768. A line `Screen size` in the log says which size was taken and why.

The size from Settings is read from `\DUFFOS\SETTINGS.TXT` on the partition the computer starts from, since the registry
cannot be read yet. `kernel/src/bootfile.rs` writes that copy when the setting changes.

**A new size while the system runs** works with the display adapters of virtual machines only
(`kernel/src/drivers/screen/`): the DISPI registers of Bochs (QEMU, Xen, VirtualBox) and VMware's SVGA II (also in
VirtualBox and QEMU). What the adapter answers is checked before anything is drawn, and a size that did not come about is
undone. A panic during the change goes to the serial port and the disk only. **This was tried in QEMU only.**

## PCI and the serial port

* All PCI buses are searched through configuration mechanism 1, and the log has a line for each device.
* COM1 (16550) carries the log, without interrupts.
