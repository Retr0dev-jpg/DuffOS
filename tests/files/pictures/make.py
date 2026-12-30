#!/usr/bin/env python3
# Makes the pictures beside this file, for the scenarios of the program Pictures: files of
# every kind it shows, written by a program that knows nothing of DuffOS (Pillow 13.0), and
# files it cannot show. They are in the repository because not every computer that runs the
# scenarios has Pillow. What is in them is drawn here, with numbers that are always the same.
import math, os, random, struct, zlib
from io import BytesIO
from PIL import Image, ImageDraw, ImageFilter

here = os.path.dirname(os.path.abspath(__file__))


def path(name):
    return os.path.join(here, name)


def mix(a, b, part):
    return tuple(round(one + (other - one) * part) for one, other in zip(a, b))


def rows(width, height, stops):
    """A picture whose rows go from one colour to the next: [(part of the height, colour)]."""
    picture = Image.new('RGB', (1, height))
    for y in range(height):
        at = y / (height - 1)
        (low, one), (high, other) = next(pair for pair in zip(stops, stops[1:]) if at <= pair[1][0])
        picture.putpixel((0, y), mix(one, other, (at - low) / (high - low)))
    return picture.resize((width, height))


def ridge(width, seed, base, rough):
    """The line of a range of hills."""
    chance = random.Random(seed)
    waves = [(chance.uniform(1, 2.2) * 2 ** n, chance.uniform(0, math.tau), rough / 1.9 ** n) for n in range(7)]
    return [base + sum(size * math.sin(x / width * math.tau * often + begin) for often, begin, size in waves) for x in range(width)]


def valley(width, height):
    """Hills behind a lake, at the end of the day."""
    picture = rows(width, height, [(0, (46, 82, 138)), (0.35, (140, 160, 190)), (0.55, (250, 196, 140)), (1, (250, 170, 110))])
    glow = Image.new('L', (width, height), 0)
    sun = (width * 0.66, height * 0.40)
    ImageDraw.Draw(glow).ellipse([sun[0] - 130, sun[1] - 130, sun[0] + 130, sun[1] + 130], fill=150)
    picture.paste((255, 226, 170), (0, 0), glow.filter(ImageFilter.GaussianBlur(70)))
    draw = ImageDraw.Draw(picture)
    draw.ellipse([sun[0] - 34, sun[1] - 34, sun[0] + 34, sun[1] + 34], fill=(255, 246, 214))
    shore = round(height * 0.70)
    for seed, base, rough, colour in [(3, 0.44, 46, (150, 140, 170)), (8, 0.53, 40, (104, 104, 142)), (5, 0.61, 26, (62, 76, 102)), (11, 0.67, 12, (30, 48, 58))]:
        line = ridge(width, seed, height * base, rough)
        draw.polygon([(0, shore), *enumerate(line), (width, shore)], fill=colour)
    # Trees in front of the water, and all of it once more in the lake.
    chance = random.Random(4)
    for _ in range(150):
        x, tall = chance.uniform(0, width), chance.uniform(14, 52)
        draw.polygon([(x - tall / 5, shore), (x, shore - tall), (x + tall / 5, shore)], fill=mix((14, 30, 32), (32, 56, 50), chance.random()))
    above = picture.crop((0, 2 * shore - height, width, shore)).transpose(Image.Transpose.FLIP_TOP_BOTTOM)
    lake = Image.blend(above, Image.new('RGB', above.size, (40, 66, 96)), 0.35)
    for y in range(lake.height):
        row = lake.crop((0, y, width, y + 1))
        picture.paste(row, (0, shore + y))
        picture.paste(row, (round(3 * math.sin(y / 3) * (1 + y / 90)), shore + y))
    grain = random.Random(1)
    noise = Image.frombytes('L', (width, height), bytes(grain.randrange(118, 139) for _ in range(width * height)))
    return Image.blend(picture, Image.merge('RGB', [noise] * 3), 0.10)


