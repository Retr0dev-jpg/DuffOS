# Known limitations

* **Processors**: at most 64. All interrupts of devices go to the first one. Of
  the programs of the system only the PDF Viewer and Player have more than one
  thread all the time, and Install DuffOS, Disks, Recovery, Programs and Updates,
  Print, Notepad, Settings and the File Explorer while they are at some longer
  work, the last one only for what it asks of a disk; each of the others runs on
  one processor at a time. A program or a task is moved to any processor that is
  free, without regard to which cores are fast and which are slow, or which two
  are threads of one core. A processor with nothing to do is halted; nothing makes
  it use less power beyond that, and nothing changes its speed. How much faster
  anything is with several was not measured yet.
* **Who goes first**: the levels are strict. On a computer with one processor
  a program in front that never rests leaves the others 10 of every 500
  milliseconds. The user can give a program a low priority until it ends, and
  nothing keeps that for the next time; the list of the Task Manager does not
  show it, only the menu of the row. A lock inside a program does not lend its
  level: a thread of a low one that holds it keeps a thread of a high one
  waiting.
* **Threads**: 32 in a program and 104 in all. None can be ended from outside
  or is listed on its own; the Task Manager shows the program. What a thread
  has for itself alone it has to keep on its stack: there is no
  `thread_local`. A program that uses the feature `web` still stands still
  while two computers agree on a key.
* **Processors that guess**: programs are not kept from finding out what the
  processor has guessed about the kernel or about each other wherever the log
  says *Left open to speculation*. On Intel processors from before about 2019
  programs run with page tables that do not have the kernel, so that they
  cannot read its memory that way; they can still find out where a few parts
  of it are, and where the programs on the other processors run at that moment.
  That costs time with every system call and every interrupt, and it was tried
  on emulated processors only. A further processor that needs more than the
  first one is not used. Nothing helps yet where a program can teach the
  processor where a function of the kernel returns to, nor between two programs
  on the two threads of a core beyond what STIBP does. A program that is not
  trusted does not belong on this system (see "Processors that guess" under
  [User space](../internals/user-space.md)).
* **Programs**: sixteen at once, twelve of them with a window, each with a quarter
  of the memory and the swap together at most (127.5 MiB of 512 without swap) and
  never more than 4 GiB. But for the one that encrypts there are no shared
  libraries: every program carries its own copy of the SDK, the font and the
  controls, which is why the smallest one of the system with a window is a file of
  321 KiB, the File Explorer one of 982 KiB and Disks one of two megabytes;
  `curl`, which has none, has 230 KiB. That copy is in memory once if the same
  program runs twice, and twice if two different ones do. A package cannot bring a
  library along. The PDF Viewer is the largest, with 5.5 MB, two thirds of which
  are program code; the fourteen fonts it brings are a quarter of a megabyte. The
  system calls are a stable interface from version 0.7 on (see "The promise" under
  [User space](../internals/user-space.md)); that covers a program that was built, not the
  functions of the SDK, which may change for whoever builds one again.
* **Permissions**: they hold programs that did not come with the system; those in
  `/System/Apps` may what the user may. The unit is the program, not the thing it
  wants: `network` is every address, `files` every file of the user and `camera` every
  camera, and nothing shows afterwards what a program has done with a yes. That a
  camera is in use shows as long as it is. Who a program is, is known
  by the key that signed it, or by the sum of its file where nobody has; the id it
  names is its own word, so two programs without a signature that name the same
  one share a folder in `AppData`. A permission counts for whoever may make a
  request, not for what goes over it: a program with `network` can send away
  whatever else it may read. What a program has shown or played before a no cannot be
  taken back. A word that this DuffOS does not know gives nothing. And a program can
  show the panel that chooses a file as often as it likes, one at a time.
* **Installing**: a package is not compressed. It can be signed and need not
  be, and **DuffOS has no key yet**, so nothing says of any package that it is
  one of the project. A key that somebody else has got hold of cannot be called
  back: a maker who was trusted is trusted until his file in `/System/Keys` is
  deleted. What a package needs comes with it only from a
  [catalogue](updates.md), and **there is no catalogue yet**; from a
  file, what is missing has to be installed by hand before. The names and the
  descriptions in a catalogue are in one language. There
  is one installation at a time. A DuffOS from before 0.7.0 that
  somebody goes back to knows nothing of all this, and replaces a signed
  program without a question. A program that is replaced or taken off while it
  runs goes on running until it is closed, and what it stores in its branch of
  the registry after it was taken off stays there. On a live system what was
  installed is gone at power-off, like every other file.
* **Installing DuffOS**: no partition is made smaller, so beside another system
  there has to be free room (512 MiB at least). Nothing is installed beside
  BitLocker, on a disk with a table of the older kind (MBR) or a damaged one, unless
  the whole disk is erased; a disk that Windows uses together with others, and the
  medium the computer was started from, not at all. The partition for [swap](swap.md)
  cannot be left out or given another size, and a DuffOS that was installed without
  one gets none later. A volume cannot be turned from FAT32 into [DuffFS](file-system.md):
  whoever wants the other one installs anew. If it is started from a Command Prompt,
  it ends with that window. The other system is started from the list of the boot
  manager or from the firmware; DuffOS has no icon for it.
* **An encrypted disk**: only with DuffFS, only when DuffOS is installed, and with
  one password and one recovery key. An encrypted DuffOS cannot be repaired from the
  medium. The password cannot be typed with a keyboard by Bluetooth. The disk is
  open while the computer runs, also behind the lock. The power button does nothing
  while the password is asked for; the panel has *Shut down*. It is against whoever
  has the disk of a computer that is switched off, and against nobody else (see [An
  encrypted disk](encrypted-disk.md)).
