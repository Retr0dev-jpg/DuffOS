DuffOS
======

DuffOS is a minimal x86_64 operating system written in Rust.
It boots, shows its boot log, and starts a desktop with five programs:

  Notepad          write and change text files
  File Explorer    look at folders and files, and tidy them
  Command Prompt   a small shell (type "help" for the list of commands)
  Settings         the size of the screen, the desktop, the taskbar
  Task Manager     what is running, and a way to end it

"Menu" at the left end of the taskbar opens them. The first three get a
window of their own every time, as often as you like. The same list
restarts the computer and shuts it down.

More programs can be installed. A program comes as a package, a file
whose name ends with ".duff": open it, and the Installer does the rest.
Two packages of a clock are in the folder "samples".

Your files are in Home, which has a folder for Documents and one for
Pictures. Everything you save stays on the disk.

More to read, in the folder "docs":

  desktop.txt    windows, the taskbar, the mouse and the keyboard
  notepad.txt    the text editor
  explorer.txt   the File Explorer
  shell.txt      the commands of the Command Prompt
  programs.txt   installing a program, and taking it off again
