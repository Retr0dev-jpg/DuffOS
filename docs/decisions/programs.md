# Decisions: Programs, packages and the shell

* **The places.** *Home* is the folder `/Home`, *Documents* and *Pictures* are
  folders in it, *Computer* shows the disks: the volume the system runs from,
  whose top is `/`, and since phase 7 the others. The three folders are made at
  boot if they are missing, so the places always lead somewhere. A user who
  signs in finds his own under that name (since phase 7).
* **One selected item at a time** in the File Explorer, until 0.5:
  copying or deleting several things at once meant doing it to the
  folder they were in, or one after the other. Phase 5 changed that; see
  below.
* **Searching looks at the folder that is shown**, not at the folders
  inside it: it is a filter on the list, which is what the box says
  ("Search this folder").
* **Deleting was final** until 0.5: the question before every deletion
  said that the thing could not be brought back, and for a folder how
  much was in it. Since 0.5 Delete sends to the Recycle Bin, and that
  question is asked where a thing is deleted for good.
* **Pasting never replaces anything.** A copy that would get a name that
  is taken gets " - copy" added to its name; a thing that is moved to
  where its name is taken is not moved, and the window says why.
* **What counts as text** is decided by what is in a file: the beginning
  must be valid UTF-8 without zero bytes. Up to 0.3 that alone decided
  what a double click did. Since 0.4 the ending of the name says what a
  file is, and the content has to agree (see below).
* **Notepad opens files of up to 1 MB.** A text is kept in memory as a
  whole, with its history of changes; a limit keeps a wrong click on a
  huge file from using up the kernel's memory. Larger files and files
  that are not text get a sentence that says so.
* **Ctrl+C at the Command Prompt** copies when text is selected, and
  cancels the line or stops the running command when nothing is, so both
  habits keep working. A double click there selects everything between
  two blanks, which takes a whole path at once.
* **The File Explorer follows changes by asking.** The file system service
  counts the calls that may have changed something; a window compares
  that number twice a second and reads its folder again when it moved. No
  program has to tell another one anything.
* **The clock shows what the real-time clock says**, taken as local time,
  until a time server says better (since 0.6), the user sets it (since the
  third wave of phase 7) or the clocks are changed in the place that he has chosen
  (since the seventh). QEMU is started with `-rtc base=localtime` so that
  file dates and the clock agree with the host.
* **The settings were one small text file**, `/System/settings.txt`, with
  lines like `screen size = 1024x768`, so that it could be read and
  repaired with Notepad or `echo`. The registry of 0.4 keeps that
  property and takes the file over at the first start that finds it.
* **What Settings offers** is what the other four things made adjustable
  (the size of the screen, the buttons of the taskbar, the icons on the
  desktop), and two small things that came with them: the colour of the
  desktop, five calm ones to choose from, and the date beside the clock.
  There is still no wallpaper. A dark theme and the choice of the accent
  came with phase 7, as keys of the registry; Settings has a page for them
  since its third wave.
* **A program has a current folder**, which the plan did not mention: the
  one of whoever started it. A path that does not begin at the root is
  read from there.
* **The registry stores only what was set.** "Nothing is stored" means
  "what holds when nothing is set", so a later version can change a
  default without finding the old one frozen on every disk. A branch
  without values has no file.
* **The registry is text files**, one for each branch, written beside the
  old file and then put in its place. A value the system cannot use
  stays as it was written; the kernel falls back to the default and says
  so in the log. The registry never repairs what somebody wrote.
* **Following the registry is a count, not a subscription.** A program
  asks whether anything at or below a key changed since a count, with a
  time limit. Nothing is kept for a program that stopped asking, and
  nothing has to be cleaned up when one dies.
* **A program is known by what its file says**, not by a list in the kernel:
  name, version, picture, window, the files it opens. Those of the system
  are the one exception, a fixed list that no key of the registry can
  replace, so that the system can start its own programs whatever the
  registry holds. The build refuses an image in which the file of one of
  them says something else than that list.
* **The kinds of files: defaults in code, differences in the registry.**
  The plan put every kind into the registry. What the system knows by
  itself (text and its endings, a program, a package) is in
  `duffos_registry::types`; the branch `types` holds only what was
  changed. An empty or lost registry is a working one.