def tower(width, height):
    """A lighthouse, higher than wide."""
    picture = rows(width, height, [(0, (92, 142, 196)), (0.75, (206, 226, 238)), (1, (206, 226, 238))])
    draw = ImageDraw.Draw(picture)
    draw.rectangle([0, height * 0.80, width, height], fill=(38, 92, 122))
    draw.ellipse([-width * 0.2, height * 0.76, width * 0.9, height * 1.2], fill=(98, 104, 92))
    middle, foot, top = width * 0.42, height * 0.79, height * 0.28
    for part in range(6):
        low, high = foot + (top - foot) * part / 6, foot + (top - foot) * (part + 1) / 6
        half = [70 - 28 * step / 6 for step in (part, part + 1)]
        draw.polygon([(middle - half[0], low), (middle + half[0], low), (middle + half[1], high), (middle - half[1], high)],
                     fill=(206, 58, 48) if part % 2 else (246, 244, 238))
    draw.rectangle([middle - 52, top - 12, middle + 52, top], fill=(44, 50, 58))
    draw.rectangle([middle - 30, top - 74, middle + 30, top - 12], fill=(255, 232, 150), outline=(44, 50, 58), width=6)
    draw.polygon([(middle - 42, top - 74), (middle, top - 116), (middle + 42, top - 74)], fill=(206, 58, 48))
    return picture.filter(ImageFilter.GaussianBlur(0.8))


