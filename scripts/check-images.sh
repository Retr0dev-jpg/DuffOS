#!/bin/sh
# Checks the images in build/ with readers that share no code with DuffOS or
# with its build tool: the partition table, ISO 9660 and FAT code of Linux,
# "fsck.vfat", and for DuffFS, which Linux does not know, the program
# "duff-read", whose author had read docs/DUFFFS.md and not the driver
# (crates/fs/tests/duff_reader). The build tool leaves it in target/debug
# when it makes an image or runs scenarios.
#
# Without an argument, the images as the build tool made them:
#
#     cargo xtask image && cargo xtask iso && sudo scripts/check-images.sh
#
# The root file system is DuffFS on the disk image, or FAT32 if it was made with
# "--file-system fat32", and always FAT32 on the ISO image; the type of its
# partition says which. It has to hold what is in rootfs/ and the programs,
# each at the place the list of the programs names and byte for byte as it
# was built, and what the build tool adds: for a new desktop the folder
# /Home/Desktop with its seven shortcuts and the empty folder of the
# Recycle Bin, the four files of the font, what others have written in the system
# with its licences, the texts of the languages of both
# folders, and what a computer starts with that DuffOS is installed on: the
# kernel, the boot manager and the list of their sums. The live system of the
# ISO image has one shortcut more, for "Install DuffOS". Nothing else. The
# programs are looked for in "../DuffOS Apps", or in the folder the variable
# DUFFOS_APPS names (sudo does not pass it on by itself).
#
# With "written", the root file system of the disk image after DuffOS has
# written to it and has been shut down, by a scenario for example:
#
#     cargo xtask test m4-shell && sudo scripts/check-images.sh written
#
# Needs Linux and root: the images are attached as loop devices and mounted,
# read-only. Nothing is written to them. Without "fsck.vfat" (it is part of
# the dosfstools) the FAT volumes as the build tool made them are only mounted
# and compared; one that DuffOS wrote to cannot be checked at all.
set -eu
cd "$(dirname "$0")/.."

case "${1:-}" in
    "") written=no ;;
    written) written=yes ;;
    *) echo "usage: $0 [written]" >&2; exit 2 ;;
esac

kernel=target/x86_64-unknown-uefi/release/duffos-kernel.efi
manager=target/x86_64-unknown-uefi/release/duffos-bootmgr.efi
# The version of the workspace is that of the system.
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
image=build/duffos.img
iso=build/duffos.iso
# What reads a DuffFS volume, and the types of the partitions for the two kinds
# of a root file system.
reader=target/debug/duff-read
duff_type=D0FF0500-5C21-4D1F-8021-445546464F53
fat_type=EBD0A0A2-B9E5-4433-87C0-68B6B72699C7
# The folder of the programs, and where Cargo leaves what it builds there.
apps=${DUFFOS_APPS:-../DuffOS Apps}
built="$apps/target/x86_64-unknown-none/release"
# The same for the programs that calculate with floating-point numbers.
built_float="$apps/target/x86_64-unknown-linux-musl/release"

work=$(mktemp -d)
# What a root file system has to hold; see "expected_volume".
expected=$(mktemp -d)
# Copies of what is on volumes that Linux cannot mount.
copies=$(mktemp -d)
# What has to be undone at the end, the last thing first: "mount:<folder>"
# and "loop:<device>". (One image lies inside another, so the order counts.)
undo=""