* **A file is what its name says and what it holds, both.** Text holds
  text, a program is an executable with the note of DuffOS, a package
  begins with its signature. Where the two disagree, nothing is opened or
  started, and "Open with" is no way around it.
* **A package is not compressed.** It is a word by which it is known, a short
  text about the program, the list of the files with the length and the SHA-256
  sum of each, a sum over all of that, the signatures of that sum if it has
  any, and the files. The largest package so far is Clock 2.x, about 414 KiB; a
  decompressor in the kernel's trusted code would cost more than it saves.
  SHA-256 is written here (`crates/pack`), tested against the published
  examples.
* **A package says nothing twice.** Its id, name, version and the
  sentence about it are read from the note of the program in it, and the
  Installer refuses a package whose description and program disagree. A
  program without a window is not packed and not installed: what is
  installed goes into the Menu.
* **One crate installs** (`crates/pack`), for the Installer, for Settings
  and for the kernel. An installation writes a journal first, copies the
  files to a folder beside their place and checks every sum as it
  writes, moves an older version aside, renames the new folder into
  place, writes the keys, and removes the journal; that last step is the
  one that makes it done. Whatever finds a journal undoes everything: the
  system at boot, before any program runs, and the Installer before it
  begins. Undoing can itself be cut off and done again. The tests cut the
  installation off after every single step.
* **The Installer is a program of the system that is not in the Menu.**
  It is started by opening a package. Taking a program off is not its
  job but a page of Settings, where the user looks for what is on the
  system.
* **Uninstalling removes what the installation and the program made**:
  the folder, the line in the Menu, the record of the installation, the
  branch `apps/<id>` and every kind of file that was set to open with
  the program. A copy that is still running is not ended; it runs until
  it is closed, and its file is gone.
* **Installing does not take over what was registered by hand.** A
  program that somebody put into the Menu with `reg set`, and a folder in
  `/Apps` that no installation made, are named in the refusal and left
  alone, as is a package that calls its program by the id of a program of
  the system.
* **The second version of Clock is a second package of the same source**
  (`clock-seconds`), so that the scenarios have a newer version to
  install over an older one without building anything twice per image.
* **Clock with alarms, a timer and a stopwatch is 2.0.0 and 2.1.0**, not
  a change of 1.0.0 and 1.1.0: those two are released as packages on
  GitHub, and a package of the same name with another program in it
  would say something false. For the same reason the Clock that makes a sound
  is 2.2.0 and 2.3.0; what was published stands in `published.txt` of
  `DuffOS Apps`, and a number in it cannot be used again.
* **What is deleted waits in a folder**, `/System/Recycle`: for each
  thing a number, a folder of that number in which the thing lies under
  its own name, and a record of three lines. A folder for each thing, so
  that two things of one name never meet and `ls` shows every file as
  what it is. Nothing else is written down, no list of what the bin
  holds: a list would have to agree with the folders after every cut of
  the power, and the folders and records say by themselves what they
  are, whichever step was the last.
* **A thing is moved into the bin, not copied.** Deleting takes the same
  short time for a file of a few bytes and a folder of many megabytes,
  and no room but two pieces of the volume, one for the folder and one
  for the record. That is also why the bin is on the volume itself.
* **Reading the bin changes nothing, and only the Desktop tidies it**,
  once, when it starts. A program may list the bin at the moment another
  one is half way through putting a thing there; a reader that took
  leftovers away would take the folder the other has just made. (Putting
  a thing in survives even that: it takes the next number and starts
  again.)
* **Delete does not ask**, because what it does can be undone. The
  question stays where a thing goes for good: Shift and Delete, the bin
  itself, and the places the bin takes nothing from.
* **What lies under `/System` and `/Apps` never goes to the bin.** The
  bin is in `/System` itself; and an installed program whose folder lay
  in the bin would still be in the registry and in the Menu, with
  nothing to start. Taking a program off is what *Uninstall* is for.
* **The system never empties the bin**: no limit of size, no number of
  days. What the user deleted is the user's until the user says
  otherwise.
* **`rm` deletes for good**, as before. A command does what its name
  says, and a script that makes room by removing files must get that
  room.
* **The Installer asks in its own window, not in a panel over it.** A
  panel in the middle of the window covered the very facts the question
  is about: the package, where it goes, the room it takes. The question
  is the heading of the window now, the facts stand below it, the box is
  at the lower left and the buttons at the lower right; what came of it
  is said in the same place, with "Close". Other questions of the system
  stay panels (`Dialog`): they are asked over work that goes on behind
  them, and the Installer's window is nothing but its question.
