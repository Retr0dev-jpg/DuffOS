# Testing

See [TESTING.md](README.md) for the test layers and the manual checklist.
In short:

* `cargo test`: 4556 tests of the hardware-independent crates, of the SDK and
  of the build tool on the build machine (and 9 of the tool in `DuffOS Apps`),
  among them the FAT32 driver against an independent implementation, with power
  loss and disk failures at every single write (renaming included); the text
  behind Notepad and every text field; what the File Explorer shows of a folder
  and how it copies, moves and removes; the size a screen names in its EDID,
  the choice among the sizes on offer, and the settings text; and everything
  about USB that can be said without a controller: requests, descriptors, the
  structures of xHCI, the reports of keyboards and mice, SCSI commands. For
  phase 4: the reader of executables with every way a header or a part can be
  wrong and a file cut at every length; the registry, with its text cut at
  every place; the package format, and an installation, an update and an
  undoing cut off after every single step. For phase 5: the text of a shortcut,
  with every text that is none; the grid the icons stand in, and which icon
  keeps which cell on screens of every size; where icons that are dragged or
  stepped together come to stand; several things chosen at once, with the words
  for them; and the Recycle Bin on a volume in memory whose power goes after
  every single write: whatever was being deleted, brought back or removed is
  then in one place, listed or gone, and tidying takes away what is left over
  and nothing that was deleted; and the rules of a drag: the pointer over a
  window and off it again, an answer that counts only while the pointer is over
  its window, letting go with an answer and without, Ctrl on the way, Escape, a
  window that closes under what is carried, and the buttons of the taskbar. For
  phase 6: addresses, masks and an address by hand that has to make sense;
  every day of four centuries to seconds and back, and the zone a clock stands
  for; the SNTP packet; HTTP as far as `curl` goes, with heads and bodies in
  pieces; the registers and descriptors of the network adapter; the five
  commands of the network against a made-up network in every state; and the
  network of the scenarios itself, which a guest made of `smoltcp` asks for an
  address, names, the time and files, on a clock the test moves. For phase 7:
  the power cut at every moment while files are written, and replaced, on a
  disk that writes in any order until it is told to empty its cache; when a
  volume is written out; partition tables written and held against those of
  `sgdisk`, FAT32 file systems made in many sizes, sectors of 512 to 4096
  bytes; who gets which interrupt; the order of locks; whose turn it is to show
  the log; what a processor says about its registers; the queues, commands and
  answers of NVMe; the registers and descriptors of 110 network adapters, and
  the steps of Realtek's against a made-up chip in 19 versions; what random
  numbers are made from and when that is enough; the font files; the contrast
  of the two palettes; the texts of a language, with every text of the system
  that has none; what a USB device and a hub say about themselves, right, wrong
  and cut off; which disk is the root, for every way a firmware can name it;
  the record of the last starts and the files of the EFI partition, whose power
  is cut at every moment too; a volume whose boot sector, partition table or
  file allocation table is damaged, put in order with the power cut at every
  moment; when the log goes to the disk; who gets a mutex next, and how many
  ticks were lost; the places of a window; which notifications are on the
  screen; what each kind of processor needs because it guesses; whose turn it
  is among tasks of five levels, with mutexes that are lent and handed on, also
  in 650,000 steps that are thrown with dice; the seven layouts; how 1 MiB is
  cut into pieces for a USB controller, and the packets of a stream; what 13
  devices say about their reports, and what comes of nonsense; what is done
  with the memory of a firmware; the report of a panic, with the power cut at
  every moment; the registers of the clock in all their kinds; the threads of a
  program in every order of beginning and ending, and where their stacks lie;
  what waits in a window; the locks and the channels of the SDK; the list of
  the choices, on a console made of letters; the disk a start came from, also a
  stick with the image of a CD; the language of the shell, with 322 scripts
  that `dash` agrees with and 40,000 random texts, and its commands for files
  and text, with 537 calls held against the programs of GNU, a disk that is
  full and memory that runs out; DuffFS, whose power is cut at every moment,
  whose disk fails at every request, and which is damaged in every kind of
  block and repaired, with a second reader written from the description alone,
  which has to find the same on 10,000 damaged volumes; going along to another
  address and going on with a file; a certificate with every mistake the lab
  can make, against a server of other people's cryptography; what other
  programs make of the same archives, pictures and terms; what the interpreter
  of ACPICA answers to 733 questions about ACPI tables, and what those tables
  are kept from; a program put right for any address, and one that wants an
  address where it has no data; the boot manager over the whole life of a
  computer that is updated, switched off at every write and broken in turn;
  every message of the shell, in Italian; which events the firmware can report,
  which of them comes too often, and an embedded controller that is slow,
  silent or lies; what is heard of a program that is late, stops or throws away
  what it has written, the sounds of several mixed and compared with the same
  calculated with floating point, the way of a sound through codecs that were
  made up for it, and a device that plays and says what cannot be; what a
  battery says that is empty, new, silent, or lies, when somebody has to be
  told, and how long it lasts; a player whose songs say in every number which
  they are, with jumps, lists that change and files that are hollow; versions
  of the system that change places, with the power cut at every write; which
  program goes when there is no more memory; a file system of our own that is
  refused every piece of memory in turn; which question of the system comes
  first, and what comes of an answer to one that is gone; and that the careful
  way into the kernel goes nowhere by a register or by memory; a page that is
  read back from the PDF file it was printed into; an installation whose power
  is cut at every write, beside other systems; the parts of a disk in tables
  that are damaged or mean harm, volumes from strangers and how much memory
  they may take, and a move from one volume to another cut at every step;
  signatures of packages with every bit changed, keys that are none, and who
  may replace a program; what a package needs; the file of a new version cut at
  every place and changed at every byte, and the power cut at every write while
  it is taken; what a system asks of its next start, and who can do it; where
  the cards of the disks stand, and what letting go of a file does between two
  disks; the signature of a program for the firmware, held against `sbverify`
  where that is there; what the start has to know, as one sector; printers
  behind a cable that answer late, never or with rubbish; and what a headset
  says about itself, with every byte changed, and how a clock that is not the
  computer's is followed; and, with the sixth wave, FAT32 volumes that are
  damaged at random, repaired, and looked at by `fsck.vfat` and by the driver;
  who may do what with whose file, on both file systems, and that what is there
  on a volume of DuffFS another reader finds as well; what every call asks before
  it does something, for each kind of program and of user; the settings that say
  what a program may do, over installations, updates and other users; which pages
  of a program go to the disk, which place there each gets, and when they come
  back; a repair of the start whose power is cut at every write; what the program
  Disks does with a disk that fails, that loses its power at every write, or that
  is smaller than it says, and that the other partitions stay what they are; and
  a catalogue that is cut at every place and damaged at random, and which programs
  of it need one another; and, with the seventh, what a camera says about itself,
  with every bit changed, its pictures with every packet lost once, and pictures
  written as PNG that another program reads; every change of summer time until 2040
  in every place of the list; whose files and settings go along to a new disk; what
  of the settings goes into a backup, which backups are kept, and when one is due;
  and desks that are put together by chance and painted twice, from the back to the
  front and without what is covered, which must give the same picture; and,
  with the eighth, a hand on a touchpad, in every speed and with a pad that
  lies, and the way of its reports over an I2C bus that is slow, held or
  silent; an adapter for Bluetooth with devices around it, broken off at every
  step and up to no good; and an encrypted disk whose key lies in two places,
  each cut, damaged and unreadable in turn; the ciphers with the examples of
  their standards; and whatever reads a file or an answer from outside fed with
  damaged data. (`cargo test` counts 4596, because 40 of them, for the ciphers, run
  once more in the form that the kernel uses.) Another 56 take long, or
  need a program that not everybody has, and are run by hand.