cleanup() {
    for step in $undo; do
        case "$step" in
            mount:*) umount "${step#mount:}" || true ;;
            loop:*) losetup -d "${step#loop:}" || true ;;
        esac
    done
    # Only removes the empty folders: nothing may be left mounted in there.
    find "$work" -depth -type d -exec rmdir {} \; 2>/dev/null || true
    rm -f "$work"/*.expected "$work"/*.found 2>/dev/null || true
    rmdir "$work" 2>/dev/null || true
    # Copies only: nothing is ever mounted in there.
    rm -rf "$expected" "$copies"
}
trap cleanup EXIT

fail() {
    echo "check-images: $*" >&2
    exit 1
}

# Prints "first-sector sectors type" of partition $2 of the image file $1,
# as "sfdisk" reads its partition table (sectors of 512 bytes).
partition() {
    sfdisk -d "$1" | sed -n "s/^.*$2 : start= *\([0-9]*\), size= *\([0-9]*\), type=\([0-9A-Fa-f-]*\).*$/\1 \2 \3/p"
}

# Attaches the $3 sectors from sector $2 on of the file $1 as a read-only
# block device and leaves its name in "device". (It must not be called in a
# subshell, or the device would not be detached at the end.)
attach() {
    device=$(losetup --find --show --read-only --offset $(($2 * 512)) --sizelimit $(($3 * 512)) "$1")
    undo="loop:$device $undo"
}

# Mounts the block device or file $1, which holds a file system of type $2,
# on a new folder named $3, and checks a FAT file system first.
mount_as() {
    if [ "$2" = vfat ]; then
        if command -v fsck.vfat >/dev/null 2>&1; then
            fsck.vfat -n "$1" || fail "fsck.vfat found something wrong with $3"
        else
            echo "check-images: fsck.vfat is not installed; $3 is only mounted"
        fi
    fi
    mkdir "$work/$3"
    mount -t "$2" -o ro "$1" "$work/$3"
    undo="mount:$work/$3 $undo"
}

# Leaves in "root" the folder with the files of the root file system called $4,
# which has the partition type $3 and is the $2 sectors from sector $1 on of the
# disk image: mounted by Linux, or copied by the reader of DuffFS. Either
# checks it first.
root_files() {
    case "$3" in
        "$duff_type")
            [ -x "$reader" ] || fail "$reader is missing: \"cargo xtask image\" builds it"
            root=$copies/$4
            "$reader" "$image" "$1" "$2" "$root" || fail "duff-read found something wrong with $4"
            ;;
        "$fat_type")
            attach "$image" "$1" "$2"
            mount_as "$device" vfat "$4"
            root=$work/$4
            ;;
        *) fail "partition 2 of $image is not one of DuffOS ($3)" ;;
    esac
}

# Writes the shortcut called $1 into the folder of the desktop below
# "$expected": the line that says what the file is, and the lines given
# after the name.
shortcut() {
    name=$1
    shift
    printf '%s\n' "DuffOS shortcut 1" "$@" > "$expected/Home/Desktop/$name.link"
}

# Puts into the folder "$expected" what the build tool writes for a new
# desktop: its folder with the seven shortcuts, and the folder the Recycle
# Bin keeps things in, which is empty. The shortcuts are written out here,
# and not taken from the code that makes them: this is a second statement
# of what a new desktop holds, and has to be changed with the first.
expected_desktop() {
    mkdir -p "$expected/Home/Desktop" "$expected/System/Recycle"
    shortcut "Computer" "target = /" "icon = monitor"
    shortcut "Home" "target = /Home" "icon = home-folder"
    shortcut "Documents" "target = /Home/Documents" "icon = documents-folder"
    shortcut "Notepad" "program = notepad"
    shortcut "Command Prompt" "program = prompt"
    shortcut "Settings" "program = settings"
    shortcut "Recycle Bin" "target = /System/Recycle" "icon = bin"
}

# Puts the files of the font into the folder "$expected", as they are on the
# root file system whose files are in the folder $1. The build tool makes them from a
# crate and leaves no copy anywhere, so there is nothing to hold them against
# byte for byte. What is asked instead is that each is there, begins like a
# font file of its height, and is as long as one with 318 characters in two
# weights has to be: width x height bytes for each, behind a head of 56 bytes.
# After that the files of the disk image are what the ISO image has to hold.
expected_fonts() {
    for size in "16 7" "20 9" "24 11" "32 14"; do
        height=${size% *}
        width=${size#* }
        file=System/Fonts/noto-sans-mono-$height.font
        [ -f "$1/$file" ] || fail "/$file is missing"
        # The signature, version 1, the width, the height, two weights and
        # five ranges of characters.
        head=$(head -c 10 "$1/$file" | od -An -v -tu1 | tr -s ' \n' ' ')
        [ "$head" = " 68 70 78 84 1 0 $width $height 2 5 " ] || fail "/$file does not begin like a font file of $height pixels ($head)"
        bytes=$((56 + 2 * 318 * width * height))
        [ "$(wc -c < "$1/$file")" = "$bytes" ] || fail "/$file is not $bytes bytes long"
        cp "$1/$file" "$expected/$file"
    done
}

# Puts the file with the licences of what others have written into the folder
# "$expected", as it is on the root file system whose files are in the folder $1. The
# build tool makes it from the crates that are in what it built, and leaves no copy
# either. So what is asked is that it is there and has in it what has to be in it
# whatever the crates are: the text of the licence of the font, that of the
# library of Rust, and the one most crates have.
expected_licences() {
    file=System/Apps/licences.txt
    [ -f "$1/$file" ] || fail "/$file is missing"
    for words in "SIL OPEN FONT LICENSE" "Apache License" "Permission is hereby granted, free of charge"; do
        tr -s ' \n' ' ' < "$1/$file" | grep -qi "$words" || fail "/$file does not have the words \"$words\""
    done
    cp "$1/$file" "$expected/$file"
}

# Puts the texts of the languages other than English into the folder
# "$expected". A folder in languages/, here and in the folder of the programs,
# is a language. A file that both have is one file on the volume, with an empty
# line between the two parts if the first ends with its line. A program that is
# on the volume as a package has its texts in the package, and "$1" names those.
expected_languages() {
    for from in languages "$apps/languages"; do
        for file in "$from"/*/*.txt; do
            [ -f "$file" ] || continue
            tag=$(basename "$(dirname "$file")")
            name=$(basename "$file" .txt)
            case " $1 " in *" $name "*) continue ;; esac
            to="$expected/System/Languages/$tag/$name.txt"
            mkdir -p "$(dirname "$to")"
            [ ! -s "$to" ] || echo >> "$to"
            cat "$file" >> "$to"
        done
    done
}

