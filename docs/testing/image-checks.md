# Checking the images with another system

**Code:** `scripts/check-images.sh`, `crates/fs/tests/duff_reader/`, `xtask/src/image.rs`, `xtask/src/iso.rs`

The build tool writes the disk image and the ISO image, and DuffOS reads them with code from the same repository: both
could be wrong in the same way. This script has Linux read them, and for DuffFS, which Linux does not know, the program
`duff-read`. Its author worked from [the description of DuffFS](../DUFFFS.md) and had not seen the driver.

You need Linux, root (the images are attached as loop devices and mounted read-only), and `DuffOS Apps` beside this
folder; the variable `DUFFOS_APPS` names another place. Install `dosfstools` for `fsck.vfat`. The script writes nothing
to the images.

## The images as they were built

```
cargo xtask image && cargo xtask iso && sudo scripts/check-images.sh
```

| Image | What has to be right |
|---|---|
| `build/duffos.img` | the partition table; the kernel on the boot partition; the volume of the system |
| `build/duffos.iso` | the partition table; ISO 9660 with its three files; `efiboot.img` at the place that the table names; the kernel and `LIVE.IMG` in there; the volume in `LIVE.IMG` |

Each volume has to hold exactly this, byte for byte, and nothing else:

* the files of `rootfs/`, and the programs where `programs.txt` in the folder of the programs puts them;
* the texts of the languages, and in `/System/Versions/<version>` the kernel, the boot manager and the list of their sums;
* the folder `/Home/Desktop` with its seven shortcuts (on the ISO image also *Install DuffOS*) and the empty folder
  `/System/Recycle`;
* the four font files and `/System/Apps/licences.txt`. The build tool leaves no copy of these, so the script looks at
  their form: the head and the length of a font, a few sentences in the licences.

If you add something that the build tool puts on the volume, add it to the script as well. It lists the shortcuts for
itself on purpose.

`fsck.vfat` checks every FAT volume, and whatever it would repair is a failure. Without it those volumes are only
mounted and compared. Its remark that the count of free clusters is not filled in is no fault: the field is optional,
and DuffOS fills it in when it unmounts.

## The disk after DuffOS has used it

```
cargo xtask test m4-shell && sudo scripts/check-images.sh written
```

`written` checks the volume in `build/duffos.img` after a scenario that ends with a shutdown, and reads every file to
its end: `duff-read` does it for DuffFS, and for FAT32 `fsck.vfat`, which has to be installed then, and Linux.

Run one scenario only. Several machines at once have their disks in `build/machines/`, and the script would look at a
disk that nobody has written to.

With `--file-system fat32` behind `cargo xtask image` or `cargo xtask test` the volume is FAT32, and Linux itself
mounts it.
