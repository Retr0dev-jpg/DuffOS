# The desktop, its windows and the taskbar

**Code:** `kernel/src/gui/`, `crates/desk/src/notices.rs`, `crates/kcore/src/places.rs`, `crates/registry/src/programs.rs`

After the start you see a plain background, a few [icons](icons-and-recycle-bin.md) at its right edge and the taskbar along
the bottom. No program is open yet; the **Menu** and the icons open them.

![The desktop as the system starts: seven icons and no window](../pictures/desktop-start.png)

On a computer that has [users](users.md) you sign in first, and after an installation a guide asks a few questions
([Installing DuffOS](installing.md)). If the desktop does not come or cannot be read, see
[Safe mode and recovery](safe-mode-and-recovery.md).

## Opening programs

Open the Menu with its button at the left end of the taskbar, with the Windows key pressed and let go alone, or with
Ctrl+Esc. It has the programs you work with, those you installed, the tools of the system, and *Restart* and *Shut
down*. With users it also has *Lock* and *Sign out*. If not all programs fit, scroll with the wheel
or the keys.

Archive, Pictures and the PDF Viewer are not in the Menu: open a file of their kind.

Twelve programs with a window can be open at once. Player, Camera and everything in the Menu from *Settings* on open only
once: opening one again brings its window to the front. The others can be open several times. What each program does is in
[Small programs](small-programs.md); how to install more is in [Programs](programs.md).

## Windows

![The desktop of DuffOS with a Command Prompt, a File Explorer and a Calculator](../pictures/desktop.png)

| To | Do this |
|----|---------|
| bring a window to the front | click it or its button on the taskbar |
| change between windows | Alt+Tab; with Alt held, each further Tab goes one window further back, and with Shift the other way |
| move it | drag the title bar |
| change its size | drag an edge or a corner |
| give it half of the screen | drag it by the title bar until the pointer is at the left or right edge, and let go when the outline shows; or Windows key+Left or Right |
| give it a quarter | the same near a corner; or, from a half, Windows key+Up or Down |
| fill the screen, and go back | double-click the title bar, use the middle one of its three buttons, or drag it to the top; or Windows key+Up |
| give it back its own size | drag it away by the title bar; or Windows key+Down, from a half by way of the lower quarter |
| put it away without closing it | the left one of the three buttons, or click its taskbar button while it is in front; or Windows key+Down when it has its own size |
| close it | the right one of the three buttons, or Alt+F4 |
| see the desktop | Ctrl+Alt+D, Windows key+D, or *Show the desktop* in the menu of the taskbar; the same again brings the windows back |

A window with work that is not saved asks first: *Save*, *Don't save* or *Cancel*.

If you do not want windows to take places at the edges, switch off *Windows snap to the edges of the screen* in
*Settings*, *Taskbar*. The keys still do it.

## The taskbar

Each open program has a button. If it stands for one window, a click brings that window to the front or puts it away. If
it stands for several, it shows their number, and a click or a rest of the pointer opens a panel with a small picture of
each window.

![Three File Explorer windows behind one button of the taskbar](../pictures/taskbar-preview.png)

Click a picture to go to that window, or the cross beside its title to close it. After a click on the button the
arrow keys, Enter, Delete and Escape work too. *Settings*, *Taskbar*, can give every window a button of its own.

At the right end are the signs. Rest the pointer on one to read what it means. From right to left:

| Sign | When it is there | A click |
|------|------------------|---------|
| the clock, with the date | always | opens the list of notifications |
| *Safe mode* | in a start in [safe mode](safe-mode-and-recovery.md) | |
| the network: connected, cable out, no address, no adapter, or blocked by the firewall | always | opens the page *Network* of Settings, or *Firewall* if that blocks everything |
| a loudspeaker; a cross means silent | if DuffOS can play sound on this computer | opens the volume |
| a battery, with a bolt while plugged in; at 10 % and below in the colour of danger | if there is a battery | opens the page *Power* |
| a bell | if notifications left the screen and you have not looked at the list | opens the list |
| the keyboard layout, such as US or IT | if you chose more than one | changes to the next one |
| a red camera | as long as any program uses a camera | says which program |

No program can cover the red camera or take it away; see [Camera](camera.md).

## Volume

Click the loudspeaker for the panel. Escape or a click elsewhere closes it.

| To | Do this |
|----|---------|
| change the volume | the slider, the wheel, or Left and Right (5 %); Page Up and Page Down go 20 %, Home and End to the ends |
| silence everything, and undo that | the small loudspeaker beside the slider, or `M` |
| choose the output | the lines below the slider, if there is more than one output |
| see more | *Sound settings...* |

The wheel also works over the sign itself, and the volume keys of a keyboard work in every program. Louder ends the silence,
softer does not. Headphones have a volume of their own. What you plug in is used by itself until you choose another output. All
of this is kept.

The keys for play, pause, next, previous and stop go to the program that played something last, whichever window is in
front. More is in [Sound](sound.md).

## Notifications

A notification comes up at the lower right: a timer that is over, a disk that is nearly full. Up to three show
at a time. Each goes after eight seconds, but not while the pointer is on one; one about something that is wrong stays
until you answer it.

| To | Do this |
|----|---------|
| go to what it is about | click it; if the program has ended, it is started again |
| put it away | the cross that shows under the pointer |
| see the last ones | click the clock, or Windows key+N; Delete removes one, *Clear* all of them |
| have quiet | *Do not disturb*, at the foot of the list; the bell and the list still tell what there was |

The list holds the last 50 and is empty after a restart. *Do not disturb* is kept (`system/notifications/show = no` in the
[registry](registry.md)). A program can send five notifications within ten seconds; more are refused.
