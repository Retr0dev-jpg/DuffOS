# Testing DuffOS

There are two layers of automated tests, a check of the built images by
another system, and one short manual checklist. The CI runs everything
but the checklist (section 4).

## 1. Host tests

Everything that does not touch hardware lives in ordinary Rust crates and is
tested on the build machine:

```
cargo test
```

4556 tests. (Who adds up what `cargo test` prints
finds 40 more: a test of `duffos-secrets` runs those below `src/` of its crate
and of `duffos-crypt` once more, with the code that runs in DuffOS.) The
programs themselves have nothing the build machine could run; the tool of their
folder, the library that draws PDF, the C library and the alarms of Clock have 264 tests of their own
(`cargo test` in `DuffOS Apps`).

69 more are named as ignored. Thirteen are examples in the documentation of
the SDK, which are written to be read and not run. The other 56 are run by
hand after a change in what they look at. Most take from half a minute to
thirteen minutes each; four of `duffos-tls` talk to OpenSSL, which has to be
installed; two of `duffos-setup` write disk images into a folder for somebody
to look at with other tools; and one of `duffos-audio` prints a table:

```
cargo test --release -p duffos-tls -- --ignored    # the same for aml, archive, audio, backup, bluetooth,
                                                   # calc, fetch, fs, gfx, guard, hid, kcore, media,
                                                   # picture, print, setup and shell
```

Those of `duffos-fs` are about DuffFS and take longest: its power cuts up to
48 minutes, its random damage about ten, and the largest volume there can be
more than half a gibibyte of memory. The one of `duffos-shell` compares
100,000 calls with the programs of GNU, which have to be installed.

| Crate | What its tests cover |
|-------|----------------------|
| `duffos-kcore` | ACPI table parsing (including damaged tables), ATA identify data, keyboard scan codes, mouse packets, PCI class names, the heap allocator (against a model, with random operations), the log ring buffer, the arithmetic of a disk that is kept in pieces; the size a screen names in its EDID (also damaged, cut-off and interlaced ones) and which of the sizes on offer is taken; the settings text read and written, with lines that say nothing; for USB: requests and descriptors (including damaged and cut-off ones), the registers, rings and structures of an xHCI controller, the reports of keyboards and mice and the repeating of held keys, the SCSI commands and the wrappers of the bulk-only transport; the rules of a drag from one window to another: nothing happens while nothing is carried, and one drag at a time; the pointer over a window and off it again; an answer that counts only while the pointer is over its window; the button let go with an answer and without; the window the drag began in, which is given the drop whatever it said; Ctrl pressed and let go on the way; Escape; the window it began in closing, and the window under the pointer closing; who may read what was let go; and the taskbar: a button that brings its window after the pointer has rested on it, a pointer that only passes, a button of several windows that shows them and a picture that brings one, a window that closes meanwhile, and the button let go on the taskbar; for the network adapters of the e1000 family: the models by their numbers, the link as the status register tells it, the address in its registers and in the EEPROM, the two ways an EEPROM is read, and the descriptors of both rings; for those of the igb family and for Realtek's the same, no model in two tables, and only those marked as tried that somebody has run; the steps of the Realtek driver against a made-up chip in 19 versions, whatever state it was left in, with no wait that has no end; an event of the USB controller and a descriptor of the network adapter that are written while the driver looks at them, read whole all the same; and a wait with an end, over when its time has passed and not before, also with a counter that is a little behind or starts again from zero, or with a computer that stood still meanwhile; which vector a device gets, by message or on a line it shares, and when a line that nobody claims is given up; what the programs in the tables of the firmware may get at, for every kind of memory, port and configuration (`acpi_reach.rs`); the capabilities of a PCI device, also a damaged list of them, and what is put into it to have it interrupt; the order of locks: two that are taken from both sides, and a circle over several; whose turn it is to show the lines of the log, and that nobody is kept busy with the lines of others; a reader of the log that goes on where it was, or was overtaken; which registers for vectors a processor has, how they are saved, and an emulator that says it has a way and does not let it be switched on; the commands, queues and answers of an NVMe disk; what a disk calls itself, made fit to be shown; hubs: what they say about themselves and their ports, and what is done about each change, with a port that never gets ready and one that reports a change for ever; what a device with several parts says, whole, wrong and cut off, and the way to a device behind hubs; which processors the tables name, and which are empty places; who holds a mutex, who waits and who is next, also with six threads at once; how far the counters of two processors are apart; how many ticks of the clock were lost; when the log goes to the disk, and how much of it; the places of a window, by the pointer and by the keys, and the keys the system key belongs to; what each kind of processor needs because it guesses, which way into the kernel that means, and what the log says about it; the scheduler (`sched/`): who runs next and on which of several processors, for tasks of five levels; who is woken and goes before the one that runs; a mutex whose holder is lent the level of whoever waits, over several of them; a turn for whoever has waited too long; and small worlds of 8 to 40 tasks in which everything happens by the throw of dice, with a look after every step whether a wake-up is lost, a level that was lent is left over, somebody stands in line for too long or a processor does nothing while somebody waits; the seven layouts of the keyboard: every character of ASCII can be typed on each, each character with a picture in the font, accents that wait for their letter, Caps Lock and AltGr, and that a keyboard on PS/2 and one on USB follow the one in use; the transfers of xHCI cut into pieces of up to 1 MiB, the packets of a stream on their way, one that comes too late and one that fails among them; the registers of the real-time clock in all their kinds, a date that is written and read back, and a clock that keeps nothing; the events of ACPI: which there are, one that is seen while the last one is still dealt with, and when one comes too often or its method never ends; the embedded controller of a laptop, against one that is made up: one that is slow, that answers now and then, that never does; how sure a measurement of the clock is; frames of memory that come in pairs; and, for the threads of programs, every order in which they begin, end, are waited for and let go of, and who has the last word about how the program ends; 63 stacks at their places, and whose is full; who waits at which address and is woken; how many rows the pictures of the windows need, for all numbers up to 36 on five sizes of the screen; free addresses for the large pieces of the memory of the kernel, by chance against a model, with a piece that comes back before its end and one that finds no place; when a program has to go because there is no more memory, and which; the keys that are for the whole computer and not for a program, one that never says that it was let go among them; memory that goes to the disk (`swap.rs`): what of a program may go, which pages were not used for a round, how many it keeps in any case, when it begins, how long somebody waits for memory that others give back, what went together and comes back together, and the places on the disk, handed out against a simple list by the throw of dice; the I2C controllers of laptops and the touchpads and keyboards behind them (`designware.rs`, `i2c_hid.rs`), both played: queues of every depth, somebody who comes too late, a bus that is held, a device that sleeps, refuses, lies about its lengths or babbles, and a finger that moves the pointer, from the wire to the last step |
| `duffos-audio` | (for sound in the kernel and in the SDK) what is heard of a program that writes little at a time, stops, goes on, throws away what waits, ends or is always a little too slow, and that nothing of it clicks, also with whatever a program can do by the throw of dice; how far a device is that goes around in its buffer, looked at late, by a wrong clock and on a computer that stands still again and again, and one that says what cannot be; where a sound goes when something is plugged in; the sum of up to 32 streams against the one in floating point, levels that change without a click, every sample in five kinds of numbers, how far each pair of rates is from the exact result, tones; the tables in the source, which are made again with a sine and a logarithm; the way of a sound through a codec of Intel HD Audio, on dumps of codecs (`tests/dumps`): a small model of a codec does what it is told, and is asked what is heard where, and how loud. Six of the dumps are those of QEMU, taken from its program file. Seven are made up, and say so in their first line; none is that of a real codec. Then 21,000 of these dumps with wrong bits in them, and codecs made up by chance; a device that is chosen, and found again by the name that was kept of it; what a USB device says of its sound, that of QEMU and three made-up ones, by either version of the specification, damaged and in circles too, and its volumes in decibels; packets cut for a device that goes by the bus and for one with a clock of its own, an hour long, with whatever it says about its speed, and that what was in them is what was to be heard |
| `duffos-media` | (for Player) WAV, FLAC, MP3 and Ogg Vorbis are heard as `ffmpeg` hears them, with jumps, in 40 files of each sort that are made anew in every run (1000 with `--ignored`); files and streams made by chance with everything the formats allow; what a file says about its title and its length; damaged files: cut off at every length, with wrong bytes, with checksums that are right again; frames of noise: nothing ends the program, and nothing goes on without an end |
| `duffos-player` | what Player does behind its window, with songs whose numbers say which they are, and a sound that writes down what it hears: one song after the other without a frame too many or too few, another place at once, a file with another rate, one that breaks off and one that goes on for ages; the list from its beginning to its end and round again, one song again and again, what cannot be played passed over, once and not for ever, the same file twice, another list while a song is heard; and that what was called off is no mistake |
| `duffos-guard` | the panel in which the system asks and what waits for it: one question after the other, a lock before all of them, an answer that is taken once and judged, a shutdown in the middle, who has gone meanwhile, and that a wait after wrong passwords goes on when the question comes back; and what the kernel asks for users: the verdict about 83 paths for seven programs, with accounts, without and with nobody signed in; other spellings of a protected file on a real FAT32 volume (short names, `..`, upper and lower case); 6000 paths by chance against the rules that held before there were users; the list of users cut and damaged at every byte; users who come and go, with the power cut after every step and every sector; the panel that asks, in every size and both palettes, by keys and by mouse, with events by chance: nothing is answered that was not asked. `DUFFOS_PICTURES=<folder> cargo test -p duffos-guard --test panel` writes every question as a picture; what a program may do in the name of an administrator, and until when; what a program may do that did not come with the system: each call, each zone of the disk, with each of the words, with a yes, a no and nothing said; no spelling of a path that gets past a zone; the files that somebody points at (`grants`), what lies beside them, and that all of it ends with the program; whose what is in a home folder is; and whose the folders of Backup are on any disk, by their names |
| `duffos-aml` | the programs that a firmware brings in its ACPI tables: every kind of statement and value, what Windows forgives and therefore every table relies on, the questions about devices, the way of an interrupt line, a battery and a lid; the tables of QEMU and those of a laptop that was made up (`tests/acpi`), damaged at every byte: an answer or an error, soon, and never a loop without an end; and 733 questions with the answers of ACPICA, the interpreter other systems use (`tests/oracle.rs`). What the kernel keeps the tables from is with `duffos-kcore`; and when a battery is believed, warned about and the end: two readings that agree, one that says that it is not being emptied without the plug, one that gives nothing of use |
| `duffos-permits` | what a program may do, as it is kept: the words that a program asks with, each read as it was written, and a word nobody knows, which gives nothing; what is new in a version; that a program gets what it asks for and was given and no more, that of two answers the no holds, and that nobody does more by way of another program; an answer found again for the very same program and for no other, one of an administrator for everybody, one that is over when the file is another one, and how many are kept (64); no name of a program that keeps an answer out of the registry; and what the page of Settings and the Installer say and change: what holds, one switch and nothing beside it, what is new agreed to by installing |
| `duffos-power` | what the kernel says of the batteries, the plug, the temperatures and the brightness, as the bytes that cross the border and back, whatever they are; the words for it that the taskbar, Settings and the prompt share: how full, how long, how much of what it held when it was new; and how long a battery lasts, which is not said in the first minute after a change |
| `duffos-hid` | (for the drivers of USB, I2C and Bluetooth, and for the devices of the USB lab) what a keyboard, a mouse, a tablet, a pen, a touch screen and a touchpad say about their reports, and what is made of the reports: keys that go down and up again, in a list or with a bit for each, the largest numbers a list can hold, buttons and movements of every width, fingers that come and go, a hand that rests on the screen; every descriptor cut off at every length, 100,000 damaged ones and 100,000 devices that make no sense, each with reports by chance: nothing stays pressed when everything is let go, and nothing is read outside of a report; the keys for the brightness and for the volume; what fingers on a touchpad mean: every speed, a tap, a drag, two fingers that scroll in each direction, two and three that tap, the pad pressed at its corners, a hand that rests on it, a thumb that stays while a finger works, reports that are lost, late or twice, numbers that change, counts that lie and a clock that goes over its end; pads that make no sense, with reports by chance: what goes down goes up once; reports as the published documents print them (`standard.rs`), and whether a device sends what it has described (`promise.rs`) |
| `duffos-fs` | GPT parsing, FAT32 name handling, the FAT cache; the driver against an independent implementation (`fatfs`) and an independent consistency checker: random operations (renaming and moving among them), a full volume, power loss after every single write, also of a rename, a disk request failing at every single point, 4000 damaged volumes; the same with sectors of 512 to 4096 bytes; a power cut at every moment of a long session (`tests/cut/`), against a model of what must be there: on a disk that does what it is told in that order, and on one that carries its writes out in any order until it is told to empty its cache, where the volume then says that it was being changed. Two of these tests are about the tests: a flush that is forgotten and a write that comes too late, both made on purpose, have to be noticed. When a volume is written out and marked as clean, and when it is nearly full; partition tables written, with the bytes `sgdisk` writes, on disks that are divided already, that have grown, and cut off half way; FAT32 file systems made in many sizes (`tests/format.rs`), used by both implementations, and cut off half way; the old partition tables (MBR); the marks by which volumes of other systems are known; which sectors of a disk belong to somebody; volumes and partition tables of which a first copy is damaged (`tests/cut/rescue.rs`): eighteen kinds of damage and thousands of volumes damaged at random, all of which come back as they were; the power cut at every moment of the repair, a disk that fails meanwhile, on which nothing is written; and those that have to be refused; every reason the file system can give, marked for its translation; the layer between the units of 512 bytes the system counts in and a disk with larger sectors: requests of every length at every place, a piece of a sector that is changed and leaves the rest alone, tables that were made for the other size; the report of a panic: the file made in one piece, written past the file system, read at the next start, the last two kept; whole or not at all with the power cut at every moment, and nothing written where a sector does not say that it belongs to it. **DuffFS** (`src/duff/tests*`, `tests/duff*`): the examples of its description, whose numbers come from a program that is not the driver; random operations beside a model, with every single request failing once, full volumes, 12,000 files in a folder; the power cut after every write and every flush of a session, with what was not flushed kept, lost or in part, on the same volume again and again; each rule of the journal left out on purpose, which a test has to notice; damage of every kind of block and of all pairs of them, blocks that two files have, circles, names that are there twice, at random too: a repair makes a volume of it that a second reader finds in order, and everything that was not hit is there unchanged; a repair that is cut off comes to the same end the second time; a check without a repair writes not one byte. The second reader is a crate of its own (`tests/duff_reader`), made from [docs/DUFFFS.md](docs/DUFFFS.md) by somebody who had not seen the driver. It looks at every volume of these tests and of its own (`tests/duff_second`): long sessions, what a power cut leaves, and 10,000 damaged volumes, about which the two have to say the same. A thing with another name, which neither disk may lose, and which takes the place of another one whole; and memory that is not there, which is an error and no end; what is on a disk whatever its table is, or without one, with partitions that lie over each other or behind its end and a volume that says it is larger than any disk; the names the volumes get, of which no two are the same and none leads out of its folder; and every request for memory that a disk decides about refused in turn (`tests/duff_refused.rs`), for 27 operations, for mounting, formatting and repairing: what had no memory has not happened, and the volume is in order; which volume a path is on; and that a check says how far it is, on FAT32 as on DuffFS. **The repair of FAT32** (`src/fat32/survey.rs`, `repair.rs`, `tests/cut/repair.rs`): from one chain that leads nowhere to volumes that are damaged by chance and to repairs that are cut off by chance; the FAT and a folder damaged at every place; the power cut at every write; a disk that cannot be read, to which nothing is written; and `fsck.vfat`, where it is installed, asked about one in ten of what came out. **Whose a file is** (`src/access.rs`): the rights of an owner and of everybody else, a home folder that is his whatever its number is, the files of users who are gone, what is made new and what is copied; on DuffFS every question for every kind of file and user, and a closed file that nobody reads by taking it elsewhere. And the first sector of a partition for memory of programs (`src/swap.rs`): one that is damaged, too short or not to be read is left alone |
| `duffos-duff-reader` | the second reader of DuffFS (`crates/fs/tests/duff_reader`), by itself: the examples of the description, every kind of block refused that is not in order, and owners and rights as the driver has written them |
| `duffos-shell` | the language: `tests/language.txt`, 322 scripts with what they write and the number they end with, held against `dash` where that is installed; 40,000 random texts; things that stand 10,000 deep in one another, and the stack of a program as the limit; loops without an end, ended after so many looks at the keyboard; 31 scripts that want all the memory, held against what is really in use; a disk that is full. The commands for files and text: `tests/tools.txt`, 517 scripts, held against the programs of GNU where they are installed; calls thrown with dice, whose files afterwards have to be those of GNU too; a copy that runs out of room or is stopped at every write, which leaves the old file whole; files of 6 MB with 8 MiB for the program, which the commands either get along with or refuse, and never fail in the middle of; the script of the scenario `a9-shell-commands`. The table of the commands (no name twice, each found by its name and by no other), the line editor, the scroll-back buffer with its selection and with a window that changes its size, every command on a real FAT32 volume in memory, odd input; the five commands of the network that the prompt has itself against a made-up network (`tests/network.rs`): every state the network can be in, `ipconfig` with an address from DHCP and by hand, renewing and giving back, `ping` with its count, its sums, Ctrl+C and a network that goes away under it, `nslookup`, `arp`, `netstat`; and all of it in Italian, with the file of the language as it is in the repository (`tests/italian.rs`): the same commands in the list of `help`, no line of it wider than the smallest window, a mistake of every kind, the answers that are a yes, and what a script reads, which stays as it was. The command `power`, on computers with a battery, with two, and with none; the commands that open, close, check and list volumes, and those that move things from one to the other; taking a program off that another one needs; what `reboot` asks of the next start, each word of it, and that nothing is restarted where that is refused; `rights`: what it shows of a file, of a folder and of everything in it, also of a user who is gone and without accounts; what it changes for the owner and for the others, and a new owner; a word that is none, a user and a file that are not there, after which the others are done all the same; and what is said on a volume that has no rights |
| `duffos-bootui` | the list of the choices of a start on a console made of letters: what the keys do, the first of which ends the countdown; the thirty seconds; 80 columns, where the explanations stand below the list, and more; English and Italian, with every language that has such a file built in; F8 among other keys, also when it comes late; the rows and the sentences that the boot manager has besides |
| `duffos-text` | the document behind Notepad and every text field: typing, deleting, the caret by characters, words, lines and pages, selecting, cutting and pasting, undo and redo, finding, tabs, both kinds of line ends; letters and the accents behind them as one sign, and the table of them held against itself |
| `duffos-explorer` | on a real FAT32 volume in memory: what a window shows of a folder, the three orders, searching, the selection and the way back while folders change or vanish; sizes, dates and kinds in words; names that can and cannot be used, names for new things and for copies; copying, moving and removing whole folders, a folder that cannot go into itself, a copy that is called off half way and taken away again; several things chosen at once, as the list and the desktop both do it: one alone, one more or one less, a run from the last one, the mark moved without choosing, all and none, what stays chosen when the things change, and the words for it; the words for several things: how they are named in a question, what was deleted, copied and pasted, with one, two and many; the Recycle Bin as a place with a name of its own, the name of a thing that comes back beside a namesake, and the words about the bin; what is said of a shortcut that was put on the desktop, under its own name or under another, and of one that could not be made; what letting go of given paths over a given folder would do, a move, a copy or nothing, held against what pasting makes of the same paths, and the words for what was let go; which files are archives, the name of the folder an archive is unpacked into, and the name of a new one; the next file of a kind in a folder, for Pictures; moving and copying between two volumes, cut off, called off and with the second one full, where everything is still in its place; what is dragged to another volume, without a key, with Ctrl and with Shift; a list that brings its own order, as that of the disks does; and where the cards of the disks stand (`src/cards.rs`): in two groups with their headings, in one column where there is little room, which one is under a point, how the arrow keys reach every one of them, and how far they are scrolled; and what Properties says about who may do what with a file, and what a change there writes (`src/rights.rs`) |
| `duffos-archive` | 23 archives that other programs have made (`tests/samples`), three of which mean harm, cut at every place and with every bit turned round: an error or the right bytes; trees of files packed by `zip`, `tar`, `jar` and Python and unpacked here, and the other way round; names that lead elsewhere, lengths that lie, an archive that would unpack to far more than it says; whatever the names are, every file lands in the folder on a FAT32 volume and none on another. What the program Archive does with one on a volume (`src/volume`, `tests/volume.rs`): unpacking all of it or some, with each answer to a name that is taken; making one and adding to one; no room, a disk that is gone, *Cancel* at every step: the archive that was there is whole, and nothing half done is left; names of 255 characters, `/System` under its short name |
| `duffos-picture` | 77 small pictures of every kind the four formats have (`tests/samples`), compared pixel by pixel; each cut at every place and with 2000 wrong bits; pictures by chance against Pillow, ImageMagick and ffmpeg; that reading takes no more memory and stack than it promises, and a computer that has less and less of it; a size that lies; reading in pieces, for a window that wants to be looked after meanwhile; when each picture of a GIF is to be seen, and that making them leaves half of a processor free; and a picture written as PNG, of every small size, read again here and by other programs (`tests/written.rs`, `tests/programs.rs`) |
| `duffos-calc` | each operation to the last of its fifty digits against Python, angles against `bc`, whole terms by chance against Python, also in the four bases of whole numbers; the same 319 terms with their results in a file (`tests/results.txt`) for a computer without the two; any text at all, which gives a result or an error; and what each key of the Calculator does, in every mode, with the memory, the terms before and what one mode takes over from another (`src/pad`) |
| `duffos-desk` | what the desktop is made of: the text of a shortcut read, written and read back, with lines that end either way and words of a later version passed over, and every text that is none refused with what is wrong with it; the cells of the grid for the sizes of screen there are, a point to its cell and back, the first and the nearest free cell, a step with an arrow key; where several icons that are dragged or stepped together come to stand, the ones that are in the way and the edge of the screen included; which icon keeps which cell: places kept, a place whose icon is gone, a smaller screen that forgets none, more icons than cells, never two icons in one cell; the seven icons of a new desktop; on a real FAT32 volume in memory, a shortcut put into a folder under its name or, where that is taken, under the next free one, the shortcuts of a folder read with the texts that are none passed over, the shortcuts to one program taken out of a folder and the others left, and which of the seven a desktop lacks, by where its shortcuts lead and not by their names, with those put back and the folder made if it is gone; the Recycle Bin, on such a volume too: a record written and read back, and every text that is none; what never goes to the bin, and nothing from another volume; a file and a folder put in, two things of one name, a number that is not given twice; a thing brought back to where it was, to a folder that is gone, and beside a namesake; removed for good; the bin emptied, and emptied half; the three rules of tidying; a delete, a bringing back and a removing cut off after every single write, each leaving the thing in one place, listed or gone; two programs that delete at one moment; a bin that is tidied under a delete; a volume without room; notifications: which are on the screen and for how long, which one makes room, what a problem does that nobody has answered, how many are missed, the last fifty, five at once from one program and no more |
| `duffos-net` | addresses read as people write them and written back, masks and networks, the names of computers, an address by hand that has to make sense with its mask and its gateway; dates: every day of four centuries to seconds and back, dates there are not, zones in writing and the zone a clock stands for; the SNTP packet: the question, an answer read, the count that begins again in 2036, and what is no answer; HTTP as far as `curl` goes: addresses taken apart, the request, the head of an answer also in pieces, a body with a length, until the connection closes and in chunks, and chunks that cannot be read; amounts, spans of time and counts in words; how the network stands as the numbers that cross the border, and the line of the sign on the taskbar, also for an adapter for Wi-Fi; summer time (`tests/summer.rs`): the 54 lines of places, each found by any of its towns, and all 616 changes from December 2026 to the end of 2040 against what the time zone database says (`tests/changes.txt`), second by second around each; the nights in which an hour is missing or comes twice; and what the clock of the computer stands for when nobody puts it forward, when another system does, and when the network says what time it is |
| `duffos-fetch` | fetching from the web against a made-up network: a thing that comes whole however it is cut up; a server that sends on to another address, in a ring, and from an encrypted one to one that is not; an answer that is cut anywhere, damaged, without an end or longer than allowed; a server that is given up when it falls silent; a file that has its name only when it is whole, one that is gone on with, one that has changed on the server or in the folder since; a connection to a slow machine, which gets everything in its order, or is told that nobody waits any more (for printers); the command `curl` with every word it knows |
| `duffos-tls` | connections between the client of DuffOS and a server with the cryptography of others (`rustls-rustcrypto`), in memory: every cipher, every curve and every kind of key in TLS 1.3 and 1.2; a line that is cut anywhere, noise on it, a message without an end; 20 kinds of certificates (`tests/certificates`, made by `make.sh` there), each good one believed and each bad one refused in words that say what is wrong; a server that has signed for itself, believed once it was added, and for nobody but itself; a clock that cannot be right; what the ready-made piece between the two projects lets through and ours does not; that a connection fits into the stack of a program. By hand, against OpenSSL: every cipher, curve and key, old versions refused, new keys on the way; and what is said when the library is missing. All of them go over the table of functions that the library `tls` has for the programs |
| `duffos-random` | the cipher against the published values of ChaCha20 (RFC 8439); no answer and no key that comes twice; when enough was collected and what each source is worth, a generator that says the same again among them; the moments of events, which tell nothing if they repeat or follow a pattern; numbers below a limit, each as likely as the others |
| `duffos-lang` | the files of a language read line by line, where a wrong line costs only itself; a text found among many; values in the places the translation gives them, and one that is not read as a text; one word with two meanings; dates, days and numbers as English and as Italian writes them; the texts a source marks, found with their lines, and what only looks like a mark; what a new language has to fill in; which files a language is read from; a text looked up in a file that is built in |
| `duffos-abi` | the numbers of the system calls and the error codes, each with its own number and words; the layout of every structure that crosses the border between a program and the kernel, and each of them as bytes; the promise that a program goes on running (`tests/frozen.rs`): everything the contract holds against the text file of each version, `tests/contract-<version>.txt`, which is never edited; no number with two meanings; nothing defined that is in no table; and, read in the source of the kernel, every released call answered in the file of its group |
| `duffos-boot` | what decides about a start: the way a firmware describes the disk it started from, for SATA, NVMe and USB, behind hubs too, and descriptions that are damaged; which of several volumes is the root, for every way they can be told apart or not; the options, in both places they can stand; Secure Boot; the list of systems of the firmware, which of its variables a program may use and what it may write into them; what of the memory of a firmware is code and what is data, by the tables it hands over, also by those that fit nowhere; and, for the boot manager: the record of the last starts, which version is started next and when somebody is asked, when a start counts as good, what it does with a disk that cannot be written and a kernel that is gone, and the life of an installed system on a real EFI partition: updated, broken in turn, with the power cut at every moment (`tests/life.rs`); what a person can want of a start, read without a heap from the options and from the file, whatever program has written it; the disk a start came from found among the disks, also on larger sectors and on a stick that has the image of a CD; an update entered into the record and called off, the room it needs, what of it goes when; a version that no older one can follow, because it has the volume; which version has failed, kept until another one is tried; and a boot manager that is renewed, and the copy that every firmware falls back to, which waits for it; the signature of a program of the firmware, whose it is, and a certificate, damaged at every place; the settings a start has to know, in the file and in the registry; an update beside what is there, on a partition with little room, its boot manager with it or, if the firmware would refuse that, without; and what a system asks of its next start (`src/next.rs`): who would do it and who cannot, with a reason for each; the file for it, blank without a wish, damaged, and with words nobody knows; the one bit of the firmware's variable that is ours, and that no other is changed; a wish that cannot be taken out of the record, which is not done, and one beside a new version, which it goes before; going back to the version before, for good and there and back again, a version on trial that is left by hand, one without its kernel, and one that has failed; a record that the running system makes anew; and whether the firmware may refuse a new version, by whom it is signed and by whom the one that runs is (`doubt.rs`) |
| `duffos-exe` | a well-formed executable; every way a header or a part can be wrong (parts that overlap, lie outside the memory of a program, are writable and executable at once); a file cut at every length; the note that makes a file a DuffOS program, laid out the way the loader reads it, and read by parts without loading the file; programs of every version of the contract the system keeps, and one of a later version told as that, whatever it is made of; the programs of 0.6.0 in `tests/frozen`; where a program goes, its stack and its memory, never over each other and never across what one table of pages reaches; the addresses in its data put right, and every list of them refused that would have something written outside; which parts are the same in every run of a program, and that two files count as the same only if every byte is; what makes a file a library, with its table where nobody can write |
| `duffos-print` | (for the programs that print, and for the one that sends to a printer) a text laid out on pages: nothing of it is lost, a long line goes on below, a page that is drawn in strips is the one that is drawn whole, and the name above leaves room for the number; a page in each of the languages of printers (PWG, URF, PostScript, PCL) and as PDF, read back dot by dot, by the tests themselves and by CUPS, poppler, PDFium, pypdf and ImageMagick; the messages for a printer on the network, with those printed in RFC 8010; printers that forget, that count from nothing, that name things their way; damaged answers at every length and every place; the address of a printer as people type it; and sending to one, against a printer that is played: one without paper, one that is busy, one that hangs up, one that answers before it has everything, copies and both sides for one that cannot do them, the back of a sheet turned, and a document that is given up, of which no job is left; a printer behind a USB cable: the ways into it, what it says of itself, one that is slow, has no paper, never answers or always complains, one whose document is cut off and has to be forgotten, and IPP over the cable, on one line and on two |
| `duffos-gfx` | what a window and its program tell each other: every event to the six numbers that cross the border and back, the items of a menu to bytes and back, and what is cut short or stands for nothing refused; the pictures: every one has a name and shows something at every size; a drawing read from its description, and one that is none refused with the place of the trouble; the grid of characters of a window; events, keys, icons, menus and pointers with the numbers they had in 0.6.0 (`tests/frozen.rs`); the two themes: the light one with the 29 colours there always were, whatever is written on something with the contrast it needs to be read, in both themes and with each accent, and everything that is drawn following the palette and coming back (`tests/palette.rs`); the characters that are built in, those drawn by hand, a font file read, asked for once, and refused where it is not whole; the parts windows are built from: buttons, the handle of a scroll bar, a ring to choose one of several things by, a field, and one that shows a dot for each character, out of which nothing can be copied and whose letters are wiped; what waits in a window (`inbox.rs`): what a full queue loses and what it never does, the room for the values that threads put there, Ctrl+C, and the order over several windows; a picture made larger and smaller, held against one that is worked out slowly, and how it lies in its part of a window; a slider, by the mouse, by the keys, for much and for nothing; what of the screen has to be painted anew (`damage.rs`): parts that never lie over each other and of which nothing is lost, what of a window nothing covers, and what is new in a picture beside the one before, row by row; the letters that are kept (`glyphs.rs`), wiped where nobody is to find them; and desks of windows, menus and shadows put together by chance (`tests/scene.rs`), painted from the back to the front and in the way the desktop does it, in three orders of the colours: 19,200 pictures, 960,000 with `--ignored`, and no pixel different |
| `duffos-registry` | keys brought into one form; values of every kind written and read back; the text of a branch read and written back, with lines that say nothing counted and passed over, damaged texts, and a text that says whether it was written to its end; who may write where; changes counted for those who wait; the search the firmware uses, with the text coming in pieces and cut at every place; the settings of the system, the look, the language, the places of windows, the notifications, the processors, the mouse, the layouts of the keyboard, what the power button and the lid do and how loud everything is among them, read from their keys, group by group: each key by its name, what a value does, the value written back, and what the log says about a wrong one; the programs of the system and the ones a key adds; the kinds of files, with and without what the registry says about them; what each user has for himself, and that it goes before what the computer says; the printers, of which half a one is none; the settings of the network: what holds when nothing is set, every key read, an address by hand that needs nothing but itself, what cannot be used named, and what is written read back; how many processors are to be used, found in the text of the file before there is a disk; whether disks that are plugged in are opened; whether memory goes to the disk; when the next look for new versions is due; several values that are stored together or not at all; and what Recovery leaves when it puts the settings back (`src/reset.rs`): the programs that are installed, and what somebody needs to go on; and what the first start still has to ask, written down and read back (`first_start.rs`) |
| `duffos-uvc` | (for the program *Camera*, and for the camera of the lab) what a camera says about itself, usual ones and ones that make no sense, at every length and with every bit changed; the sizes and the kinds of pictures it offers, those that cannot be left out and those nobody reads named; what the two agree on, also when the camera settles for something else; pictures put together from packets that are lost, come twice, are cut anywhere or carry a mistake, over both kinds of endpoints: a whole picture or none; and every colour of YUY2 and NV12 against the formula |
| `duffos-pack` | SHA-256 against the published examples and in pieces of every length; a package built and read back; every way a package can be wrong (a sum, a name that leads out of the folder, a head that is cut, a description that disagrees with the program, a program made for a newer DuffOS); installing, updating, uninstalling and undoing on a volume and a registry in memory, with the installation cut off after every single step and the undoing cut off as well; the room a package needs; packing a program from its file and its folder `files`; the option that has the compiler leave the place of the sources out of a program; that a program was linked to go anywhere; the list of the sums of the boot files; the programs, libraries, texts and fonts of a version that change places with those of another, there and back, on a volume in memory, with every single step that fails, and a folder of which nobody can say whose it is, which stays; signatures, with the examples of the standard and with keys that would vouch for anything; a bit changed, cut off, something behind the end, one made for something else, several makers; what a file with a key may say and be called; what a package needs, with rings, too old ones and who is told; an update of the system in one file: who may make one, a later version only, a byte changed anywhere, the power gone at every step, a volume that is full at any moment, a disk that gives back something else, one that is stopped by the user until the version has its name; one program at a time that installs; and what a download has left behind |
| `duffos-sdk` | the parts of the SDK that are not system calls: the arguments of a program taken apart, a listing of the registry and of a folder read from the bytes the kernel hands over, the note `program!` builds; what is carried with the mouse as the bytes that cross the border and back, the numbers of the four answers to a drop, a label cut at a whole character, and the six pixels a pointer goes before a thing goes with it; what a processor can do, by its own answers and by what the system has switched on; the functions for memory that a program with floating-point numbers brings itself, held against others; a notification as the bytes that cross the border; how far a sound is, and the list of what plays; the locks, the conditions, the values that are made once and the channels between threads, on the threads of the build machine; and what people see of a volume: which ones, in which order, on which disk, and why one cannot be opened; and what is closed, one after the other, before its disk is taken out; what a program asks for, as it stands in its note; that only the system's own program gets pages to a printer; and the sentences about a catalogue that is not there |
| `duffos-secrets` | (the passwords of the users, and what opens an encrypted disk) the examples of the standards for Argon2id and XChaCha20-Poly1305; a key area that another program has made by the description of it; every bit of such an area turned round, its writing cut off 5000 times, each time with a copy left that opens the disk; every wrong sign and every swap of neighbours in a recovery key; that the memory a password was worked through is empty afterwards. The computer that builds has instructions for ciphers and its tests use them, so these are run a second time with the forms the kernel gets, and compiled for the kernel and for programs (`tests/targets.rs`); the secret key of a maker in its file, held against what another program makes by the description of it |
| `duffos-setup` | (for *Install DuffOS* and for the build tool) installing, on disks that are divided the way Windows, Linux and an earlier DuffOS divide them, with sectors of 512 and 4096 bytes: what is seen of a disk, what would be done in words, and that exactly that is done and nothing else is written; the power cut, or the disk failing, after every single write: the other systems start as before, and DuffOS is there as a whole or not at all; replacing an older version and putting back boot files that are gone; tables with something odd about them, which are left alone; the ways there are for each disk, and the sentence for each there is not; the choices, their limits, and the picture of the disk before and after; versions whose programs change places on real volumes of both file systems, with the power cut at every write, on a disk that writes in any order, and on a volume that is full; the same with signed boot files on a computer with Secure Boot; an update brought onto a volume of either file system, with the power gone at every write and room for just that; a volume with DuffFS or with FAT32 on the new disk, as it is chosen, names and folders that the new one cannot hold found before anything is erased, very many small files on the smallest disk there may be; the partition for swap; a volume that is damaged, put in order first, and what was lost by that said (`repairs.rs`); a medium with a newer version, which goes beside the older one (`newer.rs`); and the start alone put right, as Recovery does it (`mend.rs`), with the power cut at every write, beside Windows too, with sectors that the disk does not give out any more, and with signed files; and whose files, settings and accounts go along to the new disk (`people.rs`): those of the one who installs, those of everybody, nothing at all, and what the guide of the first start asks after each; and a volume that is encrypted, alone on the disk and beside another system, also with the power cut while it is made: neither a name nor a text of it can be found on the disk |
| `duffos-disks` | (for the program *Disks*) what is seen of a disk, the same for the bar and for the table, and what is not ours known before the disk was read; a partition formatted, deleted and made, a new table, an image written and one made, with everything else on the disk compared afterwards; the power cut at every write, after which only that is gone which was agreed to, and the same can be begun once more; a disk that fails or has changed meanwhile, a stick that is smaller than it says, half an image; what cannot be done, and the sentence for it; and no volume that is ever taken for that of the system |
| `xtask` | where each program goes on the volume, the note of a program of the system held against the system's list, a package made for a path that ends with `.duff`; the scenario parser, with every option and step there once and described at the top of its file; a volume in a file made, filled, read, checked and repaired, with both file systems; what QEMU wrote down of all that a disk was told, and the volume at every cut of it, with a flush that was left out on purpose, which has to be noticed; a disk that is set up the way an installation does it; `{n}`, `{n:<name>}` and `{more}` in the texts that are looked for; listening to what a machine has played (`sound.rs`): a tone where it is, one that is a little too high, two at once, noise, a gap, one side alone, silence; looking for a text in the memory of a machine, also in the keys that typed it; a PDF file that DuffOS has printed, said page by page; the machine of a scenario as QEMU is told, with its processors, its disks and its network; what a scenario needs of QEMU; every scenario of the repository read and divided into six parts, each in one part and those of `option keep-image` with the one before them; `--part` and `--jobs` as they are written, the number of machines for a number of processors, their folders, the name of a kernel for a set of features, the lines of a scenario kept until it ends, and the scenarios a chosen one brings along; the source of the kernel read for assembly that lets the compiler move accesses to memory across it (`tests/barriers.rs`); the font files, with every character of the font, and what is drawn from one of them; every text of the system and of the programs with its translation in each language there is, and every character of a translation in the font; the released programs in `tests/frozen` against their sums; the disk image layout, the correction of the folders `fatfs` writes, every structure of the ISO image that a firmware or another system reads, the texts of the release packages; the users that `option users` puts on a volume; the network of the scenarios (`lab.rs`): its steps read, frames taken apart at their lengths, the name server and the web server by their answers, and a guest made of `smoltcp` on a clock of its own that gets an address, has its lease renewed, loses it and gives it back, asks for names, the time and files, is connected to, and gets no answer at all from a lab that is mute; the options and steps a file of `script/` offers, held against its description; when a machine rests; a wait that found an old text; a disk divided as Windows divides it; and, in the source of the kernel, that it waits at each of the places where a program has named an address and a processor could guess on, and that its careful way into the kernel goes nowhere by a register or by memory; a disk with sectors of 4096 bytes and one that was made for the other size; the devices of the USB lab (`usblab/`), whose keyboard and touchpad are read with `duffos-hid` as the system reads them, and each lie there once and described; the encrypted server of the lab, which a guest talks to; the ACPI tables of the tests, whole and with an answer to every question; the keys of a layout that a text is typed with; and the languages, each with a layout there is; the copy of the Command Prompt for the kernel, which has lost the names of its functions and nothing else; signing the boot files, held against `sbsign`, and the forms a key and a certificate come in; making a key, which is refused inside of a repository, and signing with it; a disk that refuses the first requests only; a volume that is damaged on purpose, on either file system, in a way the check has to find; a catalogue made of a folder of packages; the web server of the lab that stops in the middle, never ends or gives back a wrong byte; the camera of the lab, understood by the crate that the program uses, with each of its faults, and counted by a second reader of its pictures; a file put together from the pieces of a backup by `gzip`; and that two readers agree about a volume with DuffFS |

The crates that were written ahead are all in use now: one for swap and encrypted
disks, one for *Programs and Updates*, one for *Backup*, and one for Bluetooth:

| Crate | What its tests cover |
|-------|----------------------|
| `duffos-crypt` | the examples of IEEE 1619, what OpenSSL and another implementation make of the same data; every request of every length at every place beside a plain disk; pages from many places that are written in one go; a power cut, which leaves what it leaves of a plain disk; the wrong key; and a whole volume with its key area, of which neither a name nor a text can be found in the image |
| `duffos-catalogue` | the list of programs read, and every line that is wrong named; only what its maker has signed is believed, by the same signatures as those of the packages; what a program needs, in the right order or not at all, also in a ring and with two that want different versions; an older list that hides nothing; and 200,000 damaged lists, each refused or in order |
| `duffos-backup` | everything comes back as it was, on FAT32 and in memory; the next backup reads and writes only what is new; the same contents are there once; a backup cut off at every write, again and again, with the finished ones whole; files that change, shrink or go while they are read; damaged pieces and lists, which cost the files that need them and no others; a list that somebody made up leads nowhere; what of the settings goes in and that nothing secret does; which backups are kept and which go, after days, weeks and months; when the next one is due, which folders may be chosen, and what makes room on a disk that is full |
| `duffos-bluetooth` | an adapter and devices that are played: starting the adapter, searching, pairing in each of the ways there are, a number typed on a keyboard, a device that comes back by itself, two at once; who is not let in: without a key, with one that has changed, with one that everybody knows, without encryption; everything broken off at every step, answers that come too late or twice, devices that garble what they say. The conversations that the published specification prints stand in there byte by byte, and what is said was compared with it chapter by chapter; that is not the same as an adapter that understands it |

Those that ask another program what is right (Python, `bc`, `unzip`,
ImageMagick and so on) pass over the ones the computer does not have. For
the answers of ACPICA nobody needs it: they are in the repository, and
`cargo xtask acpi-tables` makes the tables and the answers anew when a table
or a question has changed (with `--check` it only says what would differ).

**The keys of the tests are everybody's.** `tests/keys` has the secret key of a
maker of packages and updates, `test-maker.key`, and `tests/secure-boot` two
pairs of a key and a certificate for the firmware, `test` and `another`. They
lie open in the repository, so a signature made with them says nothing. The
kernel and the programs of a build with test features believe the first one, so
that something signed can be tried at all; an ordinary build knows none of
them, which `an_ordinary_build_knows_the_maker_of_duffos_and_nobody_else`,
`an_ordinary_build_takes_no_update_of_anybody_else` and the scenarios `s5-signed-ordinary`,
`i4-update-ordinary` and `i5-catalogue-ordinary` hold. What an ordinary build is to believe is in the
README, under "Keys of whoever publishes DuffOS". `tests/keys/lies` has three
files with keys that say what they may not.

## 2. Scenarios in QEMU

A scenario boots the real disk image or the real ISO image in QEMU without
a window, types and moves the mouse through QEMU's monitor, and checks the
serial log, the screen (screenshots) and, after the machine is off, the
contents of the disk image.

```
cargo xtask test            # all scenarios; how long that takes is said below
cargo xtask test m6         # those whose name contains "m6"
cargo xtask test m4-reboot m8-iso                   # several parts of names
cargo xtask test --jobs 1   # one machine at a time, well over an hour for all
cargo xtask test --smp 4    # every machine with four processors, unless its scenario says how many
cargo xtask test --patience 3                       # wait three times as long, on a computer that is busy
cargo xtask test --disk-bus nvme m4                 # the disk on another bus: sata, nvme, usb, usb2
cargo xtask test --disk-bus nvme --sector-size 4096 m4   # on a disk with sectors of 4096 bytes
cargo xtask test --file-system fat32 m4             # the volume of the system is FAT32, and not DuffFS
cargo xtask test --cpu Haswell m4                   # another processor: this one takes the careful way into the kernel
cargo xtask test --part 2/8 # every eighth scenario, from the second: what a job of the CI runs
cargo xtask script tests/scenarios/m4-shell.txt     # a single one, with its steps shown
```

Serial logs are kept in `build/logs/<scenario>.log`, screenshots in
`build/shots/`. A scenario that is chosen brings the one before it along if
it goes on with its disks (`cargo xtask test m4-power-loss-3` runs all
three). The options and steps a scenario can use are described at the top
of the files in `xtask/src/script/`, one file for each area:

| File | What it has |
|------|-------------|
| `options.rs` | the processor, the memory, the clock of the machine, the features of the kernel, what the scenario needs of QEMU |
| `firmware.rs` | what the firmware remembers from the scenario before; Secure Boot, and who has signed the boot files; the options of a start, and the settings it finds beside them |
| `disk.rs` | what the machine starts from, its disks and their file system, a partition for swap, files and users put on the volume beforehand, other systems, disks that somebody brings along, an installed DuffOS, sectors that cannot be read or written, volumes that are damaged; looking at the disks after the machine is off, and at every moment in which its power could have gone |
| `foreign.rs` | having the programs of another system look at the disks |
| `packages.rs` | packages that somebody has signed, or that need others, and an update of the system in one file, made for the scenario |
| `archives.rs` | looking at an archive on the volume with `unzip`, `tar` or `gzip` |
| `backups.rs` | putting files of a backup together with `gzip` and `sha256sum`, comparing them with those they were made from, and looking for what must not be in any |
| `input.rs` | the USB ports, with hubs; the keyboard, the mouse, plugging in and pulling out, once or a hundred times |
| `usb_lab.rs` | a USB device that the runner plays, a printer, a headset and a camera among them, what somebody does with it, and what it has printed or played |
| `network.rs` | the network adapter and its cable; the lab, with its printers |
| `sound.rs` | what the machine plays on, and listening to what it has played |
| `memory.rs` | looking for a text in the memory of the machine |
| `expect.rs` | waiting for a text, for the colour of a point of the screen or until the machine has nothing to do; looking for a text, in the log or in the answer of a command to QEMU's monitor; comparing two numbers; screenshots; the end of the machine |

A new option or step is a function in the file of its area, a line in its
table `AREA`, and its description at the top; a test of `xtask` asks for
the description.

**Several machines at once.** `cargo xtask test` runs a quarter as many
machines at once as the computer has processors, at most six; `--jobs` says
another number. First it builds, one thing after the other, the programs and a
kernel for each set of features the chosen scenarios ask for, and keeps each
kernel as `build/kernels/<features>.efi` with its link map beside it. Nothing
is built while machines run, so Cargo never runs twice at once. Then whichever
machine is free takes the next scenario in the order of the names. Each machine
has a folder of its own, `build/machines/<number>/`, with its disk image, its
ISO image, the variables of its firmware and its serial log; when only one
machine runs, that folder is `build/` itself, as before, so that what a
scenario left on `build/duffos.img` can be looked at afterwards (section 3).
The 90 scenarios that go on with the disks of the one before them (`option
keep-image`: most of the `-2` ones, `m4-power-loss-3` and `i1-panic-7` among
them) run right after it, on the same machine. With several machines the lines
of a scenario are printed together when it has ended, the lab's among them;
with one, as they come. Each machine talks to its QEMU over a connection on a
port the system chooses, and so does its lab.

Six at once is what this computer (24 processors) was measured with. The
same machine, started 1, 4, 6, 8 and 12 times at once, reached its desktop
in 2.5, 2.7, 3.0, 3.0 and 3.6 seconds. In the runs of the 144 scenarios of
that time with six at once (with the computer in ECO mode), the median
scenario took 1.1 to 1.2 times as long as with one machine: most of a
scenario is waiting for the runner's own pace, which six machines do not
slow down. The short ones that compute most, the starts from the ISO image
among them, took up to three times as long, and passed. (On a machine with
four processors, under Linux and without an accelerator, the 246 of the second
wave of phase 7 with two at once took 52 minutes, and 67 with `--smp 4`, while
the machine did other work as well. A scenario that computes much can come
close to the time it may take then.)

Scenarios build the kernel with test-only features. They are never part of
a normal build:

| Feature | What it adds |
|---------|--------------|
| `test-mirror` | copies to the serial port what the desktop and the programs do: which window is in front, where a window is after it was moved or resized, every menu with its items and what was chosen, every question a window asks and the answer, every notification, what the Command Prompt prints, what a File Explorer shows, where the caret of a Notepad is, what goes to the clipboard, what the Installer found in a package and who has signed it. It also knows the maker of the tests (`tests/keys`), whom no other build does. The programs are built once, without features: a test kernel tells a program at its start that it is one, and answers a call (`TEST_LINE`) that every other kernel refuses. It also measures how quickly windows react (`desktop\| timing: ...`). And it watches the order in which the locks of the kernel are taken: two that are taken in one order here and in the other there stop it, although it may take a year until two processors hang on them; at the shutdown it says how many there were. When a volume is marked as clean it says that, too (`fs\| / is marked as clean`) |
| `crash-test` | the shell command `crash`. The prompt is a program and can do none of this itself: it asks the kernel (`TEST_KERNEL`), which only this build does. `crash` brings the kernel down in several ways, makes the shutdown code skip its first methods, makes a Command Prompt stop answering (`crash stall`), makes it do what a program may not do or give up (`crash program`, `crash program panic`), takes a lock of the kernel twice or two in both orders (`crash lock`, `crash mutex`, `crash lock order`), panics in the middle of a line of the log (`crash log`), has the kernel use the registers for vectors in the middle of a call (`crash registers`), writes the kernel's test program to a file (`crash test-program <path>`), counts page frames around fifty runs of a program (`crash programs`), and has all processors get in each other's way for some time, halting and starting them again meanwhile (`crash stress <seconds> <restarts>`). For the report of a panic: `crash disk` panics in the middle of a request to the disk, `crash writing` while another task writes a file, and `crash report damaged` and `crash report misplaced` spoil what the kernel has noted about the place for it. `crash keys` has the desktop say how long it took from a key, a click and a movement of the mouse to the screen since the last time, and what it has painted (`desktop\| painted: 11 pictures, 6112 pixels drawn in 6807 us, 7456 pixels to the screen in 501 us`, also in `dmesg`); `crash shares` and `crash shares work` say how the processors were shared out among the programs for three seconds, in which the prompt sleeps or computes. `crash firmware` lists what the firmware can start; `crash firmware next <number>` has the next start take another entry, `install`, `remove` and `wrong` make one (of DuffOS, or under another name), take it away and ask for what no program may have; `spoil`, `hang`, `write` and `run` make the firmware crash or stand still, write to its code, and run it where it must not run. `crash scheduler` panics while a processor has the scheduler to itself: another one than the one that panics, if there are several. Besides, such a kernel takes no more of the free memory than `option free-memory` says (below, "Little memory"). |
| `small-screen` | uses at most 640x480 pixels of the screen |
| `force-x2apic` | switches the local APIC to x2APIC mode before setting it up, as some firmware does and that of QEMU and VMware does not |
| `force-msi-x` | has the network adapter 82574L interrupt by the messages of its table (MSI-X), which its driver leaves alone otherwise |
| `lose-messages` | sends the interrupts of PCI devices, by message or by a line, to a processor that does not exist, which is what it looks like if a chipset or a firmware keeps them from arriving, or names the wrong line |
| `no-messages` | has every device interrupt by its line, as if none had messages |
| `force-pch` | takes the 82574L of QEMU for the adapter in a chipset with an I219, which no emulator has, to run what the driver does for those alone |
| `force-i210` | takes the 82576 of QEMU for an I210, for the same reason |
| `fixed-places` | loads every program at the address that all of them had up to 0.6, for the scenarios that say at which address something is |
| `next-version`, `fails-at-start` | make an update: the first says that it is `<version>.1`, and the boot manager is built with it as well; the second does not get to the desktop, in the way that `fails=` in `\DUFFOS\OPTIONS.TXT` names (`die`, `stall`, `early`, `panic`, `hang`, `hang-early`), gets there and stands still (`hang-late` its desktop, `hang-system` the kernel's own task), or gets there and cannot write it down (`note`). Such a version comes onto the disk with `option boot-files update`, with its programs, beside the one the scenario starts from, or in one file with `option update-file`, for the program that takes it |
| `sleeping-adapter` | sends the network adapter to sleep (D3) before its driver gets it, as a firmware or a system that ran before may leave it |
| `stream-test` | plays numbered packets to a USB loudspeaker and asks a USB network adapter for frames, to run the streams of the USB driver before there is a driver for either |
| `stand-in-guards` | takes the processor for one that offers IBRS, IBPB, STIBP and `verw`, which no processor of QEMU does without KVM, and another register for the one that IBRS and STIBP are in: so it can be seen that it is right on every way into the kernel and out of it |
| `test-unlock` | opens an encrypted disk with the password that stands in `\DUFFOS\OPTIONS.TXT` (`unlock=`, `unlock-key=`), for the scenarios that are about what comes after the question. No build that is given out has it |
| `played-i2c` | plays an I2C controller and what hangs behind it, a touchpad or a keyboard, since no emulator has either; the tables, the search, the driver and all that comes after it are the real ones. How the hand is moved stands at the top of `kernel/src/drivers/i2c/played.rs` |
| `sleeping-controllers` | plays that the firmware has left the controllers for disks, USB, sound and the network asleep, and the bridges: in that state nothing but the configuration space answers, and after it everything is forgotten. No controller of QEMU does that by itself |
| `messages-stop` | loses the interrupts of every PCI device after its first hundred |
| `check-painting` | the desktop paints every picture of the screen once more, all of it and from the back to the front, and compares it with the one that it has painted with as little work as it needs: a pixel that differs ends in the panic `the picture is wrong at x,y`. `d8-painting-twice` carries it. It is worth a run over other scenarios after a change in how the desktop paints; each picture costs twice as much then |
| `ask-alone` | asks for the password of a disk before the desktop starts, as an encrypted disk does, on one that is not encrypted; the right one is always the same (`kernel/src/gui/desktop/guard/trial.rs`) |
| `start-windows` | opens a File Explorer and a Command Prompt at the start, as the system did by itself up to 0.4. The scenarios that were written against those two windows carry it, and so do most of the new ones, which need a prompt to type into (723 of the 869); the scenarios of phase 5 (`p5-*`) do not, and start with no window, as the system of a user does. In such a build the Desktop is started after the two, as program 9 |

The command `crash` has more words for what programs could do to the kernel
and to the disks (the heads of `prompt/src/crash.rs` and `disks.rs` in
`DuffOS Apps` have all of them):

| Command | What it does |
|---------|--------------|
| `crash disks` | lists the disks, and says which one the system was started from and which has its volume |
| `crash disks refused <disk>` | asks for everything that is not given, and says how many of the refusals were right. Nothing is written |
| `crash disks write <disk> <first> <sectors>` | claims these sectors, fills them and reads them again. **What was there is gone** |
| `crash disks hold ...`, `crash disks busy ...` | claims them and keeps them; claims them and writes without an end, until the program or the disk is gone |
| `crash disks exchanged <disk> <folder>` | reads the disk until it is gone, and again by the same number when another one is there: a program that had the first does not get the second in its place |
| `crash programs <n> <path> [argument]` | starts a program so many times, one run after the other, and says what memory is free before and after. One run may take a minute and a half; a program that has not ended by then is ended |
| `crash memory back` | writes a file of 8 MiB in one go and reads it again, for which the kernel needs a piece of memory as large, and says what of it has not come back |
| `crash memory end` | the kernel takes one megabyte after the other and keeps them, until the system has ended a program to have enough again |
| `crash memory refuse <per mille> [<first>]` | from now on, or from the request after the next `first` on, so many of a thousand requests that the kernel makes for memory find none, while the system goes on; `0` ends that. Says how many it were |
| `crash memory most <ms>` | the kernel takes the largest piece that anybody could have of its memory, as for the file of a large program, and gives it back after that time |
| `crash memory short <pages> <ms>` | the kernel takes so much at once that so many pages are missing from what it has to have left |
| `crash memory trial <rounds>` | does in each round what a user and programs do, and says how much of it was done and how much was refused, which is no mistake while requests are. A program that does not end within ten minutes is one |
| `crash free` | nothing at all: says how many page frames are free and how much of its heap the kernel uses, for a scenario that does something else between two of these |
| `crash update <version>` | has the next start try a version that lies in `/System/Versions`, as the program that takes one from a file does. `option boot-files version` puts one there |
| `crash picture`, `crash menu` | hands the system pictures for the window that lie where the program has no memory, and one whose memory a second thread takes away; asks for a menu on no screen |
| `crash event` | waits for a key nearly for ever, with a limit so large that it once stopped the kernel |
| `crash event <n> [<times>] [in <seconds>]` | is something else: the firmware reports its event `n`, so many times one after the other, at once or after so many seconds |
| `crash way places` | has a program read a dozen parts of the kernel, one after the other, and says what the processor found there: a page that is not for programs, or none |
| `crash way nmis <seconds> <programs>` | has so many programs keep numbers in all their registers, while one processor sends the others interrupts that nothing can mask, so that they come between any two instructions of the way into the kernel and out of it. In such a build they come back; the kernel stops if one finds the wrong page tables. With one processor it sends none, and the monitor of QEMU can (`k-way-one`) |
| `crash way nowhere` | the way out of the kernel leads where the processor refuses to go: a panic, with a whole report |
| `crash guard <question>`, `crash guard in <seconds> <question>` | has the system ask one of the eleven questions of its panel (`sign in`, `lock`, `allow`, `allow others`, `permission`, `change password`, `new password`, `disk password`, `disk`, `recovery key`, `damaged`), at once or after a while, in which the prompt goes on |
| `crash detached <path> [<argument>]...` | starts a program and lets go of it at once |
| `crash users` | the users there are |
| `crash users create <standard \| administrator> <name>` | makes one, as Settings does. Without users the first is an administrator, and gets the files that are there. The panel asks for the new password, and with users before that for one of an administrator |
| `crash users password <number>`, `rename <number> <name>`, `picture <number> <picture>`, `allow <number> <standard \| administrator>` | changes one |
| `crash users remove <number> <keep \| delete>` | removes one, and keeps the files or deletes them |
| `crash users lock`, `crash users sign out` | what System+L and the Menu do |
| `crash users cut <changes>`, `crash users hold <changes> <seconds>` | when one of these has changed the disk so many times, the computer restarts as if the power had failed, or nothing goes on for so long: what others do in the middle of it can be tried then |
| `crash usb` | the interfaces of USB devices that a program can take, and who has them |
| `crash usb echo <device> <bytes>`, `bell`, `refused`, `many`, `hold`, `wait <device> [<milliseconds>]`, `send <device> <bytes> <milliseconds>`, `threads`, `again <device> <times>` | uses one as a program does that drives a device itself: the device `echo` of the USB lab (the head of `prompt/src/usb.rs` says what each does) |
| `crash usb hold <device> <interface>` | takes this interface of any device and keeps it until the prompt ends, for what another program says then |
| `crash usb memory` | notes what memory is free, and says the next time whether it is less: for devices that are plugged in and pulled out many times |
| `crash volumes` | lists every part of every disk, with all that the system says of it and the name its volume has, or would get |
| `crash volumes refused <name>`, `crash volumes <n> <name>` | asks for everything about volumes that nobody gets, and says how many of the refusals were right; opens this volume so many times, writes to it and closes it again, and says what memory has not come back |
| `crash acpi <name>`, `crash acpi on <name>`, `crash acpi off <name>` | has the kernel write to its log what a device of the tables of the firmware uses (lines, addresses, supplies), or switch it on or off; `00:1f.2` is a PCI device. `crash acpi-off` is something else: it takes the ways to switch the computer off away from the kernel |

`faults.app` has 55 modes; without a word it lists them. The new ones ask for
what threads, windows and disks do not give: `threads`, `taken-away`,
`reads-on`, `leave`, `vector-threads`, `edges`, `long-data`, `windows`,
`windows-leave`, `many-windows` and `disks`. `edges` goes by the list of the
calls in the contract, so it tries every call that comes later by itself.
`places` starts itself twelve times and compares where it is each time. Four
came after them: `registers`, which keeps numbers in all registers but those of
`vector` while it calls the system, also for so many seconds (`registers
<seconds>`); `sound`, which asks for sounds that cannot be; `windows-flicker`,
which opens a window and closes it again all the time; and `windows-behind`,
which wants a menu and the front when it has lost the keyboard, and says what
it learns. `read-kernel <address>` reads at a place that somebody else knows.
`hold` takes all the memory it gets and uses it in two threads, one of which
has the kernel write there, until the system ends it to have memory again
(`hold <n>` keeps that many KiB and does nothing with them); `memory-kept`
takes all of it, to the last page, and keeps it; `usb` asks for devices on the
USB, and for what a program does with one that is not of the system. `reach
<file>` is no mode of its own: it tries seventeen ways to a file or a folder that
is not for this program, from looking at it and writing behind its end to
putting a file of its own in its place, opening it to all and starting it, and says
which of them
the system has not refused. `volumes` looks for a way to the files of the
system over the names of another volume. `shared` runs together with copies of
itself, which come and go in every way while they have its code; `shared-full`
starts them while there is no memory left but for a page, two, and so on;
`libraries` and `libraries-full` do both with the library `tls`; and `library
older <file>` writes one whose table is of an older version, for whoever wants
to put it in the place of the right one. `pattern <MiB> <n>` fills so much memory
with numbers and looks so many times whether they are all still there, for swap.

What programs may do has words of its own. `permissions` does something with each
permission it asks for, and more, and says what came of it; `reads-again <file>`
goes on reading a file and says when it may and when it may not. `hand-on` and
`take` put files on the clipboard for a program that may do more with them, and
read some that nobody has pasted. `choosers` asks for panels that cannot be, and
`choose-busy` for one in front of a window where something happens all the time;
`choose open|save|folder` lets the user choose, and says what the program may do
with that. `given <file>...` says the same of the files that are named behind it,
and of what lies beside them, and `makes <folder>` of a folder it makes.
`prompt <words>`, `with <program> <words>...`, `together <file> <program>...` and
`too-early <file> <program>` start other programs, to see what those get. What is
named behind a program the user has pointed at, and that is a permission: a `=` in
front of a path (`reach =<file>`) has the program know it and nothing else. The
samples are not asked about, so a scenario that wants the question makes a file of
its own of one, which is a byte longer.

`beep.app` shows what the system does
with a program that is wrong about its sound; the head of `beep/src/main.rs`
has all of its words.

In a build with `crash-test` the Desktop has one key more: F12, pressed
while the keyboard is with the desktop, makes it write where no program
has memory. `p5-desktop-fault` uses it.

What the scenarios cover (`tests/scenarios/`). The first part of a name
says where a scenario belongs. Up to 0.6 that was the phase it came with:
`m2` to `m9` for the milestones of the first one, `p2` to `p6` for the
others. Since phase 7 it is an area of the plan (`PLAN-PHASE-7.md`), some
with the number of the area behind the letter:

| Letter | Area |
|--------|------|
| `i` | installing, starting, updating (1): `i2-install` is the program that installs; the guide of the first start is `i7-first-start`; printing (3) is under `i3-print` and `i3-printer` |
| `s` | disks and files (2) |
| `b` | buses, input, devices (3), cameras, touchpads and Bluetooth among them |
| `k` | the kernel (4), and its guards against processors that guess (5) |
| `u` | security (5); the panel of the system that asks for passwords, the users, and the question for the password of an encrypted disk are under `s5` |
| `e` | energy (6) |
| `n` | the network (7) |
| `d` | the desktop (8) |
| `a` | sound and programs (9); so far sound, the Command Prompt, the Calculator, Archive, Pictures, the PDF Viewer, Player, Disks and Backup |

| Scenarios | Subject |
|-----------|---------|
| `m2-kernel-core` | CPU setup, memory management, interrupts, timer, heap, scheduler |
| `m3-storage`, `m3-other-devices`, `m3-no-sata-disk` | PCI, AHCI, GPT, the mount of the volume of the system, and the line that says that the machine has no USB controller; an optical drive and a blank second disk; a disk on a controller without a driver (virtio) |
| `i1-target-disk`, `-2` | a machine with four disks: the one it starts from, one that carries the same system, one that an older system has divided (MBR), an empty one on USB. The volume on the first is the root, because the machine was started from it, and nothing is written to the others, which the runner looks at afterwards; then the second disk alone in a machine, which starts from it |
| `i1-start-from-second`, `i1-start-from-stick`, `i1-two-sticks`, `i1-stick-and-installed` | which volume is the root: with two copies of one disk, the one on the disk the firmware started from, be it the second SATA disk, a stick beside a SATA disk or the second of two sticks; and a stick on a computer DuffOS was installed on, whose disk is no copy and has identifiers of its own |
| `i1-options` | `root=` in `\DUFFOS\OPTIONS.TXT` of the disk the computer starts from names a partition on another disk: that is the root, and nothing is written to the one it would have been |
| `i1-beside`, `-2` to `-5` | a disk with another system beside the one with DuffOS, divided the way Windows does it (its program is `tests/stand-in`): every partition named, not one byte changed; then the other system started from its disk alone, on the same computer once more, on another computer whose firmware has never seen the disk, and there with a DuffOS disk put in front of it |
| `i1-log`, `-2`, `-3` | the log on the disk over four starts, the first of which ends with the power: the file has the warning about a program that was ended a moment before; the files of the earlier starts move on, and the oldest goes |
| `i1-panic`, `-2` to `-7` | the report of a panic is on the disk at the next start, seven starts one after the other: from the prompt, a page fault, a stack that ran over, with the lock of the disk held, while another task writes; the last two kept, a notification that says so; and two spoiled notes of where the report goes, after which nothing is written. Worth a run with `--disk-bus nvme` and with `--smp 4` as well |
| `i1-panic-scheduler`, `-smp` | a panic in the middle of the work of the scheduler: with one processor, which has the scheduler in its own hands, the report is saved and cannot name the task; with four, where another processor was stopped with it, the report names the task |
| `i1-panic-usb`, `-live`, `-hanging-disk`, `-bad-sector` | where nothing can be saved, and the start or the screen of the panic says so: a USB disk, a disk in memory, a disk that does not answer any more, a sector that cannot be written |
| `i1-firmware`, `-2`, `-3` | the variables of the firmware while the system runs: its list, an entry for this system, another system for one start, an entry whose file is not there, and what no program may do; in the end the computer turned off by the firmware |
| `i1-firmware-crash`, `-crash-2`, `-crash-3`, `-hangs`, `-hangs-2` | a firmware that crashes or stands still while it writes a variable: the first time that is taken for a power cut, after the second the variables are left alone, a program hears why, and the page Start of Settings has them tried again |
| `i1-firmware-alone-recovery`, `i1-firmware-alone-it-640x480` | a computer whose firmware is left alone: Recovery asks whether it is to be tried again; the page Start in Italian on the smallest screen |
| `i3-esp-damaged`, `i3-esp-shared-it-640x480` | the partition the computer starts from is damaged: a notice says so, no update is let onto it, Recovery repairs it; and one with a file of another system on it, which is left as it is |
| `i1-firmware-code`, `i1-firmware-outside` | the code of the firmware can neither be written to nor run with the page tables of the kernel |
| `i1-firmware-busy-disk` | the file about the firmware goes away although the disk is busy when it is due |
| `i1-disks`, `-4k`, `-removed`, `-live` | disks as such, by the command `crash disks` of the prompt: the list; reading any sector; claiming a part, writing there and reading it again; everything that is refused, on SATA, USB and NVMe, with sectors of 512 and 4096 bytes, and one disk that was only asked for what is refused is compared byte by byte afterwards; two programs that want the same sectors; one that is ended while it writes and one that ends by itself, after which the part is free; a program that is not of the system (`faults.app disks`); a USB disk that is pulled out while it is written to; the live system, whose volume in memory cannot be claimed |
| `i3-choices`, `-f8`, `-held`, `-live` | the list with the choices of a start, on the screen of the firmware: asked for by the word `choices` in `\DUFFOS\OPTIONS.TXT`, and by F8: pressed while the firmware reads the kernel from a slow disk, held down on a USB keyboard with a stick that has the image of the CD, and on the CD; safe mode chosen with the arrows, the list in Italian, and the computer turned off from it |
| `i3-choices-nobody`, `-firmware`, `-no-screen` | nobody there for thirty seconds, after which DuffOS starts by itself; *Settings of the computer*, after which the firmware shows its own; a computer without a display, where the list is on a terminal of 80 columns at the serial port |
| `i3-safe`, `i3-safe-2` | a volume on which a large screen, a scale, the dark theme, Italian, two processors and a program of somebody else are chosen (`tests/files/registry-chosen.txt`), on a computer with a cable: a start in safe mode leaves all of it out but the language, the log names each, and the commands of the network say why there is none; the start after it has everything again |
| `i3-manager`, `-2`, `-3` | a disk DuffOS was installed on (`option target-disk ... setup`) and the boot manager on it: the firmware does not know the disk yet, and has an entry of it afterwards; the start by that entry, with F8, the list and safe mode; two starts that do not get to the desktop, after which the list comes by itself and says why |
| `i3-manager-damaged`, `i3-manager-unwritable`, `-2` | a boot record that says nothing any more: the list, in Italian, and a new record; a record whose sector cannot be written: the computer starts, but not the update that is waiting |
| `i3-manager-settings` | the list of the boot manager in the language of the copy of the settings, which somebody has changed: the registry has the word, and the start that finds the two different puts the copy right, once |
| `i3-trial`, `-2`, `-3` | an update that works: tried once, with its own programs, used from then on, and the user is told so; its boot manager, which takes the place of the older one, and one start later that of the copy every firmware falls back to; the version before started for once with F8, with the programs it had; and the kernel that is used gone from the disk: the version before is offered and starts |
| `i3-trial-dies`, `-early`, `-hangs`, `-panics` | an update that does not work: it makes the processor give up before its first line, panics before it has a clock and a disk, goes no further before the desktop (for three minutes), or panics later, with a report that the user finds. Each time the version before is used again, and nobody has touched a key; after the last one the programs are those of the version before again, and what the update had brought is gone |
| `i3-trial-hangs-early`, `-late`, `-button`, `-button-2`, `-system`; `i3-trial-locked` | an update that stands still before it has a disk, or with its desktop on the screen, also if somebody presses the power button, or whose kernel's own task stands still: after three minutes without a step the version before is used again. And one on an encrypted disk whose password nobody knows for longer than that: it is waited for |
| `i3-trial-cut`, `i3-trial-no-programs`, `i3-trial-note` | an update whose first start is cut off right after the programs have changed places, on a computer whose clock has gone back by many years: the version before takes its own ones back; one that has lost its programs on the way, which goes back before it has changed anything; and one that works on a disk that refuses to write so into the boot record: the user is told that the next start leaves it again, and it does |
| `i3-update`, `i3-update-fails` | the running system enters a version that lies on its volume (`crash update`), as the program does that takes one from a file: what cannot be used is refused in words; the update proves itself, in Italian; what an update that was cut off has left, and a version nobody can go back to, are put out of the way. And one that does not get to the desktop: what the user is told, and what the page *About* says |
| `i3-beside`, `-2`, `-3` | beside another system (its program is `tests/stand-in`): the list for five seconds at every start; the other system chosen there, which the firmware then starts as if DuffOS were not there; and the start after that, which is one of DuffOS again |
| `i3-next`, `-2`, `-3` | what the next start does, on a disk with the boot manager. Each word of `reboot`, and those that cannot be done, which restart nothing; the power goes in the start in safe mode, and the one after it is like any other; a wish made on the page *Start* and kept over a shutdown. Then a disk that refuses the boot record once, just when the wish is to be taken out: it is not done, a notice says so, and the system takes it out. And one that refuses it always: no wish is done, none is taken, the page keeps its mark, and the settings of the computer can be asked for all the same |
| `i3-next-image`, `i3-next-stuck`, `-stuck-it`, `i3-next-damaged`, `i3-next-live` | the same without the boot manager, where the kernel finds the wish in `\DUFFOS\NEXT.TXT`: safe mode and the choices, no version before, and a restart that is called off, which takes the wish back; a file the firmware cannot write to, so that nothing of it is done, which the user reads in his own language; one with a wrong checksum, which the system puts in order; and the live medium, which offers the settings of the computer alone, in Italian |
| `i3-next-firmware`, `i3-next-trial` | the settings of the computer, asked for in place of another wish and shown once; and a wish beside a new version that waits for its first start: safe mode goes first, the version is tried after that, and then the one before it is on the page with its number and is started once |
| `i3-next-page`, `i3-next-page-it-640x480`, `i3-next-standard` | the page *Start* of Settings with the mouse; with the keys, in Italian and dark, on the smallest screen and in safe mode, where no text may be cut off; and a standard user, who is refused at the prompt and for whom the page has an administrator asked: left, it changes nothing, and with the password the start is asked for; at the prompt `admin && reboot safe` does it. A plain restart is his |
| `i4-update`, `i4-update-fat32` | a new version of the system in one file on the volume: `update.app` checks who has made it, writes it beside the version that runs, and the next start tries it, with its own kernel, boot manager and programs; it is confirmed, and the version before stays for going back, on DuffFS only if that one can read it. Taken once more it is what runs already |
| `i4-update-wrong`, `i4-update-ordinary`, `i4-update-image` | updates that are not taken: a wrong signature, somebody who does not make DuffOS, one with the key of the tests in an ordinary build, and on a system that runs from an image. Each is refused in words, English and Italian, and nothing is written |
| `i4-updates` | the window *Programs and Updates*, the whole way with the keyboard and the mouse: a new version from a file that is chosen in it, the restart, the first start that proves itself; then back to the version before, called off once, and there again |
| `i4-updates-stop`, `-late` | an update that is being written, stopped with "Cancel" and by closing the window, which asks: nothing of it stays. Once the kernel goes to where the computer starts from it cannot be stopped, and the window says so. A notice when it is ready and the user is at work elsewhere; a file that is dropped on the window |
| `i4-updates-room`, `-no-room`, `-full` | an EFI partition that is nearly full: the new kernel fits only if that of the version before goes, which the question says; one with no room at all; and a full volume, where the window says how much is missing, the user makes room, and it goes on |
| `i4-updates-disk`, `-disk-2`, `-record` | a disk that fails in the middle of the new version, of which nothing stays, and the same update taken by the next start; and one that does not write the boot record, so that the version is not installed, which is said although the window was closed |
| `i4-updates-trial`, `-failed`, `-once`, `-once-2` | what the window says in the first start of a new version, after one that did not get to the desktop, in the version before when that was started for once, and when the computer has started it by itself because the kernel of the other one is gone; *Keep this version* |
| `i4-updates-there`, `i4-updates-full-it` | a version that is on the volume already is read with a bar, and "Cancel" stops it at once; how much room is missing, in megabytes and with the comma of the language |
| `i4-updates-image`, `-it-640x480` | a system that runs from an image cannot be updated, and the window offers nothing that would not work; and all it can say in Italian, on the smallest screen. The pictures are to be looked at |
| `s2-oldest`, `s2-oldest-fat32` | a version from before DuffFS beside the one that is used: it cannot read the volume of the system, so neither the boot manager nor the window offers it; with FAT32, which it reads, both do |
| `s2-fat-update`, `-2` | a system that was installed before there was DuffFS and takes an update: the new version runs from the volume with FAT32, and nothing is converted; the power goes afterwards, and the start puts the volume in order |
| `i5-catalogue-programs` | programs from the network: the lab has a folder with packages and a signed catalogue of them. No address at first; then the list and its search, one program installed with a shortcut, a newer version of it, one that needs that and brings it along, *Update all* |
| `i5-catalogue-system` | a new version of DuffOS from the network, over HTTPS: fetched, stopped in the middle, gone on with, and taken; and a program that needs the new version, refused with that reason and installed once it runs |
| `i5-catalogue-wrong` | no network, no catalogue, the page of a hotel in its place, one without an end, no signature, a wrong one, somebody else's, one that is older than the last; a package that breaks off, stands still, is another one, has no end or is not there: a sentence and a line of the log for each, and nothing is installed |
| `i5-catalogue-again`, `i5-catalogue-cut`, `-cut-2` | a window that closes although a server does not answer; what was fetched is not fetched twice; an installation that a program left unfinished; and the power that goes in the middle of a package, of which the next start leaves nothing |
| `i5-catalogue-daily` | the look for new versions once a day, without a window: each is told of once, a click on the notice leads to its page, without a network it is made up for, and whoever does not want it unticks the box |
| `i5-catalogue-ordinary` | an ordinary build: no address, and a window that says so; and a catalogue that is not of the maker of DuffOS, which is not used |
| `i5-catalogue-many-it`, `i5-catalogue-it-640x480` | many programs at once, whose question still fits into the window; and both pages in Italian, on the smallest screen, in both themes. The pictures are to be looked at |
| `s5-admin-updates`, `s5-admin-catalogue` | both for Bruno, who is no administrator: he sees which versions and which programs there are, and an administrator is asked once, before the first change or before anything is fetched. A no changes nothing |
| `i3-recovery` | *Recovery* on a computer where nothing is broken, by keyboard alone: the next start is asked for it, and only that one; what cannot be done is grey and says why; it has the next start check the disk, and closed it leaves a system in safe mode |
| `i3-recovery-start`, `-start-2`, `-start-3` | a version that makes trouble, and back to the one before; then the kernel of the version that is used is gone, Recovery repairs what the computer starts with, and the power goes in the middle of that; a second repair ends it |
| `i3-recovery-unreadable`, `i3-recovery-unreadable-record`, `i3-recovery-record` | a sector in the middle of a kernel that does not come back, which is written again in another place; one with the boot record, where nothing can be promised; and a record that says nothing any more, which is made anew, with the mouse, in Italian, on the smallest screen |
| `i3-recovery-signed` | the same repair with Secure Boot, in variables that only code in system management mode can write: the firmware takes what was written |
| `i3-recovery-settings` | settings that keep a computer from working, put back: the power goes twice in the middle, and each of the old files is in a folder of its own. The programs that are installed stay |
| `i3-recovery-check`, `i3-recovery-check-duff` | the check that somebody asks of the next start: on FAT32 with a sector of the file allocation table that is lost, in Italian, with a report and a notice that leads to it; on DuffFS, which no start reads as a whole by itself |
| `i3-recovery-users`, `i3-recovery-nobody` | with accounts one signs in first, and Bruno is asked for the password of an administrator before anything is changed; a program that was installed is taken off, with its icon. And a list of users that nobody can read: Recovery is no way around a password |
| `i3-recovery-encrypted` | Recovery on an encrypted disk: no Recovery without the password; then the settings are put back, the start is compared, and the next start looks through the volume once it has the password |
| `i3-recovery-live`, `i3-recovery-no-disk` | from the installation medium, where it can do little and says why, in Italian and dark on the smallest screen; and a volume that cannot be used any more, where the prompt says that the medium can repair it |
| `i4-update-two` | two programs take an update at the same time: the second is told that somebody is at work, and the first goes on as if nothing had been |
| `i4-update-cut`, `-2`, `-3` | the power goes while the update is written, and in the next start while it is read again: the version that ran starts, with its own programs, what was left is removed, and the third try is taken for good |
| `i2-install-disk`, `-2`, `-3` | *Install DuffOS* from the live system onto an empty disk, with the icon on its desktop and with the mouse alone: the box, the question on which "Cancel" stands out, and what to do afterwards; then the disk alone in the computer, started by the entry that was made in the firmware; a file that is still there one start later |
| `i2-install-encrypted`, `-2`, `-3` | DuffOS on a disk that is encrypted: the recovery key shown and asked back, the password asked for by the system, twice, and by the computer after the restart; both changed in Settings, where a wrong password changes nothing; and the first user, who takes the password of the disk for himself, types it once, and changes both when he changes his own |
| `i2-install-encrypted-it` | an encrypted partition beside Windows, in Italian, on the smallest screen, with an Italian keyboard: the disk of Windows is as it was, and the question after the restart has the language and the layout. The pictures are to be looked at |
| `i2-install-beside`, `-2`, `-3` | beside Windows, on a computer whose firmware has an entry for it: the size chosen with the mouse, the plan read; afterwards every sector but those of the new partition, and every file that was on the EFI partition, is what it was (`host-same-outside`, `host-same-files`). DuffOS starts by itself after five seconds, with the clock as Windows keeps it; and Windows, when somebody chooses it |
| `i2-install-linux`, `-2` | beside Linux, with the keyboard: free room in two places, the smaller one taken and not all of it; FAT32 for the volume, so that Linux can read it; a disk of Windows beside it, which is not touched; both systems start |
| `i2-install-swap`, `-2`, `i2-install-swap-it` | a disk that is large enough for a partition for swap: what the plan says of it, the system that starts from it and uses it; and the plan in Italian, on the smallest screen |
| `i2-install-nvme`, `-2`; `i2-install-moved`, `-2` | an NVMe disk with sectors of 4096 bytes; and from the disk of a computer to one on USB, which is erased, with the files and the colours of whoever moves. The disk DuffOS runs from is in the list and cannot be chosen |
| `i2-install-repair`, `-2` | a DuffOS beside Windows whose kernel is gone: the medium puts it in order, and says before that files and settings stay |
| `i2-install-damaged`, `-2` | a DuffOS whose volume has lost what it knows of the folder of its programs and of a file of the user: the medium repairs the volume, puts the programs back, and says what is gone and where the rest is; then it starts |
| `i2-install-newer`, `-2`, `-3` | a medium with a newer version: both ways say before which version is there and which one will be; the newer one goes beside the older one, proves itself at the next start, and files and settings are what they were |
| `i2-install-cancel`, `i2-install-regret` | somebody changes his mind: while files are copied, where the installation waits as long as it asks; when he closes the window; and in the moment after he has agreed to erase the wrong disk, before the first write. The disk is what it was, byte for byte |
| `i2-install-busy`, `i2-install-unplugged` | another program has the sectors that are wanted, which the page with the plan says, and which program that is; two quick clicks on "Next", which go one page further and not two; and a USB disk that is pulled out while it is installed on, after which the list is empty and shows by itself a disk that comes |
| `i2-install-stick` | sticks that were plugged in while the system runs, which has opened what is on them by then: with the plan the volumes are closed and the stick stays; whoever goes back or closes the window finds them open again; and DuffOS is installed on one that had two |
| `i2-install-cut`, `-2` to `-4`; `i2-install-cut-erased`, `-2`, `-3` | the power fails beside Windows: while files are copied, and once more while the boot files are written; the third try goes to its end, and Windows has lost nothing. And while a disk is erased: the computer does not start from it, and the medium installs it again |
| `i2-install-refused` | what is left alone, each with its sentence: the stick the computer was started from, a dynamic disk, BitLocker, a damaged partition table, no room beside Windows, a disk that is too small |
| `i2-install-it-640x480`, `-2` | every page in Italian, dark, on the smallest screen, with the keyboard; what was installed begins in Italian. The pictures are to be looked at |
| `s5-install-everybody`, `-2`, `s5-install-everybody-it-640x480` | an administrator takes everybody along to another disk: a box more on the page with the plan, the accounts with their passwords and the files and settings of each; then Bruno signs in there as before, and nobody is asked anything. And the four boxes in Italian on the smallest screen |
| `i7-first-start`, `-2`, `-3`, `-4` | the guide of the first start, over four starts: it opens before the icons on a disk that DuffOS was installed on a moment ago, and not on the medium; by the keys alone up to "Later"; asked again, by the mouse alone, with an account, whose password the system asks for; the power that fails in the middle of a page; gone on with for the one who has signed in, without a second account, and ended for good |
| `i7-first-start-signed-out`, `-standard`, `-nothing-left` | who signs out in the middle of it has his desktop when he is back, and is asked at the next start; a standard user is not asked, but the administrator who signs in after him is, and the icons come also when the guide fails; and where nothing is left to ask there is no guide |
| `i7-first-start-full`, `-updated`, `-it-640x480` | a full disk, where what was chosen holds until the computer is switched off, which each page says; a system that somebody works with already, which an update does not make ask; and every page in Italian, dark, on the smallest screen. The pictures are to be looked at |
| `i6-firmware` | the variables where only code in system management mode can write them, as on real computers |
| `i6-secure-boot-unsigned`, `i6-secure-boot-setup`, `i6-setup-mode` | a firmware with Secure Boot: with keys it refuses a kernel that nobody has signed, and nothing of DuffOS runs; without keys it starts what is not signed, the stand-in and DuffOS, whose log says how that stands. All that begin with `i6-s` are skipped where such a firmware is not installed |
| `i6-secure-boot`, `-another`, `-damaged` | a firmware with Secure Boot that knows the certificate of whoever has signed the kernel: DuffOS starts and says so. Signed with a key the firmware has never heard of, or with one bit of the kernel changed since, it does not start |
| `i6-secure-boot-disk`, `-2`, `-3` | an installed DuffOS with Secure Boot on: the boot manager, and by it the kernel, are taken; the page "About" says how Secure Boot stands and whose key it is. An update that somebody else has signed is refused by the firmware, and the computer goes back to the version before by itself; the same one with the right key is confirmed, and its boot manager takes the place of the older one |
| `i6-secure-boot-file` | an update from a file with Secure Boot on: the kernel and the boot manager come out of it as they were signed, and the certificate with them; the firmware starts the new version, and its boot manager after that |
| `i7-update-secure-boot`, `-key`, `-room-it-640x480` | what is said before a new version is taken that Secure Boot may refuse: one that nobody has signed, which the prompt takes only with `-f`; one with another key, of which nobody can know, and which the computer here refuses, so that it goes back to the version before and says so; and that beside the other thing that can speak against an update, in Italian on the smallest screen |
| `i6-secure-boot-install`, `-2` | from the signed live system beside Windows, on a computer whose Secure Boot is on: the plan says what that means for what is installed, and it starts |
| `i6-signed-update`, `-2` | an installed DuffOS that nobody has signed gets an update that somebody has signed: the certificate is on the disk then, where the setup of the firmware can read it |
| `m4-first-look`, `m4-shell`, `m4-input` | the shell commands there were before scripts, the question of `rm -r` among them, line editing, history, Ctrl+C, scrolling, the window dragged by its title bar |
| `m4-shutdown`, `m4-reboot`, `m4-power-loss-1..3` | data survives shutdown and reboot; a power cut is noticed and repaired at the next boot |
| `m4-whpx` | the same system under hardware virtualization; skipped, with the reason, where QEMU cannot use the Windows hypervisor (on other systems, and on Windows where it is switched off or not passed on to a virtual machine) |
| `m5-screen-832x624`, `-1024x768` | other screen sizes and another display adapter; windows that overlap from the start |
| `p2-desktop` | the desktop: its lines in the boot log; the list of programs by keyboard and by mouse; the menus of the desktop, of a title bar, of a taskbar button and of the taskbar; a window moved, resized at a corner, maximized and restored by double click, by the button and by the menu, minimized and brought back from the taskbar; Alt+Tab with two and three windows, with Alt held down and with Shift; the close button and Alt+F4; shutdown from the list of programs |
| `p2-command-prompt` | the Command Prompt with the mouse: dragging selects, Ctrl+C copies and still cancels a line when nothing is selected, a double click selects a path, the menu of the right button, pasting onto the command line, the wheel; the window made smaller (the text is wrapped again), maximized and restored; `notepad` and `notepad <file>` |
| `p2-notepad`, `p2-notepad-mouse` | Notepad by keyboard: a file opened from the Command Prompt, typing, undo and redo, find, copy and paste, the File menu, Open with the panel that chooses a file, Save and Save as (a name that is taken asks first), the star in the title, the question about unsaved work on Alt+F4, on Open and at shutdown, where Cancel calls the shutdown off; the files as they are on the disk afterwards. By mouse: click, double click, triple click, dragging, the menu of the right button, the Edit menu, the line numbers, a smaller window with its scroll bars, the wheel; a file that is too large, one that is not text, one of 880 KB with 16000 lines |
| `p2-explorer`, `p2-explorer-more` | the File Explorer: the places, folders opened by double click, the three orders by a click on a heading, searching by typing and in the box, a new text file and a new folder, a text file opened in Notepad and its new size arriving by itself, a picture opened in Pictures, rename, copy, cut and paste (also into the same folder), a file deleted to the Recycle Bin, and a folder with contents deleted for good, with Shift, after its question, properties of a file, a folder and the disk, back and up, a folder made at the Command Prompt appearing by itself; twenty files with the wheel, the scroll bar and the keys; the menus of a file, a folder, a heading, a place and the search box; names that cannot be used or are taken; a folder that cannot go into itself; a second window; a narrow window; the files as they are on the disk afterwards |
| `p2-twelve-windows` | twelve windows: six Notepads, three File Explorers and three Command Prompts; the thirteenth is refused with a notice and a line in the log; each Command Prompt is a program of its own; the shutdown ends all twelve, the last one first |
| `p2-clipboard` | one clipboard for all programs: text selected with the mouse at the Command Prompt and pasted in Notepad, text copied in Notepad and pasted onto the command line, into the search box of the File Explorer and into the field for the name of a new folder; what the clipboard held, in the shutdown log |
| `p2-panel-menus` | the right button beside the text of Notepad and on a heading of its menu bar; in a question and in the panel that chooses a file: the answers of the question; on a file, Open, Go up one folder and Cancel; "Save" where a file is saved; the item that cannot be used at the top folder |
| `p2-screen-640x480` | the smallest screen the desktop is meant for, by keyboard: the File Explorer with a question and the properties, Notepad with its menu, the panel that chooses a file and the bar for finding, the list of programs, shutdown |
| `p3-task-manager` | the Task Manager: opened with Ctrl+Shift+Esc and from the menu of the taskbar, with one window only; the list of the programs and of the system's tasks; Enter, the button "Switch to" and the menu of a row; a Command Prompt that has stopped reacting is shown as not responding after three seconds and is ended at once, without being asked, with the Delete key; a Notepad with unsaved text is ended only after a question, which can be called off; a second Command Prompt that has stopped reacting is ended with the mouse |
| `p3-taskbar-groups` | one button for all windows of a program: the number on the button; the panel with the small pictures by a click and by resting the pointer on the button; a picture clicked; the cross that closes a window; the panel going away when the pointer leaves; the menu of the button (New window, Close all windows); the keyboard in the panel; one button per window switched on and off in Settings while windows are open |
| `p3-settings` | Settings with the mouse: the first pages of the list, a switch, the colour, the shortcuts beside the items of a menu switched off and on again (the menu of the desktop is narrower without them), the wheel in the list of sizes, a size chosen and "Restart now"; the system comes back at 1024x768 and the pointer is where it should be there; "Automatic" chosen by keyboard and the restart back to 1280x800; the settings file on the disk afterwards |
| `p3-screen-sizes` | the size of the screen from the registry, by way of the copy of it that a start can read, with a restart each time: 1920x1080 and 800x600, where the desktop lays itself out anew; a size the firmware does not offer (a warning, the automatic size, and Settings says so); a line that says nothing |
| `s2-start-settings`, `-2` | on DuffFS, which no firmware can read: the size of the screen, the processors, the language and the layout of the keyboard in `\DUFFOS\SETTINGS.TXT` on the partition the computer starts from, written when one of them is changed; the copy damaged: the usual values, a line that says so, and the copy written anew, once |
| `s2-start-settings-newer`, `-unwritable`, `-live`, `-lost` | a copy that a version to come has written, which is not taken for something known; one that cannot be written, of which the user hears once; the live medium, on which nothing is written; and a computer whose volume of the system is gone, where the layout of the keyboard is known all the same |
| `m6-shutdown`, `m6-reboot`, `m6-hung-program` | the shutdown log, step by step; a program that does not end |
| `m6-fallback-*` | every way of powering off and restarting, including a machine that cannot be turned off |
| `m6-panic`, `m6-page-fault`, `m6-stack-overflow`, `m7-out-of-memory` | the panic screen and its serial copy |
| `m7-bad-input`, `m7-keys`, `m7-mouse` | malformed commands; keys that mean nothing to the program that gets them, the keys that belong to the desktop, overlong lines, typing while a command prints; the mouse buttons alone and together, the wheel, a window dragged and the File Explorer used while the Command Prompt prints |
| `m7-disk-full`, `m7-disk-read-error`, `m7-disk-write-error`, `m7-disk-timeout` | a full disk, with the notice of the desktop that says so and what helps; sectors that cannot be read or written; a disk that stops answering |
| `m7-damaged-boot-sector`, `m7-damaged-fat` | a volume of which both boot sectors, or both file allocation tables, are destroyed: it is refused with the reason, and the system comes up without it |
| `s2-repair-boot`, `s2-repair-fat`, `s2-repair-table`, each with `-2` | the first boot sector, the first file allocation table or the first partition table filled with zeros: the second copy is used and put in the place of the first, with a line in the log and a notification (in Italian, where that was chosen); the machine is switched off, and the next start finds nothing to put right and says nothing |
| `m7-no-display`, `m7-no-keyboard-controller` | machines without a screen or without PS/2 ports |
| `m7-memory-no-heap`, `-no-task`, `-no-desktop`, `-no-program`, `-one-program`, `-two-programs`, `-6g` | too little memory for the kernel, whose heap cannot grow (1.6 MiB when it begins, `option free-memory`); for the stacks of the first tasks (2.4 MiB); for any program and for the desktop (6.7 MiB); enough for the desktop and for no program, the one that draws the icons included, so that the desktop is plain and a notice says why (11.3 MiB); enough for the icons and one program at work, and not for a second (23.7 MiB); enough for the icons and two programs at work (30 MiB); and more than 4 GiB. Each stops, or goes on, with a line that says what is missing. Each amount lies in the middle of those that show the same, and the head of the file says where they end |
| `m7-cpu-qemu64`, `m7-cpu-nehalem`, `m7-cpus-4` | old processor models; four processors, which are started, tested and halted before the restart |
| `k-smp-registry`, `k-smp-empty-places`, `k-smp-unlike`, `k-smp-two-old` | how many processors are used: as many as `system/processors/use` says, read from the copy for the start before there is a disk; a computer whose tables have places for four and hold two; a second processor with fewer registers for programs than the first, which is left alone; two old ones in a socket each, which cannot save registers but in the oldest way |
| `k-smp-stress`, `k-smp-panic` | four processors that get in each other's way for half a minute as much as they can (tasks, pages, memory, two locks), three of them halted and started again three times, and their timers going over from coming once to ticking all the while (if one ticks with the wrong count for a moment, the whole machine stands still): nothing is lost (it goes on, too, if the whole machine is stopped for eleven seconds meanwhile, which was done by hand); a panic on whichever runs the prompt: the others stop, and there is one report, which says on which processor it was |
| `k-threads-checks` | a program with threads (`threads.app`): their names, values, levels and stacks, locks, channels, as many of them as there can be, one more, and a place that is free again; an end by each of the ways there are, whichever thread is the reason; 200 such programs, after which no page of memory is missing; and threads that end without the program (`threads.app alone`): one that takes all the memory it gets, one that panics, one that comes to its end. Worth a run with `--smp 1` and with `--smp 4` |
| `k-threads-load` | half a minute in which eight threads lock, send, take memory, start others and wait for each other while two more programs compute, on four processors, and look all the time whether it adds up |
| `k-threads-faults` | what a kernel falls over that looks at the memory of a program once and uses it later, on four processors: memory that one thread takes away while another one hands it to calls, two threads that give the same back, a hundred programs that end while their threads are in calls, numbers at the edges of what there can be for every call there is, long files from all threads at once, the vector registers of four threads; pictures that lie nowhere, a menu that is on no screen, a wait nearly for ever |
| `k-windows` | `hello.app --windows`: three windows of one program, of which one is a tool; what is done to each is told of that one; Alt+Tab, a half of the screen, the main window put away and brought back with its tool; the pictures under the button; eight windows and no more; the end with the main window; a shutdown with unsaved work in three windows, each of which is asked, the main one last |
| `k-windows-640x480` | eight windows of a program on the smallest screen, in Italian, and as many as all programs together can have: the pictures under the button stand in several rows, and all of them are on the screen |
| `k-windows-dialog`, `k-windows-shutdown` | a dialog in one of several windows: what threads post meanwhile comes afterwards, in its order; *Close all windows* asks the main window last. And a shutdown while such a dialog waits and another window has unsaved work: the window with the dialog comes to the front, and the shutdown waits for longer than the ten seconds after which a program counts as hung |
| `k-windows-level` | with one processor: a program that computes beside four that never rest has nearly all of it while the user works in any of its windows, and no more than each of the four behind the window of somebody else |
| `k-windows-faults` | windows that there cannot be, windows of somebody else and closed ones, on four processors; eight threads that open, use, guess and close windows at the same time; four programs that share the 24 there are; fifty programs that end in the middle of it, after which nothing is missing |
| `k-guards`, `-haswell`, `-skylake`, `-epyc`, `-threads` | what the log says about processors that guess, on the processor QEMU makes up when nobody names one, on models of three real ones, and on one with two threads to a core: what is switched on, whether programs run without the kernel in their page tables, and what stays open; a program that asks where the kernel has its tables (`faults.app tables`) is ended, and gets the answer only from an old processor. That any of it helps is not tested here: QEMU does not guess |
| `k-way`, `k-way-short` | the way from a program into the kernel, on a processor of 2013 that is open to Meltdown and on one that needs nothing: a program reads twelve parts of the kernel. On the first there is no page at seven of them, and at the five on the way in one that it may not touch; on the second there is a page at all twelve but the entry page, which that kernel does not have, and none that it may touch. Then three threads that keep numbers in all their registers while they call the system |
| `k-way-nmis`, `k-way-one`, `k-way-ibrs` | interrupts that nothing can mask, at every step of the careful way in and out, on three of four processors, with a single one (which the monitor of QEMU sends them to), and on a processor that needs IBRS and no page tables of its own: each finds the page tables and IBRS as they have to be there, and every program keeps its registers |
| `k-way-threads` | threads of one program on four processors at the same time on that way, with memory that one of them gives back, and forty programs with eight threads each |
| `k-way-panic`, `k-way-machine-check`, `k-way-nowhere` | a panic on the page tables of a program: an interrupt that nobody expects, while all of four processors compute; a fault that the machine itself reports; and a way out that the processor refuses, whose report says that it was on the way |
| `k-way-unlike` | a second processor that needs what the first one does not: it is left alone, and the log says why |
| `m7-no-pit`, `m7-x2apic` | a machine without the legacy timer chip (the timer is then measured against the ACPI PM timer); the local APIC in x2APIC mode (skipped, with the reason, where the QEMU at hand has no such processor) |
| `m8-iso-boot` | the live system, started from the ISO image in a CD drive on a machine without a disk: the files are there and can be changed; a file of 3.5 MB comes back intact across the pieces the disk in memory is kept in; the explorer; a restart, after which the changes are gone; shutdown |
| `m8-iso-and-disk`, `m8-iso-on-disk`, `m8-iso-usb-stick` | the ISO image on a machine that also has a disk with DuffOS on it (which is left alone); the ISO image written to a SATA disk, and to a USB stick, as it is (the stick is found as a USB disk and left alone as well) |
| `m8-iso-read-error`, `m8-iso-memory-96m`, `-192m` | a medium with a place that cannot be read; too little memory for the live image (112 MiB are the least with this firmware); the amount of memory the text on the ISO asks for |
| `m8-iso-memory-full` | on a computer with 128 MiB more is free on the disk in memory than there is memory: a copy that is too large is refused with that reason, no program goes for it, and small things can be saved afterwards |
| `m8-iso-room` | somebody who tries DuffOS from the medium has room for what he saves: a setting and a file are written, and nobody says that the disk is nearly full |
| `m9-usb-input` | a machine without a PS/2 controller, with a USB keyboard and a USB mouse: every character of the layout, the editing keys, Caps Lock and Num Lock, a held key repeating, the wheel, clicks, double clicks and dragging, in both programs |
| `m9-usb-disk`, `m9-usb2-disk` | the disk image on a USB disk, on a machine without a SATA disk: the root file system is found there, megabytes are written and read back, they are still there after a restart, and the volume is left clean; once as a SuperSpeed device on a disk that is larger than the image, as a stick is, once as a high-speed device behind a controller with USB 2 ports only |
| `m9-usb-live` | the ISO image written to a USB stick, on a machine without a disk and without a PS/2 controller: the live system with a USB keyboard and a USB mouse |
| `m9-usb-and-sata-disk` | a SATA disk and a USB disk that both carry DuffOS: started from the SATA disk, that one is the root, and the other is named and left alone (`i1-start-from-stick` is the other way round) |
| `m9-usb-no-devices`, `m9-usb-plug-and-unplug` | a controller with nothing on its ports; a keyboard plugged in later; a keyboard pulled out while a key is held and a mouse pulled out while it drags a window; a hub plugged in, which is put to use; a tablet, which is used; a network adapter, which is named and not used |
| `b-usb-hub`, `b-usb-hub-deep` | a hub with a keyboard and a mouse and nothing else to type on: found at the start, one pulled out and put into another socket of it, then the hub with a key held down, and back; five hubs in a row with a keyboard on the last one, and one pulled out of the middle |
| `b-usb-hub-disk`, `b-usb-hub-lost` | DuffOS started from a stick behind a hub, with the keyboard and the mouse on it too; the hub pulled out in the middle of a request to that disk |
| `b-usb-mouse`, `b-usb-tablet` | a mouse with its own reports: the button "back" at its side, which goes back in the File Explorer, how fast the pointer is, and the buttons for the left hand; a tablet as the only thing to point with: the pointer on the very point that was meant, at the edges too, its buttons and its wheel, pulled out while a button is down and put back |
| `b-usb-lab-keyboard`, `b-usb-lab-touchpad` | devices the runner plays: a keyboard without the boot protocol, any number of whose keys can be down at once, with keys for the volume; a touchpad that refuses to be one: it is used as the mouse it plays, and one that is no mouse either is not used, with the reason in the log |
| `b-touchpad`, `b-touchpad-scroll` | a touchpad on USB: one finger that points, taps and drags, two and three that tap, the pad pressed in its corners; the pointer is where the finger should have brought it, to the pixel. Two fingers that scroll through a text, a step for three millimetres; what goes to the side does nothing; a pad that needs three reports for a hand |
| `b-touchpad-settings`, `-it-640x480`, `-users` | the page "Mouse and touchpad" of Settings, by the keyboard alone, with each switch tried on the pad right after it; the pad pulled out; in Italian on the smallest screen, where the page scrolls (the pictures are to be looked at); and two users, each of whom has the pad as he has chosen |
| `b-touchpad-rubbish` | a pad that sends rubbish between its reports, cut off, unknown, with too many fingers: nothing stops, no button stays down, and what makes sense still does something |
| `b-i2c-touchpad`, `b-i2c-touchpad-line`, `b-i2c-touchpad-habits` | the touchpad of a laptop, on an I2C bus that the kernel plays (`played-i2c`): from the tables of the firmware to the pointer that moves. With a line that ends at a chip nobody knows, so that it is asked again and again; with one that interrupts, behind a controller on PCI whose messages do not arrive; and with what such pads do that no document speaks of. A keyboard on the same bus, with its lights and a key that is held |
| `b-i2c-trouble` | devices on such buses that cannot be used, each for another reason, which the log names once; the computer starts as if it had none of them |
| `b-bluetooth-pair` | a keyboard and a mouse by Bluetooth, found and paired in Settings and used like any other: the number typed on the keyboard, first a wrong one; keys that are held, the lights, the keys for the volume; disconnected, connected, removed, after which nothing of the key is left |
| `b-bluetooth-kinds` | one that shows a number, one from before Bluetooth 2.1, one that can do neither, headphones, a mouse with Low Energy, a keyboard that calls itself a mouse, one that refuses, one that garbles what it says, one that falls silent |
| `b-bluetooth-away` | paired devices that sleep and wake, whose first key is not lost, that were out of reach, and that are there again after a restart |
| `b-bluetooth-hostile` | somebody nearby who means no good: the address of the paired keyboard without its key, a keyboard nobody has paired, keys that are too short, a connection that is no longer encrypted, an adapter that babbles. Not one letter of theirs arrives |
| `b-bluetooth-adapters`, `b-bluetooth-it-640x480` | no adapter, one that needs a file of its maker, one with Low Energy only, one that says nothing, one that fails and one that is pulled out, each with its sentence in Settings; the switch; and the page in Italian on the smallest screen, light and dark |
| `b-bluetooth-encrypted`, `b-i2c-touchpad-encrypted` | the question for the password of an encrypted disk: a keyboard by Bluetooth cannot answer it, the panel says so, and it is there again when the disk is open; the touchpad of a laptop moves the pointer there already |
| `s5-bluetooth` | two users and nothing to type on but a paired keyboard: it works on the panel for signing in and on the lock. Bruno, who is no administrator, can look for devices and connect them; to pair or remove one takes an administrator |
| `b-usb-lab-liar`, `b-usb-lab-reports` | devices that are wrong in 30 ways, one after the other on one port: in what they say about themselves and in their reports. What can be used is used, the log says of the rest why not, and the system goes on |
| `b-usb-program`, `-taken` | a program that drives a device itself (`crash usb`): bytes both ways, its bell, everything that is not given out, for programs of the system only and for one at a time; the interface free again whatever becomes of the program, and whoever waits for the device going on when that is pulled out, when the user wants the program to stop and at the shutdown |
| `b-usb-program-bad`, `-keyboard` | a device that never answers, one that refuses everything, one that takes a part, and one with more interfaces than a program can have; and one whose other half is a keyboard, which the system uses meanwhile |
| `b-usb-stream`, `-hub`, `-polled` | packets on their way without a pause to a loudspeaker and from a network adapter (`stream-test`), both pulled out meanwhile and put back; the same behind a hub that is pulled out, and on a controller that does not interrupt (with `acpi=off`) |
| `b-irq-disk`, `b-irq-disk-lost`; `b-irq-usb`, `-msi`, `-none`, `-lost` | disks on SATA and USB controllers that interrupt by message, in each of the ways QEMU has; a controller that has nothing but a line, in a start with `acpi=off`, and messages that do not arrive: the log says so, and the disk and the keyboard work all the same |
| `b-irq-line` | the disk, the USB controller and the network adapter by their lines, in a build that knows of no messages (`no-messages`): each asked for an interrupt at the start, which arrives, and all of them at work |
| `b-irq-line-shared`, `-bridge` | three devices on one line, each of which knows its own interrupts; and two controllers behind bridges that have no table of their own, so that the way of the line is worked out |
| `b-irq-line-nvme` | an NVMe disk and the adapter 82576 by their lines: such a controller pulls its line until its answer was taken, and is told meanwhile to be quiet |
| `b-irq-line-lost`, `-stray` | a line at which nothing arrives; and one that a device without a driver pulls without end (a table of the scenario has it do so): masked after a thousand interrupts, with a warning. Both times the adapter is looked at instead, and the network goes on |
| `b-asleep-sata`, `-nvme`, `-usb`, `-bridge` | controllers that the firmware has left asleep, in a build that plays the sleep (`sleeping-controllers`): each is woken and gets back what it has forgotten, and a bridge before anybody looks for what is behind it |
| `b-irq-disk-stops`, `-nvme-stops`, `-usb-stops`, `-usb-stops-keys` | the interrupts of a controller stop during the start (`messages-stop`): everything goes on, and the log says so once |
| `s2-nvme`, `-2`, `s2-nvme-two` | an NVMe disk as the only one of the computer: files written and read, the power cut, the check at the next start; two of them, copies of each other, and one with several namespaces: one with blocks of 4096 bytes is used, those DuffOS cannot use are named |
| `s2-nvme-small`, `-polled`, `-write-error`, `-timeout` | one that takes 8 KiB in a request; one whose interrupts do not arrive; a block that cannot be written; a disk that stops answering, whose controller is reset |
| `s2-4k`, `-2`, `-3` | the computer starts from an NVMe disk with sectors of 4096 bytes: a program installed, files that begin and end in the middle of a sector, the power cut while one is written; the check, the disk filled and emptied, a panic whose report goes there; everything in its place at the end |
| `s2-4k-usb`, `s2-4k-repair` | the start from a USB disk with such sectors: files written, read again after a restart, removed; and an NVMe disk with them that has lost the first copy of its partition table, of the boot sector and of the file allocation table, which are put right from the second |
| `s2-4k-adapter`, `-2` | two disks that were made on another connector: one for sectors of 512 bytes that has 4096 now, and one the other way round; files on the first one, then the system started from the second |
| `s2-duff`, `-2`, `-3` | the system on a DuffFS volume: files, folders and a value of the registry, and the machine is switched off; the start after that completes what is in the journal and checks nothing; then a session that never ended but had put everything in its place, and a shutdown |
| `s2-duff-damaged`, `-lost`, `-root` | a DuffFS volume that was damaged before the machine starts: a superblock and a folder, which come back whole after a notification and a restart; the map of the blocks and a shortcut, of which the second is gone for good, and the user is told; the root folder and the one of the desktop, without which there would be nobody to tell, put right before anything is started |
| `s2-fat-repair`, `-2` | a volume with FAT32 that is damaged where there is no second copy: a folder that leads to nothing, two files that run into each other, one that is larger than it is, one whose end leads back to its start. The start repairs all of it, `/Recovered` has what lost its folder and a report, and the user is told; then it is damaged once more, in Italian |
| `s2-fat-repair-cut` | the power went in the middle of such a repair: the next start does it from the beginning, and the report says so |
| `s2-fat-read-only`, `s2-fat-unreadable` | a disk that does not write its first sector any more, and one that does not read a sector of the file allocation table: nothing is repaired and nothing written, what can be read is read, and the user is told to copy it |
| `s2-duff-crowded` | a damaged volume without a free block: no repair by itself, and one after somebody has asked for a check, with the damaged file deleted for room |
| `s2-start-waits`, `-encrypted`, `-fat32` | what the screen says while the start checks or repairs the disk: how far it is, that the computer is to stay on; in Italian, and with an encrypted disk |
| `s2-files-full` | a volume with as many files as it can have, which is no lack of room and is said as what it is |
| `s2-partly-duff`, `s2-partly-fat32` | a folder of which a part cannot be read: `ls`, `find`, `grep`, `cp`, `mv` and `rm`, the File Explorer and the panel for files show what is left and say that something is missing; nothing of it is moved or deleted |
| `s2-duff-cut-repair` | a volume that says that a repair of it was begun and not finished: the start does the rest and says what nobody can know any more |
| `s2-duff-newer`, `s2-duff-unreadable` | a volume that a later version has made, which this one can only read, or not even that: the system runs and says so, and not one byte of the volume is changed |
| `s2-duff-cuts`, `-2`, `-3`, `-4k` | the power cut at every write of a session on DuffFS (`option host-cuts`): files, `sync`, the registry, a package that is installed, the shutdown; at every write of the start after a cut, and of the one after that; and on an NVMe disk with sectors of 4096 bytes. Each volume that a cut leaves is read by the driver and by the second reader, and is as it was after one of its changes |
| `s2-synced` | on FAT32: of what the disk was told after its last flush nothing counts (`option host-synced`), and what somebody was told to be on the disk is there |
| `s2-idle`, `s2-idle-duff` | nobody does anything for a minute, and the disk is left alone: no write and no flush, on either file system |
| `s2-usb-attention` | a USB disk that refuses the next command because it has something to say, twelve times while a file of 8 MiB is removed: what reaches the disk is what was to be written, so the check of the next start finds both file allocation tables alike |
| `s2-encrypted`, `-2`, `-3` | the volume of the system is encrypted: files are written, the kernel panics, and nothing can be read on the disk, neither the files nor their names, the log or why it stopped (`host-absent`); the next start finds the report, with one copy of the key area damaged, which is made good; and with both of them gone nobody can open the volume any more, and the screen says so |
| `s2-encrypted-4k`, `s2-encrypted-cuts` | the same panic on an NVMe disk with sectors of 4096 bytes; and the power cut at every moment of a session: the volume is as it was after one of its changes |
| `s2-encrypted-damaged`, `s2-encrypted-formatted-over` | a DuffFS volume that is damaged below its encryption, which it notices by its sums and puts right; and a partition that somebody has formatted as one of Windows: the copy at its end is still there, and the password opens it |
| `s2-encrypted-no-volume` | a disk that opens with its password and has no volume in it that can be mounted: the system comes up without one, and does not send the user to a repair that there is not |
| `s2-encrypted-unreadable`, `-2` | the disk cannot read the first copy of the key area: the other one opens the volume. If that is damaged, the screen says that the disk cannot be read, and not that the files are lost |
| `s2-unreadable-duff`, `s2-unreadable-fat32` | the same without encryption: the first sector of the volume of the system cannot be read. DuffFS opens by its copy; FAT32 is known by it and not opened, and the screen says that the disk cannot be read |
| `s2-encrypted-fat32`, `-2` | FAT32 below the encryption, with a panic, a check and the report found |
| `s2-encrypted-stick`, `s2-encrypted-stick-worn` | a stick with an encrypted volume: a notice, and it stays closed; its password asked for by the system, a wrong one, none, the right one, the recovery key; closed when it is ejected, and a stick that is pulled out takes the question with it. One whose first sector cannot be read is offered like every other |
| `s2-encrypted-sign-out`, `-2`, `-3`, `-4` | Anna signs out, and her stick is locked for Bruno, though it stays where it is; while it is being checked, which closes it at its end; and while it does not take what is still to be written: then it stays open, and Bruno is told |
| `s2-vol-stick`, `s2-vol-names`, `s2-vol-4k` | volumes beside the one of the system: none is opened before somebody asks for it; its files are in `/Volumes/<name>`, and every command works with them; no way leads over them to the files of the system (`faults.app volumes`); what is moved from one to the other is copied, safe on its disk, and only then removed. Volumes with the same name, without one, without a partition table, with the old one, on disks with sectors of 4096 bytes; what is for a system, or in a format DuffOS cannot read, stays closed, and nothing is written to a disk nobody has asked for |
| `s2-vol-strange` | volumes that lead in circles or say they are larger than any disk, partitions that lie over each other and behind the end: every command comes to an end and says what is wrong, and what is in order can be read. A check says what a repair would do; a repair with `check --repair` puts the volume with FAT32 in order, with a report on it |
| `s2-vol-check`, `s2-vol-again`, `s2-vol-busy` | a DuffFS volume damaged at two places: the superblock is put right when it is opened, the folder is missed when somebody looks into it, and from then on nothing is changed until somebody has it repaired. One that is damaged again while it is open; and a check that takes minutes, which says how far it is, and for which nobody waits who does not have to, nor does the shutdown |
| `s2-vol-cut`, `-2`, `-3` | the power goes with a FAT32 and a DuffFS volume open: what `sync` has waited for is there, and `host-cuts` finds the second in order wherever it went; the next one who opens them has them put in order, also after a panic and in safe mode |
| `s2-vol-dead`, `s2-vol-error`, `s2-vol-full`, `s2-vol-removed` | a disk that stops answering, a sector that fails in the middle of a move, a volume without room, a stick that is pulled out while somebody copies to it: whoever wants something of it is told why, nothing is lost, and the rest of the system goes on and shuts down |
| `s2-vol-explorer`, `s2-vol-desktop` | cut on one volume and pasted on another in the File Explorer; the Recycle Bin, which takes nothing from another volume, so that deleting there asks first; a program that lies on a slow stick, for which the desktop does not stand still |
| `s2-vol-live`, `s2-vol-no-root` | a computer that does not start any more: its files read from the live medium and saved to a stick; and the prompt that the kernel carries, with the volume of the system beyond use, which copies from one other volume to another |
| `s2-vol-memory`, `s2-vol-race` | everything about volumes that nobody gets, and the memory after a hundred times opening one; two programs that open, check, close and change the same two volumes a hundred times over |
| `s2-vol-it` | the commands about volumes in Italian |
| `s2-stick`, `s2-stick-kinds`, `s2-stick-setting` | a stick plugged in while the system runs: a notice says that it was opened, a click on it shows the files; ejected, pulled out, and at another port it is the same again, under its name and its number. Sticks with an old table, with none, with the name of another, with another system, and an empty one, of each of which the user is told; and the switch in Settings for those who do not want it |
| `s2-stick-pulled`, `s2-stick-move`, `s2-stick-window`, `s2-stick-eject`, `s2-stick-hub` | a stick pulled out while its table is read, while something is copied or moved to it, while a window shows it, which goes back to the disks, while it is checked, while it is being ejected, and with the whole hub: what was under way ends in words, no file that was moved is lost, nobody hears that it can be taken out who should not, and when it is back it is put in order |
| `s2-stick-silent`, `s2-stick-shutdown`, `s2-stick-locked` | one that does not get on, for the user and for a shutdown, which waits for one answer and no longer; one whose switch against writing is on: it can be read, the notices, the properties and `disks` say why nothing can be saved, and nothing gets to it |
| `s1-card`, `-slots`, `-unusable`, `-restless` | a card reader that is empty at the start; cards that come, go and are changed for others; two slots, of which each is a disk of its own; a broken card; a reader that says to every read that its card may have been changed |
| `s1-card-changed-fat32`, `-duff`, `-same-name` | the card is changed in the middle of a copy: the second one is afterwards byte for byte what it was, also if both are called the same |
| `s1-card-locked`, `-locked-silently`, `s1-disks-locked` | cards whose switch against writing is on, with a reader that says so and one that does not; what is put in order is so in memory alone; the program Disks. A program that leaves a hundred files there that it wanted removed does not fill the log |
| `s1-card-encrypted`, `-encrypted-locked`, `-encrypted-silently` | the same with encrypted cards: the key of the first is forgotten when it is changed, a question that is open for its password goes away, and nobody is asked for a password twice |
| `s1-root-locked`, `-silently`, `-late` | DuffOS starts from a stick whose switch is on, one that says so at once and one that says it at the first write, also in the middle of a repair |
| `s1-root-encrypted-silently` | the same with an encrypted disk that keeps its lock to itself: its password is asked for once, though the volume is opened twice |
| `s1-stick-two-tables` | a stick and a disk that were divided anew and still have the older table: nothing on them is opened or changed |
| `s2-stick-system` | DuffOS runs from a stick and a second one comes and goes: the one of the system cannot be ejected, and when it is pulled out the computer can still be switched off |
| `s2-stick-many` | two hundred times in and out, a hundred of them each at another moment: as much memory as before, the same number every time, and no other stick for a program that had the first |
| `s2-stick-it` | what the system says about sticks in Italian, in the dark theme, and the page of Settings with the switch |
| `s2-disks`, `s2-disks-check`, `s2-disks-check-fat32` | *Computer* in the File Explorer, with six disks: a card for each, with its bar or with the reason why it is not open; the keys, the menu, the properties, a click that opens one, the way back, and the picture that closes one, with its hint and a double click on it; dark, too. A check of a damaged DuffFS volume with its bar, what it has found and the repair; and one of a slow disk, whose panel is hidden: the card says how far it is, and the findings come by themselves. All of that with the keys. The repair of a disk with FAT32, whose report lies on it |
| `s2-disks-move`, `s2-disks-desktop` | files from disk to disk: dragged, where they are copied, and moved with Shift; within one disk; pasted, and moved with Ctrl+Shift+V; let go on the card of a disk; deleted on the stick and let go on the Recycle Bin, with the question. The same between a stick and the desktop. The build machine looks at both disks afterwards |
| `s2-disks-picker`, `s2-disks-gone` | the panels for opening and saving a file: up to the disks, one that cannot be opened, one that takes its time, one that is gone the next time. A stick that is pulled out while the File Explorer, Notepad, Pictures, Archive and Peek show something of it, and that comes back; a shortcut to it, which is not taken for a broken one; and Player, whose songs were on it: the list stays, and is played to its end when the stick is there again |
| `s2-disks-two`, `s2-disks-break` | a stick with two volumes, and two programs that have to do with it: *Safely remove* closes all of it, also from the card of a volume that is closed; a check that was begun at the prompt shows at the card and in a folder of that stick, which cannot be taken out meanwhile. And what is broken off: Escape ends a copy, of which nothing is left, and a move, of which the next Paste does the rest; and a stick that is gone behind the question for a name is what the answer says, and not that the name is taken |
| `s2-rights-users` | whose a file is, on DuffFS: Bruno puts things into a folder that is there for all, one that the others may read, one that they may not, a folder that is closed; and Anna gets no further than he has said, neither with the commands nor with a program that tries every way (`faults.app reach`), until she does it as administrator and takes a file over. The build machine looks at what is on the disk (`host-rights`) |
| `s2-rights-alone`, `s2-rights-fat32` | without accounts: a file that nobody changes by mistake, in Italian, and a stick from another computer whose owner is nobody here; and FAT32, which has no place for rights: the log and the prompt say so, Properties do not speak of them, and homes are apart all the same |
| `a9-disks-new` | *Disks* from the Menu, with the keys only: a new disk gets a table, a partition with FAT32 and one with DuffFS; both are open at once, and the programs of another system look at the table and at the volume (`host-verify`) |
| `a9-disks-beside` | a disk with Linux and one with Windows: their partitions have names and cannot be formatted; one is deleted, one made in the free room, and every other sector stays what it was |
| `a9-disks-stick` | a stick that comes while the window is open: formatted although it was open, looked at, given another format, taken out; one with sectors of 4096 bytes and no table |
| `a9-disks-dying` | an image of a disk with places that cannot be read, once stopped and once to the end: what is missing is zeros and stands in a list |
| `a9-disks-ended`, `a9-disks-check-root` | Disks is ended while it has a stick, and the stick is open again; the check of the disk of the system, which is for the next start |
| `s2-vol-claimed`, `-refused`, `-slow`, `-sign-out`, `-locked`, `-gone`, `-table` | volumes that are closed for a program that writes to their disk, and what becomes of them when it has ended, was refused, or the disk is slow, encrypted, pulled out, or has another table now; and when the user signs out meanwhile |
| `i2-install-slow` | Install DuffOS on a slow stick: its window answers while the volumes are being closed |
| `a9-disks-image` | an image made of a stick and written to a larger one; a file that cannot be there, one that does not look like an image, and *Stop*, which leaves nothing behind |
| `a9-disks-mend` | a stick whose first copy of the partition table is damaged: what is on it can be used, and Disks makes that copy again from the second one |
| `a9-disks-refused`, `a9-disks-pulled` | what is never changed: a disk Windows uses together with others, one that is locked, one another program writes to, the one the computer was started from; and a stick that is pulled out while a partition is made, while an image is written, and behind a question |
| `a9-disks-accounts`, `a9-disks-from` | everybody may look, and an administrator is asked before the first change; and the ways to the program from Settings and from the File Explorer, with the mouse, in the dark |
| `a9-disks-it-640x480` | all of it in Italian, dark, on the smallest screen, with the keys. The pictures are to be looked at |
| `a9-backup-fat32` | *Backup* from the Menu, with the keys only: a disk with FAT32, the first backup and a small second one, an older version of a file put back over the newer one after a question; and the files put together again by `gzip` and `sha256sum` of the build machine |
| `a9-backup-choices`, `a9-backup-closed` | what can be chosen: the disk of the system, after a question, how often, other folders; a backup deleted, the settings put back. And volumes that are closed: opened for what is copied from there, and left closed if somebody has closed them while the window is open |
| `a9-backup-partly` | a folder of which a part cannot be read: the backup says that files can be missing, and no older one is deleted |
| `a9-backup-cut`, `-2`; `a9-backup-pulled`, `a9-backup-full` | the power that goes in the middle of a backup, the stick that is pulled out, a disk without room: the backups before it are whole, the user is told, and the next one goes on from there |
| `a9-backup-due`, `-2`, `-3`, `-4`; `a9-backup-told` | over four days: a backup that is due and whose stick is not there, which is said once for each backup that is missing; made without a window as soon as the stick comes; and a disk that comes back formatted, to which nothing is written unasked |
| `a9-backup-damaged`, `a9-backup-rescue` | a piece that is damaged on the disk: found, named, and put right by the next backup if its text is still there; and a system whose own disk is damaged and cannot be written: the backup is made, says that files can be missing, and deletes no older one |
| `a9-backup-accounts`, `a9-backup-rights` | each user has his own and gets at nobody else's; an administrator backs up all of them, after the question of the system; no password in any of them. The rights of files, over a stick with FAT32, and to whom a file belongs that an administrator puts back |
| `a9-backup-encrypted` | backups on an encrypted disk: whoever chooses it is asked for its password; while it is locked, a backup that is due says so once and is made as soon as the disk is open. Nothing of the files can be read on it |
| `a9-backup-sign-out` | Anna signs out in the middle of a backup onto an encrypted, slow stick: Backup ends, the stick is closed clean and locked, the next user finds nothing open, and the next backup goes on from there |
| `a9-backup-two`, `a9-backup-many`, `a9-backup-it-640x480` | another computer with the same name on the disk, and two windows at once; four thousand small files with 512 MiB of memory; and every sentence in Italian, dark, on the smallest screen. The pictures are to be looked at |
| `s2-disks-it`, `s2-disks-it-640x480` | the disks in Italian, light and dark: every kind of card, the menu, the questions, what was found, the hint; and on the smallest screen, with the keys and the wheel. The pictures are to be looked at: no text may be cut off |
| `m9-usb-refused-request` | a device that says it is a mouse and refuses the request that every mouse must take (the request stalls); a USB disk plugged in while the system runs, which holds the same system: what is on it is opened as `DUFFOS 2`, and the files of the one that runs stay where they are |
| `m9-usb-disk-read-error`, `-write-error`, `-timeout`, `-removed` | a USB disk with sectors that cannot be read or written; one that stops answering, and works again after the driver has reset it; one that is pulled out while it holds the root file system |
| `p4-hello`, `p4-prompt-runs-programs` | a program built against the SDK prints from ring 3, reads the file named as its argument and ends with its code; the prompt starts a program by the path of its file, shows what it writes, sends it to a file, says how it ended, ends it with Ctrl+C; the Task Manager lists a program without a window and ends it; a program that still runs at shutdown is ended |
| `p4-twins` | two copies of one program run at once and keep different numbers at the same address; a program starts another one, reads what it writes and waits for it; fifty starts leave no page frame behind |
| `p4-faults` | the modes of `faults.app` (all but `registry`, which is in `p4-registry-programs`, `replace` in `s2-sync`, `notify` in `d8-notify`, `tables` in `k-guards`, `registers` in `k-way`, `level` and `loop-low` in `k-levels-menu` and `k-levels`, `disks` in `i1-disks`, `places` in `k-places`, `hold` in `k-memory-end` and `k-shared-keeper`, `memory-kept` in `s5-lock-no-memory`, `shared` in `k-shared`, `shared-full` in `k-shared-memory`, `libraries` and `libraries-full` in `k-library`, `volumes` in `s2-vol-stick`, `usb` in `b-usb-program`, `sound` in `a9-sound-none`, those about threads in `k-threads-faults`, those about windows in `k-windows-faults`, `k-windows-640x480`, `k-windows-level`, `s5-guard-busy` and `s5-guard-desktop`, and `sse`, which needs a real processor and is in none): the memory of the kernel read, written and run, a null pointer, its own code written to, its own data run, a division by zero, a privileged instruction, a port, a calculation of the x87 unit it had asked to be stopped for, a stack that runs out, a panic, more memory than a program may have, memory that it has given back, bad pointers and unknown numbers handed to system calls, the clock of the computer set by a program that is not of the system, a loop that never ends. Each ends that program with its line in the log, but for what a system call only refuses, and the prompt answers afterwards. The vector registers are every program's to use: two programs keep numbers in them at the same time, and each finds its own |
| `a9-shell-language` | the language of the Command Prompt in the running system: several commands in a line, variables, patterns, decisions, loops over several lines, functions, what a program writes as a value, and Ctrl+C, which gets out of all of it |
| `a9-shell-script` | scripts: one the volume has from the start (`tests/scripts/check.sh`), which checks 21 things on the system itself; some that are written at the prompt; `/Home/.profile`; one in a window of its own; what is said when something is wrong with one; and a window that is closed while a script waits for a line |
| `a9-shell-commands` | every command for files and text once, by `tests/scripts/commands.sh`, which compares what each writes; then, at the prompt, what asks and what waits: the question of `rm -r` with each answer, `tail -f` and `sleep` ended with Ctrl+C; and `zip` and `unzip`, which start Archive |
| `a9-shell-drop` | files whose names have signs in them that mean something on a command line, let go on the window of the prompt: each stays one word |
| `a9-shell-pipes` | pipelines with programs in them, next to commands of the shell and in any order: 30,000 lines through three programs and three commands; files in and out; programs without an end, which are ended when nobody reads them; one Ctrl+C for all of it; variables for programs, and `env`; `prompt.app -c` without a window |
| `a9-shell-jobs` | programs in the background: what one writes while half a line is typed, `jobs`, `fg`, `wait`, `kill`, Ctrl+C for what is in front only, and two that go on when the prompt is closed |
| `a9-files` | files that stay open: places, lengths, times, parts that are kept from others, threads and a second program with one file, and a program that is ended in the middle of a write; on DuffFS, on FAT32, and in the memory |
| `a9-files-held`, `-others` | nobody takes away a file, a folder or a volume while a program has a file open there, and is told which program it is: at the prompt, in the File Explorer and in Disks; while a volume is checked no program is named |
| `a9-files-pulled` | a stick is pulled out while programs have files on it open, also in the middle of a write: each is told at once, and what was open has nothing to do with the stick that comes back |
| `a9-files-rights` | a permission that is taken back while a program has the file open: what is open goes on, and nothing is opened any more |
| `a9-pipes` | a program joined to copies of itself in every way: what fits into a pipe, lines, threads at both ends, hundreds of pipes, megabytes that come back as they were, and a wait for each kind of thing there is |
| `a9-pipes-prompt` | a program that asks something at the prompt: lines with the arrow keys, Ctrl+D, Ctrl+C, and what was typed too early |
| `a9-pipes-net` | a program that waits for the network and for whoever types at the same time |
| `a9-c-library` | a program in C that calls every function of the library, 1,236 checks, and copies of it that end in every way C has. Needs clang |
| `a9-lua` | Lua as a package: installed, started from the Menu and by its name, lines typed for it, scripts, modules, files, the clock with summer time, in a pipeline, `os.execute` and `io.popen`. Needs clang and the sources |
| `a9-lua-suite` | the tests of the authors of Lua, each file by itself and all in one: 31 end as they should, 2 stop at what DuffOS does not have. Needs clang, the sources and the tests |
| `a9-calc`, `a9-calc-it` | the Calculator: a term typed, one put together with the keys, what goes on with a result, the memory, the clipboard, the terms before, an error, angles, whole numbers in four bases, and the kind of calculator, which is there again after a restart of the program; in Italian, dark, at 640x480, with a comma on its key |
| `a9-archive` | archives that other programs have made: unpacked from the menu of the File Explorer, which stays usable, and in the window, all of one or a part; each of the four answers to a name that is taken; the disk looked at from outside at the end |
| `a9-archive-make` | archives made with the menu of the File Explorer, of one thing and of several, and in the window; one added to. `unzip`, `tar` and `gzip` of the computer that runs the scenario look at each of them |
| `a9-archive-accents` | a ZIP from a Mac: what is unpacked has names that can be typed, and nothing that only looks the same is replaced; a letter and its accent are one sign for the caret, the selection and Backspace, and stay what they are to the byte |
| `a9-archive-copies` | what is opened in an archive is a copy, and none stays behind: it goes with the window, also one that a power cut has left; one that somebody has changed, or has saved something beside, is asked about first |
| `a9-archive-cancel` | an archive that takes longer: the small window with its bar, Escape and *Cancel*; nothing half done is left, and one that was there is as it was |
| `a9-archive-prompt`, `a9-archive-it` | Archive at the Command Prompt, without a window: listing, unpacking, making, adding; names that lead out of the folder, lengths that lie, a folder of the system, and a disk that gets full in the middle: none does harm; and all its windows in Italian at 640x480, light and dark |
| `a9-pictures` | Pictures, from the File Explorer on through a folder: larger and smaller, moved, turned; a photograph as the camera was held; the files it cannot show, with a sentence for each; one that moves, which takes the smaller half of a processor; copied, opened elsewhere, looked up, thrown away |
| `a9-pictures-cancel`, `-meanwhile` | eighty million pixels while they are read: the next picture wanted, and the window closed, after which the memory is free again; and keys, questions and other sizes of the window that come while it is busy with one that moves or one that is long |
| `a9-pictures-large`, `a9-pictures-large-it` | photographs for which there is not enough memory: read at a half or a quarter, which the bar says, and says again when somebody looks closer than what was read; in Italian too |
| `a9-pictures-print`, `a9-pictures-print-large` | A4 and Letter as a PDF, turned by the paper and by the user, on a printer with colours and on one without, holes, one that moves; and eighty million pixels where there is memory for one picture of that size only, given up, and printed to the end |
| `a9-pictures-full-screen`, `a9-pictures-full-more` | F11 and Escape, the pointer that goes, next and previous, a question, other windows in front, the Menu, from a maximized window and back; the sign of the camera, and the screen that gets another size meanwhile |
| `a9-pictures-it` | Pictures in Italian at 640x480, light and dark: every kind of picture, the bar with little room, the menu, the questions |
| `a9-pdf-guide` | the PDF Viewer with a document of 26 pages, from the File Explorer on: scrolling, the number of a page typed, the outline, links in it and one to the web, words that are found, text marked, also over pages that were never in view, and copied, the sizes, the menu, the licences in a window of their own, another document in the same window, and a page of which two things cannot be shown |
| `a9-pdf-long` | 2,000 pages: the last one at once, the one page a word is on, and no more than 64 pages marked |
| `a9-pdf-harm` | documents that want to do harm, or are damaged: a page that unpacks without an end, also when it is printed, after which the next document goes to a program of its own; one that is never finished, beside one that is; 400,000 letters in one place; a document whose end is missing, one that is none, and one that is not there |
| `a9-pdf-memory` | a computer with 160 MB: the guide can be read, a plan a metre wide is drawn with fewer dots, and a file that is too large is refused with a sentence |
| `a9-pdf-print` | two pages of the guide printed into a file, of which one lies on its side; the file opened in the PDF Viewer, and read on the build machine; 2,000 pages given up in the middle |
| `a9-pdf-print-missing` | pages on which something could not be drawn: whoever prints is asked first, of three pages about the two that lack something, and a window that is closed in the middle of the question leaves no file |
| `a9-pdf-accents` | two passwords with accents, typed on an Italian keyboard, and a wrong one |
| `a9-pdf-samples` | nine of the documents that the library is tested with, five of them written by a browser, an office program and a library for reports, and the plan at 400 %. The pictures are to be looked at |
| `a9-pdf-open` | "Open with...", a file let go on the window, a folder, which is not taken, and two windows at a time |
| `a9-pdf-it-640x480` | the PDF Viewer in Italian, dark, on the smallest screen: a password, wrong and right, the outline, words that are found, the menus, the licences, and what it says when something is wrong. No text may be cut off |
| `i3-print-notepad` | Notepad prints: the panel with its papers and pages, pages there are none of, the question before a file that is there is replaced, answered with *Cancel* and once with *Replace*; *Cancel* in the panel; at the end the files are read on the build machine: so many pages, on that paper, and how much is drawn on the one whose text the scenario has typed |
| `i3-print-long` | hundreds of pages, given up with Escape and by closing the window, and printed until the disk is full, which is said in words. None of the three leaves a file or takes room, and Notepad goes on meanwhile |
| `i3-print-it-640x480` | the panel, the window that shows how far it is and the questions, in Italian, dark, on the smallest screen and in the smallest window Notepad has. No text may be cut off |
| `i3-printer-settings` | the page *Printers* of Settings, with a printer of the lab: an address where nobody answers, one where something else does, a search that is given up; then the right one, which says itself what it can do, gets a name, becomes the standard, prints a test page and is removed |
| `i3-printer-notepad`, `i3-printer-pdf` | Notepad on printers of the network: a list of thirteen, copies, both sides, colours, no paper in the middle of the document, printers that read other languages, a document that is given up, and all of it in the dark; and the PDF Viewer, whose document goes to a printer that reads PDF as it is, and as pictures otherwise. What the printers have got is read on the build machine |
| `i3-printer-trouble`, `i3-printer-listener` | printers that want a password, have no room, hang up, say nothing, or give an answer that is none or has no end: what the window says of each, and that nothing waits for ever; and one that prints what comes to its port and answers nothing, also without paper |
| `i3-printer-cancel` | thought better of when a printer that takes its time has all of the document: it is told to forget the job all the same, and prints nothing when there is paper again |
| `i3-printer-ipps` | a printer that is spoken to in secret: refused when it has signed its certificate itself, with the address that is left; used when this computer trusts the certificate, also when it has no paper for a while |
| `i3-printer-it-640x480` | the page, the panel and the window of `print.app` in Italian, dark, on the smallest screen. The pictures are to be looked at: no text may be cut off |
| `i3-printer-usb`, `i3-printer-usb-notepad`, `i3-printer-usb-ipp` | a printer on a USB cable, played by the runner: it is in the list while it is plugged in, by the name it gives itself, and is known again by its serial number, or by its port if it has none. Notepad prints on it, without paper for a while, given up, and cut off by the cable, after which the printer is told to forget the half it has. One that speaks IPP says which page it prints |
| `i3-printer-usb-bad` | one that knows only a language of its maker, one that makes no sense, one that only listens, one that always complains; two documents at once |
| `i3-printer-usb-it-640x480` | printers on a cable in Italian, dark, on the smallest screen |
| `p4-damaged`, `p4-not-a-program` | program files that are cut in half, would load code into the memory of the kernel, ask for memory that is writable and executable, or have no note, want an address written into their code, or need a library; one that was built for a newer DuffOS, which is told apart from the damaged ones; a text with the ending of a program. None is started, and the prompt and the log say why |
| `a9-sound-hda`, `-ich9`, `-polled` | sound that is heard, on two controllers for Intel HD Audio and on one that has only a line to interrupt with, in a start with `acpi=off`. The first of the three has one program and two at once, one that ends before its sound does and one that is ended in the middle, other rates, the volume of everything, and a shutdown while something plays; the second a controller beside it that nothing is connected to |
| `a9-sound-none`, `a9-sound-safe` | a computer with nothing to play on, and safe mode, which leaves the drivers for sound out, that for loudspeakers on USB among them: programs play all the same, it takes as long as it would be heard, and they are told that nobody hears it. A program that is late, crashes, is ended, or asks for what cannot be; and eight sounds and no more |
| `a9-sound-gone`, `a9-sound-panic` | two controllers that break in the middle of a sound, one after the other, after which nothing is heard and everything goes on; and a panic in the middle of one, which has to stop the controller |
| `a9-sound-panel` | the sign of the sound in the taskbar and its panel, on a computer with two outputs: louder and softer with the wheel, the slider and the keys; the keys that keyboards have for the volume, which show it for a moment and take nothing from whoever types; silence; the other output; all of it there after a restart |
| `a9-sound-settings`, `a9-sound-it-640x480` | the page *Sound* of Settings in both themes: the output, the slider, silence, and the test, which is heard at the left and then at the right; panel and page in Italian, dark, on the smallest screen |
| `b-usb-sound`, `b-usb-sound-alone`, `b-usb-sound-chosen` | a loudspeaker on a USB port beside a controller for Intel HD Audio: it plays when it is plugged in, the tone goes on at the line output when it is pulled out in the middle, and comes back with it; on a computer that has nothing else to play on, behind a hub; and what the user has chosen, which plays whenever it is there |
| `b-usb-sound-busy` | a headset of the lab that takes most of a second for every answer and has keys whose lights nobody can set: the line output goes on until it can begin, and while its volume is changed nothing is missing in what it gets |
| `b-usb-sound-again`, `b-usb-sound-panic` | a hundred times in and out while something plays, and no memory is gone; a panic while it plays: silence after some hundredths of a second |
| `b-usb-lab-headset` | headsets with a clock of their own, by both versions of the specification, a little too fast and a little too slow: none runs dry or gets too much, and the tone has the right pitch. And some that lie about their clock, refuse everything or do not answer |
| `b-camera` | *Camera* with a camera that films coloured bars: every size and every kind of picture that it sends, like in a mirror and not; the sign in the taskbar, and whose it is; a picture taken, and shown by Pictures; the camera off with the window |
| `b-camera-trouble` | what the window says when there is no picture, each followed by a good camera, which it shows by itself: none there, pulled out, taken by another program, pictures nobody can read, rubbish, nothing, one that agrees to nothing, one that loses packets |
| `b-camera-two` | several of them, at 480 Mbit/s and in bulk, one with a second eye for the dark: the one that was chosen is found again; and Space, held for three seconds, takes one picture |
| `b-camera-lock`, `b-camera-it-640x480` | the sign at the upper right while the screen is locked; and all of it in Italian, dark, on the smallest screen. The pictures are to be looked at |
| `a9-player` | Player, listened to: from the File Explorer into the window, four short songs of its four kinds one after the other, stopped, gone on, back and forth in the list and in a long one, with the keys, the mouse and the keys for music; the list played again, one song played again, softer than the rest |
| `a9-player-pulled` | the stick with the songs is pulled out while one plays, tried again without it, and put in again: one song is named, none is marked, and in the end all of them are heard |
| `a9-player-broken`, `a9-player-odd` | what cannot be played, each with its sentence and a sign in the list, and passed over among others: a letter that is called like a song, files without sound in them, one that is not there; what is cut off, damaged or lies about its length is played as far as it goes. And what nobody expects: an Ogg that says it lasts a million years, a wave slower than anything that can be played, a disk that takes seconds, the same file twice, a folder that changes |
| `a9-player-busy` | an MP3, an Ogg and a FLAC beside a program that computes without a rest: no gaps, and the window answers |
| `a9-player-second` | a second song opened from the File Explorer while Player is there with the first: its window comes to the front and plays the second one |
| `a9-player-it-640x480` | Player in Italian on the smallest screen, light and dark: nothing open, a cover, a list longer than the window, the menu, the sentences. No text may be cut off |
| `k-old-programs` | three programs of 0.6.0, as they were released (`tests/frozen`), put on the volume and started on the system of today. They are from before there were permissions, so the user is asked once about each that wants something, and from then on it goes on as ever: `hello.app` with its files, its code, two copies at once and the registry; `faults.app`, whose errors have the numbers and whose ends have the reasons they had; `notepad.app` with a file, the mouse, a menu, the clipboard, its window at full size, the panel that chooses a file and the question at the shutdown. Where it fails, the system has broken the promise about its contract, and the system is what has to be put right |
| `k-places` | a program is somewhere else each time: twelve copies of Faults with their code, their memory and their stacks, two of Hello at the same time; it calculates, uses threads and starts others as ever; what the system says of one that it ended, with the address in the file; nothing is left of a hundred of them |
| `k-memory-back` | large pieces of the memory of the kernel come back: files of 8 MiB written in one go, and windows that come and go fifty times, on a computer with 128 MB |
| `k-memory-window`, `-menu`, `-given`, `-aside` | little memory or none: a window of 9 MiB for which another program would have to go is refused; the Menu opens with 300 programs in it; a program that was given 400 files is told that there is no memory; of two that want 3 MiB at the same moment one is told so, and nobody is ended |
| `k-memory-end` | the memory runs out: a program has taken all it gets and uses it in two threads, and the kernel goes on taking. The system ends that program, says so, and there is room for the next one |
| `k-memory-refused` | the kernel is told that there is no memory, from the hundredth request on, large or small, and then one time in twenty, while programs with windows and threads come and go and files are written and read: some of it works, some is refused in words, and nothing ends in a panic |
| `k-memory-refused-duff` | the same with the system on a DuffFS volume, whose driver asks for memory in the middle of its changes: a file is there whole or not at all, the volume is never said to be damaged, and the build machine finds on it in the end what was written |
| `k-shared` | what never changes in a program is in memory once: copies of Faults that end by themselves, by a mistake and by force while the first one uses the same pages; two that start at the same moment; three programs one after the other in the same file; one that shares nothing; what a copy takes, and how long it takes to start; two Notepads, and what the Task Manager says of them |
| `k-shared-memory` | the memory runs out at every page in turn that the start of a copy needs (`copies.app`, which is as small as a program can be), on a computer with 96 MB, and nothing is lost |
| `k-shared-keeper` | the memory runs out with two Pictures open and a Notepad, which has less than the first of them: Notepad goes, because the code of the two Pictures would stay |
| `k-shared-keeper-last` | the same with one of the two Pictures closed before: the other one goes before the Notepad, for all that it has would come back now |
| `k-swap` | three programs with twice the memory there is (`option swap`): what they have not used goes to the disk and comes back, and every page is what it was. The Task Manager shows it, and the disk has nothing on it but noise afterwards (`host-swap`) |
| `k-swap-way`, `k-swap-slow` | the same on a processor that needs separate page tables; and on a slow disk, where one program waits for its pages and the pointer, the windows and the prompt do not |
| `k-swap-short`, `k-swap-too-large` | the kernel takes the memory itself, more than programs can make room for, and those that are left go on with a few pages each; and a program that is larger than what others can give back, which is answered after a moment |
| `k-swap-most`, `k-memory-most` | two programs exchange their pages all the time, or one has all the memory there is for programs, and the kernel takes the largest piece it can: nobody is ended for the few pages of tables that come on top |
| `k-swap-behind`, `-gone`, `-slow` | pages are missing, and there is room for them on a disk that takes its time: the program is not ended meanwhile; it goes if the disk does not answer any more, or is so slow that twelve seconds are not enough |
| `k-swap-full` | the same with every place on the disk taken: nobody waits, and a program goes at once |
| `k-swap-read-error`, `k-swap-write-error`, `k-swap-gone` | a place that cannot be read, which ends the program whose page it was, and the user is told why; one that cannot be written, after which nothing more goes to that disk; and a disk that stops answering altogether |
| `k-swap-panic` | a panic while memory is on its way to the disk, where the report goes too; the next start has another key and does not look at what is there |
| `k-swap-none`, `k-swap-no-header` | a disk without such a partition, as every installation from before; and one that is no swap of DuffOS although its type says so, which is not touched |
| `d8-settings-swap`, `d8-swap-it`, `d8-swap-it-640x480` | swap turned off and on again on the page "About" of Settings, from the next start on; what Settings, the Task Manager and the desktop say about it in Italian; and that page with swap and four processors, the most lines and buttons it can have, on the smallest screen. The pictures are to be looked at |
| `k-library` | the library `tls`: names that lead nowhere, four threads at once, a file read over its code and over its table, what it takes in a second program, two programs that end by a mistake inside it, hardly any memory left; its file replaced while a program has it, and a file there that is no library |
| `k-library-https` | the library is opened with the first encrypted address and not before; the second program finds its code in memory; without the file, with an older one and with something else in its place, what is not encrypted is fetched all the same, and the words for the rest say why, also in Italian |
| `p4-registry-prompt`, `p4-registry-programs` | `reg` stores, lists and removes values; every change is in the file of its branch at once and there again after a restart; a branch that holds nothing has no file. A program keeps values under `apps/<its id>`, waits for a part of the registry to change, and can change nothing that is not its own |
| `p4-registry-desktop`, `p4-registry-takeover`, `p4-registry-damaged` | what the prompt changes in the registry the taskbar and the desktop follow at once, and Settings shows it; the settings file of 0.3 is taken over at the first start, once; a registry written badly by hand, values the system cannot use, and what a change that was cut short left behind |
| `p4-window-fault` | a program with a window that does what a program may not do, or gives up, takes only its own window with it: the notice on the desktop, the line in the log, and everything else going on |
| `p4-file-kinds`, `p4-program-files` | a text file opens in the program the registry names; "Open with" and the box that makes the choice the usual one; an unknown ending and a name without one get the chooser; a program in `/Home` starts by double click and shows the picture it draws; a text named `.app` and a program named `.txt` are refused with the message |
| `p4-menu-registry`, `-2` | one key puts a program into the Menu and takes it out again; keys that name no program are said once and left out; after a restart from the same disk the program is in the Menu from the start |
| `p4-install` | a double click on a package starts the Installer, which says what is in it, that nobody has signed it, and asks; the program is in `/Apps/Clock` and in the Menu, starts from there and keeps a value in the registry; the newer version is installed over it after a question, and finds that value; Settings lists it with its version and its size and takes it off, and neither a file nor a key of it is left |
| `p4-install-more` | several packages opened at once: they wait for the one window, which says how many; a damaged one in between, the same one twice, "Next" pressed twice |
| `p4-install-refused` | packages with a byte of the program changed, with a file named `../../Home/planted.txt`, cut in half, that are a text, that say another name than their program, or that do not exist; a package named `.txt` and a text named `.duff` in the File Explorer; a good package on a volume with less room than it needs; and a copy of the Installer, which is not the Installer. Each is refused with its reason, and no folder and no key is written; with the room back, the same package installs |
| `p4-install-cut`, `-2` | the machine is switched off while the Installer copies a file of 8 MiB; the next start undoes the installation with a line in the log, nothing of it is left, and the program installs afterwards |
| `s5-signed`, `s5-signed-trust`, `s5-signed-wrong` | packages that somebody has signed: the Installer says who, and from then on only the same maker replaces the program. "Trust this maker from now on", with a name of the user's choice that cannot be one of the system's. Signatures that are wrong, one of two, one made for something else, and files in `/System/Keys` that say what they may not |
| `s5-signed-ordinary` | an ordinary build does not know the maker of the tests |
| `s5-signed-users-more` | two packages in one window, opened by somebody who is no administrator: Anna is asked about each of them |
| `s5-signed-users` | Bruno, who is no administrator, trusts a maker with the program he installs: the system asks once for both, and says so. Left, it has changed nothing; allowed, the next package of that maker is known, and the log says who has installed it |
| `s5-signed-it`, `s5-signed-640x480` | the four faces of the Installer in Italian, light and dark, and on the smallest screen with the longest name a maker can have |
| `i4-needs`, `i4-needs-it-640x480` | a program that needs another one, or a later system: refused as long as that is missing or too old; the other one replaced by an older version, or taken off in Settings and with `uninstall`, where whoever does it is told who needs it, and a script needs `-f` |
| `p5-empty-start` | the start of a released system: no window, and the lines of the log that say so; a Command Prompt from the Menu by keys takes a command; Notepad by a double click on its icon; shutdown from the Menu with a program running, and, after a second start, with none |
| `p5-desktop-icons` | the icons of the desktop, drawn by the program Desktop from the folder `/Home/Desktop`: the seven of a new desktop; marked by a click and by the arrow keys; opened by a double click, by Enter and from the menu of the right button; a file made at the prompt in the folder appears and goes when it is removed, and the others keep their cells; hidden and shown from the menu of the desktop and in Settings; another colour; a click on the background and Ctrl+Alt+D take the keyboard from a window, and the windows come back; the places as the registry keeps them |
| `p5-shortcuts` | shortcuts written at the prompt: to a program, to a folder, to a text, to a file that is not there, one that says nothing, a text that is called a shortcut and a shortcut that is called a text. Each opened on the desktop and in the File Explorer, with its picture, its properties and, where it cannot be opened, the message that says why; the one that leads nowhere offers to be deleted, and is kept; the file that was missing is made, and the shortcut to it is a good one in both programs at once |
| `p5-desktop-old-volume` | a volume without the folder of the desktop and without that of the Recycle Bin, as 0.4 left it: the next start makes both, with the seven icons and a line in the log for each; an icon that is removed afterwards stays removed over another start |
| `p5-desktop-fault` | the Desktop ended from the Task Manager and by a fault (F12 in a test build): it is started again and the icons are back; the fourth end within a minute is the last, with the line in the log and the notice; the windows, the Menu and the shutdown go on without it |
| `p5-desktop-640x480` | the desktop on the smallest screen, by keyboard: the seven icons in two columns of four, the arrow keys from one column to the other, Enter, Ctrl+Alt+D and the windows back; eighteen files more, which is one icon more than this desktop has cells: the log says so, and the menu of the desktop says how many are not shown |
| `p5-select-keys` | the icons chosen and moved with the keys: the arrow keys, a letter to the next icon that begins with it, Ctrl and the arrow keys with the space bar, Shift and the arrow keys for a run, Ctrl+A and Escape; Shift+F10 for the menu of the desktop, of one icon and of several; Enter opens two folders in two windows; Alt and the arrow keys move one icon and two together, past an icon that stays, and not past the edge; a folder by Ctrl+Shift+N and a text file from the menu, each named where it stands; Ctrl+X, Enter on a folder and Ctrl+V there; Shift and Delete with their question, answered both ways; the files as they are on the disk afterwards |
| `p5-select-mouse` | the same with the mouse: a click, Ctrl and a click, Shift and a click, a frame drawn on the empty desktop, alone and with Ctrl; the menu of the right button on an icon that is not chosen, on one of several that are, and on the background; one icon dragged to another cell, two dragged together, a press with a pointer that hardly moves, a drop where it came from and onto an icon that takes nothing; a folder made where the menu was asked for; icons dragged onto a folder and onto a shortcut to a folder; a double click, and a click on the background that takes the keyboard from a window; the files as they are on the disk afterwards |
| `p5-desktop-places` | the places kept: icons moved by dragging and with the keys, the registry with the cell of each, a restart after which they stand as before, a file and a folder made at the prompt that take free cells and move nothing; "Sort by" in the menu of the desktop, with "Name" and with "Kind"; three icons put far out and the screen set to 800x600 for the next start |
| `p5-desktop-places-2` | that next start, on the disk the scenario before it left: the icons whose cells this screen does not have stand in the nearest free ones, and the registry still holds their places; one is moved here and keeps the new place; back at 1280x800 all the others stand as before |
| `p5-desktop-files` | files and folders on the desktop itself: a folder and a text file made from the menu and named in place, a third by Ctrl+Shift+N; another name with F2 and from the menu, Escape; a name that is taken and one that cannot be used, each with its message; three things copied and pasted beside themselves, pasted from the menu where it was asked for, cut and pasted into a folder, dragged into a folder, and one that has a namesake there, which stays; two deleted for good after one question; the properties of one thing, in a window that grows to its lines, and of several together; the folder as it is on the disk afterwards |
| `p5-explorer-several` | several things at once in the list of the File Explorer: Ctrl and a click, Shift and a click, Shift and Ctrl with the arrow keys, the space bar, Ctrl+A; the menu of the right button for all of them; their properties together; three copied and pasted beside themselves, three moved to another folder, two texts opened in two Notepads, five things deleted for good after one question that names the first three and counts what the folders hold; the folders as they are on the disk afterwards |
| `p5-bin` | the Recycle Bin: an icon deleted on the desktop with the Delete key, a folder with what it holds and files deleted in the File Explorer, none with a question; Shift and Delete, and a file under `/System`, each for good after the question; a shortcut that leads nowhere, which offers to go to the bin when it is opened, in the File Explorer and on the desktop; the list of the bin with where each thing was, two files of one name side by side; nothing in it opened, named or made; a folder brought back with what it holds, a file to a folder that is gone, a folder to a name that is taken (both answers), two files together each to its own folder; two things deleted for good from the menu; three files deleted together and the bin emptied from the menu of its list (both answers); three icons dragged onto the bin; the bin emptied from the menu of its icon (both answers), and the picture of the icon each time; the records read at the prompt, and the disk image afterwards |
| `p5-bin-full` | a volume filled to the last piece, as `m7-disk-full` fills it: Delete in the File Explorer asks whether the file is to be deleted for good, because the bin has no room to write it down, and "Cancel" leaves it; "Delete" deletes it; the same question on the desktop, through Message; with room again, Delete goes to the bin; nothing of the attempts is left in the bin on the disk image |
| `p5-bin-leftovers`, `-2` | what a cut of the power leaves in the bin, made by hand at the prompt: a folder without a record, a record with an empty folder, a record alone, a thing without a record, a thing with half a record, a thing as it should be, a folder that is partly gone, and two things that are nobody's; a restart, and the line of the log that says what was tidied; the list, with "Not known" for the two without a record; one of them brought back to Home. The second start says what it still keeps; the other thing without a past is brought back, the folder deleted for good, the last thing restored to its place, and the bin is empty on the desktop and on the disk |
| `p5-shortcut-install` | a program on the desktop: Clock installed from a prompt that the Menu opened, with the box "Put a shortcut on the desktop" ticked as it comes: the icon in the first free cell, with the picture the program draws, and the text of the shortcut, which names the program; a double click starts it; the shortcut copied to Documents; the newer version over it, whose question has no box, and the same icon starts the newer one; uninstalled in Settings, whose question says that the shortcut goes too: the icon is gone, the copy in Documents has a warning and says that the program is not there; installed once more with the box cleared by Shift+Tab and the space bar: no icon. The disk image afterwards |
| `p5-shortcut-make` | shortcuts made by hand: "Shortcut on the desktop" in the File Explorer for a text, a folder and a program of the system, the last called "Notepad 2" because "Notepad" is there; "Put on the desktop" in Settings for a program that was installed without an icon; two texts copied and "Paste shortcut" in the menu of the desktop, one of them with a number; three of the seven icons deleted and "Put the standard icons back", which writes those three and, pressed again, finds none missing; a shortcut that was made opened; every shortcut read on the disk image afterwards |
| `p5-drag-explorer` | files dragged between two File Explorers and inside one: a file moved into the folder the other window shows, and copied there with Ctrl held; three chosen with Ctrl and dragged together onto the row of a folder; one onto a place at the left, one onto the Recycle Bin there; a name that is taken, refused with the words Paste has for it; a thing let go where it came from, a folder on itself and in a window that shows a folder inside it; Escape on the way, with two rows chosen before and after; a list of twenty that moves at its upper edge until the folder at its top, which was out of sight, takes the file; the disk image afterwards, with the record of the bin |
| `p5-drag-desktop` | between a File Explorer and the desktop: a file let go on the empty desktop, whose icon stands in the cell under the pointer; an icon dragged into the list; a file onto the icon of a folder, of the Recycle Bin and of Notepad, which starts with it; a file let go on the desktop with Ctrl held, which is copied there and stays in its folder; an icon of the desktop dragged to another cell, which the system carries now; a file dragged out of a File Explorer that shows the folder Desktop, whose icon goes to where it is let go; a restart, after which the icon is where it was put; the disk image afterwards |
| `p5-drag-programs` | onto other programs: onto the Command Prompt, where the path is written behind `cat ` that was typed, one with a blank in quotes, and Enter shows the file; onto Notepad, which opens the file, and asks first when there are changes that are not saved, with each of its three answers; two files together and a folder, which Notepad does not take; onto Settings, which takes nothing and goes on working; the disk image afterwards |
| `p5-drag-windows` | windows reached on the way: with a file carried, the pointer rests on the taskbar button of a window that is covered, and of one that is minimized, and the window comes to the front and takes the file; a button that stands for two windows shows their pictures, and resting on one brings that window; pictures of the panel beside the pointer with each of its signs, for a move, a copy and nothing; Alt+Tab on the way, which calls the drag off, and a click afterwards that selects a row |
| `p5-desktop-still` | the Desktop reads and draws nothing while a program writes four hundred files elsewhere, copies and packs |
| `p5-desktop-cancel`, `p5-desktop-cancel-it`, `p5-desktop-stopped`, `p5-desktop-paste-slow` | the window with the bar: a copy cancelled with the mouse, a move with Escape, a shutdown meanwhile; a stick pulled out while a folder is taken away from it; deleting and emptying the bin stopped; what is pasted is what was copied when it was asked for |
| `p5-drag-busy-disk` | a file held over the icon of a folder while another program writes onto the desktop: the icon stays marked, and takes the file |
| `p6-net-boot` | the network at the start and at the shutdown, on a machine with an 82540EM in the lab: the adapter found with its address on the cable, started, the stack with the name of the computer, the link, the address from the DHCP server, the clock set from the time server, each a line of the log in this order before the desktop; the lab saw the name `duffos`; the taskbar's clock begins with the time of the network; `ipconfig /all`; at the shutdown the two lines of the network after the programs and before the input; no warning |
| `p6-net-e1000e`, `p6-net-82545em` | the same start with the other two adapters, an 82574L, which interrupts by message, and an 82545EM, which does by its line, and a ping that the gateway answers |
| `p6-net-unknown-adapter` | a virtio adapter and an AMD PCnet: each named in one line of information with its numbers and "it is not used"; the system starts as without an adapter, the commands say that there is none, and nothing warns |
| `p6-net-cable` | the cable pulled: the address given up, `ipconfig` and `ping` say that there is no cable; put back: the DHCP server asked anew, the address again; pulled under a connection that `knock` holds: the connection ended and the program told |
| `p6-net-dhcp` | a DHCP server that is silent at the start: the system starts, says that no address has come, and warns after ten seconds; the address once the server answers; a lease of twenty seconds renewed after half of it, with the line of the log and the request in the notes of the lab; the server silent until the lease has run out, the warning, and the address again |
| `p6-net-user` | QEMU's own network with the adapter `cargo xtask run` and the QEMU package use: 10.0.2.15 from 10.0.2.2; closed as it is here, QEMU names neither a gateway nor a name server ("no gateway; no DNS server" in the log, `none` twice in `ipconfig`), the log warns once that there is no name server to ask for the time, and `nslookup` says the same; 10.0.2.2 answers four pings all the same and is in the list of `arp` |
| `p6-net-time` | the clock of the machine set to 10:54 and the time server to 09:00 UTC: the line of the log with the zone +02:00, told by the two clocks; the taskbar shows 11:00 (the desktop says what its clock shows when it jumps); the switch off brings 10:5x back, on again 11:0x; a zone set in the registry (+05:30) gives 14:3x; a time server named in the registry is looked up and, silent, costs one warning while the clock goes on |
| `p6-net-programs` | the sample `knock`, a program outside the kernel: a line to the lab's echo and back over TCP by name and over UDP by address; `knock listen`, to which the lab connects, and after which the port is refused; a port nobody listens on ("refused"), an address nobody has ("no answer"); a connection held and ended with Ctrl+C, and one held by a program that reads through a null pointer: each time the kernel closes the socket with a line of the log, the lab sees the connection go, and `netstat` shows nothing; the ninth socket of a program refused |
| `p6-net-commands` | the commands at the prompt: `help` lists them; `ipconfig`; `ping` by address four times, by name twice, to an address nobody has, to a name nobody knows, and with `-t` until Ctrl+C; `nslookup` for a name, an unknown name and an address; `arp` with the lab's address on the cable; `curl` to the screen, in pieces, into a small file and into one of 300 KB, with 404, `ftp://`, an unknown name, a refused port and a server that does not answer; `netstat` from a second prompt while `knock` holds a connection in the first; after the shutdown the two files are read on the disk, the large one byte for byte |
| `n-net-curl` | `curl` and servers that do not simply send what they are asked for: one that sends on, two that send on to each other for ever, the head alone (`-I`); a file that is cut off twice and gone on with (`-C`), compared byte for byte in the end; one that has changed in between, which comes from its beginning; what was there under the name of a file, which stays until the new one is whole |
| `n-net-web` | the same for a program, with the module `web` of the SDK (`knock.app page`): a page into memory, one that is longer than the program allows, a file that is cut off and gone on with, and errors with the name of the server in them |
| `n-net-given-up` | whoever has a program wait for the network gives it up: while a name is looked for, a computer connected to that says nothing, a server that has begun falls silent. Nothing of it stays behind |
| `n-net-https` | encrypted connections of a program: the certificate of the lab not trusted, then trusted through `/System/Certificates`; TLS 1.3 and 1.2; a certificate that has run out, is not good yet, is for another name, for signing others, not for a server, too short, or sent in the wrong order, each refused in words; a server that has signed for itself; no way from an encrypted address to one that is not; two connections at once; a clock that says 2019 |
| `n-net-curl-https` | the same with `curl`: a page, its head, a file that is cut off without a goodbye and gone on with, a certificate that has run out, in English and in Italian |
| `n-fw-ask` | the firewall asks: a server by its name, before a name server hears of it; the same one again, also after a restart, without a question, and another one with one; a number that no name has led to; a program that has another one go; nothing in the log about where |
| `n-fw-answers` | *All of the Internet* and not the devices at home; *No*, three times, and then no question any more; *Only until it ends*, and the program once more |
| `n-fw-home` | a name that is allowed and leads to a device at home, which is asked about anew; such a device by its address; one address with two names, one allowed and one refused |
| `n-fw-back` | a rule taken back while two connections stand: one ends; `firewall end`; everything blocked and back, with the address of the computer; the mode in which nobody is asked |
| `n-fw-full` | sixty-four rules and one more: it holds until the program ends, and a notice says so, once |
| `n-fw-old` | Knock as it was made for DuffOS 0.6.0, before there were permissions; a program that names its servers in its note |
| `n-fw-users` | Anna's rules and Bruno's; a rule of an administrator for everybody; nobody is asked while the screen is locked; the mode takes an administrator |
| `n-fw-safe`, `n-fw-it` | safe mode, where nobody is asked and nothing is remembered; every question in Italian |
| `n-fw-in-ask` | the way in: the three answers for a program that waits for others, the question about the network after the first yes and not again, a machine of another network kept out |
| `n-fw-in-public` | in a public network not one frame goes out for whoever knocks, by TCP, UDP or a ping, at a closed port or an open one, while the computer gets its address, names and time; at home the same is answered; the cable out and in |
| `n-fw-in-back` | the rule goes, the network becomes a public one, the router is another one: each time with somebody connected, who is sent away |
| `n-fw-in-datagrams` | datagrams by a rule, and as answers for two minutes and no longer |
| `n-fw-in-users` | a user who is no administrator is not asked about the network; an administrator says at the prompt what it is; the locked screen |
| `n-fw-in-flood` | two times twenty thousand frames of nonsense, eight thousand a second: a connection that stands stays, new ones can be made, and what is written down has an end |
| `n-fw-in-it-640x480` | the questions about the way in, in Italian on the smallest screen |
| `n-fw-page-programs` | the page *Firewall*: programs and their rules, a switch, a server typed in, something that is none, sixty-four rules, a program without the permission, `curl` blocked and then refused at the prompt; with the keys and with the mouse |
| `n-fw-page-connections` | a connection ended from the page; the marked line stays where it is while others come and go; what was kept out is allowed, and the program gets through |
| `n-fw-page-nothing` | nothing to show, no network, and everything blocked from the page; the sign in the taskbar leads there |
| `n-fw-page-users`, `-ways`, `-it-640x480` | the page on a computer with two users; the ways to it from *Permissions*, *Network* and a notice; all of it in Italian on the smallest screen, dark and light |
| `n-fw-install`, `-it-640x480`, `-catalogue` | the servers of a program in the Installer, sixteen of them with long names on the smallest screen, and in *Programs and Updates* before anything is fetched; with a newer version what is new |
| `n-six-address` | a router that speaks IPv6: the address made of what it says, `ipconfig`, names in both kinds, an old program that is told the old kind only, the same address after the next start, and a secret that no program can read |
| `n-six-router-leaves` | the provider gives another network, the router leaves and comes back, a router that wants addresses to be asked for by DHCPv6: the network stays the one at home, and names are found all the time |
| `n-six-cable` | the cable out and in; addresses that somebody else has; the switch in the registry |
| `n-six-only` | a network with IPv6 and nothing else, and an address set by hand without a gateway: which network it is, and that it can be made one at home |
| `n-six-way-in` | nobody gets an answer over IPv6 in a public network; at home the neighbours do and the Internet does not |
| `n-six-rubbish` | advertisements in which one thing is wrong, a flood, and a router that announces hundreds of networks |
| `n-six-programs` | programs by name and by address, with connections and datagrams; an address that is silent, after which the other kind is taken; a tunnel that loses long packets, with a page of 200 KB and a line of 2 KB through it; an old program; web addresses in brackets; the commands; the switch off |
| `n-six-doors` | a server that hears both kinds, at home and in public, with one question; datagrams answered from the address they were sent to; an old program, which nobody reaches over IPv6 |
| `n-six-firewall` | one no and one yes for all addresses of a name, a name that leads home, other ways of writing an address that is blocked, an answer that is taken back, "Block everything" with no packet out |
| `n-six-one-goes` | the addresses of one kind come, change and go, and what is open over the other kind stays; nobody is asked about a server to which there is no way |
| `n-six-settings-640x480` | the question, the pages *Network* and *Firewall* and the prompt with long addresses on the smallest screen, in both languages: 17 pictures, which are to be looked at |
| `p6-net-renew` | `ipconfig /release`: the lab is told, the computer has no address and says so; `ipconfig /renew`: an address again; a renewal with an address, which keeps it; an address set by hand in the registry: in use at once, `ipconfig /all` names where it is from, `/renew` and `/release` say that there is nobody to ask, a ping by name; back to the DHCP server; a value that is no address, passed over with a warning; and a renewal nobody answers: the address lost after twelve seconds, with the warning, and the command says that nobody answered |
| `p6-net-commands-offline` | a machine without an adapter: one line of information in the log; each of the six commands, and `knock`, says that there is no adapter and does nothing; no line of the network at the shutdown; nothing warns |
| `p6-net-no-adapter` | the same machine on the desktop: the sign of the taskbar says "No network adapter" when the pointer rests on it, a click opens Settings on the page "Network", which shows that there is none and offers no renewal, and the box of the Task Manager says "no adapter" |
| `p6-net-taskbar` | the sign beside the clock on a machine of the lab: what it says with the pointer on it when connected, with the cable out, while a DHCP server that is silent is asked, and after the address was given back; a click opens Settings on the page "Network"; with Settings on another page, a click brings that page and no second Settings |
| `p6-net-settings` | the page "Network" with the keyboard, whose Tab goes from the top down: what it shows; Renew, and its sentence in the place of the lease; the switch off, which opens the four fields with what the computer has; an address that is none and one that stands for the whole network, each refused with its sentence; a good one, in use at once (the log, the lab, which is now asked from the new address, `ipconfig` and a ping); the switch on again; a name of the computer that cannot be one, and one that can, which the DHCP server hears; the time from the network off and on; the registry with what was set |
| `d8-settings-network-640x480` | the page *Network*, higher than the smallest screen: it scrolls with the keys, the wheel and its bar, and nothing is painted over its name |
| `p6-clock` | Clock 2.3.0 installed and started from the Menu: the page Clock with the seconds, H, the dial switched on; an alarm made with the keyboard (a minute later than offered, a name, Snooze 10 min), opened again and left with Escape; a timer set from 5 minutes to 3 seconds with the arrow keys, which rings and is answered with OK; the stopwatch with three laps, stopped and set back; every window put away, and the alarm rings: the window of Clock comes to the front by itself ("focus 3 Clock"); Snooze; the alarm that rang once is off; the registry keeps `hours`, `dial` and the alarm |
| `p6-clock-sound`, `-locked`, `-time` | the runner listens: a timer and alarms that are answered, that nobody answers, with the sound off, behind other windows and through the locked screen; and what becomes of an alarm when summer time begins or ends, when the clock is set on or back, and while the computer was off |
| `p6-registry-user` | the branch `user`: what somebody has set for himself, beside the setting of the computer it takes the place of |
| `p6-registry-editor` | the Registry Editor with the keyboard: in the Menu below the Task Manager; with nothing stored, the settings of the system show with their defaults, the language first and then the look; the date of the taskbar switched off and saved (the log says so), then deleted after a question, and its default shows again; words looked for in the whole registry, and the time zone found that way changed; in the branch `apps`, a line without "=" refused, a number made, a number that is no number refused, Escape, a right one saved, and the value deleted with its folder; what `reg set` and `reg rm` at the Command Prompt change shows in the window by itself |
| `p6-net-task-manager` | the box of the network in the Task Manager: connected; counting while `curl` fetches 2.5 MB; "no cable" with the cable out and "connected" again; the task `network` in the list; the file compared byte for byte on the disk after the shutdown |
| `s2-sync`, `-2`, `-3` | what outlasts a power cut: a file that a program puts in the place of another one and waits for (`faults.app replace`), and is refused where the files are the system's; `sync` at the prompt, for everything and for one volume; a value of the registry; the machine switched off right after the last of them. Then a start that checks the volume, finds nothing to put right and changes nothing, switched off again; then one that has nothing to check |
| `s2-settle`, `-2` | half a minute after the last change the volume is marked as clean, and the machine switched off without a shutdown: the next start checks nothing. A change right before a shutdown is marked as clean by that |
| `s2-usb-disk-removed-busy` | the USB disk with the root file system pulled out in the middle of a request that hangs: it ends at once and with the right reason, whatever wants the disk afterwards fails without waiting, and the system can still be shut down |
| `b-irq-msi`, `b-irq-msi-x` | the 82574L interrupts by message, once in each of the two ways: asked for one interrupt at the start, looked at no more after that; an address, a ping; at the end the interrupt is given back, and the log says how many came |
| `b-irq-none` | an adapter with nothing but an interrupt line (82540EM), in a start with `acpi=off`: the log says that it is looked at instead, and the network runs |
| `n-net-asleep` | an adapter that was left asleep (`sleeping-adapter`): it is woken, the log says so, and the network runs, also after a restart |
| `b-irq-lost` | the messages of the adapter do not arrive (`lose-messages`): a warning that says so, the adapter looked at, and the network running |
| `k-forget-pages` | the interrupt with which one processor asks another to forget a page, tried by the first one on itself; programs that come and go without a frame getting lost; how many pages were taken away, in the log of the shutdown |
| `k-lock-twice`, `k-mutex-twice`, `k-lock-order` | a lock of the kernel taken twice, of both kinds, and two taken in both orders: each a panic that names the lock and the place, and no machine that stands still |
| `k-log-order` | the test of the log at the start; several programs that write at once, line by line; a panic while one line is half on the serial port and another one waits behind it: both are there before the report |
| `k-log-loops` | windows, programs, files that are none and things that are not allowed, in loops, and a program that starts itself again and again and ends with a file open: the first lines of each kind are in the log, then only how many there were, and what stood there before is there still |
| `k-registers`, `-fxsave`, `-no-avx`, `-xsave`, `-refused` | the registers for floating-point numbers and vectors on five kinds of processors (all that QEMU has; only the oldest way of saving them; without AVX; with `xsave` and not `xsaveopt`; one that says it has `xsave` and never gets it switched on): a new program finds them clean, keeps what it puts there while others run and while the kernel uses them, and is ended by the calculation it had asked to be stopped for |
| `k-float`, `k-float-old` | programs built for floating-point numbers: two copies of Curves draw thirty pictures a second beside two programs that fill the same registers with something else, on two processors, and calculate the same number to the last bit each time; the same on a processor without AVX |
| `k-levels` | typing, moving the pointer and opening a menu beside three programs that compute without a pause, on one processor: of the time to the screen those three may have had a fifth at the most, in half of the ways. And how the processor is shared out: nearly all for the program in front, and for one behind it once the three have a low priority |
| `k-levels-menu` | a low priority given and taken back in the menu of a row of the Task Manager; a program that asks for one itself, and one that wants to go before the system, which is refused; what a program with a low priority starts has one, too |
| `e-acpi-table` | further tables of the firmware (`tests/acpi`: a battery, a lid, an embedded controller, devices on I2C, and one that is damaged): the kernel runs what is in them, says which one is damaged and keeps what is whole of it, and is not disturbed otherwise |
| `e-acpi-start`, `e-acpi-none`, `e-acpi-off` | the programs in the tables of an ordinary machine, run at the start and before the power goes, without a warning; a machine without such tables; and `acpi=off`, after which not even one that never ends is run |
| `e-acpi-reach` | a table that reaches for the memory of the kernel, both kinds of APIC and the configuration of the disk, by each of the three ways there are, and later for the screen, the registers and the ports of the disk's controller and the time of the clock: none of it is done, and each attempt is in the log |
| `e-acpi-endless` | programs of the firmware that never end, at the start and before the power goes: given up after a while, and all the rest is done |
| `e-acpi-devices` | what a driver can ask: a touchpad on I2C says where it is and which pin it interrupts by; two devices with one supply switched on and off; the firmware told when the computer is switched off |
| `e-power-button`, `-presses`, `-nothing` | the power button does what *Shut down* does: Notepad has unsaved work and asks, a second press meanwhile changes nothing, and after *Cancel* the next one asks again; one press while the system starts, which is forgotten, and ten quick ones later, which shut it down once; and a button that the registry has told to do nothing, from that moment on |
| `e-power-no-desktop`, `e-power-acpi-off` | the button on a computer without a display, which has no Menu to shut it down with; and with `acpi=off`, for it needs none of the programs of the firmware |
| `e-lid` | the lid of a laptop, which does nothing unless the registry says so; one that says twice that it has moved, and one that is closed at the start |
| `e-battery` | the battery of a laptop from the plug that is pulled out to the last per cent: what the prompt says of it, how long it lasts, a battery that is taken out and put in again; the user told at 10, at 5 and at 3 %, where the computer is shut down and asks about work that is not saved; and at 1 %, where it asks nobody. The volume is in order |
| `e-battery-two`, `e-battery-silent` | two batteries, one of which counts in ampere-hours: how full both are together, one exchanged for another, one that gives something nobody can use for a while; keys for the brightness that the firmware answers, and a screen that does not follow. And a battery that says nothing any more: the warnings wait a minute for it, and then go by the other one |
| `e-battery-sign`, `e-battery-sign-it-640x480` | the sign in the taskbar: as full as the battery, with a bolt on the plug, in the colour of danger at 10 % and below, what it says, the per cent beside it, none when there is no battery; and in Italian, dark, on the smallest screen |
| `e-brightness` | the brightness of the screen with the command `power`, by the registry and with the keys of a keyboard, one level at a press; what was chosen is there again after the next start |
| `e-power-settings`, `e-power-settings-it-640x480` | the page *Power* of Settings, which a click on the sign opens: the brightness by keys and by mouse, what the button and the lid do, the per cent, what the battery does meanwhile; and on the smallest screen, where it scrolls, in Italian and English, light and dark |
| `e-thermal` | a computer that is plugged in and has no battery: its fans switched on and off by the temperature; at 101 degrees it is shut down, first with the question about work, and a minute later without; a zone that says something impossible, and the brightness of a screen nobody built in |
| `e-rests` | the processors rest as the firmware says, with the table of a laptop: by `mwait` where they have it, and nothing of what they do not have; whatever waits is woken, on every processor; the firmware changes its list and it is read again; the seconds that were rested stand in the last lines |
| `e-power-speed` | *Saving*, *Balanced* and *Fast*, with processors that the test build believes can be told: the prompt, the page *Power* with keys and mouse, a wrong value in the registry, a battery below 20 %, too much heat |
| `e-idle`, `e-idle-ticks`, `e-idle-held-key` | the clock does not tick while nobody works, and is as right as the counter afterwards, whoever has worked in between; nobody waits too long (`crash waits`); it ticks on where the counter promises nothing, and while a key is held on a Bluetooth keyboard |
| `e-events`, `e-events-cpu` | events of the firmware that have a method: buttons that are devices of the tables, what nobody has a use for, a method that fails, an event that only wakes the computer; and one that QEMU itself reports: a processor is put into the running machine |
| `e-events-too-many`, `-line`, `-shutdown` | an event that comes a hundred times in ten seconds, and one whose method never ends: both are switched off; a lid that never stops saying that it has moved, which is asked once a second in the end; and the power button goes on through all of it. Then an interrupt line that somebody pulls for ever, after which the registers are looked at twice a second instead; and a shutdown while such a method runs |
| `e-ec-answers`, `-early`, `-events` | an embedded controller, played by two other devices of QEMU: it is there once its device says where, or, with a table of its own (ECDT), before any device is got ready; and one that has something to say a thousand times, after which it is not listened to any more and can still be asked |
| `e-ec-nothing`, `-silent`, `-stray` | one that interrupts and has nothing to say, one that never answers and is given up after three questions, without the start waiting for it, and one whose table says that it is at ports that belong to the system |
| `s5-guard-questions`, `-it`, `-640x480` | the panel in which the system asks, by `crash guard`, one after the other: every question, a wrong password and the wait behind it, Caps Lock, the layout beside the password, nothing of what was typed in the log or in the memory; in Italian and dark; and all of it on the smallest screen, where no text may be cut off |
| `s5-guard-desktop`, `-busy` | the desktop behind the panel: no key and no click reaches a window, what the user was in the middle of is over, and the key that has answered goes nowhere else; and programs that never rest, or open windows all the time, take neither its place in front nor the keyboard |
| `s5-guard-double-click` | a double click on a button of the panel: the second click does not reach the window behind it, and neither does a key that is held |
| `s5-lock-click` | the lock comes under the pointer: "Restart" does nothing in the first half second |
| `s5-guard-notices`, `-shutdown` | what programs tell the user while the computer is locked, which shows its title and not what it says; and a shutdown meanwhile: a question goes with *no* for an answer, a lock stays, and nothing is switched off behind it that holds unsaved work |
| `s5-guard-alone`, `-safe` | a question before there is a desktop, as an encrypted disk asks it (`ask-alone`; the disk itself is in `s5-disk-lock`); and the panel in safe mode, with a keyboard and a mouse on USB |
| `s5-disk-lock`, `s5-disk-lock-key` | an encrypted disk asks before its volume is mounted, in the language and with the layout that were chosen: wrong passwords, the wait from the fourth on, the right one, which signs Anna in as well. Nothing of what was typed, and not the key, is in the log or in the memory (`reject-memory`, `reject-disk-key`). Then the recovery key, on a computer that knows neither language nor layout yet, and the button that goes through the layouts |
| `s5-disk-lock-640x480`, `s5-disk-lock-usb` | every picture of the question on the smallest screen, in Italian, and the computer switched off from there; and a computer that has nothing but USB, whose keyboard is pulled out in the middle of the word |
| `s5-disk-lock-standard`, `s5-disk-lock-work` | the password of the disk is nobody's own, so the system asks who uses the computer; Bruno, who is no administrator, sees the page "Encryption" and changes nothing alone. And a computer with 2 GiB: a new password of the disk is worked through with 64 MiB, that of a user with 19 |
| `s5-disk-lock-memory` | a password that takes 256 MiB on a computer that has 200: the question says so, nobody has to wait for that, and the recovery key opens the disk |
| `s5-disk-lock-manager`, `-2` | the boot manager with an encrypted disk: whoever restarts at the question has made no start that failed; safe mode asks as well |
| `s5-disk-lock-trial`, `-2` | an update on an encrypted disk: the new version asks, and what it was not told is not held against it; the version before opens the disk too |
| `s5-disk-lock-fault`, `-2`, `s5-disk-lock-fault-user` | the disk fails while what opens it is written: Settings does not say that nothing was changed, and keeps the new recovery key on the screen; the next start makes both copies good. And the same when Anna changes a password that is that of the disk as well |
| `s5-first-user`, `s5-first-user-cut` | a computer without users gets its first one: the files are hers, a program that has one of them open notices nothing, and after the next start no program runs before the password. The power cut at four places on the way there, and at two when the last user goes: each time the next start goes on, and every file is there once |
| `s5-sign-in` | two users and nothing but the keyboard: wrong passwords, which cost time after the third, also after a restart; one who has no password; and the computer switched off by nobody in particular |
| `s5-lock`, `s5-lock-no-memory` | the lock by System+L, by the Menu and by time: no window shows, no key gets anywhere, and all goes on as it was; what a password takes in memory comes back. And on a computer with 128 MiB, all of which programs have taken |
| `s5-two-homes` | two users who find nothing of each other: files, colours, clipboard, windows; no way leads a program of the one to the files of the other (`faults.app reach`), and only an administrator changes what is everybody's. Where a program of the one is refused, it asks for an administrator. In the end both are gone, and the computer is one without users again, with all their files in it |
| `s5-users-moving`, `s5-users-at-once` | what others do in the half minute in which the files are on their way to the first user and back: a program that wants one of them, somebody who signs out or locks the screen; and two programs that change the users at the same moment |
| `s5-users-copy`, `s5-users-damaged` | one copy of the list of users damaged, which is put right from the other; and both, which is never taken for a computer without users: the panel says that nobody can sign in and that the files are still there, and no key leads past it |
| `s5-users-remove-lock`, `s5-users-cut-it` | a user is removed and the disk takes a minute for his files: the lock goes on answering meanwhile; and after a power cut in the middle the folder with his files has its name in the language of the computer |
| `s5-users-folder-lost` | a DuffFS volume that has lost the names in `/Users` and on Anna's desktop: the start repairs it before it asks who uses the computer |
| `s5-recovered-users` | a FAT32 volume with users that is repaired for the second time: what has lost its folder is in `/Recovered 2`, and Bruno, who is no administrator, gets neither into that nor into the first `/Recovered`; for a file in the second no call helps either (`faults.app reach`). The log says "a file of a user" for it. An administrator finds it, and the report beside it says where it was |
| `s5-permissions` | what a program may do that is not one of the system: the samples are not asked about; one with a byte more is a program nobody knows, and the user is asked the first time it wants something, for all it names. A no is kept like a yes; one that is taken back counts at once; what takes no permission always works, and what none leads to never does. On FAT32, with short names |
| `s5-permissions-at-once` | two questions one after the other, two copies of a program with one, a question whose program is ended, three questions at most until the user starts something; and no program gets by way of another one what it may not do itself, not with the prompt either |
| `s5-permissions-update-moved` | what the user has refused a program without a signature stays refused when its next version lies elsewhere |
| `s5-starts-later` | a program that may use all files tries in eleven ways to have itself started later, by the profile of the prompt or by a shortcut: none works |
| `s5-home-stays`, `-users` | the folders the start looks for cannot be moved, renamed or removed, by nobody and with no password, and the computer starts afterwards |
| `s5-left-files`, `-users` | what a program leaves in `AppData`: it stays, is deleted if the user says so, is found again by the same maker, and put aside for another one; the same for every user of the computer |
| `s5-permissions-signed` | a program is that of its maker: the next version of a signed one keeps what was allowed, and one of the same name from somebody else has nothing of it |
| `s5-permissions-camera` | a copy of Camera that is a byte longer is a program nobody knows, and is asked about: refused, it gets no camera, which stays off; allowed, it films, and the taskbar says so; the permission taken back in the middle, and the program ended by force, and the camera is off both times |
| `s5-permissions-users`, `s5-permissions-safe` | Bruno answers for himself and for his own files, and Anna is asked herself; and safe mode, where nobody is asked, nothing is allowed and nothing is remembered |
| `s5-permissions-it`, `s5-permissions-640x480` | the question in Italian and dark, and on the smallest screen with all that a program can ask for that is from before there were permissions. The pictures are to be looked at |
| `s5-grants` | a file that is named behind a program is the program's until it ends, and nothing beside it is; a folder, with what is in it; a name that nothing has yet; and what a program hands on to another one |
| `s5-grants-drag` | the same with the mouse: a file opened in the File Explorer, let go over the window, pasted there. One that is only carried over it stays closed |
| `s5-chooser`, `s5-chooser-no-room` | the panel of the system in which the user chooses a file, a name or a folder for a program that has no permission, and that sees nothing but the answer; it takes none in its first half second. And no window left for it, which the program says |
| `s5-chooser-it`, `s5-chooser-640x480` | the panel in Italian and dark, and on the smallest screen. The pictures are to be looked at |
| `s5-install-asks` | the Installer says what a program asks for, and nobody is asked again when it runs; the next version asks for one more, and only that is said; what was refused in between stays refused; a program nobody has signed, one from before there were permissions, one that asks for nothing |
| `s5-permissions-page` | the page "Permissions" of Settings, by program and by permission: what is switched off a program has no more at the next thing it does, while it runs; and "Forget", after which the user is asked again |
| `s5-permissions-page-users`, `s5-permissions-update-users` | Anna installs for everybody, Bruno takes a permission back for himself without asking anybody, and cannot switch on what she has refused for everybody; and his no holds for the next version too, which nobody has signed and which was installed while he was away |
| `s5-permissions-page-it`, `s5-permissions-page-640x480` | the Installer and the page in Italian and dark, and on the smallest screen. The pictures are to be looked at |
| `s5-users-safe`, `s5-users-it` | safe mode, which opens nothing that is closed otherwise; and users in Italian, dark, on the smallest screen. The pictures are to be looked at |
| `s5-users-page`, `s5-users-page-it` | the page "Users" of Settings, from a computer without accounts to one with two users and back; every password is typed into the panel of the system. In Italian, dark, in the smallest window on the smallest screen |
| `s5-admin`, `s5-admin-computer`, `s5-admin-two` | what is everybody's needs an administrator, and Bruno is none: Settings, the Registry Editor, the File Explorer, the Installer, the prompt, "Install DuffOS", the power button, the disks, the printers and a repair ask for one and say what it is for. Escape changes nothing; a password allows it for this one program, until it ends. What is his own affair: a stick he has plugged in, and what he prints. And two administrators, one of whom allows that she is taken out |
| `s5-admin-no-more` | what Eve has allowed as an administrator ends when she is none any more |
| `s5-admin-prompt` | Bruno takes a program off with `uninstall`, and a new version of the system with `update.app`: each asks for an administrator by itself, without the command `admin`, and changes nothing if nobody allows it. A file that is no update of DuffOS is refused without a question, and the log does not say what the file of a user is called. The next start is that of the new version, with the same users and their files |
| `s5-admin-install` | Bruno installs DuffOS on another disk with the password of Anna: his files go along, and nothing of hers: no password, no account, and none of the keys that the system keeps closed. The plan says that the new system asks who uses it |
| `s5-admin-install-2` | the disk that Bruno has installed on, started: his files and settings are there, his account is not, so the guide asks who uses the computer and nothing else; put off once, answered with "Go on without an account", and never asked again |
| `s5-admin-it` | the same questions in Italian, dark, on the smallest screen |
| `s5-admin-repair` | Bruno opens a stick in the File Explorer, writes to it, takes it out and has a damaged disk checked, without a question to anybody. The properties of the disk of the system say nothing of what it holds, for Anna's files are among it. The repair asks for an administrator: left with Escape it changes nothing, and the status bar says why; allowed by Anna, in the language that Bruno has chosen meanwhile, it puts the disk right |
| `s5-admin-printer-it` | a printer on a cable where Bruno sits: it is in the list and prints for him without a question, and the log does not say what; another standard, another paper, the disks that are opened, the power button and *Install DuffOS* ask for Anna, in Italian, dark, on the smallest screen |
| `s5-two-lives`, `-2` | two people, one after the other: everything that Anna has is called Quince, and Bruno looks for it in the files, the registry, the log, the bin, the clipboard, the notices and the Task Manager, and after a panic in the report. He finds nothing, and she nothing of his |
| `u-protected-folders` | the folders of the system by their short names of FAT32: `/APPS~1` is as closed to a program as `/Apps`, also by a roundabout path; a folder that is nobody's is open by both names |
| `n-net-igb`, `n-net-rtl8139` | an Intel 82576 and a Realtek RTL8139C+: found, with an address; 2.5 MB over HTTP, compared on the disk afterwards, so that both rings are gone round many times; the cable pulled and put back; a restart with the cable out, which is noticed when it is in |
| `n-net-chipset`, `n-net-igb-i210` | what the drivers do for the adapter of a chipset and for an I210 alone, on the adapter of QEMU that comes closest (`force-pch`, `force-i210`): none of it is in the way of one that works, and the log says that this one was never tried on a real machine |
| `n-net-two-adapters`, `n-net-rtl8139-beside-intel` | two adapters with two drivers: the first with a cable is used, whichever of them has it, and the log says why the other is not; without a cable in either the first one, and the network starts when it is in |
| `n-net-adapter-fails` | an adapter whose address cannot be used, in its registers and in its EEPROM, and one beside it that is fine: a line with what stands in the registers of the first, and the second used without a wait |
| `n-net-adapter-only-fails` | the only adapter there is cannot be started: the log, the sign in the taskbar, Settings and `ipconfig` say which it is and why, and not that there is none |
| `n-net-wifi` | a machine with an adapter of the class of those for Wi-Fi (QEMU's switch "rocker") and no other: named in the log, and the sign of the taskbar, Settings and `ipconfig` say that DuffOS has no driver for Wi-Fi |
| `n-random` | random numbers of a processor that has a generator, there before the first program; others each time; no file for a seed |
| `n-random-firmware` | a processor without a generator, and a firmware that has one |
| `n-random-seed` | a computer that has neither: the seed that one run leaves for the next, used once and replaced at once; no program can read it, by its own name or by the short one, nor rename it or the folder it is in, nor put a file in its place; it can be deleted |
| `n-random-later` | a computer without a generator whose board gave too little at the start: the system goes on looking, a moment in every second, and has enough soon without anybody at the keyboard |
| `n-random-none` | a machine on which nothing is uneven: the system says that it has nothing to make random numbers from, and a program that asks is told so and gets none |
| `n-time-utc` | universal time for programs: from the time server, whatever the taskbar shows; without it from the clock of the computer and the zone, where one is set |
| `n-summer-time`, `n-summer-time-net` | Rome with the clock set by hand to the minute before each change of the year: the clock, the date of a file and the log go on or back by an hour, and the clock of the computer is never written; the restart in the hour that comes twice; New York, and `+01:00`, which has no summer time. And with a time server: Sydney in October, where summer begins, and Rome |
| `d8-appearance` | the theme, the accent, the scale and the language as values of the registry: a program without a window asks for them, those with one are told, also the one that draws the background; a value that is none is named in the log; a program of 0.6.0, about which the user is asked once, goes on as it was; all of it there after a restart |
| `d8-theme` | the two themes and three of the accents while windows are open: the background, the taskbar, a File Explorer and a Command Prompt looked at after each change, by the colour of a point; the menus, the small pictures and a notice in the dark; back to the light picture there was before; a program of 0.6.0, which stays light, and the prompt that waits for it, which does not; a restart that comes up dark |
| `d8-theme-programs` | every program in the dark theme, 24 pictures: they are to be looked at |
| `d8-font` | the letters of Western Europe, which are built in; those of Central Europe, for which the font file is read when the first of them is drawn, by a program for its window and by the kernel for a title |
| `d8-font-damaged` | a font file that is none, and one that is not there: question marks, one line in the log, and a text that is saved as it was |
| `d8-language-it` | the desktop in Italian: `reg set system/language = it` with windows open, and the Menu, the titles, the menus, the date, the notices and what the library draws for the programs follow at once; a program without a window, and one that brings its own texts; a language that is not there and a file with a line that says nothing; a restart, which comes up in Italian. The pictures are to be looked at: no text may be cut off |
| `d8-snap`, `d8-snap-640x480` | windows in halves, quarters and the whole screen, dragged to the edges and with the system key and the arrows; the outline on the way; dragged away, the size from before; `system/windows/snap` off; the system key with D, and alone for the Menu; on the smallest screen a window that cannot become as small as its quarter |
| `d8-screen-keep`, `-large` | another size of the screen while the system runs, on the two plain adapters of QEMU: the question, Keep, Go back and no answer; windows that fill the screen, fill a half or stand loose; the corners under the mouse; twenty changes in a row, after which no memory is missing; a restart in the size that was kept, also one that the firmware does not have, which the driver then sets before the desktop starts; a panic in the new size |
| `d8-screen-vmware` | the same on the adapter of VMware, which shows only what it is told about: in Italian and in the dark, on the smallest screen, with a tablet as the pointer |
| `d8-screen-users` | who may do it: somebody who is no administrator needs the password of one; the lock, signing out, the end of Settings and shutting down each bring the old size back, and nothing is written |
| `d8-screen-no-memory` | an adapter with more memory than the computer: no memory for the picture of a large size is said, nothing changes, and no program has to go |
| `d8-notify`, `d8-notify-640x480` | notifications of the system and of programs: three at a time, gone after eight seconds and not under the pointer, a problem that stays; the bell and the list with their keys; a click that brings the window, or starts the program again; the sixth within ten seconds refused; "Do not disturb"; on the smallest screen no more than there is room for |
| `d8-notify-stays` | new notifications come while the pointer is on the cross of one in the full list: it stays there, and the click throws away the right one |
| `d8-menu-640x480` | the Menu on the smallest screen, on a computer with users and then with three programs more: its items are closer together, all of them can be seen above the taskbar, and the mouse chooses the last one, *Shut down* |
| `d8-painting` | how much the desktop paints for seven things that are done all the time, in pixels, which are the same on every computer: each has a limit, half as much again as today |
| `d8-painting-twice` | every picture painted twice (`check-painting`), while everything that can lie over something else comes up once: an outline, halves and quarters, notices, menus, pictures of windows, what is carried, the signs, the panels of the system |
| `d8-menu-long-640x480`, `d8-menu-long-mouse`, `d8-menu-long-it-800x600` | the Menu with more programs than the screen has room for: they move with the keys, the wheel and the arrows, *Shut down* always shows, the mark stays where a key has put it; in both languages and themes |
| `d8-menu-stays` | the Menu is open while something changes: it stays, with its mark, when it would show the same, and goes when a program is added or the language changes |
| `d8-layout-it`, `d8-layout-it-usb` | the Italian layout on a PS/2 keyboard and on a USB one: set at the prompt, counting from the next key on, there again after a restart, and for a keyboard that is plugged in later; every character a command needs, those with AltGr too, and a file with an accented letter in its name |
| `d8-layout-change` | two layouts and the change from one to the other in the middle of a line, with System+Space and with the sign in the taskbar; US International, whose accents wait for their letter |
| `d8-settings-pages`, `d8-settings-scroll`, `d8-settings-640x480` | the pages of Settings in both themes, twenty-one by now: the theme, the accent, the switches and the layouts chosen, and what is changed elsewhere showing here; the list of the pages in the smallest window, scrolled with the wheel, the bar and the keys; every page on the smallest screen, in Italian. The pictures are to be looked at |
| `d8-licences` | *Licences...* on the page *About* opens the file of the system in Notepad; a package has that of its own program |
| `d8-settings-clock` | the page "Date and time": a place from the list, on the clock of the taskbar at once; without the time from the network a date there is not, refused in words, and one that is written into the clock of the computer and there after a restart |
| `d8-settings-processors` | how many processors are used, chosen on the page "About": it holds from the next start on, and the page says so until then |
| `d8-settings-it` | Settings in Italian: the language chosen on its page, the question whether the keyboard is to go with it, every page in both themes, and English again |
| `d8-notepad-it`, `d8-registry-it`, `d8-editors-it-640x480` | Notepad and the Registry Editor in Italian: menus, questions, what is refused, the language changed under an open window; both on the smallest screen. The pictures are to be looked at: no text may be cut off |
| `d8-explorer-it`, `d8-explorer-it-640x480` | the File Explorer in Italian: every menu, question and window it has, new things and copies called so in the language, the folders by the names they have on the disk; the same on the smallest screen |
| `d8-desktop-it` | the icons of the desktop, its menus and what Desktop says through Message, in Italian: names that change while the files keep theirs, a name that is given and taken back, a letter that finds an icon by the name that is read |
| `d8-clock-it`, `d8-programs-it-640x480` | the Installer and Clock in Italian: a package brings its texts along, and says what it is for before it is installed; Clock page by page; both, the Desktop and Message on the smallest screen |
| `d8-prompt-it`, `-640x480` | the Command Prompt in Italian: the list of the commands and `help`, a mistake of every kind, a question answered with "no" and "si", the commands of the network, a script in a window of its own; what a script reads is as it was. No line is wider than the window, and at 640x480 nothing of a longer one is lost |
| `d8-prompt-it-no-disk` | the same on a USB stick that is pulled out: what was read of the language stays, and the prompt says in Italian what it cannot do any more |
| `d8-taskmgr-it`, `-640x480` | the Task Manager in Italian: opened in English, and following when the language is changed, with columns as wide as the new words need; the menu of a program, the question before work is lost; dark, without a network, and as narrow as its window can be |

**Numbers that a scenario is not about.** The free space of a volume, the
size of a program and the number of icons change with every program that
grows or is added. In every text a scenario looks for, `{n}` stands for a
number, whatever it is: digits, with a point or a comma between two of
them, and always all of them. `{n:<name>}` is a number that is remembered:
the same name means the same number from then on. `m7-disk-full` shows
that way that a volume that was filled to the last piece and emptied again
has all of its room back: "{n:free} MiB free" at the first start and after
the restart, whatever the number is. Once it was seen, such a number can be used
in what is typed and in the paths that are looked at on a disk, too:
`ls /System/Versions/{n:old}`. A number the scenario *is* about is written out.

A number can also be held against another one: `at-most <number> <limit>
[<times> [<more>]]` fails unless the first is no larger than the second,
taken so many times and with so many more on top. Each is written out or the
name of one that `{n:<name>}` has remembered. `k-levels` says that way that a
menu may take twice as long beside three busy programs as without them, and
8 ms, on whatever computer that is measured.

In a list, `{more}` behind a name stands for more names, or for none:
`desktop{more}; on` is still the list of the tasks when the system has one more
of its own.

**Further disks.** `option target-disk <MiB> [<contents>] [<bus>] [<sectors>]`
gives the machine a disk beside the one it starts from: empty, with the
partition table of an older computer (`mbr`), with the system on it, as if the
disk image had been written to it (`system`), with the system installed on it,
which is the same with identifiers of its own (`installed`), or with another
system, divided the way Windows does it (`windows`), with BitLocker on it
(`bitlocker`), as a dynamic disk (`dynamic`) or with both copies of its table
damaged (`damaged`), or the way Linux does it (`linux`), with free room in two
places, or with nothing but a partition for swap (`swap`); on SATA, USB, NVMe or
virtio. With `setup` DuffOS is on it as *Install
DuffOS* puts it there, with the boot manager, and with `windows+setup` beside
the other system; its volume is DuffFS, or FAT32 if the scenario or
`--file-system` says so. They are called `target`, `target2` and so on. With `option media target`
the machine starts from the first of them and has no disk image, and with
`option keep-image` a scenario finds the disks as the one before it left them.
After the machine is off, the steps that look at files from the host
(`host-file`, `host-ls`, `host-missing` ...) look at the volume `DuffOS` of the
disk image; `host-on <disk> [<partition>]` sends them to another disk (`image`
is the first one) or to another partition, such as `"EFI System"`. `host-table`
checks both copies of a partition table, and `host-same` that a disk, or a
partition, is byte for byte what it was. `host-same-outside "<partition>" ...`
wants that of everything but these partitions, the free room among it; only the
partition table may have more in it. `host-same-files "<partition>"` wants
every file that was there with what it held, and more files may be there. For
all three the runner keeps a copy of a disk with another system beside it, as
`<file>.made`. `host-verify <disk> ["<partition>" ...]` has `sgdisk` look at the
table and `fsck.vfat` at these partitions, where the computer has the two.
`host-rights "<path>" "rw r- 2"` looks at what a volume with DuffFS says of a
file: what its owner can do, what the others can, and the number of the owner.
`option add-file <host> <guest>` puts a file of the build
machine on the volume before the start; where it is large the image is made larger
for it, so that the scenario finds the room that it has otherwise.
`option port <folder> <guest>` makes the program of a port (`ports/lua` in the folder of the
programs) and puts it there, as a package if `<guest>` ends in `.duff`, and `option port-tests
<folder> <guest>` puts the tests of its authors there. Both need clang and the archive of the sources,
which no scenario fetches: before `a9-lua` and `a9-lua-suite` run `cargo xtask port lua` and `cargo
xtask port lua --tests <folder>` once. Without them, and on Windows, such a scenario is left out
and says why.
`option disk-fault <kind> free+<n>`
makes a sector fail that is counted from the free room of the volume, where the
files go that the scenario writes: which sector that is changes with every
program that grows. `swap+<n>` is counted from the first page that is moved to the
disk. `option disk-fault write record` means the sector of the
boot record, and `read kernel` one in the middle of the kernel that is used. `write:<n>` and `read:<n>` in place of `write` and `read` have the
first n requests fail and none after that: a disk that is all right again a
moment later. `option boot-files <change>` does something to a disk with the
boot manager before the start: `update` leaves a whole later version there, as
an update does, with its programs on the volume and its kernel, which has the
test features one names, on the EFI partition, to be tried at the next start;
`update-without-programs` leaves the programs out; `version` only puts it on
the volume, for a program that takes it from there. `before` has a version there
that was used before this one, and `older-before` one from before DuffFS, which
could not read the volume. `little-room <KB>` fills the EFI partition until only so
much is free, and `nearly-full <KB>` the volume. `damaged-record`,
`no-record` and `no-kernel` are what they are called.

**Swap.** `option swap <MiB>` gives the disk image a third partition, which
programs can have memory on; the usual image has none. `host-swap <disk> <pages>`
looks at it after the machine is off: at least so many pages have to have been
there, and all of them have to look like noise. `option memory` and `faults.app
pattern` do the rest.

**Little memory.** `option memory <MiB>` is what the machine has, and how much of
that is left for the kernel depends on the firmware of QEMU and on the size of
the kernel, which is another one after every change. So a scenario that wants to
know what happens where there is too little says `option free-memory <KiB>`: that
much the kernel has when it begins. The machine stays as large as any other, and
the kernel takes the first pages of the free memory up to that number and leaves
the rest alone, with a warning in the log. The number is a multiple of 4,
which is a page. The option is the word `free-memory=<KiB>` in
`\DUFFOS\OPTIONS.TXT`, beside those of `option boot-options` if there are any,
and only a kernel with the feature `crash-test` knows it: the runner refuses the
option without that, and any other DuffOS passes over the word.

**Volumes that are damaged on purpose.** `option zero-sector` takes the first copy
of something away. `option damage` is for what there is only once: on FAT32
`circle <file>` leads the end of a file back to its start, `size <file>` has it say
that it is much larger, `folder <folder>` leads one to nothing, `crossed <file>
<file>` has two run into each other, and `mark` says only that the volume was in
use; on DuffFS `lost <path>` takes away what the volume knows of a file or folder.
The name of a disk behind that means another disk than the image.

**Disks that somebody brings along.**
`option target-disk 80 fat32:STICK+duff:Data usb` is a stick with two volumes,
each with its name, a text `hello.txt` and a folder `Letters`. With `mbr/` in
front of that it has the partition table of older computers, as a stick from a
shop has, and with `whole/` none: there the volume begins with the first sector.
`strange` and `strange-table` are disks that nobody should trust, and `locked` is
one that begins like a volume with a password and is none. `duff:SAFE:Password` is
a volume that is encrypted, which that password opens, with its recovery key as a
fourth word if one wants. With `later` behind it a disk on USB is not there when
the machine starts: `usb-plug target` plugs it in, also at a port one names
(`target@3`, `target@1.2` behind a hub), and `usb-unplug target` pulls it out.
What was written to it is there when it comes again, and `host-on target` looks at
it from the host. How slow such a stick is, so that something can be pulled out in
the middle of it, is said to QEMU while the machine runs:
`monitor "block_set_io_throttle target 0 0 65536 0 0 0"` has it write 64 KiB in a
second.

**Many times.** What stands between `repeat <times>` and `end` is done so many
times. A `sleep` in there can say a second number, `sleep 100 7`: that many
milliseconds more at each round, so that something else is interrupted each
time. `s2-stick-many` pulls a stick out two hundred times that way.
`usb-in-and-out <device> <times> "<text>" "<text>"` plugs a device of QEMU in
and pulls it out again, and waits for a text in the log each time.

**Packages and updates that are signed.** `option signed-package <sample>
<makers> <guest>` puts a package of `/samples` on the volume once more, signed
by `test-maker`, whom a test build knows, or by `anna` or `eve`, whom nobody
knows, or by two of them (`test-maker+eve`); a word behind it says what is
wrong with it. `option package-that-needs <program> <guest> <needs>` writes a
line of what it needs into a package. `option update-file <makers> <guest>`
makes an update of the system in one file, as `cargo xtask update-file` does: a
version that is one later, with a kernel of its own, which can have the test
features one names. Such a file has 31 MB; the image is made larger for the second
one. Who has signed the kernel and the boot manager, for the
firmware, is another matter: that is `option signature`, below. With
`kernel-none` or `kernel-another` behind the features those of the update are
signed by nobody, or by somebody else than those the machine starts with.

A program that is on the volume can be made a package of, too: `option
signed-package /samples/hello.app anna /Home/a.duff build-1`. What stands behind
that says how it differs: `build-<n>` is another build of the same version,
`asks-files-read+network` one that asks for these permissions and no others
(`asks-nothing`, and `asks-permissions` for one that does not say),
`asks-network@api.chat.example+*.chat.example` one that names these servers as well, and
`before-files-read+network` the same as version 0.0.0, which the one on the volume
is an update of. Signed by `nobody` it is a package without a signature. `option
packages-of <program> <folder> <count> <needs>` makes many small ones of one
program, for a list that is long. With `lab:/duffos/clock.duff` as the place the
package goes to the web server of the lab instead of the volume, for a
`lab catalogue` (see "The network of the scenarios" below).

**An encrypted disk.** `option encrypt <password> [<recovery key> [<MiB>]]` has
the volume of the system encrypted, on the disk image or on a further disk; with a
number behind the key it takes so many MiB of memory to try the password, in place
of the least there is. With `option users` it is the password of the first one,
too. The scenarios that are not about the question carry the feature
`test-unlock`. `option formatted-over` has somebody format the partition for
Windows afterwards. The runner knows the key, so `host-file` and all the other
steps that look at a volume go through the encryption; if DuffOS has made the
volume itself, `host-unlock "<password>"` opens it for them, and
`host-locked "<password>"` fails if that opens it. `host-absent "<text>"` fails if
the text is anywhere on the disk as it is, and `reject-disk-key` if the key, or
half of it, lies in the memory of the machine in one piece. `wait-serial` keeps a
recovery key that the system shows with `{key:<name>}`, and `type` types it. By
hand, `cargo xtask volume <file> --password <password>` does what it does with any
other volume, and takes the recovery key as well.

**Users.** `option users <name>[:<password>][:standard] ...` puts users on the
volume before the start, as in `option users Anna:Quark-7-Zebra
Bruno::standard`: the first is an administrator and has the files that are
otherwise in `/Home`, the homes of the others are empty, and whoever has no
password says none. The lists are written by `duffos-guard`, as the system
writes them (`xtask/src/accounts.rs`). It needs a new disk image, and so not
`option keep-image`. What the kernel says of a sign-in, a lock and the panel is
in the log; `wait-serial "guard| ..."` has what stands in the panel.

**The file system.** The volume of the system is DuffFS, as on every image. `option
file-system fat32` makes it FAT32, for the scenarios that are about that one, and
`cargo xtask test --file-system fat32` does so for all that do not name one
themselves (the ISO image has FAT32 always). A step behind the word `on-fat32`
or `on-duff` is only done on that one, for the few lines of the log in which
the two differ. After every scenario the runner looks at the volume that the system
was on. On DuffFS it reads it with the driver and with the second reader, and on
the disk image with FAT32 it has the check of the driver look: it has to be in
order, also where the
machine did not end by itself. (Not after one that damages the volume on
purpose.) `option newer-volume` and `option repair-cut-off` make a volume that
a version to come has made, and one whose repair was begun and not finished; the
second one works with FAT32 as well, with an `option damage` beside it.

**Power cuts.** `option record-writes` has QEMU write down all that the disk of
the system is told to write, and when it is told to empty its cache. `host-cuts`
then lets the power go after every single write (or at so many moments, if a
number stands behind it), and looks each time at what may be on the disk: all of
what was written since the last flush, nothing of it, all but one write, some of
its sectors. Each of these DuffFS volumes has to be in order without a repair,
and as it was after one of its changes. `s2-duff-cuts` looks at 587 of them that
way, in a few seconds. `host-synced <path> <text>` asks in the middle of a
session whether a file would be there if the power went now; it works on FAT32
as well.

**Archives.** `host-archive "<path>" "<text>"` has `unzip`, `tar` or `gzip` of
the computer look at an archive that DuffOS has made. A program that is not
there is passed over, with a line that says so.

**Backups.** `host-backup "<store>" "<path>" "<original>" ...` puts the files
together again that the newest backup in the folder `<store>` has below
`<path>`, with `gzip` and `sha256sum` of the computer and without a line of what
DuffOS uses for it, and compares them with what the volume of the system has
below `<original>`: no file more, none less, and each the same. That is what
somebody could do who has nothing but the stick. `host-backup-without
"<store>" "<text>" ...` fails if one of the texts is in any backup there, a
password for one. Both run after `exit`, on the partition that `host-on` names,
and are passed over with a line where one of the two programs is missing.

**What was printed.** `host-pages "<path>" ["<text>" ...]` reads a PDF file
that DuffOS has printed, says a line for each page (`page 1: A4, grey, 2480 x
3508 dots, 63 of 1000 drawn`) and fails unless every text is in that. It reads
what `duffos-print` writes, and no other PDF. `lab-pages <number> ["<text>"
...]` says the same of the document that came as the so-manyth to a printer of
the lab, whatever language it is in, and `lab-printed <number> <file>` wants it
to be a file of the repository, to the last byte.

**PDF documents.** Those in `tests/files/pdf` are made by `make.py` beside
them, which needs `reportlab` and `pypdf`; they are in the repository so that
nobody else needs the two. `a9-pdf-samples` takes the ones that the tests of
the library have, in `DuffOS Apps`. The places of the links and of the words
are written down in the scenarios: a guide that is made anew wants them looked
up again.

**Room on the computer.** A machine whose image cannot be written because the
disk of the computer is full does not fail: QEMU stops it without a word, and
the scenario waits until its time is over. `a9-archive-make` and
`a9-archive-cancel` once looked as if they hung for that reason. `df` is the
first thing to look at when scenarios that write much stand still.

**Disks with large sectors.** The last word of `option target-disk` is 512
(when nothing is said) or 4096, or `512-on-4096` or `4096-on-512`: made for
the one size and read with the other, as if the disk had been on another
adapter. `option sector-size 4096` is the same for the disk the machine starts
from: the image has 530 MiB then, since a FAT32 volume with such sectors needs
264, and takes no more room on the computer than what is on it. QEMU has no
such disk on SATA. `cargo xtask test --disk-bus nvme --sector-size 4096` runs
every scenario on one that does not say itself how its disk is attached; those
that name places, sizes or SATA fail there, and rightly.

**The firmware.** Each scenario has a firmware that remembers nothing, as on a
new computer; `option keep-firmware` goes on with the one of the scenario
before. `option secure-boot` gives a firmware with Secure Boot, which has the
certificate of the scenarios (`tests/secure-boot`) and starts nothing that is
not signed with the key to it, and with `setup` one that waits for keys; where
QEMU has none, the scenario is skipped. What a scenario puts on a disk is
signed for such a firmware, by the build tool itself; `option signature none`,
`another` or `damaged` says who has signed it instead, and `test` has it signed
also where the firmware does not ask. `option boot-options <words>` writes the
file with the options of a start. `option start-settings` writes the copy of
the settings that a start has to know, `\DUFFOS\SETTINGS.TXT`: with lines of
it, `damaged` or `newer`; `option disk-fault write start-settings` has every
write to it fail. `option next-start <word>` writes what the start before has
asked this one for, `\DUFFOS\NEXT.TXT`: `safe`, `choices`, `recovery` or
`check`, or `damaged`, with a checksum that is wrong; `option disk-fault write
next-start` keeps anybody from taking it out again. On a disk with the boot
manager the wish is in the boot record, and a scenario has to ask for it
itself.

**Hubs.** A device of `option usb`, `usb-plug` or `option disk-bus` can have
its port behind its name: `hub@1`, `keyboard@1.2`, `usb@1.3`. The numbers
are QEMU's: port 1 of the controller is port 5 for the system, or port 1 for
a device of USB 3, so `keyboard@1.2` is "on port 5-2" in the log. `option
usb-interrupts msi-x|msi|line` says how the controller interrupts. The
devices `adapter` and `loudspeaker` are a network adapter and a loudspeaker on
USB, for the streams.

**Keys and pointers.** `type` and `line` press the keys that have the
characters on an American keyboard, or on the one the step `keyboard <layout>`
has named before; what the system makes of the keys is another matter, and is
set there. `line` is for the Command Prompt: before it types it waits until the
prompt has the keyboard, which takes a moment after its start, after Alt+F4, and
when a program with a window has just ended. It does not wait after Alt+Tab: keys
that are pressed behind it go to the window it has put in front, as they do for a
person. `mouse-side-click
back|forward` presses a button at the side of the mouse, which only one on USB
has. `tablet-to <x> <y>` puts the pointer of the tablet (`option usb tablet`)
on a point of the screen.

**The USB lab.** `option usb-lab <device>` gives the machine a USB device that no
emulator has and the runner plays: `nkro-keyboard`, a keyboard with a bit for
every key and without the boot protocol; `touchpad`, one for five fingers; `echo`,
which no driver of the system wants and which gives back what it gets, for what
programs do with a device; `printer`, `headset` and `camera`, which are described
below; `bluetooth`, an adapter with devices around it; or `liar`, a device that is
wrong in one of 30 ways (the table is at the top of `xtask/src/usblab/liar.rs`).
QEMU has a device `usb-redir` for that, which hands every request over a
connection to somebody else; where a QEMU was built without it, the scenario is
skipped. `usb-lab key`, `type`, `touch` and `tap` do with the device what a hand
does (`key` also with the keys for the volume, for music and for the brightness:
`volumeup`, `audioplay`, `brightnessdown`), `usb-lab unplug` and `plug` pull it
out and put it back (for `echo` with a word that says how it behaves: `silent`,
`stalls`, `full`, `many`, `with-keyboard`), `usb-lab ring` rings its bell, and
`wait-usb`, `expect-usb` and `reject-usb` read what the lab says it was told. That
shows that the drivers go with **our own reading** of the specifications; a real
device can differ from both.

The `touchpad` becomes another one with a word behind it: `hybrid`, which needs
several reports for a hand, `stubborn`, which refuses to say where the fingers
are, `without-mouse`, which does so and is no mouse either, and `rubbish`.
Gestures can follow each other at once with `then`
(`usb-lab tap then touch 70,40 to 44,29 in 1500` is a drag) and end with `stays`:
the fingers stay on the pad until `usb-lab lift`, or until it is pulled out.

The adapter for `bluetooth` is the one of the tests of `crates/bluetooth`, with
the plug of a USB device. Around it are a `keyboard`, a `mouse`, a `console`,
which shows a number, an `old-keyboard` from before Bluetooth 2.1, a
`plain-keyboard`, which can neither show nor take a number, `headphones`, a
`small-mouse`, which only speaks Low Energy, and `disguised`, a "mouse" with keys.
The first two are switched on at the start; `usb-lab near`, `away`, `sleep` and
`wake` do what they say to one of them, and `usb-lab take <device>` has `key`,
`type`, `move` and `click` come from it. `usb-lab type-the-number` and
`show-the-number` are what whoever sits before the computer does while one is
paired. The rest is what should not be: `refuses`, `garbles`, `falls-silent`,
`short-keys`, `forgets`, `impostor`, `decrypts`, `intrudes` and `stranger` for a
device, `dies`, `fails` and `babbles` for the adapter, which can also be `old`,
`another`, `vague`, `needs-file`, `low-energy` or `silent` from the beginning. All
of it is described at the top of `xtask/src/script/usb_lab.rs`. Every key that is
made there is the text `Do not tell anyo`, so that a scenario can look for it in
the log, in the files and in the memory of the machine.

The `printer` of the lab is what stands behind it in the option: an ordinary
one, which reads PCL and PostScript; `postscript`, which reads nothing else;
`ipp`, which speaks IPP over its cable; `old`, which has nothing to say;
`secret`, which knows a language of its maker alone; `rubbish`, whose every
word makes no sense; or `moody`, which always says that something is wrong and
prints all the same. `slow` has it take its time, `no-serial` leaves out the
number by which it is known again, and `another` is one of the same make with
another number. Pulled out and plugged in again with the same words it is the
same printer, and still has the half of a document that it had. `usb-lab paper
out` and `paper in` do what they say, `usb-lab say "<text>"` has it say a line
of its language, and `usb-pages <number> ["<text>" ...]` reads the document
that came as the so-manyth, as `lab-pages` does it for one of the network.

The `headset` has a clock of its own, which QEMU's loudspeaker has not, and
says how fast that is. With `fast` or `slow` the clock is wrong by two
thousandths, much more than that of a real one; with `nonsense` what it says of
it cannot be. `stalls` refuses whatever it is asked or told about its sound,
and `silent` does not answer that at all. With `converter` it is a box with a
socket, by version 2 of the specification and at 480 Mbit/s, and with `cd` one
for 44,100 frames a second and no other rate. It counts how often it ran dry
and how often it got more than it can keep, and writes down what it has played:
`usb-sound <number> <Hz> <ms> [alone]` looks for a tone in what it played when
it played for the so-manyth time.

The `camera` films eight coloured bars, and counts its pictures below them in
eight squares, white for a one: so whoever looks at a screenshot sees whether the
colours are right, whether left is left, and whether the pictures go on. It has
photographs of 640x480 and 320x240, YUY2 in 320x240 and 160x120, and NV12 in
176x144, at 12 Mbit/s. `fast` has it at 480 Mbit/s, with 640x480 in YUY2 ten times
a second; `bulk` sends over a bulk endpoint; `two` gives it a second eye, for the
dark. The others make trouble: `slow` sends a picture in two seconds, `torn` loses
every fiftieth packet, `rubbish` sends what nobody can read, `silent` nothing,
`refuses` agrees to nothing, and `h264` has only a form that DuffOS does not read.
The words stand behind `option usb-lab camera` or `usb-lab plug`, and `wait-usb`
hears what it was told to send, `on`, and `off after <n> pictures`.

**Sound.** `option sound <device>...` gives the machine something to play on
and has QEMU write down what it plays, in `sound.wav` in the folder of the
machine: `hda` (a controller for Intel HD Audio), `hda-line`, `hda-ich9`,
`hda-micro`, `hda-empty` or `usb`; what each of them is stands at the top of
`xtask/src/script/sound.rs`. After the machine is off, `host-sound <Hz> <ms>`
fails unless a tone of that height was heard for so long, on both sides, or,
with `left` or `right` behind it, on that side and not on the other; `440+1000`
are two at once, and `alone` allows nothing else beside them. Each step looks
behind the place that the one before it has found, so several of them also say
in which order something was heard. `host-silence` wants nothing or so many
milliseconds of silence, and `host-played-at-most <ms>` is for a device that
should have stopped. `beep.app` plays the tones. An emulated machine on a busy
computer does not play without a gap, so one of ten pieces of 50 ms may be
without the tone: that a real one plays without gaps is not tested by any of
this. With four processors QEMU has a thread for each, and where the computer
has none left for one of them there are gaps enough for a scenario to fail (the
log then says how often the sound ran dry). If it passes with `option qemu
-accel tcg,thread=single`, which lets the four take turns in one thread, it was
the computer and not the system. To hear something oneself there is section 5.
The songs for Player are in `tests/files/sounds`, each a tone of its own, so
that one can hear which one is played; `make.py` beside them makes them with
`ffmpeg` and Pillow, and they are in the repository so that nobody else needs
the two.

**The memory of the machine.** `reject-memory "<text>"` looks through all of
the machine's memory and fails if the text lies there somewhere, as bytes, as
characters or letter by letter in the keys that typed it; `expect-memory` fails
if it does not, and shows that the search finds something. The scenarios of the
panel look for the passwords that were typed there.

**Tables of the firmware.** `option acpi-table <name>` has the firmware hand
over one more table, `tests/acpi/<name>.aml`: `laptop`, `i2c`, `controller` or
`damaged`; `reach`, which reaches for what belongs to the kernel, `endless`,
whose methods never end, `switch`, two devices with one supply, and `stray`,
which has a device pull its line for ever; `events`, with buttons, a lid and
methods that misbehave; `ec`, `ec-quiet` and `ec-stray`, which have an
embedded controller, with `ecdt`, the table that says where it is before any
device is asked; `batteries`, a laptop with two batteries, one of which can be
taken out; `plug`, a computer with two fans and no battery; and `touchpad`,
`touchpad-line`, `touchpad-trouble` and `touchpad-habits`, laptops with devices on
I2C buses, which go with the test feature `played-i2c`. The machine then
has four bytes at ports of its own that say what the devices in it do, all 0 at
first, and `monitor "o /b 0xe1 55"` changes one, after which `crash event <n>`
has the firmware say that something is new. For `laptop` they are as follows,
and for the others they stand at the top of their files:

| Port | What it says |
|------|--------------|
| 0xE0 | bit 0: the lid is closed; bit 1: the computer runs on its battery; bit 2: the battery is not there; more bits are described in `laptop.asl` |
| 0xE1 | how full the battery is, in per cent; 0 is 100 |
| 0xE2 | the temperature in degrees; 0 is 40 |
| 0xE3 | the brightness that was set, in per cent; 0 is 80 |

`expect-monitor "<command>" "<text>"` gives QEMU's monitor a command and looks
for a text in the answer.

**Waiting.** A scenario runs on computers that are busy, and with one
processor or several, so it waits for what it needs and not for a time:

* before a `shot`: `wait-idle`, which goes on when no processor of the
  machine has anything to do. What the log says is not on the screen yet at
  that moment. (It asks QEMU, and only its emulation can say.)
* before a key or a click: the line of the log that says that the menu is
  open or that the window has the keyboard, or, where nothing says it, the
  colour of a point (`wait-pixel`). `wait-serial` waits for a line that is
  still to come; where two programs speak and either may be first, one of
  the two lines is for `wait-aside`; `wait-log` takes one that is there
  already, and so is only for what may be old. The runner says when a wait
  found a text that was there before the last key: nothing was waited for
  then;
* between two commands at the prompt: the prompt. A window keeps 64 keys for
  a program that is busy and loses the rest;
* `sleep` where the time itself is what is tested, and nowhere else.
  `wait-idle` sees who works and not who waits for a time: a notification
  that goes after eight seconds, or a program that looks at something every
  half second, lets the machine rest meanwhile.

What depends on the time of day sets the clock of its machine (`option clock
2026-07-01 10:20:00`). `resized` tells the runner that the screen has
another size without a restart, and `shot <name> <device>` takes the picture
of a second display adapter; no scenario needs either yet.

**What a scenario needs of QEMU.** `option needs <what>` names something
that not every QEMU gives; so far that is `x2apic`. The runner asks the
QEMU at hand, and where it is missing the scenario is skipped with the
reason, and so are those that go on with its disks. `m4-whpx` is skipped
in the same way where its accelerator is missing. A run says at its end
how many passed, failed and were skipped.

**More than one processor.** `--smp <n>` gives every machine `n` processors
whose scenario does not name a number itself, and DuffOS uses all of them.
Every scenario is meant to pass with one processor and with four; both are
worth a run after a change in the kernel, because what two processors do to
each other shows with several only, and what a program does to the one that
waits for it with one.

**Another processor.** `--cpu <model>` gives every machine whose scenario names
none a processor of this model of QEMU. The one it has otherwise needs no page
tables without the kernel, so the careful way from a program into the kernel is
taken by the scenarios `k-way*` and a few more, and by no other. After a change
there, whole sessions are worth a run on a processor of 2013 as well:

```
cargo xtask test --cpu Haswell m2- m6- p4-faults k-smp-panic k-threads-faults
```

**A computer that is busy.** A step that waits has a time after which it
gives up, and on a computer that has other work a scenario can fail by that
alone. `--patience <n>` for `cargo xtask test` and `cargo xtask script` has
every such step wait `n` times as long: for a text, for the colour of a
point, until the machine rests or has ended, and for a line of the lab. What
is looked for stays the same, a step that finds it goes on at once, and
`sleep` stays as long as it is; so a run that would pass anyway takes no
longer. What the system itself does within a certain time on a slow machine,
it does not change.

**The network of the scenarios.** No scenario needs the internet. A
machine has no network adapter unless its scenario asks for one with
`option network`:

| Kind | What the machine gets |
|------|-----------------------|
| `none` (when nothing is said) | no adapter, as every machine before 0.6 |
| `lab` | an adapter whose cable ends in the build tool: QEMU hands every frame to a thread of the runner over a connection of the build machine to itself (`-netdev socket`), and that thread is a machine of its own, built on `smoltcp`: 10.77.0.1, with the mask 255.255.255.0 |
| `silent` | the same cable with nobody on the other end: the lab, mute |
| `user` | QEMU's own network, closed (`restrict=on`): QEMU gives 10.0.2.15 and answers a ping at 10.0.2.2, names no gateway and no name server, and nothing leaves the build machine |

`option adapter` chooses the adapter by QEMU's name: `e1000` (when
nothing is said), `e1000e`, `e1000-82545em`, `igb`, `rtl8139`, or `pcnet`
and `virtio-net-pci`, for which DuffOS has no driver. The address of the
adapter on the cable is always 52:54:00:12:34:56. A second adapter comes
from a line `option qemu`, and has the first place on the bus then.

What the lab is, to the machine:

| Service | What it does | What a scenario can change |
|---------|--------------|----------------------------|
| DHCP server | gives 10.77.0.50 for two hours, with the mask, itself as the gateway, as the name server and as the time server; says in its notes which name the computer sent | `lab dhcp off` and `on`; `lab lease <seconds>` |
| Name server | knows `gateway.lab`, `files.lab`, `time.lab` and `printer.lab` (all 10.77.0.1), `old-printer.lab` (10.77.0.9) and `silent.lab` (10.77.0.99, an address nobody has); every other name is answered with "no such name" | `lab name <name> <address>` |
| Two servers on its Internet, 203.0.113.7 and 203.0.113.8 | have the echo and nothing else, and no names: a scenario gives them some. 10.77.0.1 is a device at home for the firewall | `lab name <name> 203.0.113.7` |
| A router | is 10.77.0.1, whose hardware address tells the machine which network it is in | `lab router other` and `own` |
| A router for IPv6, `fe80::1` | is none until a scenario says so; then it announces 2001:db8:77::/64 and itself as the name server, and echo, web and names are there over IPv6 as well | `lab router6 on [<network>]`, `off`, `dhcp`, `taken <count>`, `many`, `rubbish` |
| Time server (SNTP) | says the time of the build machine | `lab time <date> <time>` for another time, which then runs on; `lab time off` and `on` |
| Web server, port 80 | has no file until a scenario gives it one; answers 404 otherwise; sends the rest of a file to whoever has its beginning | `lab file <path> "<text>"`; `lab bytes <path> <count>` for a file whose bytes the runner can check on the disk later (`host-bytes`); `lab chunks <path> "<text>"` for an answer in pieces; `lab page <path> redirect <to>` for one that sends on; `lab page <path> cut <count>` for a file that ends after so many bytes, each time it is asked for, `stall <count>` for one where nothing more comes then, `endless` for one that goes on for ever, and `spoil` for one with a wrong byte in the middle; `lab catalogue <folder> <date>` for a signed list of the packages and updates in that folder, by other makers, with a wrong signature or without one of the files, if the words behind it say so |
| The same, encrypted, port 443 | nobody is there until a scenario says so; shows the certificate it names (`good`, `expired`, `othername` and 17 more in `xtask/src/lab_tls.rs`). `option add-file tests/certificates/root.der /System/Certificates/lab.der` has the machine trust whoever signed the good ones | `lab https <certificate>`, with `1.2` behind it for a server that knows nothing newer; `lab https off` |
| Printers, port 631 | eleven that speak IPP, each at a path of its own (`/ipp/print`, `air`, `laser`, `studio`, `secret`, `refuses`, `busy`, `vanishes`, `silent`, `rubbish`, `endless`): four that read one of the languages or two, and seven that do not do as they should; the head of `xtask/src/lab_printer.rs` says what each does. With `lab https <certificate>` they encrypt for whoever wants it. None says anything by itself, as no real one does | `lab printer paper out` and `in`; `lab-pages`, `lab-printed` |
| A printer at 10.77.0.9, port 9100 | prints what comes and answers nothing | the same |
| Echo, port 7 | sends back what it gets, over TCP (four connections at once) and over UDP | `lab echo "<text>"` sends this to whoever has spoken to it last over UDP |
| Echo requests | answered (`ping 10.77.0.1`) | |
| A caller | `lab connect <port> "<text>"`: connects to a port of the machine, sends the text as a line and notes what came back, or that it was refused. With an empty text it connects and says nothing; with `last` behind the text it closes its side after the line, and still hears the answer; with `stay` it keeps the connection. `from <address>` says who it is: 10.77.0.1, 10.77.0.9 or one of the two on the Internet | |
| Somebody who knocks | `lab knock tcp <port>`, `udp <port>` or `ping`, with `again` from the port of the last one, and `from <address>`: sends a single frame and says what came back (open, closed, unreachable, answered, no answer). `lab heard` says how many frames the machine has sent since it was asked last, but for ARP and DHCP. `lab flood <count>` sends frames of all kinds to all ports | |

The same words after `option lab` are told to the lab before the machine
starts. The lab keeps notes of what it sees (`DHCP: gave 10.77.0.50 to
52:54:00:12:34:56 (2 h; computer name duffos)`, `echo: 10.77.0.50 is
gone (it closed the connection)`), which the output of the runner shows
and the steps `wait-lab`, `expect-lab` and `reject-lab` read; that is
how a scenario knows that the other side of a connection was told when a
program was ended. `cable out` and `cable in` pull the cable and put it
back (QEMU's `set_link`).

The scenarios were written against QEMU 11.1 for Windows and the firmware
that comes with it. A few depend on that firmware: the `m8-iso-memory-*`
scenarios on how much memory it keeps for itself, since it is the firmware that
reads the live image. (The `m7-memory-*` did, too, and on the size of the kernel,
until they said how much memory the kernel has when it begins, and not how much
the machine has: see "Little memory" above.) `m7-x2apic` needs QEMU 9.0 or
newer; with an older one it is skipped. The CI runs all of them in that QEMU
build and in that of Ubuntu 24.04.

On 22 December 2026 all 147 of that time ran under Linux, with the QEMU
8.2.2 and the firmware of Ubuntu 24.04 and without an accelerator: 140
passed, `m4-whpx` and `m7-x2apic` were skipped, and the five scenarios of too
little memory failed, which gave the machine a certain size then. On 23
December 2026 all 186 ran there: 177 passed, the same two were skipped, and
seven failed. Five were the memory scenarios; the other two, `m7-disk-timeout`
and `m9-usb-disk-timeout`, had found a fault, and passed when it was corrected
(see `PROGRESS.md`). At the end of
the second wave, on the same day and the same computer, all 246 ran twice,
with one processor in each machine and with four: 234 passed each time,
`m4-whpx` and `m7-x2apic` were skipped, and ten failed. Five were the memory
scenarios again. The other five, not the same ones both times, were faults
of the scenarios: a sector that was to fail lay in another file since the
system had grown (`m7-disk-read-error`, `m7-disk-write-error`,
`m9-usb-disk-read-error`, `m9-usb-disk-write-error`, `s2-nvme-write-error`),
and with four processors on a busy computer a time was too short (the three
`i6-*`, `k-float`, `s2-sync-3`). They were corrected and pass, with one
processor and with four. What the 311 of the first part of the third wave did
is in `PROGRESS.md`.

The 26 of its second part, the 61 of the first part of the fourth wave, the 54
of the second, the 76 of the first and the 123 of the second part of the
fifth, the 112 of the sixth, the 48 of the seventh, the 65 of the eighth, the 29 of the ninth,
the 22 of the tenth, the 17 of the first part of the eleventh the 28 of the twelfth, the 6 and 10 of the two parts of the thirteenth and the 26, 16 and 14 of the three parts of the fourteenth, with which there are 1044, are there too.

The `m9-usb-*` scenarios name the ports their devices are found on, which
follows from how QEMU's `qemu-xhci` controller is built: four sockets, each
with a SuperSpeed port (1 to 4) and a USB 2 port (5 to 8), so a keyboard in
the first socket is "on port 5". QEMU puts a hub of its own between the
controller and a device that takes the last free socket. DuffOS would find
the device there, but on another port than the scenario names; the build
tool therefore refuses a machine with more than three USB devices at the
controller itself. What is on a hub that the scenario names does not count.

## 3. A second opinion on the images

The disk image and the ISO image are written by the build tool, and DuffOS
reads them with code from this repository. `scripts/check-images.sh` asks a
system that shares none of that code:

```
cargo xtask image && cargo xtask iso && sudo scripts/check-images.sh
```

It needs Linux and root, because it attaches the images as loop devices and
mounts them (read-only). Linux has to find the partition table of the disk
image and both partitions; mount the first and find the kernel on it. The second
has DuffFS, which no Linux knows: there the program `duff-read` reads, whose author
had [docs/DUFFFS.md](docs/DUFFFS.md) before him and not the driver. (`cargo xtask
image` builds it, as `target/debug/duff-read`. With `--file-system fat32` Linux
mounts that partition as well.) On it have to be exactly the files of `rootfs/`,
the programs, and what the build tool adds: for a new desktop the folder `/Home/Desktop` with its
seven shortcuts, which the script writes out for itself, and the empty folder
`/System/Recycle`; and the four font files in `/System/Fonts`, of which it
knows how each begins and how long it is; the texts of the languages in
`/System/Languages`, put together from both folders; and
`/System/Versions/<version>` with the kernel, the boot manager and the list of
their sums, which `sha256sum` writes once more. Linux also has to find the
partition table of the ISO image; mount it as ISO 9660 and see its three files;
find the boot volume at the place the partition table names and identical to
the file `EFIBOOT.IMG`; mount the boot volume and find the kernel and
`LIVE.IMG` on it; and find in `LIVE.IMG` a partition named `DuffOS` with the
same files as the second partition of the disk image and one shortcut more on
the desktop, *Install DuffOS*. Where `fsck.vfat` is installed, it checks each of
the three FAT file systems first (four with `--file-system fat32`), and anything it
would repair counts as a
failure; `duff-read` checks the one with DuffFS. `fsck.vfat` has one remark on these volumes, which is not a fault: the count of
free clusters is not filled in. The field is optional and `fatfs` leaves it
open; DuffOS fills it in when it unmounts a volume.

The same script looks at what DuffOS writes:

```
cargo xtask test m4-shell && sudo scripts/check-images.sh written
```

Without `--jobs`, that is: with several machines at once each has a disk of
its own under `build/machines`, and the script would look at the one in
`build`, to which nobody has written.

After a scenario that ends with a shutdown, the disk image holds the root
file system as DuffOS left it. With `written`, `duff-read` checks that volume
and reads every folder and every file to its end. If it is FAT32, `fsck.vfat`
checks it (here it has to be installed), and Linux mounts it and reads
everything.

The first time `fsck.vfat` saw the images, in the CI, it reported every
folder on them as damaged: the `fatfs` crate, which the build tool makes
the file systems with, writes the entries `.` and `..` in a way that
Linux, the firmware and DuffOS accept and the specification does not. The
build tool now corrects that (see "Dependencies" in the README).

## 4. The CI

Every image holds the programs, which are in a repository of their own
(`Retr0dev-jpg/DuffOS-Apps`). Every job fetches it first, into the folder next
to this one (`scripts/fetch-apps.sh`): a branch is built with the branch of
the same name there or with `main`, a tag with the commit of the programs
that `scripts/apps-commit.txt` names, and it fails if they have no such
commit. Rust is installed with three targets, `x86_64-unknown-uefi` for the
kernel, `x86_64-unknown-none` for the programs, and
`x86_64-unknown-linux-musl` for those with floating-point numbers. (Some calls
of Clippy are not in the workflow yet, and whoever changes what they are for makes
them by hand: for the newer test features of the kernel, for the boot manager, the
application that stands for another system and the programs with floating-point
numbers, each for the target it is built for, and for the SDK with `signatures`,
`catalogue` and `permissions`.)

The first runs with the programs were on 7 December 2026: one on a
branch made for trying the workflow, in both repositories, with seven
scenarios on Windows, and the one for `main` (commit `bd41ed7`), with
all 104 scenarios on Windows in 36 minutes and the Linux job in 6. Both
jobs passed in both runs. Version 0.4.0 was released on 8 December 2026
from commit `5083df4`: the run for `main` and the run of the release
workflow for the tag each passed in both jobs, with all 104 scenarios on
Windows (39 and 44 minutes) and the Linux job in 8. For the tag, both
jobs fetched the commit of the programs that `scripts/apps-commit.txt`
names. Version 0.5.0 was tagged on 10 December 2026 on commit `bb14bd3`,
with the programs at `ff0021b`: the run for `main` passed in both jobs,
with all 126 scenarios on Windows in 65 minutes and the Linux job in 7,
and so did the run of the release workflow for the tag (51 minutes and
8). Version 0.6.0 was tagged on 10 December 2026 on commit `415695b`,
with the programs at `6d55d7d`: the run for `main` passed in both jobs,
with all 144 scenarios on Windows in 74 minutes and the Linux job in 7,
the network among them for the first time on GitHub's machines.
So did the run of the release workflow for the tag (74 minutes and 9).

`.github/workflows/ci.yml` has three kinds of jobs. A push to `main` starts the
first and the third, a pull request all of them. By hand (Actions, "CI", "Run
workflow") one starts the first and the second, for all scenarios or for those that
parts of names choose, and the third if one ticks the box:

| Job | What it runs |
|-----|--------------|
| Linux (Ubuntu 24.04, QEMU and OVMF of the distribution) | the build of the programs and of the kernel; Clippy over all crates, the kernel with and without its test features, the SDK for the programs' target without `gui`, with it, and with `gui` and `web`, the programs and their tool, warnings as errors; `cargo test` here and in the folder of the programs; the scenarios `m4-reboot`, `m6-shutdown`, `m8-iso-boot` and `m8-iso-usb-stick`; `scripts/check-images.sh written` after `m4-shell`, after `m7-disk-full`, and after `m4-power-loss-1` and `-2`; `cargo xtask dist`; `scripts/check-images.sh`; the `run.sh` of the QEMU package, and the ISO image of the release as the CD of a machine with 128 MiB of memory, each until the desktop is reported on the serial port |
| Scenarios on Linux (the same QEMU 8.2.2, without an accelerator), sixteen jobs side by side | all scenarios twice: eight jobs with one processor in each machine, four machines at a time, and eight with four, two at a time; each job every eighth scenario (`cargo xtask test --smp <1 or 4> --jobs <4 or 2> --patience 4 --part <k>/8`) |
| Windows (QEMU 11.1), six jobs side by side | all scenarios between them, each job every sixth in the order of their names (`cargo xtask test --jobs 1 --part <k>/6`), one machine at a time; the first job also `cargo test` here and in the folder of the programs |

The serial logs and screenshots of the scenarios are kept with each run, as
`test-logs-linux`, `test-logs-<processors>-<part>` (for seven days) and
`test-logs-windows-1` to `-6`. Each Windows job also
keeps the commit of the programs it ran with, as `programs-windows-<k>`,
for 90 days.

**The scenarios on Linux** have run in the CI three times, on 26 and 27 December
2026, each time started by hand. The first run was on the second part of wave 5 (commit
`5fa0ceb`) with its 651 scenarios. It took 35 minutes from the start to the end: 17 to 24 minutes for a job with one
processor, 26 to 35 for one with four. Of 1,298 runs 1,280 passed (`m4-whpx` and
`m7-x2apic` were skipped, with one processor and with four). These 18 failed:

| Scenario | Why, and what became of it |
|---|---|
| `m7-memory-51m`, `-52m`, `-53m`, `-73m`, each twice | they depended on the firmware of QEMU and on the size of the kernel. They are `m7-memory-no-heap`, `-no-task`, `-no-desktop` and `-one-program` now, and depend on neither |
| `a9-archive-make`, twice | a fault: the `unzip` of Ubuntu spoilt the accents in the names of an archive that DuffOS had made. Corrected; the job **Linux** ended at the same fault, in a test of `duffos-archive` |
| `k-float-old`, twice, `e-ec-nothing`, `n-random-seed` | too little chance on a fast computer whose processor has no generator of random numbers. The first two, which are about something else, have a processor with one now |
| `e-power-presses`, `k-levels`, `a9-archive` | too strict for a fast computer. Corrected |
| `b-usb-lab-keyboard` | QEMU 8.2.2 ended by itself, as it does now and then with several processors |

The second run was on wave 6 (commit `1328b14`, the programs at `f39852b`) with its
763 scenarios, and took 42 minutes: 18 to 29 for a job with one processor, 32 to 42
for one with four. The job **Linux** passed as a whole, in 34 minutes, for the first
time with anything of phase 7: 3,965 tests of the build machine in both
repositories, the eight scenarios, the check of the images that Linux itself mounts,
the files of a release and their start. Of 1,526 runs 1,512 passed, 4 were skipped,
and 10 failed:

| Scenario | Why |
|---|---|
| `m7-memory-51m`, `-52m`, `-53m`, `-64m`, each twice | they stood at amounts of memory that were measured with another firmware, and are the same four that have other names now, `m7-memory-no-program` for the last |
| `n-random-seed`, `e-events-cpu`, with one processor | too little chance on a fast computer without a generator; corrected with wave 8 |

What had failed in the first run and was corrected passed.

The third run was on wave 7 (commit `7df95f9`, the programs at `6e01861`) with its
811 scenarios, and took 78 minutes, an hour of which one job waited for a line that
did not come: with `--patience 4` a wait of 900 seconds is one of 3,600. The other
jobs took 23 to 30 minutes with one processor and 32 to 49 with four. The job
**Linux** passed as a whole, in 36 minutes, with 4,077 tests of the build machine. Of
1,622 runs 1,593 passed, 4 were skipped, and 25 failed:

| Scenario | Why, and what became of it |
|---|---|
| `m7-memory-51m`, `-52m`, `-53m`, `-64m`, each twice; `n-random-seed` and `e-events-cpu` with one processor | as in the second run |
| `k-swap-too-large`, with one processor | **a fault of DuffOS**: while two programs exchanged their pages with the disk and a large file was opened, the memory keeper ended one of them, although there was room on the disk. It passed with four processors, and in both runs before. Corrected with the eleventh wave (10.35) |
| `s2-vol-4k`, `-explorer`, `-full`, `-stick`, each twice | they counted the texts in `/docs`, which are two more since the seventh wave. They compare with what is there now |
| `p5-bin-full`, twice | the files with which it fills the disk had no room any more, because the system has grown. They are smaller now |
| `s2-fat-update-2`, twice | it looked for a value in the registry that an update does not bring any more |
| `a9-backup-closed` with one processor, `s5-admin-install-2` with four | two programs write a line each, and the scenario asked for one order. Corrected |

The last four rows were corrected after the run and have passed since where the waves are
put together, with one processor and with four; the runs before it on that computer had
been of the new scenarios and of those that the wave could have touched, and these had
been overlooked.

The fourth run was on wave 8 (commit `97abfe0`, the programs at `93ba826`) with its
876 scenarios, and took 55 minutes: the jobs 25 to 36 with one processor, one of them
55, and 37 to 50 with four. The job **Linux** passed as a whole, with 4,311 tests of the
build machine. Of 1,752 runs 1,740 passed, 4 were skipped, and 8 failed, all of them for
faults of the scenarios:

| Scenario | Why, and what became of it |
|---|---|
| `s2-disks`, twice | it looked for the sentence from before there were encrypted disks: whoever opens a locked one is asked for its password now, or told that its key area is damaged |
| `i5-catalogue-many-it`, twice | it had the number that the sample program Peek had before |
| `b-touchpad-scroll`, twice | the click was a pixel beside the place that was written down. It is in the same window, which is what counts |
| `p4-install` with one processor | two programs write a line each, and the scenario asked for one order |
| `d8-swap-it` with one processor | the place of the disk that cannot be read held a page of a program that never wanted it back, so nothing happened. The place is one now where only the test has pages, also in `k-swap-read-error` |

They were corrected and have passed since on the computer the waves are put together on,
with one processor and with four. What was corrected after the third run passed:
`n-random-seed` and `e-events-cpu` on such a fast computer, and the scenarios of too
little memory. `k-swap-too-large` passed as well; the fault it had found was corrected with the
eleventh wave.

Wave 9 ran three times, on 27 December. The first run stopped in the build: Cargo
writes in colours there, and what reads the licences took them for one. The second (commit
`8d68894`, 904 scenarios) had 10 failures in 1,808 runs, the third (`21857a6`, 905 scenarios,
53 minutes, 4,399 tests of the build machine) one in 1,810 and 4 that were skipped:

| Scenario | Why, and what became of it |
|---|---|
| `s2-encrypted-sign-out-2`, `-4`, `a9-backup-sign-out` with four processors, `s5-admin-computer`, twice | the checker of the order of the locks, which only test kernels have, had room for 128 names, and 150 is what there is. It has room for 256, and a test counts them |
| `s5-admin`, `n-net-web`, with four processors | **a fault of DuffOS**: it changed the timer from "once" to "again and again" while next to nothing was left on it, and QEMU let it come every hundred nanoseconds from then on, and did nothing else. Corrected (10.36). It is rare: it was there in the third run as well, and did not show |
| `m8-iso-boot`, twice | it wrote more than the volume of the live system has room for now. It writes less |
| `k-memory-menu` with one processor | it closed a window that was not there yet |
| `i3-printer-usb-bad` with four processors, in the third run | two programs write a line each, and the scenario asked for one order |

The job **Linux** of the third run passed its tests and stopped at `scripts/check-images.sh`, which
did not know the file with the licences yet. All of this was corrected afterwards, and a
fourth run (`0cf2e15`) had the 337 scenarios around it, all of which passed with one and with four
processors, and the job **Linux** to its end.

Wave 10 ran on the same day (`eab3ef9`, the programs at `44bbe28`), with its 927 scenarios and 4,549
tests of the build machine, in 53 minutes. The job **Linux** passed as a whole. Of 1,854 runs 1,845
passed, 8 were skipped, the two scenarios with Lua among them, and one failed: `i1-panic-6` with four
processors. It wanted DuffFS to complete a change from its journal after a panic in the middle of a write, and
this time the change was not that far yet, so there was nothing to complete. The volume was in order.
A second run (`e9f78ab`) had what was corrected after that and the scenarios around it. One of them failed, with one
processor: `s1-card-same-name` wanted the second card to have the number of the first one, which a
program still held on to. Both scenarios were corrected and pass.

The first part of wave 11 ran on 28 December (`4e6ff5b`, the programs at `a2c87e0`): 944 scenarios and 4,574 tests of the
build machine, in 47 minutes. The job **Linux** passed as a whole. Of 1,888 runs 1,879 passed, 8 were skipped,
and one failed: `n-random-none` with one processor. It has a computer on which nothing is uncertain, and
expects that there never are random numbers; but it typed four long lines, and the moments of the keys come
from outside. They were enough this time. It types one line now. That such a computer does not find enough by itself
was tried again, with nobody at the keyboard for four minutes: it had not found enough at the end of them.

The firewall ran on 29 December (`69bde63`, the programs at `72de8c6`): 971 scenarios and 4,672 tests of the build machine, in
80 minutes, of which 30 went by waiting for one that had failed. Of 1,942 runs 1,930 passed, 8 were skipped, and four failed, of three scenarios:

* `m8-iso-boot`, with one processor and with four, and in the job **Linux** as well: **a fault of DuffOS.** What the system and its
  programs have grown by had taken the room on the disk of the live system, of which 2.6 MiB were left. A larger one cost a computer with 128 MiB
  its File Explorer. So what is empty on that disk takes no memory any more, and it has 10 MiB free.
* `k-swap-write-error`, with one processor: **a fault of DuffOS.** When the place on the disk for memory could not be written, a small program
  had to go for a large one, most of which was there already, and the large one had to go all the same a moment later.
* `b-touchpad-settings`, with four processors: the scenario tapped the pad less than 400 ms after the last key, and that is ignored on purpose.

All three were corrected and passed here, with one processor and with four. A second run (`4370c41`) had them and
all that start from the live medium or are about memory: 113 scenarios, with one processor and with four, and all passed, as the job **Linux** did.

The first part of IPv6 ran on 29 December too (`6e08c6d`, the programs at `7bfb3c0`): 978 scenarios and 4,706 tests of the build
machine, in 55 minutes. 974 scenarios passed with one processor and 974 with four, 4 were left out each time, and
none failed.

The second part, IPv6 for programs, and the size of the screen ran on the same day (`82977d6`, the programs at `6ccdf04`): 988
scenarios and 4,741 tests of the build machine, in 58 minutes. 984 scenarios passed with one processor and 984 with four, 4 were
left out each time, and none failed.

The first part of the corrections ran on 30 December (`e55adee`, the programs at `1ba217d`): 1014 scenarios and 4,801 tests of the
build machine, in 61 minutes. With one processor 1010 passed and none failed; with four 1008, and two failed that asked for too much of a
fast computer and of one with 128 MiB (`p5-desktop-stopped`, `m8-iso-memory-full`; corrected). 4 were left out each time.

The second part ran on the same day (`a77aac2`, the programs at `7f70ff9`): 1030 scenarios and 4,823 tests of the build machine, in 64
minutes. With one processor 1021 passed and five failed, with four 1022 and four, all for the same two reasons: the volume of the system has
no room any more for the image of a stick of 40 MB (`a9-disks-image`, `-dying`, `-ended`, `-pulled`), and a disk that was to be slow was told so
too late (`s2-start-waits-fat32`). Corrected. 4 were left out each time.

The third part ran on the same day (`5bc7c00`, the programs at `6c40b23`): 1044 scenarios and 4,924 tests of the build machine (from
this run on those of the SDK with its windows are among them), in 64 minutes. With one processor and with four 1039 passed, one failed, and 4 were left out:

* `m8-iso-memory-full`, with four: **DuffOS had grown.** Started from the CD with 128 MiB and four processors, the icons of the desktop
  found no room any more. So 192 MiB are asked for since, and the scenario has one processor.
* `d8-swap-it`, with one: the place on the disk that cannot be read held memory of the Task Manager, and not of the program of the test. The Task
  Manager is closed before now.

Then the first run for `main` with all of phase 7, version 0.7.0 (`0336329`, the programs at `ff11bcf`), in 65 minutes: 1040 scenarios passed with one processor
and 1040 with four, 4 were left out each time, none failed, and all of the 4,924 tests passed.
The same with the key of DuffOS and its licences in it (`8d7d294`, the programs at `7a8acdf`, 31 December), in 67 minutes, with 4,928 tests.

**The jobs on Windows** have run last on 11 December 2026, with the 144 scenarios of
version 0.6.0: 23 to 27 for each job, in 10 to 17 minutes. Since 0.7.0 they are twelve, each is
stopped after two hours, and they run only if somebody starts them by hand and asks for them. With the scenarios
of today they were never tried: some will fail for reasons of their own.

The release workflow (`release.yml`, for a tag) runs this CI too, with
one difference: when the CI of a push to `main` has passed for the tagged
commit, and each of its jobs with scenarios on Linux ran with the programs that
`scripts/apps-commit.txt` names, the scenarios are not run again.
`scripts/scenarios-passed.sh` looks for that run and says in the log what
it found; without such a run the release runs them. The Linux job,
which builds, checks and starts the files that are published, always runs.

## 5. Manual checklist

For a machine the scenarios cannot drive, VMware in particular. Build the
normal image first (`cargo xtask vmware` or `cargo xtask image`), boot it,
and go through the list. The serial log (`build/vmware/serial.log` or
`build/serial.log`) holds everything the screen showed during the boot.

Boot

- [ ] The boot log scrolls by on a black screen, one line per step, and
      ends with the desktop. No line starts with `[FAILED]`.
- [ ] The serial log has the same lines, from `Initialized serial port` to
      `Started desktop`.
- [ ] The log names the display mode, the amount of RAM, every PCI device,
      the disk, both partitions and the mounted volume.
- [ ] F8 held down while the machine starts (a virtual machine has to have the
      keyboard by then, so click into it at once): a list with *Start DuffOS*,
      *Safe mode*, *Recovery*, *Settings of the computer* and *Turn off*. The arrow keys go
      through it. Nothing pressed for thirty seconds: DuffOS starts.
- [ ] *Safe mode* from there: *Safe mode* beside the clock, a small screen, a
      crossed-out sign of the network, and `ipconfig` says why. The next start
      has everything again as it was set.

Desktop

- [ ] A calm background with seven icons in one column at its right
      edge, each with a small arrow in its corner, and a taskbar along
      the bottom with "Menu" and the clock. No window, and nothing else.
- [ ] "Menu" (or Ctrl+Esc) opens a Command Prompt; a double click on the
      icon "Home" opens a File Explorer.
- [ ] The pointer follows the mouse. What it is over lights up: a button of
      a title bar, a button on the taskbar, a row of the file list, an item
      of a menu.
- [ ] A click on a window brings it to the front. Alt+Tab goes to the
      window that was in front before.
- [ ] A window can be dragged by its title bar, and not out of reach. Its
      edges and corners change its size, and the pointer shows that before
      the button goes down. Nothing flickers while it moves.
- [ ] A double click on the title bar fills the screen above the taskbar;
      another one goes back. The three buttons put the window away, fill
      the screen and close.
- [ ] A window dragged to the left or the right edge of the screen: an
      outline shows that half, and letting go puts the window there; near a
      corner it is a quarter, at the top all of the screen. Dragged away
      from there it has its old size again. The Windows key with an arrow
      does the same, with D it shows the desktop, and pressed and let go
      alone it opens the Menu. (In a virtual machine the host may keep that
      key for itself.)
- [ ] A click on a taskbar button brings its window to the front; a click
      on the button of the window in front puts it away, another one brings
      it back.
- [ ] "Menu" opens Notepad, File Explorer, Command Prompt and Calculator, each
      as often as wanted, up to twelve windows; Player, Camera, Settings, Task
      Manager, Registry Editor, Disks, Backup, Install DuffOS and Programs and
      Updates open once, and choosing them again brings their window to the front.
- [ ] Two windows of one program share a button, which shows "2". A click
      on it, or the pointer resting on it, shows a small picture of each
      window; a click on a picture brings that window to the front, the
      cross beside its title closes it.
- [ ] `/samples/hello.app --windows` opens three windows, one of them a tool
      without a button of its own. Put away and brought back, the main window
      takes the tool with it; each window says what was done to it last. The
      key N opens further ones, up to eight in all; the main window closed
      takes all with it.
- [ ] A click chooses an icon of the desktop, a double click opens it.
      Ctrl and a click takes one more in, or out; Shift and a click
      takes a run; dragging across the background draws a frame, and
      what it touches is chosen.
- [ ] Icons that are dragged go with the pointer, faint, while the ones
      in their cells stay as they are; no empty frames are shown. On a
      screen wider than 1280 pixels (1440x900, 1920x1080) icons can be
      put at the left edge as near to it as they stand to the right one.
- [ ] What is chosen can be dragged to other cells, several icons
      together as well. Dropped onto the icon "Documents" it goes into
      that folder. After a restart every icon stands where it was put.
- [ ] A click on the background, or Ctrl+Alt+D, gives the keyboard to
      the desktop: the arrow keys go from icon to icon, a letter to the
      next icon that begins with it, Shift and the arrow keys choose
      several, Alt and the arrow keys move what is chosen, Enter opens.
      Ctrl+Alt+D puts the open windows away, and brings them back when
      it is pressed again.
- [ ] "New", then "Folder", in the menu of the desktop makes a folder
      where the pointer was, with its name ready to be typed over. F2 gives it
      another name, under the icon. Ctrl+C and Ctrl+V put a copy beside
      it; Delete sends what is chosen to the Recycle Bin, without a
      question, and the picture of the bin shows that it holds something.
- [ ] "Sort by", then "Name", in the menu of the desktop puts the icons
      back in order, down the columns from the upper right corner.
- [ ] `echo hello > /Home/Desktop/note.txt` at the Command Prompt puts an
      icon "note.txt" on the desktop, below the seven, at once; a double
      click opens it in Notepad; `rm /Home/Desktop/note.txt` takes it
      away.
- [ ] The right button opens a menu on the desktop ("View", "Sort by",
      "Refresh", "New", "Paste", "Paste shortcut", "Open the folder
      Desktop", "Settings", each with a picture in lines), on an icon
      ("Open", "Cut", "Copy", "Rename", "Delete", "Properties"), on a
      title bar, on a taskbar button and on the empty part of the
      taskbar; Escape or a click somewhere else closes it. Shift+F10
      opens the menu of what is chosen without the mouse.
- [ ] "View", "Sort by" and "New" have an arrow at their right. Resting
      on one of them, or a click on it, opens its menu beside it
      ("Show the icons" with a mark; "Name", "Kind"; "Folder", "Text
      file"); the item stays marked while the pointer is in that menu.
      Going straight from "New" to "Text file", across "Paste", keeps
      the menu of "New" open. Resting on another item puts it away.
      A click on one of its items does what the item says.
- [ ] With the keys: the arrow to the right, or Enter, on "Sort by"
      opens its menu with "Name" marked; up and down move in it; the
      arrow to the left, or Escape, puts it away and leaves the menu of
      the desktop open; Enter chooses. Near the right edge of the
      screen the menu of an item opens at the left of the menu.
- [ ] The Task Manager lists "Desktop" without a window. Ended there, it
      is back within a second, and the icons with it.
- [ ] The clock shows the date and the time of the host.

Notifications

- [ ] `/samples/faults.app notify` tells five things and wants to tell a
      sixth, which is refused. No more than three panels stand at the lower
      right, each with the name Faults; they go after eight seconds, but not
      while the pointer is on them, and the one about a problem stays until
      it is answered. A bell stands beside the sign of the network then.
- [ ] A click on the clock, or the Windows key with N: the list, with the
      date above. The arrow keys go through it, Delete throws one away,
      "Clear" all of them, Escape closes it.
- [ ] With "Do not disturb" nothing comes up, and the bell shows that there
      was something.
- [ ] The timer of Clock, set to some seconds, with another window in front:
      its notification, and a click on it brings Clock to the front.

Italian

- [ ] A Notepad with something typed, a File Explorer, the Registry Editor
      and Settings open. In Settings, "Language", "Italiano": the Menu, the
      menus of the taskbar and of the title bars, the date and every open
      window are in Italian at once, nothing is cut off, and what was typed
      is still there. Settings asks whether to take the Italian keyboard.
- [ ] In the File Explorer: a new folder, a copy of a file, "Proprietà", and
      the Recycle Bin. New things and copies are named in Italian; the
      folders have the names they have on the disk.
- [ ] The menus of the desktop and of its icons, F2 on "Cestino"; Clock,
      installed from `/samples`: both in Italian.
- [ ] The Command Prompt: `help`, `help grep`, `frobnicate`, `rm -r` with a
      folder that is not empty (`n` and `s` answer): Italian, and no line wider
      than the window. `ls -l` and `set` write what they write in English.
- [ ] The Task Manager, open while the language is changed: its boxes, columns
      and buttons follow, and no word is cut off.
- [ ] The Calculator, Archive, Pictures, the PDF Viewer and Player: Italian; the
      key for the decimal sign of the Calculator is a comma. "English" in
      Settings brings everything back.

Keyboard and mouse

- [ ] Settings, "Keyboard", "Add...", the layout that is printed on the keys;
      "Up" takes it to the top, where it is in use. In the field below, the
      letters with accents and the characters with AltGr are where they stand
      on the keys. On an Italian keyboard, AltGr and `ì` is `~`, AltGr and `'`
      is `` ` ``.
- [ ] The taskbar shows the sign of the layout in use (IT, US). A click on it,
      or the Windows key with the space bar, changes to the other one, also in
      the middle of a line. (In a virtual machine the host may keep that key.)
- [ ] A mouse on USB with a button at its side for "back": in the File
      Explorer it goes back.
- [ ] `reg set system/mouse/speed = 9` and `= 1`: the pointer is faster and
      slower. `reg set system/mouse/left-handed = yes` changes the buttons.

Beside a program that computes

- [ ] `/samples/faults.app loop` three times, each at a Command Prompt of its
      own: typing in Notepad, the menus and the pointer are as quick as
      before. (They end with Ctrl+C, or in the Task Manager.)
- [ ] In the Task Manager, "Low priority" in the menu of one of them: it has
      less of the processor than the others, and "Normal priority" gives it
      back.

Command prompt

- [ ] `help` lists the commands; `ls`, `cd docs`, `pwd`, `cat shell.txt`
      work as described there.
- [ ] `mkdir /tmp/test`, `echo hello > /tmp/test/a.txt`, `cat /tmp/test/a.txt`
      work. `rm -r /tmp/test` asks whether the folder is to go with everything
      in it: with `n` it stays, with `y` it is gone.
- [ ] `cat samples/numbers.txt | sort -rn | head -n 3`, `ls /docs | grep net`
      and `find / -name '*.txt'`: each command reads what the one before it
      writes.
- [ ] `for i in 1 2 3; do`, Enter: the prompt is `> `. `echo $i; done`, Enter:
      1, 2 and 3. Ctrl+C gets out of a line that is not finished.
- [ ] `notepad /tmp/hello.sh`, with the line `echo "Hello $1"`, saved; then
      `/tmp/hello.sh Anna` answers. `/System/Apps/prompt.app /tmp/hello.sh Anna`
      does it in a window of its own, which stays until Enter.
- [ ] `help sort` says more about one command.
- [ ] `calc '2 * (3 + 4)'` says 14. `cd /tmp`, `zip docs.zip /docs` and `unzip
      -l docs.zip`: the archive, and what is in it.
- [ ] `dmesg` shows the boot log; Page Up and the wheel scroll back.
- [ ] Up brings the last command back; Ctrl+C stops `cat samples/numbers.txt`.
- [ ] A wrong command (`frobnicate`, `cat nothing`, `rm /`) is answered with
      one line that says what is wrong.
- [ ] Dragging selects text, Ctrl+C copies it, the right button offers
      Copy, Paste and Select all, Ctrl+V pastes onto the command line.
- [ ] The window can be made larger and smaller; the text is wrapped again.
- [ ] `notepad` opens an empty Notepad, `notepad /readme.txt` one with
      that file.
- [ ] `echo kept > /tmp/kept.txt`, `sync`, and then the machine switched off
      at once, not shut down: the next start says that the volume was not
      unmounted cleanly and checks it, and the file is there. The same with
      half a minute of doing nothing in place of `sync`: the next start
      checks nothing.

Notepad

- [ ] The title says "Untitled - Notepad"; typing puts a star in front.
      Line numbers stand at the left.
- [ ] File > Save asks for a name and a folder; afterwards the title shows
      the name without the star, and the file is in the File Explorer.
- [ ] Undo, redo, cut, copy, paste, select all and find work from the Edit
      menu, with their keys, and (but for find) from the right button.
- [ ] A click puts the caret, a double click selects a word, dragging
      selects, the wheel scrolls.
- [ ] Text copied here can be pasted at the Command Prompt, and the other
      way around.
- [ ] Closing a window with changes asks "Save", "Don't save" or "Cancel".
      The right button on the question offers the same three.
- [ ] `notepad /Home/Pictures/Sunrise.bmp` says that the file is not text
      instead of showing it.
- [ ] Ctrl+P with a text of several pages: "Save as PDF", a paper, all pages or
      some; a folder and a name; then the file is there and opens in the PDF
      Viewer with a double click. The same name once more asks first. Escape
      while it prints leaves no file behind.
- [ ] The printed file on another computer: it opens there, looks the same, and
      a real printer prints it in the size it has.

File explorer

- [ ] It starts in Home with the folders Desktop, Documents and
      Pictures; the places at the left go to Home, Documents, Pictures,
      Computer and Recycle Bin. In Desktop, a folder of Home, the seven
      icons are files that end with `.link`, of the kind "Shortcut";
      Enter on `Notepad.link` starts Notepad, and Alt+Enter says where
      it leads.
- [ ] Computer shows the disk under "Disks": its name (DUFFOS), a bar
      that is filled as far as the disk is, and "52 MB free of 82
      MB" or so. A double click or Enter opens it: the folders docs,
      Home, samples, System and tmp. The arrow up (or Backspace) leads
      back to the disks, with the disk selected, and is grey there.
      Delete, F2, Ctrl+V and "New" do nothing to a disk: the line at
      the bottom says to open it. The icon "Computer" on the desktop
      opens the same view.
- [ ] The way at the top reads "Computer > DUFFOS > Home > Documents"
      in Documents. A step lights up under the pointer, and a click on
      it goes there; the last step, where the window is, does not.
- [ ] The list shows name, size ("1 KB") and date ("Today 12:50"); a click
      on a heading orders it, the line at the bottom counts the items.
- [ ] A double click (or Enter) opens a folder; the arrows at the top (or
      Backspace) go up and back. A double click on a text file opens it in
      Notepad, one on `Sunrise.bmp` in Pictures.
- [ ] "New" makes a folder and a text file. The right button on a file
      offers Open, Cut, Copy, Compress to ZIP, Rename, Delete and
      Properties, among others; Delete sends the file to the Recycle Bin,
      and the line at the bottom says so. Shift and Delete ask first, and
      delete for good.
- [ ] Ctrl and a click selects one file more, Shift and a click a run,
      Ctrl+A everything. The line at the bottom says how many are
      selected; Delete sends all of them to the Recycle Bin, Alt+Enter
      counts them and what they hold, and the right button on one of
      them offers Open, Cut, Copy, Compress to ZIP, Delete and Properties
      for all.
- [ ] Typing shows only the names that contain what was typed; Escape
      shows all again.
- [ ] A folder made at the command prompt appears without doing anything.

Archives

- [ ] Three files of `/docs` copied to Documents, all three selected,
      "Compress to ZIP" in the menu of one of them: the archive is beside
      them, and has a picture of its own.
- [ ] "Extract here" in the menu of the archive: a folder with the three in
      it. The same once more makes a second folder, or asks in the window of
      Archive, where each answer does what it says.
- [ ] A double click on the archive shows what is in it. A text in it opens in
      Notepad; "Add..." puts another file in; one is chosen, and "Extract..."
      asks for the folder. A file let go on the window goes into the archive.
- [ ] A ZIP and a `.tar.gz` that another computer has made (on a second stick,
      with FAT32, or from the network with `curl -o`), with names that have accents:
      they are unpacked, and the names are right.

Pictures

- [ ] A photograph of a camera or a telephone, 12 million pixels or more: how
      long until it shows, and whether the window can be moved meanwhile. One
      that was taken upright stands upright.
- [ ] + and -, and the wheel, which keeps what is under the pointer there; 0
      and F; the picture dragged with the mouse; R turns it. Left and Right go
      through the folder. Nothing flickers.
- [ ] A GIF that moves: at its speed, and the Task Manager shows less than half
      of a processor for it. The space bar stops it.
- [ ] A picture let go on the window is shown. Delete puts it into the Recycle
      Bin, after which the next one shows.

PDF documents (none is on the volume: another computer can put some onto a second
stick, with FAT32, or `curl -o` fetches one)

- [ ] A letter, a bill, a book of hundreds of pages, something that was
      scanned, a form that is filled in, best from as many programs as there
      are at hand: does each look as in another viewer? What is missing is said
      at the bottom.
- [ ] The arrow keys, Page Down and the wheel; `+`, `-`, F, W; Ctrl+G and a
      number; O and a heading; a link, and Alt+Left back.
- [ ] Ctrl+F and a word: the places are marked, F3 goes on. Text marked with the
      mouse and copied is the same in Notepad, with its spaces and accents.
- [ ] One with a password: a wrong one is asked for again, the right one opens
      it.
- [ ] Ctrl+P and two pages of it: the file has these two.
- [ ] "Licences..." in the menu of the right button: a second window, which can
      be read to its end.

Player (no music is on the volume either)

- [ ] A folder with an album in FLAC, one song of which runs over into the next:
      a double click on the first plays all of them, and between two there is
      no gap, no crackle and nothing twice. The title, the artist, the album and
      the cover are right.
- [ ] An MP3 with a variable rate and one of an hour: the length it says, and
      where it goes on after a press of the arrow keys and after a click far
      into the knob's way: the same place as in another player.
- [ ] Ogg Vorbis and WAV, at 44,100 and at 96,000: none too fast or too slow.
- [ ] Space, Ctrl and the arrows, Enter in the list, R; the sign of what is
      played goes with the song. The keys for music of a keyboard, with another
      window in front.
- [ ] Louder and softer in Player: everything else stays as loud as it was.
- [ ] A text that is called `letter.mp3` in the middle: passed over, with a sign
      in the list, and a sentence when it is chosen itself.
- [ ] Beside `/samples/faults.app loop`, and while a large file is copied: it
      plays on.

Calculator

- [ ] `0.1+0.2` typed: `0.3` shows below before Enter. `200+10%` is 220. The
      same with the keys of the window and the mouse.
- [ ] Alt with 2 and 3: functions, and whole numbers in four bases. Closed and
      opened again, it is the kind it was.
- [ ] A term with a mistake says in words what is wrong, and where.
- [ ] Ctrl+H: the terms before, and a click on one brings it back. Ctrl+C
      copies the result.

Recycle Bin

- [ ] A file deleted in Documents and an icon deleted on the desktop are
      in the Recycle Bin, which opens from its icon and from the place
      at the left of the File Explorer: each with its name, where it
      was, its size and when it was deleted.
- [ ] Enter on a thing in the bin opens nothing: the line at the bottom
      says "This is in the Recycle Bin. Restore it first."
- [ ] "Restore" in the menu of a thing puts it back where it was. If the
      folder it was in has been deleted since, the folder is made again;
      if something of its name is there, a question offers "Keep both",
      and the thing comes back as "... - restored".
- [ ] Delete on a thing in the bin, and "Delete for good...", ask and
      say that it cannot be brought back.
- [ ] Icons dragged onto the icon of the Recycle Bin are deleted.
      "Empty the Recycle Bin..." in the menu of that icon, and in the
      menu of the empty part of the bin's list, asks with how many
      things there are; afterwards the icon is that of an empty bin.
- [ ] In Computer > DUFFOS > System the menu of a file says
      "Delete...", with dots: deleting there asks first and is final.
- [ ] A shortcut whose target was deleted says so when it is opened and
      offers to delete the shortcut; "Delete" sends it to the bin.
- [ ] `ls /System/Recycle` at the Command Prompt shows a numbered folder
      and a record for each thing in the bin, and `cat` of a record its
      three lines: what it is, where the thing was, when it was deleted.

Shortcuts

- [ ] In the File Explorer, "Shortcut on the desktop" in the menu of a
      text file, of a folder and of `notepad.app` in Computer > DUFFOS >
      System > Apps puts an icon for each on the desktop, and the line at the
      bottom says so. The one for the program is called "Notepad 2",
      because "Notepad" is there, and starts Notepad.
- [ ] Two files copied in the File Explorer, then "Paste shortcut" in
      the menu of the desktop: two shortcuts where the menu was opened,
      and the files are where they were.
- [ ] `cat` of one of them at the Command Prompt shows its two lines.
- [ ] Three of the first seven icons deleted; "Put the standard icons
      back" in Settings, "Desktop", names the three it wrote again, and
      a second press says "None of the seven is missing."

Dragging

All of it needs the pointer, which no script moves in VMware: there it
is done by hand, or not at all.

- [ ] A file pressed on in the list of a File Explorer and moved goes
      with the pointer, its picture and its name beside it. Over the
      list of a second File Explorer that list gets a frame; let go,
      the file is in that folder, selected, and gone from the first.
- [ ] With Ctrl held a plus is beside the pointer, and letting go
      copies the file: it is in both folders.
- [ ] Three files chosen with Ctrl and dragged by one of them go
      together, as "3 things"; let go on the row of a folder, they are
      in that folder.
- [ ] A file let go on "Documents" at the left is in Documents; one let
      go on "Recycle Bin" there is in the bin.
- [ ] A folder dragged onto its own row, or into a window that shows a
      folder inside it, has a crossed circle beside the pointer, and
      letting go does nothing. Escape on the way leaves everything as
      it was, and what was chosen is still chosen.
- [ ] In a folder with more files than the window shows, a file held at
      the upper or the lower edge of the list makes the list move.
- [ ] A file let go on the empty desktop has its icon where it was let
      go, also after a restart. An icon dragged into a File Explorer is
      in that folder and off the desktop.
- [ ] A file let go on the icon of a folder is in the folder; on the
      icon of the Recycle Bin, in the bin; on the icon of Notepad, open
      in a new Notepad.
- [ ] A file let go on an open Notepad is opened there, after the
      question about unsaved changes if there are any. Two files, or a
      folder, have the crossed circle.
- [ ] "cat " typed at the Command Prompt and a file let go on its
      window: the path stands behind it, in quotes if it holds a
      blank, and Enter shows the file.
- [ ] Over Settings the crossed circle shows, and letting go does
      nothing.
- [ ] With a file carried, the pointer resting on the taskbar button of
      a window that is covered or minimized brings that window to the
      front; a button of several windows shows their pictures, and
      resting on one brings that window. The file can be let go there.
- [ ] Alt+Tab while a file is carried: it is carried no further, and
      the next click is a click.

Settings

- [ ] The boot log says which size the screen has and why (`Screen size
      ...`) and how many sizes can be chosen.
- [ ] "Display" lists those sizes. Choosing one and "Restart now" brings
      the system back at that size, with the windows, the icons and the
      taskbar laid out for it. "Automatic" and another restart go back.
- [ ] "Desktop": the switch takes the icons away and brings them back at
      once; a colour changes the desktop at once.
- [ ] "Taskbar": the switches change the buttons and the clock at once.
- [ ] "Keyboard": with the switch off, no menu names keys beside its
      items any more: the menu of the desktop ("Refresh" without "F5",
      "Folder" under "New" without "Ctrl+Shift+N"), the menu of an icon,
      the menus of Notepad and of the File Explorer, the menu of a text
      field. The menus are narrower, and the keys do what they did.
      With the switch on again the keys are named again.
- [ ] "Start": what this computer can do at its next start, and why not the
      rest. *Safe mode* and "Restart now"; the start after that is like any
      other, and the page says *As usual* again.
- [ ] "System": the switch for disks that are plugged in (see "Sticks" below), and
      "Manage disks...", which opens *Disks*.
      "About": on a computer with several processors, "Processors..." has
      DuffOS use one of them after the next restart, and says so until then. On an
      installed DuffOS with swap, "Swap..." does the same for that.
- [ ] "Appearance": light and dark, and the seven accents, everywhere at once.
- [ ] "Notifications": with "Do not disturb" on, nothing comes up.
- [ ] "Sound": the slider, silence, and the test, which is heard at the left and
      then at the right.
- [ ] "Power": on a computer without a battery what the power button does and
      nothing about a battery, a brightness or a lid; on a laptop see section 6.
- [ ] "Date and time", without the time from the network: a date and a time
      are typed, or counted with the arrow keys; "Set" changes the clock of
      the taskbar, and it is right after a restart, too. The 31st of February
      is refused in words. The place where one is, from the list: the page says when
      the clocks change the next time and what time it will be then. The minute
      before that set by hand: a minute later the clock has gone on by an hour, or
      back, on the taskbar and in the date of a new file.
- [ ] After a restart everything is as it was set.
- [ ] `reg system` at the Command Prompt lists what was set, and `reg set
      system/desktop/colour = Sand` changes the desktop at once.
- [ ] `reg set system/appearance/theme = dark` turns everything dark while
      it is open: the desktop, the taskbar, every window and what is in it;
      nothing light is left, and everything can be read. `reg set
      system/appearance/accent = Teal` changes the colour of what is chosen
      and of the button that is meant. `reg rm` with either key brings back
      what was there.

Programs

- [ ] The boot log has `Verified user space (6 test programs ...)`.
- [ ] `/samples/hello.app /samples/hello.txt` prints where it runs and the
      text of the file. `cd samples`, then `hello.app` alone works too.
- [ ] `/samples/faults.app read-kernel` is ended: the prompt says that it
      tried to read memory of the kernel, the log has an `[ WARN ] Ended
      Faults ...` line, and the prompt goes on. `faults.app` alone lists
      the other things it can try.
- [ ] `/samples/curves.app`, twice, for some minutes beside each other: the
      line at the bottom of each stays grey, and the number in it grows with
      the pictures.
- [ ] `/samples/threads.app` ends with `everything is as it has to be`;
      `/samples/threads.app load 60` works for a minute with eight threads,
      and with several processors the Task Manager shows more than one of them
      busy. `/samples/threads.app alone` has one thread take all the memory it
      gets and another one panic, and ends with `I am still here`.
- [ ] `reg set system/programs/peek = /samples/peek.app` puts Peek into
      the Menu, with its own picture; it starts from there. `reg rm
      system/programs/peek` takes it out again.
- [ ] In the File Explorer a text file opens in Notepad. "Open with..."
      in its menu lists Notepad (and Peek, while it is registered). A
      file named `data.xyz` brings the list of programs to choose from.
- [ ] `echo words > /Home/fake.app`, then Enter on it in the File
      Explorer: a message says that it holds text and was not started.

What a program may do (Peek serves as a program that nobody knows: `cp
/samples/peek.app /Home/peek.app`, `echo . >> /Home/peek.app`. The sample itself is
not asked about)

- [ ] `/Home/peek.app` in the File Explorer, and with Ctrl+O a text of `/docs`, then
      with the arrow to the right the next one: no question. With Ctrl+O a text of
      Documents, where there are two or more: no question either, it was chosen. The
      arrow to the right: the screen goes dark, and the panel of the system says
      "Peek wants to", what that is, which file the program is, and that nobody has
      checked it. *Refuse*, which is what Enter does: Peek says that it has no
      permission to read the other files, and is not asked about any more.
- [ ] Settings, "Permissions": Peek is in the list, its switch off. On: the arrow
      goes to the next text of Documents. Off again while it runs: it does not any
      more. "Forget", and the question comes again.
- [ ] Without any permission: a text of Documents let go on the window of Peek
      shows, and so does one that "Open with..." opens in it. The next one beside it
      does not.
- [ ] A game or a tool from before 0.7.0, if there is one: asked about once, with
      four things it may do, and then it goes on as it always did.

Installing

- [ ] In the File Explorer, `/samples/clock-2.0.0.duff` has the picture of a
      package. Opening it starts the Installer, which names Clock 2.2.0,
      `/Apps/Clock` and the room it takes, says that it is not signed:
      nothing says who made it, and that it asks for no permissions. It asks in its
      own window: nothing covers those facts. At the lower left is a box with a tick, "Put a shortcut on the
      desktop", at the lower right the buttons "Install" and "Cancel".
      "Install" ends with "Clock 2.2.0 is installed" and "It is in the Menu and
      on the desktop now.", in the same window, with the button "Close".
- [ ] Clock is in the Menu, between Player and Settings, and starts. H changes
      between 24 and 12 hours. Its icon is on the desktop, below the last one,
      with the face of a clock for a picture; a double click starts the program.
- [ ] Opening `clock-2.3.0.duff` asks "Replace Clock 2.2.0 with version
      2.3.0?", without a box. Afterwards Clock shows the
      seconds too, and still counts the hours the way it was left; the
      desktop has the one icon it had, which starts the newer version.
- [ ] Settings, "Apps", lists Clock 2.3.0 and what its file holds (about 410
      KB). "Uninstall" asks, and says that the shortcut on the desktop goes
      too; then the list is empty, Clock is gone from the Menu and from the
      desktop, `/Apps` holds no folder for it, and `reg system/installed`,
      `reg system/programs` and `reg apps/clock` each say that nothing is
      stored.
- [ ] Installed again with the box cleared (a click on it, or Shift+Tab
      and the space bar): "It is in the Menu now.", and no icon. "Put on
      the desktop" in Settings, "Apps", makes the icon after all.
- [ ] With a test build: `/samples/faults.app packages /tmp` writes
      packages that are wrong. Opening `/tmp/changed.duff` and
      `/tmp/escapes.duff` each ends in a message that says what is
      wrong, and "Nothing was changed."

Task Manager

- [ ] Ctrl+Shift+Esc opens it. The list shows the open windows, the
      programs without a window and the tasks of the system; the memory
      of each program and the numbers change every second.
- [ ] With several processors: a program that never rests
      (`/samples/faults.app loop`) has its part of the whole, 25 % on a
      computer with four, and everything else goes on as if it were not
      there.
- [ ] "Switch to" brings the chosen window to the front. "End task" on a
      Notepad with changes asks first; on a File Explorer it closes the
      window.
- [ ] With a `crash-test` build: after `crash stall` at a Command Prompt
      its row says "Not responding" within a few seconds; "End task"
      takes the window away at once, and the log has `Ending command
      prompt (window ...) at the request of the user; it does not answer,
      so it is not asked`.
- [ ] With a `crash-test` build, a Notepad with something typed beside it:
      `crash detached /samples/faults.app hold`, and then `crash memory end`:
      the memory runs out, Faults is ended, a notice names it, and nothing is
      lost in Notepad. `crash memory end` once more takes the next program, and
      so on; the Desktop and the taskbar stay.
- [ ] Two Notepads are open: the memory of the second one is about 420 KiB
      less than that of the first, which has the code of both in its number.
      When the first one is closed, the number of the other one grows by that.
- [ ] With a `crash-test` build: `crash program` at a Command Prompt
      closes that window and nothing else; a notice says that the system
      closed it and why, and the log has the `[ WARN ] Ended Command
      Prompt ...` line.

Registry Editor

- [ ] It is in the Menu below the Task Manager, with a blue picture of three
      rows. On a new system the folders below `system` show values in grey,
      marked "(default)".
- [ ] A click on a folder shows its values; a click on a value puts it
      below, a double click goes into its field. A switch flips with a
      click, and "Save" stores it: Settings shows the change, and so does
      `reg` at the Command Prompt.
- [ ] A number with a letter in it is refused, in red, and nothing is
      stored; "Cancel" puts the number back.
- [ ] "New value" with `apps/try/count = 3` in the branch `apps` makes the
      folder `apps/try`; "Delete" asks, and takes the value and its
      folder away.
- [ ] The field at the top finds a value by a word of its key or of its
      text, in every folder; Escape there empties it.
- [ ] `reg set system/desktop/colour = Sage` at the Command Prompt shows
      in the window within a second, and the desktop takes the colour.
- [ ] The window can be made as small as it allows: the lists and the
      buttons stay readable.

Clock

- [ ] Four pages at the left, each with a drawn picture (no emoji):
      Clock, Alarms, Timer, Stopwatch. A click, the arrow keys on the
      list, or Ctrl+1 to Ctrl+4 change the page.
- [ ] Clock: large digits and the date. The switches "24 hours",
      "Seconds" (in 2.1.0) and "Dial" change what is shown and are there
      again when Clock starts the next time; H changes the hours too.
      Counted to 12, the date says "before noon" or "after noon".
- [ ] Alarms: "New alarm" begins at the next minute. + and - change the
      hour and the minute, the letters M T W T F S S the days, and 5, 10
      or 15 min what "Snooze" waits. A second alarm with the same time
      and name is refused, in red. A click on a row changes it, "Delete"
      takes it away; the switch on the row turns it off. The line at the
      bottom says when the next one rings. Six at most.
- [ ] An alarm rings at its minute, also with Clock put away or behind
      other windows: the window comes to the front with a panel that
      blinks, "Snooze N min" and "Dismiss". An alarm without days is off
      after it rang.
- [ ] Timer: + and - for hours, minutes and seconds, or 1, 3, 5, 10, 15,
      30 minutes at a click; "Start", "Pause", "Resume", "Reset", and
      "+1 min" while it runs. The ring of dots empties; when the time is
      over the window comes to the front, "Again" or "OK".
- [ ] Stopwatch: the red hand goes round once a minute, the small one
      once in 30 minutes; the digits count hundredths. "Lap" adds a row
      with the lap and the total; with three or more, the fastest is
      green and the slowest red. Stopped, "Lap" becomes "Reset".
- [ ] The window can be made as small as it allows: nothing lies over
      anything else.

Shutdown

- [ ] "Shut down" in the Menu with a Notepad that holds changes asks about
      them first; "Cancel" leaves everything as it was.
- [ ] `reboot` (or "Restart" in the Menu) shows the shutdown log
      (`Stopped ...`, `Unmounted /`, `Restarting`) and the machine starts
      again; files made before are still there.
- [ ] `shutdown` shows the same log, ending with `Powering off`, and the
      machine turns off.
- [ ] The next boot does not say that the volume was not unmounted cleanly.
- [ ] The power button of the machine (in QEMU `system_powerdown` at its
      monitor; in VMware *Shut Down Guest*, if that reaches a guest without
      VMware's tools, which nobody has tried): the same as *Shut down* in the
      Menu, with the question of a Notepad that holds changes and what *Cancel*
      does. The log has `The power button was pressed`.
- [ ] After `reg set 'system/power/power button' = nothing` a press is in the
      log with what keeps it from doing anything, and the machine stays on.
      `reg rm 'system/power/power button'` brings it back.

Another size of the screen (nobody has tried it anywhere but in QEMU; the machine of
`cargo xtask vmware`, and one of VirtualBox with each of its three graphics controllers)

- [ ] `dmesg` has `Started display driver (VMware SVGA II, ...)`; with VBoxSVGA and VBoxVGA it is
      `Bochs display`.
- [ ] Settings, *Display*, 1024x768: the window of the virtual machine gets that size, the picture is
      whole and sharp, the question is in the middle and counts down. No answer: after 15 seconds
      the old size is back, and every window is where it was.
- [ ] The same once more, with the pointer in all four corners, the Menu, and *Keep*.
- [ ] A window moved about quickly, and something typed into the Command Prompt: nothing old stays on
      the screen, nothing is missing at the lower and the right edge.
- [ ] One window maximized, another in the right half (system key and Right), 1920x1080, *Keep*: both
      fill what they should. After a restart the size is there.
- [ ] The largest size of the list; if it is larger than the monitor, wait for the way back.
- [ ] Full screen and back, the virtual machine suspended and resumed: the picture is right, and another
      change works.
- [ ] Locked and unlocked, signed out and in: all in the size that was kept. The shutdown says `Stopped
      display driver`.
- [ ] On a real computer *Display* says that the size counts from the next start, and so it does.

Sound (a machine with Intel HD Audio, which VMware calls *HD Audio*; for QEMU
see "Running in QEMU" in the README)

- [ ] The boot log has `Detected sound controller at ...`, lines about its
      codec, and `Started sound (...)`, before the desktop.
- [ ] `/samples/beep.app` plays the A that instruments are tuned by, for half a
      second, from both sides; `/samples/beep.app 440 10000` in two Command
      Prompts, the second with 1000 for the height: both are heard, without a
      crackle, also while windows are moved.
- [ ] The loudspeaker beside the clock while it plays: a click opens the panel;
      the slider, the wheel over the sign, and `M`: quieter, louder and silent,
      at once and without a click in the sound. After a restart it is as loud as
      it was.
- [ ] The keys for louder, softer and silent, if the keyboard has them and the
      host passes them on: the volume shows for two seconds above the taskbar,
      with a short tick, and Notepad in front can be typed into all the while.
- [ ] `/samples/beep.app list` in a second Command Prompt names the programs
      that play. The Task Manager has the task `sound` the whole time, and it
      uses nothing of the processor some seconds after the last one has ended.
- [ ] Shut down while something plays: it stops, and the log has `Stopped sound
      (... played, ran dry 0 times)`.

Printers (one on the network of the machine: a real one, or a system in between
that shares its own over IPP)

- [ ] Settings, "Printers", "Add a printer..." and its address, as it stands on
      the printer or in its own menu: it says what it is, and is in the list.
      An address where nothing is, and that of a router: a sentence each.
- [ ] "Print a test page": one page with the frame whole on all four sides and
      the colours in their order.
- [ ] Notepad, Ctrl+P: the printer is below "Save as PDF" and offers copies,
      both sides and colour if it has them. The window that shows how far it is
      stays until the paper is out; Notepad can be closed meanwhile.
- [ ] The paper taken out before a document of several pages: the window says
      so, and goes on when there is some. Another document given up with
      "Cancel": the printer stops, and has no job left.
- [ ] A PDF in the PDF Viewer, all of it and two pages of it.
- [ ] The printer removed from the list: Notepad does not offer it any more.

Installing DuffOS (a machine with the ISO image in its CD drive and an empty
disk of 1 GB or more; see "Installing DuffOS" in the README)

- [ ] The icon "Install DuffOS" on the desktop, and the same in the Menu. The
      list has the disk, with its name and size and "empty", and the CD is not
      in it.
- [ ] "Use the whole disk", the plan, which says what will be done, and the
      button, which stays grey until the box is ticked. The panel that asks
      once more has the keyboard on "Cancel"; that leaves everything as it was.
- [ ] Once more to the end, with Notepad open beside it, which goes on as
      usual. Then the CD out and "Restart now": DuffOS starts from the disk,
      and what is saved there is still there after another restart.
- [ ] From the CD again: the disk is described as one with DuffOS, and "Repair
      the DuffOS that is there" can be chosen. A file that was saved before is
      there after it.
- [ ] A second machine, in which another system is installed that leaves some
      gigabytes free: "Install beside what is there", with the slider and with
      "Another place" if there is one. Both systems start afterwards, the other
      one also from the list that shows for five seconds. **With a copy of that
      machine.**
- [ ] "Cancel" while the files are copied: the installation waits while it
      asks. In the other system nothing is missing.
- [ ] A disk of 6 GB or more: the plan has a third partition, for memory that is not
      in use for a while. Started from it, the log has a line `Started swap (...)`, and
      "About" says how much there is. On a machine with 512 MB, Pictures
      with large photographs, twice: the Task Manager shows swap in use, and
      everything goes on.
- [ ] With "Use FAT32, so that other systems can read the files" ticked, the other
      system shows the volume of DuffOS and reads what is on it.

The first start (the machine that DuffOS was installed on a moment ago; an image asks
nothing)

- [ ] *Welcome* opens in the middle of the screen, before the icons. Another
      language: the window speaks it at once. A keyboard, and the keys tried in the
      field; the place, with the time that the clock will show; an account, with the
      panel for the password; the name of the computer, made from that of the user;
      light or dark, at once.
- [ ] *Later*, or the button that closes the window: the icons come, and after a
      restart it asks again, with what was chosen before. *Start* on the last page:
      it never asks again.

Backup (a machine with a second disk, or a stick)

- [ ] In the Menu, *Backup*: the disk chosen behind *Disk*, **Back up now**. A file
      in Documents changed, and once more: the second backup takes little room.
- [ ] A backup opened with Enter, the older file marked, *Restore...*: it asks, with
      the size and the time of both. *Keep both* leaves two.
- [ ] The clock set one day on, and a restart: a notice says that a backup was made.
      The same with the disk taken out: a notice says that it is not there, once.
- [ ] The disk in another computer: in the folder `DuffOS Backup` the text files in
      `snapshots` can be read, and those pieces in `objects` whose name ends with
      `.gz` are unpacked by `gzip`. The others are as they were in the file.

Disks (a machine with a second disk that may be lost)

- [ ] It is in the Menu. The new disk is at the left, with its size, and all of it is
      free. *Whole disk*, *New partition table...* wants a word typed; then *New...*
      twice, one with FAT32 and one with DuffFS, whose size is dragged. Both show
      under "Computer" in the File Explorer, and files can be put on them.
- [ ] One formatted once more, one deleted: each question names what goes. The disk
      DuffOS runs from has nothing that can be pressed, and says why.
- [ ] *Make an image of this disk...* of a stick of 128 MB or so, and *Write an image
      to this disk...* of another one: afterwards the second has the same on it.
- [ ] Another system looks at the disk: its tools find nothing wrong with the table,
      and it reads the volume with FAT32.

Whose files are whose (a volume with DuffFS and two users)

- [ ] *Properties* of a file of one's own says who can do what. A text in
      `/Home/Documents` protected from being changed: Notepad cannot save it, and says
      why.
- [ ] A text that Anna saves in `/tmp`: Bruno reads it and changes it. She takes the
      tick at *Others can change it* away (*Properties*, *Rights...*): he reads it
      and cannot save it. The one at *Others can read it* as well: he cannot open
      it. `rights /tmp/<name>` at the prompt shows the same in letters each time.

A package that somebody has signed

- [ ] A key made with `cargo xtask keygen`, a package of `target/packages` in
      the folder of the programs signed with it (`cargo xtask sign`), and
      brought to the machine, by `curl -o` or on a stick: the Installer says
      "somebody unknown" with the fingerprint that `keygen` had named, and
      offers "Trust this maker from now on". With a name given, the next
      package of the same maker comes with that name.
- [ ] The same package without its signature, over the installed one: refused.
      Settings takes the program off, and then it can be installed.
- [ ] One byte of a signed package changed: refused, whoever made it.

Sticks (a machine with a USB controller, as `cargo xtask vmware --usb` writes
it, and a stick of the host handed to it, or a second disk on USB)

- [ ] Plugged in: a notice says that it was opened, a click on it shows its
      files, and `disks` at the prompt has it with its size.
- [ ] A folder copied to it, `eject` with its name, "can be taken out now", and
      pulled out: no other notice comes. Another computer reads the folder.
- [ ] Pulled out while a large file is copied to it: whoever copies says why it
      stopped, and a notice says that something may be missing. Plugged in
      again, it is checked, and what was there before is there.
- [ ] Files cut on the stick and pasted into Documents: they are here and no
      longer there. One of the stick deleted: the File Explorer asks first, and
      says that it does not go to the Recycle Bin.
- [ ] "Computer" in the File Explorer: a card for each disk, with its bar and
      the room that is left, and with the reason where one is not open. A click
      on such a card opens it, or says why not.
- [ ] A folder dragged from Documents to the stick has a plus beside the
      pointer and is copied; with Shift held there is no plus, and it is moved.
      Let go on the card of the stick it is on its top.
- [ ] The picture at the right edge of the card: its hint, and "STICK can be
      taken out now.". The card is gone, and there again when the stick was
      pulled out and plugged in.
- [ ] "Check..." in the menu of the card, "Hide", and the card shows how far it
      is. What was found is said by itself.
- [ ] The stick pulled out while a window shows a folder of it, while Notepad
      has a changed text of it, and while a panel for saving shows it: the
      window goes back to the disks, and saving the text says why not and
      offers another place.
- [ ] The switch in Settings, "System", off: a stick is found and not opened,
      until `disks -o` with its name.

Users

- [ ] Settings, "Users", "Create a user...", Anna: the panel of the system, not
      the window of Settings, asks for a password twice. Everything goes on as
      before, with the same files in `/Home`, and the Menu has "Lock" and "Sign
      out".
- [ ] The Windows key with L: the lock, with nothing of the windows to be seen.
      No key gets anywhere but to the panel: Alt+Tab, Alt+F4, the Windows key.
      A wrong password is refused in words, and after three of them each one
      takes longer. The right one brings everything back as it was. (A virtual
      machine may leave that key to the host; the Menu has the same.) With
      "Lock after..." and five minutes of doing nothing the lock comes by
      itself.
- [ ] After a restart: the panel comes before the desktop, and with the right
      password the desktop is there with its icons. "Restart" and "Shut down"
      on the panel work without one.
- [ ] "Create..." and Bruno, who is no administrator: it asks for Anna's
      password first. "Sign out" with something in a Notepad that is not saved
      asks about it. Bruno signs in: an empty home, the colours that the
      computer had before it had users, no window of Anna's and nothing to
      paste. `ls /Users/anna` is refused.
- [ ] What Bruno changes in "Appearance" is not to be seen when Anna signs in
      again.
- [ ] As Bruno, a size of the screen in Settings, a package in the Installer, a
      file put into `/docs` with the File Explorer, `admin` at the prompt: each
      asks for an administrator in the panel, with the reason in words. Escape:
      nothing has changed. Anna's password: it is done, and this one program
      does not ask again until it is closed.
- [ ] "Remove..." for Bruno, his files kept; then for Anna, the last one: the
      computer asks nobody any more, and all files are in `/Home`, those of
      Bruno in a folder below Documents.

An installed system

*Install DuffOS* makes such a disk (see above), and the first items are for
that. One with an update on it that waits for its first start comes from the
tests: `cargo xtask script` with a file of two lines, `option media target` and
`option target-disk 600 setup`, makes `build/target.img`, starts a machine
without a window from it and ends it at once. Put that file into a folder as
`duffos.img`, with a copy of `run.sh` or `run.ps1` from `packaging/qemu` beside
it: the copy starts it in a window, and what is written to the disk stays from
one start to the next. (This way is taken from the source of the tools; nobody
has gone it.)

- [ ] The first start has `Options of this start: duffos manager ...` in its log
      and, ten seconds after the desktop, `This start counts as good`. Nothing
      else tells it from a start of the image.
- [ ] F8 or the space bar while it starts: the list. *Safe mode* from it works,
      and the start after that is the usual one.
- [ ] `reboot safe`, `reboot choices` and `reboot firmware` at the prompt: each
      does what it says, without a key held down, and the start after it is the
      usual one. The machine switched off in the middle of the start in safe
      mode: the next one is not in safe mode.
- [ ] The machine switched off twice before the desktop is there: the third
      start shows the list by itself and says why.
- [ ] With a third line in that file, `option boot-files update test-mirror`,
      the disk has an update on it that waits. The first start is one of this
      version, which has a `.1` behind it; ten seconds after the desktop a
      notice says that it is used from now on, and "About" in Settings names
      both versions.
- [ ] F8 then, and the version before: it starts, with its own programs, and the
      start after that is one of the newer version again. The same with `reboot
      previous`, and with *The version before* on the page "Start".
- [ ] The same with `option boot-files update fails-at-start,test-mirror` and
      `option boot-options fails=panic`: the computer restarts by itself, the
      version before is there, and a notice says what happened.
- [ ] The machine switched off in the middle of the first start of an update, at
      as many different moments as one likes: the start after that works, and
      `cat /System/Apps/version.txt` names the version that "About" names.

Recovery (an installed system)

- [ ] `reboot recovery` at the prompt, or *Recovery* from the list that F8 shows: one
      window in place of the icons, with safe mode around it. What is grey says why.
      "Restart" leads to the usual start.
- [ ] *Check the disk*, "Restart now": a notice after the start, and a report behind a
      click on it.
- [ ] *Repair the start*: it says what was missing, or that nothing was.
- [ ] *Put the settings back*, after another colour and another size of the screen were
      chosen: both are as on a new system, the programs that were installed are still
      there, and the old files are in a folder that the last sentence names.
- [ ] On a computer with users it asks who one is, first, and somebody who is no
      administrator for the password of one.

A new version from a file (needs a build that knows whoever has signed the
file: see "Keys of whoever publishes DuffOS" in the README; with a build for
tests that is the key of the tests)

- [ ] `cargo xtask update-file` of a later version, signed, on the volume or on
      a stick: opened in the File Explorer, *Programs and Updates* says what it is and
      whose, writes it with a bar, and offers "Restart now". `/System/Apps/update.app`
      with its path at the Command Prompt does the same in words.
- [ ] After the restart it is the new version, a notice says so after ten
      seconds, and "About" names both. The boot manager can start the one
      before, unless that is older than 0.7.0 and the volume has DuffFS.
- [ ] "Go back..." in the window: the next start is the version before, with its
      programs, and the window there offers the way to the newer one.
- [ ] The machine switched off while the file is written: the version that ran
      starts, and the same file is taken afterwards.
- [ ] The same file in an ordinary build without keys, and one that nobody has
      signed: refused, each in a sentence.

A catalogue (a folder with packages, the list that `cargo xtask catalogue` makes of
it with a key, and any web server for that folder; a build that knows the key)

- [ ] `reg set system/update/source =` and its address (the README has all of it under
      "A catalogue on the network"): the page "Programs" has the list. One is
      installed, and starts.
- [ ] The cable out in the middle of a download, and the server switched off: a sentence
      each, and nothing is half installed. "Install" once more goes on.

The two file systems (the image has DuffFS; `cargo xtask vmware --file-system fat32`
makes one with FAT32. `cargo xtask run` would make the disk anew for every start)

- [ ] The log has `Mounted DuffFS volume "DUFFOS" as /`.
- [ ] A long copy, and the machine switched off in the middle of it: the next
      start completes what is in the journal, checks nothing, and takes no
      longer than others.
- [ ] After that, with the machine off, `cargo xtask volume check
      build/vmware/DuffOS-flat.vmdk` finds nothing.
- [ ] With FAT32 the log says `Mounted FAT32 volume "DUFFOS" as /` and `Rights of files
      are not kept on /`, and everything above works as well, but for those.

Panic screen (needs `cargo xtask vmware --features crash-test`)

- [ ] `crash` shows a full-screen report: reason, location, task, registers,
      and the same text on the serial port. The last lines say that the report
      was saved. The machine stays halted.
- [ ] Switched off and on again: a notification says that DuffOS had stopped,
      and `cat /System/Logs/failure.txt` shows the report. The same after
      `crash fault`, `crash stack`, `crash disk` and `crash writing`; the one
      before is `failure-1.txt` each time.

Live system (a machine with the ISO image in its CD drive and no disk; see
"From the ISO image" in the README)

- [ ] The boot log has `Loaded live image from the boot volume` and
      `Registered live image as disk 0 (RAM disk, ...)`, and no line that
      starts with `[FAILED]` or `[ WARN ]`.
- [ ] The desktop, the command prompt and the file explorer work as above.
- [ ] `echo test > /tmp/a.txt`, then `reboot`: after the restart
      `cat /tmp/a.txt` says that there is no such file.
- [ ] `shutdown` ends with `Stopped disk 0 (RAM disk; its contents are not
      kept)` and `Powering off`, and the machine turns off.

USB (a machine written by `cargo xtask vmware --usb`; see "With a USB
controller" in the README)

- [ ] The boot log has `Initialized USB controller`, `Detected USB disk on
      port 1 as disk 0`, `Started storage driver (USB, 1 disk)` and `Started
      USB keyboard driver`. VMware's two hubs should have a line `Started
      USB hub on port ...` each now; DuffOS could not use them when it was
      last started there, and warned about them. No line starts with
      `[FAILED]`.
- [ ] Typing works, Caps Lock included.
- [ ] `echo test > /tmp/a.txt`, then `reboot`: after the restart
      `cat /tmp/a.txt` shows the text.
- [ ] `shutdown` ends with `Stopped disk 0 (VMware Virtual Storage on USB
      port 1; write cache flushed, stopped)`, `Stopped USB controller` and
      `Powering off`.
- [ ] The boot log has `Started USB tablet driver` for VMware's USB mouse, and
      the pointer follows the mouse and is where that of the host is. (This
      item has never been ticked: see section 7.)

Network (a machine with an Intel network adapter on a network with a DHCP
server: VMware's NAT, which `cargo xtask vmware` sets, or QEMU's own
network, which `cargo xtask run` sets)

- [ ] The boot log has `Found network adapter at ... (Intel 82574L Gigabit
      Ethernet ..., MAC ...)`, `Routed the interrupt of the network adapter
      at ... (MSI, ...)`, `Started network adapter (... interrupts by MSI)`,
      `Started network (smoltcp 0.14.0; computer name duffos; address from
      DHCP)`, `Network link is up`, `Got an address from DHCP (...)` and
      `Set the clock from the network (...)`, in this order, before the
      desktop. None of them is a `[ WARN ]` or a `[FAILED]`.
- [ ] The sign beside the clock shows a cable that is in; with the pointer
      on it, "Connected:" and the address the log named.
- [ ] `ipconfig /all` shows the adapter, its MAC address, the address, the
      mask, the gateway, the name server, the lease and where the time
      comes from.
- [ ] `ping` with the address of the gateway: four answers and their sum.
- [ ] The firewall, with a program that is none of DuffOS: `cp /samples/knock.app /Home/mine.app`,
      `echo . >> /Home/mine.app`, then `/Home/mine.app tcp example.com 80 hello`. The question names
      `example.com` and port 80; *No*, and the program says that the firewall does not let it. In
      Settings, page *Firewall*, *Kept out*: *Allow*, and the same line gets through.
- [ ] `/Home/mine.app listen 5000` and *Only from my home network*: DuffOS asks whether this network is at home.
      With *Public*, another computer in the network gets no answer from this one, neither to a ping nor at port
      5000. With the switch *Home network* on, it gets both. (DuffOS was never in a real network with a firewall.)
- [ ] In a network whose provider gives IPv6: `ipconfig` has lines that begin with `IPv6`, with the network that other computers there
      have too; `ipconfig /all` names the router and a name server; from another computer at home `ping -6` with this
      address gets an answer, and from a telephone in the network of its provider none; after a restart the address
      is the same. `ping` and `curl` to a name that has both kinds, then `netstat`: the connection is one of IPv6. Settings,
      *Network*, shows the address. (DuffOS was never in such a network.)
- [ ] `nslookup example.com` gives addresses, and `ping example.com` names
      one of them (whether it answers depends on the network).
- [ ] `curl http://example.com/` prints a page, and so does
      `curl https://example.com/`. Ten well-known sites with `https`, and
      `curl -I` for the head alone. `https://expired.badssl.com/`,
      `wrong.host.badssl.com`, `self-signed.badssl.com` and
      `untrusted-root.badssl.com` are refused, each with what is wrong. (DuffOS
      has never spoken to a server of the internet over HTTPS.)
- [ ] `curl -o /tmp/file <address of a large file>`, the cable out in the
      middle of it and in again: `curl -C -o /tmp/file` with the same address
      goes on from there.
- [ ] The clock of the taskbar shows the time of the place.
- [ ] In the settings of the virtual machine, untick "Connected" for the
      network adapter: the log has `Network cable is out (gave up ...)`,
      the sign changes, and `ping` says that the cable is not connected.
      Ticked again: `Network cable is in`, and a line with the address.
- [ ] Settings, page "Network": three groups, Connection, Address and
      This computer, with what `ipconfig` showed. "Renew", beside the
      lease, says which server gave which address. With the switch off,
      the four values become fields in their places and "Renew" becomes
      "Apply"; an address typed into the first field and Enter: the log
      has `Set the address by hand`; the switch on again brings the
      address of the server back. A name with a - at its end is refused
      beside the heading "This computer".
- [ ] `ipconfig /release`, then `ipconfig`: no address, and how to get
      one; `ipconfig /renew`: the address again.
- [ ] The Task Manager shows the network in its fourth box; the amounts
      grow while `curl` fetches something.
- [ ] `/samples/knock.app random` shows two rows of numbers, and others the
      next time; `/samples/knock.app time` says what time it is in universal
      time.
- [ ] Shut down: the log has `Stopped network (...)` and `Stopped network
      adapter at ...` after the programs and before the input.
- [ ] A machine without a network adapter (taken out in its settings):
      the log has one line, `No network adapter found; the network is not
      used`, no warning, and `ipconfig` says the same in a sentence.

The network part was gone through on 10 December 2026 twice, by scripts
and the keyboard, with a test build (`test-mirror,start-windows`):

- in VMware Workstation 26 with the machine of `cargo xtask vmware`
  (`e1000e` on NAT): the five lines of the boot log in their order,
  with 192.168.36.130 from 192.168.36.254 (a lease of 30 minutes) and
  the time from a server of `pool.ntp.org`; `ipconfig /all`; four
  pings to the gateway, 192.168.36.2, which `arp` then lists; `nslookup
  example.com` (two addresses); two pings to `example.com`; `curl` with
  its page, on the screen and into `/tmp/page.html` (577 bytes), and
  with `https`, which it refuses; `netstat`; `ipconfig /release`,
  `ipconfig` and `ipconfig /renew`, with the sign of the taskbar
  following; the shutdown with `Stopped network` and `Stopped network
  adapter at 03:00.0`. Not done there, because `vmcli` has no mouse and
  no switch for the cable: the sign and the page of Settings by the
  mouse, the cable pulled, the Task Manager, an address by hand;
- in QEMU, on its own network left open (`cargo xtask script` with the
  options `cargo xtask run` gives, `build/scratch/open-network.txt`):
  the address 10.0.2.15 with gateway 10.0.2.2 and name server 10.0.2.3,
  the time from `pool.ntp.org`, `nslookup` and two pings with
  `example.com`, two pings to 10.0.2.2, `curl` with the page, into a
  file and with `https`.

That was with DuffOS 0.6.0, whose adapter did not interrupt and whose `curl`
had no HTTPS. The items about interrupts, random numbers, universal time and
encrypted addresses are of phase 7, and nobody has gone through them in
VMware.

What the scenarios do on the network of the lab (the cable, the switch,
the address by hand, the page of Settings, the Task Manager) was not
repeated by hand.

On VMware Workstation 26 the list was gone through with the disk image
while DuffOS was written. For the release files, less was repeated, and
with the files as `cargo xtask dist` builds them on the development
machine (the published ones are built by the CI from the same sources, and
the CI has no VMware): the virtual machine as it is packaged was started, a
file was written and read, and it was shut down, started again and
restarted, with the file still there; and the "Live system" part was gone
through with the ISO image on a machine with 128 MB of memory. Both through
VMware's command-line tools, so without the mouse, and both once more after
the build tool began to correct the folders `fatfs` writes.

With the desktop of phase 2 (windows, a taskbar, Notepad, the new File
Explorer) the keyboard items of "Desktop", "Notepad", "File explorer" and
"Shutdown" were gone through on VMware Workstation 26, again through the
command-line tools and with a test build that copies what the programs
show to the serial port: the Menu with Ctrl+Esc; Notepad typed into and
saved under a new name; a second Notepad opened from the Command Prompt
and closed with Alt+F4; Alt+Tab and Shift+Alt+Tab; a folder opened in the
File Explorer, a search by typing, a file renamed, its properties; a line
copied in Notepad and pasted onto the command line; the question about
unsaved work at shutdown, called off and then answered with "Don't save";
Restart from the Menu with the saved file still there afterwards; Shut
down from the Menu. The virtual machine as `cargo xtask dist` packages it
was unpacked from its zip file and started once: a text saved from
Notepad, read back at the Command Prompt, shutdown from the Menu. The
items that need the mouse were not gone through there (see section 7),
and the "Live system" and "Panic screen" parts were not repeated.

With phase 3 (Task Manager, one taskbar button per program, screen sizes,
Settings, icons on the desktop) the keyboard items of "Settings" and "Task
Manager" were gone through on VMware Workstation 26, the same way, with a
build that has the test features `test-mirror` and `crash-test`: the boot
log names 24 sizes, from 640x480 to 2048x1536, and says that the firmware
passes on no EDID; Ctrl+Shift+Esc opens the Task Manager; a Command Prompt
stalled with `crash stall` is shown as not responding and is ended by
force; two Notepads share a button; in Settings the buttons of the
taskbar, the date, the icons and the colour change at once; 1920x1080
chosen in the list and "Restart now" bring the system back at that size
with everything else as it was set; "Automatic" and another restart bring
1280x800 back; Shut down from the Menu. The items that need the pointer
(the small pictures of the windows, the icons on the desktop) were not
gone through there.

With phase 4 (programs outside the kernel, the registry, kinds of files,
the Installer) the keyboard items of "Programs" and "Installing" were
gone through on VMware Workstation 26, the same way, with a build that
has `test-mirror` and `crash-test`, milestone by milestone: the test of
user space in the boot log; `hello.app` and one mode of `faults.app`;
`reg` on an empty registry, values set and taken away; `crash program`
at a Command Prompt, which took that window alone with it; Peek put into
the Menu by a key and started from there; a text file opened in Notepad,
the chooser for `data.xyz` with the box ticked, `fake.app` refused; Clock
installed from its package with Enter in the File Explorer, started from
the Menu, replaced by the newer version, taken off in Settings while its
window was open (it went on showing the time until it was closed), and
the registry empty of it afterwards. What needs the pointer there (a double
click on a package or a program, "Open with" from the menu of a file,
the button "Uninstall") was done with Enter, the chooser that an unknown
ending brings, and the Delete key instead; with the mouse it ran in QEMU
only.

With phase 5 (a start with no window, the icons of the desktop as files)
the keyboard items of "The desktop" were gone through on VMware
Workstation 26, the same way, with a build that has `test-mirror`,
milestone by milestone: the lines of the boot log for a start without a
window; a Command Prompt from the Menu, `echo` and `ls /Home` in it; the
arrow keys down the icons, each marked in turn; Enter on "Notepad", on
"Command Prompt" (`ls /Home/Desktop` listed the seven shortcuts) and on
"Computer", which opened the File Explorer on `/`; Ctrl+Alt+D with a
window open, three times, each of which put it away and left the keyboard
on the icons, and a fourth time, which brought the last window back;
three icons chosen with Shift and Down and moved with Alt and the arrow
keys, two columns to the left and one cell down; Restart from the Menu,
after which the log names the same cells for them; a folder made with
Ctrl+Shift+N, named "Box" in place and opened with Enter in the File
Explorer; for the Recycle Bin, such a folder deleted with Delete ("binned
/Home/Desktop/Box", "the Recycle Bin holds something") and `Welcome.txt`
deleted the same way in the File Explorer; Enter on the icon of the bin,
whose list names both and where they were ("/System/Recycle: 2 items");
Shift+F10 and "Restore" on the text, which is in `/Home/Documents` again;
Shift+F10 on the icon of the bin, "Empty the Recycle Bin..." and Enter on
"Empty" ("Emptied the Recycle Bin: 1 thing is gone."); for the shortcuts
of programs, Clock installed from its package with Enter in the File
Explorer and the box of the Installer left ticked ("put clock on the
desktop as Clock.link", eight icons, the eighth with a picture of its
own); the letter C pressed until "Clock" was marked, and Enter, which
started the program; Clock taken off on the page "Apps" of Settings with
Delete, whose question says that its shortcut on the desktop goes too
("took off the desktop: Clock.link", seven icons again); Shut down from
the Menu, with three programs running and, other times, with one or none.
What needs the pointer there (a click and a double click on an icon, the
menu of the right button on an icon and on the background, the frame,
dragging, a drop on the bin, a click on the box of the Installer,
"Shortcut on the desktop" and "Paste shortcut" from their menus) ran in
QEMU only.

When dragging from one window to another was built (milestone 6 of phase
5), the machine was started once more on VMware Workstation 26, the same
way: the letter D and Enter on the desktop opened "Documents" in the File
Explorer; End marked `Welcome.txt`, Ctrl+X cut it ("Welcome.txt moves to
where you paste it."), Ctrl+Alt+D put the window away, and Ctrl+V on the
desktop moved the file there ("pasted Welcome.txt into /Home/Desktop",
eight icons, the eighth at cell 0.7, and one item left in the folder);
Shut down from the Menu, and the machine was off. No line of the log
failed. That shows that the system starts, works and turns off there with
the kernel's new code for the mouse in it, and nothing more: nothing was
dragged in VMware, because nothing but a hand moves the pointer there.

When the USB drivers were added, the "USB" part was gone through on VMware
Workstation 26 with the machine `cargo xtask vmware --usb` writes, again
through the command-line tools: all items but the last. Before that, with a
test build that copies what the command prompt shows to the serial port,
files of 220 KB, 880 KB and 3.5 MB were written to the USB disk there, read
back after a restart and removed; and a build that counted the reports of
the USB keyboard showed that VMware sends what is typed through that
keyboard, not through the PS/2 one that the machine also has. The machine
without a USB controller was started once more with the same kernel (boot,
a file written and read, shutdown). A machine with the three USB
controllers that VMware's settings dialog adds was started once as well;
its log is described in the README.

The parts "Archives", "Pictures", "PDF documents", "Player", "Calculator",
"Sound", "Printers", "Installing DuffOS", "A package that somebody has signed",
"Sticks", "Users", "An installed system", "A new version from a file", "What a
program may do", "The first start", "Backup", "Disks", "Whose files are whose",
"Recovery", "A catalogue" and "The two file systems" are new since then, and so is what "Italian" says about the
Command
Prompt and the Task Manager, what "Notepad" says about printing, what
"Settings" says about the sound, the power, the system and summer time, what "Task Manager"
says about memory that runs out and what "Shutdown" says about the power
button. Nobody has gone through them, in VMware or anywhere else. What they ask
for ran in scenarios, but for documents, photographs and music from elsewhere,
for paper, and for another system that is not one of the tests.

## 6. A first try on a PC

DuffOS has never run on a physical machine, so this list has not been gone
through by anyone. It is the order in which to try, and what to write down
when something does not work. "What a machine needs" and how to write the
stick are in the README, under "Real hardware".

Before

- [ ] The stick holds `build/duffos.img`, written as a raw image. For the
      first try it, the keyboard and the mouse are in sockets of the
      computer itself, not in a hub.
- [ ] Firmware: Secure Boot off, for the first try (how to have it on is
      further below); the stick chosen in the boot menu, in its "UEFI" entry.

Boot

- [ ] The boot log appears. (If the screen stays black or the firmware
      comes back: the firmware did not start the kernel. Note the model of
      the computer and whether Secure Boot is off.)
- [ ] `Initialized USB controller at ... (xHCI ...)` appears. A line
      `... is not used: only xHCI controllers are supported` means that
      the computer has an older controller as well, or only such ones.
- [ ] One `Detected USB device on port ...` line each for the stick, the
      keyboard and the mouse, with the right names. A device that is missing
      here was not seen at its socket: try another socket, and note which
      one failed. `Started USB hub on port ...` says that a socket is wired
      through a hub; what is behind it has a number with a hyphen, as in
      `port 5-3`.
- [ ] `Started from partition 1 of a USB disk on port ...`, further up. If
      it ends with `DuffOS does not know`, the line behind it, with what
      the firmware said, is what is wanted.
- [ ] `Detected USB disk on port ... as disk ...`, then `The system was
      started from disk ...; its volume is used` and `Mounted DuffFS volume
      "DUFFOS" as /`, with the disk that is the stick, also on a computer
      that has DuffOS on its own disk. **No stick with DuffFS has ever been in a
      computer.**
- [ ] `Initialized NVMe controller` and `Detected NVMe disk`, on a computer
      that has one, with its right name and size. If it is not found, the
      disks may be hidden behind a RAID controller: `The disks may be behind
      the RAID controller at ...` says so, and what to set in the setup of
      the computer.
- [ ] The lines about the tables of the firmware: `Loaded the ACPI namespace
      (DSDT and ... SSDTs: ...)`, `Started the devices of the firmware`, and
      any `[ WARN ]` between them. The programs in these tables were run for
      QEMU only, and those of a real board are thirty times as long. If the
      computer stops there, or misbehaves from there on: `acpi=off` in
      `\DUFFOS\OPTIONS.TXT` on the first partition of the stick, and a note
      which of the two it was.
- [ ] `Started embedded controller driver (...)` on a laptop, and `Started ACPI
      events (interrupt ... on interrupt line ...; the power button; ... events
      of the firmware have a method)` after the desktop: both have to be there,
      and no `[ WARN ]` that an event comes too often, that a method was cut
      off or that the embedded controller does not answer. None of that has
      ever met a real board.
- [ ] A device that interrupts by a line, and which one (`line ...` in brackets
      behind it): there are few of them in a computer of today, and none was
      ever seen.
- [ ] `Started ... further processors` with as many as the computer has,
      less one (the two threads of a core count as two), and `Verified the
      processors`. A `[ WARN ]` about one that did not answer is worth a
      note, and the system has to run all the same.
- [ ] `Guarded against speculation (...)` and the lines `Left open to
      speculation: ...`: they differ from processor to processor, and none of
      them was ever seen on a real one. On most computers from before 2019 with
      a processor by Intel the first has `Meltdown: separate page tables`, and
      there is a line `Programs run without the kernel in their page tables,
      but for ... pages that lead into it`: whether such a computer starts and
      runs for an hour is worth a note.
- [ ] F8, held down from the moment the computer is switched on: does the list
      of the choices appear, and do the arrow keys and Enter work in it? With a
      keyboard on USB and with that of a laptop, and which keys the firmware
      itself listens to meanwhile. How it looks matters too: every firmware
      draws its own letters. If the list does not come, the file
      `\DUFFOS\OPTIONS.TXT` with the word `choices` shows it.
- [ ] *Safe mode* from the list: the desktop comes, in 1024x768 or smaller.
- [ ] `reboot safe` at the prompt: safe mode comes without a key, and the start
      after that is the usual one. If it is not safe mode, a notice and the log
      say why (`This start was asked for safe mode — the firmware cannot take
      that out of \DUFFOS\NEXT.TXT`): both lines, please.
- [ ] `reboot firmware`: does the computer show its own settings? And does it
      so **once**, or at every start from then on? If it does not stop, *The
      settings of the computer* and then *As usual* on the page "Start" of
      Settings ends it. If the prompt says that the computer does not offer it,
      the line `What the next start does` of the log is worth a note.
- [ ] `Started USB keyboard driver` and `Started USB mouse driver` (or the
      PS/2 lines, on a laptop), then the desktop. The words in brackets say
      how the device is used: `report protocol` is by its own description. A
      `[ WARN ]` that a report descriptor is damaged is worth a note, with the
      numbers of the device.

Use

- [ ] Typing works, including Shift, Caps Lock (its light follows) and a
      key held down. The pointer follows the mouse; clicks, double clicks,
      dragging a window and the wheel work.
- [ ] `echo test > /tmp/pc.txt`, `cat /tmp/pc.txt`, and a larger file:
      `cat samples/numbers.txt samples/numbers.txt > /tmp/big.txt`.
- [ ] Pull the mouse out and put it into another socket: the log
      (`dmesg`) has `was removed` and a new `Detected USB device` line, and
      the mouse works again. The same with the keyboard.
- [ ] The same through a hub, best one of USB 2 and one of USB 3: keyboard,
      mouse and a stick on it, found at the start and when they are plugged
      in, and the hub pulled out with everything on it. An old keyboard on a
      fast hub is the case nobody could try.
- [ ] The touchpad of a laptop, first the log: `dmesg`, and look for "I2C" and
      "touchpad". `Started touchpad driver for ...` says that it is used, with the
      number of fingers and the size in millimetres: are they those of the pad? A
      `[ WARN ]` line has the reason why it is not; that line, please. No line at
      all, and the pad does nothing: some setups of the firmware have a choice
      between "basic" and "advanced", or "PS/2" and "I2C": try the other one.
- [ ] One finger, slowly to a letter and quickly across the screen: does the
      pointer go where the hand wants it? Which speed on the page "Mouse and
      touchpad" is the right one? If it is not 5, say so: the curves were made on
      paper.
- [ ] A tap, two of them, a tap with two and with three fingers; tap and drag a
      window, a file, across a text. The pad pressed: left, in its lower right
      corner, with two fingers, and with a thumb while a finger moves.
- [ ] Two fingers that scroll: too fast, too slow? Does it ever scroll or click
      when nobody meant it to? And does the pointer jump while one types, with the
      hands lying on the laptop?
- [ ] On the battery, the pad left alone for two minutes and touched again: the first
      movement may come a tenth of a second late, and not more. Does the battery last
      as long as with a mouse? A shutdown takes no longer than before.
- [ ] A tablet whose keyboard hangs on I2C as well: a key held down repeats, Caps Lock
      has its light, the keys for the volume work.
- [ ] A mouse, and best a wireless one with a receiver, and one for players: is
      each used? If the log says of one that it does not send the reports that it
      describes, the line and the model.
- [ ] An adapter for Bluetooth: the line in the log, whether it is `Started
      Bluetooth adapter ...` or says why it is not used, and the numbers of the adapter.
      Most in notebooks need a file of their maker, and are not used.
- [ ] With one that is: Settings, "Bluetooth", a keyboard and a mouse put into the
      state in which they can be found. Do they show? Does the number that is to
      be typed work? Are they there again after they were switched off and on,
      after they slept, after a restart, and on the panel for the password? How
      long do they take, and is the first letter there?
- [ ] The same mouse at the edge of its reach, and beside a Wi-Fi of 2.4 GHz: does
      the pointer stutter? A key held down while the keyboard is switched off is
      let go after some two seconds.
- [ ] Snapping with a mouse and with a touchpad: does a window take a place
      when it was not meant to? And are eight seconds enough to read a
      notification?
- [ ] The log is on the stick by itself, `/System/Logs/log.txt` with the two
      before it. **Another computer cannot read it there**: the volume has DuffFS.
      Under Linux `cargo xtask volume read /dev/sdX /System/Logs/log.txt log.txt`
      does, in the folder of this repository; DuffOS itself copies it to a second
      stick, with FAT32 (`cp /System/Logs/log.txt /Volumes/STICK`); and an image made
      with `--file-system fat32` has a volume that other systems read. What does
      Windows say of a stick with such a partition? It is not to offer to format it.
- [ ] `/samples/faults.app vector` and `x87` say what they say in QEMU, and
      `/samples/faults.app sse` is ended because it "did a floating-point
      calculation that it had asked to be stopped for": this last one only a
      real processor can show. The line `Enabled the floating-point and
      vector registers for programs (...)` of the boot log says what the
      processor has; one with AVX-512 has never been seen.
- [ ] `/samples/curves.app` twice beside each other, for some minutes: the
      line at the bottom stays grey.
- [ ] `/samples/faults.app places`: a program is somewhere else each time.
- [ ] A photograph of a real camera in Pictures, and a ZIP file of some hundred
      megabytes in Archive: how long they take, and whether the desktop stays
      as quick as it was.
- [ ] The PDF Viewer against another viewer on the same computer, with
      `tests/files/pdf/guide.pdf` and `many.pdf`: from the double click to the
      first page, a page further with the arrow key, and the word `needle` in
      the 2,000 pages of the second. None of that was ever measured.
- [ ] With a `crash-test` build: `crash stress 1800 10` at the Command
      Prompt has all processors work against each other for half an hour,
      and nothing may be lost.
- [ ] `/samples/threads.app load 600`, with several processors: ten minutes in
      which threads lock, send and wait on processors that really work at the
      same time, and at its end stands `everything adds up`.
- [ ] With a `crash-test` build: `crash disks` lists every disk of the
      computer with its real size, and says of the right one that DuffOS was
      started from it. `crash disks refused <disk>` writes nothing and asks
      each for what is not given. **`crash disks write` destroys what it
      writes over**: only with a disk or a stick that holds nothing.
- [ ] The line `Started random numbers (seeded by ...)` of the boot log:
      which generators the computer has.
- [ ] The report of a panic, which was never written to a real disk. It needs
      a `crash-test` build on a SATA or NVMe disk that holds nothing else, since
      from a stick no report is saved: `crash`, `crash fault`, `crash disk` and
      `crash writing`, each followed by a start that has the report in
      `/System/Logs/failure.txt` and finds the volume in order.
- [ ] The variables of the firmware, the least certain thing here: with the
      same build, `crash firmware` lists what the computer can start. Note the
      line that says from which entry this start came; then `crash firmware next
      <number>` with the number of another entry, and `reboot`: that system
      starts, once. If the computer stops instead, the next start of DuffOS
      has to say that this can have been the power; after a second time that the variables are left
      alone, and the page *Start* of Settings has a button to try them again.
- [ ] An update on a slow stick (USB 1, or behind a hub of that speed), and one on a disk that is
      repaired at the start: the new version must not be given up while the disk works.
- [ ] A tablet, a touch screen, a keyboard and a mouse for players, a receiver
      with several devices in it: each is named in the log, with what it is
      used as. A finger on a touch screen puts the pointer there.
- [ ] A disk or a stick with sectors of 4096 bytes, if there is one, beside
      the one DuffOS started from: `written in pieces of 4096 bytes` in the
      log.
- [ ] Settings, "Date and time", with the network off: a time that is set is
      still there after the computer was without power for a minute.
- [ ] The clock beside a Windows on the same computer: the place chosen in DuffOS,
      and either system started after the other, with the network and without:
      both clocks right. The same after a night in which the clocks change (or with
      the clock of the computer set to the day before): Windows puts the clock of the
      computer on by itself, and DuffOS must not be an hour off then.
- [ ] How quickly the desktop paints: the table "How long a picture takes" below.

How long a picture takes (nobody has ever measured it: an emulated screen is
ordinary memory. What comes of it decides whether the desktop is made to paint
with SSE2 or on several processors, or stays as it is)

- [ ] An image of `cargo xtask image --features test-mirror,crash-test`, on the
      largest size that the screen has. In the Command Prompt `crash keys`; then
      **one** thing for ten seconds; `crash keys` again, and `dmesg | tail` shows
      what it was: `painted: P pictures, D pixels drawn in T1 us, S pixels to the
      screen in T2 us`, and three lines about keys, clicks and movements of the mouse.
      One after the other: typing in Notepad on the whole screen; a large window
      dragged over another one; the Menu, gone through with the arrows; the edge of a
      window dragged; a GIF in Pictures on the whole screen; the pointer moved over
      the locked screen.
- [ ] `4 * S / T2` is how many megabytes a second go to the screen. Over 1,000 is
      as it should be. Under 200 the memory of the screen is not used in the way it
      has to be on this computer, and that comes first: whether the log has
      `Framebuffer is mapped write-combining` is wanted then.
- [ ] `(T1 + T2) / P` is how long one picture takes, and what follows from it:

| On the whole screen at its own size | Then |
|---|---|
| under 8 ms | nothing has to be done: every picture is ready in half the time between two pictures of a screen that shows 60 of them |
| over 8 ms, and more than half of it is `T2` | painting is not what takes the time, but the way to the screen |
| over 8 ms, more than half of it is `T1`, and `T1 * 1000 / D` is over 1 | a pixel costs more than it has to: step 8.21, painting with SSE2 |
| over 8 ms, more than half of it is `T1`, and `D / P` is over 500,000 | there are many pixels: step 8.22, several processors that paint a part each |

The rest and the speed of the processors (nothing of it was ever tried on a real one)

- [ ] `Started processor power management (...)` in the log: which ways to rest are
      named, and is it `speed by HWP`? In the line at the shutdown, after some minutes with
      nothing to do, most of the seconds should be in the last of them.
- [ ] The temperature in `power`, and the fan, ten minutes after the start with nothing
      open: lower than with version 0.6.0? On a laptop: how long the battery is said to
      last, once with *Saving* and once with *Fast*.
- [ ] **The clock after a day**, compared with a telephone, with the network unplugged. Some
      seconds are the quartz of the board; more than ten are worth a note.
- [ ] Music with the hands off the mouse: no crackling and no gaps. The first key and the
      first movement of the mouse after a minute without any: nothing is lost.
- [ ] If something of this is wrong: is it gone with `acpi=off` or in safe mode, where
      the clock ticks on?

A laptop (none has ever run DuffOS; on any other computer the log says `No
battery found; the computer runs from its plug`, or nothing if its firmware
speaks of neither)

- [ ] `Found battery BAT0 (... by ..., ... Wh of ... Wh when new, ... charges;
      at ... %)`, `Found the brightness of the screen (...: ... levels; at ...
      %)` and `Found thermal zone ... (...)`: which of the three are there, and
      whether the numbers can be true. A line that is missing on a laptop is
      worth a note, and so is a `[ WARN ]` behind the word `Battery`, `Thermal
      zone` or `Fan`. `power` at the Command Prompt says the same later.
- [ ] The plug pulled out and put back: the sign of the battery loses its bolt
      and gets it back, within three seconds or after half a minute? A minute
      later it says how long the battery lasts. Is that about what another
      system says?
- [ ] The battery taken out and put in, where that can be done with the plug in.
- [ ] The keys for the brightness: does the screen follow, and **does one press
      go one level or two**? If it is two, the firmware changes it as well, and
      that is what we want to know. Which keys do nothing? The same with the
      slider on the page *Power* and with `power /brightness 60`, the darkest
      level too (the key for more light brings the picture back if it is black),
      and after a restart.
- [ ] The keys for louder, softer and silent, for music, and the others of the
      row at the top: which do something? Those that do nothing come from the
      firmware in a way DuffOS does not know, and the model of the laptop is
      wanted.
- [ ] With work that can be lost, and all of it saved but one Notepad: the
      battery emptied down to nothing. A notice at 10 and at 5 %; at 3 % the
      question of Notepad, which is left alone; at 1 % it goes off by itself.
      The next start does not say that the volume was not unmounted cleanly.
      **At how many per cent did it really go off?** A battery that ends at 4 %
      never gets there.
- [ ] The computer kept busy for a quarter of an hour
      (`/samples/threads.app load 900`): do the fans turn, does
      `Fan ... is switched on` stand in the log, what does `power` say of the
      temperature? If it says that the computer is too hot and switches it off
      while it is cold, `acpi=off` in `\DUFFOS\OPTIONS.TXT` leaves the sensor
      alone.

Sound (no loudspeaker of a real computer has ever been heard with DuffOS)

- [ ] `/samples/beep.app list`, `/samples/beep.app 440 2000`; the same with
      headphones plugged in before, and plugged in and pulled out while
      `/samples/beep.app 440 10000` plays: the log says `Sound goes to
      Headphones of Intel HD Audio now`, and `Speaker` when they are out again.
- [ ] `/samples/beep.app long 440` for ten minutes, while windows are moved,
      files are copied and the network is busy. Ctrl+C ends it, and `Stopped
      sound (... played, ran dry 0 times)` at the shutdown has to say 0. `...
      plays for the first time since the start; it reads ... bytes ahead` has a
      number that nobody knows for a real controller.
- [ ] The panel of the loudspeaker beside the clock: what it lists, with
      headphones and without; each output chosen; the volume of the headphones
      and of the loudspeakers, which are two, and 5 % of either, which should be
      little and not nothing. The test on the page *Sound* of Settings: left is
      left.
- [ ] Player with an album, with headphones, for as long as it lasts, while the
      computer is used. The headphones pulled out in the middle of a song.
- [ ] In any case the two lines `Codec ... is ...` and `Codec ... has ... nodes
      ... its pins: ...` are wanted, also when it works. When it stays silent,
      all lines of `/System/Logs/log.txt` with `ound controller`, `Codec`,
      `converter` and `ound`, and whether `beep.app` said that nobody hears it.
      `No sound device found`, and no line `Detected sound controller`, means
      that the computer has it on another bus, as many thin laptops do; the
      list of PCI devices helps then.

A camera (none was ever seen by DuffOS. `dmesg > /Home/Documents/log.txt` keeps the
lines with "camera" in them, which are wanted in any case)

- [ ] Plugged in, or there from the start in a notebook: the log says `Found a camera
      on USB port ...`, its name and how fast it is. **That line is worth a note for
      every model**, also of one that does not work.
- [ ] Menu, *Camera*: a picture within two seconds. The light of the camera is on, and
      the red sign is in the taskbar; the pointer resting on it says `The camera is
      on: Camera`.
- [ ] A hand that moves: the picture follows at once. The right hand lifted is at the
      right side of the window; "Like in a mirror" in the menu turns that round. (A
      straight edge across it for a moment is the desktop and not the camera.)
- [ ] White paper, something red, something blue: are the colours right? If red and
      blue have changed places, or all of it is green or violet, at which size?
- [ ] All sizes with the keys + and -: each has a picture, or the window says why not.
      Which have none, and what does the bar say for the others (`1280 x 720, 30 a
      second`)?
- [ ] *Take a picture*, with a sheet held up on which something is written: it can be
      read in the file, which is in Pictures.
- [ ] Pulled out while there is a picture, and plugged in again: `was pulled out`,
      and the picture comes back by itself. The same in another port and in a hub.
- [ ] The window closed: the light and the sign go off. Ended in the Task Manager:
      the light goes off as well. The screen locked while there is a picture: the
      upper right says that the camera is on.
- [ ] A finger on the lens, or its cover closed; a dark room, in which the pictures
      come slowly: the window is not to say at once that something is wrong.
- [ ] An hour of it: the memory in the Task Manager does not grow.
- [ ] Two cameras, as many notebooks have one more for the dark: the key C.

Network (with a cable in an adapter of the computer; every adapter of a real
computer is one that nobody has tried, so all of this is worth a note)

- [ ] `Found network adapter at ... (...)` with the right name and an address
      (MAC) that is the one other systems show; after it the line that says
      that the driver has not been tried on a real machine.
- [ ] `Started network adapter`, and how it interrupts: by a message (MSI
      or MSI-X), or, if the adapter is one for the old PCI bus or one of
      the first of Realtek's for PCI Express, by a line. A `[ WARN ]` that
      an interrupt did not arrive is worth a note, and the network has to
      run all the same. At the shutdown `Released the interrupts of ...
      devices (...)` says how many each device had: the number behind the
      adapter has to be more than 1.
- [ ] `Network link is up` with the speed of the cable, and an address from
      the DHCP server. The cable out and in: both noticed.
- [ ] `ipconfig /all` (link, speed, dropped frames), `ping` with the gateway,
      `curl https://example.com/`, and a file of a few megabytes.
- [ ] A restart from Windows or Linux into DuffOS, and back: the adapter
      works on both sides.
- [ ] **A Realtek RTL8125 first**, if there is one: its driver has the least
      behind it, and is taken out again if it does not work. The number of
      the chip that the log has for a Realtek adapter says which one it is.
- [ ] An adapter that cannot be started has a `[FAILED]` line and one before
      it with what stands in its registers: both, please.

Printers (with the network running; none was ever spoken to by DuffOS, so every
model is worth a note)

- [ ] Settings, "Printers", the address of the printer: does it say what it is,
      and what it can do? If it is refused, the sentence. Most want no
      encryption; one that does shows a certificate of its own, and the
      sentence names the address without it.
- [ ] The test page, then three pages of text from Notepad, on one side and on
      both: **is the back of a sheet the right way up?** That is what is most
      likely to be wrong. Nothing cut off at the edges? In colour and in grey?
- [ ] The same with a PDF. What takes longer than another system needs is worth
      a number.
- [ ] The paper out in the middle, for several minutes: the document goes on
      where it was.
- [ ] A printer that takes the document and prints nothing: the lines with
      `Print` in `/System/Logs/log.txt`, and the model. It may want a job made
      before the document comes, which DuffOS does not do yet.

A stick beside the one DuffOS runs from (no real one was ever plugged in while
it ran). Each item with the lines of the log from `Detected USB device` on

- [ ] One as it comes from a shop, with FAT32: the notice, its files, and
      `disks`, which has to name its size rightly. One of 64 GB or more, which
      has exFAT: a notice says that DuffOS cannot read exFAT, and nothing is
      written to it.
- [ ] A card reader: plugged in empty, a card put in, taken out and put back quickly,
      and changed for another one while files are copied. Nothing may be damaged on
      the second one. A reader with several slots: is each card there under its own name?
- [ ] A card or a stick whose switch against writing is on: it opens, says that it is
      write-protected, and is a usual one again after the switch was moved.
- [ ] A folder of some hundred megabytes copied to it, `sync`, `eject`, pulled
      out: does another computer read all of it, without a remark that the
      stick was not taken out properly? How long the copy took is worth a
      number.
- [ ] **Pulled out while a file is copied to it**, several times: what is said,
      and whether the stick is in order afterwards for the other computer too.
      Only with a stick that holds nothing.
- [ ] All of it with the mouse as well: opened with a click on its card under
      "Computer", a folder dragged to it, *Safely remove*. How long does the
      card take to come and to go? Does anything of the window stand still
      meanwhile?
- [ ] *Check...* on a large one: how long it takes, and whether the bar moves
      evenly.
- [ ] On a hub, on the front of the computer, on a card reader with and without
      a card in it, two at once, one with its switch for write protection on.
- [ ] A disk in a case with a supply of its own; an old disk drive that starts
      slowly: is it there when it has come up to speed?

Disks (with a stick or a disk that may be lost: **nothing of it was ever done to a
real one**)

- [ ] Every disk and every stick of the computer is in the list, with its right size
      and with what is really on it. What cannot be changed says why, and the reason is
      the right one.
- [ ] A stick from a shop: formatted with FAT32, and the other computer reads it and
      writes to it. The same with *New partition table...*. Does a stick for a camera or
      a television still work there?
- [ ] The ISO image of DuffOS written to a stick with *Write an image to this disk...*,
      the reading back included, and **a computer started from it**. How long it takes is
      worth a number.
- [ ] A stick that says it is larger than it is, if somebody has been sold one: making a
      partition on it has to end with a sentence about that.
- [ ] A slow card reader, a stick pulled out in the middle, an NVMe disk with sectors of
      4096 bytes.

Backup (onto a stick or a second disk that holds nothing else)

- [ ] A home folder with some gigabytes of photographs and documents, onto a stick
      with FAT32 and onto one with DuffFS: how long the first backup takes and how long
      the next one, and whether the computer can be used meanwhile.
- [ ] The stick pulled out in the middle, and put back: the next backup goes on, and
      *Check...* finds nothing damaged.
- [ ] A day later: a backup is made by itself as soon as the stick is plugged in, and a
      notice says so. A week with the stick away: it is not told every day.
- [ ] The stick on a Linux: a file put together again from the pieces that the list
      in `snapshots` names, one behind the other, unpacked by `gzip` where they are
      packed: the same as the original.
- [ ] Everything put back on another computer with DuffOS, or on this one after it
      was installed anew.

Printers on a USB cable (none was ever plugged in. In this order, and `dmesg >
/Home/Documents/log.txt` keeps the lines with `Print` and `USB`, which are
wanted in any case)

- [ ] Switched on and plugged in, with the page "Printers" of Settings open:
      within some seconds it is in the list by its name. The log says which
      languages it reads: **that line is worth a note for every model**, also
      of one that is refused.
- [ ] Pulled out it is gone from the list; at another port it is back, and
      still the standard if it was.
- [ ] A test page; three pages from Notepad, two copies of them, both sides; a
      PDF with a picture. "Printed" or "Sent": the first says that the printer
      has confirmed it.
- [ ] No paper: the window says so within ten seconds, and it goes on by
      itself, no page missing and none twice.
- [ ] Ten pages, *Cancel* at the second, and a test page right after that: it
      is whole, and nothing of the other document comes with it. **Rubbish on
      the paper would be the most useful thing to hear of.**
- [ ] Ten pages, and the cable pulled out in the middle; plugged in, *Try
      again*: all ten, whole. The same with the printer switched off and on,
      and with its cover opened.
- [ ] Two programs that print at once: the second waits.
- [ ] A printer that is refused on its cable: does it print by its address on
      the network?

Headsets and loudspeakers on USB (none was ever heard). For each the lines
`Started USB sound` and `Sound goes to`

- [ ] `/samples/beep.app 440 10000`, and then the headset plugged in: the tone
      goes over to it within a second, and back when it is pulled out.
- [ ] Player for ten minutes. **A click every few seconds** says that the clock
      of the device is not followed; a song that is too high or too low, that
      its rate is wrong.
- [ ] Behind a hub, in a dock, in the socket of a screen: a device of 12 Mbit/s
      behind a hub of 480 is what no emulator here has.
- [ ] The volume from 0 to 100 % in even steps; the buttons on its cable.
- [ ] One that is not used at all: the line `USB device on port`, and what
      `lsusb -v` says of it under Linux.

Secure Boot (last of all, and only with a key of one's own:
`docs/SECURE-BOOT.md` has every step, and what has to be saved before. Its
commands were gone through with OVMF; the setup of no real computer was ever
seen)

- [ ] The setup of the computer: can a certificate be added beside those that
      are there (*db*, *Custom*)? Its model is worth a note either way.
- [ ] A stick signed by oneself, Secure Boot on: it starts, and "About" in
      Settings says that Secure Boot is on and whose key it is. The same after
      an installation, and Windows beside it.
- [ ] An image that nobody has signed: refused by the firmware, before anything
      of DuffOS runs.

Installing on a disk of the computer (**with a disk that may be lost.** Nothing
of it was ever done on a real one; what the program does and what it leaves
alone is in the README under "Installing DuffOS". In this order, because the
first two cost nothing)

- [ ] From the stick or a CD with the ISO image, *Install DuffOS*: each disk of
      the computer is in the list, with its right name and size and with what
      is really on it. A disk that is described wrongly is where to stop, and
      worth a photo.
- [ ] For each disk the second page: which ways it offers, and what it says of
      those it does not. For one of them the plan, read to its end, and
      *Cancel*. The other system starts as before.
- [ ] If DuffOS is on a disk or a stick already, *Repair the DuffOS that is
      there*: it starts afterwards, with its files.
- [ ] **A whole disk** that may be lost, better alone in the computer. The last
      page says whether the firmware took the entry. Without the stick the
      computer starts DuffOS, also after its plug was pulled for a minute. If
      it does not: does its list of what it can start have a *DuffOS*, and does
      the disk start when it is chosen there?
- [ ] **An encrypted disk**, on the disk that may be lost: *Encrypt the disk*, the
      recovery key on paper. Does the computer ask for the password at its start,
      does every key arrive (a keyboard with a cable, that of the laptop, one
      behind a hub), and do the mouse and the touchpad work there? How long does
      it say "Checking..."? Half a second would be right, more than two too much.
- [ ] The same with the recovery key, after three wrong passwords; and the disk in
      another computer, one with less memory if there is one: either it opens, or
      it says how much memory it takes, and the recovery key opens it.
- [ ] How long a file of some gigabytes takes to an encrypted disk and from it, and a
      start, beside the same without encryption: on a fast disk the cipher will be what
      is waited for (some 200 MB in a second on one processor was measured, and
      not on a computer like that).
- [ ] What another system says of the encrypted disk: it has to see a partition
      that it does not know. **It is not to offer to format it.**
- [ ] **Beside Windows**, on a disk of which there is a copy: BitLocker off
      (*device encryption* of a laptop, too), some gigabytes made free with
      *Shrink Volume*, and Windows restarted, not shut down. The plan names
      Windows and the free piece. Afterwards DuffOS starts first, and shows a
      list for five seconds; Windows starts from it and has everything, without
      a question for a key and without a repair; its clock is right, and that
      of DuffOS, too.
- [ ] Windows restarted a few times, and after its next large update: does the
      computer still start DuffOS first? Some firmwares and some updates put
      Windows in front; the menu of the firmware brings DuffOS back.
- [ ] **Beside a Linux**, in the same way: it is in the list of the five
      seconds under its name, and starts.
- [ ] The guide at the first start of the new system, on the computer of somebody who
      has never seen it: which question is not understood? Is the place where one lives
      in the list, or a town with the same time? Does the keyboard that it proposes fit?
- [ ] In any case `/System/Logs/log.txt` of the new system and, from the
      medium, `dmesg` before the restart: the lines about disk, volume, files
      and firmware.
- [ ] The new system has DuffFS, which no real disk has ever had: how long a start
      takes, whether a power cut in the middle of a copy leaves everything in order,
      and whether anything of it is ever repaired at a start without a reason.
- [ ] A DuffOS from before 0.7.0 on a disk, with FAT32: *Repair it and bring DuffOS
      0.7.0* from the medium. It goes on with FAT32, and its files are all there.
- [ ] *Repair the start* in Recovery: does the list of the firmware still have one
      *DuffOS* afterwards, and not two?

Swap (an installation on a disk of 6 GB or more. Whether a computer can be used
while it swaps is the question; on a machine that is emulated nobody can tell)

- [ ] `/samples/faults.app pattern <MiB> 2` in several windows at once, each with a
      little less than the line `Started swap (...)` of the log says a program may
      have, and in so many that together they want more than the computer has
      memory; once on a SATA disk and once on an NVMe one: how long it takes, and the
      line `Stopped swap (...)` at the shutdown, which says how much went out and
      came back.
- [ ] Meanwhile: a window moved, the Menu opened, a line typed in Notepad. Does it feel
      as usual?
- [ ] The processor at its limit while the disk is not: then the cipher is what costs
      the time, and the instructions that processors have for it would be worth
      their while.
- [ ] Users on the new system: how long a password takes on this computer, and
      the lock after a while.

Shutdown

- [ ] `reboot`: the shutdown log ends with `Stopped USB controller` and
      `Restarting`, the computer starts again, and `/tmp/pc.txt` is there.
- [ ] `shutdown`: the computer turns off. (Before that the programs of its
      firmware are asked how; that no real board has ever been.) The next start
      does not say that the volume was not unmounted cleanly.
- [ ] The power button, pressed for a moment: the same as `shutdown`, and a
      Notepad that holds changes asks first. Pressed once, does it do so once?
      Held down for some seconds, it cuts the power on most computers, whatever
      runs: the chipset does that, and no system is asked.
- [ ] The lid of a laptop, closed and opened: two lines in the log, and nothing
      else happens. After `reg set system/power/lid = shut down` closing it
      shuts the computer down.
- [ ] After `echo test > /tmp/cut.txt` and `sync`, the power taken away: the
      next start checks the volume, and the file is there. No real disk or
      stick has ever been asked whether it keeps what it says it has.

When something fails, the lines that matter are those that start with
`[FAILED]` or `[ WARN ]`, the line of the controller (it says which
version it has, how many ports, and whether it was taken over from the
firmware), and the `PCI` lines. Without a serial port the screen is the
only copy until the desktop runs, so a photo of it helps; a boot that
hangs leaves its last line as the place where it stopped. A device that
does not answer makes the boot wait, 5 seconds at most for each request
it gets, and then go on without it.

## 7. What is not covered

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
