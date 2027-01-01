# Drivers and services

* **Serial**: COM1, 16550, polled, used for the log only.
* **Framebuffer**: the linear framebuffer the firmware's Graphics Output
  Protocol provides, 32 bits per pixel, mapped write-combining. Its size
  is chosen once, while the firmware's services are still there. It is only
  ever written to: many writes go over the bus as one, and a read goes there
  and back alone. The type that everything draws to it through
  (`duffos_gfx::Screen`) has nothing to read with, and the boot console keeps
  its letters itself, so that a full screen moves up without a look at what is
  there.
* **Screen size**: the firmware lists the sizes its graphics protocol offers,
  and passes on the EDID of the screen if it has one, from which the kernel
  reads the size the screen names as its own. The size set in Settings is read
  through the firmware's file system protocol, because the kernel's own file
  system starts much later, when the graphics protocol is gone. It stands in
  `\DUFFOS\SETTINGS.TXT` on the partition the computer starts from, which the
  firmware can read whatever file system the volume of the system has
  (`kernel/src/bootfile.rs`); if that file says nothing, in the registry's file
  `/System/Registry/system.txt`, as before, if the volume is FAT32. The kernel
  takes the size from Settings if it is offered; else the screen's own size, if
  it is at most 1920x1200, or the largest size offered that fits into both, of
  the same shape where there is one; else, where the screen says nothing about
  itself, the largest size offered up to 1280x800. One line of the log says
  which size was taken and why, and one how many sizes Settings has to offer.
* **Display adapters of virtual machines** (`drivers/screen/`; the registers in `duffos-kcore`,
  tested against models of them): the DISPI registers of Bochs, which QEMU, Xen and VirtualBox have too,
  and VMware's SVGA II, which VirtualBox and QEMU imitate. Only the adapter that has the picture of the firmware gets a driver, and only if
  its pixels are laid out the same way. The task of the desktop changes the size between two pictures. The new
  back buffer is taken first; what the adapter then says about offset, length of a line and
  memory is checked before anything is drawn, and a size that did not come about is undone. SVGA II is told of every part
  that was painted, and nobody waits for it. While a change is going on a panic draws nothing and writes to the
  serial port and to the disk only.
* **PCI**: configuration mechanism #1, all buses scanned, one log line per
  device; the capabilities of a device, among them the ways it can
  interrupt by message.
* **Interrupts of devices** (`irq/`): the vectors 0x50 to 0x7F are given out in
  one place, and all of them go to the first processor. A device on the PCI bus
  interrupts by message (MSI-X, or MSI where it has only that): it writes a
  number to an address, and needs no line. The disks on AHCI and NVMe
  controllers, the USB controllers, the network adapters on PCI Express and in
  chipsets and the controllers for sound do. The keyboard and the mouse on the
  PS/2 ports interrupt by their lines, 1 and 12, and the firmware by the one
  that it names in its tables, 9 on most computers. A PCI device that has
  nothing but a line uses that. Where it ends is known to a method in the
  tables of the firmware alone, which says it for each slot and pin (`_PRT`);
  up to four devices can share one, so each is asked whether it was the one,
  and a line that a thousand interrupts have come by without anybody having
  pulled it is masked. In a start that leaves the programs of the tables out,
  such a device is looked at instead: a hundred times a second, or all the time
  while somebody waits for it. That a device can interrupt does not mean that
  the interrupt arrives. No driver relies on it: one that does not hear from
  its device looks at it, says so with a `[ WARN ]`, and goes on without
  interrupts. At the shutdown the log says how many each device had.

* **Interrupts and time**: local APIC and I/O APIC; the legacy PICs are masked.
  The local APIC is used in the mode the firmware left it in, xAPIC (mapped
  registers) or x2APIC (model-specific registers). Its timer is calibrated
  against the PIT, or against the ACPI PM timer on a machine without a working
  PIT, and ticks at 100 Hz on every processor; the one of the first is the
  clock of the system, those of the others only end the turns of the tasks. A
  measurement is made again, five times at the most, until it is known to be
  right: on a busy computer a virtual machine can be held up in the middle of
  one, and used to take a processor for twice as fast as it is. A tick that the
  first processor could not take in time is lost, which happens in virtual
  machines on a busy computer; the time-stamp counter says how many there were,
  and the clock makes up for them. That counter gives short delays as well.
