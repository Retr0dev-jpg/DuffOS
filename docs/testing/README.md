# Testing

**Code:** `tests/`, `crates/`, `xtask/src/scenarios.rs`, `xtask/src/script/`, `scripts/check-images.sh`, `scripts/test.sh`

DuffOS is tested in two layers: tests that run on the build machine, and scenarios that start the real images in QEMU
and use them. Another system checks the images, and a person goes through what no program can see.

## What there is

| Layer | Command | What it is for |
|---|---|---|
| [Host tests](host-tests.md) | `cargo test` | the logic without hardware: several thousand tests |
| [Scenarios](scenarios.md) | `cargo xtask test` | the whole system in QEMU, with keyboard, mouse, disks, network and power cuts: more than 1,000 of them, hours on one computer |
| [Check of the images](image-checks.md) | `scripts/check-images.sh` | Linux and a second reader of DuffFS read what the build tool and DuffOS have written |
| [Checklist for a virtual machine](manual-checklist.md) | by hand | what needs eyes, a hand or VMware |
| [Installing and disks](manual-install.md), [devices](manual-hardware.md), [laptops, power and speed](manual-laptops.md) | by hand | what needs disks that may be lost, or a real computer |

The CI runs the first three: see [What the CI does](../building/ci.md). `scripts/test.sh` runs the first two one after
the other.

## What to run after a change

1. The tests of the crate you changed: `cargo test -p duffos-net`, for example.
2. The scenarios of your part: `cargo xtask test n-net`. [Groups of scenarios](scenario-list.md) says which letters
   belong to what.
3. After a change in the kernel, the same scenarios with four processors: add `--smp 4`.
4. `cargo test` for everything, which also checks the links and paths in the documents.
5. After a change in what is written to a disk or an image, [the check of the images](image-checks.md).

Leave the rest to the CI. Never run two `cargo` commands at once in one checkout, and change no source while scenarios
run.

A program that is changed in `DuffOS Apps` is tested by the scenarios here; `cargo test` in that folder covers its
build tool and its libraries.

## What was tried outside QEMU

**DuffOS was never run on a real computer.** What that means for each part is in
[Untested hardware](untested-hardware.md); [A first try on a PC](first-pc.md) says how to begin.

In VMware Workstation 26 it ran up to version 0.6.0 and not since:

| Part | In VMware |
|---|---|
| Start, shutdown, *Restart*, the desktop and its programs by keyboard, 1280x800 and 1920x1080, installing a package | yes |
| The ISO image in the CD drive, with 128 MB of memory and no disk | yes, with an early version |
| USB 3 controller, USB disk as the disk of the system, USB keyboard | yes |
| The mouse with windows, menus, icons and dragging | no: the tools that drove VMware cannot move the pointer |
| USB mouse, hubs, plugging in and pulling out | no |
| Several processors, NVMe, sound, interrupts by message, the power button, and all else that is new in 0.7.0 | no |

The size that a screen names in its EDID was never read from a real one: neither firmware passes it on, so *Automatic*
has always given 1280x800. [What is not covered](not-covered.md) has the whole list of gaps.

Outside VMware, hardware virtualization was tried under Windows only (`--accel whpx`, scenario `m4-whpx`): a restart does not come back
there.
