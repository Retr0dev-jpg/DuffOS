# Decisions: Devices: input, sound, printers, cameras, power

* **PS/2 input first, USB next to it.** VMware and QEMU emulate PS/2, and
  it needs a few hundred lines. The input queue between the drivers and the
  desktop does not know where events come from, so the USB keyboard and
  mouse drivers were added later without touching anything above it. Both
  kinds work at the same time; nothing chooses between them.
* **USB: xHCI only.** It is the controller of every PC since about 2013,
  and the only one current chipsets still have; all sockets of such a
  machine, USB 2 ones included, belong to it. The older controllers (UHCI,
  OHCI, EHCI) would be three more drivers for machines that mostly have
  PS/2 ports and SATA anyway. Such a controller is named in the log as not
  used.
* **USB without interrupts**, up to 0.6. The controller keeps a ring of
  events, and the driver read it from the 100 Hz tick and from every wait,
  as the AHCI driver did too: the kernel had no interrupts by message. Since
  the second wave of phase 7 the controller interrupts, and looking is what
  remains if its messages do not arrive. The interrupt only takes the events
  out of the ring and passes reports on to the input queue; everything that
  takes time (resetting ports, setting devices up, recovering endpoints, the
  lights of a keyboard) happens in tasks, as before.
* **No hubs**, up to 0.6. Only the sockets of the computer itself were used;
  a hub was reported with a warning, because what hangs behind it silently
  does not work. But many computers have one inside, between the controller
  and some of the sockets, and there the keyboard did not work. Phase 7
  brought the driver.
* **The boot protocol for keyboards and mice**, up to 0.6. Every USB keyboard
  and nearly every mouse can be switched to it, and it needs no parser for
  report descriptors. But a device that offers only the full protocol, as
  tablets and the mouse of VMware do, was named and not used, and no mouse
  had its buttons at the side. Phase 7 brought the parser; see below.
* **A driver that nobody could run says so.** For most of the adapters
  there is no emulator, and none of them was at hand. The drivers were
  written from documents and from what other free systems do about faults of
  the hardware, tested against made-up registers, and marked as untried. The
  log says it of the adapter it finds, and a driver that cannot start one
  writes down what stands in its registers, so that the first person with
  such a computer can send back a log that helps. The adapter is left alone
  then, and another one is used if there is one.
* **A device says itself what its reports mean**, and the boot protocol is
  what is left for one that says it badly. A keyboard is the other way round:
  its boot reports are the same for all and tell everything, so there is
  nothing to win and something to lose by trusting its own.
