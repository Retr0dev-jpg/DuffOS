# 6. A first try on a PC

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
