DuffOS
======

DuffOS is a minimal x86_64 operating system written in Rust.
It boots, shows its boot log, and starts a desktop with three programs:

  Notepad          write and change text files
  File Explorer    look at folders and files, and tidy them
  Command Prompt   a small shell (type "help" for the list of commands)

"Menu" at the left end of the taskbar opens them, as often as you like:
every one gets a window of its own. The same list restarts the computer
and shuts it down.

Your files are in Home, which has a folder for Documents and one for
Pictures. Everything you save stays on the disk.

More to read, in the folder "docs":

  desktop.txt    windows, the taskbar, the mouse and the keyboard
  notepad.txt    the text editor
  explorer.txt   the File Explorer
  shell.txt      the commands of the Command Prompt
