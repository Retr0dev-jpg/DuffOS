# Task manager

**Task Manager**

![The Task Manager with a program that does not respond](../pictures/task-manager.png)

(The Command Prompt in the picture was made to stall on purpose, with a
command that only test builds have.)

Ctrl+Shift+Esc opens it from anywhere; it is also in the Menu and in the menu
of the taskbar. At the top: how busy the computer is, how much memory is in
use, and below it how much of [swap](swap.md), if there is any ("Swap 153 of 255
MiB"), how many threads all programs have together, of how many there can be, and how the network stands (*off in safe mode*),
with how much was sent and received since the start. Below that the list, read
again every second: the open windows first, then the programs that run without
a window (the Desktop, which draws the icons, is always one of them), then the
tasks of the system itself (kernel, idle, desktop, usb, network, sound, power,
memory, swap if there is a partition for it, and disks once a stick or another
disk was opened), each with its
state, the memory it has (a program) and its share of the computer over the
last second. A program has one row, however many windows and threads it has,
and the row counts what all of its threads do. With several processors all of
them together are 100 %: a program that keeps one of four busy has 25 %, and
*idle* is what all of them had nothing to do for.

| To | Do this |
|----|---------|
| bring a window to the front | select its row and press Enter, or double-click it, or use **Switch to** |
| end a program | select its row and press Delete, or use **End task** |
| let a program have only the time that the others leave | *Low priority* in the menu of its row (right button, or Shift+F10), and the list says so in the place of its state; *Normal priority* takes that back. A program that asks for a low priority itself keeps it, and *Normal priority* is grey then |

*End task* tells the program to close at once. If its window holds work
that is not saved, the Task Manager asks first, because that work is lost.
A program that has left its keys and clicks waiting for three seconds is
shown as *Not responding*. One that has not ended three seconds after it
was told to is ended by force, and the log says so. The tasks of the
system cannot be ended. The Desktop can, and comes back: the system
starts it again, up to three times within a minute; after that the
desktop stays without icons until the next start, and a notice says so.

A program that computes without a pause slows down neither the pointer nor
the typing nor a menu, also on a computer with one processor: the desktop
goes first, and the program whose window is in front goes before the others.
*Low priority* is for one that may take its time, and for whatever it
starts. It holds until the program ends.

**When memory runs out.** Programs do not get the last part of the memory: one
that asks for more is told that there is none, and says so or ends. If the
system itself has used up half of what is kept back for it, it ends a program,
and another one if that was not enough. A notice says which: "Notepad was ended
because the memory of the computer ran out". The one that is chosen is the one
whose end costs the least: one that is not of the system before one that is, one
without unsaved work before one that has some, one that is behind before the one
in front, and a large one before a small one. **The program is not asked, and
what is not saved in it is lost**; the Desktop is left alone. On a computer with
a partition for [swap](swap.md) what the programs have not used for a while goes
there first.