# Puts into the folder "$expected" what a computer starts with that DuffOS is
# installed on: the installation takes it from the volume. The list has the form
# of "sha256sum", which writes it here.
expected_boot_files() {
    [ -n "$version" ] || fail "Cargo.toml does not say the version of the system"
    [ -f "$manager" ] || fail "$manager is missing: \"cargo xtask image\" builds it"
    versions=$expected/System/Versions/$version
    mkdir -p "$versions"
    cp "$kernel" "$versions/kernel.efi"
    cp "$manager" "$versions/bootmgr.efi"
    (cd "$versions" && sha256sum kernel.efi bootmgr.efi > contents.txt)
}

# Puts into the folder "$expected" what the root file system of an image
# has to hold but for the font and the licences: what is in rootfs/, the programs, the texts of
# the languages, the boot files, and the new desktop. The list of the programs (programs.txt in their folder)
# names, for each package that is part of the image, the path of its file on
# the volume; a path that ends with ".duff" stands for the package the build
# tool made of the program. The files are the ones Cargo and the build tool
# left behind, so this also says that each program is on the volume byte for
# byte as it was built.
expected_volume() {
    [ -f "$apps/programs.txt" ] || fail "the list of the programs, $apps/programs.txt, is missing"
    cp -R rootfs/. "$expected"
    packed=""
    while read -r package place rest; do
        case "$package" in ""|"#"*) continue ;; esac
        from=$built
        # The word "float" before the path: the program was built for the other
        # Rust target.
        if [ "$place" = float ]; then
            from=$built_float
            place=$rest
        fi
        [ -n "$place" ] || continue
        case "$place" in
            *.duff)
                file="$from/$package.duff"
                packed="$packed $package"
                ;;
            *) file="$from/$package" ;;
        esac
        [ -f "$file" ] || fail "$file is missing: $apps/programs.txt puts it on the volume as $place"
        mkdir -p "$expected$(dirname "$place")"
        cp "$file" "$expected$place"
    done < "$apps/programs.txt"
    expected_languages "$packed"
    expected_boot_files
    expected_desktop
}

# Compares the folder $2 of an image with the folder $1 it was made from,
# which is called $3 in what is printed: the same folders, the same files,
# the same contents. The ".gitkeep" files only keep empty folders in version
# control and are not part of an image.
same_files() {
    (cd "$1" && find . -type d | sort) > "$work/folders.expected"
    (cd "$2" && find . -type d | sort) > "$work/folders.found"
    diff "$work/folders.expected" "$work/folders.found" || fail "the folders of $2 are not those of $3"
    (cd "$1" && find . -type f ! -name .gitkeep | sort) > "$work/files.expected"
    (cd "$2" && find . -type f | sort) > "$work/files.found"
    diff "$work/files.expected" "$work/files.found" || fail "the files of $2 are not those of $3"
    while IFS= read -r file; do
        cmp "$1/$file" "$2/$file" || fail "$2/$file is not what $file is in $3"
    done < "$work/files.expected"
    echo "$(wc -l < "$work/files.expected") files in $(wc -l < "$work/folders.expected") folders are the same as in $3"
}