* `cargo xtask test`: 1044 scripted sessions that boot the real images in QEMU
  and drive the system with keyboard and mouse, covering every milestone from
  the first log line to shutdown, panics, bad input, full, failing, silent and
  damaged disks, unusual machines, the live system from the ISO image as a CD,
  a USB stick and a disk, and USB: twelve sessions with a USB keyboard, mouse
  and disk, among them devices that are plugged in and pulled out while the
  system runs and a USB disk that fails, stops answering or disappears.
  Fourteen of them are about the desktop: windows moved, resized, maximized,
  minimized and closed with the mouse and the keyboard, the taskbar and its
  menu, every menu of the right button, Notepad and the File Explorer with
  both, the clipboard between the three programs, twelve windows at once, and a
  screen of 640x480; the Task Manager with programs that stop answering, ended
  at once by the key and by the mouse, and one with unsaved work, ended after a
  question; the buttons of the taskbar with the small pictures of their
  windows; Settings with the mouse; and restarts into four other sizes of the
  screen, from 800x600 to 1920x1080, with the pointer checked at the new size.
  Twenty are about phase 4: programs started from the prompt and ended; every
  thing a program may not do, each ended with its line and nothing else
  disturbed; damaged program files; fifty starts that leave no memory behind;
  the registry at the prompt, in the desktop, across restarts, written badly by
  hand and cut short; a program with a window that faults; the kinds of files
  and "Open with"; the Menu from the registry; and the Installer: a program
  installed by double click, started from the Menu, replaced by a newer
  version, taken off in Settings with nothing left; packages with a wrong sum,
  with `..` in a name, cut in half or larger than the room on the volume, each
  refused before anything is written; and the machine switched off in the
  middle of an installation, after which the next start leaves nothing of it.
  Twenty-two are about phase 5: the start with no window, with a prompt from
  the Menu and a program from an icon; the icons as the files of
  `/Home/Desktop`, marked, opened, hidden and shown, appearing and going with
  their files; shortcuts of every kind, good and bad, on the desktop and in the
  File Explorer; a volume of 0.4, which gets its desktop at the first start;
  the Desktop ended four times, by the Task Manager and by a fault, with
  everything else going on; the smallest screen, also with more icons than it
  has cells; icons chosen one and several at a time and moved, once with the
  keys alone and once with the mouse, a frame and a drop onto a folder among
  it; the places kept over a restart, on a smaller screen and back on the
  larger one; files and folders made, named, copied, moved and deleted on the
  desktop itself; several things at once in the File Explorer; and the Recycle
  Bin: things deleted on the desktop and in the File Explorer, listed with
  where they were, brought back to their place, to a folder that is gone and
  beside a namesake, deleted for good, and the bin emptied from its list and
  from its icon; a volume without room for it; what a cut of the power leaves
  in the bin, tidied at the next start; and the shortcuts that are made for the
  user: a program installed with its icon and without, its icon gone with it
  when it is uninstalled, a shortcut made from the menu of a file, a folder and
  a program, with *Paste shortcut*, and in Settings, and the standard icons put
  back after they were deleted; and dragging, in four of them: files between
  two File Explorers, moved, copied with Ctrl, three together, onto a folder, a
  place and the bin, refused where a name is taken, and carried into a list
  that moves at its edge; between a File Explorer and the desktop, both ways,
  onto the icons of a folder, of the bin and of a program, with the icon still
  in its cell after a restart; onto Notepad, with its question about unsaved
  changes and each answer, onto the Command Prompt, where the path is written,
  and onto Settings, which takes nothing; and windows that are covered or put
  away, reached by resting on their buttons on the taskbar, with Alt+Tab
  calling a drag off. Sixteen are about phase 6, the network, and need no
  internet: the other end of the cable is the build tool itself (see
  [TESTING.md](README.md)). They show the start with each of the three
  adapters, the lines of the log in their order and the shutdown; two adapters
  DuffOS has no driver for, and a machine with none; the cable pulled and put
  back, also under a connection; a DHCP server that is silent, a lease renewed
  and a lease lost; QEMU's own network; the time of a server with the zone told
  by the clock of the machine, the switch, a zone that is set and a time server
  that is silent; the sample `knock` over TCP and UDP, listening, held and
  ended with Ctrl+C, and ended by the system with a connection open; every
  command of the prompt with what it says when something is wrong, a file of
  300 KB and one of 2.5 MB fetched and compared byte for byte on the disk
  afterwards; the address given back and renewed, set by hand and back; the
  sign of the taskbar in each of its states and the click on it; the page of
  Settings with the keyboard; and the box of the Task Manager. Forty-two came
  with phase 7 so far: programs of 0.6.0, as they were released, started and
  used on the system of today; a machine with four disks, of which two hold
  DuffOS, and then the second of them alone in a machine; an adapter that
  interrupts by message, one whose messages get lost and one that has none; the
  vector registers of two programs kept apart, on five kinds of processors; a
  lock taken twice or in the wrong order, and a panic in the middle of a line
  of the log; a computer whose power goes after a file was replaced, after a
  value of the registry was set and after half a minute of rest; a USB disk
  pulled out in the middle of a request; each driver of a network adapter with
  a cable that is pulled, 2.5 MB fetched and a restart; two adapters of which
  one has the cable, one that cannot be started, and an adapter for Wi-Fi;
  random numbers from the processor, from the firmware, from a seed and from
  nothing; universal time; the folders of the system by their short names; the
  two themes, the accents, and a program of 0.6.0 in the dark; letters the font
  file is needed for, and a font file that is damaged. Sixty more came with the
  second wave of phase 7: SATA and NVMe disks and USB controllers that
  interrupt by message, whose messages get lost, and that have none; an NVMe
  disk as the only one, two of them, one that takes small requests only, one
  that fails a write and one that stops answering; hubs, one and five in a row,
  with the system on a stick behind one, and one that is pulled out in the
  middle of a request; four processors that work on the same things for half a
  minute, two that are not alike, places without one, a panic on one of four;
  the start from the second of two copies, from a stick beside an installed
  system, from the partition that is named in a file, and beside a disk with
  another system, over several starts and two computers; Secure Boot with keys
  and without; the log on the disk over four starts, one of them cut off; a
  boot sector, a partition table and a file allocation table that are damaged,
  put right and used once more; programs that calculate with floating-point
  numbers beside each other, on processors with AVX and without; what is
  guarded against processors that guess, on four kinds of them; an adapter that
  was left asleep; the desktop in Italian; windows in halves and quarters, with
  the mouse and the keys; notifications, on two sizes of the screen; and a Menu
  that stays open while something changes. Sixty-five more came with the first
  part of the third wave: keys, menus and the pointer beside three programs
  that compute, each held to a time; the report of a panic, saved from a
  prompt, a page fault, a stack that ran over, a lock that is held and a file
  that is being written, one start after the other on the same disk, and four
  machines on which it cannot be saved; the variables of the firmware read and
  written, and a firmware that crashes or stands still; disks with sectors of
  4096 bytes on NVMe and USB, and volumes that were made for the other size; a
  mouse with buttons at its side and a tablet; an Italian keyboard on PS/2 and
  USB, and the change between layouts in the middle of a line; streams from and
  to USB devices, also behind a hub and without interrupts; a keyboard, a
  touchpad and a device that lies, all of them played by the build tool; a
  machine with ACPI tables of a laptop; the new pages of Settings with the
  keyboard and the mouse, on two sizes of the screen, and the clock set by
  hand; every program that speaks Italian, at two sizes of the screen; `curl`
  along three addresses and on with a file that was cut off; and HTTPS with
  every certificate that is good, damaged, expired or somebody else's.
  Twenty-five more came with the second part: the list of the choices, called
  by the file and by F8, on PS/2 and USB keyboards, from a disk, a stick and a
  CD, in Italian, on a computer without a screen, and with nobody there; a
  start in safe mode on a volume where everything is set otherwise, and the
  start after it; the disks as such, with everything that is refused, two
  programs that want the same sectors, one that is ended while it writes and a
  disk that is pulled out; threads, all they can do and all of it at once, and
  what they may not do; several windows of a program, on two sizes of the
  screen, with a dialog in one of them, closed together, and asked one by one
  at the shutdown; and the language of the prompt, scripts, files let go on its
  window, and each of its new commands. Sixty-one more came with the first part
  of the fourth wave: the Calculator, Archive and Pictures, with the keys and
  the mouse, in both languages, with archives that go to other programs and
  back, and work that is cancelled; the tables of the firmware, with ones that
  reach for what is not theirs and ones that never end; devices that interrupt
  by a line, alone, together, behind a bridge, and one whose line is pulled
  without end; programs that are somewhere else each time; the system on a
  DuffFS volume, whole, cut off, damaged in several places and made by a
  version to come, and the power cut at every write of what four sessions have
  written; a computer that rests and writes nothing; the boot manager on an
  installed disk, with a new version that works and with four that do not, and
  beside another system; and the Command Prompt and the Task Manager in
  Italian. Fifty-four more came with the second part: the power button, pressed
  once, ten times, at the wrong moment, with work that is not saved and on a
  computer without a screen; a lid; events of the firmware that have a method,
  that never end and that nobody has a method for, and a line that is pulled
  for ever; an embedded controller that answers, one that is silent, one that
  has too much to say and one at the wrong ports; a program that tries to read
  the kernel, on a processor that is open to Meltdown, where it finds no page,
  and on one that is not, with interrupts that nothing can mask at every step
  of the way between the two, and panics on it; tones that a program plays,
  listened to in what the machine has played, alone and together, on two kinds
  of controllers, without any, in safe mode, up to a panic and through a
  controller that disappears; the panel in which the system asks for passwords,
  every question of it, over busy programs, over a desktop that is not to
  notice anything, on two sizes of the screen, in both languages, and with the
  memory of the machine searched for the password; a text that Notepad prints,
  all of it and one of its pages, with the question before a file is replaced,
  onto a disk that gets full, and given up in the middle, and the files read
  back; and the PDF Viewer with a document of 26 pages, one of 2,000, ones that
  other programs have written, one with a password, ones that want all the
  memory or all the time there is, on a computer with 160 MB too. Twenty-five
  more came with the first part of the fifth wave: a battery from the plug that
  is pulled to its last per cent, two of them, one that says nothing any more,
  its sign in the taskbar and the page *Power* in both languages; a computer
  that is too hot, and the brightness; an update that brings its programs,
  entered by the running system, one that has lost them, one that is cut off in
  the middle, one that fails, and one whose good start cannot be written down;
  the volume with the mouse, the wheel and the keys, on two outputs, and a test
  that is heard at the left and then at the right; Player, listened to song by
  song, with files that are damaged or lie, beside a program that takes all the
  time it can get, in Italian on the small screen; and memory that comes back,
  memory that is refused, and memory that runs out while two threads of a
  program and the kernel fight for the rest. Fifty-one more came with the rest
  of that part: DuffOS installed from the ISO image onto an empty disk, beside
  a Windows and beside a Linux made for it, onto an NVMe disk, and from the
  disk of a computer onto a USB disk with everything on it, each started
  afterwards without the medium; one that is cancelled, regretted, cut off
  three times and begun again, and one that puts a kernel back that was gone;
  the disks it leaves alone, and why; the first user of a computer, and the
  power cut while the files become hers; signing in with the keyboard and with
  wrong passwords, the lock, also with every page of memory taken, two users
  who find nothing of each other, two programs that change the users at the
  same moment, and a list of users that is damaged once and twice; printers
  that are asked what they can do, that get their pages in each of their
  languages, that have no paper, no time or no sense, and one that wants to be
  spoken to in secret; and a program that drives a USB device. A hundred and
  twenty-three more came with the second part of the fifth wave: volumes with
  FAT32 and DuffFS beside that of the system, opened, checked, repaired, moved
  to and from, damaged, dead, and in the middle of a power cut; sticks that are
  plugged in and pulled out while something is copied, two hundred times in a
  row, behind a hub, at the shutdown, and by somebody who wants nothing opened;
  the same disks as cards in the File Explorer, dragged to, closed, checked,
  and gone while six programs show something of them, and one that is damaged
  repaired for somebody who is no administrator; what the next start does,
  asked for in every way there is, and on a disk that does not let go of it;
  the page *Users*, one who is no administrator in every program that asks
  for one, and two users of whom neither finds anything of the other; signed
  packages, a maker who is trusted, one who is somebody else, and packages that
  need another program; a file with a new version that is taken, started and
  used, one that is damaged, too old or signed by somebody else, one that is
  cut off three times, and two at once; Secure Boot with a key that the
  firmware knows, with another one and with a signature that was changed, over
  an installation and an update; printers on a cable in three languages, and
  one that wants to be spoken to in none; headsets whose clock runs too fast or
  too slow, listened to while they come and go; the settings of a start on a
  disk whose registry the firmware cannot read; programs that have their code
  in memory once and end in every way, and the library that encrypts, also
  gone, older and replaced while somebody has it; and DuffFS without memory in
  the middle of its changes. A hundred and twelve more came with the sixth wave:
  programs that ask before they do something, with yes, no and nobody there,
  held to it at every call, in Italian and on the smallest screen; files that
  somebody opens with a program, lets go on it, pastes or chooses in the panel
  of the system, and those beside them, which it does not get; an installation
  that says what the program asks for, and the page on which all of it is
  switched; whose a file is, with two users on DuffFS, with one alone, and on
  FAT32; Programs and Updates, from the file to the way back, stopped at every
  moment, without room and on a disk that fails; a catalogue of programs and of
  versions from a server that is good, slow, silent, wrong or somebody else's;
  Recovery on a computer where nothing is broken and on ones where the kernel,
  the record of the start, the settings or the list of users is; a FAT32 volume
  whose folders are damaged, repaired twice, cut off, on a computer with users, and
  on disks that do not read or write; programs that have more memory together than
  there is, on a disk that is slow, damaged or gone; DuffOS put on a disk with DuffFS and
  swap, over an older one and over one that is damaged; and Disks: a new disk,
  one beside Windows and Linux, sticks formatted, written, kept as a file and
  pulled out in the middle, and those it does not touch. Nearly all of the
  older ones run on DuffFS since, because that is what the image has. Forty-eight
  more came with the seventh wave: the guide of the first start on a disk that
  *Install DuffOS* has made, by the keyboard and by the mouse, put off, cut off, and
  on systems that it is to leave alone; the files and the accounts of one user and of
  all of them taken along; both changes of summer time, with a clock that nobody
  writes and by a time server; an update that Secure Boot would refuse; a camera that
  is good, slow, silent, damaged or pulled out, two of them, and the sign that says
  who has one, over the lock too; Backup onto sticks of both kinds, over four days,
  cut off, pulled out, full, damaged and from a damaged disk, with two users and two
  computers, and looked at from outside; what the desktop paints, counted, and every
  picture of it compared with one that is painted whole; and a live system on which
  somebody saves something. Fifty-eight more came with the eighth wave: a
  touchpad on USB that points, taps, scrolls and is set as somebody likes it,
  and one that sends rubbish; one on an I2C bus that the kernel plays, by its
  interrupt and without, and devices there that cannot be used; keyboards and
  mice by Bluetooth, paired in each way there is, away and back, at the panel
  for signing in, and strangers who type and are not heard; DuffOS installed on
  an encrypted disk, alone and beside another system, started with its password
  and with its recovery key, with a disk that fails, bad sectors, a panic and
  an update on the way; and sticks that are locked when they are ejected and
  when somebody signs out. Twenty-five came with the firewall: every answer to every question, names
  that lead home, a program that has another one go for it, a rule that goes while somebody is connected, a public
  network in which no frame goes out for whoever knocks, forty thousand frames of nonsense, two users with an
  administrator, and every list of the page in Settings. Seven hundred and twenty-three of all run with a
  test build that opens the two windows of the old start, so that they test
  what they tested. Several machines run at once, each in a folder of its own,
  and each can have several processors (`--smp 4`). How long all of them take
  is in [PROGRESS.md](../roadmap.md). A scenario that needs something the QEMU at
  hand does not have is skipped, and the reason is printed.
