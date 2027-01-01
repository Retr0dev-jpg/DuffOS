# Decisions: input, sound, printers, cameras and power

**Code:** `kernel/src/drivers/`, `kernel/src/input.rs`, `kernel/src/touchpad.rs`, `kernel/src/audio/`, `kernel/src/bluetooth.rs`, `kernel/src/power.rs`, `crates/hid/`, `crates/bluetooth/`, `crates/print/`, `crates/uvc/`, `DuffOS-Apps/print/`, `DuffOS-Apps/camera/`

The choices about devices, each with its question and what follows from it. How the code works is in [Input, USB,
Bluetooth and sound](../internals/input-and-usb.md) and
[Interrupts, the clock and the screen](../internals/drivers.md).

## Drivers

### One queue for all input

**Question:** How can several kinds of keyboards and mice work side by side?

**Choice:** PS/2, USB, I2C and Bluetooth all put their events into one queue, and the desktop does not know where an
event comes from.

**What follows:** A new kind of device needs no change above the queue. All kinds work at the same time, and nothing
chooses between them.

### USB only through xHCI

**Question:** Which USB controllers get a driver?

**Choice:** Only xHCI, which PCs have had since about 2013 and which serves all their sockets. UHCI, OHCI and EHCI
would be three more drivers for machines that mostly have PS/2 and SATA anyway.

**What follows:** On an older computer USB does not work, and the log names the controller as not used.

### An untried driver says so

**Question:** What about hardware that no emulator has and nobody had at hand?

**Choice:** Its driver was written from documents, is tested against made-up registers, and the log calls it untried.

**What follows:** If such a driver cannot start an adapter, it logs the registers and leaves the adapter alone, so
that the first person with that computer can send back a useful log.

### USB devices for programs, one at a time

**Question:** Which USB devices may a program use directly?

**Choice:** Only those that no driver takes. What one types with and what holds files is never given away, and a
device belongs to one program as long as that runs.

**What follows:** A rare device needs a program and not a change of the kernel. Two programs can never share one.

## Keyboards, mice and touchpads

### Mice describe themselves, keyboards use the boot protocol

**Question:** Should a USB device be read by its own description or by the simple "boot" protocol?

**Choice:** Mice, tablets and pads by their own description, with the boot protocol for a mouse that describes itself
badly. Keyboards by the boot protocol if they have it, because it is the same for all and tells everything.

**What follows:** Side buttons and tablets work, which they did not while only the boot protocol was used. A keyboard
with a faulty description still types.

### The layouts are those of Windows

**Question:** Which characters stand on which key?

**Choice:** Those of Windows, because that is what is printed on the keys. Only the Italian layout has `~` and `` ` ``
besides, where Linux has them, for the command prompt.

**What follows:** The layouts are drawn in the source as the keyboard looks, so that a mistake can be seen.

### The layout key goes back and forth

**Question:** What does Windows key+Space do if more than two layouts were chosen?

**Choice:** It changes between the first two only. Going round in a circle would mean looking at the sign each time.

**What follows:** To use a third layout, you move it to the top in Settings.

### One touchpad engine for every bus

**Question:** Where is it decided what fingers mean?

**Choice:** In one piece of code for USB, I2C and the tests. It counts in whole numbers from the size that the pad
gives.

**What follows:** The driver of a bus only has to get and set a report. A finger goes as far on a small pad as on a
large one.

### Unclear strokes are not made up for

**Question:** What happens with a movement whose meaning was not clear at first?

**Choice:** It is dropped. Three fingers that are lifted one after the other would otherwise turn the wheel at the
end.

**What follows:** The first bit of a stroke can be lost.

### I2C devices are asked

**Question:** How does the kernel notice a finger on a touchpad at the I2C bus?

**Choice:** It asks the pad again and again, because in most laptops the interrupt ends at a chip that would need a
driver for each chipset. Where the tables of the firmware name an interrupt that can be had, it is used.

**What follows:** The first movement comes up to about thirty milliseconds late.

### A transfer is late only if it does not move

**Question:** When is an I2C device given up?

**Choice:** When nothing moves any more, and not when the whole transfer takes long. With one clock for the whole,
devices without a fault were given up on a busy computer.

**What follows:** Whoever adds a time limit there should count from the last progress.

## Bluetooth

### The protocol is a crate without a radio

**Question:** How can Bluetooth be tested without an adapter?

**Choice:** `crates/bluetooth` gets bytes and the time, and says what is to be sent. Adapters and devices are played
on the build machine, broken off at every moment and made to lie.

**What follows:** Who writes both sides makes the same mistake twice, so the example conversations of the
specification are in the tests, byte by byte. No real adapter was ever used.

### A device is paired with the computer

**Question:** Does a paired keyboard belong to a user or to the computer?

**Choice:** To the computer. If it came and went with a user, nobody could type at the lock.

**What follows:** With users, pairing and removing need an administrator.

### What can type has to prove itself

**Question:** When is the user asked before a device is paired?

**Choice:** When it has proven nothing and its reports can type, whatever the device calls itself.

**What follows:** A "mouse" with keys is not paired without a word.

### The computer decides about safety, not the adapter

**Question:** Who decides whether a connection is good enough, and who sees the keys?

**Choice:** The kernel does. Without proof, encryption and a key that is long enough, nothing of a device is read. No
program can read the keys, not even one of the system with an administrator behind it.

**What follows:** There is no way to export or show the keys of paired devices.

## Sound

### Mixed in the kernel by the most urgent task

**Question:** Who mixes the sound of the programs?

**Choice:** The kernel, in the task with the highest priority, 30 ms ahead of what is heard. It waits for no program,
because sound that comes too late is heard at once.

**What follows:** The mixer must never wait for a device or a lock that is held for long.

### A late program is silent

**Question:** What is heard when a program does not deliver in time?

**Choice:** Silence, until it has a tenth of a second ready again. Many tiny pieces would buzz, which is worse than
one gap.

**What follows:** A program should have some sound ready in advance.

### Sound goes on without a device

**Question:** What does a program do on a computer that cannot play anything?

**Choice:** The same as always: its sound goes on by the clock.

**What follows:** No program needs a second way for that, and a player does not stand still.

### A headset sets the pace, within limits

**Question:** Whose clock counts with a USB device that has its own?

**Choice:** That of the device, for two clocks are never alike and the mixer would soon be ahead or behind. Values
that cannot be are passed over, and a device that keeps sending them is not listened to any more.

**What follows:** Long playing has no clicks, and a faulty device cannot confuse the mixer.

### Volume and music keys belong to what is heard

**Question:** Which program gets the keys for pause and next, and where is the volume?

**Choice:** The keys go to the program that made the last sound, not to the window in front. The volume is in the
taskbar, and its panel for the keys takes no keyboard from whoever types.

**What follows:** Headphones have a volume of their own, so nobody gets that of the loudspeakers in the ears.

## Printers

### A printed page is a picture

**Question:** How does a program describe a page?

**Choice:** It draws the page as it draws a window, in strips of 256 lines, because a whole page takes 35 MB. Only the
PDF Viewer draws whole pages, because its library does.

**What follows:** Programs need nothing new to print. Files are large, and nothing in them can be searched.

### *Save as PDF* is a printer

**Question:** How can printing be used and tested without paper?

**Choice:** *Save as PDF* is the first entry in the list of printers and goes the same way as they do.

**What follows:** Tests read back what comes out. Everything up to the printer itself is tested that way.

### One program speaks to printers

**Question:** Who talks to a printer, on a cable or on the network?

**Choice:** `print.app`, and neither the program that prints nor the kernel. It reads the answers of a stranger, and
only while somebody prints.

**What follows:** Notepad can be closed while the paper comes out. Nothing stays in memory to watch for printers:
whoever shows a list looks.

### No drivers by makers

**Question:** How does DuffOS know what a printer can do?

**Choice:** It asks the printer (IPP, or its identification on a cable), and otherwise uses one of the languages that
nearly all read.

**What follows:** There is no list of models and nothing to fetch. A printer that reads only a language of its maker
is refused.

### A document that is cut off is cleared in the printer

**Question:** What if printing over a cable stops in the middle of a page?

**Choice:** The printer is told to forget what it has, at the latest before the next document. Otherwise it would
print half a page with the next document, on the paper of somebody else.

**What follows:** This also holds when the program was ended or the cable pulled out: `print.app` finds out before it
sends the next document.

## Cameras

### The system says who has a camera

**Question:** How does the user know that a camera is on?

**Choice:** The system shows a red sign where no program can paint. What counts is that a program has the camera, and
not whether pictures come at this moment.

**What follows:** The sign stays as long as a program could film, also on the lock.

### A program with few rights reads the pictures

**Question:** Where are the data of a camera understood?

**Choice:** In the program, because they come from a stranger. The kernel only hands over packets, and *Camera* is
held to cameras and the folder Pictures although it belongs to the system.

**What follows:** A mistake in the reading does not harm the kernel.

### Lost packets are reported

**Question:** Who notices a picture with a hole?

**Choice:** The kernel, which alone knows that a packet was lost. It says so with the next packet, and the picture is
thrown away.

**What follows:** A bad cable does not look like a bad camera.

### The window is a mirror, the file is not

**Question:** Is a picture shown as in a mirror?

**Choice:** In the window yes, because people know themselves that way; in the file never.

**What follows:** Others can read a sheet that is held up to the camera.

## Power

### The power button is *Shut down*

**Question:** What does a short press do?

**Choice:** The same as *Shut down* in the Menu, so programs with unsaved work ask first. Before the desktop is there,
a press counts for nothing.

**What follows:** For a computer that hangs there is only holding the button down, which the board does by itself.
Settings can give the button another meaning.

### Closing the lid does nothing

**Question:** What happens when a laptop is closed?

**Choice:** Nothing, unless the user chooses something. Other systems go to sleep, and DuffOS cannot.

**What follows:** A closed laptop goes on using its battery.

### Only what the computer has is shown

**Question:** What does the desktop show on a computer without a battery or lid?

**Choice:** No sign, no brightness and no empty lines. Sleep is not offered anywhere, because there is none.

**What follows:** A new sign or setting has to know whether its device is there.
