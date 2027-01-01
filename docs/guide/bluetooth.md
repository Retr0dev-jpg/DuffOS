# Bluetooth

**Code:** `kernel/src/bluetooth.rs`, `crates/bluetooth/`, `DuffOS-Apps/settings/src/pages/bluetooth.rs`

Keyboards and mice without a cable work with an adapter for Bluetooth, inside the computer or as a stick. **No real adapter, keyboard or
mouse was ever connected to this**, only some that the build tool plays.

**Keep a keyboard with a cable.** Bluetooth does not work before DuffOS runs: not in the setup of the computer, not in the list that F8
brings, not for the password of an [encrypted disk](encrypted-disk.md), and not in [safe mode](safe-mode-and-recovery.md).

## Pairing a device

1. Open the page *Bluetooth* of Settings. It looks for devices for a minute; **Look again** repeats that.
2. Tell the device to show itself. Most have a button that you hold down until a light blinks.
3. Choose the device and press **Pair**. A mouse is paired without a question. For a keyboard the page shows six digits: type them on
   that keyboard, then Enter. If the keyboard has a display, compare the two numbers.

| To | Do this |
|---|---|
| use a paired device again | press a key or move it. **Connect** calls it, **Disconnect** ends that |
| forget one | **Remove** |
| switch all of it off | the switch at the top. It asks first if something is connected |

A device is paired with the computer, not with a user, so it also works for signing in and on the lock. With [users](users.md) an
administrator is asked before a device is paired or removed and before Bluetooth is switched on or off. With another adapter you have to
pair again. Up to 32 devices can be paired, and seven connected at once.

## Which adapters and devices work

* **Many adapters need a file of their maker, most of those inside notebooks among them, and DuffOS has none.** The page and the log say
  so. Of several adapters the first that works is used.
* **Keyboards and mice of the classic kind of Bluetooth** work. Devices that speak only Low Energy, as many small mice do, are in the list
  with these words and cannot be paired. Headphones, telephones and files do not work.
* A touchpad works as a mouse. The battery of a device is not shown. A device with a fixed code other than `0000` cannot be paired.

## How safe it is

What you type goes through the air. DuffOS reads a device only if it was paired, has shown that it has the key, and the connection is
encrypted with a key of at least 7 bytes. Something that only pretends to be your device is turned away, with a warning in
[the log](log.md). Programs see only keys and a pointer, and cannot ask which devices are near.

* **A keyboard that can neither show a number nor take one proves nothing**: it could be that of somebody nearby, who could then type on
  your computer. Settings asks whether you want it all the same. Say no if in doubt.
* **Keyboards from before Bluetooth 2.1 (2007)** depend on the six digits alone: whoever listens while you pair one can work out its key.
* **The keys are on the disk as they are**, in a file that no program may read. Whoever has the disk has them, unless it is
  [encrypted](encrypted-disk.md).