* `scripts/check-images.sh`: Linux reads the disk image and the ISO image
  with its own partition table, ISO 9660 and FAT code, and for DuffFS the program
  `duff-read` does, which shares nothing with the driver. What they
  find is compared with what was put in (the files of `rootfs/`, every program as
  it was built, the four font files, and the seven shortcuts of a new desktop,
  which the script writes out for itself), and each file system is checked, by
  `fsck.vfat` or by `duff-read`: those the build tool made, and the one on the
  disk after DuffOS has written to it.
* The CI runs all of this for a pull request and when it is started by hand, and
  after a push to `main` all but the scenarios on Linux; see
  [Releases and CI](../building/releases.md).

Verified in VMware Workstation 26 with this desktop, by keyboard: the boot
with its full log on the serial port and the desktop at 1280x800; the Menu
(Ctrl+Esc) and its items; Notepad: typing, *Save as* with the panel that
chooses a folder and a name, a second Notepad opened with `notepad <file>`
and closed with Alt+F4; Alt+Tab and Shift+Alt+Tab between three windows;
the File Explorer: a folder opened, a search by typing, a file renamed,
its properties; a line copied in Notepad and pasted onto the command line;
the question about unsaved work at shutdown, called off once and answered
with *Don't save* the second time; *Restart* from the Menu, after which
the saved file was still there; *Shut down* from the Menu, with the whole
log and the machine off at the end. The virtual machine as
`cargo xtask dist` packages it was unpacked from its zip file and run
there as well: boot, a text saved from Notepad and read back at the
Command Prompt, shutdown from the Menu.

