DuffOS @VERSION@ for QEMU
=====================

DuffOS is a minimal x86_64 operating system written in Rust. It boots through
UEFI, shows its boot log, and starts a desktop with two programs: a command
prompt and a file explorer.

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

  qemu-system-x86_64 -machine q35 -cpu max -m 512M
      -drive if=pflash,format=raw,unit=0,readonly=on,file=<firmware code>
      -drive if=pflash,format=raw,unit=1,file=ovmf-vars.fd
      -drive id=disk0,if=none,format=raw,file=duffos.img
      -device ide-hd,drive=disk0,bus=ide.0
      -net none -serial file:serial.log

The disk has to be on the SATA controller, as it is here: it is the only
kind of disk controller DuffOS has a driver for. Keyboard and mouse have to
be PS/2 devices, which is what QEMU gives this machine.

Using it
--------

Click into the window to give it keyboard and mouse; the title of the
window says how to get them back. Type "help" in the command prompt for the
list of commands, "shutdown" to turn the machine off. What is written to
the disk is kept in duffos.img.

The boot log is also sent to the first serial port. The scripts collect it
in serial.log, next to these files.
