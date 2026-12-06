DuffOS
======

DuffOS is a minimal x86_64 operating system written in Rust.
It boots, shows its boot log, and starts a desktop with two programs:

  Command Prompt   a small shell (type "help" for the list of commands)
  File Explorer    browse the folders and files of this disk

Click a window to bring it to the front and give it the keyboard, or
press Alt+Tab to switch between the two. Drag a window by its title bar.

This volume is a FAT32 file system mounted as "/".
Everything you create here with the shell stays on the disk.

More information:

  /docs/shell.txt      the shell commands
  /docs/explorer.txt   how to use the file explorer

To turn the computer off, type "shutdown" in the Command Prompt.
