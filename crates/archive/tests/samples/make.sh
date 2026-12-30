#!/bin/sh
# Makes the archives beside this file, with programs that know nothing of
# DuffOS: zip 3.0, GNU tar 1.35, gzip 1.12, the jar of Java 21 and Python 3.13.
# The files in them are in ../samples.rs as well, which holds against them what
# is read. They are in the repository because not every computer that runs the
# tests has these programs.
set -e
here=$(cd "$(dirname "$0")" && pwd)
export TZ=UTC LC_ALL=C.UTF-8
work=$(mktemp -d)
cd "$work"

mkdir -p tree/Pictures
python3 - << 'END'
open('tree/letter.txt', 'w').write(''.join(f'{line}: The quick brown fox jumps over the lazy dog.\n' for line in range(1, 61)))
open('tree/empty', 'w').close()
open('tree/Pictures/caffè.txt', 'w').write('short\n')
# What cannot be packed: a row of numbers without a pattern.
seed, noise = 1, bytearray()
for _ in range(700):
    seed = (seed * 1103515245 + 12345) % 2**31
    noise.append(seed >> 16 & 255)
open('tree/noise.bin', 'wb').write(noise)
END
find tree -exec touch -d '2026-12-06 12:50:10' {} +
cd tree
all='letter.txt empty Pictures Pictures/caffè.txt noise.bin'

# zip as people use it; with 64-bit numbers; and into a pipe, where the lengths
# stand behind the files.
zip -q "$here/zip.zip" $all
zip -q -fz "$here/zip-64.zip" $all
zip -q - $all | cat > "$here/zip-pipe.zip"
# What is listed and not unpacked.
zip -q -P secret "$here/zip-password.zip" letter.txt
zip -q -Z bzip2 "$here/zip-bzip2.zip" letter.txt
# A program in front of the archive that knows nothing of it, and one that does.
(head -c 5000 noise.bin; head -c 5000 letter.txt; cat "$here/zip.zip") > "$here/zip-front.zip"
cp "$here/zip-front.zip" "$here/zip-front-told.zip"
zip -q -A "$here/zip-front-told.zip"
(head -c 300 noise.bin; cat "$here/zip-64.zip") > "$here/zip-64-front.zip"
echo 'A comment with PK in it.' | zip -q -z "$here/zip-64.zip" > /dev/null
jar -c -f "$here/java.zip" -M $all 2> /dev/null

python3 - "$here" << 'END'
import os, sys, tarfile, unicodedata, zipfile, zlib
here, order = sys.argv[1], ['letter.txt', 'empty', 'Pictures/', 'Pictures/caffè.txt', 'noise.bin']
with zipfile.ZipFile(f'{here}/python.zip', 'w', zipfile.ZIP_DEFLATED) as made:
    for name in order:
        made.write(name)
    made.comment = b'Made by Python'
# A name in the characters of the first PCs, as zip programs of MS-DOS have
# them, and \ between the folders.
class Old(zipfile.ZipInfo):
    def _encodeFilenameFlags(self):
        return self.filename.replace('/', '\\').encode('cp437'), 0
with zipfile.ZipFile(f'{here}/dos.zip', 'w', zipfile.ZIP_DEFLATED) as made:
    for name in order:
        if not name.endswith('/'):
            info = Old(name, (2026, 12, 6, 12, 50, 10))
            info.compress_type, info.create_system = zipfile.ZIP_DEFLATED, 0
            made.writestr(info, open(name, 'rb').read())
# As a Mac makes them: an accent is a character of its own behind its letter, and nothing
# says that the names are UTF-8.
class Mac(zipfile.ZipInfo):
    def _encodeFilenameFlags(self):
        return unicodedata.normalize('NFD', self.filename).encode(), 0
with zipfile.ZipFile(f'{here}/mac.zip', 'w', zipfile.ZIP_DEFLATED) as made:
    for name, text in (('Perché.txt', 'From the Mac.\n'), ('Città/', ''), ('Città/Così è.txt', 'Così è.\n'), ('Città/Škoda.txt', 'Škoda.\n')):
        info = Mac(name, (2026, 12, 6, 12, 50, 10))
        info.compress_type, info.create_system = zipfile.ZIP_DEFLATED, 3
        info.external_attr = (0o40755 << 16 | 16) if name.endswith('/') else 0o100644 << 16
        made.writestr(info, text)
# The standard way of tar for everything that has no room in a head.
long = 'a folder with a long name/' * 5 + 'and a file with a long name.txt'
with tarfile.open(f'{here}/python.tar', 'w', format=tarfile.PAX_FORMAT) as made:
    for name in order:
        made.add(name.rstrip('/'), recursive=False)
    made.add('letter.txt', long)
    link = tarfile.TarInfo('link')
    link.type, link.linkname = tarfile.SYMTYPE, 'letter.txt'
    made.addfile(link)

# What no program makes, but somebody who means harm: names that lead elsewhere,
# and sizes that lie. A size is in front of the file and in the list at the end.
def written(name, things, lie=None):
    with zipfile.ZipFile(f'{here}/{name}', 'w', zipfile.ZIP_DEFLATED) as made:
        for path, text in things:
            info = zipfile.ZipInfo(path, (2026, 12, 6, 12, 50, 10))
            info.compress_type = zipfile.ZIP_DEFLATED
            made.writestr(info, text)
    if lie:
        archive = bytearray(open(f'{here}/{name}', 'rb').read())
        for mark, size in ((b'PK\x03\x04', 22), (b'PK\x01\x02', 24)):
            at = archive.index(mark) + size
            archive[at:at + 4] = lie.to_bytes(4, 'little')
        open(f'{here}/{name}', 'wb').write(archive)
harm = 'This must not be outside of the folder.\n'
written('names.zip', [('../up.txt', harm), ('/root.txt', harm), ('C:\\drive.txt', harm), ('in/../../out.txt', harm), ('good.txt', 'Good.\n')])
written('small.zip', [('small.txt', 'A' * 2**20), ('good.txt', 'Good.\n')], lie=10)
written('large.zip', [('large.txt', 'A' * 1000), ('good.txt', 'Good.\n')], lie=3 * 2**30)
END

ln letter.txt hard
tar -c --format=gnu --owner=0 --group=0 --no-recursion -f "$here/gnu.tar" ./ $all hard
mkdir -p "$(printf 'a folder with a long name/%.0s' 1 2 3 4 5)"
long="$(printf 'a folder with a long name/%.0s' 1 2 3 4 5)and a file with a long name.txt"
cp -p letter.txt "$long"
tar -r --format=gnu --owner=0 --group=0 --no-recursion -f "$here/gnu.tar" "$long"
tar -c --format=v7 --owner=0 --group=0 --no-recursion -f "$here/v7.tar" $all
tar -c --format=ustar --owner=0 --group=0 --no-recursion -f "$here/ustar.tar" $all "$long"
# A file that is mostly a hole, in both ways tar has for that.
truncate -s 1M holes
printf x | dd of=holes bs=1 seek=524288 conv=notrunc 2> /dev/null
tar -c -S --format=gnu -f "$here/holes-gnu.tar" holes
tar -c -S --format=pax -f "$here/holes-pax.tar" holes

gzip -9 -c "$here/python.tar" > "$here/python.tar.gz"
gzip -c letter.txt > "$here/letter.txt.gz"
# Two behind each other are one file, and an old tape has zeros behind them.
(gzip -c letter.txt; gzip -n -c noise.bin; head -c 512 /dev/zero) > "$here/two.gz"
rm -rf "$work"
