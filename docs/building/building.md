# Building

**Code:** `xtask/`, `.cargo/config.toml`, `scripts/`

`cargo xtask` is the build tool, a Rust program in `xtask/`: you need nothing but Cargo to build. What has to be
installed first is in the [quick start](quick-start.md).

## Images and programs

| Command | What it makes |
|---|---|
| `cargo xtask build` | the programs, the kernel (`target/x86_64-unknown-uefi/release/duffos-kernel.efi`), the boot manager beside it (`duffos-bootmgr.efi`), and a link map, `build/duffos-kernel.map` |
| `cargo xtask image` | all that, and the disk image `build/duffos.img` |
| `cargo xtask iso` | all that, and [the ISO image](iso-image.md) `build/duffos.iso` |
| `cargo xtask run` | the disk image, or with `--iso` the ISO image, started in [QEMU](qemu.md) |
| `cargo xtask vmware` | a virtual machine for [VMware](../guide/vmware.md) in `build/vmware/` |

The programs are built before the kernel, because the kernel carries a copy of the Command Prompt. The link map finds
the function for an address that the panic screen shows.

## Updates, releases and keys

| Command | What it does |
|---|---|
| `cargo xtask update-file` | writes `build/DuffOS-<version>.dsu`, the file that an installed DuffOS is updated with. `--about <text>` adds a line about the version, `--from <version>` names the oldest version that can take it |
| `cargo xtask dist` | collects the files of a [release](releases.md) in `build/dist/` |
| `cargo xtask keygen <file>` | makes a [key](keys.md) for signing |
| `cargo xtask sign <file>...` | signs packages (`.duff`), updates (`.dsu`) and catalogues |
| `cargo xtask catalogue <folder>` | writes the [catalogue](keys.md#a-catalogue-on-the-network) of the packages and updates in a folder |

`update-file` and `dist` sign the update if the variable `DUFFOS_SIGNING_KEY` names the file of a key. `sign` and
`catalogue` take that one too, or `--key <file>`.

## Checks and tools

| Command | What it does |
|---|---|
| `cargo xtask test [<part of a name>...]` | runs the [scenarios](../testing/scenarios.md) |
| `cargo xtask words` | says which texts have no translation, and what is wrong in the files of `languages/` |
| `cargo xtask licences` | writes `build/licences.txt` and lists the [crates from outside](dependencies.md) with their licences |
| `cargo xtask docs` | writes the table in `docs/README.md` anew and names links and paths that lead nowhere |
| `cargo xtask volume <what> <file>` | works with a FAT32 or DuffFS volume in a file, a disk image or a Linux block device: `make`, `list`, `read`, `write`, `check`, `repair`. `--partition` names another partition than `DuffOS`; `--password` takes the password or the recovery key of an encrypted one |
| `cargo xtask acpi-tables` | makes the ACPI tables of the tests in `tests/acpi/` anew. It needs `iasl` and `acpiexec` of ACPICA; running the tests does not |

## Options

`cargo xtask help` has them all. The ones you are likely to need:

| Option | For | Meaning |
|---|---|---|
| `--file-system fat32` | `image`, `run`, `vmware`, `test`, `script` | The volume of the disk image has FAT32, which other systems can read, instead of [DuffFS](../guide/file-system.md) |
| `--swap <MiB>` | `image`, `run`, `vmware` | Adds a partition for [swap](../guide/swap.md). Without the option there is none |
| `--features <list>` | `build`, `image`, `iso`, `run`, `vmware`, `update-file` | Features of the kernel, for [test builds](../testing/scenarios.md#builds-for-tests) |
| `--sign-key <file>`, `--sign-cert <file>` | `build`, `image`, `iso`, `run`, `vmware`, `update-file`, `dist` | Signs the kernel and the boot manager for [Secure Boot](../SECURE-BOOT.md) with your own key |
| `--apps <folder>` | all that build, `words`, `licences` | Where the programs are, if not in `DuffOS Apps` beside this folder |

## The disk image

`build/duffos.img` is a raw disk of 128 MiB with a GUID partition table:

| Partition | Start | Size | Contents |
|---|---|---|---|
| 1, EFI system partition | sector 2048 | 40 MiB | FAT32 with the kernel, `\EFI\BOOT\BOOTX64.EFI`; if it is signed for Secure Boot also the certificate, `\EFI\DUFFOS\duffos.cer` |
| 2, named `DuffOS` | sector 83968 | 86 MiB | DuffFS, or FAT32 if asked for. DuffOS mounts it as `/`. It holds the files of `rootfs/`, the programs, the fonts and the translations |

The kernel finds its volume by the partition name `DuffOS`, on the disk it was started from.

The folder `/System/Versions/<version>` on the second partition has a copy of the kernel, the boot manager, and a list
of their sums. *Install DuffOS* takes them from there, because the first partition is not mounted while DuffOS runs.

You can write the image to a USB stick or a disk as it is: see [Real hardware](../guide/real-hardware.md). It is made for
sectors of 512 bytes. A computer does not start from it on a disk with sectors of 4096 bytes, although DuffOS itself can
read and write such a disk.
