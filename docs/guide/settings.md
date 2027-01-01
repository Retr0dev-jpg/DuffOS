# Settings

**Code:** `DuffOS-Apps/settings/`, `crates/registry/src/system/`, `kernel/src/settings.rs`, `kernel/src/drivers/screen/`, `kernel/src/gui/desktop/resolution.rs`

Settings is the program in which you change how DuffOS looks and works. Open it from the Menu, from its icon, or with a click
on a sign in the taskbar. What you change takes effect at once and is kept.

![The Settings program with the sizes of the screen](../pictures/settings.png)

## The pages

| Page | What you can change or see |
|------|--------------|
| Display | the size of the screen; see [below](#the-size-of-the-screen) |
| Desktop | show the icons; the colour: Mist, Sand, Sage, Lilac or Slate; **Put the standard icons back** |
| Taskbar | one button for all windows of a program or one each; the date beside the clock; whether windows snap to the edges of the screen |
| Keyboard | shortcuts shown in menus; up to five [layouts](input.md#keyboard-layouts), with a field to try them |
| Network | the adapter and its state; the address, from a DHCP server or by hand; the name of the computer; time from the network. See [The network](network.md) |
| Firewall | which programs may go where, who may come in, and what was kept out. See [Firewall](firewall.md) |
| Apps | the programs you installed: **Uninstall**, **Put on the desktop** |
| About | the version of DuffOS, the processor, memory, disk, screen and Secure Boot; **Processors...** sets how many are used; **Swap...** turns [swap](swap.md) on or off; **Licences...** |
| Appearance | light or dark; the accent colour: Blue, Teal, Green, Violet, Rose, Amber or Graphite |
| Language | the language, and with it how dates, times and numbers are written |
| Notifications | *Do not disturb* |
| Date and time | time from the network, or date and time by hand; the time zone |
| Power | battery, brightness, power button, lid, processor and temperature, as far as the computer has them. See [Power](power.md) |
| Sound | volume, output, and **Test**. See [Sound](sound.md) |
| Printers | **Add a printer...**, **Remove**, **Use as standard**, **Print a test page**, and the paper. See [Printing](printing.md) |
| System | whether disks are opened when you plug them in; **Manage disks...**. See [Sticks and disks](sticks-and-disks.md) |
| Start | what the next start does, once: *Safe mode* or *Recovery*, for example; **Restart now**. See [Starting](starting.md) |
| Mouse and touchpad | the speed of each; left-handed; and with a [touchpad](input.md#the-touchpad), *Tap to click*, *Natural scrolling* and *Ignore while typing* |
| Permissions | what installed programs may do. See [Permissions](permissions.md) |
| Users | who uses this computer; when the screen locks; **Lock now**, **Sign out**. See [Users](users.md) |
| Encryption | whether the disk is encrypted; its password and recovery key. See [An encrypted disk](encrypted-disk.md) |
| Bluetooth | on or off; pair and connect keyboards and mice. See [Bluetooth](bluetooth.md) |

With the keyboard, Up and Down choose the page, Tab goes to what is on it, and Space or Enter presses it.

The number of processors and swap wait for the next start, and on a real computer so does the size of the screen. What you choose on
the page *Start* holds for one start only.

## The size of the screen

**In a virtual machine** the new size is there at once, and DuffOS asks "Keep this size?". If you do not choose **Keep** within 15
seconds, the old size comes back, so a size that shows nothing repairs itself. This works with the display adapters of VMware,
VirtualBox, QEMU, Bochs and Xen; **it was tried only in QEMU**. The screen does not follow the size of the virtual machine's
window.

**On a real computer**, and in safe mode, only the firmware can set the size, and only during a start. The page lists the sizes
that the firmware offers and has **Restart now**.

*Automatic* then takes the size the screen names as its own, up to 1920x1200. If the firmware does not pass that on, it takes the
largest size offered up to 1280x800. If a size you chose is no longer offered, DuffOS passes over it, says so on the page and
writes a line to the log.

## Date, time and summer time

Choose the time zone by a place, such as "Rome, Paris, Berlin, Madrid". If your town is not among the 54 lines, take one with the
same time. Summer time then comes and goes by itself, and the page says when.

*Automatic* uses the clock of the computer as it is. A fixed zone such as `+01:00`, set in the registry, has no summer time.

To set the clock by hand, switch off the time from the network, fill in the fields and press **Set**.

## What stays English

Most samples, the texts in `/docs`, the log, the report of a failure, the names of commands and the keys of the registry are English in
every language. So are the names of the standard folders on the disk: *Documenti* in the File Explorer leads to `Documents`. A text
without a translation is shown in English.

## With several users

On a computer with [users](users.md) these are your own: *Desktop*, *Taskbar*, *Keyboard*, *Appearance*, *Language*,
*Notifications*, *Sound*, *Mouse and touchpad*, and the per cent beside the battery.

Most of the rest holds for everybody. The first time you change such a setting, DuffOS asks for an administrator, and the
permission lasts until you close Settings. It asks every time for a change to the users, if you are no administrator, and for
what opens the disk. It does not ask for the brightness, or for finding and connecting Bluetooth devices.

On *Permissions* and *Firewall* you decide for yourself. With the box *For everybody on this computer*, an administrator decides
for all. How the firewall works as a whole, and whether the network is one at home, always holds for everybody.

## In safe mode

The title of the window says *Safe mode*. Screen size, colours and theme that you choose are kept but show only after the next
normal start. The network was not started.

## In the registry

The settings are values in the branch `system` of the [registry](registry.md), and each user's own are at the same names in the
branch `user`. A value that makes no sense is ignored, and the default is used.
