#!/usr/bin/env python3
# Makes the sounds beside this file, with a program that knows nothing of DuffOS: ffmpeg
# 6.1.1. They are in the repository because not every computer that runs the tests has it.
# What is heard in them follows from the formula here, which is in ../media/samples.rs as
# well.
import base64, math, os, struct, subprocess
from PIL import Image

here = os.path.dirname(os.path.abspath(__file__))
# How many moments the sounds have.
WAV, FLAC, LOSSY = 1000, 6000, 12000


def path(name):
    return os.path.join(here, name)


def ffmpeg(*options, data=None):
    command = ['ffmpeg', '-hide_banner', '-loglevel', 'error', '-y', *map(str, options)]
    return subprocess.run(command, input=data, stdout=subprocess.PIPE, check=True).stdout


def value(at, channel):
    """A sample with 24 bits: a tone that goes up and down in straight lines, and a hiss."""
    tone = abs((at * (1009 + 211 * channel) & 0xFFFF) - 32768) - 16384
    hiss = (at * 1103515245 + 12345 + channel * 777 >> 16 & 0xFF) - 128
    return tone * 300 + hiss * 16


def raw(channels, sample, frames):
    return b''.join(sample(value(at, channel)) for at in range(frames) for channel in range(channels))


FORMS = {
    'u8': lambda value: bytes([(value >> 16) + 128]),
    's16le': lambda value: struct.pack('<h', value >> 8),
    's24le': lambda value: struct.pack('<i', value)[:3],
    's32le': lambda value: struct.pack('<i', value << 8),
    'f32le': lambda value: struct.pack('<f', value / (1 << 23)),
    'f64le': lambda value: struct.pack('<d', value / (1 << 23)),
}


def sound(name, form, channels, *options, rate=44100, more=()):
    frames = WAV if name.endswith('.wav') else FLAC
    ffmpeg('-f', form, '-ar', rate, '-ac', channels, '-i', '-', *more, '-fflags', '+bitexact', '-flags:a', '+bitexact', *options, path(name),
           data=raw(channels, FORMS[form], frames))


# ---------------------------------------------------------------- WAV
for form, short in [('u8', 'u8'), ('s16le', '16'), ('s24le', '24'), ('s32le', '32'), ('f32le', 'f32'), ('f64le', 'f64')]:
    sound(f'{short}.wav', form, 2, '-c:a', f'pcm_{form}')
sound('mono.wav', 's16le', 1, '-c:a', 'pcm_s16le', rate=8000)
sound('six.wav', 's16le', 6, '-c:a', 'pcm_s16le', rate=48000)
sound('eight.wav', 's24le', 8, '-c:a', 'pcm_s24le', rate=96000)
sound('tags.wav', 's16le', 1, '-c:a', 'pcm_s16le', '-metadata', 'title=Perché no?', '-metadata', 'artist=The Rests', '-metadata', 'album=Silence', '-metadata', 'track=7')
# Written into a pipe, where nobody can go back and put the length in.
piped = ffmpeg('-f', 's16le', '-ar', 44100, '-ac', 1, '-i', '-', '-fflags', '+bitexact', '-c:a', 'pcm_s16le', '-f', 'wav', '-', data=raw(1, FORMS['s16le'], WAV))
open(path('piped.wav'), 'wb').write(piped)
for codec in ['pcm_alaw', 'adpcm_ms', 'adpcm_ima_wav']:
    sound(f'refused-{codec}.wav', 's16le', 1, '-c:a', codec)

# ---------------------------------------------------------------- FLAC
# A picture as the front of an album.
Image.new('RGB', (8, 8), (200, 80, 40)).save(path('cover.png'))
sound('16.flac', 's16le', 2, '-c:a', 'flac')
sound('24.flac', 's24le', 2, '-c:a', 'flac', '-compression_level', 12, '-bits_per_raw_sample', 24)
sound('mono.flac', 's16le', 1, '-c:a', 'flac', '-compression_level', 0, rate=8000)
sound('six.flac', 's16le', 6, '-c:a', 'flac', '-frame_size', 1000, rate=48000)
sound('eight.flac', 's24le', 8, '-c:a', 'flac', '-bits_per_raw_sample', 24, '-frame_size', 2500, rate=96000)
sound('left.flac', 's16le', 2, '-c:a', 'flac', '-ch_mode', 'left_side', '-lpc_type', 'none', '-frame_size', 576)
sound('right.flac', 's16le', 2, '-c:a', 'flac', '-ch_mode', 'right_side', '-lpc_type', 'fixed')
sound('middle.flac', 's16le', 2, '-c:a', 'flac', '-ch_mode', 'mid_side', '-lpc_type', 'cholesky', '-max_prediction_order', 32, rate=192000)
sound('tags.flac', 's16le', 2, '-map', 0, '-map', 1, '-c:a', 'flac', '-c:v', 'copy', '-disposition:v', 'attached_pic', '-metadata', 'title=Perché no?',
      '-metadata', 'artist=The Rests', '-metadata', 'album=Silence', '-metadata', 'track=7/9', more=['-i', path('cover.png')])

