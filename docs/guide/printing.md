# Printing

**Code:** `DuffOS-Apps/print/`, `DuffOS-Apps/settings/src/pages/printers.rs`, `crates/print/`, `sdk/src/print.rs`, `crates/registry/src/printers.rs`

You can print from Notepad, Pictures and the PDF Viewer, on a printer on a USB cable or on the network, or into a PDF file.

**No page was ever printed on paper.** All printers so far were those of the tests. With a real one, the second side of a sheet and
printers on a cable are the likeliest to go wrong; see [Real hardware](real-hardware.md).

## Print a document

1. Press Ctrl+P, or choose *Print* in the menu.
2. Choose the printer, the paper (A4, A5, Letter or Legal) and the pages. If the printer can do it, choose also the copies, both
   sides and colour.
3. You can close the program as soon as the pages are made. A small window stays until the printer is done.

The small window says what is wrong at the printer: no paper, a jam, an open cover, no toner. Put it right, and printing goes on
by itself, even hours later. *Cancel* stops the document. At the end the window says *Printed*, or *Sent* if the printer does not
report back; those at port 9100 never do, and most on a cable do not. The log has a line for each document.

What comes out:

* **Notepad** prints the text as it is in the window, saved or not, with the name of the file and the page number above. A page of
  A4 has 63 lines of 83 characters; longer lines go on below.
* **Pictures** prints one picture on one page, turned if it is wide.
* **PDF Viewer** makes each page as large as the paper allows. If part of a page could not be shown, it asks before it prints.

## Save as PDF

*Save as PDF* is always the first in the list and needs no printer. It asks for a folder and a name.

Each page in the file is a picture with 300 dots to an inch, so you cannot search or select its text. A page of text takes about
0.8 MB, a page full of colours up to 26 MB. If you cancel, or the disk is full, no half file stays behind, and a file that had the
name before is unchanged.

## A printer on a USB cable

Plug it in. It is in the list a moment later, and the first printer you have becomes the standard one. DuffOS knows it again at any
port by its serial number. *Printers* in Settings shows it while it is plugged in, and cannot remove it.

Cheap printers often understand only a language of their own maker. DuffOS refuses such a printer and says so. If it is also on the
network, try it there. In safe mode there are no printers on a cable.

## A printer on the network

DuffOS does not search the network for printers, so you need the address. The printer's own menu, its label or a page it prints
about itself says it.

1. Open *Settings*, *Printers*, and press **Add a printer...**.
2. Type the address and press **Look for it**.
3. Give it a name and press **Add**. To change the name later, remove the printer and add it again.

Usually the plain address is enough. You can also say how DuffOS is to speak to the printer:

| Address | What it means |
|---|---|
| `192.168.1.20`, or a name | DuffOS tries the usual ways |
| `ipp://...` | IPP, which most network printers speak. The printer says what it can do and what is wrong |
| `ipps://...` | the same, encrypted. **Most printers are refused here**, because they sign their certificate themselves; the message names the address without encryption |
| `socket://...` | port 9100, for printers that only take what comes. Settings asks whether yours reads PCL or PostScript; its manual says so |

The page also has **Use as standard**, **Print a test page**, **Remove**, and the paper that is in the printers.

## For the technically minded

A PDF document goes to the printer as it is, if the printer reads PDF. Otherwise DuffOS sends pictures of the pages, as PWG raster,
URF, PCL 5 or PostScript. The printers are kept under `system/printers` in the [registry](registry.md#printers). How a program prints
is in [Printing and dragging](../sdk/printing-and-dragging.md).
