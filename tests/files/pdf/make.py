#!/usr/bin/env python3
# Makes the documents beside this file, with which the scenarios a9-pdf-* try the PDF
# Viewer. They are in the repository because not every computer that runs the scenarios has
# reportlab 5.0 and pypdf 6, which two of them come from; the others are put together here.
#
#     python3 make.py
#
#   guide.pdf    what lies in /System/Docs, as a document to be read: an outline, a table of
#                contents with links, a link to the web, a page that lies on its side
#   many.pdf     2,000 pages; one word is on a single one of them
#   locked.pdf   three pages with the password "open sesame"
#   cut.pdf      the guide, of which the end is missing, and with it the table of its objects
#   nothing.pdf  begins like a document, and is none
#   missing.pdf  a page with two pictures that are damaged
#   lacking.pdf  three pages; on the first and the last one a picture is damaged
#   bomb.pdf     three pages; the second one is 2 GiB when it is unpacked
#   endless.pdf  two pages; the first one draws something ten thousand million times
#   letters.pdf  a page with 400,000 letters in one place, and one that can be read
#   plan.pdf     a drawing of one metre by three quarters
import io, os, re, zlib

from pypdf import PdfReader, PdfWriter
from reportlab import rl_config
from reportlab.lib.pagesizes import A4, landscape
from reportlab.pdfgen import canvas

here = os.path.dirname(os.path.abspath(__file__))
docs = os.path.join(here, '..', '..', '..', 'rootfs', 'docs')
# The same bytes each time, as long as the texts in /System/Docs are the same. The guide in
# the repository has those of the day it was made: the scenarios know where on its pages
# something stands. locked.pdf has other bytes each time.
rl_config.invariant = 1


def write(name, data):
    with open(os.path.join(here, name), 'wb') as file:
        file.write(data)
    print(f'{name}: {len(data)} bytes')


# --- By reportlab ----------------------------------------------------------------------
CHAPTERS = ['desktop', 'explorer', 'notepad', 'shell', 'programs', 'network']
LEFT, TOP, BOTTOM = 72, 760, 80


