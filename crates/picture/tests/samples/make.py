#!/usr/bin/env python3
# Makes the pictures beside this file, with programs that know nothing of DuffOS:
# Pillow 13.0 (with libjpeg-turbo 3.2 and zlib 1.3), ImageMagick 6.9.12 and ffmpeg.
# They are in the repository because not every computer that runs the tests has these
# programs. What is in them follows from the formulas here, which are in ../samples.rs
# as well; what is in a JPEG only follows from the program that reads it, so those have
# a PNG beside them with what libjpeg-turbo made of them.
import os, struct, subprocess, sys, zlib
from io import BytesIO
from PIL import Image, ImageOps

here = os.path.dirname(os.path.abspath(__file__))
W, H = 37, 29


def path(name):
    return os.path.join(here, name)


def run(*command, data):
    done = subprocess.run(command, input=data, capture_output=True, check=True)
    return done.stdout


def level(x, y):
    return x * 7 + y * 3


def pixel(x, y):
    return level(x, y) & 255, x * y & 255, (x ^ y) * 4 & 255, (x * 9 + y * 5) & 255


def color(index):
    return index * 37 & 255, index * 91 & 255, index * 151 & 255


def cover(index):
    return 255 - index * 40 & 255


grid = [(x, y) for y in range(H) for x in range(W)]


# ---------------------------------------------------------------- PNG
def raw(channels, bits, sample):
    """The samples of a picture as ImageMagick and ffmpeg read them."""
    out = bytearray()
    for x, y in grid:
        for value in sample(x, y):
            out += struct.pack('>H', value) if bits == 16 else bytes([value])
    return bytes(out)


def magick(name, form, bits, sample, *options):
    channels = {'gray': 1, 'graya': 2, 'rgb': 3, 'rgba': 4}[form]
    made = run('convert', '-size', f'{W}x{H}', '-depth', str(bits), '-endian', 'MSB', f'{form}:-', *options, f'png:{path(name)}',
               data=raw(channels, bits, sample))
    assert made == b''


