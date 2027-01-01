# What is not covered

**Code:** `tests/scenarios/`, `xtask/src/script/`, `xtask/src/usblab/`

What neither the [host tests](host-tests.md) nor the [scenarios](scenarios.md) show, apart from real devices: those are in
[Untested hardware](untested-hardware.md). Read it before you say that something is tested.

## Where tests do not run

| Where or what | What is missing |
|---|---|
| VMware | everything new in 0.7.0, and the mouse in every version: the tools that drive VMware cannot move the pointer |
| Windows as build machine | no scenario has run there since 0.6.0; the CI runs them only when asked. `i6-secure-boot-unsigned` is skipped where the keys of OVMF are not found |
| macOS | nothing was tried |
| QEMU | only with emulated processors. Hardware virtualization was tried under Windows alone, with one scenario |
| How things look | no scenario judges whether a window or a printed page looks right |

## Speed and long use

* How fast anything is, but for keys, menus and the pointer beside programs that compute. Nothing of 0.7.0 was measured on a
  computer with nothing else to do: not several processors, not NVMe against SATA, not the guards, not the PDF Viewer.
* Days of use. No scenario runs for hours: no swap under daily load, no computer that is always short of memory, no sound for an
  evening, no lease renewed after the hours a real server gives.
* Backups over weeks: the days of the scenarios are clocks that were set.
* How long the repair of a large volume takes.

## The network

* **The lab has no faults of the road**: no frame is lost, doubled or out of order, and every answer comes within milliseconds.
* No scenario uses the internet. DuffOS itself has never spoken to a server of the internet over HTTPS; its library has, on the
  build machine. Whether a certificate was revoked is not checked by DuffOS at all.
* An update or a program from a real server, over a slow line. Redirects are tried in the lab only.
* On a running system: a DHCP server that refuses a renewal, two name servers of which the first is silent, a time server with a
  wrong clock. The host tests read such answers.
* Several programs busy on the network at once, and the limit of sockets for all programs together.

## Updates, packages and keys

* **Two versions that really differ.** The newer one of the scenarios is the same source with another number.
* The key of DuffOS: only its owner has the secret half, so all tests use the key in `tests/keys/`. No update was ever signed with the
  real one.
* A catalogue other than the one the runner makes, and packages that need others, but for one pair of samples.
* A package of many megabytes, and a volume that somebody else fills during the installation.
* Only in the host tests: an installation cut off between its two renames, an EFI partition without room for a new kernel, and a program
  made for a newer DuffOS, refused by the Installer.

## Files and disks

* Files of real people. Every picture, song, document and archive was made for the tests or comes from the tests of a
  library. Pictures of 100 million pixels, archives of gigabytes and songs of hours were not tried.
* Volumes damaged by another system, and not by the build tool.
* A disk that answers now one way and now another. In the tests a sector is empty, wrong or unreadable.
* A power cut at every write on FAT32, on the running system: the host tests do that for the driver, the scenarios for DuffFS only.
* A disk that fails while *Install DuffOS* writes, but for one that is pulled out: host tests only.
* Printing into a file whose name has more than 250 bytes.

## Security

Nobody from outside has looked for a way around any of this. The tests try what came to our own mind:

* permissions of programs (`faults.app reach`, `faults.app permissions`), and files of other users;
* the encryption of a disk, and the addresses of programs that cannot be guessed;
* what a program can find out by measuring time, about the kernel or about another one that shares its code. `share: "no"` in a
  program's file turns the sharing off.

Of the words a program can ask for, `usb`, `printer` and `microphone` were never used by one that is not of the system.

## Programs and people

* Programs of others: all that have several windows or threads, or ask for a permission, were written here.
* More than four processors at once with programs of several threads.
* Sixteen users, the most there can be.
* The layouts of the United Kingdom, Germany, France and Spain: typed on the build machine only.
* *Welcome* with somebody who has never seen it, and the system in daily use by anybody.
