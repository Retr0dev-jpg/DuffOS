# Input, USB, Bluetooth and sound

**Code:** `kernel/src/input.rs`, `kernel/src/touchpad.rs`, `kernel/src/bluetooth.rs`, `kernel/src/audio/`, `kernel/src/drivers/ps2.rs`, `kernel/src/drivers/usb/`, `kernel/src/drivers/i2c/`, `kernel/src/drivers/hda/`, `crates/kcore/src/keyboard/`, `crates/hid/`, `crates/bluetooth/`, `crates/audio/`, `crates/uvc/`

How keys, pointers, fingers and sound get from a device to the programs and back. All keyboards, mice and touchpads end
in the same queue of events (`kernel/src/input.rs`), which the desktop reads. So layouts, repeating keys and the keys of
the system are the same for all of them.

**Believe nothing that a device says about itself.** Lengths, numbers and orders are checked before anything uses them,
and every wait has an end.

## Keyboards and mice

* **PS/2** (`kernel/src/drivers/ps2.rs`): the 8042 controller with keyboard and mouse.
* **Layouts** (`crates/kcore/src/keyboard/layouts.rs`): a key has one number for PS/2 and USB. A layout says which
  characters stand on it alone, with Shift, with AltGr and with both.
* **USB** (`kernel/src/drivers/usb/hid.rs`): a device describes its own reports, and `crates/hid` reads them. Keyboards
  that have the simple "boot" protocol are used with that. Mice are used with it only if their own reports cannot be read.
* A USB keyboard does not repeat a held key, so the driver does: after 500 ms, then every 90 ms.
* A tablet or a touch screen says where on the screen it is. The pointer goes there, and a finger is the left button.

## Touchpads

`crates/hid/src/touchpad.rs` says what fingers mean; the numbers for it are at its top, each with its meaning. A pad that
refuses to say where the fingers are is used as a mouse, and the log says so. Where fingers are is never logged.

**In laptops the touchpad mostly hangs on an I2C bus** (`kernel/src/drivers/i2c/`).

* Only the tables of the firmware know it (`PNP0C50`): its controller, address, speed and interrupt. Without them, as in
  safe mode, it is not found.
* There is a driver for the DesignWare controllers that the chipsets of Intel and AMD have.
* **In most laptops the interrupt ends at a chip that has no driver here.** The pad is then asked again and again, a
  hundred times a second while a finger is there.
* A device that answers nonsense fifty times in a row is started anew, five times at most.
* What cannot be used has a line in the log with the reason and "if it is the touchpad, a USB mouse is needed".

## USB

| Part of `kernel/src/drivers/usb/` | What it does |
|---|---|
| `xhci/` | the controller. It is the only kind with a driver |
| `topology.rs`, `hub.rs` | what is connected where, and what happens when that changes |
| `class.rs` | the list of the drivers for devices |
| `programs.rs` | devices that no driver takes, for programs |

* The controller is taken over from the firmware and set up from nothing. If its interrupts do not arrive, the system
  tick looks for events a hundred times a second.
* `HOSTS` masks interrupts and is never held while something waits. What takes time runs in the task `usb`, or in one of
  its own.
* Commands go one at a time, and transfers one at a time for each endpoint, up to 1 MiB. Sound, cameras and network
  adapters use *streams*: up to 240 packets on their way.
* The log names each device with its IDs, speed and use. `5-3` is port 3 of the hub on port 5. Hubs work five deep.
* A device with several parts can have several drivers. A new driver is a file and a line in `CLASSES`
  ([Adding to the system](adding-to-the-system.md#keyboards-and-devices)).
* In safe mode only hubs, keyboards, mice and disks work.

USB disks are in [Disks and volumes](storage.md).

**Devices for programs.** A program with the permission takes an interface for itself and moves bytes. Of what a camera
sends, 240 packets are kept, each with its length and whether something was lost before it. When the program lets go, ends
or loses the permission, the camera is set to send nothing. What the pictures mean is in `crates/uvc/`, which only
programs use.

## Bluetooth

| Part | What it knows |
|---|---|
| `kernel/src/drivers/usb/bluetooth.rs` | the adapter: hands on what it says and is told |
| `crates/bluetooth/` | connections, questions what a device is, reports of keyboards and mice; without a radio, and tested so |
| `kernel/src/bluetooth.rs` | the task between the two |

* The adapter encrypts, as all of the classic kind do. The computer decides whether that is good enough.
* An adapter that does not answer for three seconds is started anew, and given up after the third start.
* The keys of paired devices are in the branch `secret` of the registry, which no program can read. Buffers that held a
  key, or what was typed, are wiped.

## Sound

The task `sound` (`kernel/src/audio/engine.rs`) takes 10 ms at a time from every program, mixes them and is 30 ms ahead
of what is heard. It waits for no program and no device. A program that is late is silent for a moment.

* A program has up to eight streams, all together 32. The mixer is in `crates/audio/` and needs no device.
* **Intel HD Audio** (`kernel/src/drivers/hda/`): looks in the codec for a way to each loudspeaker and socket; the log names
  them.
* **USB** (`kernel/src/drivers/usb/audio.rs`): takes the form of sound that suits the mixer best, two channels at 48,000 Hz
  first. A device with a clock of its own says how much it wants, and that is followed. A task of its own asks the
  device, so the mixer never waits.
* **The output** is what was chosen in `system/sound/output`, if something can be heard on it. Else it is headphones, else
  what is plugged in, else what is built in.
* **When a device fails** it is started again, three times a minute at most. Then the next one is used, or none. Programs
  notice nothing.
* Five seconds after the last sound the device is stopped. A panic stops it as well.

## What was never tried

**No real USB device, touchpad, Bluetooth adapter or sound device was ever used with this**, only those of QEMU and VMware
and devices that the tests play. [Untested hardware](../testing/untested-hardware.md) has the list. The scenarios are
`b-usb-...`, `b-touchpad...`, `b-i2c-...`, `b-bluetooth-...`, `b-camera...` and `a9-sound-...`.
