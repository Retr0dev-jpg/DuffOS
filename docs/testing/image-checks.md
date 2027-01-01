# 3. A second opinion on the images

The disk image and the ISO image are written by the build tool, and DuffOS
reads them with code from this repository. `scripts/check-images.sh` asks a
system that shares none of that code:

```
cargo xtask image && cargo xtask iso && sudo scripts/check-images.sh
```

It needs Linux and root, because it attaches the images as loop devices and
mounts them (read-only). Linux has to find the partition table of the disk
image and both partitions; mount the first and find the kernel on it. The second
has DuffFS, which no Linux knows: there the program `duff-read` reads, whose author
had [docs/DUFFFS.md](../DUFFFS.md) before him and not the driver. (`cargo xtask
image` builds it, as `target/debug/duff-read`. With `--file-system fat32` Linux
mounts that partition as well.) On it have to be exactly the files of `rootfs/`,
the programs, and what the build tool adds: for a new desktop the folder `/Home/Desktop` with its
seven shortcuts, which the script writes out for itself, and the empty folder
`/System/Recycle`; and the four font files in `/System/Fonts`, of which it
knows how each begins and how long it is; the texts of the languages in
`/System/Languages`, put together from both folders; and
`/System/Versions/<version>` with the kernel, the boot manager and the list of
their sums, which `sha256sum` writes once more. Linux also has to find the
partition table of the ISO image; mount it as ISO 9660 and see its three files;
find the boot volume at the place the partition table names and identical to
the file `EFIBOOT.IMG`; mount the boot volume and find the kernel and
`LIVE.IMG` on it; and find in `LIVE.IMG` a partition named `DuffOS` with the
same files as the second partition of the disk image and one shortcut more on
the desktop, *Install DuffOS*. Where `fsck.vfat` is installed, it checks each of
the three FAT file systems first (four with `--file-system fat32`), and anything it
would repair counts as a
failure; `duff-read` checks the one with DuffFS. `fsck.vfat` has one remark on these volumes, which is not a fault: the count of
free clusters is not filled in. The field is optional and `fatfs` leaves it
open; DuffOS fills it in when it unmounts a volume.

The same script looks at what DuffOS writes:

```
cargo xtask test m4-shell && sudo scripts/check-images.sh written
```

Without `--jobs`, that is: with several machines at once each has a disk of
its own under `build/machines`, and the script would look at the one in
`build`, to which nobody has written.

After a scenario that ends with a shutdown, the disk image holds the root
file system as DuffOS left it. With `written`, `duff-read` checks that volume
and reads every folder and every file to its end. If it is FAT32, `fsck.vfat`
checks it (here it has to be installed), and Linux mounts it and reads
everything.

The first time `fsck.vfat` saw the images, in the CI, it reported every
folder on them as damaged: the `fatfs` crate, which the build tool makes
the file systems with, writes the entries `.` and `..` in a way that
Linux, the firmware and DuffOS accept and the specification does not. The
build tool now corrects that (see "Dependencies" in the README).
