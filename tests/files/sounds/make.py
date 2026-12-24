#!/usr/bin/env python3
# Makes the sounds beside this file, for the scenarios of the program Player: four short
# pieces, one of each kind it plays, one that is long enough to go about in, and files that
# it cannot play. Every piece is one tone of its own, so that a scenario can hear which one
# is played. The files are written by a program that knows nothing of DuffOS (ffmpeg 6.1 with
# LAME and libvorbis; the covers with Pillow 13.0), and are in the repository because not every
# computer that runs the scenarios has it.
import math, os, struct, subprocess, tempfile
from PIL import Image, ImageDraw

here = os.path.dirname(os.path.abspath(__file__))


def path(name):
    return os.path.join(here, name)


def tone(seconds, rate, channels, hertz):
    """A tone that swells and fades a little, with a soft beginning and end."""
    count, frames = seconds * rate, bytearray()
    for at in range(count):
        ends = min(1, at / (rate / 50), (count - 1 - at) / (rate / 50))
        swell = 0.85 + 0.15 * math.cos(math.tau * at / rate / 2)
        value = round(9000 * ends * swell * math.sin(math.tau * hertz * at / rate))
        frames += struct.pack('<h', value) * channels
    return bytes(frames)


def cover(name, sky, sun):
    """A square with a sun in it."""
    picture = Image.new('RGB', (300, 300), sky)
    draw = ImageDraw.Draw(picture)
    draw.ellipse([90, 70, 210, 190], fill=sun)
    draw.rectangle([0, 200, 300, 300], fill=tuple(part // 3 for part in sky))
    picture.save(name)


def write(name, frames, rate, channels, title, artist, album, options, picture=None):
    """Has ffmpeg write a file with these frames."""
    call = ['ffmpeg', '-v', 'error', '-y', '-f', 's16le', '-ar', str(rate), '-ac', str(channels), '-i', '-']
    if picture:
        call += ['-i', picture, '-map', '0', '-map', '1', '-c:v', 'copy', '-disposition:v', 'attached_pic']
    call += ['-metadata', 'title=' + title, '-metadata', 'artist=' + artist, '-metadata', 'album=' + album]
    subprocess.run([*call, *options, '-fflags', '+bitexact', '-flags:a', '+bitexact', path(name)], input=frames, check=True)


with tempfile.TemporaryDirectory() as folder:
    noon, evening = os.path.join(folder, 'noon.png'), os.path.join(folder, 'evening.jpg')
    cover(noon, (120, 170, 220), (255, 240, 190))
    cover(evening, (190, 90, 70), (250, 190, 90))
    day = ('Anna and Bruno', 'One day')
    write('morning.wav', tone(4, 22050, 1, 440), 22050, 1, 'Morning', *day, ['-c:a', 'pcm_s16le'])
    write('noon.flac', tone(4, 44100, 2, 550), 44100, 2, 'Noon', *day, ['-c:a', 'flac'], noon)
    write('evening.mp3', tone(4, 44100, 2, 660), 44100, 2, 'Evening', *day, ['-c:a', 'libmp3lame', '-b:a', '96k', '-id3v2_version', '3'], evening)
    write('night.ogg', tone(4, 44100, 1, 880), 44100, 1, 'Night', *day, ['-c:a', 'libvorbis', '-q:a', '3'])
    write('walk.flac', tone(90, 8000, 1, 330), 8000, 1, 'A walk around the lake', 'Eve', 'One day', ['-c:a', 'flac', '-compression_level', '8'])

# --- What it cannot play, or not all of -------------------------------------------------
flac = open(path('noon.flac'), 'rb').read()
wave = open(path('morning.wav'), 'rb').read()
mp3 = open(path('evening.mp3'), 'rb').read()


def put(name, data):
    with open(path(name), 'wb') as file:
        file.write(data)


# Broken off in the middle, as after a download that was stopped.
put('cut.flac', flac[:len(flac) // 2])
# The blocks that say what it is, and not one frame behind them.
at = 4
while True:
    block = struct.unpack('>I', flac[at:at + 4])[0]
    at += 4 + (block & 0xFFFFFF)
    if block >> 31:
        break
put('hollow.flac', flac[:at])
# It says that it is 4 GB long.
data = wave.index(b'data') + 4
put('lying.wav', wave[:4] + b'\xFF\xFF\xFF\xFF' + wave[8:data] + b'\xF0\xFF\xFF\xFF' + wave[data + 4:])
# Something else is in the middle of it.
middle = len(mp3) // 2
put('damaged.mp3', mp3[:middle] + bytes((7 * at) % 251 for at in range(9000)) + mp3[middle + 9000:])
# A letter whose name ends like that of a song.
put('letter.mp3', b'Dear Eve,\n\nthis is not a song.\n\nBruno\n' * 40)
# A wave without a sound in it.
put('silent.wav', wave[:data] + bytes(4))
# The beginning of a film: a kind that is not played.
put('film.mp3', struct.pack('>I', 24) + b'ftypM4A \0\0\0\0M4A isom' + bytes(400))

# --- What says something about itself that cannot be ------------------------------------
# A wave with 1,000 frames a second, which is slower than anything that is played.
put('slow.wav', wave[:24] + struct.pack('<II', 1000, 2000) + wave[32:data] + struct.pack('<I', 2000) + wave[data + 4:data + 2004])


def checksum(page):
    """What the head of a page of an Ogg has, worked out over the page without it."""
    value = 0
    for byte in page:
        value ^= byte << 24
        for _ in range(8):
            value = (value << 1 ^ (0x04C11DB7 if value >> 31 else 0)) & 0xFFFFFFFF
    return value


# Its last page says that it ends in more than a million years.
ogg = open(path('night.ogg'), 'rb').read()
last = ogg.rindex(b'OggS')
page = ogg[last:last + 6] + struct.pack('<q', 1 << 61) + ogg[last + 14:last + 22] + bytes(4) + ogg[last + 26:]
put('endless.ogg', ogg[:last] + page[:22] + struct.pack('<I', checksum(page)) + page[26:])
