DuffOS is a minimal x86_64 desktop operating system written in Rust. It boots through UEFI, shows its boot log, and starts a desktop with two programs: a command prompt and a file explorer.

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
* A PS/2 keyboard and mouse. In VMware that means a machine without a USB controller, which is how the packaged one is set up.
* For the disk image, a disk on a SATA (AHCI) controller.

These files were built and tested by the CI of this repository for the tagged commit. They run in QEMU and in VMware Workstation; real hardware is not supported yet, mainly because there are no drivers for USB keyboards and mice. The README of the repository says what was tested and how.