* **The layouts are those of Windows**, because that is what is printed on
  the keys. The Italian one has `~` and `` ` `` besides, where Linux has them: a
  command prompt cannot do without. They are drawn in the source as the
  keyboard looks, so that a mistake can be seen.
* **System+Space goes back and forth between two layouts**, also if more were
  chosen. Going round in a circle would mean looking at the sign each time;
  a third one is taken to the top in Settings.
* **The power button is a click on *Shut down*, and nothing stronger.**
  Programs with work that is not saved ask, and whoever cancels goes on
  working. For a computer that does not react there is the button that is held
  down, which the board sees to by itself. A press before the desktop is there
  counts for nothing.
* **Closing the lid does nothing unless somebody wants it to.** What it does on
  other systems is to put the computer to sleep, and DuffOS cannot do that.
* **Sound is mixed in the kernel, by the most urgent task there is.** It is the
  one thing that is heard if it comes too late. It takes what is there, waits
  for no program, and is never more than a few hundredths of a second ahead of
  what is heard.
* **A program need not ask whether there is anything to play on.** On a computer
  that has nothing the sound goes on by the clock, so that a player does not
  stand still and nobody has to write a second way through his program.
* **A program that is late is silent, and then has to have a tenth of a second
  ready** before it is heard again. A buzz of ever so many small pieces would be
  worse than the gap.
* **One prints into a file before there is a printer.** *Save as PDF* is the
  first entry of a list that the printers have joined since. Everything up to
  there is the same: the panel, the pages, the thread that prints and the
  window that shows how far it is. And what comes out can be read back by a
  test, which paper cannot.
* **A printed page is a picture.** The programs draw it as they draw a window,
  and nobody has to describe letters to a printer. Its price is the size of the
  file, and that nothing can be searched in it. It is asked for in strips of 256
  lines, so that nobody has to keep a page in memory whole, which takes 35 MB.
  (The PDF Viewer does it all the same, because its library draws whole pages.)
* **What is shown is what the computer has.** No sign without a battery, no
  brightness without a place for a battery or a lid, on the page *Power* no line
  that would stay empty. And no word about sleep anywhere, because there is none.
* **The volume is in the taskbar, because it is wanted in the middle of
  something.** The panel for the keys shows itself for two seconds and takes
  nothing away from whoever types. Headphones have a volume of their own, so
  that nobody gets the one of the loudspeakers into his ears.
* **The keys for music are for who made the last sound**, and not for the window
  in front: whoever presses *Pause* means what he hears.
* **A program that prints does not speak to the printer.** It makes its pages
  and hands them to `print.app`, which has the encryption, the languages of
  printers and the patience. So Notepad can be closed while the paper comes
  out, and what a stranger answers is read by a program that has nothing else
  in it.
* **Nothing has to be fetched for a printer.** What is asked of one is what it
  says about itself (IPP, or its identification on a cable), and one that says
  nothing gets one of the languages nearly all of them read. There is no driver
  by its maker, and so no list of models.
* **USB devices are given out by what they are, and one at a time.** What has a
  driver, what one types with and what holds files is never given to a program.
  A printer or something that measures the heat of a room is, to the program
  that knows it, as long as that one runs.

The second part of the fifth wave brought volumes beside that of the system,
which the File Explorer shows as disks, the page *Users*, signatures, the file
of a new version, what the next start does, and printers and headsets on a
cable:
* **A printer on a cable is driven by a program.** It is spoken to for seconds,
  by something that reads the answers of a stranger, and only while somebody
  prints. None of that has to be in the kernel, and nothing stays in memory to
  watch for printers: whoever shows a list looks.
* **A document that was cut off is thrown away in the printer too.** One that
  has half a page in its memory prints it with the next document, on the paper
  of somebody else.
* **A headset says how fast it is, and is believed within limits.** Two clocks
  are never alike, and a mixer that goes by its own is a click ahead or behind
  after a minute. What cannot be is passed over, and a device that says it
  again and again is not listened to any more.

The sixth wave brought DuffFS as what an installation gets, the repair of FAT32,
owners and rights of files, permissions of programs, swap, Recovery, Disks, and
Programs and Updates with a catalogue:
* **Who has a camera is said by the system**, in a place no program can paint and in
  the one colour that no other sign has. What counts is that a program *has* it, and
  not whether pictures come at this moment: whoever has it can have it film at any
  time. A menu is no way to hide it either.
* **A camera is read by a program, and by one that may do little.** What a camera
  sends comes from a stranger, whoever has plugged it in. So the kernel hands over
  packets and understands none of them, and *Camera* is held to cameras and the
  folder Pictures, though it is a program of the system.
* **What is missing is said by whoever knows.** A photograph with a hole in it can
  still be drawn, and looks like a bad camera. Only the system knows that a packet was
  lost, so it says so with the next one, and such a picture is thrown away.
* **The window is a mirror and the file is not.** Everybody knows himself from the
  mirror, and everybody else has to read what is on the sheet that he holds up.
* **What Bluetooth is lies in a crate without a radio and without a clock**: it gets
  bytes and the time, and says what is to be sent. So an adapter and the devices
  around it can be played on the build machine, broken off at every moment and made to
  lie, and the same played ones are plugged into the machines of the scenarios.
* **It was written first and compared afterwards.** The specifications were laid
  beside it three times, by three readers, chapter by chapter. To the first everything
  seemed to agree; the two others found some twenty places where it did not, and the
  played adapter had agreed with every one of them, for who writes both sides makes the
  same mistake twice. The conversations of the document stand in the tests now, byte
  by byte.
* **A device is paired with the computer.** The other way, a keyboard that comes and
  goes with a user, leaves a computer whose lock nobody can type at.
* **What can type is asked about if it has proven nothing**, and by what its reports can
  do. A "mouse" with keys would otherwise be paired without a word, and type.
* **The keys are where no program reads them**, not even one of the system with an
  administrator behind it: nothing that a program could want with them is as harmless
  as it looks.
* **The computer decides when a device has to go**, not the adapter: no proof, no
  encryption, too short a key, and nothing of it is read.
* **A touchpad is one engine for every bus.** What a pad says about itself is read by
  the same code from USB, from I2C and in the tests, and the driver of a bus has two
  functions to write: get a report, set a report. All of it is counted in whole
  numbers from the size that the pad gives, so a finger goes as far on a small one as
  on a large one.
* **What a finger did while nobody could say what it meant is not made up for later.** A
  stroke of three fingers that are lifted one after the other would otherwise turn the
  wheel at its end.
* **An I2C device is asked, because its interrupt cannot be had.** The pins it ends at
  are a driver of its own for each chipset, and the difference is thirty milliseconds
  for the first movement. Where the tables name a line that can be had, it is used.
* **Late is what does not move.** With a clock for the whole transfer three of nine
  devices were given up on a busy computer, though nothing was wrong with them.

And it brought the encrypted disk:
