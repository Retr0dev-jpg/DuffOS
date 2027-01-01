# Bluetooth

Keyboards and mice without a cable work on a computer that has an adapter for
Bluetooth, inside it or as a stick. The page *Bluetooth* of Settings has a switch and
one list: the devices that are paired, and behind them those that are near. It looks
for a minute after it was opened, and again with **Look again**. A device that is new
has to be told to show itself; most have a button for that, which is held down until a
light blinks.

**No real adapter, no real keyboard and no real mouse was ever connected to this.** It
was written down and compared with the published specifications, and runs with an
adapter and devices that the build tool plays (see [Real hardware](real-hardware.md)).

| To | Do this |
|---|---|
| pair a keyboard | **Pair**: the page shows six digits, which are typed on the keyboard itself, and then Enter. One with a display shows a number too, and the page asks whether it is the same |
| pair a mouse | **Pair**. Nothing is asked |
| use a device again | press a key or move it: it comes back by itself. **Connect** calls it, **Disconnect** ends that |
| forget one | **Remove**: the computer does not know it any more, and the key is gone from the disk |
| switch all of it off | the switch at the top. If something is connected it asks first, for that may be all there is to type and point with |

* **Which adapters.** Those that say on the USB that they are one, by their class
  (E0, 01, 01), and need nothing from their maker. **Many need a file of their maker,
  those inside most notebooks among them, and DuffOS has none**: the page and the log
  say so, with the name of the maker where it is known. One that only knows Bluetooth
  Low Energy is refused as well. Of several, the first that works is used.
* **Which devices.** Keyboards, mice and what is both, of the classic kind of
  Bluetooth. Whatever only speaks Low Energy, as many small mice of today do, is in the
  list with these words and cannot be paired. Headphones, telephones, files and all
  the rest cannot be used.
* **A device is paired with the computer, not with a user.** A keyboard has to work for
  the name and the password, so it does on the panel for signing in and on the lock.
  Where there are [users](users.md), an administrator is asked before a device is paired
  or removed and before Bluetooth is switched on or off. It is also paired with *this*
  adapter: with another one it has to be paired again.
* **Where it does not work**: before DuffOS runs, so not in the setup of the computer
  and not in the list that F8 brings; and in [safe mode](safe-mode-and-recovery.md). **Keep a keyboard
  with a cable for that.**
* **No program gets at it.** What a program sees is a key and a pointer, as from any
  other keyboard. Only the programs of the system may ask which devices are near, and
  of those Settings does: that says something about who is, and many names have the name
  of their owner in them.

**Who can listen, and who can type.** All that is typed goes through the air, so this
is what the system insists on: a device gets in only if it was paired, if it has shown
on this very connection that it has the key, if the connection is encrypted, and if
the key has at least 7 bytes that nobody can guess. Until then nothing of it is read.
Something that calls itself like a paired device and has not its key is turned away,
with a warning in the log, and is never paired anew by itself. If the encryption ends
in the middle, what is typed from then on goes nowhere, and after ten seconds the
connection ends.

* **A keyboard that can neither show a number nor take one** proves nothing: nobody
  can tell whether it is yours or that of somebody nearby who pretends to be it, and who
  could then type on this computer. Settings asks whether you want it all the same, and
  Enter alone says no. What counts there is what a device can do, not what it calls
  itself. A mouse is paired without a question, and only what a mouse can do is read
  of it.
* **Keyboards from before 2007** (before Bluetooth 2.1) hang on six digits: whoever
  listens while such a one is paired can work its key out afterwards.
* Whoever stands nearby can disturb a pairing as often as he likes, and can pretend to
  be the computer to a keyboard that takes any. A keyboard that shows that it waits for
  a number is the better one.
* The keys are on the disk of the computer as they are, in a file that no program may
  read (see [The registry](registry.md#the-registry)). Whoever has the disk in his hands has them,
  unless it is [encrypted](encrypted-disk.md).

The log names each device that was paired, connected, turned away or removed, and has
no key and nothing of what was typed. What does not work yet: the battery of a device
is not shown, a touchpad by Bluetooth is a mouse, and a device with a fixed code other
than `0000` cannot be paired.