With phase 3, in VMware Workstation 26 again and by keyboard, with a test
build: the lines of the boot log about the screen (VMware's firmware
offers 24 sizes, from 640x480 to 2048x1536, and passes on no EDID, so the
automatic size is 1280x800 there as before); the Task Manager opened with
Ctrl+Shift+Esc; a Command Prompt made to stall, shown as not responding
and ended by force with *End task*; two Notepads on one button of the
taskbar, with their number; in Settings, a button for each window and
back, the date taken off the taskbar, the icons off and on, another
colour, and 1920x1080 chosen from the list with *Restart now*. The system
came back at 1920x1080 with the other settings as they were left;
*Automatic*, chosen by keyboard, and a second restart brought 1280x800
back; *Shut down* from the Menu turned the machine off.

With phase 4, in VMware Workstation 26 again and by keyboard, with a test
build: the test of user space in the boot log; `hello.app` at the prompt
with a file to print, and `faults.app` reading the memory of the kernel,
ended with its line in the log; the registry at the prompt, with values
of the system set and taken away; Notepad as a program, a Command Prompt
that was made to fault and took only its own window with it, and *End
task*; Peek put into the Menu with one key of the registry and started
from there; a text file opened in Notepad with Enter, the chooser for an
ending no program is set for, with the box ticked, and a text named
`.app` refused; then the Installer: Clock installed from its package
with Enter in the File Explorer, found in the Menu and started, the
newer version installed over it, the program taken off in Settings while
its window was open (it went on showing the time until it was closed),
and the registry without a trace of it; *Shut down* from the Menu.

