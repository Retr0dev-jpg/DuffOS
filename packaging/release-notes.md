DuffOS is a minimal x86_64 desktop operating system written in Rust. It boots through UEFI, shows its boot log, and starts a desktop with windows, a taskbar and its programs: a text editor (Notepad), a file explorer, a command prompt, a task manager and a program for the settings.

Since 0.4.0 the programs are files on the disk (`/System/Apps`) that run outside the kernel, each in an address space of its own. The settings are kept in a registry. Further programs are installed from packages (`.duff`) with a double click in the file explorer and taken off again on the page "Apps" of Settings; the folder `samples` on the disk holds a small one, Clock, in two versions to try that with. What a double click on a file does goes by its kind, and "Open with" chooses another program.

Since 0.5.0 the desktop is a place to work on. The system starts with no window open. The icons of the desktop are the files of a folder (`/Home/Desktop`): they are chosen one or several at a time, dragged to other places, named, copied and deleted like any file, and they stay where they were put. What is deleted on the desktop or in the file explorer goes to a Recycle Bin and can be brought back from there. A shortcut is a small text file; the file explorer, the desktop, the Installer and Settings make them, and a program that is installed gets its icon on the desktop. Files and folders are dragged with the mouse from one window to another: between two file explorers, to the desktop and back, onto a folder, the Recycle Bin or a program. Letting go moves them, and with Ctrl held it copies them.

Since 0.6.0 DuffOS has a network over Ethernet. It has a driver for the Intel adapters that QEMU and VMware give a machine (82540EM, 82545EM, 82574L), gets its address from a DHCP server or uses one set by hand, looks names up, and sets its clock from a time server. The boot log says what was found and which address the computer has; a sign beside the clock of the taskbar shows the state; the page "Network" of Settings shows and sets the rest; the Task Manager counts what was sent and received. The Command Prompt has `ipconfig`, `ping`, `nslookup`, `arp`, `netstat` and `curl`, and programs reach the network through the SDK. 

**DuffOS 0.7.0** can live on a computer of its own:

* **Installing and starting.** *Install DuffOS* puts it on a disk, beside another system if there is one, on an encrypted volume if you like. A boot manager keeps the version before: an update that does not start, or hangs, is left again by itself. *Recovery* repairs the start and the disk. The volume of a new installation is DuffFS, a file system made for power cuts.
* **Users and permissions.** Users with passwords and files of their own, an administrator who is asked, and programs that say what they need, such as files, the network or the camera, and are asked about.
* **Hardware.** Several processors, NVMe and AHCI, USB with hubs, sticks, cameras, printers and sound, Intel HD Audio, touchpads, battery and brightness, more network adapters, Bluetooth keyboards and mice. All of it was seen in QEMU only: see below.
* **Network.** HTTPS, IPv6, and a firewall that asks about each program and names who it talks to.
* **The desktop.** Light and dark, letters with accents, Italian and English, windows that snap to the edges, notifications, another size of the screen without a restart where the virtual machine can. New programs: Calculator, Player, Camera, Pictures, PDF Viewer, Archive, Disks, Backup, *Programs and Updates*. Printing on the network, on USB and as PDF.
* **For programs.** Threads, shared libraries, floating point, sockets, printing, a small C library (Lua runs with it).

**Free software.** DuffOS is under the GNU General Public License, version 3, and what programs are built with is under the MIT licence: a program for DuffOS may have any licence. `LICENSING.md` in the repository says it for each part, and *Settings > About > Licences...* has the texts.

**Updating.** DuffOS 0.6.0 cannot be updated: it knows no updates. Copy what you want to keep, and install this version from its image. Those after it can come as an update, which is signed with the key of DuffOS (`72ae d129 90d1 ad9f`). Packages made for 0.6.0 run on, and are asked about once.

## Downloads

| File | What it is | How to use it |
|---|---|---|
| `DuffOS-@VERSION@.iso` | Live medium | Attach it as the CD of a UEFI virtual machine with 192 MiB of memory or more and start from it. The files are kept in memory: what is written is gone after a restart. |
| `DuffOS-@VERSION@-vmware.zip` | Virtual machine for VMware Workstation and Player | Unpack it, open `DuffOS.vmx` in VMware and power the machine on. What is written stays on the virtual disk. |
| `DuffOS-@VERSION@-qemu.zip` | Disk image for QEMU, with scripts that start it | Unpack it and run `run.ps1` (Windows) or `run.sh` (Linux, macOS). What is written stays in the disk image. |
| `SHA256SUMS.txt` | SHA-256 checksums of the three files above | `sha256sum --check SHA256SUMS.txt` |

The two archives each have a `README.txt` with the details.

## What it needs

* A 64-bit x86 machine with UEFI firmware. Secure Boot has to be off: nobody has signed these files, neither Microsoft nor this project. To keep it on, build DuffOS signed with a key of your own and give that to the firmware of the computer; `docs/SECURE-BOOT.md` in the repository says how.
* A keyboard and a mouse: PS/2 devices, or USB devices on an xHCI (USB 3) controller, also behind a hub. The packaged VMware machine has no USB controller, which makes them PS/2 devices there.
* For the disk image, a disk on a SATA (AHCI) controller, an NVMe disk, or a USB disk or stick.
* For the network, a cable and an Ethernet adapter of Intel's or of Realtek's. Both packaged machines have one, on the network QEMU or VMware makes out of the host's. The drivers for the adapters on the boards of PCs were written from documents and have never been run; the boot log says so of such an adapter. Without one that DuffOS knows it starts without a network and says so.

These files were built and tested by the CI of this repository for the tagged commit. They run in QEMU. In VMware Workstation 0.6.0 was tried, and this version not yet. DuffOS has the drivers a PC needs to be started from a USB stick and used with a USB keyboard and mouse, but it has never been run on one. In the repository `docs/testing` says what was tested and how, and what to do for a first try on a PC.
