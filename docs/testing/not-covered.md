# 7. What is not covered

- Mouse movement and clicks under VMware are not part of any automated
  test. The scenarios drive the mouse in QEMU only; in VMware it has to be
  tried by hand. It was tried that way on VMware Workstation 26 with the
  first desktop (the pointer, clicks, a window dragged) and worked. With
  the desktop of phase 2, where everything can be done with the mouse,
  nobody has tried it in VMware yet: resizing, the menus of the right
  button, the wheel, double clicks and selecting were run in QEMU only,
  and so were the icons on the desktop and the panel with the small
  pictures of the windows.
- Dragging files from one window to another in VMware. It needs the
  pointer, so the four `p5-drag-*` scenarios ran in QEMU only, and nobody
  has gone through the part "Dragging" of the checklist by hand there.
- The size a screen names in its EDID. Neither QEMU's firmware nor
  VMware's passes an EDID on, so the automatic size was 1280x800 (or the
  largest size on offer below that) in every run, and reading an EDID and
  choosing by it is covered by the host tests only.
- A size of the screen chosen while the system runs from a USB disk, and on
  a machine with more than one screen.
- Code for machines that neither QEMU nor VMware imitates: 5-level paging
  (no firmware at hand turns it on) and screens whose pixels are not in
  blue-green-red order. Both are written and have never run.
- The ISO image on a physical disc or a physical USB stick, and in VMware
  with the CD drive on anything but the SATA controller.
- The pointer in a VMware machine with a USB controller. VMware's USB mouse
  could not be used by DuffOS 0.6 (it has no boot protocol). It should be used
  as a tablet now; nobody has started such a machine since. The PS/2 mouse is
  still there and its driver starts, but whether VMware goes on sending the
  pointer to it was not tried. In VMware nothing was plugged in or pulled out
  either, no device of the host was handed to the machine, and its two hubs
  were not met again since DuffOS uses hubs, and no stick was plugged in there.
- A stick as it is made: every one of the scenarios is a file of the build
  machine that QEMU shows as a disk on USB 3. A stick from a shop, a card
  reader, a disk drive that has to come up to speed, a stick that breaks off
  for a moment and is there again, and one that says that everything is written
  when it is not, were never seen. Disks on SATA and NVMe that come and go
  while the system runs are not used at all.
- A FAT32 volume that another system has damaged: those of the tests are damaged
  by the build tool, in ways that somebody thought of, and by chance. A stick that a
  camera or Windows has left like that was never repaired.