With phase 5, in VMware Workstation 26 again and by keyboard, with a test
build: a start with no window open, which the boot log says in so many
words; a Command Prompt from the Menu and commands in it; the arrow keys
down the icons of the desktop, each marked in turn; Enter on Notepad, on
the Command Prompt (where `ls /Home/Desktop` listed the seven shortcuts)
and on *Computer*, which opened the File Explorer; Ctrl+Alt+D with windows
open, which put them away and left the keyboard on the icons, and once
more, which brought the last one back; three icons chosen with Shift and
the arrow keys and moved two columns to the left and one cell down with
Alt and the arrow keys; *Restart* from the Menu, after which the icons
stood where they had been left; a folder made on the desktop with
Ctrl+Shift+N, named in place and opened with Enter; such a folder deleted
with the Delete key, which sent it to the Recycle Bin without a question
and changed the picture of the bin, and a text deleted the same way in the
File Explorer; the bin opened with Enter on its icon, with both things
listed and where they had been; the text brought back to its folder with
*Restore* from the menu that Shift+F10 opens; the bin emptied from the
menu of its icon, after one question; Clock installed from its package
with the box of the Installer left ticked, after which its icon stood on
the desktop, in the first free cell and with the picture the program
draws; the program started with Enter on that icon; Clock taken off in
Settings, and the icon gone with it; *Shut down* from the Menu, with
programs running and with none. After dragging was built, once more: a
start, *Documents* opened from its icon with the letter D and Enter, a
text cut in the File Explorer with Ctrl+X and pasted on the desktop with
Ctrl+V, where its icon then stood, and *Shut down* from the Menu.

