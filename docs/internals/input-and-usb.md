# Input and usb

* **PS/2**: the 8042 controller, keyboard (scan code set 2 translated to
  set 1, Caps Lock, Num Lock, keypad) and mouse (the left and
  the right button, the wheel; the middle button is reported and has no
  use).
* **Layouts of the keyboard** (`crates/kcore/src/keyboard/`): a key has one
  number for PS/2 and USB, and a layout says which characters stand on it,
  alone, with Shift, with AltGr and with both. The seven of them are drawn in
  the source as the keyboard is, four rows for each. A test holds that every
  character that can be typed has a picture in the font.
* **USB controller (xHCI)**: the controller is taken over from the firmware,
  reset and set up from nothing. It interrupts when something has happened; the
  handler empties its event ring, passes on what keyboards and mice report, and
  wakes whoever waits for a command, a transfer or a port. Should its messages
  not arrive, the system tick looks at the ring a hundred times a second, as it
  did up to 0.6. An event is read only after the bit that says it is there has
  been seen: the controller may write it while the driver looks. One command at
  a time, and one transfer at a time per endpoint, of up to 1 MiB. After a
  transfer that failed or got no answer, the endpoint is stopped, reset and
  started again, and a device that had refused a transfer is told so. For
  sound, pictures and network adapters there are *streams* as well: up to 240
  packets on their way at a time, in turns that come every millisecond or more
  often (isochronous) or as a device has something to say (bulk), and the other
  settings an interface can be put to. The driver for headsets uses the first
  kind, a program that has a camera does (see "USB devices for programs" below),
  and the trial of a test build uses both. A transfer for a program has a time
  after which it is called off, and says how much had gone by then.
* **USB devices and hubs**: every port with a device on it is reset, the device
  gets an address, and its descriptors say what it is; the log names each with
  its vendor and product IDs, its speed and what it is used for. What a device
  says about itself is checked byte by byte before anything believes it. A hub
  is a device whose driver finds more devices: ports are written with a hyphen
  for each hub on the way, so `5-3` is port 3 of the hub on port 5. Hubs behind
  hubs work, five deep, as the USB specification has it. A port that changes
  while the system runs is dealt with by the USB task, and if a hub goes, all
  that is behind it goes too. The drivers for the kinds of devices stand in a
  list (`kernel/src/drivers/usb/class.rs`); a device with several parts, such
  as a keyboard with a pointer in it, can have several of them. A device that
  no driver takes stays set up, for a program that knows what to do with it
  (`programs.rs`).
* **USB devices for programs** (`kernel/src/drivers/usb/programs.rs`): a program
  that is allowed to takes an interface of a device, one program at a time, asks
  it and moves bytes. What a camera sends at a steady pace is kept for the
  program, 240 packets, which are 240 ms at the speed of USB 1 and may be 30 at
  that of USB 2. Each packet comes with its length and with whether something was
  lost before it, for a picture with a hole in it can still be drawn, and only the
  system knows of the hole. When the program lets go of the device, ends, is ended
  or is not allowed any more, a camera is put back into the setting in which it
  sends nothing; one that sends its pictures in bulk has no such setting and is
  told to clear that way instead, as its class has it. What the pictures mean is
  code of the program (`crates/uvc`): the kernel knows nothing of them.
* **USB keyboards, mice, tablets and touch screens**: such a device
  describes its own reports, field by field, and `crates/hid` reads that
  and says what is pressed, moved and touched. So a mouse has its wheel
  and the buttons at its side, a device without the boot protocol is used
  like any other, and several things in one device (a keyboard with a
  pointer in it) are several drivers. A tablet and a touch screen say
  where on the screen they are; the pointer goes there, and a finger is
  the left button. A keyboard that has the boot protocol, the fixed
  report that firmware asks for, is used with that all the same, for it
  says everything a keyboard has to say; a mouse only if its own reports
  cannot be used, with a line in the log that says why. The reports
  become the same events the PS/2 drivers produce and go into the same
  queue. The keys for the volume, for music and for the brightness, which come
  in a report of their own, go there too, and the desktop has them before any
  window. A USB keyboard does not repeat a held key, so the driver does
  (after 500 ms, then eleven times a second, as PS/2 keyboards start out),
  and it sets the lights of the lock keys. A device that refuses to be told which
  of its two kinds of reports to send is used with those that it describes; if
  twenty of them in a row are others, the log says so and it is left alone.
