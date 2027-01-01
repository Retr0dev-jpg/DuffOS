# Camera

**Code:** `DuffOS-Apps/camera/`, `crates/uvc/`, `kernel/src/drivers/usb/`

*Camera*, in the Menu, shows what a camera on the USB sees, and takes pictures. The camera is on as long as the window is open;
closing the window switches it off. **No picture of a real camera has been seen yet**, only of one that the build tool plays.

## Taking a picture

| Key | What it does |
|-----|--------------|
| Space, Enter | takes a picture |
| M | shows the picture like in a mirror, or not |
| +, - | a larger picture, a smaller one, among the sizes that the camera has |
| C | the next camera, if there are several |
| F10, or the right mouse button | the menu with the cameras, the sizes and the mirror |

A picture is a PNG file in the folder Pictures, with the date and the time as its name (`Camera 2026-12-22 14.03.11.png`). The file is
never mirrored, so you can read a sheet of paper that you hold up.

If there is no picture, the window says why: no camera is connected, it was pulled out, another program has it, what it sends arrives
damaged, or it sends nothing. Try another cable, or a socket of the computer instead of one of a hub.

## Which cameras work

Cameras on the USB that follow the rules for video there ("UVC", versions 1.0 to 1.5). Nearly all do that need no program from their
maker, also most of those built into notebooks. They have to send YUY2, NV12 or MJPEG; one that sends only H.264 or H.265 cannot be
read, and the window says so.

## Who sees you

**As long as any program uses a camera there is a red sign in the taskbar.** Rest the pointer on it or click it to see which program it
is. The system shows it, and no program can cover it. While the screen is locked, or a picture fills it, the sign is at the upper right.
[The log](log.md) has a line when a program opens a camera and when it lets go of it, and nothing about the pictures.

A program that did not come with DuffOS needs the permission `camera`, and the system asks you before it gets one (see
[Permissions of programs](permissions.md)). If you take the permission back in Settings, the program gets no more pictures. When a
program ends, its camera is switched off.

## What it does not do

* It makes no films and records no sound.
* It does not change brightness or sharpness: the camera decides that.
* Only one program at a time can have a camera.
* In [safe mode](safe-mode-and-recovery.md) there is no camera.
