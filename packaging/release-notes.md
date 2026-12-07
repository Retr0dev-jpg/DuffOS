DuffOS is a minimal x86_64 desktop operating system written in Rust. It boots through UEFI, shows its boot log, and starts a desktop with windows, a taskbar and its programs: a text editor (Notepad), a file explorer, a command prompt, a task manager and a program for the settings.

Since 0.4.0 the programs are files on the disk (`/System/Apps`) that run outside the kernel, each in an address space of its own. The settings are kept in a registry. Further programs are installed from packages (`.duff`) with a double click in the file explorer and taken off again on the page "Apps" of Settings; the folder `samples` on the disk holds a small one, Clock, in two versions to try that with. What a double click on a file does goes by its kind, and "Open with" chooses another program.

## Downloads

| File | What it is | How to use it |
|---|---|---|
| `DuffOS-@VERSION@.iso` | Live medium | Attach it as the CD of a UEFI virtual machine with 128 MiB of memory or more and start from it. The files are kept in memory: what is written is gone after a restart. |
| `DuffOS-@VERSION@-vmware.zip` | Virtual machine for VMware Workstation and Player | Unpack it, open `DuffOS.vmx` in VMware and power the machine on. What is written stays on the virtual disk. |
| `DuffOS-@VERSION@-qemu.zip` | Disk image for QEMU, with scripts that start it | Unpack it and run `run.ps1` (Windows) or `run.sh` (Linux, macOS). What is written stays in the disk image. |
| `SHA256SUMS.txt` | SHA-256 checksums of the three files above | `sha256sum --check SHA256SUMS.txt` |

The two archives each have a `README.txt` with the details.

## What it needs

* A 64-bit x86 machine with UEFI firmware. Secure Boot has to be off.
* A keyboard and a mouse: PS/2 devices, or USB devices on an xHCI (USB 3) controller, plugged in without a hub. The packaged VMware machine has no USB controller, which makes them PS/2 devices there.
* For the disk image, a disk on a SATA (AHCI) controller, or a USB disk or stick.

These files were built and tested by the CI of this repository for the tagged commit. They run in QEMU and in VMware Workstation. DuffOS has the drivers a PC needs to be started from a USB stick and used with a USB keyboard and mouse, but it has never been run on one. The README of the repository says what was tested and how, and what to do for a first try on a PC.
