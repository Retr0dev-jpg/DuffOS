# Makes pictures at random, with the programs of this computer, and writes down what
# is to be seen in them. programs.rs starts it:
#
#     python3 -I - folder kind seed count
#
# For each picture there is a line: its file, how far a value may be off, width and
# height, and for one that moves the times. The pixels are in the file with .raw behind
# its name, red, green, blue and what covers the ground, one picture after the other.
import math, os, random, shutil, struct, subprocess, sys, zlib
try:
    from PIL import Image, ImageOps
except ImportError:
    sys.exit('Pillow is not here')

folder, kind, seed, count = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4])
pick = random.Random(seed)


def write(name, data, pixels, size, off=0, times=()):
    path = os.path.join(folder, name)
    if data is not None:
        open(path, 'wb').write(data)
    open(path + '.raw', 'wb').write(pixels)
    print(name, off, *size, *times, sep='\t')


def run(*command, data=b''):
    return subprocess.run([str(part) for part in command], input=data, capture_output=True)


def noise(count):
    """Bytes that are sometimes alike and sometimes not."""
    form = pick.randrange(4)
    if form == 0:
        return pick.randbytes(count)
    if form == 1:
        return bytes([pick.randrange(256)]) * count
    few = [pick.randrange(256) for _ in range(pick.randint(2, 9))]
    if form == 2:
        return bytes(pick.choices(few, k=count))
    step, period = pick.randrange(256), pick.randint(1, 60)
    return bytes((index // period * step + index % 7) & 255 for index in range(count))


# ---------------------------------------------------------------- PNG
def png():
    """With an encoder of its own, for no program here chooses at random: every kind of
    pixels, filters by the row, interlaced or not, and the data cut into pieces."""
    kind, bits = pick.choice([(0, 1), (0, 2), (0, 4), (0, 8), (0, 16), (2, 8), (2, 16), (3, 1), (3, 2), (3, 4), (3, 8),
                              (4, 8), (4, 16), (6, 8), (6, 16)])
    width, height = pick.randint(1, 40), pick.randint(1, 40)
    channels = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}[kind]
    most = (1 << bits) - 1
    data = noise(width * height * channels * 2)
    samples = [struct.unpack_from('>H', data, 2 * index)[0] >> 16 - bits for index in range(width * height * channels)]
    colors = pick.randint(1, 1 << bits) if kind == 3 else 0
    if kind == 3:
        samples = [value % colors for value in samples]
    pixels = [tuple(samples[at:at + channels]) for at in range(0, len(samples), channels)]
    table = pick.randbytes(3 * colors)
    cover = pick.randbytes(pick.randint(0, colors)) if pick.random() < .5 else b''
    hole = pick.choice(pixels) if kind in (0, 2) and pick.random() < .5 else None

    def seen(pixel):
        eight = [value >> 8 if bits == 16 else value * 255 // most for value in pixel]
        if kind == 3:
            index = pixel[0]
            return table[3 * index:3 * index + 3] + (cover[index:index + 1] or b'\xFF')
        alpha = 0 if pixel == hole else eight[-1] if kind in (4, 6) else 255
        return bytes((eight[:3] if kind in (2, 6) else eight[:1] * 3) + [alpha])

    size = max(1, channels * bits // 8)

    def pack(xs, ys):
        """The rows of a round, each with its filter."""
        out, above = b'', None
        for y in ys:
            row, filled = 0, 0
            for x in xs:
                for value in pixels[y * width + x]:
                    row, filled = row << bits | value, filled + bits
            count = (filled + 7) // 8
            row = (row << 8 * count - filled).to_bytes(count, 'big')
            above = above or bytes(count)
            form = pick.randrange(5)
            coded = bytearray([form])
            for index, value in enumerate(row):
                left = row[index - size] if index >= size else 0
                corner = above[index - size] if index >= size else 0
                up = above[index]
                guess = left + up - corner
                nearest = min((left, up, corner), key=lambda near: abs(guess - near))
                coded.append(value - (0, left, up, (left + up) // 2, nearest)[form] & 255)
            out, above = out + coded, row
        return out

    interlaced = pick.random() < .5
    if interlaced:
        rounds = [(0, 8, 0, 8), (4, 8, 0, 8), (0, 4, 4, 8), (2, 4, 0, 4), (0, 2, 2, 4), (1, 2, 0, 2), (0, 1, 1, 2)]
        rows = b''.join(pack(range(x, width, dx), range(y, height, dy)) for x, dx, y, dy in rounds if x < width)
    else:
        rows = pack(range(width), range(height))
    packed = zlib.compress(rows, pick.randrange(10))
    file = b'\x89PNG\r\n\x1A\n'

    def chunk(name, data):
        return struct.pack('>I', len(data)) + name + data + struct.pack('>I', zlib.crc32(name + data))
    file += chunk(b'IHDR', struct.pack('>IIBBBBB', width, height, bits, kind, 0, 0, interlaced))
    if pick.random() < .3:
        file += chunk(b'tEXt', b'Comment\0' + pick.randbytes(pick.randrange(300)))
    if kind == 3:
        file += chunk(b'PLTE', table)
    if cover:
        file += chunk(b'tRNS', cover)
    if hole:
        file += chunk(b'tRNS', struct.pack(f'>{channels}H', *hole))
    while packed:
        length = pick.choice([0, 1, 7, 200, len(packed)])
        file += chunk(b'IDAT', packed[:length])
        packed = packed[length:]
    return file + chunk(b'IEND', b''), b''.join(map(seen, pixels)), (width, height)


# ---------------------------------------------------------------- Pictures for the others
def picture(mode='RGB', most=90):
    """Slopes, a rectangle and some noise."""
    width, height = pick.randint(1, most), pick.randint(1, most)
    waves = [[pick.uniform(.01, .5), pick.uniform(.01, .5), pick.uniform(0, 6)] for _ in range(4)]
    rough = pick.choice([0, 0, 40])
    edge = pick.randrange(width), pick.randrange(height)
    data = bytearray()
    for y in range(height):
        for x in range(width):
            for a, b, c in waves[:3] if x < edge[0] or y < edge[1] else waves[1:]:
                value = 127 + 120 * math.sin(a * x + b * y + c) + (pick.uniform(-rough, rough) if rough else 0)
                data.append(min(255, max(0, int(value))))
    made = Image.frombytes('RGB', (width, height), bytes(data))
    if mode == 'RGBA':
        made.putalpha(Image.frombytes('L', made.size, noise(width * height)))
        return made
    return made.convert(mode)


def rgba(picture):
    return picture.convert('RGBA').tobytes()


# ---------------------------------------------------------------- BMP
def bmp(name):
    path = os.path.join(folder, name)
    form = pick.randrange(6)
    if form < 3 or not shutil.which('convert'):
        made = picture(pick.choice(['1', 'L', 'P', 'RGB', 'RGBA']))
        made.save(path)
        # The last byte of four means nothing in the head that is written here.
        return rgba(made.convert('RGB')), made.size
    if form < 5:
        # Fewer colours than the format has, or ImageMagick makes some of them alike.
        made = picture('RGB', 60).quantize(pick.choice([2, 5, 16, 200]))
        width, height = made.size
        options = pick.choice([['-compress', 'RLE'], ['-compress', 'None'], ['-type', 'TrueColor']])
        kind = pick.choice(['bmp3', 'bmp', 'bmp2'] if options[1] == 'None' else ['bmp3', 'bmp'])
        done = run('convert', '-size', f'{width}x{height}', '-depth', 8, 'rgb:-', *options, f'{kind}:{path}', data=made.convert('RGB').tobytes())
        assert done.returncode == 0, done.stderr
        # It writes what it likes; Pillow says what that is.
        return rgba(Image.open(path)), made.size
    made = picture('RGB')
    width, height = made.size
    if not shutil.which('ffmpeg'):
        made.save(path)
        return rgba(made), made.size
    bits = pick.choice([(5, 5, 5), (5, 6, 5)])
    data = made.tobytes()
    seen, words = bytearray(), b''
    for at in range(0, len(data), 3):
        word = 0
        for value, count in zip(data[at:at + 3], bits):
            value >>= 8 - count
            most = (1 << count) - 1
            word = word << count | value
            seen.append((2 * 255 * value + most) // (2 * most))
        seen.append(255)
        words += struct.pack('<H', word)
    done = run('ffmpeg', '-v', 'error', '-f', 'rawvideo', '-pix_fmt', 'rgb%d%d%dle' % bits, '-s', f'{width}x{height}', '-i', '-',
               '-update', 1, '-y', path, data=words)
    assert done.returncode == 0, done.stderr
    return bytes(seen), made.size


# ---------------------------------------------------------------- JPEG
def jpg(name):
    """What is to be seen is what libjpeg-turbo sees, which is in Pillow."""
    path = os.path.join(folder, name)
    made = picture(most=130)
    width, height = made.size
    form = pick.randrange(4)
    if form == 0 and shutil.which('convert'):
        grid = pick.choice(['1x1', '2x1', '1x2', '2x2', '4x1', '1x4', '4x2', '2x4', '2x1,1x2,1x1', '2x2,2x1,1x1', '1x1,2x2,2x2', '4x1,2x1,1x1'])
        options = pick.choice([[], ['-interlace', 'JPEG'], ['-colorspace', 'CMYK'], ['-colorspace', 'CMYK', '-interlace', 'JPEG']])
        if grid in ('4x2', '2x4'):
            options = options[:2] if 'CMYK' not in options else []
        done = run('convert', '-size', f'{width}x{height}', '-depth', 8, 'rgb:-', *options, '-sampling-factor', grid, '-quality', pick.randint(5, 99),
                   f'jpeg:{path}', data=made.tobytes())
        assert done.returncode == 0, done.stderr
    elif form == 1 and shutil.which('ffmpeg'):
        done = run('ffmpeg', '-v', 'error', '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-s', f'{width}x{height}', '-i', '-', '-strict', -1, '-pix_fmt',
                   pick.choice(['yuvj411p', 'yuvj440p', 'yuvj422p', 'yuvj420p', 'yuvj444p']), '-q:v', pick.randint(1, 31), '-huffman',
                   pick.choice(['default', 'optimal']), '-update', 1, '-y', path, data=made.tobytes())
        assert done.returncode == 0, done.stderr
    else:
        options = dict(quality=pick.randint(1, 100), progressive=pick.random() < .5, optimize=pick.random() < .5)
        if pick.random() < .3:
            options['restart_marker_blocks'] = pick.randint(1, 9)
        if pick.random() < .4:
            exif = Image.Exif()
            exif[0x0112] = pick.randint(1, 8)
            options['exif'] = exif
        mode = pick.choice(['RGB', 'RGB', 'RGB', 'L', 'CMYK'])
        if mode == 'RGB':
            options['subsampling'] = pick.choice(['4:4:4', '4:2:2', '4:2:0'])
        made.convert(mode).save(path, **options)
    seen = ImageOps.exif_transpose(Image.open(path))
    return rgba(seen.convert('RGB')), seen.size


# ---------------------------------------------------------------- GIF
def gif(name):
    path = os.path.join(folder, name)
    made = picture(most=60).quantize(pick.choice([1, 2, 3, 7, 16, 100, 256]))
    options = dict(interlace=pick.randrange(2), optimize=pick.random() < .5)
    if pick.random() < .5:
        options['transparency'] = pick.randrange(max(made.tobytes()) + 1)
    made.save(path, **options)
    back = Image.open(path)
    return rgba(back), back.size


def moving(name):
    """Pictures that differ in places, written by Pillow or ImageMagick, which leave out
    what stays and choose how the next one is laid. ImageMagick says what is seen."""
    path = os.path.join(folder, name)
    width, height = pick.randint(1, 60), pick.randint(1, 50)
    color = lambda: tuple(pick.randrange(256) for _ in range(3))
    ground = Image.new('RGBA', (width, height), color() + (255,))
    pictures = []
    for _ in range(pick.randint(2, 8)):
        last = pictures[-1] if pictures and pick.random() < .5 else ground
        made = last.copy()
        for _ in range(pick.randint(1, 4)):
            x, y = pick.randrange(width), pick.randrange(height)
            made.paste(color() + (pick.choice([255, 255, 0]),), (x, y, min(width, x + pick.randint(1, 30)), min(height, y + pick.randint(1, 30))))
        pictures.append(made)
    times = [pick.randint(2, 50) for _ in pictures]
    loop = pick.choice([None, 1, 2])
    if pick.randrange(2):
        try:
            pictures[0].save(path, save_all=True, append_images=pictures[1:], duration=[10 * time for time in times], interlace=pick.randrange(2),
                             disposal=[pick.choice([0, 1, 2, 3]) for _ in pictures], optimize=pick.random() < .5, **({'loop': loop} if loop else {}))
        except TypeError:
            # When all are alike it writes a single one, and stumbles.
            return None
    else:
        data = b''.join(map(rgba, pictures))
        done = run('convert', '-size', f'{width}x{height}', '-depth', 8, '-dispose', pick.choice(['None', 'Background']), '-delay', pick.randint(2, 50),
                   'rgba:-', '-layers', pick.choice(['OptimizeFrame', 'OptimizeTransparency', 'OptimizePlus', 'Dispose']), '-loop', loop or 1, f'gif:{path}', data=data)
        assert done.returncode == 0, done.stderr
    file = open(path, 'rb').read()
    # Two things on which the programs do not agree with the browsers: that nothing
    # was there before the first picture, and what is beside one that is smaller.
    said = file.index(b'\x21\xF9\x04')
    laid = file.find(b'\x2C\0\0\0\0' + file[6:10], said)
    if file[said + 3] >> 2 & 7 == 3 or laid < 0 or laid > said + 40:
        return None
    done = run('convert', f'gif:{path}', '-coalesce', '-depth', 8, 'rgba:-')
    times = run('convert', f'gif:{path}', '-format', '%T ', 'info:-').stdout.split()
    assert done.returncode == 0 and len(done.stdout) == 4 * width * height * len(times), done.stderr
    # One that is played again shows all of them again.
    rounds = 1 + int.from_bytes(file[file.index(b'NETSCAPE2.0') + 13:][:2], 'little') if b'NETSCAPE2.0' in file and len(times) > 1 else 1
    return done.stdout * rounds, (width, height), [10 * int(time) if int(time) > 1 else 100 for time in times] * rounds


if kind == 'moving' and not shutil.which('convert'):
    sys.exit('ImageMagick is not here')
for number in range(count):
    name = f'{number}.{"gif" if kind == "moving" else kind}'
    if kind == 'png':
        data, pixels, size = png()
        write(name, data, pixels, size)
    elif kind == 'moving':
        made = moving(name)
        if made:
            write(name, None, *made[:2], times=made[2])
    else:
        pixels, size = {'bmp': bmp, 'jpg': jpg, 'gif': gif}[kind](name)
        write(name, None, pixels, size, off=3 if kind == 'jpg' else 0)
