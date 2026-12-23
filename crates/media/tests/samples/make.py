#!/usr/bin/env python3
# Makes the sounds beside this file, with a program that knows nothing of DuffOS: ffmpeg
# 6.1.1. They are in the repository because not every computer that runs the tests has it.
# What is heard in them follows from the formula here, which is in ../media/samples.rs as
# well.
import os, struct, subprocess
from PIL import Image

here = os.path.dirname(os.path.abspath(__file__))
# How many moments the sounds have.
WAV, FLAC = 1000, 6000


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