- USB with anything but emulated devices. The parts of the USB code that no
  emulator at hand reaches are listed in the README ("Code that has only met an
  emulator, or nothing at all"): among them low-speed devices, real hubs, a
  slow device behind a fast one, real devices with several parts, controllers
  with 64-byte contexts or with scratchpad buffers, and taking a controller
  away from firmware that still uses it. Writing an image to a physical stick
  was not tried either.
- The whole set of scenarios in the CI as it is today: on Linux those of the
  sixth wave were the last ones when this was written (section 4), on Windows those of
  version 0.6.0. By hand all of them ran on Linux (see the end of section 2). Nothing at
  all was tried on macOS.
- The programs on Linux in the CI, beyond what the Linux job does. There
  they are built and linted, put on the images, and compared byte for byte
  with what Linux reads back from the images; in the eight scenarios of
  that job the system starts with them, and `m4-shell` goes through the
  commands of the Command Prompt.
- Of `scripts/fetch-apps.sh`, in the CI, the ways that stop it. The CI
  took the ways that go on: a branch the programs have (`main`, and a
  branch for trying the workflow), and for the tag of 0.4.0 the commit
  that `scripts/apps-commit.txt` names, on both machines. The others
  were run by hand only, in folders made for it, on this machine
  (Windows, the shell that comes with Git): a file that names no commit,
  or two, and a commit the programs do not have, which stop it and leave
  nothing behind; the notice when the programs' `main` has gone on since
  the commit of a tag; a branch the programs do not have (their `main`
  is taken); a folder that is there already.
- The files of the release 0.4.0 after they were published. They are
  the ones the run of the release built, started and checked, and their
  sums were checked once more before they went up; nobody has downloaded
  them and started them since.
- The packages on the release page of the programs. A package that was
  downloaded from there has not been installed on any machine: every
  installation that was tried began with a package the image carried,
  built on the same machine. Peek's package has not been installed at
  all; in the scenarios Peek is started from its file in `/samples`.
  The workflow that makes those packages builds on Linux. The scenarios
  that install Clock ran with programs built on Windows and, since 22
  December 2026, with programs built on Linux.
- A program built on another machine is not the same file, byte for
  byte, as the one built here: the names of its functions carry a sum
  over the place of the sources (see "The programs" in the README). So
  the scenarios that install Clock wait for no size any more (they write
  `{n}`); the figures were 285 KB to install Clock 2.0.0 and 252 KB once
  installed when 0.6.0 was made.
- An installation cut off at another moment than while files are copied.
  The moments between the two renames and before the journal is removed
  cannot be hit from outside; they are covered by the host tests of
  `duffos-pack`, which cut the installation off after every single step
  on a volume in memory, not by a scenario.
- A package of more than a few megabytes, and a volume that fills up
  while a package is installed by something else writing at the same
  time.
- The network on anything but the adapters of the virtual machines. The
  drivers have met QEMU's `e1000`, `e1000-82545em`, `e1000e`, `igb` and
  `rtl8139` and, by hand and before phase 7, VMware's `e1000e`; no adapter
  made of metal. The other 105 of the 110 numbers in their tables stand
  there from documents: 80 of the driver `e1000`, 21 of `igb`, 4 of
  `realtek`. What `force-pch` and `force-i210` show is that the steps for a
  chipset and for an I210 are in nobody's way, not that they are right.
- Interrupts by message or by a line on a real board, where the chipset and the
  firmware have a say, and in VMware. In QEMU disks, USB controllers and the
  network adapters use them. A line that has to be switched on by the firmware
  before it can be used, and one behind two bridges in a row, are in the host
  tests only.
- The tables of a real computer. The programs in them are run with those of
  QEMU and with fourteen that were written for it. That the kernel keeps them
  from its memory and its disks was shown with tables that reach for them; what
  the table of a real board does with its own hardware, and with a lock that it
  shares with the firmware, was not.
- Every kind of a mistake in SSE: QEMU without a virtual machine underneath
  never reports one (exception 19), so the scenarios use the x87 unit, and
  `faults.app sse` waits for a real processor. AVX-512 is in no emulator at
  hand.
- A power cut with a real disk. The scenarios switch a virtual machine off,
  whose disk is a file of another system that goes on running; the host
  tests have a disk that writes in any order until it is told to empty its
  cache. Neither says what a real one does that is not true to its word.
- NVMe disks of a real computer or of VMware. Real disks with sectors of 4096
  bytes; such disks on SATA in a scenario, because QEMU has none (a controller
  made up for it was used by hand). A partition table and a file system
  that *Install DuffOS* or *Disks* has made on a real disk.
- DuffFS on a real disk, or for longer than a scenario takes. **That is the usual
  case now**, since every image and every new installation has it, and the first thing
  to try. The power cuts in
  `s2-duff-cuts` are cuts of what QEMU was told; a disk that says that a flush
  is done when it is not was not played, and no journal helps against it. USB
  disks were not recorded. How long the repair of a large volume takes is not
  known, and a block of its maps that cannot be read is in the host tests only.
- What a power cut leaves on FAT32, at every write of the running system: there
  is `host-synced` for what was promised, and no `host-cuts`; the host tests of
  the driver do that.
- The boot manager with any firmware but OVMF: others may sort their entries
  anew, forget them, be slow to write one, or start `BOOTX64.EFI` whatever
  their entries say. The other system it was tried beside is a small program,
  not Windows. An update that was fetched from a real server: the only one is the
  lab of the runner, which has no other traffic, no redirects to a third address and
  no slow line.
- Installing beside a real Windows or a real Linux. Those of the scenarios have
  the partitions, the identifiers and the files such a system has, known bytes
  in place of its volume, and a program that plays it at the start. What
  Windows says when it finds another system first, whether its updates put it
  in front again, and a Windows that was only put to sleep are known from what
  is written about it. BitLocker and a dynamic disk are made of the marks by
  which they are told.
- Secure Boot with any firmware but OVMF, with the keys of Microsoft beside
  one's own, or beside a real Windows, which may ask for its recovery key when
  the keys change; restoring the keys of the maker; and the commands of
  `docs/SECURE-BOOT.md` under Windows. The scenarios sign with a key that the
  firmware was given before the start.
- A disk that fails while *Install DuffOS* writes, but for one that is pulled
  out: the host tests of `duffos-setup` let every write fail and cut the power
  after each; the scenarios cut it at three moments.
- Sixteen users on the panel and on the page "Users", a disk that fails while
  the first one is made (the host tests have that), and how long a password
  takes on a real computer.
- An update from one version of DuffOS to another that differs from it: the one
  of the scenarios is built from the same sources and has another number. The
  power was cut at every write of its first start once, by hand; the host tests
  do it each time, in more ways than the scenarios (`i3-trial-cut` has one
  moment). An EFI partition without room for a new kernel, a volume without a
  free block while the programs change places, and a volume that was brought to
  the kernel of another version by hand are in the host tests alone, and the
  notice about the last one was never seen.
- The key of DuffOS. Only its owner has the secret half, so no test can sign with it:
  everything about signatures was tried with the keys of the tests,
  which are in the repository. The first update of 0.7.0 is the first that is
  signed with the real one. (The key was made in the PowerShell of Windows, where the
  passphrase shows as stars.)
- What a program needs, with programs of others: in the scenarios Curves needs
  Clock, and nothing else needs anything; and the only catalogue is the one that
  the runner makes for a scenario.
- What a program may do, with programs of others: all that ask for something are the
  samples and copies of them. That a permission can be got around by one that is
  written for that was looked at call by call; `faults.app reach` and `permissions`
  try what came to mind, and nobody from outside has tried. The word `camera` was
  tried with a copy of Camera; `usb`, `printer` and `microphone` have no program that
  uses them, but for those of the system.
- A camera as its maker builds it. The one of the lab follows our own reading of the
  specification, at 12 and 480 Mbit/s, with up to 640x480 ten times a second.
  Thirty pictures a second, 1280x720, USB 3, a camera behind a hub, a bus that has no
  room for the size that was chosen, photographs as a real sensor makes them, and the
  many cameras that want to be treated in a way of their own were never met. That the
  light of a camera goes off with the picture nobody has seen.
- Summer time beside a Windows that runs, on a computer that was off in the night of
  the change, or in a country that changes its rules: the last takes a new version of
  DuffOS.
- The guide of the first start with somebody who has never seen it.
- Backups of a real home folder, on a real stick, over weeks. The days of the
  scenarios are clocks that were set.
- How long a picture of the desktop takes, on any real screen; one whose memory is
  slow; and screens with other orders of the colours or with 30 bits, which the host
  tests have and no machine here.
- Swap with a real disk and a real processor, and for hours.
- Recovery on a computer that is really broken, and the entry in the firmware that it
  makes anew, with any firmware but OVMF.
- That programs are where nobody can guess, against somebody who tries.
- What one program can find out about another one that has its code in the same
  pages, by measuring how long it takes to read there. The way out of that,
  `share: "no"`, is tested as such; the measuring was not tried. Nor were these
  pages ever used by processors that are not emulated, or by more than four.
- A library `tls` of a version to come under a program of today. That one of
  the version before is refused is in `k-library-https`.
- The Calculator, Archive, Pictures, the PDF Viewer and Player with the files of
  real people: every archive, every picture, every document and every song of
  the tests was made for them. A picture of a camera with 100 million pixels, an
  archive of gigabytes, and a song of hours.
- How long the PDF Viewer takes for anything: the computer the scenarios ran on
  has no hardware virtualization and other work to do.
- Paper. What is printed into a file the build machine reads back, and what a
  printer gets is read by the lab, which plays the printers after our own
  reading of IPP. **No real printer was ever spoken to**, on a network or on a
  cable. Which way the back of a sheet is turned, how wide a margin is, what a
  printer does with a job that has no name it likes, and one that wants a job
  made before the document comes, only a real one can say.
- That a page of a printed file has the right things on it: how much is drawn is
  held for one page with one line on it, the rest is seen in the pictures alone.
- Printing into a file whose name has more than 250 bytes, in letters that
  take two each: that the file beside it, with the ending `.part`, gets a name
  that is not too long was corrected after reading the source, and not run.
- What the next start does on the firmware of a real computer: whether it lets
  the kernel write over a file before anything runs, whether it shows its
  settings when it says that it does, and one that does not take that wish out
  itself. A `\DUFFOS\NEXT.TXT` that the firmware cannot read cannot be played
  with QEMU, whose firmware reads that sector in one piece with the folders and
  does not find the kernel then.
- An encrypted disk that is a real one: how long a guess takes, how much it slows
  a fast disk, a keyboard that is not ready yet when the password is asked for, a
  screen that shows nothing then. Nobody from outside has looked for a way around
  the encryption; what was looked for is what the scenarios and the tests name.
  The power button does nothing at the question, and no scenario presses it.
- The choices of a start on the firmware of a real computer, and safe mode
  where something is really wrong: a screen that cannot be read, a driver of
  the network that brings the system down. The scenarios choose what safe mode
  has to leave out; nothing in them is broken.
- Disks as such on real disks.
- Threads on processors that do not keep what is written in the order that x86
  gives, because DuffOS runs on no other; and more than four processors at once
  with programs that have several threads.
- Programs of others with several windows or threads: `threads.app`,
  `hello.app --windows`, `faults.app`, the PDF Viewer and Player are all there
  are, and they were written by whoever wrote what they test.
- Memory that runs out in ordinary use. The scenarios take it away on purpose,
  on small machines, for a minute or two; nobody has worked for a day on a
  computer that is always short of it. That a megabyte of small things, asked
  for at once where nobody can wait, still ends in a panic is known from the
  source, and no scenario does it. The amounts of `m7-memory-*` say when the
  start gets by, not how it is to work with so little.
- The report of a panic on a real disk, with a real controller that has just
  been in the middle of something.
- The variables of the firmware on a real board. Some firmwares fail in them,
  and that DuffOS notices was only shown with one that was made to fail.
- USB devices as their makers build them. The keyboard, the touchpad, the
  printer, the headset, the camera, the device that lies and the one that programs drive
  are played by the runner after our own reading of the specifications, all of
  them but one box for sound at 12 Mbit/s.
- A touchpad of a maker, on USB or on I2C: whether it takes what it is asked in our
  order, whether its reports are what we read out of the description, whether it says of
  a palm that it is one. And how it feels: the speeds, how long a touch is a tap, how
  far two fingers go for a line, when a thumb rests. All of that are numbers at the
  top of `crates/hid/src/touchpad.rs` that no hand has tried.
- An I2C controller of a chipset. The one of the scenarios is played by the kernel
  itself, written by the same hand as the driver: the clock where the
  tables of the firmware say nothing, the private registers of Intel's, whether
  those of AMD interrupt by the line that the tables name, and `_PS0` of a real table
  are guesses. A tablet and a touch screen on that bus were not played.
- An adapter for Bluetooth, a keyboard or a mouse that is really in the air. The
  adapter of the lab is played by the same crate that the kernel has: the radio,
  the timing, an adapter that does not like a command, two devices that disturb
  each other. An adapter that stops answering is noticed only when something is
  wanted of it. And a flood of more than sixty events at once was tried in the
  host tests alone, because QEMU loses some of them.
- Streams over USB at the speed of USB 3, on a real controller, for a device of
  12 Mbit/s behind a hub of 480, which nearly every dock is, and on a bus that
  has no room for them: QEMU never refuses and never comes too late. A headset
  that wants the computer to find out how fast its clock goes from what it
  records clicks now and then: that is known and not done.
- Four of the seven layouts of the keyboard on a machine, those of the United
  Kingdom, Germany, France and Spain: their keys were typed on the build
  machine only.
- A server of the internet over HTTPS, from DuffOS. That a certificate was
  taken back is not looked at by anybody.
- That typing stays quick beside programs that compute, on several processors:
  `k-levels` has one, because several that are emulated would take the time of
  the computer that emulates them. It can fail on a sound system if that
  computer becomes slower between its two halves.
- Damaged disks that are really damaged: in the scenarios and the tests a
  sector is empty, wrong, or cannot be read; a disk that answers now one way
  and now another was not played.
- That the guards against processors that guess close what they are for.
  Nothing here can measure it: QEMU does not guess, and a real processor was
  not at hand. What the scenarios `k-way*` show is that the kernel is not in the
  page tables of a program and that the way in and out is right at each of its
  steps. IBRS, STIBP, IBPB and `verw` are offered by no processor of QEMU, so
  another register stood in for them.
- Sound that somebody has heard. All of it was played into files, and the
  runner looked for the tones there. The driver has met the controllers and the
  codecs of QEMU: which way a real codec takes, how its loudness is to be set
  and what a maker has wired behind it is known from the specification and from
  lists that were made up. Whether it plays for hours without a gap cannot be
  told on an emulated machine, which has gaps of its own.
- Headphones that are plugged into the computer itself while something plays:
  no codec of QEMU reports that, so where the sound goes then, and the volume
  that headphones have of their own, are in the host tests only. And a codec
  that cannot change its loudness itself, for which the system does it: all of
  QEMU's can.
- The power button, the lid, the embedded controller, the battery, the plug, the
  temperatures, the fans and the brightness of a real computer. A press is what
  QEMU's monitor makes of one; all the rest are tables that were written for the
  tests, and two other devices of QEMU that answer in the place of the
  controller. So a battery changes when a scenario says so, answers at once and
  does not lie but where it is meant to. That a laptop still has the strength to
  shut down in order at 1 % is a hope.
- The keys for the volume, for music and for the brightness as laptops have
  them, behind the key Fn. What was pressed are those that a keyboard on PS/2
  or on USB sends, and events that a table of the tests reports.
- An attack on the rights of the users. That Bruno is refused what is Anna's,
  by the rights that DuffFS keeps of each file and by the folder on FAT32,
  and asked for an administrator where something is everybody's, was looked at
  call by call and program by program; that somebody who has the disk in
  another computer reads everything on it is known, unless it is encrypted.
- The panel for passwords: the registers of a processor are not searched for what
  was typed, and the power button pressed while the panel is open was not tried.
- Random numbers of a real firmware, which often come from a chip that takes
  its time; a processor whose generator has nothing to give for a while.
- The larger sizes of the font on a screen: the files are there and read by
  a test, and the largest is what a text is printed with, but on a screen
  nothing draws with them yet.
- The network of the scenarios is the build tool's own (the lab), and it
  is as patient as a program on the same computer: no frame is lost on
  the way, none comes twice or out of order, and the other end never
  takes longer than a few milliseconds. What `smoltcp` does about all of
  that is its own tested business; that DuffOS drives it rightly through
  a loss has not been shown.
- The internet. No scenario uses it. Two starts by hand went through to
  it, one in QEMU and one in VMware (see the checklist above for what
  was looked at); nothing fetches a file of more than 2.5 MB, nothing runs
  for hours, and no lease was renewed after the hours a real server
  gives (the scenario uses twenty seconds). The clock asks its server
  again after six hours, which nobody waited for.
- A DHCP server that refuses a renewal, two name servers of which the
  first is silent, a time server that sends the client away or whose
  clock is not set: the answers are read by the host tests; none of it
  happened to a running system.
- More than one program on the network at a time, beyond `netstat` in
  one prompt while `knock` holds a connection in another; the limit of
  twenty-four sockets for all programs together (the limit of eight for
  one program is shown by `knock sockets`).
- The switches, fields and buttons of the page "Network" with the
  mouse: `p6-net-settings` clicks the page in the list and goes on with
  the keyboard. The click on the sign of the taskbar is in two
  scenarios.
- What came with phase 7 anywhere but under Linux with QEMU 8.2.2 and 10.1.0:
  its 876 scenarios have not run under Windows or with QEMU 11.1,
  and nothing of phase 7 has been started in VMware. The Windows jobs of the CI
  run every file in `tests/scenarios`, so they will run them;
  `i6-secure-boot-unsigned` is skipped there, because the keys for tests are
  only looked for where Debian and Ubuntu put them, and it is not known whether
  the QEMU there has the device the USB lab needs. The kernels with the newer
  test features are built by the scenarios that need them, and the Clippy of
  the CI does not name them yet.
- The refusal of a package whose program was made for a newer DuffOS, by
  the Installer in its window: it is covered by the host tests of
  `duffos-pack`. That such a program is not started is in `p4-damaged`.
- Several processors that really work at the same time, but for those of the
  computer the scenarios run on: QEMU's emulation gives each processor of
  the machine a thread of its own, and that is all that was tried. No
  hardware virtualization, no more than eight, no two kinds of cores in one
  computer.
- How fast anything is, but for keys, menus and the pointer beside programs
  that compute. Nothing of phase 7 was measured on a computer that has nothing
  else to do: neither what several processors bring, nor NVMe against SATA,
  nor what the guards cost.
- Real hardware. DuffOS has only run in QEMU and in VMware Workstation.
  Section 6 is the list for the first try.
