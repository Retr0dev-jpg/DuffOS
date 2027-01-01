# Known limitations

**Code:** `kernel/src/drivers/`, `kernel/src/task/mod.rs`, `kernel/src/user/mod.rs`, `kernel/src/net/`, `crates/abi/src/`, `crates/registry/src/lib.rs`, `DuffOS-Apps/`

What DuffOS 0.7.0 cannot do, by subject, with one line for each limit. What it can do is in
[What there is in DuffOS](features.md), and what is planned in the [roadmap](../roadmap.md).

**DuffOS was never run on a real computer.** In VMware only the versions up to 0.6.0 were tried. See
[Real hardware](real-hardware.md) and [Untested hardware](../testing/untested-hardware.md).

## The computer

What a computer needs is in [Real hardware](real-hardware.md#what-a-computer-needs).

* **Firmware:** UEFI only. With Secure Boot on, you have to [sign DuffOS yourself](../SECURE-BOOT.md). Only the kernel and the
  boot manager are checked, and nothing that is read after them.
* **Processors:** 64 at most. All interrupts of devices go to the first one. Fast and slow cores are treated alike.
* **Memory:** 128 MiB or more, and 192 MiB for the live system. In QEMU, one measurement shortly before 0.7.0 had the
  icons from 68 MiB on and two programs at work from 76 MiB on.
* **No sleep:** DuffOS cannot put the computer to sleep or switch only the screen off.
* **Speed of the processor:** you can set it only on processors of Intel since about 2015.
* **Brightness:** only where the firmware offers it. See [Power](power.md).
* **Power button:** not listened to on computers without the usual registers for it, as some tablets are ("hardware-reduced").
* **Programs in the firmware** run with few checks: they are kept from the memory of the kernel and from the disks, but not from
  the rest of the board. An event that comes too often is ignored until the next start; on a laptop that can cost the lid.
* **After a panic** you have to switch the computer off by hand, unless a new version was being tried.

## Devices

* **Screen:** one. There is no acceleration and no scaling, so text is small on a very fine screen. The registry key
  `system/display/scale` has no effect. While something moves, the picture can be torn for a moment.
* **Size of the screen:** from 640x480 up. On a real computer a new size needs a restart; see
  [Settings](settings.md#the-size-of-the-screen).
* **USB controllers:** xHCI only, eight at most; not UHCI, OHCI or EHCI. Up to five hubs in a row.
* **USB devices:** keyboards, mice, tablets, touch screens, touchpads, disks, sound, printers, cameras and Bluetooth adapters. Any
  other device needs a program of its own.
* **Keyboards:** [seven layouts](input.md#keyboard-layouts), one at a time for all keyboards. You cannot type a character by its
  number. Keys for a browser or the calculator do nothing.
* **Mouse:** a wheel that tilts has no use, and the middle button hardly any.
* **Touch screens:** one finger, no gestures.
* **Touchpads:** only precision touchpads are more than a mouse. No scrolling to the side, no zoom, no gestures with three fingers
  but the tap. One on I2C can react a little late to the first touch, and if you take it off and put it back it needs a restart.
* **Bluetooth:** keyboards and mice of the classic kind only. No Low Energy, sound, files or telephones, and no adapter that needs
  a file of its maker, as most in notebooks do. One adapter, seven connections, 32 paired devices. See [Bluetooth](bluetooth.md).
* **Sound:** Intel HD Audio and USB audio 1.0 and 2.0. Two channels at 48,000 frames a second, one output at a time. No recording,
  nothing over HDMI, DisplayPort or a digital output. See [Sound](sound.md).
* **Cameras:** USB cameras that follow UVC and send YUY2, NV12 or MJPEG. Pictures only, no films, and one program at a time. See
  [Camera](camera.md).
* **Printers:** found by themselves on a USB cable only, not on the network. Many cheap ones understand only a language of their
  maker and are refused. See [Printing](printing.md).

## Disks and files

* **Disks:** SATA in AHCI mode, NVMe and USB. No IDE, no SCSI, no RAID mode. Each works on one request at a time (SATA: one for
  each port).
* **Disks that come and go:** only on USB. SATA and NVMe disks are looked for once, at the start, and a SATA disk that is slow to
  spin up can be missed.
* **USB disks:** only the first unit of a device, and only the bulk-only transport, not UAS.
* **Pulling out the disk DuffOS runs from** ends all work with it until you restart, even if you put it back.
* **File systems:** DuffFS and FAT32. NTFS, exFAT, FAT12, FAT16 and the file systems of Linux cannot be read, nor what BitLocker or
  LUKS has encrypted.
* **DuffFS** can be read by no other system. The number of its files is limited, and nothing shows how many are left. See
  [DuffFS](file-system.md).
* **FAT32** has no owners and rights, and a file there can have 4 GB at most.
* **Partitions** keep their size: nothing makes one larger or smaller. A disk with an old table (MBR) can only be begun anew as a
  whole, and partitions inside an extended one are not seen.
* **Nothing says how healthy a disk is**, and bad places on it are not marked.
* **Damage in the contents of a file** is not noticed by either file system.
* **A power cut** can cost the changes of the last seconds; see
  [What a power cut costs](../internals/storage.md#what-a-power-cut-costs).
* **A repair at the start** does not show how far it is, and on a large disk with FAT32 it can take long. The disk of the system is
  checked only at a start.
* **If the disk cannot be opened at all**, no program of DuffOS saves files from it. You can make an image of it with
  [Disks](sticks-and-disks.md).
* **Names:** the system shows the Latin letters of Europe; other characters appear as `?`.

## Installing, starting and updating

* **Installing** moves and shrinks no partition: you need 512 MB of free room. More reasons for a refusal are in
  [Installing DuffOS](installing.md#when-it-is-refused).
* **Decided once:** FAT32 or DuffFS, encryption, and the partition for swap. To change one of them, install anew.
* **The live system** forgets everything at a restart. Some 10 MiB are free for your files, less on a small computer.
* **Updates:** no web address is built in, so a new version comes as a file. An image or a stick cannot be updated, only written
  anew.
* **Going back:** to the one version before, and never to one before 0.7.0 if the disk has DuffFS or is encrypted. The registry stays as
  the newer version left it.
* **The boot manager**, with the list of other systems and the version before, is only on a disk that DuffOS was installed on. An
  image or a stick has a shorter list, which the kernel itself shows.
* **Recovery** is a program of the system: if no version starts, you need the medium. It cannot bring back a password. See
  [When Recovery cannot help](safe-mode-and-recovery.md#when-recovery-cannot-help).

## Safety and users

* **A program that you do not trust does not belong on this system.** Protection against attacks by way of what the processor
  guesses is not complete, and was tried on emulated processors only. See
  [Processors that guess](../internals/user-space.md#processors-that-guess).
* **Permissions are coarse:** `files` means all your files, and only the [firewall](firewall.md) asks which servers `network` may
  reach. It sees where a program goes, not what it sends. Programs of the system may do what you may.
* **Signed packages:** a stolen key of a maker cannot be called back. Your computer trusts it until you delete its file in
  `/System/Keys`.
* **Users:** 16 at most, no groups, and one signed in at a time. Without encryption they hide nothing from somebody who has the
  disk.
* **A forgotten password** of the only administrator cannot be replaced, and nothing repairs a damaged list of users.
* **The yes of an administrator** holds until the program ends. See [Users](users.md#when-an-administrator-is-asked).
* **An encrypted disk** has one password and one recovery key. It is open while the computer runs, also behind the lock, and
  *Install DuffOS* cannot repair it. See [An encrypted disk](encrypted-disk.md#what-it-protects-and-what-it-does-not).
* **Cryptography:** most of it was never audited by anybody from outside.
* **Random numbers:** a computer without a generator in its processor or firmware can need a moment after the first start until it
  has some.

## Network

* **Adapters:** cable only, with an adapter of Intel or Realtek from the table in [The network](network.md), and one adapter at a
  time. No Wi-Fi, no USB adapters, no `vmxnet3`, no virtio.
* **Not there:** a browser, shared folders, a proxy, routes beside the gateway.
* **IPv4:** one address. **IPv6:** only addresses that a router announces, none by DHCPv6 or by hand.
* **Names:** asked anew each time, from two name servers at most.
* **Speed:** an adapter for 2.5 Gb/s stays far below what its cable could do.
* **HTTPS:** TLS 1.2 and 1.3. A certificate that was taken back is not noticed, and those with Ed25519 or P-521 are refused. The
  clock has to be right to the day. Each connection begins from nothing.

## Language and time

* **Languages:** English and Italian. The log, the files in `/docs` and the names of the commands are English.
* **Writing:** Latin letters only, in one font and one size.
* **Time zones:** 54 lines of places. When a country changes its summer time, you need a newer DuffOS. *Automatic* and a zone such
  as `+01:00` know no summer time.
* **A virtual machine without a network** can be an hour off after a change of summer time if a place is set. Choose *Automatic*
  there.

## Desktop

* **Windows:** 12 programs with a window at once. Windows take halves and quarters of the screen and no other part, and two beside
  each other do not change their size together.
* **Look:** light or dark, seven accents, five colours of the background. No wallpaper.
* **Icons** stand in the cells of a grid only.
* **The signs in the taskbar** cannot be reached with the keyboard.
* **Notifications:** text with one click, no buttons and no sound. The list is empty after a restart. *Do not disturb* is for all
  programs or none.
* **Clipboard:** one thing at a time, text of up to 1 MiB or names of files, and empty after a restart.
* **Dragging:** files and folders, with the left button. No text, nothing out of the Recycle Bin, and no folder opens under
  a pointer that rests on it. See [Dragging files](input.md#dragging-files).
* **Recycle Bin:** not for other disks, `rm`, `/System` or `/Apps`. It is never emptied by itself and has no limit, so it can fill
  the disk.

## The programs

* **File Explorer:** the search looks at the names in the folder that is shown, not in those below it. There are no small pictures
  of the files. During a long copy its window does nothing else; open a second one.
* **Notepad:** plain text in UTF-8, up to 1 MB. Long lines are not wrapped, and you cannot choose a font.
* **Pictures:** BMP, PNG, JPEG and GIF, which it only shows. A picture needs four bytes of memory for each pixel: with 1 GB in the computer,
  about 60 million pixels. *Copy* copies the file, not the picture.
* **PDF Viewer:** only shows: no forms, notes, signatures or films. A page is drawn with 4096 pixels on a side at most, so a large
  plan is not sharp at 400 %. A search stops at 10,000 places.
* **Player:** WAV, FLAC, MP3 and Ogg Vorbis. No AAC, WMA or Opus, no saved lists, no equalizer.
* **Calculator:** results of 34 digits at most, no units and no currencies.
* **Archive:** ZIP, tar and gzip; nothing with a password. ZIP only if stored or packed with Deflate. You type the folder to unpack
  to.
* **Printing:** only from Notepad, Pictures and the PDF Viewer, on four sizes of paper. There is no list of what waits: if you
  switch the computer off, what was not sent is lost. In *Save as PDF* each page is a picture, so you cannot search it.
* **Backup:** to a disk, not to another computer. It does not encrypt by itself, does not bring back the dates of files, and the first
  backup of thousands of small files is slow. See [Backup](backup.md).
* **Task Manager:** shows no single threads, and no memory that the kernel keeps for a program, such as the pixels of its window.
  *Low priority* is forgotten when the program ends.
* **Command Prompt:** no Ctrl+Z, no `local`, no `getopts`, no lists as variables. Only programs run in the background, eight at once
  from one prompt. A typed line has 512 characters at most, a script 1 MiB, and what one command of the prompt writes for the
  next 16 MiB. `cp` gives the copy the time of now.

## For programmers

| What | At most |
|---|---|
| Programs at once | 16, of which 12 with a window |
| Further windows | 7 beside the first in one program, 24 in all |
| Threads | 32 in one program, 104 in all |
| Memory of one program | a quarter of the memory and the swap together; not more than 1 GiB without swap, 4 GiB with it |
| Open files of one program | 64 |
| Network sockets | 8 in one program, 24 in all |
| A datagram | 1472 bytes, or 1232 over IPv6 |
| A branch of the registry | 512 values and 256 KiB |
| A text in the registry | 2048 bytes |
| Files in a package | 256 |

* **Out of memory:** if the system gets short of memory it ends a program without asking it, and what is not saved is lost. See
  [Task Manager](task-manager.md#when-memory-runs-out). In rare cases the kernel itself still panics.
* **A busy program in front** that never rests leaves the others 10 of every 500 milliseconds on a computer with one processor.
* **Threads:** no `thread_local`, and none can be ended from outside. A low thread that holds a lock of `sync` keeps a high one
  waiting.
* **No shared libraries** but the one for encryption. Each program brings its own copy of the SDK, so the smallest with a window
  has a few hundred KiB. A package is not compressed and cannot bring a library.
* **The registry** holds text, numbers, yes or no, and lists, and nothing else.
* **A listening socket** takes one connection; for the next one the program listens again.
* **HTTPS in the first thread:** the window stands still for about a tenth of a second when a connection begins. Use a second
  thread.
* **The promise** covers programs that are built, not the source: [the functions of the SDK may change](../internals/user-space.md#the-promise).
* **Two repositories:** a change that needs both the system and its programs goes to both, the programs first. See
  [What the CI does](../building/ci.md).
