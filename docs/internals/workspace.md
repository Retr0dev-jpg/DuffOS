# Architecture

## Workspace

```
kernel/              the kernel: the UEFI application that is the system without its programs
  src/boot/            firmware handoff (GOP, memory map, ACPI pointer, ExitBootServices);
                       what the firmware started the kernel from, the options it was
                       started with, whether Secure Boot is on (origin.rs); the choices of
                       a start, if somebody asks for them (choices.rs)
  src/arch/            x86_64: GDT (with the segments of ring 3), IDT and interrupt stubs
                       (with the gate of the system calls), another way into the kernel for
                       processors that guess too much (gate.rs), APIC, I/O APIC, PIC, PIT, ports,
                       CPUID, what each processor has of its own, starting and halting the
                       further processors (smp/, and the page they begin in: trampoline.rs),
                       the registers for floating-point numbers and vectors, the guards
                       against processors that guess (speculation.rs), the processor's own
                       generator of random numbers
  src/irq/             interrupts of devices: who has which vector, by message or by a line
  src/mm/              physical frames, page tables, heap, task stacks, MMIO and DMA
                       memory, the address spaces of the programs, how every processor is
                       made to forget a page that was taken away; the second table of a
                       program, without the kernel, for processors that need that
                       (split.rs); the page tables that the services of the firmware run
                       with (firmware.rs); large pieces of the kernel's memory, which have
                       pages of their own (large.rs), the cushion for when there is no
                       memory left (cushion.rs), the memory that a password is worked
                       through in (workspace.rs), and the task that makes room then
                       (keeper.rs); the partition for swap and the task that moves pages
                       there before anybody has to wait for it (swap.rs), and what
                       happens in the tables of a program on the way (user/moving.rs);
                       requests that are refused on purpose, in test builds (refusals.rs)
  src/acpi/            finding and reading the ACPI tables and registers; the programs in
                       them: what they get at in this computer (host.rs), who asks them
                       for something (interpreter.rs), and what drivers want to know
                       (firmware.rs); the events of the firmware (events.rs) and the task
                       that does something about them, the power button and the lid among
                       them (task.rs); the embedded controller of a laptop (ec.rs); the
                       batteries and the plug, the temperatures and the fans, the brightness
                       of the screen (devices/)
  src/drivers/         serial, framebuffer, PCI, AHCI, NVMe, how the two wait for their
                       controllers (waiting.rs), the RAM disk of a live system, PS/2,
                       real-time clock, the list of disks, the network adapters: Intel in
                       two families (e1000, igb) and Realtek; sound: Intel HD Audio (hda/)
  src/audio/           sound: what the programs have open (stream.rs), the task that mixes
                       it (engine.rs), and what that needs of a device (output.rs)
  src/drivers/usb/     the xHCI controller, with its long transfers, its streams, and
                       transfers that end when their time is over (xhci/), what is
                       connected where (topology.rs), the list of the drivers for devices
                       (class.rs), hubs, everything one types or points with (hid.rs), and
                       the same for what hangs on an I2C bus or comes by Bluetooth
                       (hid/elsewhere.rs, hid/paired.rs), adapters for Bluetooth
                       (bluetooth.rs), disks, also those that come and go while the
                       system runs (storage.rs), headsets and loudspeakers (audio.rs); the devices
                       nobody has a driver for, which program has which part of them, what
                       such a device sends at a steady pace, and which programs have a
                       camera (programs.rs); the trial of the streams, which only test
                       builds have (stream_test.rs)
  src/drivers/i2c/     touchpads, and keyboards and screens of tablets, on the I2C bus of a
                       laptop: the tables of the firmware know them (hid.rs), and the
                       controllers they hang on (bus.rs); one that is played, for test
                       builds (played.rs)
  src/bluetooth.rs     Bluetooth: the task that gives `crates/bluetooth` an adapter and a
                       clock, keeps the keys of the paired devices, and has ready what
                       Settings asks for
  src/touchpad.rs      a touchpad, whatever bus it hangs on: from what the fingers do to the
                       queue of the input, as the user has chosen it
  src/gui/             boot console, which remembers its letters; windows, with what is
                       new in the picture that a program hands over, and the small pictures
                       the taskbar shows of them, what the mouse carries from one window to
                       another, the font files of the volume; how much is painted and how
                       long that and the way to the user takes, for test builds (timing.rs)
  src/gui/desktop/     the desktop, a file for each part: where things lie, the windows,
                       the places they take at the edges of the screen, the keys, the
                       mouse, the menus, the notifications and the list of them, the signs
                       of the taskbar, that of the camera among them, and the panel of the
                       volume (tray.rs, sound.rs), the list of the layers that a picture is
                       painted from (paint.rs, with the background the program Desktop
                       draws its icons into) and, in test builds, a look at whether it is
                       right (paint/check.rs), the panel in which the system asks for
                       passwords (guard.rs, guard/)
  src/user/            programs: loading a file into an address space of its own, each
                       time at other addresses, with the code of one that runs already
                       (shared.rs) and the libraries it asks for (library.rs), running it
                       in ring 3, ending it, also to
                       get its memory back when there is none (shortage.rs); which of its
                       pages go to swap (swapping.rs); having the user choose a file for
                       it (picking.rs); its threads
                       (thread.rs) and how they wait for one another (futex.rs), how
                       urgent each is (level.rs); its windows (windows.rs); the disks as
                       such, and who has claimed which part of them (disks.rs); its sound
                       (sound.rs); the USB devices it drives itself (usb.rs); the test of
                       all that at boot; the kernel's copy of the Command Prompt
  src/user/syscall/    the system calls, a file for each group of sixteen numbers
  src/users.rs         who uses this computer: their list, who is signed in, whose files
                       are `/Home`, and passwords that are looked at; signing in, the lock
                       and signing out (users/session.rs), users who come, change and go
                       (users/change.rs)
  src/rights.rs        which program may do what: every call that reaches a file, a key or
                       something that is everybody's asks here, and an administrator is
                       asked from here; who a program is that runs, what the user has
                       allowed it and who has started it (rights/standing.rs), and the
                       files that he has given it (rights/files.rs)
  src/password.rs      works through a password, in a task of its own
  src/net/             the network: what it needs from an adapter and which one is used,
                       the interrupt of the adapter, the rings the adapters share, the
                       TCP/IP stack (smoltcp) and the task that runs it, the address (from
                       DHCP or set by hand), names, the clock, the change of summer time at
                       its second (zone.rs), the sockets of the programs
  src/task/            tasks: carries out what the scheduler of `crates/kcore` decides; the
                       processor time of every task
  src/time.rs          the clock that counts up (the tick, and the time-stamp counter for
                       ticks that were lost), calibrated delays
  src/sync/            spin lock and mutex, the order they are taken in, the signal an
                       interrupt wakes a task with, and the list of those who wait for the
                       same thing (waitlist.rs)
  src/random.rs        random numbers: what they are made from, and the seed for the
                       next start
  src/room.rs          memory for what somebody else has said the size of, which can be
                       refused
  src/klog.rs          the kernel log
  src/logfile.rs       the log on the disk, and the ones of the two starts before
  src/lang.rs          the language of the desktop: reads its texts from the volume
  src/input.rs         the input queue, which keeps nothing of a key that was taken out
  src/fs.rs            the file system service: finds the volume that a path is on; what
                       the volume of the system has in common with the others once it is
                       open (fs/mounted.rs), and before that (fs/open.rs); the files as
                       somebody may use them, whom their owner lets (fs/files.rs)
  src/volumes.rs       the volumes beside that one, in `/Volumes`: which there are, opening,
                       closing, looking after and checking them, asking for the password of
                       an encrypted one, what happens when their
                       disk comes or goes, or somebody signs out, the end (volumes/)
  src/disklock.rs      encrypted volumes: what lies in front of one, what opens it, and
                       the guesses that were wrong; asking at the start (disklock/at_start.rs),
                       and making and changing what opens the disk of the system
                       (disklock/change.rs)
  src/apps.rs          the program manager: which programs there are (by what their
                       files say and what the registry names), starts them with
                       their windows and cleans up after them
  src/first_start.rs   the guide of a system that was just installed: whether it is due, for
                       whom, and that the icons of the desktop wait for its end
  src/clipboard.rs     the clipboard
  src/firmware.rs      asks the firmware for something while the system runs: its
                       variables, and to turn the computer off when nothing else does
  src/esp.rs           the EFI partition that the system was started from, mounted for a
                       moment when something is to be done there
  src/bootfile.rs      the settings that the start needs, held against the registry and
                       written to that partition
  src/next_start.rs    what the next start is to do, for once: written down where the boot
                       manager, the next kernel or the firmware finds it
  src/proof.rs         whether this start is a good one, on a disk with the boot manager
  src/versions.rs      puts the programs of the version that runs into their place, and
                       tidies up after a new one has proved itself
  src/registry.rs      the registry service: keeps the values, reads and writes their files
  src/settings.rs      the kernel's view of the settings it acts on itself
  src/installer.rs     undoes, at boot, an installation that was cut off
  src/display.rs       what is known about the screen: its size, the sizes on offer
  src/power.rs         shutdown, power-off, restart
  src/panic.rs         the panic screen
  src/crash.rs         the report of a panic on the disk, and what the next start makes of it
  src/main.rs          the boot sequence as a list of its phases
  src/start/           what each phase does: the firmware, the processor, the memory,
                       user space, the tables of the firmware, storage, the volume of the
                       system, what is wrong with it, and the check that somebody has asked
                       for (root.rs), which partition is used for swap (swap.rs), the
                       desktop
bootmgr/             what the firmware starts on a computer DuffOS is installed on: a UEFI
                     application of 150 KiB that chooses the version, and goes back to the
                     one before if a new one fails
sdk/                 what a program is built against: the place it starts at, its memory,
                     the system calls as Rust functions, threads and what they get along
                     with (locks, channels), its windows, questions, the panels for
                     choosing a file or a program, and that of the system for a program
                     that is not of it (pick.rs), printing with its panel, on a printer
                     or into a file, notifications, sound, the language, fetching from the
                     web, encrypted or not, for the programs that want it, and
                     floating-point functions for those that want the registers for them;
                     how the battery, the plug and the brightness stand, and how the
                     memory of the computer is used; the volumes, what can be done with
                     them and what a window shows of them, asked by a thread so that no
                     window waits for a slow disk (volumes.rs); USB devices that nobody has
                     a driver for (usb.rs); for the programs of the
                     system the disks as such, with the volumes that are in the way closed
                     and opened again (disk.rs), the users, asking for an
                     administrator (rights.rs), what programs were allowed
                     (permissions.rs), who has signed a package and whom the
                     user trusts (packages.rs), the devices by Bluetooth
                     (bluetooth.rs), how the system was started and what its
                     next start does (boot.rs), what there is for DuffOS on the network
                     (catalogue.rs), and the change to another version of it,
                     from the file it comes in to the next start (update.rs, update/)
crates/abi/          the contract between the kernel and the programs: the numbers of
                     the system calls, the error codes, the structures that cross, and
                     since which version of the contract each of them holds; and the
                     tables of the libraries (libraries.rs)
crates/boot/         how the system starts, as far as that needs no hardware: which disk a
                     start came from and which volume is the root, the options, the state
                     of Secure Boot; the list of systems of the firmware, which of its
                     variables a program may use, and what of its memory is code and what
                     is data; the record of how the last starts went, when a start counts
                     as good, and everything the boot manager decides (manager.rs); how a new
                     version is entered for the next start, and what is tidied up when it was
                     a good one (update.rs); the settings a start needs, as a file of one
                     sector (settings.rs, sector.rs); what a system can ask of its next
                     start, and who does it (next.rs); who has signed a program for the
                     firmware, and whose program it is (signature.rs), and whether Secure
                     Boot may refuse a new version (doubt.rs)
crates/bootui/       what is shown before there is a desktop, on the text console of the
                     firmware: the list with the choices of a start, whether F8 is held
                     down, and the words of it in each language; reading and overwriting
                     a file through the firmware; for the kernel and the boot manager
crates/exe/          the executable format: reading and checking an ELF file, the note in it
                     that makes it a DuffOS program, where in its address space it goes,
                     and putting the addresses in its data right for that; what of it is
                     the same in every run (shared.rs), and what makes a file a library
crates/gfx/          drawing, for the kernel and the programs alike: canvas, font,
                     painter, the look (what each colour is for, the light and the dark
                     palette, measures), icons, the parts windows are built from
                     (buttons, switches, sliders, scroll bars, text fields); a picture made larger
                     and smaller (resize.rs), and how it lies in a part of a window
                     (view.rs); what a window and its program tell each other, and what of
                     it waits (inbox.rs); a picture made of layers, of which nothing is
                     painted that another one covers (scene.rs), what of it has changed
                     (damage.rs), the pointer on it (pointer.rs), the frame of a window
                     (frame.rs), letters that are kept once they were drawn (glyphs.rs),
                     the memory of a screen, which is written to and never read
                     (screen.rs), and text that moves up without reading it (scroll.rs)
crates/registry/     the registry: keys, values, the text of a branch, what is each user's
                     own; the programs and the kinds of files the system knows; the
                     settings of the network, the printers, where new versions come from
                     (updates.rs), what is known of the clock (clock.rs), what the first
                     start has still to ask (first_start.rs); what stays when the settings
                     are put back (reset.rs)
crates/pack/         packages: the format, its reader and its writer, SHA-256,
                     installing, uninstalling, undoing what was cut off, and that one
                     program at a time does it (install/turn.rs); who has signed
                     what (sign.rs, sign/) and which keys count (keys.rs), what a program
                     needs besides (needs.rs); the file a new version of the system comes in,
                     and bringing it to the volume (system.rs); the list of the sums of the
                     boot files; which version of the system its folders belong to, and how
                     they change places (versions.rs)
crates/desk/         the desktop: the text of a shortcut, a shortcut put into a folder
                     and taken out again, the grid of cells the icons stand in, which
                     icon keeps which cell, the icons of a new desktop and which of
                     them are missing; the Recycle Bin: put in, list, bring back,
                     remove, empty, tidy; which notifications are on the screen, for
                     how long, and which are only in the list
crates/kcore/        hardware-independent logic: ACPI and ATA parsers, the keyboard and
                     its seven layouts, mouse packets, heap allocator, frame bitmap, log
                     ring, when the log goes to the disk, the arithmetic of a disk kept in
                     pieces; for USB the requests, the descriptors, hubs and the way to a
                     device behind them, and what is not given to programs (usb/), the
                     registers, structures, transfers and streams of xHCI (xhci/), SCSI
                     commands; the size a screen names in its EDID, the choice among the
                     sizes on offer; the settings text; the rules of a drag from one
                     window to another, the places a window can take; the registers, the
                     descriptors and the models of the network adapters; who gets which
                     interrupt, the capabilities of a PCI device; the scheduler: which
                     task runs next, on which processor, and who has a mutex after whom
                     (sched/); which threads a program has, where their stacks lie, who
                     waits at which address; how the pictures of the windows find room
                     above the taskbar; the order of locks, whose turn it is to show the
                     log; the registers of the real-time clock; how far the counters of
                     two processors are apart, ticks that were lost; what the processor
                     can save of its registers, and what it needs because it guesses;
                     which program goes when memory runs out (memory.rs), which of its
                     pages go to swap before that and how it is written down where they are
                     (swap.rs), and free
                     addresses kept without any memory (ranges.rs); the queues, commands
                     and answers of NVMe; what the programs in the tables of the firmware
                     are kept from (acpi_reach.rs), which events ACPI has and when one
                     comes too often (acpi_events.rs), how one talks to the embedded
                     controller of a laptop (ec.rs), to the I2C controllers of its chipset
                     (designware.rs) and to what hangs behind them (i2c_hid.rs), and the two
                     played for the tests (i2c_played.rs)
crates/net/          the network without an adapter and without a stack: addresses and
                     masks, how the network stands and the words for it, dates and zones,
                     the places a clock can be set to (places.rs), the rules of summer time
                     (summer.rs) and what the clock shows by them (clock.rs), the SNTP
                     packet, taking an address apart, a request of HTTP and its answer
crates/fetch/        fetching over HTTP: going along to another address, going on with a
                     file that came in part, giving up a server that falls silent; a
                     connection that waits for as long as somebody wants (patient.rs); and
                     the command `curl`
crates/tls/          encrypted connections (TLS 1.3 and 1.2) on top of that: who is
                     believed, what is wrong with a certificate in words, and the piece
                     that joins `rustls` with the cryptography of RustCrypto. All of that
                     is the library `tls` (engine.rs, table.rs); a program has the half
                     that calls it (library.rs, session.rs)
crates/fs/           block devices, partition tables (GPT, read, written and repaired from
                     the second one, and the old MBR), the FAT32 driver, on sectors of 512
                     to 4096 bytes, what is put in order from a second copy and what is
                     repaired without one (fat32/survey.rs, repair.rs, report.rs), making a
                     FAT32 file system, which parts of a disk can be a volume (parts.rs), the
                     partition for swap (swap.rs), who may do what with a file by its owner
                     and its rights (access.rs), what is
                     on a volume of another system, when a volume is
                     written out and marked as clean, the file a panic writes to past the
                     file system; DuffFS, a file system of our own with a journal,
                     checksums, a check and a repair (duff/; its format is in
                     `docs/DUFFFS.md`), and among the tests a second reader of it that was
                     made from that document alone (tests/duff_reader/)
crates/random/       random numbers: what is collected, when it is enough, and the
                     cipher that makes the numbers from it (ChaCha20)
crates/lang/         the languages: a text and its translation, how a language writes
                     dates, sizes and numbers, which one is in use; and, for the build
                     tool, the search for texts that have no translation
crates/shell/        the shell: the language (words, tree, variables, patterns, sums),
                     scripts, the commands, a file for each; line editor, scroll-back and
                     selection
crates/explorer/     the file explorer: what it shows of a folder, sorting and searching,
                     sizes and dates in words, copying, moving and removing whole folders,
                     also from disk to disk, what letting go of something does (drop.rs),
                     the rights of files and folders (rights.rs),
                     where the cards of the disks stand (cards.rs), which files are
                     archives, the next file of a kind in a folder
crates/archive/      ZIP files, tar and gzip, read and written, with names that cannot
                     lead out of the folder they are unpacked into; what the program
                     Archive does with one that lies on a volume (volume/)
crates/calc/         what a calculator works out: numbers with fifty decimal digits,
                     terms as people type them, whole numbers in four bases; what the keys
                     of the Calculator do to a term (pad.rs); the command `calc`
crates/picture/      pictures in files: PNG, JPEG, BMP, and GIF with those that move; for
                     the program Pictures. It also writes PNG files (write.rs), for Camera
crates/uvc/          cameras on the USB (UVC): what one says about itself (describe.rs), how
                     one agrees with it on a picture (agree.rs), putting the picture together
                     from what arrives and noticing what is missing (assemble.rs), and its
                     colours (draw.rs); for the program Camera
crates/backup/       copies of files as they were at different times: each is complete,
                     and what did not change is stored once; which are kept (keep.rs), what
                     is chosen and when one is due (choice.rs), and the settings that go
                     along (extras.rs); for the program Backup
crates/text/         editing text: the document behind Notepad and every text field
                     (caret, selection, undo and redo, finding)
crates/hid/          what keyboards, mice, tablets, touch screens and touchpads say about
                     their reports (the report descriptor of HID), what the fields of a
                     report make, and what is pressed, moved and touched by a report, the
                     keys for the volume, for music and for the brightness among it
                     (controls.rs); fingers on a touchpad, from the reports of the pad to what
                     they mean, pointer, clicks and wheel (frames.rs, setup.rs, touchpad.rs);
                     whether a device sends what it has described (promise.rs). The same for
                     USB, I2C and Bluetooth
crates/aml/          runs the programs that the firmware brings in its ACPI tables (AML),
                     with limits for every one of them; the kernel asks them which line a
                     device interrupts by, what is to be done before the power goes, what an
                     event means, whether the lid is closed, where a touchpad is and how it
                     gets its power, and all there is to know about
                     batteries, temperatures, fans and the brightness of a screen, with when
                     something has to be said or done about it
crates/power/        what is said about the battery, the plug and the heat: how full, how
                     long it lasts and when nobody can know that yet, in words; the same for
                     the kernel, Settings and the prompt
crates/audio/        sound without the hardware: what is heard when a program is late
                     (stream.rs), mixing what several programs play (mixer.rs), levels, other
                     rates and kinds of numbers, tones; the registers and words of Intel HD
                     Audio, the way of a sound through its codec, how far a device is that
                     goes around in its buffer (lap.rs), and what an output is called and
                     which one is taken (device.rs); what a device for sound on USB says
                     about itself (uac.rs), and how much goes into each of its packets when
                     it has a clock of its own (pace.rs)
crates/media/        sound in files: WAV, FLAC, MP3 and Ogg Vorbis, and what they say
                     about the music
crates/player/       what a player of music does behind its window: reading ahead, jumping,
                     songs without a gap (deck.rs), the list, what comes next
crates/guard/        who may do what: who the users are and their homes, and what follows
                     on the disk when one comes or goes (users.rs, homes.rs, view.rs);
                     what a program may do with which file and which key (rules.rs), what it
                     has without asking and what the user has given it (grants.rs); the
                     panel in which the system asks for passwords and for permissions, which
                     question comes first, and how long one waits after wrong passwords
                     (panel/, waiting.rs, delay.rs). It decides, and does nothing
crates/permits/      what programs ask for (asks.rs), who they are (identity.rs), and what was
                     said to that (records.rs); the rules of the firewall, which of them counts, and the
                     names a program was given addresses for (reach.rs, reach/, firewall.rs): read by
                     the kernel, written by the Installer and by Settings too
crates/print/        pages for paper: a text laid out on them, a page as a picture, as PDF
                     and in the languages printers read; where a printer on the network is
                     (address.rs), how it is spoken to, and how a document gets there
                     (ipp/, send/); a printer on a USB cable (cable.rs)
crates/secrets/      passwords: working through one with Argon2id, and what is kept of it;
                     the file in which whoever signs packages keeps the secret key
                     (signing.rs), for the build tool; the area of an encrypted disk that
                     holds its key, wrapped once for each password and once for the recovery
                     key (keyarea.rs, wrapping.rs), and that key as it is written down
                     (recovery.rs)
crates/crypt/        a disk that lies encrypted on another one (AES-256-XTS): an encrypted
                     volume, and swap
crates/setup/        installing DuffOS onto a disk, beside another system or alone: what
                     is on the disk, what can be done with it (ways.rs), what would be
                     done, in words and as a picture (plan.rs, words.rs, picture.rs),
                     doing exactly that, and repairing; the lock of a volume that is to be
                     encrypted (lock.rs); whose files and settings go along,
                     and what the first start is to ask for that (people.rs); how much room
                     there is for swap (swap.rs); which disks nothing is written to (refused.rs); putting the
                     start of the system that runs in order (mend.rs); for the programs
                     Install DuffOS, Recovery and Disks, and the build tool makes disks for
                     the scenarios with it
crates/disks/        what the program Disks does to a disk: what is on it, what can be done
                     and why not, what is lost by it in words, partitions that come and go,
                     new tables, images; and what the disk is like when it went wrong
crates/catalogue/    the list of the programs and of the newest DuffOS that can be had:
                     reading it, whether it is signed, what is newer than what is there,
                     what a program needs besides; for the SDK, and the build tool makes one
                     with it
crates/bluetooth/    Bluetooth of the classic kind for keyboards and mice, without a radio and
                     without a clock: what an adapter is told and what it says (hci.rs),
                     starting it, looking for devices, pairing, who is let in, and whom to
                     call (host/), the channels of a connection (l2cap.rs, sdp.rs, hidp.rs),
                     what is kept of a paired device (bond.rs), and the reports, which
                     `crates/hid` reads; for the tests and the build tool an adapter with
                     devices around it that is played (played/)
xtask/               build tool: the programs, the kernel, the boot manager, disk image,
                     ISO image, QEMU, VMware files, release files, the font files of the
                     volume, work with a volume in a file (`volume.rs`), the texts that
                     have no translation yet (`cargo xtask words`), the ACPI tables of the
                     tests (`acpi.rs`), keys and what is signed with them (`signing.rs`),
                     signatures for the firmware (`secure_boot.rs`), the file of a new
                     version (`update.rs`), a folder with packages made into a catalogue
                     (`catalogue.rs`), test scenarios (`src/script/`, a file for each
                     area of what they can say), and what the scenarios give a machine: a
                     network (`lab.rs`, with HTTPS in `lab_tls.rs` and printers in
                     `lab_printer.rs`), users (`accounts.rs`) and USB devices that no
                     emulator has (`src/usblab/`); listening to what a machine has played
                     (`sound.rs`)
languages/           the texts of the system in other languages, a folder for each (see its
                     README); Italian so far
rootfs/              the files of the DuffOS volume, but for the programs, the fonts, the
                     kernel with the boot manager, and what a new desktop holds
tests/scenarios/     scripted QEMU sessions
tests/files/         files that scenarios put on the volume, PDF documents and pieces of
                     music among them with the scripts that make them
tests/scripts/       scripts for the Command Prompt that scenarios run on the system
tests/acpi/          ACPI tables, some with batteries, a lid, fans, a screen and an embedded
                     controller and some that reach for what is not theirs, for the machines of the
                     scenarios and for `crates/aml`, and what another interpreter answers
                     about them
tests/certificates/  the certificates of the servers in the tests of HTTPS, good ones and
                     bad ones, and the script that made them
tests/keys/          the key that signs packages and updates in the tests. Everybody has it,
                     so only a test build believes it; and files of keys that are not to be
                     believed (lies/)
tests/secure-boot/   two keys with certificates for the firmware of the scenarios.
                     Everybody has them, so `cargo xtask` signs no image with them
tests/stand-in/      a small UEFI application that stands for another system in the scenarios
                     in which a computer has one: it says that it was started
tests/frozen/        programs as they were released with earlier versions, which go on
                     running (see "The promise" under User space)
scripts/             wrappers around the build tool
packaging/           the texts and scripts that go into the release packages
.github/workflows/   CI and release
docs/                the pictures in this file, the format of DuffFS, and how a computer is
                     set up for Secure Boot with a key of one's own
```

