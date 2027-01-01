# Building

`cargo xtask` is the build tool; it is a small Rust program in `xtask/`, so
nothing but Cargo is needed to build.

| Command | Result |
|---------|--------|
| `cargo xtask build` | the programs, and the kernel: `target/x86_64-unknown-uefi/release/duffos-kernel.efi`, and a link map in `build/duffos-kernel.map`. Beside it is the boot manager, `duffos-bootmgr.efi`. The programs come first because the kernel carries a copy of one of them, the Command Prompt |
| `cargo xtask image` | all of that and the disk image `build/duffos.img` |
| `cargo xtask iso` | the kernel and the ISO image `build/duffos.iso` |
| `cargo xtask run` | the disk image (or, with `--iso`, the ISO image), booted in QEMU |
| `cargo xtask vmware` | the disk image as a VMware virtual machine in `build/vmware/` |
| `cargo xtask update-file` | the file that an installed DuffOS is updated with, `build/DuffOS-<version>.dsu`. `--about <text>` puts a line about the version into it, and `--from <version>` says the oldest version that can take it. It is signed if `DUFFOS_SIGNING_KEY` names a key |
| `cargo xtask dist` | the files of a release in `build/dist/`: the ISO image, the file for an update, a folder for VMware, a folder for QEMU |
| `cargo xtask keygen <file>` | a key that packages, updates and a catalogue of programs are signed with: a file with the secret half, which a passphrase opens (see [Keys of whoever publishes DuffOS](keys.md)) |
| `cargo xtask sign <file>...` | nothing new: it signs packages (`.duff`) and updates (`.dsu`), which have the signature inside, and a catalogue, which has it in a file beside it (`.sig`). `--key <file>` or `DUFFOS_SIGNING_KEY` names the key |
| `cargo xtask catalogue <folder>` | the list of the programs and of the DuffOS there are in a folder, `catalogue.txt`, for a web server that shows the folder (see [Keys of whoever publishes DuffOS](keys.md)). It names the newest package of each program and the newest update, with their lengths and sums, and is signed (`catalogue.sig`) if `--key` or `DUFFOS_SIGNING_KEY` names a key |
| `cargo xtask volume <what> <file>` | a volume in a file, a disk image or a disk of this computer: `make` an empty one or one with a folder in it, `list` it (on DuffFS with the owner and the rights of each file), `read` a file out of it, `write` one into it, `check` or `repair` it. It knows FAT32 and DuffFS; for DuffFS there is no other program that could do this. `--partition` names another partition than `DuffOS`, by its name or its number, and `--password` opens one that is encrypted, with its password or its recovery key |
| `cargo xtask words` | nothing: it says which texts of the system and its programs have no translation in one of the languages in `languages/`, and what is wrong in the files there |
| `cargo xtask licences` | `build/licences.txt`, as it goes on the volume; and it says which crates of others are in the system and its programs, under which licences, what those want, and which crates only the build needs (see [Dependencies](dependencies.md)) |
| `cargo xtask acpi-tables` | the ACPI tables of the tests, in `tests/acpi/`, made anew from their sources, and what another interpreter answers about them. It needs `iasl` and `acpiexec` of ACPICA, and nobody needs it who only runs the tests. With `--check` it changes nothing and says what is not as it would be made |

`--file-system fat32` behind `image`, `run`, `vmware`, `test` or `script` gives
the disk image a FAT32 volume instead of one with [DuffFS](../guide/file-system.md), for a
stick or a disk that other systems are to read. The ISO image has FAT32 always:
its files are in memory, where there is no power cut to survive.

`--swap <MiB>` behind `image`, `run` or `vmware` gives the disk image a third
partition, for [memory that is moved to the disk](../guide/swap.md). Without it an image has
none, and only an installation makes one by itself.

`--sign-key <file>` and `--sign-cert <file>` behind `build`, `image`, `iso`,
`run`, `vmware`, `update-file` and `dist` sign the kernel and the boot manager
for Secure Boot, with a key of whoever builds them
([docs/SECURE-BOOT.md](../SECURE-BOOT.md)). `-` as the file of the key is the
standard input. The variables `DUFFOS_SECURE_BOOT_KEY` and
`DUFFOS_SECURE_BOOT_CERT` take the place of the two.

The disk image is a raw 128 MiB disk with a GUID partition table:

| Partition | Start | Size | Contents |
|-----------|-------|------|----------|
| 1, EFI system partition | sector 2048 | 40 MiB | FAT32 with the kernel as `\EFI\BOOT\BOOTX64.EFI`, and the certificate of whoever has signed it, if somebody has, as `\EFI\DUFFOS\duffos.cer` |
| 2, DuffOS data partition named `DuffOS` | sector 83968 | 86 MiB | [DuffFS](../guide/file-system.md), mounted by DuffOS as `/`, filled from the folder `rootfs/`, with the programs, the font files and the texts of the other languages. With `--file-system fat32` it is a basic data partition with FAT32, which other systems show as a drive |

On the second one, in `/System/Versions/0.6.0`, are the kernel once more, the
boot manager, and a list of their sums. *Install DuffOS* takes them from there:
a system that runs has no other way to them, because the first partition is not
mounted. They take a few MiB of the room on every image. (On a disk with
DuffOS installed the same folder has the versions that can be started; see
[Starting an installed system](../guide/starting.md).)

The first one is made by the build tool with the `fatfs` crate (and one
correction, see [Dependencies](dependencies.md)), and so is the second one if it
is to have FAT32; a DuffFS volume is made with the driver of the kernel. The
kernel never formats anything: *Install DuffOS* and *Disks* do. The kernel finds
its root volume by the partition name `DuffOS`, on the disk it was started from
(see "Which disk is the root" in [Design decisions](../decisions/README.md)).

The image can be written to a USB stick or a disk as it is (see
[Real hardware](../guide/real-hardware.md)). It is made for disks and sticks with
sectors of 512 bytes, which nearly all have. A computer does not start from
it on one with sectors of 4096 bytes: the numbers in its tables count
sectors. DuffOS itself reads and writes such a disk.
