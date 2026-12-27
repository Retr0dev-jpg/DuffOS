DuffOS
======

DuffOS is a minimal x86_64 operating system written in Rust.
It boots, shows its boot log, and starts a desktop with thirteen programs:

  Notepad          write and change text files
  File Explorer    look at folders and files, and tidy them
  Command Prompt   a small shell (type "help" for the list of commands)
  Calculator       for everyday, for science and for programmers
  Player           plays music, one file of a folder after the other
  Camera           shows what a camera sees, and takes pictures
  Settings         the screen, the desktop, the taskbar, the network
  Task Manager     what is running, and a way to end it
  Registry Editor  every setting as the registry keeps it, to change
  Disks            what is on the disks, and how they are divided
  Backup           keeps copies of your files on another disk
  Install DuffOS   puts DuffOS on a disk of this computer
  Programs and Updates
                   installs programs from the network, takes a new
                   version of DuffOS, and goes back

The desktop comes up with no window open. "Menu" at the left end of the
taskbar opens the programs, and a double click on an icon of the desktop
opens what the icon stands for. The first four programs get a window of
their own every time, as often as you like. The same list restarts the
computer and shuts it down.

More programs can be installed. A program comes as a package, a file
whose name ends with ".duff": open it, and the Installer does the rest.
The program is in the Menu then, and has an icon on the desktop. Two
packages of a clock are in the folder "samples".

An archive, as a file whose name ends with ".zip", is unpacked with the
right mouse button in the File Explorer, which also makes one of what is
selected there. A double click shows what is in it.

A double click on a picture (".jpg", ".png", ".gif", ".bmp") shows it, and
the arrow keys go to the others in its folder. One on a PDF document (".pdf")
opens it in the PDF Viewer. One on music (".mp3", ".flac", ".ogg", ".wav")
plays it, and then the rest of its folder.

With a network cable in an adapter that DuffOS knows, the computer
gets an address by itself. The sign beside the clock says how the
network stands, and the Command Prompt has ipconfig, ping and curl.

Your files are in Home, which has a folder for Documents and one for
Pictures. What is in its folder Desktop is on the desktop: a file you
save there is an icon. Everything you save stays on the disk. What you
delete goes to the Recycle Bin, and can be brought back from there.

More to read, in the folder "docs":

  desktop.txt    windows, the taskbar, the mouse and the keyboard
  notepad.txt    the text editor
  explorer.txt   the File Explorer
  shell.txt      the commands of the Command Prompt
  install.txt    DuffOS on a disk of its own or beside another system, and
                 what to do when it does not start
  archive.txt    looking into archives, unpacking and making them
  pictures.txt   looking at pictures
  pdf.txt        reading PDF documents
  player.txt     playing music
  camera.txt     the camera, and who sees you through it
  calculator.txt the keys of the Calculator, and what it can work out
  programs.txt   installing a program, and taking it off again
  backup.txt     keeping copies of your files, and putting them back
  network.txt    the network: the address, the time, what to try
