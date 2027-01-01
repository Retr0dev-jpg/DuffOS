# Checklist for devices

**Code:** `kernel/src/drivers/`, `kernel/src/net/`, `kernel/src/audio/`, `kernel/src/bluetooth.rs`, `DuffOS-Apps/camera/`, `DuffOS-Apps/print/`

What to try with each device, on a computer that has gone through [A first try on a PC](first-pc.md). Take the parts you
have devices for. What is built into a laptop is in [the list for laptops, power and speed](manual-laptops.md).

**No real device of any kind has been used with DuffOS 0.7.0.** So every model is worth a note, also one that works: its
name, and its lines of the log (`dmesg > /Home/Documents/log.txt`).

## Keyboards, mice and hubs

- [ ] A wireless set with one receiver, a mouse and a keyboard for players, a tablet, a touch screen: each is named in the log, and works.
- [ ] Hubs of USB 2 and USB 3 with keyboard, mouse and stick on them: there at the start, plugged in later, and the hub pulled out
      with everything on it. **An old keyboard on a fast hub** is the case no emulator has.

## Bluetooth

- [ ] The log has `Started Bluetooth adapter on port ...`, or why it is not used. Most in notebooks need a file of their maker.
- [ ] *Settings*, *Bluetooth*: a keyboard and a mouse are found, and the number to type works.
- [ ] They come back after they were off, after they slept, after a restart, and at the password. How long does it take, and is the first
      letter there?
- [ ] At the edge of their reach, and beside Wi-Fi at 2.4 GHz: does the pointer stutter?

## Sticks and card readers

- [ ] A new stick with FAT32: the notification, its files, its size in `disks`. One of 64 GB or more, which has exFAT: a notification says that it
      cannot be read, and nothing is written to it.
- [ ] Some hundred megabytes copied to it, *Safely remove*, pulled out: another computer reads all of it without a complaint. Note how long
      it took.
- [ ] **Pulled out in the middle of a copy**, several times, with a stick that may be lost: what is said, and is it in order afterwards?
- [ ] A card reader: plugged in empty, a card put in, taken out, changed for another one during a copy. Nothing on the second card is damaged.
      With several slots, is each card there under its own name?
- [ ] A switch against writing that is on: it opens as write-protected, and is a usual one again after the switch was moved.
- [ ] A disk that starts slowly, and one with sectors of 4096 bytes (`written in pieces of 4096 bytes` in the log).
- [ ] A stick that a camera or Windows has left damaged: *Check...* and *Repair...*.

## Network

- [ ] `Found network adapter at ...` with the right name, and the MAC address that other systems show. `Started network adapter`, and how it interrupts.
- [ ] `Network link is up` with the speed of the cable, and an address. The cable out and in: both are noticed.
- [ ] `curl https://example.com/`, and a file of some megabytes. `ipconfig /all` shows no dropped frames.
- [ ] A restart from Windows or Linux into DuffOS and back: the adapter works on both sides.
- [ ] At the shutdown, `Released the interrupts of ...`: the number of the adapter is more than 1.
- [ ] **A Realtek RTL8125**: its driver has the least behind it.
- [ ] A provider with IPv6: `ipconfig` has the network that other computers there have, `ping -6` from one of them gets an answer, and from outside
      none.
- [ ] The [firewall](../guide/firewall.md): with *Public* another computer gets no answer to a ping; with the switch *Home network* on, it does.

## Sound of the computer

- [ ] `/samples/beep.app 440 2000`, with and without headphones. Plugged in and pulled out during `/samples/beep.app 440 10000`: the sound moves, and
      the log has `Sound goes to ... now`.
- [ ] The test in *Settings*, *Sound*: left is left. Headphones and loudspeakers each keep their volume, and 5 % is little but not nothing.
- [ ] `/samples/beep.app long 440` for ten minutes, while you move windows and copy files. At the shutdown `ran dry 0 times`.
- [ ] Silent? Note all lines about sound and those with `Codec`. Only `No sound device found`: the computer has its sound on another bus, as many
      thin laptops do; then the list of PCI devices helps.

## Headsets and loudspeakers on USB

- [ ] Plugged in during a tone: it goes over within a second, and back when pulled out.
- [ ] Ten minutes of music. **A click every few seconds** means that the clock of the device is not followed; a wrong pitch, that its rate is wrong.
- [ ] Behind a hub, in a dock, in the socket of a screen. No emulator has that.
- [ ] One that is not used: its line `Detected USB device on port`, and what `lsusb -v` says under Linux.

## Cameras

- [ ] The log has `Found a camera on USB port ...`. *Camera* shows a picture within two seconds, and the light of the camera is on.
- [ ] The picture follows a hand at once. White, red and blue are right; if not, at which size?
- [ ] Every size with + and -: a picture, or the reason why not. What does the bar say for pictures a second?
- [ ] *Take a picture* of a written sheet: it can be read in the file.
- [ ] Pulled out and put back, in another port, in a hub: the picture comes back.
- [ ] **The light goes off** when the window is closed and when Camera is ended in the Task Manager.
- [ ] An hour of it: the memory in the Task Manager does not grow.

## Printers

- [ ] On the network: *Settings*, *Printers*, *Add a printer...*. Does it say what the printer is and can do? If it is refused, note the message.
- [ ] On a USB cable: it is in the list within seconds. The log says which languages it reads. One that is refused may still print by its
      address on the network.
- [ ] The test page: the frame is whole on all four sides.
- [ ] Three pages from Notepad on both sides: **is the back of the sheet the right way up?** That is what is most likely wrong.
- [ ] A PDF with pictures, two copies, in colour and in grey.
- [ ] No paper in the middle: the window says so, and printing goes on with no page missing or twice.
- [ ] Ten pages, *Cancel* at the second, then a test page: it is whole. **Rubbish on the paper is worth reporting above all.**
- [ ] The cable pulled out in the middle and put back, then *Try again*: all pages.
- [ ] It takes the document and prints nothing: the lines with `Print` from the log, and the model.