class Guide:
    def __init__(self):
        self.file = io.BytesIO()
        self.paper = canvas.Canvas(self.file, pagesize=A4, pageCompression=1)
        self.paper.setTitle('A guide to DuffOS')
        self.page, self.y = 1, TOP

    def turn(self):
        self.paper.setFont('Times-Italic', 9)
        self.paper.drawRightString(A4[0] - LEFT, 40, f'{self.page}')
        self.paper.showPage()
        self.page, self.y = self.page + 1, TOP

    def line(self, words, font, size, step, left=LEFT):
        if self.y < BOTTOM:
            self.turn()
        self.paper.setFont(font, size)
        self.paper.drawString(left, self.y, words)
        self.y -= step

    def paragraph(self, words):
        words, line = words.split(), ''
        while words:
            longer = f'{line} {words[0]}'.strip()
            if self.paper.stringWidth(longer, 'Times-Roman', 11) > A4[0] - 2 * LEFT:
                self.line(line, 'Times-Roman', 11, 14)
                line = ''
            else:
                line = longer
                words.pop(0)
        self.line(line, 'Times-Roman', 11, 21)

    def chapter(self, name):
        with open(os.path.join(docs, f'{name}.txt'), encoding='utf-8') as file:
            text = file.read().rstrip('\n').split('\n')
        title = text[0]
        self.paper.bookmarkHorizontal(name, 0, TOP + 30)
        self.paper.addOutlineEntry(title, name, 0)
        self.line(title, 'Helvetica-Bold', 20, 34)
        number, waiting = 0, []
        for line in text[2:] + ['']:
            is_heading = re.match(r'[A-Z][^.:,]{2,40}$', line) and not waiting
            if line and not line.startswith(' ') and not is_heading:
                waiting.append(line)
                continue
            if waiting:
                self.paragraph(' '.join(waiting))
                waiting = []
            if is_heading:
                number += 1
                self.y -= 8
                if self.y < BOTTOM + 40:
                    self.turn()
                key = f'{name}-{number}'
                self.paper.bookmarkHorizontal(key, 0, self.y + 16)
                self.paper.addOutlineEntry(line, key, 1)
                self.line(line, 'Helvetica-Bold', 13, 20)
            elif line:
                # A list, or an example: every letter is as wide as the others.
                self.line(line[2:], 'Courier', 8.5, 11, LEFT + 12)
            else:
                self.y -= 7
        self.turn()

    def make(self):
        paper = self.paper
        paper.setFillColorRGB(0.17, 0.42, 0.69)
        paper.rect(0, 520, A4[0], 180, stroke=0, fill=1)
        paper.setFillColorRGB(1, 1, 1)
        paper.setFont('Helvetica-Bold', 40)
        paper.drawString(LEFT, 610, 'A guide to DuffOS')
        paper.setFont('Helvetica', 16)
        paper.drawString(LEFT, 575, 'What lies in /System/Docs, to be read or printed')
        paper.setFillColorRGB(0, 0, 0)
        self.turn()
        self.line('Contents', 'Helvetica-Bold', 20, 34)
        for name in CHAPTERS:
            with open(os.path.join(docs, f'{name}.txt'), encoding='utf-8') as file:
                title = file.readline().strip()
            paper.linkRect('', name, (LEFT - 4, self.y - 5, LEFT + 240, self.y + 14), relative=0, Border='[0 0 0]')
            paper.setFillColorRGB(0.17, 0.42, 0.69)
            self.line(title, 'Times-Roman', 13, 22)
        paper.linkURL('https://example.org/duffos?lang=it', (LEFT - 4, self.y - 25, LEFT + 240, self.y - 6), relative=0)
        self.y -= 20
        self.line('More of it is on the web.', 'Times-Italic', 11, 14)
        paper.setFillColorRGB(0, 0, 0)
        self.turn()
        for name in CHAPTERS:
            self.chapter(name)
        # A page that lies on its side.
        paper.setPageSize(landscape(A4))
        paper.bookmarkPage('keys')
        paper.addOutlineEntry('The keyboard', 'keys', 0)
        paper.setFont('Helvetica-Bold', 20)
        paper.drawString(LEFT, 520, 'The keyboard')
        paper.setFont('Helvetica', 9)
        for row, keys in enumerate(['1234567890', 'QWERTYUIOP', 'ASDFGHJKL', 'ZXCVBNM']):
            for column, key in enumerate(keys):
                x, y = LEFT + 18 * row + 60 * column, 420 - 60 * row
                paper.roundRect(x, y, 52, 52, 6)
                paper.drawString(x + 8, y + 36, key)
        paper.showPage()
        paper.save()
        return self.file.getvalue()


