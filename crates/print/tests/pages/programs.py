"""What other programs of this computer make of the documents that are written here, and
documents of theirs. programs.rs calls it with what is to be done, and compares.

The programs know nothing of DuffOS: CUPS, which printed on every Mac and does on most
Linux computers, reads rasters and messages of IPP by its library alone; poppler,
PDFium and pypdf read PDF; ImageMagick writes PostScript and PCL."""

import ctypes, os, random, shutil, struct, subprocess, sys


def missing(what):
    print(f'{what} is not here', file=sys.stderr)
    sys.exit(1)


def cups():
    try:
        return ctypes.CDLL('libcups.so.2')
    except OSError:
        missing('libcups')


def module(name):
    try:
        return __import__(name)
    except ImportError:
        missing(name)


def program(name, *arguments):
    if not shutil.which(name):
        missing(name)
    return subprocess.run([name, *map(str, arguments)], check=True, capture_output=True).stdout


def convert(*arguments):
    """ImageMagick. Windows has another program by this name, and some systems do not let it
    write PostScript."""
    try:
        if b'ImageMagick' not in program('convert', '-version'):
            missing('ImageMagick')
        program('convert', *arguments)
    except subprocess.CalledProcessError as error:
        if '-version' in error.cmd or b'policy' in error.stderr:
            missing('an ImageMagick that may write this')
        sys.exit(error.stderr.decode())


CALLBACK = ctypes.CFUNCTYPE(ctypes.c_ssize_t, ctypes.c_void_p, ctypes.POINTER(ctypes.c_ubyte), ctypes.c_size_t)


def reader(data):
    """Hands bytes to a function of CUPS, a few at a time."""
    place = [0]

    def read(_, buffer, count):
        piece = data[place[0]:place[0] + count]
        ctypes.memmove(buffer, piece, len(piece))
        place[0] += len(piece)
        return len(piece)
    return CALLBACK(read), place


def raster(file, out):
    """Reads PWG raster or URF: a line of numbers for each page, and all dots."""
    library = cups()
    library.cupsRasterOpenIO.restype = ctypes.c_void_p
    library.cupsRasterErrorString.restype = ctypes.c_char_p
    callback, place = reader(open(file, 'rb').read())
    raster = ctypes.c_void_p(library.cupsRasterOpenIO(callback, None, 0))
    head = ctypes.create_string_buffer(1796)
    with open(out, 'wb') as dots:
        while library.cupsRasterReadHeader2(raster, head):
            number = lambda at: struct.unpack_from('=I', head, at)[0]
            text = lambda at: head[at:at + 64].split(b'\0')[0].decode()
            # Resolution, sides, size in points and in dots, bits, bytes of a line, order and
            # kind of colours, pages, directions, quality.
            fields = [276, 280, 272, 368, 352, 356, 372, 376, 384, 388, 392, 396, 400, 420, 452, 456, 460]
            print(text(0) or '-', text(1732) or '-', *map(number, fields))
            line = ctypes.create_string_buffer(number(392))
            for _ in range(number(376)):
                if library.cupsRasterReadPixels(raster, line, len(line)) != len(line):
                    sys.exit(library.cupsRasterErrorString() or 'a line ends too early')
                dots.write(line.raw)
    library.cupsRasterClose(raster)


def poppler(file, out, kind, width, height):
    """Has poppler draw the pages of a PDF, with a dot for each dot."""
    if not shutil.which('pdftoppm'):
        missing('pdftoppm')
    # Poppler takes the next larger whole number for the size of a picture, even if it is
    # one already. So it is asked for a tenth of a dot less.
    close = 72 * (int(width) - 0.1) / 595.28
    size = ['-r', close, '-x', 0, '-y', 0, '-W', width, '-H', height]
    program('pdftoppm', *size, *(['-gray'] if kind == '1' else []), file, out + '-page')
    folder = os.path.dirname(out)
    with open(out, 'wb') as dots:
        for name in sorted(name for name in os.listdir(folder) if name.startswith(os.path.basename(out) + '-page')):
            data = open(os.path.join(folder, name), 'rb').read()
            os.remove(os.path.join(folder, name))
            signature, size, most, picture = data.split(b'\n', 3)
            assert (signature, size, most) == (b'P5' if kind == '1' else b'P6', f'{width} {height}'.encode(), b'255')
            dots.write(picture)


def pdfium(file, out, kind, width, height):
    """The pictures of a PDF as PDFium has them, which is in Chrome, and where they lie."""
    library = module('pypdfium2')
    with open(out, 'wb') as dots:
        for page in library.PdfDocument(file):
            picture, = page.get_objects()
            # The numbers are kept with fewer digits than others have.
            assert [round(edge, 2) for edge in picture.get_bounds()] == [0, 0, 595.28, 841.89], picture.get_bounds()
            bitmap = picture.get_bitmap(render=False)
            assert (bitmap.width, bitmap.height, bitmap.n_channels) == (int(width), int(height), int(kind))
            dots.write(bitmap.to_pil().convert('L' if kind == '1' else 'RGB').tobytes())


def pypdf(file, out, *_):
    """The pictures as they are in the file, unpacked by pypdf, which is in Python."""
    library = module('pypdf')
    document = library.PdfReader(file, strict=True)
    print(document.metadata.title)
    with open(out, 'wb') as dots:
        for page in document.pages:
            (name, picture), = page['/Resources']['/XObject'].items()
            print(*page.mediabox, picture['/Width'], picture['/Height'], picture['/ColorSpace'])
            dots.write(picture.get_object().get_data())


def ipp_library():
    library = cups()
    for name in ['ippNew', 'ippFirstAttribute', 'ippNextAttribute', 'ippAddString', 'ippAddStrings']:
        getattr(library, name).restype = ctypes.c_void_p
    for name in ['ippGetName', 'ippTagString']:
        getattr(library, name).restype = ctypes.c_char_p
    return library


