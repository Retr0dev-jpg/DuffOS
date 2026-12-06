DuffOS @VERSION@ for VMware
=======================

DuffOS is a minimal x86_64 operating system written in Rust. It boots through
UEFI, shows its boot log, and starts a desktop with windows, a taskbar and
three programs: a text editor (Notepad), a file explorer and a command
prompt.

This folder is a virtual machine for VMware Workstation and VMware
Workstation Player:

  DuffOS.vmx         the machine: UEFI firmware, one SATA disk, 512 MB of
                     memory, no network
  DuffOS.vmdk        the description of the disk
  DuffOS-flat.vmdk   the contents of the disk (128 MiB)

Starting it
-----------

Open DuffOS.vmx in VMware (File > Open) and power the machine on. Should
VMware ask whether the machine was moved or copied, either answer will do.

Using it
--------

Click into the window to give it keyboard and mouse; Ctrl+Alt gives them
back. "Menu" at the left end of the taskbar opens the programs and turns
the machine off ("Shut down"); the file readme.txt on the disk, and the
texts in its folder "docs", say the rest. In the command prompt, "help"
lists the commands. What is written to the disk is kept in
DuffOS-flat.vmdk.

The machine has no USB controller, on purpose: without one, VMware makes
keyboard and mouse PS/2 devices, which is the simplest machine DuffOS runs
on. The disk is on a SATA controller. DuffOS also has drivers for a USB 3
controller with a keyboard, a mouse and a disk on it; VMware's own USB
mouse is not one it can use, though. The README of the repository
describes a machine with a USB controller.

The boot log is also sent to the first serial port. VMware collects it in
serial.log, next to these files.