# --- Put together here ----------------------------------------------------------------------
class Paper:
    """The first three objects are the catalogue, the list of the pages and the letters."""

    def __init__(self):
        self.objects = [b'', b'', b'<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>']
        self.pages = []

    def object(self, text):
        self.objects.append(text.encode('latin-1') if isinstance(text, str) else text)
        return len(self.objects)

    def stream(self, entries, data):
        data = data.encode('latin-1') if isinstance(data, str) else data
        return self.object(f'<< {entries} /Length {len(data)} >>\nstream\n'.encode() + data + b'\nendstream')

    def page(self, content, size=(595, 842), more='', entries=''):
        contents = self.stream(entries, content)
        self.pages.append(self.object(
            f'<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {size[0]} {size[1]}] /Contents {contents} 0 R '
            f'/Resources << /Font << /F 3 0 R >> {more} >> >>'))

    def finish(self, catalog='', together=False):
        self.objects[0] = f'<< /Type /Catalog /Pages 2 0 R {catalog} >>'.encode()
        kids = ' '.join(f'{page} 0 R' for page in self.pages)
        self.objects[1] = f'<< /Type /Pages /Kids [{kids}] /Count {len(self.pages)} >>'.encode()
        file, places = bytearray(b'%PDF-1.7\n'), {}
        if together:
            return self.packed(file, places)
        for number, text in enumerate(self.objects, 1):
            places[number] = len(file)
            file += f'{number} 0 obj\n'.encode() + text + b'\nendobj\n'
        table = len(file)
        file += f'xref\n0 {len(places) + 1}\n0000000000 65535 f \n'.encode()
        file += b''.join(f'{place:010} 00000 n \n'.encode() for place in places.values())
        file += f'trailer\n<< /Size {len(places) + 1} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n'.encode()
        return bytes(file)

    def packed(self, file, places):
        """What is no stream lies in streams, a hundred together."""
        inside = [number for number, text in enumerate(self.objects, 1) if b'\nstream\n' not in text]
        for number, text in enumerate(self.objects, 1):
            if number not in inside:
                places[number] = (1, len(file), 0)
                file += f'{number} 0 obj\n'.encode() + text + b'\nendobj\n'
        count = len(self.objects)
        for group in (inside[at:at + 100] for at in range(0, len(inside), 100)):
            count += 1
            head, body = '', b''
            for at, number in enumerate(group):
                head += f'{number} {len(body)} '
                body += self.objects[number - 1] + b'\n'
                places[number] = (2, count, at)
            data = zlib.compress(head.encode() + body, 9)
            places[count] = (1, len(file), 0)
            file += (f'{count} 0 obj\n<< /Type /ObjStm /N {len(group)} /First {len(head)} /Filter /FlateDecode '
                     f'/Length {len(data)} >>\nstream\n').encode() + data + b'\nendstream\nendobj\n'
        count += 1
        places[count] = (1, len(file), 0)
        rows = b'\0' * 7 + b''.join(
            bytes([kind]) + a.to_bytes(4, 'big') + b.to_bytes(2, 'big') for _, (kind, a, b) in sorted(places.items()))
        data = zlib.compress(rows, 9)
        table = len(file)
        file += (f'{count} 0 obj\n<< /Type /XRef /Size {count + 1} /W [1 4 2] /Root 1 0 R /Filter /FlateDecode '
                 f'/Length {len(data)} >>\nstream\n').encode() + data + b'\nendstream\nendobj\n'
        file += f'startxref\n{table}\n%%EOF\n'.encode()
        return bytes(file)


def words(lines, size=14, left=72, top=760):
    text = ' '.join(f'({line}) Tj T*' for line in lines)
    return f'BT /F {size} Tf {size + 4} TL {left} {top} Td {text} ET\n'


def many():
    paper = Paper()
    for number in range(1, 2001):
        lines = [f'Page {number} of 2000', '', 'There are many pages like this one.']
        if number == 1234:
            lines.append('On this one there is a needle in the haystack.')
        paper.page(words(lines))
    # The headings, and the outline behind them.
    count, first = 20, len(paper.objects) + 1
    outline = first + count
    for at in range(count):
        next_one = f'/Next {first + at + 1} 0 R' if at < count - 1 else ''
        paper.object(f'<< /Title (Pages {at * 100 + 1} to {at * 100 + 100}) /Parent {outline} 0 R '
                     f'/Dest [{paper.pages[at * 100]} 0 R /Fit] {next_one} >>')
    paper.object(f'<< /Type /Outlines /First {first} 0 R /Last {outline - 1} 0 R /Count {count} >>')
    return paper.finish(f'/Outlines {outline} 0 R', together=True)


def locked():
    paper = Paper()
    for number in (1, 2, 3):
        paper.page(words([f'Secret page {number}', '', 'Nobody reads this without the password.']))
    writer = PdfWriter(clone_from=PdfReader(io.BytesIO(paper.finish())))
    writer._ID = None
    writer.encrypt(user_password='open sesame', owner_password='somebody else', algorithm='AES-256')
    file = io.BytesIO()
    writer.write(file)
    return file.getvalue()