KINDS = {'gray': 0, 'rgb': 2, 'palette': 3, 'graya': 4, 'rgba': 6}
for interlace in ('None', 'PNG'):
    end = '-interlaced.png' if interlace == 'PNG' else '.png'

    def options(kind, bits):
        return ('-interlace', interlace, '-define', f'png:color-type={KINDS[kind]}', '-define', f'png:bit-depth={bits}',
                '-define', 'png:exclude-chunks=all')
    for bits in (1, 2, 4, 8):
        most = (1 << bits) - 1
        magick(f'gray{bits}{end}', 'gray', 8, lambda x, y: [(level(x, y) & most) * 255 // most], *options('gray', bits))
    wide = lambda value: value << 8 | (value * 11 + 5) & 255
    magick(f'gray16{end}', 'gray', 16, lambda x, y: [wide(level(x, y) & 255)], *options('gray', 16))
    magick(f'rgb8{end}', 'rgb', 8, lambda x, y: pixel(x, y)[:3], *options('rgb', 8))
    magick(f'rgb16{end}', 'rgb', 16, lambda x, y: [wide(value) for value in pixel(x, y)[:3]], *options('rgb', 16))
    magick(f'rgba8{end}', 'rgba', 8, pixel, *options('rgba', 8))
    magick(f'rgba16{end}', 'rgba', 16, lambda x, y: [wide(value) for value in pixel(x, y)], *options('rgba', 16))
    magick(f'graya8{end}', 'graya', 8, lambda x, y: pixel(x, y)[::3], *options('graya', 8))
    magick(f'graya16{end}', 'graya', 16, lambda x, y: [wide(value) for value in pixel(x, y)[::3]], *options('graya', 16))
for bits in (1, 2, 4, 8):
    count = min(1 << bits, 100)
    picture = Image.new('P', (W, H))
    picture.putpalette([part for index in range(count) for part in color(index)])
    picture.putdata([level(x, y) % count for x, y in grid])
    picture.save(path(f'palette{bits}.png'), bits=bits)
    picture.save(path(f'palette{bits}-cover.png'), bits=bits, transparency=bytes(cover(index) for index in range(min(count, 5))))
# One colour that is none.
picture = Image.new('L', (W, H))
picture.putdata([level(x, y) & 255 for x, y in grid])
picture.save(path('gray8-hole.png'), transparency=21)
picture = Image.new('RGB', (W, H))
picture.putdata([pixel(x, y)[:3] for x, y in grid])
picture.save(path('rgb8-hole.png'), transparency=pixel(5, 4)[:3], optimize=True)
# With all that a program can write beside the picture.
from PIL import PngImagePlugin
info = PngImagePlugin.PngInfo()
info.add_text('Comment', 'A text' * 50, zip=True)
info.add_itxt('Title', 'Un caffè', 'it', 'Titolo', zip=True)
exif = Image.Exif()
exif[0x0112] = 6
picture.save(path('rgb8-more.png'), pnginfo=info, dpi=(300, 300), exif=exif, icc_profile=b'A profile' * 100)
# One that moves; where nothing moves its first picture is shown.
picture.save(path('moving.png'), save_all=True, append_images=[ImageOps.invert(picture)], duration=100, default_image=False)


# ---------------------------------------------------------------- BMP
for name, form, bits, sample, options in (
        ('v2-1.bmp', 'gray', 8, lambda x, y: [(level(x, y) & 1) * 255], ('-monochrome', 'bmp2')),
        ('v3-4.bmp', 'gray', 8, lambda x, y: [(level(x, y) & 15) * 17], ('-colors', '16', '-type', 'Palette', '-compress', 'None', 'bmp3')),
        ('v3-8-runs.bmp', 'gray', 8, lambda x, y: [(level(x // 5, y) & 15) * 17], ('-type', 'Palette', '-compress', 'RLE', 'bmp3')),
        ('v3-24.bmp', 'rgb', 8, lambda x, y: pixel(x, y)[:3], ('bmp3',)),
        ('v5-24.bmp', 'rgb', 8, lambda x, y: pixel(x, y)[:3], ('bmp',)),
        ('v5-32.bmp', 'rgba', 8, pixel, ('bmp',))):
    channels = {'gray': 1, 'rgb': 3, 'rgba': 4}[form]
    kind = options[-1]
    run('convert', '-size', f'{W}x{H}', '-depth', str(bits), f'{form}:-', *options[:-1], f'{kind}:{path(name)}',
        data=raw(channels, bits, sample))
picture = Image.new('L', (W, H))
picture.putdata([level(x, y) & 255 for x, y in grid])
picture.save(path('v3-8.bmp'))
for name, form in (('ffmpeg-555.bmp', 'rgb555le'), ('ffmpeg-565.bmp', 'rgb565le')):
    green = 6 if '565' in name else 5
    words = b''.join(struct.pack('<H', (r >> 3) << green + 5 | (g >> 8 - green) << 5 | b >> 3)
                     for r, g, b, _ in (pixel(x, y) for x, y in grid))
    run('ffmpeg', '-v', 'error', '-f', 'rawvideo', '-pix_fmt', form, '-s', f'{W}x{H}', '-i', '-', '-update', '1', '-y', path(name), data=words)

# What no program at hand writes: the head of OS/2 1.x, two bits for a pixel, rows from
# the top, and four bits in runs with gaps.
def bmp(name, head, palette, data, place=None):
    at = 14 + len(head) + len(palette) if place is None else place
    open(path(name), 'wb').write(b'BM' + struct.pack('<IHHI', at + len(data), 0, 0, at) + head + palette + data)


def packed(bits, rows, index):
    out = b''
    for y in rows:
        row = 0
        for x in range(W):
            row = row << bits | index(x, y)
        padded = (W * bits + 31) // 32 * 32
        out += (row << padded - W * bits).to_bytes(padded // 8, 'big')
    return out


def palette(count, filler=b'\0'):
    return b''.join(bytes(color(index)[::-1]) + filler for index in range(count))


up, down = range(H - 1, -1, -1), range(H)
bmp('os2-4.bmp', struct.pack('<IHHHH', 12, W, H, 1, 4), palette(16, b''), packed(4, up, lambda x, y: level(x, y) & 15))
bmp('ce-2.bmp', struct.pack('<IiiHHIIiiII', 40, W, H, 1, 2, 0, 0, 0, 0, 0, 0), palette(4), packed(2, up, lambda x, y: level(x, y) & 3))
bmp('downwards-8.bmp', struct.pack('<IiiHHIIiiII', 40, W, -H, 1, 8, 0, 0, 0, 0, 100, 0), palette(100), packed(8, down, lambda x, y: level(x, y) % 100))
# The place of the pixels is that of the palette, as an old program wrote it.
bmp('wrong-place.bmp', struct.pack('<IiiHHIIiiII', 40, W, H, 1, 8, 0, 0, 0, 0, 0, 0), palette(256), packed(8, up, lambda x, y: level(x, y) & 255), 54)
# In every row: seven pixels of the colours 1 and 2 in turn, a gap of five, and nine
# different ones; and three rows further up the same again.
runs = b''
for y in range(0, H, 4):
    runs += bytes([7, 0x12, 0, 2, 5, 0, 0, 9, 0x34, 0x56, 0x78, 0x9A, 0xB0, 0]) + (bytes([0, 0, 0, 2, 0, 3]) if y + 4 < H else bytes([0, 1]))
bmp('runs-4.bmp', struct.pack('<IiiHHIIiiII', 40, W, H, 1, 4, 2, len(runs), 0, 0, 0, 0), palette(16), runs)


# ---------------------------------------------------------------- GIF
picture = Image.new('P', (W, H))
picture.putpalette([part for index in range(100) for part in color(index)])
picture.putdata([level(x, y) % 100 for x, y in grid])
picture.save(path('still.gif'), interlace=0, optimize=False)
picture.save(path('interlaced.gif'), interlace=1, optimize=False, transparency=21)


def moving(name, frames, times=None, sheet=(40, 30)):
    """A GIF whose pictures are rectangles of one colour, some with a hole in them.
    Pillow packs the pixels; the way they lie on the sheet is put around them here,
    because programs that write a GIF choose that themselves."""
    out = b'GIF89a' + struct.pack('<HHBBB', *sheet, 0xF1, 0, 0) + bytes([0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255])
    if times is not None:
        out += b'\x21\xFF\x0BNETSCAPE2.0\x03\x01' + struct.pack('<H', times) + b'\0'
    for left, top, width, height, index, hole, afterwards, time in frames:
        rect = Image.new('P', (width, height), index)
        rect.putpalette([0] * 12)
        if hole:
            rect.paste(0, (width // 4, height // 4, width // 2 + 1, height // 2 + 1))
        file = BytesIO()
        # Pillow does it for those of 16 pixels or more on each side.
        rect.save(file, 'GIF', interlace=1, optimize=False)
        file = file.getvalue()
        body = file.index(struct.pack('<BHHHH', 0x2C, 0, 0, width, height)) + 10
        interlaced = file[body - 1] & 0x40
        if file[body - 1] & 0x80:
            body += 3 * (2 << (file[body - 1] & 7))
        out += b'\x21\xF9\x04' + struct.pack('<BHBB', afterwards << 2 | hole, time, 0, 0)
        out += struct.pack('<BHHHHB', 0x2C, left, top, width, height, interlaced) + file[body:-1]
    open(path(name), 'wb').write(out + b';')


moving('moving.gif', [
    # left, top, width, height, colour, with a hole, what happens afterwards, time
    (0, 0, 40, 30, 1, 0, 1, 10),
    (5, 5, 20, 12, 2, 1, 1, 5),
    (10, 10, 28, 18, 3, 1, 3, 0),
    (0, 0, 9, 9, 2, 0, 2, 7),
    (20, 3, 40, 40, 1, 1, 2, 1),
    (2, 20, 6, 6, 3, 0, 0, 300),
], times=2)
moving('endless.gif', [(0, 0, 40, 30, 1, 0, 0, 3), (3, 3, 4, 5, 2, 0, 0, 4)], times=0)
moving('once.gif', [(0, 0, 40, 30, 1, 0, 0, 3), (3, 3, 4, 5, 2, 0, 0, 4)])
# The sheet is smaller than the first picture.
moving('small-sheet.gif', [(2, 1, 40, 30, 1, 0, 0, 3)], sheet=(0, 3))


# ---------------------------------------------------------------- JPEG
JW, JH = 61, 45


def photo(x, y):
    # Something with slopes, edges and strong colours.
    r = x * 255 // (JW - 1)
    g = y * 255 // (JH - 1)
    b = 255 - r if (x // 9 + y // 7) % 2 else 40
    if (x - 30) ** 2 + (y - 22) ** 2 < 150:
        r, g, b = 250, 240 - 3 * x, 20 + 4 * y
    return r, g, b


photograph = Image.new('RGB', (JW, JH))
photograph.putdata([photo(x, y) for y in range(JH) for x in range(JW)])


def seen(name):
    """What libjpeg-turbo makes of it."""
    picture = ImageOps.exif_transpose(Image.open(path(name)))
    picture.convert('RGB').save(path(name.replace('.jpg', '.seen.png')), optimize=True, icc_profile=None)


for name, options in (
        ('444.jpg', dict(quality=90, subsampling='4:4:4')),
        ('422.jpg', dict(quality=80, subsampling='4:2:2')),
        ('420.jpg', dict(quality=75, subsampling='4:2:0', comment=b'A comment')),
        ('420-steps.jpg', dict(quality=85, subsampling='4:2:0', progressive=True)),
        ('444-steps.jpg', dict(quality=95, subsampling='4:4:4', progressive=True, icc_profile=b'A profile' * 1000)),
        ('restart.jpg', dict(quality=60, subsampling='4:2:0', restart_marker_blocks=2, optimize=True)),
        ('rough.jpg', dict(quality=5)),
        ('rgb.jpg', dict(quality=90, keep_rgb=True))):
    photograph.save(path(name), **options)
    seen(name)
photograph.convert('L').save(path('gray.jpg'), quality=80)
seen('gray.jpg')
photograph.convert('L').save(path('gray-steps.jpg'), quality=80, progressive=True)
seen('gray-steps.jpg')
photograph.convert('CMYK').save(path('cmyk.jpg'), quality=85)
seen('cmyk.jpg')
rgb = photograph.tobytes()
for name, options in (
        ('ycck-steps.jpg', ('-colorspace', 'CMYK', '-interlace', 'JPEG', '-quality', '85')),
        ('411.jpg', ('-sampling-factor', '4x1', '-quality', '70')),
        # The first colour is not the finest one.
        ('odd-grid.jpg', ('-sampling-factor', '1x2,2x1,1x1', '-quality', '80'))):
    run('convert', '-size', f'{JW}x{JH}', '-depth', '8', 'rgb:-', *options, f'jpeg:{path(name)}', data=rgb)
    seen(name)
# One without loss, which is another format under the same name.
run('ffmpeg', '-v', 'error', '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-s', f'{JW}x{JH}', '-i', '-', '-c:v', 'ljpeg', '-pix_fmt', 'bgr24',
    '-f', 'image2', '-update', '1', '-y', path('lossless.jpg'), data=rgb)


def apart(name, picture):
    """A scan for each colour, as a program may write it whose memory is short.
    None at hand does. A grey picture is such a scan, so three of them are put
    together here."""
    def segments(plane):
        file = BytesIO()
        plane.save(file, 'JPEG', quality=80)
        file, at, found = file.getvalue(), 2, []
        while file[at + 1] != 0xDA:
            end = at + 2 + int.from_bytes(file[at + 2:at + 4], 'big')
            found.append(file[at:end])
            at = end
        return found, file[at + 2 + int.from_bytes(file[at + 2:at + 4], 'big'):-2]
    width, height = picture.size
    planes = list(picture.convert('YCbCr').split())
    planes[1:] = [plane.resize(((width + 1) // 2, (height + 1) // 2), Image.BOX) for plane in planes[1:]]
    out = b'\xFF\xD8'
    for segment in segments(planes[0])[0]:
        if segment[1] == 0xC0:
            segment = segment[:2] + struct.pack('>HBHHB', 17, 8, height, width, 3) + bytes([1, 0x22, 0, 2, 0x11, 0, 3, 0x11, 0])
        out += segment
    for number, plane in enumerate(planes, 1):
        out += b'\xFF\xDA' + struct.pack('>HBBBBBB', 8, 1, number, 0, 0, 63, 0) + segments(plane)[1]
    open(path(name), 'wb').write(out + b'\xFF\xD9')


apart('apart.jpg', photograph)
seen('apart.jpg')
for number in range(2, 9):
    exif = Image.Exif()
    exif[0x010F] = 'A maker'
    exif[0x0112] = number
    photograph.crop((0, 0, 24, 16)).save(path(f'turned-{number}.jpg'), quality=90, subsampling='4:4:4', exif=exif)
    seen(f'turned-{number}.jpg')

# Large ones of a single colour, whose files are small. They are for the memory it
# takes to read them.
plain = Image.new('RGB', (800, 600), (200, 90, 30))
plain.save(path('plain.png'), optimize=True)
plain.quantize(2).save(path('plain.gif'))
plain.save(path('plain.jpg'), quality=75, optimize=True)
plain.save(path('plain-steps.jpg'), quality=75, subsampling='4:4:4', progressive=True)
plain.convert('CMYK').save(path('plain-cmyk-steps.jpg'), quality=75, subsampling='4:4:4', progressive=True)
exif = Image.Exif()
exif[0x0112] = 6
plain.save(path('plain-turned.jpg'), quality=75, optimize=True, exif=exif)
