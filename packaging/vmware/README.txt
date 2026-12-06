DuffOS @VERSION@ for VMware
=======================

DuffOS is a minimal x86_64 operating system written in Rust. It boots through
UEFI, shows its boot log, and starts a desktop with two programs: a command
prompt and a file explorer.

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
back. Type "help" in the command prompt for the list of commands, "shutdown"
to turn the machine off. What is written to the disk is kept in
DuffOS-flat.vmdk.

The machine has no USB controller, on purpose: without one, VMware makes
keyboard and mouse PS/2 devices, and those are the ones DuffOS has drivers
for. The disk is on a SATA controller for the same reason.

The boot log is also sent to the first serial port. VMware collects it in
serial.log, next to these files.