[ "$(id -u)" = 0 ] || fail "this script has to run as root"

if [ "$written" = yes ]; then
    [ -f "$image" ] || fail "$image is missing"
    echo "== $image: root file system, as DuffOS left it"
    set -- $(partition "$image" 2)
    [ "$#" = 3 ] || fail "$image has no second partition"
    checker="duff-read"
    if [ "$3" = "$fat_type" ]; then
        command -v fsck.vfat >/dev/null 2>&1 || fail "fsck.vfat is not installed, and it is the one that checks the volume"
        checker="fsck.vfat and Linux"
    fi
    root_files "$1" "$2" "$3" written-root
    # Every folder and every file is read to its end.
    ls -lR "$root"
    find "$root" -type f -exec cksum {} + > /dev/null
    echo "check-images: $checker found nothing wrong with the volume DuffOS wrote to"
    exit 0
fi

for file in "$kernel" "$image" "$iso"; do
    [ -f "$file" ] || fail "$file is missing: run \"cargo xtask image\" and \"cargo xtask iso\" first"
done

echo "== $image: partition table"
sfdisk -l "$image"
set -- $(partition "$image" 1)
[ "$#" = 3 ] || fail "$image has no first partition"
[ "$3" = C12A7328-F81F-11D2-BA4B-00A0C93EC93B ] || fail "partition 1 of $image is not an EFI system partition ($3)"
attach "$image" "$1" "$2"
esp=$device
set -- $(partition "$image" 2)
[ "$#" = 3 ] || fail "$image has no second partition"
data="$1 $2 $3"

echo "== $image: boot volume"
mount_as "$esp" vfat image-boot
cmp "$kernel" "$work/image-boot/EFI/BOOT/BOOTX64.EFI" || fail "the kernel on the boot volume of $image is not $kernel"

echo "== $image: root file system"
root_files $data image-root
expected_volume
expected_fonts "$root"
expected_licences "$root"
same_files "$expected" "$root" "rootfs/ with the programs, the font, the licences, the languages, the boot files and the new desktop"

echo "== $iso: partition table"
sfdisk -l "$iso"
set -- $(partition "$iso" 1)
[ "$#" = 3 ] || fail "$iso has no partition table"
[ "$3" = ef ] || fail "the partition of $iso is not an EFI system partition ($3)"
attach "$iso" "$1" "$2"
boot=$device
boot_sectors=$2

echo "== $iso: ISO 9660 file system"
attach "$iso" 0 $(($(wc -c < "$iso") / 512))
mount_as "$device" iso9660 iso
ls -l "$work/iso"
for name in readme.txt boot.cat efiboot.img; do
    [ -f "$work/iso/$name" ] || fail "$iso has no file $name"
done
grep -q "DuffOS" "$work/iso/readme.txt" || fail "readme.txt on $iso does not mention DuffOS"
[ "$(wc -c < "$work/iso/efiboot.img")" = $((boot_sectors * 512)) ] || fail "efiboot.img is not as large as the partition"
cmp "$work/iso/efiboot.img" "$boot" || fail "efiboot.img is not what the partition table of $iso points to"

echo "== $iso: boot volume"
mount_as "$boot" vfat iso-boot
cmp "$kernel" "$work/iso-boot/EFI/BOOT/BOOTX64.EFI" || fail "the kernel on the boot volume of $iso is not $kernel"
live=$work/iso-boot/DUFFOS/LIVE.IMG
[ -f "$live" ] || fail "the boot volume of $iso has no DUFFOS/LIVE.IMG"

echo "== $iso: live image"
sfdisk -l "$live"
set -- $(partition "$live" 1)
[ "$#" = 3 ] || fail "the live image has no partition"
[ "$3" = "$fat_type" ] || fail "the partition of the live image is not a basic data partition ($3)"
sfdisk -d "$live" | grep -q 'name="DuffOS"' || fail "the partition of the live image is not named DuffOS"
attach "$live" "$1" "$2"
mount_as "$device" vfat iso-root
# Whoever starts from a medium finds the program that installs on the desktop.
shortcut "Install DuffOS" "program = setup"
same_files "$expected" "$work/iso-root" "rootfs/ with the programs, the font, the licences, the languages, the boot files and the new desktop of a medium"

echo "check-images: all checks passed"