All of that was driven through VMware's command-line tools, which cannot
move the pointer. **With this desktop the mouse has not been tried in
VMware**: moving and resizing windows, the menus of the right button, the
wheel, double clicks and selecting were run in QEMU only, and so were the
icons on the desktop and the panel with the pictures of the windows, which
were seen in VMware and never clicked, and dragging from one window to
another, which nothing but a hand can do there. The driver of the PS/2
mouse is the one that was tried by hand in VMware with the desktop before
this one, and worked there.

**The size a screen names as its own has never been read from a real
EDID.** Neither QEMU's firmware nor VMware's passes one on, so *Automatic*
has given 1280x800 on every machine DuffOS ran on, and the code that
reads an EDID and chooses by it has only run in the tests on the build
machine.

Verified in VMware with the version before this desktop, and not repeated
since: the panic screen; the restart fallbacks through the keyboard
controller and the firmware, and power-off through the firmware; the ISO
image in the CD drive of a machine with 128 MB of memory and no disk
(boot, files listed, read and written, a restart after which the written
file was gone as it should be, power-off).

USB in VMware Workstation, with the machine `cargo xtask vmware --usb`
writes (a USB 3 controller, the disk as a USB disk, a USB keyboard): the
firmware starts DuffOS from the USB disk; the controller, the disk and the
keyboard are found and put to use; commands typed arrive through the USB
keyboard (seen once with a build that counted its reports), Caps Lock
included; files of up to 3.5 MB were written and read back; after a
restart they were still there; shutdown leaves the volume clean and stops
the controller. The machine without a USB controller behaves as before,
and says in one line that it has none.

