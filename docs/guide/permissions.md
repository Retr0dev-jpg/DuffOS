# Permissions of programs

A program of the system may do what whoever uses it may do, but for two that are
held to what they need because they read what strangers send: `curl` to the
network, and *Camera* to cameras and the folder Pictures. **Any other program,
installed or simply started from its file, is held to what it asks for and the
user has allowed.** Without asking it has:

* its window, sound that it plays, the time, notifications,
* what it keeps for itself: its branch of the registry, and the folder
  `/Home/AppData/<its id>`, which is made when it first writes there,
* its own file, and the folder it was installed in,
* `/docs`, `/samples` and `/readme.txt` to read, and what is in `/Apps` and
  `/System`, the log too, but not the registry, the users and the two files with
  secrets of the system; `/tmp` to read and to change,
* and every file that the user points at (below).

For more it has to name in its file what it needs, and the user has to allow it:

| The word in the file | What it is |
|---|---|
| `files`, `files-read` | read and change all files of the user; only read them |
| `documents`, `pictures` | read and change what is in Documents, and in Pictures |
| `network` | use the network |
| `network-listen` | accept connections from the network |
| `programs` | start other programs |
| `printer` | use a printer on the USB directly. To have the system print something takes none |
| `camera`, `usb` | use a camera; another device on the USB. As long as a program has a camera, the taskbar has a red sign that says which one it is (see [Camera](camera.md)) |
| `microphone` | hear what is said in the room. DuffOS does not record sound yet |

**With a package that the Installer installs this is settled by *Install*.** Any
other program, one that *Programs and Updates* has fetched as well, asks when it
needs something: the first time it does something of that kind the
screen goes dark and the system asks, "Peek wants to", with everything the program
asks for, the file it was started from, and the maker, or that nobody has checked
it. The program waits meanwhile. *Allow* holds now and whenever it is started;
*Refuse*, which is what Enter and Escape do, is told to the program, which goes on
or ends as its maker has thought of it.

* **One is asked once.** The no is remembered like the yes, so no program can ask
  until somebody gives in, and since somebody has started something there are
  three questions at most. The answer holds for that very program: if its file
  changes it is another one, and is asked about again. Only the next version of a
  signed program keeps what was said, if it comes from the same maker, and so does
  one that is installed over an older one.
* **What is taken back holds at once**, also for a device on the USB that a program
  has open: the system looks at every call. A camera is switched off when the program
  asks for its next picture; one that asks for nothing any more keeps it, with the
  sign in the taskbar, until it ends.
* A program from before 0.7.0 does not say what it needs. It is asked about, or
  shown by the Installer, with the four that it could do then: all files, the
  network, connections from it, other programs.
* No permission leads to the folders of the system, to the home folder of somebody
  else or to the settings of other programs.
* A program that is started by another one may not do more than that one.
* Where nobody can answer, in safe mode for example, nothing is allowed and
  nothing is remembered.
* The samples come with the system and are not asked about.

**A file that the user points at needs no permission.** The program gets that very
file, or a folder with what is in it, and nothing beside it: when the file is
opened with it in the File Explorer, when it is named behind the program at the
prompt, when it is dragged to a window of the program and let go there, when it is
pasted there, and when it is chosen in the panel that opens for *Open* and *Save
as*. That panel is a window of the system for such a program and says so: "Peek
may use the file that you choose here, until it ends." What else is looked at in
it the program does not see. A file that is only carried over a window, or that
lies on the clipboard for something else, stays closed. All of it ends with the
program.

**Settings has all of it on the page *Permissions***: for each program a switch
for everything it asks for, or, turned round with *Show the permissions*, for each
permission the programs that ask for it. What is switched off a program has no
more at the next thing it does, while it runs. *Forget* takes back what was said
about it: it asks again. On a computer with [users](users.md) each of them switches
for himself; with *For everybody on this computer* ticked the switches are those
for all, a change takes an administrator, and what is refused there nobody can
switch on for himself.

The log has a line for each answer, one for each file that a program is given, and
one when a program is refused something, once for each kind of thing. It names the
program and the file; on a computer with [users](users.md) it says only "a file of a
user" of what is in a home folder. What all of this does not protect from: a
program that may read all files and use the network can send them. That is what the
two lines say together, and whoever does not want that refuses one of them.