* **Touchpads** (`crates/hid`, `kernel/src/touchpad.rs`): a pad that describes
  itself as one is asked to say where the fingers are, since it plays a mouse from
  the beginning. One that refuses stays the mouse, and the log says so. A pad with
  more fingers than fit into a report sends them in several, which are put together
  by the time that stands in each. What the fingers mean is counted in whole
  numbers, hundredths of a millimetre and the clock of the pad, from the size that
  the pad gives for itself; the numbers for it stand at the top of
  `crates/hid/src/touchpad.rs`, each with what it means. Whatever a pad says, a
  button that goes down is let go of once: by the finger, by the time, or when the
  pad is gone. Where the fingers are is in no log.
* **Touchpads and keyboards on I2C** (`kernel/src/drivers/i2c/`): no such bus can
  say what is on it, but the tables of the firmware know (`PNP0C50`, HID over I2C).
  They say behind which controller a device is, at which address and speed, by which
  line it interrupts, and where its descriptor is (`_DSM`), and they switch it on
  (`_PS0`). The controllers are the DesignWare ones that the chipsets of Intel and
  AMD have; a transfer is late when nothing of it has moved for a tenth of a second,
  not when the computer is busy. **In most laptops the line of a touchpad ends at a
  chip for which there is no driver**, so it is asked again and again, a hundred
  times a second as long as a finger is there. A device that answers nonsense fifty
  times in a row is started anew, five times at most. What is there and cannot be
  used has a line with the reason and the words "if it is the touchpad, a USB mouse
  is needed". A computer whose tables name none of all that has not even a task for
  it.
* **Bluetooth** (`kernel/src/drivers/usb/bluetooth.rs`, `kernel/src/bluetooth.rs`,
  `crates/bluetooth`): the driver hands on what an adapter says and what it is told,
  in a buffer of 64 KiB that is wiped as it is read, and leaves the interface for
  speech alone. The crate knows the rest, without a radio and without a clock. The
  channels of a connection (L2CAP), the questions what a device is (SDP) and the
  reports of keyboards and mice (HID) are read there, and nothing that comes from
  outside is believed: lengths, numbers and orders are held against what was asked.
  The adapter does the encryption itself, as all of the classic kind do; the
  computer decides whether it is good enough. An adapter that does not answer for
  three seconds is started anew, and given up after the third start. The reports go
  through the same readers as those from USB, so the layout, the repeating, the
  lights and the keys of the system are the same without a line of their own. The keys
  of the paired devices are kept below the address of the adapter in the branch
  `secret` of the registry, and buffers that had one, or what was typed, are wiped.
* **Sound** (`kernel/src/audio/`, `kernel/src/drivers/hda/`): the driver for
  Intel HD Audio resets the controller, asks each codec behind it what it is
  made of, and looks for a way from a converter to each loudspeaker and each
  socket (`crates/audio/src/codec.rs`); the log names all of them. A task takes
  10 ms at a time out of what every program has written, mixes it, and is 30 ms
  ahead of what is heard. The controller goes around in a buffer of 80 ms by
  itself; what has been played is wiped out at each look, so that a task that
  is late is heard as silence and not as the same 80 ms again. Nothing that a
  device says is believed: every wait has an end, and a device that stands
  still or says what cannot be is begun again, three times in a minute at the
  most, and then left alone for the next one, or for none. No program notices.
  After a panic the last thing the kernel does with the device is to stop it.
  Volume and silence are set in the codec where it has an amplifier, and by the
  mixer where it has none. The device is stopped five seconds after the last
  sound. Which output is used is decided anew whenever a plug moves or the
  setting changes: the chosen one if something can be heard on it, else
  headphones, else what is plugged in, else what is built in.
* **Sound on USB** (`kernel/src/drivers/usb/audio.rs`): the driver takes the
  form of sound that suits the mixer best from what a device says it can play
  (`crates/audio/src/uac.rs`), two channels and 48,000 frames a second before
  others, and tells it the rate and the volume. Whatever a device is asked, a task of its own asks it: the mixer never
  waits for an answer, and what plays goes on, also until another output that was chosen is ready. If the bus has no room for the best
  form at the moment, a lesser one is taken and the best one tried again the next time. The bus gives 1,000 or 8,000
  turns a second, and each packet has exactly what the device plays meanwhile.
  Many have a clock of their own and say every few milliseconds how much they
  want; that is followed (`pace.rs`). How far the sound is comes from the
  packets the controller is done with, never from the time of day, so that the
  mixer goes as fast as the device and nothing drifts. A device that does not
  answer is asked for 200 ms each time and three times at most, and for 3 s in
  all when it is plugged in.
