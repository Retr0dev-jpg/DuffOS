DuffOS @VERSION@ for VMware
=======================

DuffOS is a minimal x86_64 operating system written in Rust. It boots through
UEFI, shows its boot log, and starts a desktop with windows, a taskbar and
its programs: a text editor (Notepad), a file explorer, a command prompt,
a task manager and a program for the settings. The programs are files on
the disk and run outside the kernel; more are installed from packages.

This folder is a virtual machine for VMware Workstation and VMware
Workstation Player:

  DuffOS.vmx         the machine: UEFI firmware, one SATA disk, 512 MB of
                     memory, a network adapter on VMware's NAT network
  DuffOS.vmdk        the description of the disk
  DuffOS-flat.vmdk   the contents of the disk (128 MiB)

Starting it
-----------

Open DuffOS.vmx in VMware (File > Open) and power the machine on. Should
VMware ask whether the machine was moved or copied, either answer will do.

Using it
--------

Click into the window to give it keyboard and mouse; Ctrl+Alt gives them
back. The desktop comes up with no window open: "Menu" at the left end of
the taskbar opens the programs and turns the machine off ("Shut down"),
and a double click on an icon of the desktop opens what the icon stands
for. The file readme.txt on the disk, and the texts in its folder "docs",
say the rest. In the command prompt, "help" lists the commands. What is
written to the disk is kept in DuffOS-flat.vmdk.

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

The screen is 1280x800 pixels to begin with. "Settings" (in the Menu, and
as an icon on the desktop) lists the other sizes VMware offers, up to
2048x1536; a new size is used after a restart, which the same page offers.

The machine has no USB controller, on purpose: without one, VMware makes
keyboard and mouse PS/2 devices, which is the simplest machine DuffOS runs
on. The disk is on a SATA controller. DuffOS also has drivers for a USB 3
controller with a keyboard, a mouse and a disk on it; VMware's own USB
mouse was not tried yet, though. docs/guide/vmware.md in the repository
describes a machine with a USB controller.

The network adapter is an Intel 82574L ("e1000e") on VMware's NAT
network: a DHCP server of VMware gives the machine an address, and it
reaches what this computer reaches. The boot log says which address it
got, the sign beside the clock of the taskbar shows the state, and the
page "Network" of Settings shows and sets the rest. In the command
prompt: ipconfig, ping, nslookup, arp, netstat, and curl for a page or a
file on the web. In the settings of the machine the adapter can be put on
another of VMware's networks ("Bridged", "Host-only") or taken out;
without one DuffOS starts as it did before it had a network.

The boot log is also sent to the first serial port. VMware collects it in
serial.log, next to these files.

The licence
-----------

DuffOS is free software under the GNU General Public License, version 3, and
comes without any warranty. The text is on the disk of the system
(/System/Apps/licences.txt), with those of what others have written in it.
The source: https://github.com/Retr0dev-jpg/DuffOS
