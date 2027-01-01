# Printing

**Printing**

*Print* in Notepad, in the PDF Viewer and in Pictures (Ctrl+P) opens a panel that is the
same in all of them: on what to print, on which paper (A4, A5, Letter or Legal), and
all the pages or those from one number to another. For a printer that can do it
there are also the number of copies, both sides of the sheet, and colour.
**Save as PDF** is always the first thing in the list and needs no printer: it
asks for a folder and a name, and writes a file that other computers can open
and print. If something on a page of a PDF could not be shown, you are asked before it is printed.

**A printer on a USB cable** is in the list while it is plugged in, a moment
after somebody looks at the list: DuffOS asks it what it is, and the first
printer there is at all becomes the one that is chosen beforehand. It is known
again by its serial number, whichever port it is in. *Printers* in Settings
shows "USB cable" beside it and cannot remove it, for it would be back at once.
A printer that knows only a language of its own maker, as many cheap ones do,
is refused with a sentence that says so; if it is on the network as well, it
can often be used from there. In safe mode there are none.

**A printer on the network is added** on the page *Printers* of Settings, by
its address; its own menu says that, or a page it prints about itself. Those on
the network are not found by themselves.

| Address | What it is for |
|---|---|
| `192.168.1.20`, or a name | what one types: the printer is looked for in the ways that are usual |
| `ipp://...` | IPP, which most printers on a network speak. The printer says what it is, what it can do and what is wrong with it |
| `ipps://...` | the same over an encrypted connection. **A printer that has signed its certificate itself, as most have, is refused**, with a sentence that names the address without encryption |
| `socket://...` | port 9100, for a printer that cannot be asked and prints what comes. Its manual says whether it reads PCL or PostScript; Settings asks for that |

The page also has a test page, the printer that is chosen beforehand, and the
paper that is in the printers. A printer has no other name than the one it was
added with: for another one it is removed and added again.

What is printed goes on without the program it comes from, which can be closed.
A small window of its own stays until the paper is out. It says how far the
printer is and what is wrong there: no paper, a jam, an open cover, no toner;
when that is put right it goes on by itself, also after hours. *Cancel* takes
the document back. A printer at port 9100 tells nothing, and most on a cable do
not say when a page is out, so the window ends with *Sent* there and not with
*Printed*. A printer on a cable whose document was cut off, by *Cancel* or by
pulling the cable, is told to forget what it has, so that the next one begins
on a clean sheet. The log has a line for each document.

What a printer gets is what it can read: the PDF document itself, if it is one
and the printer reads that; otherwise pictures of the pages, as PWG raster,
URF, PCL 5 or PostScript. **None of it was ever on paper**: the printers so far
are those of the tests, and what is likeliest to go wrong with a real one is
the second side of a sheet, or a cable that brings something else than the
standard says (see [Real hardware](real-hardware.md)).

Notepad prints the text as it is in the window, saved or not, with the name of
the file and the number of the page above it; a page of A4 has 63 lines of 83
characters, and a longer line goes on below. The PDF Viewer makes each page as
large as the paper has room for, and turns one that is wide if the paper is
high. While the pages are made, a panel shows how far it is, and *Cancel* or
Escape ends it. A PDF file gets its name when all of it is on the disk: a
printing that is stopped, or for which the disk has no room, leaves nothing
behind, and a file of that name stays as it was.

What is in such a file is a picture of each page, 300 dots to an inch. So a
page of text takes about 0.8 MB, one full of colours up to 26, and in the file
no text can be searched or marked.
