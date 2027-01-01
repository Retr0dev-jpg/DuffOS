# Task Manager

**Code:** `DuffOS-Apps/taskmgr/`, `kernel/src/apps.rs`, `kernel/src/user/shortage.rs`, `crates/kcore/src/memory.rs`

The Task Manager shows what runs on the computer and what it takes, and ends programs. Press Ctrl+Shift+Esc to open it from
anywhere; it is also in the Menu and in the menu of the taskbar.

![The Task Manager with the programs and the tasks of the system](../pictures/task-manager.png)

## What to do with a program

| To | Do this |
|----|---------|
| bring its window to the front | double-click its row, or press Enter, or **Switch to** |
| end it | select its row and press Delete, or **End task** |
| make it give way to the others | *Low priority* in the menu of its row (right button or Shift+F10); *Normal priority* takes that back |

**End task closes the program at once.** If it has work that is not saved, the Task Manager asks first, because that work is lost. A
program that has not ended after three seconds is ended by force.

*Not responding* means that a program has not taken its keys and clicks for three seconds. It may still recover.

You cannot end the tasks of the system. You can end the Desktop, which draws the icons: the system starts it again, up to three times
within a minute. After that the icons are gone until the next start.

A program with low priority gets only the time that the others leave, and so does whatever it starts. This holds until the program
ends. If the program asked for it itself, *Normal priority* is grey. You rarely need this: the program in front goes before the others
anyway, and the pointer, the typing and the menus before all of them.

## What you see

At the top are the processor, the memory (with [swap](swap.md), if there is any), the threads of all programs and how many there can
be, and the network, with what was sent and received since the start.

The list is read again every second. It has the programs with a window first, then those without, then the tasks of the system. Each
program has one row, however many windows it has. All processors together are 100 %: a program that keeps one of four busy has 25 %.
*idle* is the time in which there was nothing to do.

## When memory runs out

A program that asks for more memory than there is gets none, and says so or ends. If the system itself gets short of memory, it ends
a program, and a notice names it: "Notepad was ended because the memory of the computer ran out".

**The program is not asked, and what is not saved in it is lost.** The system chooses in this order: programs that are not its own
before its own, those without unsaved work before those with some, those behind before the one in front, large ones before small ones.
It never chooses the Desktop.

With [swap](swap.md), memory that programs have not used for a while goes to the disk first.
