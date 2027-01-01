# DuffOS

DuffOS is a desktop operating system for 64-bit PCs, written from scratch in Rust. It boots through UEFI, shows
what it does while it starts, and brings up a desktop with windows, a taskbar and its own programs. There is no
Linux underneath and no C in it: kernel, drivers, file system, network and desktop are its own.

![The desktop of DuffOS with a Command Prompt, a File Explorer and a Calculator](docs/pictures/desktop.png)

## Try it

Take a file from the [latest release](https://github.com/Retr0dev-jpg/DuffOS/releases/latest):

| File | For | What to do |
|---|---|---|
| `DuffOS-<version>-vmware.zip` | VMware Workstation or Player | Unpack it, open `DuffOS.vmx`, power it on |
| `DuffOS-<version>-qemu.zip` | QEMU | Unpack it, run `run.ps1` (Windows) or `run.sh` (Linux, macOS) |
| `DuffOS-<version>.iso` | Any virtual machine with UEFI | Attach it as the CD. Nothing is kept after a restart, unless you install |

It needs an x86-64 machine with UEFI and 192 MiB of memory for the CD; the two packaged machines have 512 MiB.
Secure Boot has to be off, unless you [sign DuffOS with a key of your own](docs/SECURE-BOOT.md).

> **DuffOS has never run on a real computer.** Everything new in 0.7.0 was tested in QEMU; the last version that
> was tried in VMware is 0.6.0. Do not install it beside data you need.
> [Real hardware](docs/guide/real-hardware.md) says what to expect.

## What is in it

* **A desktop:** windows that snap, notifications, light and dark, English and Italian.
* **Programs:** File Explorer, Notepad, Command Prompt with scripts, Calculator, Player, Pictures, PDF Viewer,
  Camera, Archive, Disks, Backup, Task Manager, Settings.
* **A system to live with:** it installs itself on a disk, beside another system too; users with passwords; an
  encrypted disk; signed updates, and a way back to the version before.
* **A firewall** that asks about each program, and names who it talks to. HTTPS and IPv6.
* **Hardware:** several processors, NVMe, SATA and USB disks, sound, printers, cameras, touchpads, Bluetooth
  keyboards and mice.
* **For programmers:** programs in Rust with an SDK, or in C with a small C library.

[All of it](docs/guide/features.md), and [what it cannot do](docs/guide/limitations.md).

![The same desktop in Italian and in the dark theme, with the Menu open](docs/pictures/desktop-dark-italian.png)

## Build it

You need Rust ([rustup](https://rustup.rs)) and QEMU with its UEFI firmware. The programs are in a repository of
their own, which has to lie beside this one under a name with a blank:

```
git clone https://github.com/Retr0dev-jpg/DuffOS.git
git clone https://github.com/Retr0dev-jpg/DuffOS-Apps.git "DuffOS Apps"
cd DuffOS
cargo xtask run
```

More in [Quick start](docs/building/quick-start.md).

## Documentation

| You want to | Read |
|---|---|
| use DuffOS | [the guide](docs/README.md#using-duffos) |
| write a program for it | [the SDK](docs/sdk/README.md) |
| build, test or release it | [building](docs/README.md#building-and-releasing) and [testing](docs/testing/README.md) |
| understand or change it | [how it works inside](docs/README.md#how-it-works-inside), [why it is as it is](docs/decisions/README.md), and [AGENTS.md](AGENTS.md) |
| know what comes next | [the roadmap](docs/roadmap.md) |

## Licence

The system and its programs are under the GNU General Public License, version 3 ([LICENSE](LICENSE)). The SDK, the
C library and the samples are under the MIT licence ([LICENSE-MIT](LICENSE-MIT)), so a program for DuffOS may have
any licence. [LICENSING.md](LICENSING.md) says which part has which.
