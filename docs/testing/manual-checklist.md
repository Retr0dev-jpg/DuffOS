# Checklist for a virtual machine

**Code:** `xtask/src/vmware.rs`, `kernel/src/gui/`, `kernel/src/drivers/screen/`, `DuffOS-Apps/`

What a person goes through before a release in VMware or VirtualBox. It holds only what the
[scenarios](scenarios.md) cannot see: a hand on the mouse, the look, sound, the internet, and files that were not made
for the tests. **Nobody has gone through it with 0.7.0 yet.**

The other lists: [installing and disks](manual-install.md), most of which works in a virtual machine too,
[a first try on a PC](first-pc.md), [devices](manual-hardware.md), and [laptops, power and speed](manual-laptops.md).

## Before you begin

1. `cargo xtask vmware` writes the machine to `build/vmware/` (see [Running in VMware](../guide/vmware.md)). Give it two
   processors, and a sound card if you can.
2. Start it. The log is in `build/vmware/serial.log`.
3. Commands that begin with `crash` need `cargo xtask vmware --features crash-test`.

Note the version of the virtual machine, and the log of whatever fails.

## Start and shutdown

- [ ] The boot log ends with the desktop. No line has `[FAILED]`.
- [ ] F8 held down while the machine starts (click into its window at once) shows the list. *Safe mode* from there
      starts; the next start is the usual one.
- [ ] *Shut down* and *Restart* in the Menu; a file made before is there afterwards.
- [ ] *Shut Down Guest* of VMware: nobody knows whether it reaches DuffOS. If it does, the log has `The power button was
      pressed`, and a Notepad that is not saved asks first.
- [ ] `echo test > /tmp/a.txt`, `sync`, and the machine powered off at once: the next start comes up, and the file is there.
- [ ] With a `crash-test` build: `crash` shows the report on the whole screen. After the next start a notification says
      so, and `/System/Logs/failure.txt` has the report.
- [ ] The [ISO image](../guide/vmware.md#from-the-iso-image) in the CD drive of a machine without a disk: the desktop
      comes, and what you save is gone after a restart.

## Mouse and windows

- [ ] The pointer follows the hand, in all four corners too, and lights up what it is over.
- [ ] Windows are moved, resized at every edge and corner, and maximized with a double click on the title. Nothing
      flickers, and nothing old stays on the screen.
- [ ] A window dragged to the left or right edge takes half the screen, in a corner a quarter, at the top all of it. Does
      it ever do so when you did not mean it?
- [ ] The wheel scrolls in Notepad, the File Explorer and the prompt. A double click selects a word.
- [ ] The right button opens a menu on the desktop, an icon, a title bar and the taskbar. In the menu of the desktop you can go
      straight from *New* to *Text file*, across the other items.
- [ ] The pointer resting on a taskbar button with two windows shows a picture of each; a click brings one to the front.
- [ ] Icons: choose several with a frame, drag them, restart. They stand where you put them.
- [ ] Keys that the host may keep for itself: Alt+Tab, the Windows key alone, with L, with the arrows and with the space bar.
- [ ] `/samples/faults.app loop` in three prompts: typing, menus and the pointer stay as quick as before.

## Dragging files

- [ ] From one File Explorer to another: moved; with Ctrl held, a plus shows and the file is copied.
- [ ] Onto a folder, a place at the left, the desktop, the Recycle Bin and the icon of Notepad.
- [ ] Onto an open Notepad: it opens there. Onto the prompt: its path is typed.
- [ ] Onto Settings, or a folder onto itself: a crossed circle, and nothing happens. Escape on the way changes nothing.
- [ ] A file held at the lower edge of a long list makes the list move.
- [ ] A file held over a taskbar button brings that window to the front.

## Size of the screen

In VMware, and in VirtualBox with each of its three graphics controllers. **It was tried in QEMU only.**

- [ ] `dmesg` has `Started display driver (...)`, with `VMware SVGA II` or `Bochs display`.
- [ ] *Settings*, *Display*, 1024x768: the picture is whole and sharp. Without an answer the old size comes back after 15
      seconds, with every window where it was.
- [ ] Again, with *Keep*, and a maximized window and one in the right half: both fit. After a restart the size is the same.
- [ ] The largest size of the list, and the way back.
- [ ] Full screen of the host and back, the machine suspended and resumed: the picture is right, and another change works.

## Look and language

- [ ] Dark and light, and two accents: everything can be read in every program, and nothing light is left in the dark.
- [ ] *Italiano* in Settings with five programs open: nothing is cut off, and what you typed is still there.
- [ ] Somebody who reads Italian goes through the Menu, Settings, the File Explorer and the questions of the prompt.
- [ ] Your own keyboard layout: accents, and the characters with AltGr, are where the keys say.
- [ ] A notification stays long enough to be read.
- [ ] 640x480: every program can be used.

## Files of real people

Every file of the tests was made for them. Take yours: with `curl -o`, or on a stick with FAT32.

- [ ] **Pictures:** a photograph of 12 million pixels or more. How long until it shows? Does one taken upright stand
      upright? Is a moving GIF as quick as elsewhere?
- [ ] **PDF Viewer:** a bill, a book of hundreds of pages, a scan, a form, one with a password, from several programs.
      Do they look as in another viewer? Is marked and copied text right, with its blanks and accents?
- [ ] **PDF Viewer:** how long to the first page of `tests/files/pdf/many.pdf`, and to find `needle` in its 2,000 pages?
- [ ] **Player:** an album whose songs run into each other, an MP3 with a variable rate, one of an hour, Ogg Vorbis, WAV at 96,000.
      No gap and no crackle; length, title and cover are right; a jump lands where another player does.
- [ ] **Archive:** a ZIP and a `.tar.gz` from Windows and from Linux, with accents in the names, and one of some hundred
      megabytes. The other way too: another system unpacks a ZIP of DuffOS.
- [ ] **Save as PDF** in Notepad: another computer opens the file, and prints it in the right size.

## Network and internet

- [ ] `ipconfig /all` has an address from the DHCP server; the clock shows the right time.
- [ ] `ping` of the gateway, `nslookup example.com`, `curl http://example.com/`.
- [ ] `curl https://example.com/` and ten well-known sites. **DuffOS has never spoken to a server of the internet over
      HTTPS.**
- [ ] `expired`, `wrong.host`, `self-signed` and `untrusted-root`, each followed by `.badssl.com`, over `https`: each is refused, and the
      message says why.
- [ ] A large file with `curl -o`; the cable of the virtual machine taken out in the middle and put back; `curl -C -o` with the same address goes on.

## Sound and USB in the virtual machine

- [ ] With a sound card *HD Audio*: the log has `Started sound (...)`, `/samples/beep.app 440 2000` is heard from both
      sides, and the test in *Settings*, *Sound* first at the left, then at the right.
- [ ] Ten minutes of `/samples/beep.app long 440` while you work: no crackle. At the shutdown the log says `ran dry 0
      times`.
- [ ] `cargo xtask vmware --usb`: the log has `Started USB tablet driver` and two lines `Started USB hub on port`, and the
      pointer is where that of the host is.
- [ ] A stick of the host handed to the machine: a notification, its files, *Safely remove*. For more see
      [sticks](manual-hardware.md#sticks-and-card-readers).