def leaf(side):
    """A leaf with its shadow on nothing at all."""
    big = 3 * side
    shape = Image.new('L', (big, big), 0)
    edge = []
    for step in range(101):
        at = step / 100
        edge.append((big * (0.18 + 0.64 * at), big * (0.82 - 0.64 * at), big * 0.30 * math.sin(math.pi * at) ** 0.8))
    turn = math.sqrt(0.5)
    points = [(x - turn * wide, y - turn * wide) for x, y, wide in edge] + [(x + turn * wide, y + turn * wide) for x, y, wide in reversed(edge)]
    ImageDraw.Draw(shape).polygon(points, fill=255)
    colour = rows(big, big, [(0, (150, 206, 84)), (1, (34, 122, 62))])
    draw = ImageDraw.Draw(colour)
    draw.line([(big * 0.10, big * 0.90), (big * 0.80, big * 0.20)], fill=(222, 240, 178), width=big // 60)
    for x, y, wide in edge[12:92:10]:
        for side_x, side_y in [(-1, 0.1), (-0.1, 1)]:
            draw.line([(x, y), (x + side_x * wide * 1.1, y - 0.55 * wide + side_y * wide)], fill=(196, 226, 146), width=big // 120)
    shape = shape.resize((side, side), Image.Resampling.LANCZOS)
    colour = colour.resize((side, side), Image.Resampling.LANCZOS)
    shadow = Image.new('L', (side, side), 0)
    shadow.paste(shape, (side // 28, side // 22))
    shadow = shadow.filter(ImageFilter.GaussianBlur(side / 60)).point(lambda value: value * 110 // 255)
    under = Image.merge('RGBA', [Image.new('L', (side, side), 0)] * 3 + [shadow])
    return Image.alpha_composite(under, Image.merge('RGBA', [*colour.split(), shape]))


def hut(width, height):
    """A hut in front of hills. There is little to see in it, so its file is small."""
    picture = Image.new('RGB', (width, height), (150, 190, 224))
    draw = ImageDraw.Draw(picture)
    draw.ellipse([width * 0.68, height * 0.12, width * 0.80, height * 0.28], fill=(255, 238, 180))
    draw.polygon([(0, height * 0.62), (width * 0.3, height * 0.36), (width * 0.62, height * 0.64), (width, height * 0.5), (width, height), (0, height)],
                 fill=(118, 140, 134))
    draw.rectangle([0, height * 0.72, width, height], fill=(196, 178, 120))
    left, top, right, foot = round(width * 0.40), round(height * 0.52), round(width * 0.54), round(height * 0.74)
    draw.rectangle([left, top, right, foot], fill=(146, 62, 48))
    draw.polygon([(left - 80, top), ((left + right) // 2, top - 330), (right + 80, top)], fill=(70, 60, 62))
    draw.rectangle([left + 90, top + 220, left + 270, foot], fill=(244, 240, 230))
    # The bars of the window are four pixels wide, so they are lost in a smaller picture.
    for x in range(left + 360, left + 600, 8):
        draw.rectangle([x, top + 220, x + 3, top + 460], fill=(244, 240, 230))
    return picture


def clock(side, frames):
    """A hand that goes round, in so many pictures."""
    for number in range(frames):
        picture = Image.new('RGB', (2 * side, 2 * side), (246, 240, 226))
        draw = ImageDraw.Draw(picture)
        draw.ellipse([16, 16, 2 * side - 16, 2 * side - 16], fill=(255, 255, 255), outline=(52, 72, 96), width=14)
        for mark in range(12):
            angle = math.tau * mark / 12
            ends = [(side + math.sin(angle) * far, side - math.cos(angle) * far) for far in (side * 0.72, side * 0.82)]
            draw.line(ends, fill=(52, 72, 96), width=8)
        angle = math.tau * number / frames
        draw.line([(side, side), (side + math.sin(angle) * side * 0.64, side - math.cos(angle) * side * 0.64)], fill=(206, 58, 48), width=12)
        draw.ellipse([side - 14, side - 14, side + 14, side + 14], fill=(52, 72, 96))
        yield picture.resize((side, side), Image.Resampling.LANCZOS)


def moving(name, pictures, ms, **more):
    pictures = [picture.quantize(48, dither=Image.Dither.NONE) for picture in pictures]
    pictures[0].save(path(name), save_all=True, append_images=pictures[1:], duration=ms, **more)


def chunk(name, data):
    return struct.pack('>I', len(data)) + name + data + struct.pack('>I', zlib.crc32(name + data))


def png(width, height, data):
    """A PNG of one byte for a pixel."""
    head = struct.pack('>IIBBBBB', width, height, 8, 0, 0, 0, 0)
    return b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', head) + chunk(b'IDAT', data) + chunk(b'IEND', b'')


valley(1200, 900).save(path('valley.jpg'), quality=80)
valley(600, 450).save(path('valley-steps.jpg'), quality=85, progressive=True)

# As a telephone writes it: on its side, and beside it how it was held.
exif = Image.Exif()
exif[0x0112] = 6
tower(600, 900).transpose(Image.Transpose.ROTATE_90).save(path('tower.jpg'), quality=80, exif=exif)

leaf(480).save(path('leaf.png'), optimize=True)

moving('clock.gif', list(clock(200, 12)), 100, loop=0)
# This one is shown once, and then the last picture stays.
moving('once.gif', list(clock(120, 5)), 100)

# Fifty large pictures in a second, more than an emulated computer can make.
fast = []
for number in range(8):
    picture = Image.new('RGB', (1600, 1200), (52, 72, 96))
    ImageDraw.Draw(picture).rectangle([200 * number, 0, 200 * number + 199, 1199], fill=(245, 197, 82))
    fast.append(picture)
moving('fast.gif', fast, 20, loop=0)

# Three that are as large as photographs: an emulated computer is busy with each of them
# for so long that several keys are pressed meanwhile.
slow = []
for number in range(3):
    picture = Image.new('RGB', (6400, 4800), (30, 48, 58))
    ImageDraw.Draw(picture).rectangle([0, 1600 * number, 6399, 1600 * number + 1599], fill=(150, 206, 84))
    slow.append(picture)
moving('slow.gif', slow, 20, loop=0)

# Half of a picture.
with open(path('leaf.png'), 'rb') as file:
    whole = file.read()
with open(path('broken.png'), 'wb') as file:
    file.write(whole[:len(whole) // 20])
# One with another name than it should have.
web = BytesIO()
leaf(60).convert('RGB').save(web, 'WEBP', quality=50)
with open(path('web.jpg'), 'wb') as file:
    file.write(web.getvalue())
# A small file that says it is larger than any computer has memory for.
with open(path('huge.png'), 'wb') as file:
    file.write(png(100_000, 80_000, zlib.compress(b'\0' * 1000)))
# One that takes a while to be read, on a fast computer too: eighty million pixels, each of
# them worked out from the three around it (Paeth), all of one grey.
row = b'\4' + b'\0' * 10_000
first = b'\1' + b'\x9c' + b'\0' * 9999
with open(path('long.png'), 'wb') as file:
    file.write(png(10_000, 8000, zlib.compress(first + row * 7999, 9)))
# As large as a camera makes them: seventeen million pixels, and a GIF of twelve million that
# does not move.
hut(4800, 3600).save(path('hut.jpg'), quality=70, optimize=True)
hut(4000, 3000).quantize(16, dither=Image.Dither.NONE).save(path('hut.gif'))