* **The Installer asks about the icon in the question it asks anyway**:
  one box, ticked. Only a program that is new gets the box. A newer
  version leaves the desktop as the user has it: an icon that was
  deleted on purpose does not come back with an update.
* **What can be written ahead is a library.** Seven more crates waited for their
  turn (`aml`, `setup`, `catalogue`, `backup`, `bluetooth`, `media`, `print`), and
  in the folder of the programs the one that draws PDF: each whole and tested before
  anything of the system used it. All of them have had their turn since, `bluetooth`
  as the last, and so have `archive`, `calc`, `picture`, `audio`, and most of
  `guard` and `secrets`, of those before. What they decide about data and about
  strangers was easier to get right without a computer around it.

The second part of the third wave brought threads and several windows for
programs, safe mode with the choices of a start, the disks as such for the
programs of the system, a shell with a language and with commands for files,
and DuffFS, which waits as a library. What was decided in it:
* **The shell speaks the language of `sh`**, and the commands have the letters
  they have elsewhere. It could have had a nicer language, which nobody would
  know; what others have written about `sh` holds here, and 322 scripts give
  the same in `dash`, 537 calls the same as with the programs of GNU.
* **The commands of a pipeline run one after the other, in memory**, for there is
  one shell. It says so where it is too much for that. Programs run at the same
  time since the tenth wave, and nothing goes through the shell between two of them.
* **`rm -r` asks**, at the prompt and nowhere else, because what it takes is
  gone: there is no bin behind it. A script is not asked, and `-f` says that
  the user has thought about it.
* **The kernel still carries the whole prompt**, three quarters of a mebibyte by
  now. A smaller one for emergencies would have been a second shell with ways
  of its own.
* **Archive is one program with three faces**: a window to look into an
  archive, a small one for the work, and lines of text at the prompt. So the
  File Explorer, the shell and the user get the same, and the File Explorer
  goes on meanwhile.
* **What an archive says about itself is not believed.** How much room it takes
  is counted before the first file is written, a name that leads anywhere else
  is left out, and nothing goes into the folders of the system, though the
  program could write there.
* **Pictures reads without a thread of its own.** The reader asks every 65,536
  pixels whether to go on, and the window is looked after there. There is
  nothing then to be ended from outside, and nothing two could want at once.
* **The Calculator has decimal numbers**, because people write those. It is
  slower than the processor by far, and nobody notices.
* **What a command tells is translated, what it finds is not.** A script has to
  do the same on every computer, so `ls`, `wc` and `reg` print what they always
  did.
* **The prompt fetches nothing any more.** It had a small copy of `curl` for
  the case that `curl.app` is gone, which was one more place where words of
  strangers were read, and it had to be translated, too.

The second part of the fourth wave brought the power button, the lid and the
events of the firmware, the embedded controller of laptops, a way into the
kernel for processors that guess too much, sound, the panel in which the system
will ask for passwords, printing into a file, and the PDF Viewer. What was
decided in it:
* **The panel asks nothing that has no meaning**: no copies and no two sides
  for a file, and for a printer only what that one can do.
* **A thread may fall alone where strangers decide what it does.** What draws
  PDF documents is written by others and takes it for granted that memory is
  there; a few bytes in a document can ask for more than any computer has. To
  make every one of its requests ask first would have been to write it anew. So
  it works in a thread of its own, which has a border for its memory and whose
  end is not the end of the program.
* **What takes too long is stopped, and what is missing is said.** A page has a
  minute, and after ten seconds everything else goes before it. A page that
  could not be shown whole has a line that says so: whoever reads a contract has
  to know.
* **A link to the web is shown and not opened**, for there is no browser. The
  address can be copied.

The first part of the fifth wave brought the battery, the heat and the
brightness, versions of the system that take their programs with them, the
volume in the taskbar, Player, and a system that ends a program instead of
itself when memory runs out. What was decided in it:
* **What a player does is a library** (`crates/player`), tested with songs whose
  numbers say which they are; the window around it only draws and passes keys
  on. Its second thread reads and plays, so that a slow disk stops neither the
  music nor the window.