def missing():
    paper = Paper()
    pictures = [
        paper.stream('/Type /XObject /Subtype /Image /Width 200 /Height 100 /ColorSpace /DeviceRGB '
                     '/BitsPerComponent 8 /Filter /DCTDecode', 'this is no photograph'),
        paper.stream('/Type /XObject /Subtype /Image /Width 200 /Height 100 /ColorSpace /DeviceGray '
                     '/BitsPerComponent 8 /Filter /JPXDecode', 'and neither is this'),
    ]
    paper.page(words(['Two pictures belong below this line.', '', 'Both are damaged.'])
               + 'q 200 0 0 100 72 500 cm /A Do Q q 200 0 0 100 320 500 cm /B Do Q',
               more=f'/XObject << /A {pictures[0]} 0 R /B {pictures[1]} 0 R >>')
    return paper.finish()


def lacking():
    paper = Paper()
    picture = paper.stream('/Type /XObject /Subtype /Image /Width 200 /Height 100 /ColorSpace /DeviceRGB '
                           '/BitsPerComponent 8 /Filter /DCTDecode', 'this is no photograph')
    for number in 'one', 'two', 'three':
        is_whole = number == 'two'
        text = words([f'Page {number}.', '', 'Nothing is missing.' if is_whole else 'A picture belongs below this line.'])
        paper.page(text if is_whole else text + 'q 200 0 0 100 72 500 cm /A Do Q', more=f'/XObject << /A {picture} 0 R >>')
    return paper.finish()


def bomb():
    paper = Paper()
    paper.page(words(['The page before the one that is too large.']))
    first, second = zlib.compressobj(9), zlib.compressobj(9)
    piece = b' ' * (1 << 24)
    data = b''.join(second.compress(first.compress(piece)) for _ in range(128))
    data += second.compress(first.flush()) + second.flush()
    paper.page(data, entries='/Filter [/FlateDecode /FlateDecode]')
    paper.page(words(['The page after the one that is too large.']))
    return paper.finish()


def endless():
    paper = Paper()
    form = '/Type /XObject /Subtype /Form /BBox [0 0 595 842]'
    below = paper.stream(form, '0 0 5 5 re f')
    for _ in range(9):
        below = paper.stream(f'{form} /Resources << /XObject << /X {below} 0 R >> >>', '/X Do ' * 10)
    paper.page(words(['This page is never finished.']) + '/X Do ' * 10, more=f'/XObject << /X {below} 0 R >>')
    paper.page(words(['This one is.']))
    return paper.finish()


def letters():
    paper = Paper()
    paper.page(zlib.compress(words(['Here are more letters than anybody counts.']).encode()
                             + b'BT /F 10 Tf 0 Tz 72 700 Td ' + (b'(' + b'a' * 200_000 + b') Tj ') * 2 + b'ET', 9),
               entries='/Filter /FlateDecode')
    paper.page(words(['And a page to be read.']))
    return paper.finish()


def plan():
    paper = Paper()
    width, height = 2835, 2126
    lines = ['0.4 w 0.75 0.80 0.84 RG']
    lines += [f'{x} 0 m {x} {height} l S' for x in range(0, width, 27)]
    lines += [f'0 {y} m {width} {y} l S' for y in range(0, height, 27)]
    lines.append('3 w 0.1 0.15 0.2 RG')
    for number, (x, y, w, h) in enumerate([(200, 200, 900, 700), (1100, 200, 700, 700), (1800, 200, 800, 1500),
                                           (200, 900, 1600, 800)], 1):
        lines.append(f'{x} {y} {w} {h} re S')
        lines.append(words([f'Room {number}'], 40, x + 40, y + h - 70).strip())
        lines.append(f'{x + w / 2} {y} m {x + w / 2 + 90} {y} {x + w / 2 + 90} {y + 90} {x + w / 2} {y + 90} c S')
    lines.append(words(['Plan of a house, 1 to 20'], 48, 200, 1950))
    paper.page('\n'.join(lines), (width, height))
    return paper.finish()


guide = Guide().make()
write('guide.pdf', guide)
write('many.pdf', many())
write('locked.pdf', locked())
write('cut.pdf', guide[:len(guide) * 6 // 10])
write('nothing.pdf', b'%PDF-1.7\n' + bytes(range(256)) * 8)
write('missing.pdf', missing())
write('lacking.pdf', lacking())
write('bomb.pdf', bomb())
write('endless.pdf', endless())
write('letters.pdf', letters())
write('plan.pdf', plan())