# ---------------------------------------------------------------- MP3 and Ogg Vorbis
# What is heard in these is not what they were made of. What it has to be is in heard/, as
# ffmpeg decodes it: FLAC files, which are read here as well. The last bit of a sample may
# be another one, as nobody says how to round.
#
# made.ogg comes from ../media/vorbis.rs and not from here. It is noise, with what Vorbis can
# do and no encoder does.
def music(at, channel):
    """Two tones, of which one climbs, and now and then a click, which needs short blocks."""
    moment = at / LOSSY
    tone = math.sin(at * (0.02 + 0.01 * channel)) * 0.3 + math.sin(at * moment * (0.5 + channel / 9)) * 0.2
    click = 0.4 * (-0.9) ** (at % 3000) if at > 3000 else 0
    return round((tone + click) * 32000)


def lossy(name, channels, *options, rate=44100, more=(), decoder=()):
    data = b''.join(struct.pack('<h', music(at, channel)) for at in range(LOSSY) for channel in range(channels))
    ffmpeg('-f', 's16le', '-ar', rate, '-ac', channels, '-i', '-', *more, '-fflags', '+bitexact', '-flags:a', '+bitexact', *options, path(name), data=data)
    if not name.startswith('refused'):
        hear(name, decoder)


# Its own decoder of Vorbis does not read all that its own encoder writes. This is the one of
# those who have made the format; but with more than two channels ffmpeg mixes them up then.
REFERENCE = ['-c:a', 'libvorbis']


def hear(name, decoder=()):
    end = []
    if name.endswith('.ogg'):
        # It does not see that the sound ends in the middle of a packet, which the last page
        # says.
        with open(path(name), 'rb') as file:
            pages = file.read()
        end = ['-af', f'atrim=end_sample={struct.unpack_from("<q", pages, pages.rindex(b"OggS") + 6)[0]}']
    os.makedirs(path('heard'), exist_ok=True)
    ffmpeg(*decoder, '-i', path(name), '-map', '0:a', '-map_metadata', -1, *end, '-fflags', '+bitexact', '-c:a', 'flac', '-sample_fmt', 's16', '-compression_level', 12, path(f'heard/{name}.flac'))


TAGS = ['-metadata', 'title=Perché no?', '-metadata', 'artist=The Rests', '-metadata', 'album=Silence', '-metadata', 'track=7/9']
NONE = ['-id3v2_version', 0]
lossy('stereo.mp3', 2, '-c:a', 'libmp3lame', '-b:a', '128k', *NONE)
lossy('vbr.mp3', 2, '-c:a', 'libmp3lame', '-q:a', 4, '-joint_stereo', 0, *NONE, rate=48000)
lossy('mono.mp3', 1, '-c:a', 'libmp3lame', '-b:a', '32k', *NONE, rate=22050)
lossy('low.mp3', 1, '-c:a', 'libmp3lame', '-b:a', '8k', *NONE, rate=8000)
lossy('plain.mp3', 2, '-c:a', 'libshine', '-b:a', '64k', '-write_xing', 0, *NONE, rate=32000)
lossy('tags.mp3', 1, '-map', 0, '-map', 1, '-c:a', 'libmp3lame', '-b:a', '64k', '-c:v', 'copy', '-disposition:v', 'attached_pic', '-id3v2_version', 3, *TAGS, more=['-i', path('cover.png')])
# The tags at the end, as they were at first. The number is behind a zero.
fields = [('Perché no?', 30), ('The Rests', 30), ('Silence', 30), ('1996', 4), ('', 28)]
last = b'TAG' + b''.join(text.encode('latin-1').ljust(count, b'\0') for text, count in fields) + bytes([0, 7, 255])
with open(path('mono.mp3'), 'rb') as file:
    whole = file.read()
with open(path('tags-last.mp3'), 'wb') as file:
    file.write(whole + last)

lossy('stereo.ogg', 2, '-c:a', 'libvorbis', '-q:a', 3)
lossy('mono.ogg', 1, '-c:a', 'libvorbis', '-q:a', 0, rate=22050)
lossy('six.ogg', 6, '-c:a', 'libvorbis', '-q:a', 2, rate=48000)
# Written by another program than the one most have.
lossy('other.ogg', 2, '-c:a', 'vorbis', '-strict', -2, '-b:a', '96k', rate=48000, decoder=REFERENCE)
hear('made.ogg', REFERENCE)
with open(path('cover.png'), 'rb') as file:
    cover = file.read()
block = struct.pack('>II', 3, 9) + b'image/png' + struct.pack('>IIIIII', 0, 8, 8, 24, 0, len(cover)) + cover
lossy('tags.ogg', 1, '-c:a', 'libvorbis', '-q:a', 1, *TAGS, '-metadata', 'METADATA_BLOCK_PICTURE=' + base64.b64encode(block).decode())
lossy('refused.ogg', 1, '-c:a', 'libopus', '-b:a', '24k', rate=48000)
lossy('refused.mp2', 1, '-c:a', 'mp2', '-b:a', '32k', rate=24000)
