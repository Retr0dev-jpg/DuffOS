# Camera

*Camera*, in the Menu, shows what a camera on the USB sees, and takes pictures. The
camera is on as long as the window is there, and closing the window switches it off.

**Which cameras.** Those that follow the rules for video on the USB ("UVC", versions
1.0 to 1.5), as nearly all do that need no program from their maker, those in most
notebooks among them. DuffOS reads the pictures of three kinds that such cameras
send: YUY2, NV12 and MJPEG. One that sends nothing but H.264 or H.265 it cannot
read, and says so. **It was only ever tried with a camera that the build tool
plays**: no picture of a real one has been seen yet (see [Real
hardware](real-hardware.md)).

| Key | What it does |
|-----|--------------|
| Space, Enter | takes a picture |
| M | shows it like in a mirror, or not |
| +, - | a larger picture, a smaller one, among the sizes that the camera has |
| C | the next camera, if there are several |
| F10, or the right mouse button | the menu, with the cameras, the sizes and the mirror |

A picture is a PNG file in the folder Pictures, with the date and the time in its
name (`Camera 2026-12-22 14.03.11.png`). The window shows everything like in a
mirror, because that is how most people know themselves; the file never is like
that, so a sheet of paper that is held up can be read in it. Below the picture are
the name of the camera, the size, and how many pictures it sends in a second. When
there is no picture the window says why: none is connected, it was pulled out,
another program has it, what it sends arrives damaged, it sends nothing.

**Who sees the user.** As long as any program has a camera there is **a red sign in
the taskbar**, left of all the others, and the pointer resting on it or a click says
which program that is. The system puts it there and asks no program about it. No
window lies over the taskbar, menus open above it while the sign is there, and where
one reaches it all the same the sign is painted once more on top. A program goes on
while the screen is locked: then the sign and the names are at the upper right, and so they are where a
window of the system has the whole screen, which only Pictures does so far. The
log has a line whenever a program opens a camera and when it lets go of it, and
nothing about the pictures. A camera is switched off when its program ends, however
that happens.

**Which program may have one.** Camera is one of the system and is held to cameras
and the folder Pictures. Any other program has to name the word `camera` in its
file, and the system asks the user before it gets one (see [Permissions of
programs](permissions.md)). What was allowed can be taken back in
Settings, and the program gets no picture from then on; its camera is switched off
as soon as it asks for the next one.

What it does not do: film, record what is said, change how bright or how sharp the
picture is (the camera decides that by itself), or share one camera between two
programs. In [safe mode](safe-mode-and-recovery.md) there is none.