What was run where, for USB:

| | QEMU 11.1 | VMware Workstation 26 | A PC |
|---|---|---|---|
| The controller: start, ports, stop | yes | yes | no |
| USB keyboard | yes: full speed and high speed | yes: full speed, VMware's own | no |
| USB mouse | yes: full speed and high speed, with its own reports and with those of the boot protocol | no: VMware's USB mouse has no boot protocol, and DuffOS 0.6 needed it | no |
| USB tablet | yes | no | no |
| USB disk as the root file system | yes: SuperSpeed and high speed | yes: SuperSpeed | no |
| Plugging in and pulling out | yes | no | no |
| Failing, silent and removed disk; a refused request | yes | no | no |
| Two controllers at once | yes, once by hand | no | no |
| Under hardware virtualization | yes, once by hand (WHPX), up to a restart, which does not come back there with or without USB | yes (VMware always uses it) | - |

Not tested in VMware: the triple-fault restart and the switch into ACPI mode,
which VMware's firmware never makes necessary; the pointer in a machine with a
USB controller; devices of the host handed to the machine, which VMware puts
behind a hub. **Nothing of phase 7 was run in VMware so far**: neither several
processors, nor NVMe, nor its hubs, nor the interrupts by message, nor its USB
mouse, which should work since, nor its sound, nor the button by which it asks
a guest to shut down.

Not tested at all: a physical machine. See [Real hardware](../guide/real-hardware.md).
