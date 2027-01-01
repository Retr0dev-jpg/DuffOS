DuffOS @VERSION@ for QEMU
=====================

DuffOS is a minimal x86_64 operating system written in Rust. It boots through
UEFI, shows its boot log, and starts a desktop with windows, a taskbar and
its programs: a text editor (Notepad), a file explorer, a command prompt,
a task manager and a program for the settings. The programs are files on
the disk and run outside the kernel; more are installed from packages.

  duffos.img   the disk: a raw image with the boot volume and the root file
               system (128 MiB)
  run.ps1      starts DuffOS in QEMU on Windows
  run.sh       starts DuffOS in QEMU on Linux and macOS

What is needed
--------------

QEMU for x86_64 machines (https://www.qemu.org/download/) and its UEFI
firmware. QEMU for Windows brings the firmware along. On Linux it may be a
package of its own, named "ovmf" or "edk2-ovmf".

Starting it
-----------

  Windows:        powershell -ExecutionPolicy Bypass -File run.ps1
  Linux, macOS:   sh run.sh

(The option for PowerShell allows this one script to run; Windows does not
run scripts from the internet otherwise.)

Arguments are passed on to QEMU: "sh run.sh -m 256M" gives the machine
256 MiB of memory instead of 512.

The scripts do what this command does, after copying the firmware's
settings file (the second "pflash" drive) next to the disk image:

  qemu-system-x86_64 -machine q35 -cpu max -m 512M -rtc base=localtime
      -drive if=pflash,format=raw,unit=0,readonly=on,file=<firmware code>
      -drive if=pflash,format=raw,unit=1,file=ovmf-vars.fd
      -drive id=disk0,if=none,format=raw,file=duffos.img
      -device ide-hd,drive=disk0,bus=ide.0
      -netdev user,id=net0 -device e1000e,netdev=net0,romfile=
      -serial file:serial.log

The disk is on the SATA controller of this machine, and keyboard and mouse
are the PS/2 devices QEMU gives it. The network adapter is an Intel 82574L
("e1000e") on QEMU's own network; "romfile=" keeps the firmware from
looking for a system to start on the network. DuffOS also has drivers for a disk, a
keyboard and a mouse on a USB controller (xHCI); docs/building/qemu.md in the
repository shows the options for such a machine. The disk can be an NVMe
disk as well, with "-device nvme,drive=disk0,serial=disk0" in place of the
line with "ide-hd". Other kinds of disk controllers (IDE, SCSI) are not
supported.

Using it
--------

Click into the window to give it keyboard and mouse; the title of the
window says how to get them back. The desktop comes up with no window
open: "Menu" at the left end of the taskbar opens the programs and turns
the machine off ("Shut down"), and a double click on an icon of the
desktop opens what the icon stands for. The file readme.txt on the disk,
and the texts in its folder "docs", say the rest. In the command prompt,
"help" lists the commands. What is written to the disk is kept in
duffos.img.

To install a program, double-click its package in the file explorer. The
folder "samples" on the disk holds one to try: clock-2.2.0.duff, a clock
with alarms, a timer and a stopwatch, and clock-2.3.0.duff, a newer
version to install over it. The
program is then in the Menu and has an icon on the desktop; the page
"Apps" of Settings takes it off again.

The icons of the desktop are the files of the folder Desktop in Home.
They are chosen, dragged to other places, named, copied and deleted like
files, and a file saved in that folder is an icon. What is deleted, there
or in the file explorer, goes to the Recycle Bin and can be brought back.

The network
-----------

QEMU's own network gives the machine the address 10.0.2.15 and lets it
reach what this computer reaches; nothing reaches the machine from
outside. The boot log says which address it got, the sign beside the
clock of the taskbar shows the state, and the page "Network" of Settings
shows and sets the rest. In the command prompt: ipconfig, ping, nslookup,
arp, netstat, and curl for a page or a file on the web. QEMU's network
answers a ping only from its own gateway, 10.0.2.2, unless this computer
lets programs send pings.

DuffOS knows the adapters QEMU calls e1000, e1000e, e1000-82545em, igb and
rtl8139. With another one, or with "-net none" in place of the two options,
it starts without a network and says so.

The boot log is also sent to the first serial port. The scripts collect it
in serial.log, next to these files.

The licence
-----------

DuffOS is free software under the GNU General Public License, version 3, and
comes without any warranty. The text is on the disk of the system
(/System/Apps/licences.txt), with those of what others have written in it.
The source: https://github.com/Retr0dev-jpg/DuffOS