* **Users**: sixteen at most. **They hide nothing from somebody who has the disk**,
  unless it is [encrypted](encrypted-disk.md). With FAT32 every other system reads
  all of it, and with DuffFS whoever has a program for it, for the format is written
  down for everybody. There are no groups: a file has an owner, all the others, and
  what an administrator may. The log is one for all, and says who signed in and
  when. One user is signed in at a time; there is no changing over to another one
  while the first one's programs stay. The number of attempts can be set back by
  whoever can write to the disk from elsewhere. A forgotten password can be changed
  by an administrator, and by nobody if that was the only one: neither Recovery nor
  the installation medium can do it, nor put a list of users right that cannot be
  read. The yes of an administrator holds as long as the program runs, also when he
  has left the computer meanwhile; and what somebody deletes with it goes to his own
  Recycle Bin. The desktop, Notepad, Archive and Pictures do not ask for an
  administrator, they only say that one is missing. There are eight pictures, and
  none of one's own. An image, a stick and a live system do not ask who somebody is;
  the [guide](installing.md#the-first-start) does that where DuffOS was installed.
* **Registry**: text, numbers, yes or no, and lists; no other kinds of
  values. The file of a branch is at most 256 KiB.
* **Two repositories, held together by a name and a number.** The system
  and its programs are built from two repositories. For a branch nothing
  but its name says which commits belong together: a change that needs
  both (a new system call and the program that uses it) has to be pushed
  to both, the programs first, or the CI builds a pair that never existed
  on any machine. For a version it is the commit written into
  `scripts/apps-commit.txt`, by hand: a number that was not raised makes
  a release with older programs than the ones `main` was tested with, and
  the CI of the tag says so in a notice and goes on.
* **Desktop**: twelve programs with a window at most, and 24 windows that they
  open besides, eight in one program. Of the programs of the system only the
  PDF Viewer opens a second one, for the licences. Questions are still painted
  inside the window they belong to, and while one waits for its answer the
  other windows of that program wait too. With a button for each window, those
  there is no room for have none, and Alt+Tab leads to them. A menu does not
  scroll. At 640x480 there is room for 25 rows of the Menu, over the taskbar too,
  and 15 of them are taken, 17 with users: whoever installs more than ten
  programs, or eight, does not see the last ones, *Shut down* first of all. There is
  one font, and one size of it is used on the screen. Of the look, the theme (light
  or dark), the accent and the colour of the desktop can be changed; there is no
  wallpaper. The icons on the desktop stand in the cells of a grid, and nowhere
  between two cells. A window takes a half or a quarter of the screen, and no
  other part; two windows beside each other do not change their size together.
  A window that is moved or resized shows its contents all the time, which
  costs more on a slow machine than an outline would. The clipboard holds one
  thing, text or the names of files, and is empty after a restart.
* **Language**: English and Italian, which every program of the system speaks.
  Before the desktop is there, and while the computer shuts down, what shows is
  the log, which is English; only the choices of a start are in the language
  that was chosen. So are the files in `/docs`, the names of the commands and
  what they give to a script. In safe mode a prompt that is started from the
  copy in the kernel has its Italian from the volume, and speaks English where
  that cannot be read. A program in Italian takes a quarter of a megabyte more
  memory than in English.
* **Notifications**: text, and one thing a click does; no buttons, and nothing
  that is heard. The list is empty after a restart. *Do not disturb* is for all
  programs or for none.
* **Dragging**: files and folders, with the left button. Text is not
  dragged, the right button drags nothing, and no shortcut is made by a
  drag. A folder does not open under a pointer that rests on it. Nothing
  is dragged out of the Recycle Bin, into a text field, into a question
  or into the panel that chooses a file. Of the programs that can be
  installed, none takes a drop yet. All of it was run with the mouse in
  QEMU only; see [TESTING.md](../testing/README.md).
* **File Explorer**: a long copy does not say how far it is, and its window does
  nothing else until it is over; Escape stops it, and so does closing the window.
  The same goes for counting what a large disk contains, for its properties; what a
  folder contains is counted to the end. And the desktop copies to the end what is
  let go on it. Searching looks at the folder that is shown, not at the ones inside
  it. A file of a kind no program is set for gets the list of the programs to choose
  from. There are no small pictures of the files in place of their icons. A disk can
  be opened, closed, checked and repaired there, and formatted in [Disks](sticks-and-disks.md#disks),
  which gives it a name then and not afterwards; one that DuffOS has encrypted is
  opened with its password, and one of another system not. That of the system is not
  checked while it runs, but at the next start if somebody asks for it.
* **Calculator**: no units and no currencies. A result has 34 digits at most,
  in groups only in the mode *Programmer*.
* **Player**: WAV, FLAC, MP3 and Ogg Vorbis, with 4,000 to 384,000 frames a
  second; no AAC, no WMA, no Opus. Its list is that of a folder, or what was
  dropped on it, and is forgotten when it closes; it has no sleep timer and no
  equalizer. If repeating is switched off in the last second or so of a song,
  what was read ahead is still played. An Ogg that says it is longer than it is
  goes on in silence until somebody chooses the next one. The keys for music do
  nothing while its panel for choosing a file is open.
* **Archive**: ZIP, tar and gzip, and of the ZIP archives those without a
  password whose files are stored or packed with Deflate. Another kind is named
  and not unpacked. A program that is ended by force while it packs leaves a
  file with the ending `.part`, and the copies of what was opened inside an
  archive stay in `/tmp`, or with users in `AppData/archive` of the home
  folder. *Extract all...* wants the path of a folder typed, which on a stick
  is `/Volumes/STICK/...`. An icon on the desktop has no *Extract here*.
* **Pictures**: it shows BMP, PNG, JPEG and GIF, and changes nothing in a file.
  A picture needs four bytes of memory for each of its pixels, and a program
  has a quarter of the memory of the computer: with 1 GB that is enough for a
  photograph of about 60 million pixels, and a larger one is read in a smaller size. A JPEG in passes
  takes two to three times as much for a moment, at every size, and may still be refused, as are a PNG or
  a BMP that is too large and a GIF that moves. *Copy*
  copies the file, not the picture.
* **PDF Viewer**: it shows documents and changes nothing in them: no forms, no
  notes of one's own, no signatures, no films, no sound, no scripts. What is
  drawn is the whole page and not the part in view, with 4096 pixels on a side
  at most, so a large plan is not sharp at 400 %. Colours made of the four inks
  of a printer are worked out with a plain formula, and are brighter than
  elsewhere. Chinese, Japanese and Korean text shows if the document brings its
  own table of letters, as most do today. Of a search the first 10,000 places
  are kept, and of a page the first 262,144 letters. A password with an í or an ß does not open a document from before PDF 2.0
  whose program has taken the wrong bytes for it (ReportLab does); one with other accents does. What was marked in
  text that is turned is shown in boxes that do not turn with it. A thread that
  ends over a page takes its memory with it: after more than twenty such pages,
  or with less than a quarter of the memory left, the document is closed with a
  sentence that says so. Where one was in a document is forgotten when it is
  closed. Nothing was measured of how fast it is.
* **Printing**: Notepad, the PDF Viewer and Pictures print, and no other program does. A
  printer on the network has to be given by its address: none there is found by
  itself. One on a USB cable has to know PCL, PostScript, PWG, URF, PDF or IPP:
  many cheap ones know only a language of their maker. Two of the same kind
  without a serial number are told apart by their ports. One cannot be given
  another name afterwards; it is removed and added again. A printer that wants
  encryption and has signed its certificate itself, as most have, is refused in
  words, and the same address without encryption is left. What a printer cannot
  say about itself (what it reads, if it only listens) the user has to know.
  There is no list of what is waiting: each document has its window, and what
  was not sent before the computer is switched off is not sent afterwards. A
  document goes as pictures, but for a PDF that is printed whole on a printer
  that reads it. In a file each page is a picture too, in which nothing can be
  searched or marked: about 0.8 MB for one of text, and up to 26 MB for one
  full of colours, since only what repeats itself is packed; a text of hundreds
  of pages may not fit on a small disk, and then nothing of it is kept. There
  are four sizes of paper. When the PDF Viewer prints a page of which something
  could not be shown, or one that it had to draw with fewer dots because there
  was too little memory for all of them (35 MB for A4), it does not say so. Two
  programs that print documents of the same name in the same moment can get in
  each other's way.
* **Recycle Bin**: it takes what the desktop and the File Explorer delete, not
  what `rm` or another program removes, and nothing from `/System` and `/Apps`
  and nothing from another disk. It is never emptied by itself and has no
  limit, so a volume can fill up with what was deleted; a volume that is full
  to the last piece cannot put anything into it. A thing that comes back goes
  to the place it was in, not to one that is chosen, and a folder comes back
  whole or not at all. Nothing in the bin can be looked at before it is brought
  back.
* **Notepad**: plain text in UTF-8, files of up to 1 MB. Long lines are not
  wrapped; the window scrolls sideways. A character the font does not have
  (Greek, Cyrillic, everything written in other than Latin letters) is shown as
  `?` and saved unchanged. The kind of line ends a file has is kept. There is
  no choice of font, neither on the screen nor on paper.
* **Storage**: three drivers, AHCI, NVMe and USB mass storage, each with one
  request at a time. No IDE or SCSI controllers, and none in RAID mode. Disks
  on SATA and NVMe are looked for once, when the system starts. A USB disk can
  come and go, but for the one the system runs from: if that is pulled out,
  every command that needs it says that the device is no longer connected, and
  putting it back does not help before a restart. A stick that was ejected
  comes back when it is pulled out and plugged in again. The sectors of a disk
  have 512, 1024, 2048 or 4096 bytes; one with others, such as 520, is named in
  the log and not used. A SATA disk that is slow to spin up may be missed,
  because a port without an established link counts as empty.
* **USB**: xHCI controllers only (not UHCI, OHCI or EHCI), at most eight of them.
  Hubs, five in a row at most; keyboards, mice, tablets, touch screens, touchpads,
  disks, headsets, loudspeakers and adapters for Bluetooth; every other device is
  named in the log and left to programs, of which Print uses printers and Camera
  cameras. Of a disk, the first logical unit only, by the bulk-only transport (not
  UAS). Nothing is ever put to sleep to save power.
* **Interrupts**: a device on the PCI bus interrupts by message, or by a line
  if it has no messages. Where the messages of one do not arrive it is looked at
  a hundred times a second, and its line is not tried. Without the tables of
  the firmware (in safe mode, with `acpi=off`) no line is known.
* **Disk errors** are reported and logged, and the port or the device is
  recovered, but nothing is retried and bad clusters are not marked in the
  FAT.
* **Damaged volumes**: a start repairs either file system, and says afterwards what
  it did, but not while it is at it: on a disk of 2 TiB with FAT32 it reads 3 GiB
  for that. What has lost its folder is in `/Recovered`, with names like
  `part-0001.bin` where nobody knows what it was. A volume whose root folder cannot
  be found by either copy of the file allocation table is refused, and there is no
  program that saves files from it. The contents of files have no sums on either:
  a picture with a damaged piece in the middle is noticed by whoever looks at it. The
  partition the firmware starts from is only put in order as after a power cut.
  Damage in the middle of a volume that is marked as clean shows only when something
  is read there, or when somebody has the volume checked.
* **File system**: DuffFS and FAT32 (not FAT12, FAT16, exFAT or NTFS). The
  volume of the system is the one with the partition name `DuffOS` in a GPT;
  the others are found in a GPT, in the four entries of an MBR (not in its
  extended partition), or on a disk without a table. A file can have any name
  when it is created here that the layout of the keyboard can type; the Latin
  letters of Europe are shown, and other characters as `?`. What does not work on
  DuffFS yet is in [its section](file-system.md); above all, no other system reads it. No
  volume can be made larger or smaller. Time
  stamps are what the clock showed, in local time (see **Time** below). A power
  cut can lose what was changed in the last seconds, on either file system (see
  "What a power cut costs" under [Drivers and
  services](../internals/drivers.md)), except for what was saved in Notepad, set
  in the registry, or asked for with `sync`; the volume itself stays consistent
  and is checked at the next boot. That is as true as what a disk says about
  its cache.
* **Live system (ISO image)**: the files are in memory, and what is written
  is lost at a restart or a power-off; there is no way to save it to the
  medium. The disk in memory has a fixed size of 52 MiB, of which some 10 MiB are
  free; on a computer with little memory less than that can be written. The machine needs 112 MiB of RAM to load it, and 128 for the File Explorer,
  the Command Prompt and the icons together; where the image does not fit, DuffOS starts
  without a file system and the log says how much memory is missing. A
  read error of the medium during the boot has the same result. Only the
  firmware reads the medium, so it must be one the firmware can start from.
* **Input**: seven layouts (US, US International, UK, Italian, German, French,
  Spanish), one at a time for all keyboards; System+Space changes between two. An
  accent goes onto the letters that the languages of Western Europe have, and there
  is no way to type by the number of a character. The middle button of a mouse and
  the button "forward" have no use, nor has a wheel that tilts. A touch screen has
  one finger: no gestures. Of the keys that many keyboards have besides, those for
  the volume, for music and for the brightness do something; the others, for a
  browser or the calculator, do nothing. The signs in the taskbar cannot be reached
  with the keyboard. Each USB keyboard has its own Caps Lock and Num Lock.
* **Touchpads**: those that follow Microsoft's description, on USB and on I2C. Two
  fingers that go to the side are understood, and no window knows a wheel for that;
  no zooming with two fingers, no gestures with three. One on I2C is asked 33 times
  a second as long as nobody touches it, 10 times on the battery after a minute, for
  in most laptops its interrupt ends at a chip DuffOS has no driver for: the first
  movement can come that much late. A pad that is taken off and put back, as the
  keyboard of some tablets is, comes back with the next start only.
* **Bluetooth**: keyboards and mice of the classic kind. No Low Energy, no sound, no
  files, no telephones; no adapter that needs a file of its maker, as most of those in
  notebooks do. One adapter is used, with seven connections and 32 paired devices at
  most. A device that is out of reach is noticed after about two seconds, in which a
  key that was held goes on repeating. Whether an adapter still answers is noticed
  only when something is wanted of it. The battery of a device is not shown.
* **Graphics**: the firmware's framebuffer, drawn by the CPU, in one of
  the sizes the firmware offers. No mode switch after boot (another size
  needs a restart), no acceleration, no scaling: text and icons have the
  same number of pixels on every screen, so they are small on a very fine
  one. (The key `system/display/scale` is there, and nothing follows it.)
  The desktop is meant for screens from 640x480 up. One screen. The desktop
  does not wait for the screen when it paints: of something that moves, the
  upper part can be a picture older or newer than the lower one for a moment. A
  program hands over the whole picture of its window for one letter that is
  new, and the system compares all of it to find that letter; how long this and
  the way to a real screen take was never measured.
* **Log**: the file on the disk ends when the volume is unmounted and begins
  only once it is mounted. There is none on a live system. The report of an
  error that stops the kernel is kept on a SATA or an NVMe disk and nowhere
  else, and not when it happens before the volume is mounted; a computer that
  stands still without such an error leaves nothing.
* **The start**: the [boot manager](starting.md) is only on a
  disk that DuffOS is installed on. As long as DuffOS has no key no new version
  can be taken at all, and nothing says where one could be fetched. One can go
  back to one version, the one before, and what the newer one
  has written into the registry stays; to one from before 0.7.0 not at all where
  the volume has DuffFS. From an image or a stick the choices of
  a start (see [Safe mode](safe-mode-and-recovery.md)) are shown by the kernel itself, so they
  cannot offer an earlier version of the system or another system, and a kernel
  that does not start shows none. [Recovery](safe-mode-and-recovery.md#recovery) is a program of the system
  on the disk: where neither version of it starts, the installation medium is what
  is left. A key that went down less than
  half a second before somebody looks can be missed; `reboot choices` needs
  none. What the [next start](starting.md#the-next-start) does cannot be said from a live
  medium, but for the settings of the computer. After a boot record had to be made
  anew the list of the systems stands for five seconds at every start, and nothing
  turns that off again.
* **Disks as such**: *Install DuffOS*, *Disks*, *Recovery* and *Programs and
  Updates* write to them, and no program that did not come with the system can. The
  sectors that no mounted volume has, the partition table and the boot files among
  them, can be claimed also on the disk the system runs from.
* **Disks** (the program): partitions keep their size, and nothing says how healthy a
  disk is. One with a table of the older kind (MBR) can only be begun anew as a
  whole. If the program is ended by force in the middle of its work, the volumes it
  has closed for that stay closed until somebody opens them.
* **Secure Boot**: nobody but the owner of a computer can sign DuffOS for it,
  and has to build it for that. Checked are the kernel and the boot manager,
  and nothing that is read after them: not the programs, not the registry, not
  the options of the start. There is no shim, so a key that a Linux has put
  into its own list does not help. DuffOS does not read which keys the firmware
  knows: of a new version that is signed with another key than the present one it
  can only say, before it takes it, that the computer may refuse it.
* **Settings**: a live system from the ISO image keeps its settings only until
  it is turned off, and always starts with the automatic size of the screen. On
  a screen of 640x480 the page *Network* is higher than the window, and scrolls.
* **Task Manager**: the memory of a program is the page frames of its address
  space; what the kernel keeps for it, the pixels of its window above all, is
  not counted. Of a program that runs twice the first one has the code in its
  number, and the second one only what it has for itself. The tasks of the
  system cannot be ended.
* **Memory**: [swap](swap.md) is a partition, which only an installation on a disk
  with room for it has; there is no file for it, and a stick, an image and a
  virtual machine from a release have none. When the kernel has too little left it
  ends a program without asking it, and what is not saved in it is lost (see
  [Memory layout](../internals/memory-layout.md)). Running out of memory is still a panic
  where a megabyte of small things is wanted at once in places that cannot
  wait; and the Menu with more than some 170 installed programs asks for larger
  pieces as if there were always enough. Under QEMU's firmware, at 1280x800,
  DuffOS needs 76 MiB of RAM for the icons of the desktop and two programs at
  work (a File Explorer and a Command Prompt), and 73 MiB for the icons and one
  program. That is 6 MiB more than 0.4 needed: the icons are drawn by a program
  now, and the kernel keeps the picture of the background as it keeps the
  picture of every window, which is 3.7 MiB at this size. (The one program ran
  with 72 MiB up to 0.5; the network made the kernel a third of a megabyte
  larger.) With 72 MiB the icons are there and a program that is opened gives
  up for want of memory. With 64 MiB the desktop comes up plain: a notice says
  that the icons cannot be shown, a program that is asked for gets the notice
  that there is not enough memory, and *Shut down* in the Menu works. With 53
  MiB or less the start ends with a line that says what is missing. In VMware
  it was run with 128 MB and 512 MB. (All these numbers are those of 0.6.0, and
  were not measured again on the computer they are from. The kernel is some four
  megabytes larger since, and the firmware of another QEMU takes another amount
  for itself. With QEMU 8.2.2 and the firmware of Ubuntu 24.04, and the kernel
  of the sixth wave, which is a little smaller than this one, measured once on
  26 December 2026, two programs work from 76 MiB on, one from 72, and the icons
  are there from 68; with four processors that is 78, 73 and 70. The desktop
  comes up plain from 59 MiB on, or 60. One thing is not true there any more:
  with 57 MiB or less there is no line that says what is missing, because the
  firmware has no room for the kernel and starts nothing. What DuffOS does when
  it has too little left is in the scenarios `m7-memory-*`, which give the
  kernel an amount of free memory and not the machine a size.) 128 MiB or more
  is recommended.
  Memory used by the firmware's boot services is not reclaimed.
* **Shell**: only programs run in the background, and no commands of the shell; there
  is no Ctrl+Z. The commands of a pipeline run one after the other, so a group
  without an end in front of a command (`(yes.app) | head -n 1`) runs until 16 MiB are
  full. A program that reads what is typed gets whole lines, and none of the keys by
  themselves, and at most eight programs run from one prompt. Of the language there are no lists, no `local` and no
  `getopts`. `zip` and `unzip` are the program Archive, and there is no command
  for tar and gzip alone: `/System/Apps/archive.app` takes them. `cp`, and `mv`
  to another volume, give a copy the time of now. A line that is typed is at
  most 512 characters long, a script a mebibyte, and what one command writes
  for the next 16 MiB; the shell stops with a sentence before it takes more
  than a quarter of the memory a program may have. While a command runs, at
  most 64 keys are kept. `cat file > file` empties the file, as in other
  shells.
* **Power**: the power button and the lid can shut the computer down or do
  nothing. DuffOS cannot put a computer to sleep or switch only the screen off,
  not even when nobody is there for hours, and it does not slow a processor down
  to save the battery. The brightness goes only where the tables of the firmware
  have a program for it (`_BCM`), and one level at a press, also on a screen
  with a hundred of them. Whoever calls the shutdown off at 3 % of the battery
  is not asked again before 1 %. A sensor that always says that it is too hot
  switches the computer off at every start, until `acpi=off` leaves the tables
  out. Whoever presses the button while a method of the firmware runs waits for
  that, ten seconds at most, and for that long nobody looks at the battery
  either. The button is not listened to on a computer without the registers for
  it, as some tablets are (*hardware-reduced*). After a panic the machine has to
  be switched off by hand, unless a new version of the system was being tried.
* **The programs of the firmware**: they are kept from the memory of the kernel
  and from the disks, and one that does not end is given up. What they do with
  the rest of the board, which is what they are for, nobody can check. An event
  that comes too often, or whose method never ends, is not listened to again
  until the next start, and what depended on it is lost with it: with some
  mistakes in the tables of a laptop that is its lid.
* **Sound**: Intel HD Audio, and USB audio 1.0 and 2.0; to be heard and not
  recorded, two channels at 48,000 frames a second. It goes to one place at a
  time. Of a laptop with a second pair of loudspeakers for the low tones only
  the first is heard, and a codec that needs a word of its maker before it
  plays stays silent. Of the devices on USB those that want the computer to
  find out how fast they are from what they record get what the bus gives, and
  click now and then; one that has met a bus without room stays with the
  smaller form of sound until it is plugged in again. Nothing goes to a screen
  over its cable or to a digital output. There is no volume for each program in
  the taskbar; Player has one of its own. Notifications
  make no sound yet (see [Sound](sound.md)).
* **Time**: one place for the whole computer, out of 54 lines with one or several
  towns; whoever lives elsewhere takes one with the same time, and there is no
  search in the list. The rules for summer time are part of the system: when a
  country changes its own, only a new version of DuffOS knows. A distance from
  universal time that was typed (`+01:00`), and *Automatic*, know no summer time.
  *Automatic* is what an image has: without a network, files get the date and time
  that the clock of the computer shows, and with one the zone is what lies between
  that clock and the time of the server, to the quarter of an hour, at the
  moment the server answers; a clock of the computer that is wrong by more
  than seven minutes therefore shifts the zone instead of being corrected. With a
  place, a virtual machine that takes the time of the computer around it at every
  start, and has no network, is an hour off after a change of summer time; for such
  a machine *Automatic* is right. A file on FAT32 has its time as the clock showed
  it, so in the hour that comes twice in autumn a later file can seem older.
* **Network**: Ethernet over one adapter, of Intel's or of Realtek's; no
  Wi-Fi, no adapter of another maker, none on the USB. Most of the adapters
  there is a driver for were never run (see [Real
  hardware](real-hardware.md)). No proxy, no browser, no shared
  folders. One address of IPv4, and those of IPv6 that a router announces: none by DHCPv6 and none by hand, and with IPv6 alone the
  clock is not set from the network. No routes beside the gateway. Names are asked anew every time
  (nothing remembers an answer), from two name servers at most. A program
  has eight sockets at most and all programs twenty-four; a listening socket
  takes one connection at a time, and the next machine can connect when the
  program listens again. A datagram carries 1472 bytes at most, over IPv6
  1232, and a segment there 1220, because "packet too big" is not listened to. An adapter
  whose interrupts do not arrive is polled a hundred times a second, which adds
  up to ten milliseconds to every answer. With 64 buffers in each direction an
  adapter of 2.5 Gb/s is far below what its cable could do. `ping` cannot be
  asked for another size or interval. `arp` says when a machine last announced
  itself on the cable (ARP), not when it last sent anything.
* **HTTPS**: TLS 1.3 and 1.2, as a client. Most of the cryptography was never
  audited. A certificate that was taken back is not noticed,
  and those with Ed25519 or P-521 are refused. The clock has to be right to
  the day. Nothing keeps a connection for the next time, and a program with a
  window stands still for the moment in which two agree on a key.
* **Random numbers**: a computer without a generator in its processor or its
  firmware has them only once enough was collected, which on a quiet machine
  can take a moment after the first start, and one on which time runs
  perfectly evenly (which only an emulator does) has none for programs.
* **Backup**: what it writes is as readable as the disk it goes to, and a program that may use all files of the user
  can change his backups too, as it can his files. What comes back
  has the time of now as that of its last change. The older states of one file are
  not listed together: the backups are opened one after the other, and the File
  Explorer has no way there. Nothing goes to another computer on the network. The
  first backup of thousands of small files is slow, on FAT32 above all, where each
  piece is a file. The backups of all users are made only when an administrator
  starts one. One that has begun by itself is cut off when the computer is shut
  down, and the next one goes on from there. The disk with the backups has to be
  there: none is kept for later on the computer.
* **Camera**: cameras on the USB that follow the rules for video there (UVC) and
  send YUY2, NV12 or MJPEG; none that sends H.264 alone, and none on another bus, as
  a few notebooks have. One program at a time has a camera. It takes pictures and
  no films, records nothing that is said, and does not change what the camera does
  with light and colours. Colours are read by the older one of the two rules there
  are for them, so with a camera that uses the newer one they are slightly off. A
  computer that is too slow for the pictures loses some of them. What a program does
  with a picture that it was allowed to have nobody can see.
* **Never run on physical hardware.**