def messages():
    """Reads messages of IPP, one in each line in digits, and says what is in them."""
    library = ipp_library()
    for line in sys.stdin:
        data = bytes.fromhex(line)
        message, (callback, place) = ctypes.c_void_p(library.ippNew()), reader(data)
        # 3 is that all of it was read.
        assert library.ippReadIO(ctypes.c_void_p(1), callback, 1, None, message) == 3 and place[0] == len(data), line
        minor = ctypes.c_int()
        major = library.ippGetVersion(message, ctypes.byref(minor))
        print(f'{major}.{minor.value}', library.ippGetOperation(message), library.ippGetRequestId(message))
        attribute = library.ippFirstAttribute(message)
        while attribute:
            attribute = ctypes.c_void_p(attribute)
            text = ctypes.create_string_buffer(8192)
            library.ippAttributeString(attribute, text, len(text))
            group, kind = library.ippGetGroupTag(attribute), library.ippTagString(library.ippGetValueTag(attribute)).decode()
            print(group, kind, library.ippGetName(attribute).decode(), text.value.decode())
            attribute = library.ippNextAttribute(message)


def answer():
    """What a printer could say about itself, written by CUPS, in digits."""
    library = ipp_library()
    message = ctypes.c_void_p(library.ippNew())
    library.ippSetVersion(message, 2, 0)
    library.ippSetStatusCode(message, 0)
    library.ippSetRequestId(message, 7)
    OPERATION, PRINTER = 1, 4
    strings = lambda group, kind, name, *values: library.ippAddStrings(
        message, group, kind, name.encode(), len(values), None, (ctypes.c_char_p * len(values))(*(value.encode() for value in values)))
    strings(OPERATION, 0x47, 'attributes-charset', 'utf-8')
    strings(OPERATION, 0x48, 'attributes-natural-language', 'en')
    strings(PRINTER, 0x41, 'printer-info', 'Stampante al secondo piano, città')
    strings(PRINTER, 0x41, 'printer-make-and-model', 'EPSON ET-2750 Series')
    library.ippAddInteger(message, PRINTER, 0x23, b'printer-state', 5)
    strings(PRINTER, 0x44, 'printer-state-reasons', 'marker-supply-low-warning', 'media-empty-error')
    library.ippAddBoolean(message, PRINTER, b'printer-is-accepting-jobs', 1)
    library.ippAddBoolean(message, PRINTER, b'color-supported', 1)
    strings(PRINTER, 0x49, 'document-format-supported', 'application/octet-stream', 'image/pwg-raster', 'image/urf', 'image/jpeg')
    library.ippAddRange(message, PRINTER, b'copies-supported', 1, 99)
    strings(PRINTER, 0x44, 'media-supported', 'iso_a4_210x297mm', 'na_legal_8.5x14in', 'iso_a5_148x210mm')
    size = ctypes.c_void_p(library.ippNew())
    library.ippAddInteger(size, 0, 0x21, b'x-dimension', 21000)
    library.ippAddInteger(size, 0, 0x21, b'y-dimension', 29700)
    paper = ctypes.c_void_p(library.ippNew())
    library.ippAddCollection(paper, 0, b'media-size', size)
    library.ippAddCollection(message, PRINTER, b'media-col-default', paper)
    strings(PRINTER, 0x44, 'print-color-mode-supported', 'color', 'monochrome')
    strings(PRINTER, 0x44, 'sides-supported', 'one-sided', 'two-sided-long-edge')
    library.ippAddResolution(message, PRINTER, b'pwg-raster-document-resolution-supported', 3, 360, 360)
    strings(PRINTER, 0x44, 'pwg-raster-document-sheet-back', 'flipped')
    strings(PRINTER, 0x44, 'pwg-raster-document-type-supported', 'sgray_8', 'srgb_8')
    data = bytearray()

    def write(_, buffer, count):
        data.extend(ctypes.string_at(buffer, count))
        return count
    callback = CALLBACK(write)
    assert library.ippWriteIO(ctypes.c_void_p(1), callback, 1, None, message) == 3
    print(data.hex())


def samples(folder, seed):
    """Pictures as PostScript and PCL by ImageMagick, and their dots beside them."""
    chance = random.Random(seed)
    for number in range(12):
        width, height = chance.randint(1, 90), chance.randint(1, 60)
        # Some with long runs, some without any.
        colours = [chance.randbytes(3) for _ in range(chance.choice([2, 5, 40, 3000]))]
        longest = chance.choice([1, 4, 200])
        dots = b''
        while len(dots) < 3 * width * height:
            dots += chance.choice(colours) * chance.randint(1, longest)
        dots = dots[:3 * width * height]
        name = os.path.join(folder, f'{number}-{width}-{height}')
        with open(name + '.rgb', 'wb') as file:
            file.write(dots)
        # With the word before the name: by its first two dots a picture may look like another
        # kind of file.
        source = ['-size', f'{width}x{height}', '-depth', 8, f'rgb:{name}.rgb', '-density', 300]
        convert(*source, '-compress', 'RLE', f'ps2:{name}.ps')
        # A palette may be what it is written with; this way it is not.
        convert(*source, '-type', 'TrueColor', '-compress', 'RLE', f'ps2:{name}.true.ps')
        for packed in ['None', 'RLE', 'LZW']:
            black = ['-channel', 'RGB', '-colorspace', 'Gray', '-threshold', '50%', '-type', 'Bilevel']
            convert(*source, *black, '-compress', packed, f'pcl:{name}.{packed}.pcl')
        convert(*source, *black, '-depth', 8, f'gray:{name}.black')


globals()[sys.argv[1]](*sys.argv[2:])