The thirty-eight crates under `crates/` and the SDK contain everything that can
be written without touching hardware. They are `no_std` libraries that also
build for the host, which is where their unit tests run. The kernel supplies
what is left: the hardware, and the glue between it and those crates.
(`crates/bootui` alone asks the firmware for keys and files, in two of its
files.) None of them waits any more: the last one that was written before
anything used it, `crates/bluetooth`, is in the kernel.

## The programs

No program is part of the kernel. Notepad, the File Explorer, the Command
Prompt, the Calculator, Player, Camera, Settings, the Task Manager, the Registry
Editor, Disks, Backup, Install DuffOS, Programs and Updates, Archive, Pictures,
the PDF Viewer, the Installer, the Desktop, Message, Print, Recovery, Welcome and
curl are files in `/System/Apps` on the
volume, and their sources are not in this repository: they are a Cargo
workspace of their own, the repository
[DuffOS-Apps](https://github.com/Retr0dev-jpg/DuffOS-Apps), which is expected
in a folder called `DuffOS Apps` next to the folder of this repository (`--apps
<folder>` or the variable `DUFFOS_APPS` names another place). Its README says
how a program is written, built and packed.

The two repositories belong together commit by commit. A branch of this
one is built with the branch of the same name there, or with `main` where
there is none; a version names the commit of the programs it is made with
in `scripts/apps-commit.txt`. The programs carry no tags of the system.
They have versions of their own, which the README of their repository
lists, and what is released there are single programs, each with its
package: Clock and Peek. The programs of the system come with the system
and have no package.

What both sides share is here: the contract of the system calls (`crates/abi`),
the reader of the executable format (`crates/exe`), the drawing code
(`crates/gfx`), the registry, package, desktop, network and language crates,
and the SDK (`sdk/`), which is the programs' half of every system call and
changes together with the kernel's half. `crates/shell`, `crates/calc`,
`crates/archive`, `crates/picture`, `crates/media`, `crates/player`,
`crates/print`, `crates/fetch`, `crates/tls`, `crates/setup`, `crates/disks`,
`crates/uvc`, `crates/backup` and `crates/catalogue` are used by the
programs and their library alone; the kernel does not depend on them, and
`crates/explorer` and `crates/text` it has only by way of the desktop and
drawing crates. What draws the pages of a PDF document is in the folder of the
programs (`pdf/`).

Every command of the build tool that makes an image builds the programs first,
reads each file with the checks the loader of the kernel makes, and puts it
where the file `programs.txt` of `DuffOS Apps` says: the twenty-three of the
system in `/System/Apps`, seven samples in `/samples` (`hello.app`, `peek.app`,
`faults.app`, `threads.app`, `knock.app`, `beep.app`, `curves.app`), and the
two packages of Clock beside them. The target is `x86_64-unknown-none`, or
`x86_64-unknown-linux-musl` for a program that has the word `float` in that
file (see [Design decisions](../decisions/README.md)). The build stops if the note
of a program of the system says something else than the list the kernel has of
them (`duffos_registry::programs::SYSTEM`).

A program does not carry the place of the sources on the machine that
built it. The compiler would write the whole path of every file of the
system that a message of a program can name, with the name of the user
and of every folder above; both build tools have it write `duffos` for
the folder of the system instead, and say so if a program names the
folder after all. Without this the size of every program changed with
the length of that path, and scenarios wait for sizes. What is left is a
sum over the place in the names of the functions: the same sources built
in another folder give programs that differ in those names and, now and
then, by a few bytes in size (8 of 72632 in the one case that was
tried).

The kernel carries a copy of one program, the Command Prompt, inside its own
file (some 1.4 MiB, without the names of its functions). It is
started when the file on the volume cannot be read, which is the case on a
machine without a usable disk: there a prompt is all the user has. It is the
same program, loaded by the same loader into ring 3, and the log says which of
the two runs.
