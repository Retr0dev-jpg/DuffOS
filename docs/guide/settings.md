# Settings

**Settings**

![The Settings program with the sizes of the screen](../pictures/settings.png)

| Page | What it sets |
|------|--------------|
| Display | the size of the screen, in pixels: *Automatic*, or one of the sizes the firmware of the computer offers |
| Desktop | the icons on the desktop, on or off; the colour of the desktop: Mist, Sand, Sage, Lilac or Slate; **Put the standard icons back**, for those of the seven icons of a new desktop that are gone |
| Taskbar | one button for all windows of a program, or one for each window; the date beside the clock, or the time alone; whether windows that are dragged to an edge of the screen take a half or a quarter of it |
| Keyboard | the shortcuts beside the items of a menu (*Ctrl+V* beside *Paste*), shown or not: one switch for the menus of the system and of every program. The layouts, up to five: **Add...**, **Remove**, and **Up**, which takes one towards the top, where it is in use; and a field to try the keys in |
| Network | three groups, from the top down. *Connection*: the state with the speed of the cable, the adapter, its MAC address. *Address*: the switch "Address from a DHCP server"; the address, the mask, the gateway and the name server; the lease, with **Renew** beside it. With the switch off the four values become four fields in the same places and **Renew** becomes **Apply**. *This computer*: its name, and the time from the network, on or off. What the page did, or why it could not, is said beside the button of the address, or beside the heading *This computer*. In a window that is too low for the three groups the page scrolls, with the wheel, its bar and the Tab key |
| Apps | the programs that were installed; **Uninstall** takes one off the system, and says beforehand which others need it; **Put on the desktop** makes a shortcut to it |
| About | the version of DuffOS, the processor, how many processors there are and are in use, the memory, the disk, the screen, and how long the system has been running. Where a version of DuffOS came after another one, also the version before, and the last one that did not get to the desktop. How it stands with Secure Boot, and who has signed this kernel, if somebody has. On a computer with more than one processor, **Processors...** chooses how many of them DuffOS uses. On one with a partition for [swap](swap.md) the page says how much of it is free, and **Swap...** turns it off and on |
| Appearance | light or dark, and the colour that stands out: Blue, Teal, Green, Violet, Rose, Amber or Graphite |
| Language | the languages the system has texts in, and how each of them writes a date, a time and a number. The window speaks a new language at once, and asks in it whether to take the keyboard that goes with it |
| Notifications | *Do not disturb*: what is told goes only to the list above the clock |
| Date and time | the time from the network, on or off. With it off there are fields for the date and the time, and **Set** writes what they hold into the clock of the computer. The time zone is chosen by a place, from a list of 54 lines ("Rome, Paris, Berlin, Madrid"), and the page says when the clocks are changed there next; or it is *Automatic*, which is the one the clock of the computer stands in |
| Power | what the computer has of this: the battery, with how full it is, how long it lasts and how much it still holds of what it once did; the brightness of the screen; what the power button does, and closing the lid; whether the processor is to save power or to be fast, if it can be told; the per cent beside the sign of the battery; the temperature. A computer on a desk has the line for the button only |
| Sound | how loud it is and whether anything is heard; what the sound comes out of, *Automatic* or one of the outputs, with a word about those that nothing is plugged into; and **Test**, a tone at the left and one at the right |
| Printers | the printers there are, *Save as PDF* first: **Add a printer...** by its address, **Remove**, **Use as standard**, **Print a test page**; and the paper that is in them (see **Printing** above). Those on a USB cable come and go by themselves |
| System | whether disks that are plugged in are opened (see **Sticks and other disks** above); **Manage disks...** opens [Disks](sticks-and-disks.md#disks) |
| Start | what the system was started from, and what the next start does, just once: *As usual*, *Safe mode*, *Recovery*, *Show the choices*, *The version before*, *The settings of the computer*, *Check the disk*, as far as this computer can do them; and **Restart now** (see [The next start](starting.md#the-next-start)) |
| Mouse and touchpad | how far the pointer goes for the hand, for a mouse and for a touchpad; the buttons of the mouse swapped for the left hand; and where there is a touchpad, *Tap to click*, *Natural scrolling* and *Ignore while typing* (see **The touchpad** above) |
| Permissions | what the programs may do that are not of the system: for each program a switch for everything it asks for, and turned round (**Show the permissions**) for each permission the programs that ask for it. **Forget** takes back all that was said about one (see [Permissions of programs](permissions.md)) |
| Users | who uses this computer: makes the first user and others, changes name, picture, password and rights, removes them; when the screen locks by itself; **Lock now** and **Sign out** (see [Users](users.md)) |
| Encryption | whether the disk of the system is encrypted; if it is, **Change the password...** and **New recovery key...** (see [An encrypted disk](encrypted-disk.md)) |
| Bluetooth | on or off; the keyboards and mice that are paired, and what is near: **Pair**, **Connect**, **Disconnect**, **Remove**, **Look again** (see [Bluetooth](bluetooth.md)) |

Everything takes effect at once and is kept for the next start, in the
registry, with three exceptions. What is chosen on the page *Start* is for one
start and then gone. The number of processors, and whether there is swap, hold
from the next start on. The size of the screen depends on the display adapter.

**In a virtual machine** a size that is clicked on is there at once, and the system asks
"Keep this size?". With **Keep** it stays, and is there after a restart too. With **Go back**, Esc,
or no answer for 15 seconds the size from before is back, so a size that shows nothing on this monitor
repairs itself. Windows that fill the screen or a half of it do so in the new size as well; the
others are moved to where they can be taken hold of, and are in their old places if the old size
comes back. This works with the adapters of VMware (Workstation, Player, ESXi), of VirtualBox
(VMSVGA, VBoxSVGA, VBoxVGA), of QEMU (`VGA`, `bochs-display`, `vmware-svga`), of Bochs and of Xen; it was tried in QEMU
only so far. The screen does not follow the window of the virtual machine by itself.

**On a real computer**, and with any other adapter, only the firmware can set the size, while the computer starts: the page says
so, says what the size will be and offers **Restart now**. It is the same in safe mode. With *Automatic*, DuffOS
takes the size the screen names as its own, if the firmware passes that on and
it is not above 1920x1200; without that knowledge, the largest size offered up
to 1280x800. A size that was chosen and is not offered (the disk was moved to
another computer, say) is passed over with a line in the log, and the page says
so.

With the keyboard: Up and Down choose the page, Tab goes to what is on
it, Space or Enter flips a switch or takes a size, Left and Right change
the colour. In a field of the page *Network*, Enter puts what the fields
hold to use; what cannot be used is said in a line below the fields, and
nothing is changed then. On *Date and time* Up and Down count a field up and
down, and a date there is not is said and cannot be set. Where the window is
too low for all pages, their list scrolls.

In safe mode the title says so. The size of the screen, the colours and the
theme that are chosen then are kept, and show at the next start that is none
in safe mode; the page *Network* says that the network was not started.

On a computer with [users](users.md) the pages that are a matter of taste (*Desktop*,
*Taskbar*, *Keyboard*, *Appearance*, *Language*, *Notifications*, *Sound*, *Mouse
and touchpad*, and the per cent of the battery) change only what the one who is
signed in sees and hears. The others change the computer for everybody, and but for
the brightness of the screen the system asks for an administrator the first time
that somebody changes something on them; his yes holds until Settings is closed.
*Cancel* leaves everything as it was. A change to the users is asked about every
time if whoever is signed in is no administrator, and so is one to what opens the
disk. On *Bluetooth* looking for devices, connecting and disconnecting is for
whoever sits there. On *Permissions* each user switches for himself, and with the
box *For everybody on this computer* an administrator does it for all.

**Summer time** comes and goes by itself, with a place: at the second of the
change the clock goes on by an hour, or back. The list has no search, and whoever
does not find his town takes one that has the same time. A zone that was chosen
before DuffOS knew any of this, `+01:00` for example, is left exactly as it was,
the same all year, because it can be Rome and it can be Lagos; the page says so
("Always +01:00. For summer time choose a place."). *Automatic* goes by the clock
of the computer, in summer too. More of it is in [The network](network.md).
