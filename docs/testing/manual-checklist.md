# 5. Manual checklist

For a machine the scenarios cannot drive, VMware in particular. Build the
normal image first (`cargo xtask vmware` or `cargo xtask image`), boot it,
and go through the list. The serial log (`build/vmware/serial.log` or
`build/serial.log`) holds everything the screen showed during the boot.

Boot

- [ ] The boot log scrolls by on a black screen, one line per step, and
      ends with the desktop. No line starts with `[FAILED]`.
- [ ] The serial log has the same lines, from `Initialized serial port` to
      `Started desktop`.
- [ ] The log names the display mode, the amount of RAM, every PCI device,
      the disk, both partitions and the mounted volume.
- [ ] F8 held down while the machine starts (a virtual machine has to have the
      keyboard by then, so click into it at once): a list with *Start DuffOS*,
      *Safe mode*, *Recovery*, *Settings of the computer* and *Turn off*. The arrow keys go
      through it. Nothing pressed for thirty seconds: DuffOS starts.
- [ ] *Safe mode* from there: *Safe mode* beside the clock, a small screen, a
      crossed-out sign of the network, and `ipconfig` says why. The next start
      has everything again as it was set.

Desktop

- [ ] A calm background with seven icons in one column at its right
      edge, each with a small arrow in its corner, and a taskbar along
      the bottom with "Menu" and the clock. No window, and nothing else.
- [ ] "Menu" (or Ctrl+Esc) opens a Command Prompt; a double click on the
      icon "Home" opens a File Explorer.
- [ ] The pointer follows the mouse. What it is over lights up: a button of
      a title bar, a button on the taskbar, a row of the file list, an item
      of a menu.
- [ ] A click on a window brings it to the front. Alt+Tab goes to the
      window that was in front before.
- [ ] A window can be dragged by its title bar, and not out of reach. Its
      edges and corners change its size, and the pointer shows that before
      the button goes down. Nothing flickers while it moves.
- [ ] A double click on the title bar fills the screen above the taskbar;
      another one goes back. The three buttons put the window away, fill
      the screen and close.
- [ ] A window dragged to the left or the right edge of the screen: an
      outline shows that half, and letting go puts the window there; near a
      corner it is a quarter, at the top all of the screen. Dragged away
      from there it has its old size again. The Windows key with an arrow
      does the same, with D it shows the desktop, and pressed and let go
      alone it opens the Menu. (In a virtual machine the host may keep that
      key for itself.)
- [ ] A click on a taskbar button brings its window to the front; a click
      on the button of the window in front puts it away, another one brings
      it back.
- [ ] "Menu" opens Notepad, File Explorer, Command Prompt and Calculator, each
      as often as wanted, up to twelve windows; Player, Camera, Settings, Task
      Manager, Registry Editor, Disks, Backup, Install DuffOS and Programs and
      Updates open once, and choosing them again brings their window to the front.
- [ ] Two windows of one program share a button, which shows "2". A click
      on it, or the pointer resting on it, shows a small picture of each
      window; a click on a picture brings that window to the front, the
      cross beside its title closes it.
- [ ] `/samples/hello.app --windows` opens three windows, one of them a tool
      without a button of its own. Put away and brought back, the main window
      takes the tool with it; each window says what was done to it last. The
      key N opens further ones, up to eight in all; the main window closed
      takes all with it.
- [ ] A click chooses an icon of the desktop, a double click opens it.
      Ctrl and a click takes one more in, or out; Shift and a click
      takes a run; dragging across the background draws a frame, and
      what it touches is chosen.
- [ ] Icons that are dragged go with the pointer, faint, while the ones
      in their cells stay as they are; no empty frames are shown. On a
      screen wider than 1280 pixels (1440x900, 1920x1080) icons can be
      put at the left edge as near to it as they stand to the right one.
- [ ] What is chosen can be dragged to other cells, several icons
      together as well. Dropped onto the icon "Documents" it goes into
      that folder. After a restart every icon stands where it was put.
- [ ] A click on the background, or Ctrl+Alt+D, gives the keyboard to
      the desktop: the arrow keys go from icon to icon, a letter to the
      next icon that begins with it, Shift and the arrow keys choose
      several, Alt and the arrow keys move what is chosen, Enter opens.
      Ctrl+Alt+D puts the open windows away, and brings them back when
      it is pressed again.
- [ ] "New", then "Folder", in the menu of the desktop makes a folder
      where the pointer was, with its name ready to be typed over. F2 gives it
      another name, under the icon. Ctrl+C and Ctrl+V put a copy beside
      it; Delete sends what is chosen to the Recycle Bin, without a
      question, and the picture of the bin shows that it holds something.
- [ ] "Sort by", then "Name", in the menu of the desktop puts the icons
      back in order, down the columns from the upper right corner.
- [ ] `echo hello > /Home/Desktop/note.txt` at the Command Prompt puts an
      icon "note.txt" on the desktop, below the seven, at once; a double
      click opens it in Notepad; `rm /Home/Desktop/note.txt` takes it
      away.
- [ ] The right button opens a menu on the desktop ("View", "Sort by",
      "Refresh", "New", "Paste", "Paste shortcut", "Open the folder
      Desktop", "Settings", each with a picture in lines), on an icon
      ("Open", "Cut", "Copy", "Rename", "Delete", "Properties"), on a
      title bar, on a taskbar button and on the empty part of the
      taskbar; Escape or a click somewhere else closes it. Shift+F10
      opens the menu of what is chosen without the mouse.
- [ ] "View", "Sort by" and "New" have an arrow at their right. Resting
      on one of them, or a click on it, opens its menu beside it
      ("Show the icons" with a mark; "Name", "Kind"; "Folder", "Text
      file"); the item stays marked while the pointer is in that menu.
      Going straight from "New" to "Text file", across "Paste", keeps
      the menu of "New" open. Resting on another item puts it away.
      A click on one of its items does what the item says.
- [ ] With the keys: the arrow to the right, or Enter, on "Sort by"
      opens its menu with "Name" marked; up and down move in it; the
      arrow to the left, or Escape, puts it away and leaves the menu of
      the desktop open; Enter chooses. Near the right edge of the
      screen the menu of an item opens at the left of the menu.
- [ ] The Task Manager lists "Desktop" without a window. Ended there, it
      is back within a second, and the icons with it.
- [ ] The clock shows the date and the time of the host.

Notifications

- [ ] `/samples/faults.app notify` tells five things and wants to tell a
      sixth, which is refused. No more than three panels stand at the lower
      right, each with the name Faults; they go after eight seconds, but not
      while the pointer is on them, and the one about a problem stays until
      it is answered. A bell stands beside the sign of the network then.
- [ ] A click on the clock, or the Windows key with N: the list, with the
      date above. The arrow keys go through it, Delete throws one away,
      "Clear" all of them, Escape closes it.
- [ ] With "Do not disturb" nothing comes up, and the bell shows that there
      was something.
- [ ] The timer of Clock, set to some seconds, with another window in front:
      its notification, and a click on it brings Clock to the front.

Italian

- [ ] A Notepad with something typed, a File Explorer, the Registry Editor
      and Settings open. In Settings, "Language", "Italiano": the Menu, the
      menus of the taskbar and of the title bars, the date and every open
      window are in Italian at once, nothing is cut off, and what was typed
      is still there. Settings asks whether to take the Italian keyboard.
- [ ] In the File Explorer: a new folder, a copy of a file, "Proprietà", and
      the Recycle Bin. New things and copies are named in Italian; the
      folders have the names they have on the disk.
- [ ] The menus of the desktop and of its icons, F2 on "Cestino"; Clock,
      installed from `/samples`: both in Italian.
- [ ] The Command Prompt: `help`, `help grep`, `frobnicate`, `rm -r` with a
      folder that is not empty (`n` and `s` answer): Italian, and no line wider
      than the window. `ls -l` and `set` write what they write in English.
- [ ] The Task Manager, open while the language is changed: its boxes, columns
      and buttons follow, and no word is cut off.
- [ ] The Calculator, Archive, Pictures, the PDF Viewer and Player: Italian; the
      key for the decimal sign of the Calculator is a comma. "English" in
      Settings brings everything back.

Keyboard and mouse

- [ ] Settings, "Keyboard", "Add...", the layout that is printed on the keys;
      "Up" takes it to the top, where it is in use. In the field below, the
      letters with accents and the characters with AltGr are where they stand
      on the keys. On an Italian keyboard, AltGr and `ì` is `~`, AltGr and `'`
      is `` ` ``.
- [ ] The taskbar shows the sign of the layout in use (IT, US). A click on it,
      or the Windows key with the space bar, changes to the other one, also in
      the middle of a line. (In a virtual machine the host may keep that key.)
- [ ] A mouse on USB with a button at its side for "back": in the File
      Explorer it goes back.
- [ ] `reg set system/mouse/speed = 9` and `= 1`: the pointer is faster and
      slower. `reg set system/mouse/left-handed = yes` changes the buttons.

Beside a program that computes

- [ ] `/samples/faults.app loop` three times, each at a Command Prompt of its
      own: typing in Notepad, the menus and the pointer are as quick as
      before. (They end with Ctrl+C, or in the Task Manager.)
- [ ] In the Task Manager, "Low priority" in the menu of one of them: it has
      less of the processor than the others, and "Normal priority" gives it
      back.

Command prompt

- [ ] `help` lists the commands; `ls`, `cd docs`, `pwd`, `cat shell.txt`
      work as described there.
- [ ] `mkdir /tmp/test`, `echo hello > /tmp/test/a.txt`, `cat /tmp/test/a.txt`
      work. `rm -r /tmp/test` asks whether the folder is to go with everything
      in it: with `n` it stays, with `y` it is gone.
- [ ] `cat samples/numbers.txt | sort -rn | head -n 3`, `ls /docs | grep net`
      and `find / -name '*.txt'`: each command reads what the one before it
      writes.
- [ ] `for i in 1 2 3; do`, Enter: the prompt is `> `. `echo $i; done`, Enter:
      1, 2 and 3. Ctrl+C gets out of a line that is not finished.
- [ ] `notepad /tmp/hello.sh`, with the line `echo "Hello $1"`, saved; then
      `/tmp/hello.sh Anna` answers. `/System/Apps/prompt.app /tmp/hello.sh Anna`
      does it in a window of its own, which stays until Enter.
- [ ] `help sort` says more about one command.
- [ ] `calc '2 * (3 + 4)'` says 14. `cd /tmp`, `zip docs.zip /docs` and `unzip
      -l docs.zip`: the archive, and what is in it.
- [ ] `dmesg` shows the boot log; Page Up and the wheel scroll back.
- [ ] Up brings the last command back; Ctrl+C stops `cat samples/numbers.txt`.
- [ ] A wrong command (`frobnicate`, `cat nothing`, `rm /`) is answered with
      one line that says what is wrong.
- [ ] Dragging selects text, Ctrl+C copies it, the right button offers
      Copy, Paste and Select all, Ctrl+V pastes onto the command line.
- [ ] The window can be made larger and smaller; the text is wrapped again.
- [ ] `notepad` opens an empty Notepad, `notepad /readme.txt` one with
      that file.
- [ ] `echo kept > /tmp/kept.txt`, `sync`, and then the machine switched off
      at once, not shut down: the next start says that the volume was not
      unmounted cleanly and checks it, and the file is there. The same with
      half a minute of doing nothing in place of `sync`: the next start
      checks nothing.

Notepad

- [ ] The title says "Untitled - Notepad"; typing puts a star in front.
      Line numbers stand at the left.
- [ ] File > Save asks for a name and a folder; afterwards the title shows
      the name without the star, and the file is in the File Explorer.
- [ ] Undo, redo, cut, copy, paste, select all and find work from the Edit
      menu, with their keys, and (but for find) from the right button.
- [ ] A click puts the caret, a double click selects a word, dragging
      selects, the wheel scrolls.
- [ ] Text copied here can be pasted at the Command Prompt, and the other
      way around.
- [ ] Closing a window with changes asks "Save", "Don't save" or "Cancel".
      The right button on the question offers the same three.
- [ ] `notepad /Home/Pictures/Sunrise.bmp` says that the file is not text
      instead of showing it.
- [ ] Ctrl+P with a text of several pages: "Save as PDF", a paper, all pages or
      some; a folder and a name; then the file is there and opens in the PDF
      Viewer with a double click. The same name once more asks first. Escape
      while it prints leaves no file behind.
- [ ] The printed file on another computer: it opens there, looks the same, and
      a real printer prints it in the size it has.

File explorer

- [ ] It starts in Home with the folders Desktop, Documents and
      Pictures; the places at the left go to Home, Documents, Pictures,
      Computer and Recycle Bin. In Desktop, a folder of Home, the seven
      icons are files that end with `.link`, of the kind "Shortcut";
      Enter on `Notepad.link` starts Notepad, and Alt+Enter says where
      it leads.
- [ ] Computer shows the disk under "Disks": its name (DUFFOS), a bar
      that is filled as far as the disk is, and "52 MB free of 82
      MB" or so. A double click or Enter opens it: the folders docs,
      Home, samples, System and tmp. The arrow up (or Backspace) leads
      back to the disks, with the disk selected, and is grey there.
      Delete, F2, Ctrl+V and "New" do nothing to a disk: the line at
      the bottom says to open it. The icon "Computer" on the desktop
      opens the same view.
- [ ] The way at the top reads "Computer > DUFFOS > Home > Documents"
      in Documents. A step lights up under the pointer, and a click on
      it goes there; the last step, where the window is, does not.
- [ ] The list shows name, size ("1 KB") and date ("Today 12:50"); a click
      on a heading orders it, the line at the bottom counts the items.
- [ ] A double click (or Enter) opens a folder; the arrows at the top (or
      Backspace) go up and back. A double click on a text file opens it in
      Notepad, one on `Sunrise.bmp` in Pictures.
- [ ] "New" makes a folder and a text file. The right button on a file
      offers Open, Cut, Copy, Compress to ZIP, Rename, Delete and
      Properties, among others; Delete sends the file to the Recycle Bin,
      and the line at the bottom says so. Shift and Delete ask first, and
      delete for good.
- [ ] Ctrl and a click selects one file more, Shift and a click a run,
      Ctrl+A everything. The line at the bottom says how many are
      selected; Delete sends all of them to the Recycle Bin, Alt+Enter
      counts them and what they hold, and the right button on one of
      them offers Open, Cut, Copy, Compress to ZIP, Delete and Properties
      for all.
- [ ] Typing shows only the names that contain what was typed; Escape
      shows all again.
- [ ] A folder made at the command prompt appears without doing anything.

Archives

- [ ] Three files of `/docs` copied to Documents, all three selected,
      "Compress to ZIP" in the menu of one of them: the archive is beside
      them, and has a picture of its own.
- [ ] "Extract here" in the menu of the archive: a folder with the three in
      it. The same once more makes a second folder, or asks in the window of
      Archive, where each answer does what it says.
- [ ] A double click on the archive shows what is in it. A text in it opens in
      Notepad; "Add..." puts another file in; one is chosen, and "Extract..."
      asks for the folder. A file let go on the window goes into the archive.
- [ ] A ZIP and a `.tar.gz` that another computer has made (on a second stick,
      with FAT32, or from the network with `curl -o`), with names that have accents:
      they are unpacked, and the names are right.

Pictures

- [ ] A photograph of a camera or a telephone, 12 million pixels or more: how
      long until it shows, and whether the window can be moved meanwhile. One
      that was taken upright stands upright.
- [ ] + and -, and the wheel, which keeps what is under the pointer there; 0
      and F; the picture dragged with the mouse; R turns it. Left and Right go
      through the folder. Nothing flickers.
- [ ] A GIF that moves: at its speed, and the Task Manager shows less than half
      of a processor for it. The space bar stops it.
- [ ] A picture let go on the window is shown. Delete puts it into the Recycle
      Bin, after which the next one shows.

PDF documents (none is on the volume: another computer can put some onto a second
stick, with FAT32, or `curl -o` fetches one)

- [ ] A letter, a bill, a book of hundreds of pages, something that was
      scanned, a form that is filled in, best from as many programs as there
      are at hand: does each look as in another viewer? What is missing is said
      at the bottom.
- [ ] The arrow keys, Page Down and the wheel; `+`, `-`, F, W; Ctrl+G and a
      number; O and a heading; a link, and Alt+Left back.
- [ ] Ctrl+F and a word: the places are marked, F3 goes on. Text marked with the
      mouse and copied is the same in Notepad, with its spaces and accents.
- [ ] One with a password: a wrong one is asked for again, the right one opens
      it.
- [ ] Ctrl+P and two pages of it: the file has these two.
- [ ] "Licences..." in the menu of the right button: a second window, which can
      be read to its end.

Player (no music is on the volume either)

- [ ] A folder with an album in FLAC, one song of which runs over into the next:
      a double click on the first plays all of them, and between two there is
      no gap, no crackle and nothing twice. The title, the artist, the album and
      the cover are right.
- [ ] An MP3 with a variable rate and one of an hour: the length it says, and
      where it goes on after a press of the arrow keys and after a click far
      into the knob's way: the same place as in another player.
- [ ] Ogg Vorbis and WAV, at 44,100 and at 96,000: none too fast or too slow.
- [ ] Space, Ctrl and the arrows, Enter in the list, R; the sign of what is
      played goes with the song. The keys for music of a keyboard, with another
      window in front.
- [ ] Louder and softer in Player: everything else stays as loud as it was.
- [ ] A text that is called `letter.mp3` in the middle: passed over, with a sign
      in the list, and a sentence when it is chosen itself.
- [ ] Beside `/samples/faults.app loop`, and while a large file is copied: it
      plays on.

Calculator

- [ ] `0.1+0.2` typed: `0.3` shows below before Enter. `200+10%` is 220. The
      same with the keys of the window and the mouse.
- [ ] Alt with 2 and 3: functions, and whole numbers in four bases. Closed and
      opened again, it is the kind it was.
- [ ] A term with a mistake says in words what is wrong, and where.
- [ ] Ctrl+H: the terms before, and a click on one brings it back. Ctrl+C
      copies the result.

Recycle Bin

- [ ] A file deleted in Documents and an icon deleted on the desktop are
      in the Recycle Bin, which opens from its icon and from the place
      at the left of the File Explorer: each with its name, where it
      was, its size and when it was deleted.
- [ ] Enter on a thing in the bin opens nothing: the line at the bottom
      says "This is in the Recycle Bin. Restore it first."
- [ ] "Restore" in the menu of a thing puts it back where it was. If the
      folder it was in has been deleted since, the folder is made again;
      if something of its name is there, a question offers "Keep both",
      and the thing comes back as "... - restored".
- [ ] Delete on a thing in the bin, and "Delete for good...", ask and
      say that it cannot be brought back.
- [ ] Icons dragged onto the icon of the Recycle Bin are deleted.
      "Empty the Recycle Bin..." in the menu of that icon, and in the
      menu of the empty part of the bin's list, asks with how many
      things there are; afterwards the icon is that of an empty bin.
- [ ] In Computer > DUFFOS > System the menu of a file says
      "Delete...", with dots: deleting there asks first and is final.
- [ ] A shortcut whose target was deleted says so when it is opened and
      offers to delete the shortcut; "Delete" sends it to the bin.
- [ ] `ls /System/Recycle` at the Command Prompt shows a numbered folder
      and a record for each thing in the bin, and `cat` of a record its
      three lines: what it is, where the thing was, when it was deleted.

Shortcuts

- [ ] In the File Explorer, "Shortcut on the desktop" in the menu of a
      text file, of a folder and of `notepad.app` in Computer > DUFFOS >
      System > Apps puts an icon for each on the desktop, and the line at the
      bottom says so. The one for the program is called "Notepad 2",
      because "Notepad" is there, and starts Notepad.
- [ ] Two files copied in the File Explorer, then "Paste shortcut" in
      the menu of the desktop: two shortcuts where the menu was opened,
      and the files are where they were.
- [ ] `cat` of one of them at the Command Prompt shows its two lines.
- [ ] Three of the first seven icons deleted; "Put the standard icons
      back" in Settings, "Desktop", names the three it wrote again, and
      a second press says "None of the seven is missing."

Dragging

All of it needs the pointer, which no script moves in VMware: there it
is done by hand, or not at all.

- [ ] A file pressed on in the list of a File Explorer and moved goes
      with the pointer, its picture and its name beside it. Over the
      list of a second File Explorer that list gets a frame; let go,
      the file is in that folder, selected, and gone from the first.
- [ ] With Ctrl held a plus is beside the pointer, and letting go
      copies the file: it is in both folders.
- [ ] Three files chosen with Ctrl and dragged by one of them go
      together, as "3 things"; let go on the row of a folder, they are
      in that folder.
- [ ] A file let go on "Documents" at the left is in Documents; one let
      go on "Recycle Bin" there is in the bin.
- [ ] A folder dragged onto its own row, or into a window that shows a
      folder inside it, has a crossed circle beside the pointer, and
      letting go does nothing. Escape on the way leaves everything as
      it was, and what was chosen is still chosen.
- [ ] In a folder with more files than the window shows, a file held at
      the upper or the lower edge of the list makes the list move.
- [ ] A file let go on the empty desktop has its icon where it was let
      go, also after a restart. An icon dragged into a File Explorer is
      in that folder and off the desktop.
- [ ] A file let go on the icon of a folder is in the folder; on the
      icon of the Recycle Bin, in the bin; on the icon of Notepad, open
      in a new Notepad.
- [ ] A file let go on an open Notepad is opened there, after the
      question about unsaved changes if there are any. Two files, or a
      folder, have the crossed circle.
- [ ] "cat " typed at the Command Prompt and a file let go on its
      window: the path stands behind it, in quotes if it holds a
      blank, and Enter shows the file.
- [ ] Over Settings the crossed circle shows, and letting go does
      nothing.
- [ ] With a file carried, the pointer resting on the taskbar button of
      a window that is covered or minimized brings that window to the
      front; a button of several windows shows their pictures, and
      resting on one brings that window. The file can be let go there.
- [ ] Alt+Tab while a file is carried: it is carried no further, and
      the next click is a click.

Settings

- [ ] The boot log says which size the screen has and why (`Screen size
      ...`) and how many sizes can be chosen.
- [ ] "Display" lists those sizes. Choosing one and "Restart now" brings
      the system back at that size, with the windows, the icons and the
      taskbar laid out for it. "Automatic" and another restart go back.
- [ ] "Desktop": the switch takes the icons away and brings them back at
      once; a colour changes the desktop at once.
- [ ] "Taskbar": the switches change the buttons and the clock at once.
- [ ] "Keyboard": with the switch off, no menu names keys beside its
      items any more: the menu of the desktop ("Refresh" without "F5",
      "Folder" under "New" without "Ctrl+Shift+N"), the menu of an icon,
      the menus of Notepad and of the File Explorer, the menu of a text
      field. The menus are narrower, and the keys do what they did.
      With the switch on again the keys are named again.
- [ ] "Start": what this computer can do at its next start, and why not the
      rest. *Safe mode* and "Restart now"; the start after that is like any
      other, and the page says *As usual* again.
- [ ] "System": the switch for disks that are plugged in (see "Sticks" below), and
      "Manage disks...", which opens *Disks*.
      "About": on a computer with several processors, "Processors..." has
      DuffOS use one of them after the next restart, and says so until then. On an
      installed DuffOS with swap, "Swap..." does the same for that.
- [ ] "Appearance": light and dark, and the seven accents, everywhere at once.
- [ ] "Notifications": with "Do not disturb" on, nothing comes up.
- [ ] "Sound": the slider, silence, and the test, which is heard at the left and
      then at the right.
- [ ] "Power": on a computer without a battery what the power button does and
      nothing about a battery, a brightness or a lid; on a laptop see section 6.
- [ ] "Date and time", without the time from the network: a date and a time
      are typed, or counted with the arrow keys; "Set" changes the clock of
      the taskbar, and it is right after a restart, too. The 31st of February
      is refused in words. The place where one is, from the list: the page says when
      the clocks change the next time and what time it will be then. The minute
      before that set by hand: a minute later the clock has gone on by an hour, or
      back, on the taskbar and in the date of a new file.
- [ ] After a restart everything is as it was set.
- [ ] `reg system` at the Command Prompt lists what was set, and `reg set
      system/desktop/colour = Sand` changes the desktop at once.
- [ ] `reg set system/appearance/theme = dark` turns everything dark while
      it is open: the desktop, the taskbar, every window and what is in it;
      nothing light is left, and everything can be read. `reg set
      system/appearance/accent = Teal` changes the colour of what is chosen
      and of the button that is meant. `reg rm` with either key brings back
      what was there.

Programs

- [ ] The boot log has `Verified user space (6 test programs ...)`.
- [ ] `/samples/hello.app /samples/hello.txt` prints where it runs and the
      text of the file. `cd samples`, then `hello.app` alone works too.
- [ ] `/samples/faults.app read-kernel` is ended: the prompt says that it
      tried to read memory of the kernel, the log has an `[ WARN ] Ended
      Faults ...` line, and the prompt goes on. `faults.app` alone lists
      the other things it can try.
- [ ] `/samples/curves.app`, twice, for some minutes beside each other: the
      line at the bottom of each stays grey, and the number in it grows with
      the pictures.
- [ ] `/samples/threads.app` ends with `everything is as it has to be`;
      `/samples/threads.app load 60` works for a minute with eight threads,
      and with several processors the Task Manager shows more than one of them
      busy. `/samples/threads.app alone` has one thread take all the memory it
      gets and another one panic, and ends with `I am still here`.
- [ ] `reg set system/programs/peek = /samples/peek.app` puts Peek into
      the Menu, with its own picture; it starts from there. `reg rm
      system/programs/peek` takes it out again.
- [ ] In the File Explorer a text file opens in Notepad. "Open with..."
      in its menu lists Notepad (and Peek, while it is registered). A
      file named `data.xyz` brings the list of programs to choose from.
- [ ] `echo words > /Home/fake.app`, then Enter on it in the File
      Explorer: a message says that it holds text and was not started.

What a program may do (Peek serves as a program that nobody knows: `cp
/samples/peek.app /Home/peek.app`, `echo . >> /Home/peek.app`. The sample itself is
not asked about)

- [ ] `/Home/peek.app` in the File Explorer, and with Ctrl+O a text of `/docs`, then
      with the arrow to the right the next one: no question. With Ctrl+O a text of
      Documents, where there are two or more: no question either, it was chosen. The
      arrow to the right: the screen goes dark, and the panel of the system says
      "Peek wants to", what that is, which file the program is, and that nobody has
      checked it. *Refuse*, which is what Enter does: Peek says that it has no
      permission to read the other files, and is not asked about any more.
- [ ] Settings, "Permissions": Peek is in the list, its switch off. On: the arrow
      goes to the next text of Documents. Off again while it runs: it does not any
      more. "Forget", and the question comes again.
- [ ] Without any permission: a text of Documents let go on the window of Peek
      shows, and so does one that "Open with..." opens in it. The next one beside it
      does not.
- [ ] A game or a tool from before 0.7.0, if there is one: asked about once, with
      four things it may do, and then it goes on as it always did.

Installing

- [ ] In the File Explorer, `/samples/clock-2.0.0.duff` has the picture of a
      package. Opening it starts the Installer, which names Clock 2.2.0,
      `/Apps/Clock` and the room it takes, says that it is not signed:
      nothing says who made it, and that it asks for no permissions. It asks in its
      own window: nothing covers those facts. At the lower left is a box with a tick, "Put a shortcut on the
      desktop", at the lower right the buttons "Install" and "Cancel".
      "Install" ends with "Clock 2.2.0 is installed" and "It is in the Menu and
      on the desktop now.", in the same window, with the button "Close".
- [ ] Clock is in the Menu, between Player and Settings, and starts. H changes
      between 24 and 12 hours. Its icon is on the desktop, below the last one,
      with the face of a clock for a picture; a double click starts the program.
- [ ] Opening `clock-2.3.0.duff` asks "Replace Clock 2.2.0 with version
      2.3.0?", without a box. Afterwards Clock shows the
      seconds too, and still counts the hours the way it was left; the
      desktop has the one icon it had, which starts the newer version.
- [ ] Settings, "Apps", lists Clock 2.3.0 and what its file holds (about 410
      KB). "Uninstall" asks, and says that the shortcut on the desktop goes
      too; then the list is empty, Clock is gone from the Menu and from the
      desktop, `/Apps` holds no folder for it, and `reg system/installed`,
      `reg system/programs` and `reg apps/clock` each say that nothing is
      stored.
- [ ] Installed again with the box cleared (a click on it, or Shift+Tab
      and the space bar): "It is in the Menu now.", and no icon. "Put on
      the desktop" in Settings, "Apps", makes the icon after all.
- [ ] With a test build: `/samples/faults.app packages /tmp` writes
      packages that are wrong. Opening `/tmp/changed.duff` and
      `/tmp/escapes.duff` each ends in a message that says what is
      wrong, and "Nothing was changed."

Task Manager

- [ ] Ctrl+Shift+Esc opens it. The list shows the open windows, the
      programs without a window and the tasks of the system; the memory
      of each program and the numbers change every second.
- [ ] With several processors: a program that never rests
      (`/samples/faults.app loop`) has its part of the whole, 25 % on a
      computer with four, and everything else goes on as if it were not
      there.
- [ ] "Switch to" brings the chosen window to the front. "End task" on a
      Notepad with changes asks first; on a File Explorer it closes the
      window.
- [ ] With a `crash-test` build: after `crash stall` at a Command Prompt
      its row says "Not responding" within a few seconds; "End task"
      takes the window away at once, and the log has `Ending command
      prompt (window ...) at the request of the user; it does not answer,
      so it is not asked`.
- [ ] With a `crash-test` build, a Notepad with something typed beside it:
      `crash detached /samples/faults.app hold`, and then `crash memory end`:
      the memory runs out, Faults is ended, a notice names it, and nothing is
      lost in Notepad. `crash memory end` once more takes the next program, and
      so on; the Desktop and the taskbar stay.
- [ ] Two Notepads are open: the memory of the second one is about 420 KiB
      less than that of the first, which has the code of both in its number.
      When the first one is closed, the number of the other one grows by that.
- [ ] With a `crash-test` build: `crash program` at a Command Prompt
      closes that window and nothing else; a notice says that the system
      closed it and why, and the log has the `[ WARN ] Ended Command
      Prompt ...` line.

Registry Editor

- [ ] It is in the Menu below the Task Manager, with a blue picture of three
      rows. On a new system the folders below `system` show values in grey,
      marked "(default)".
- [ ] A click on a folder shows its values; a click on a value puts it
      below, a double click goes into its field. A switch flips with a
      click, and "Save" stores it: Settings shows the change, and so does
      `reg` at the Command Prompt.
- [ ] A number with a letter in it is refused, in red, and nothing is
      stored; "Cancel" puts the number back.
- [ ] "New value" with `apps/try/count = 3` in the branch `apps` makes the
      folder `apps/try`; "Delete" asks, and takes the value and its
      folder away.
- [ ] The field at the top finds a value by a word of its key or of its
      text, in every folder; Escape there empties it.
- [ ] `reg set system/desktop/colour = Sage` at the Command Prompt shows
      in the window within a second, and the desktop takes the colour.
- [ ] The window can be made as small as it allows: the lists and the
      buttons stay readable.

Clock

- [ ] Four pages at the left, each with a drawn picture (no emoji):
      Clock, Alarms, Timer, Stopwatch. A click, the arrow keys on the
      list, or Ctrl+1 to Ctrl+4 change the page.
- [ ] Clock: large digits and the date. The switches "24 hours",
      "Seconds" (in 2.1.0) and "Dial" change what is shown and are there
      again when Clock starts the next time; H changes the hours too.
      Counted to 12, the date says "before noon" or "after noon".
- [ ] Alarms: "New alarm" begins at the next minute. + and - change the
      hour and the minute, the letters M T W T F S S the days, and 5, 10
      or 15 min what "Snooze" waits. A second alarm with the same time
      and name is refused, in red. A click on a row changes it, "Delete"
      takes it away; the switch on the row turns it off. The line at the
      bottom says when the next one rings. Six at most.
- [ ] An alarm rings at its minute, also with Clock put away or behind
      other windows: the window comes to the front with a panel that
      blinks, "Snooze N min" and "Dismiss". An alarm without days is off
      after it rang.
- [ ] Timer: + and - for hours, minutes and seconds, or 1, 3, 5, 10, 15,
      30 minutes at a click; "Start", "Pause", "Resume", "Reset", and
      "+1 min" while it runs. The ring of dots empties; when the time is
      over the window comes to the front, "Again" or "OK".
- [ ] Stopwatch: the red hand goes round once a minute, the small one
      once in 30 minutes; the digits count hundredths. "Lap" adds a row
      with the lap and the total; with three or more, the fastest is
      green and the slowest red. Stopped, "Lap" becomes "Reset".
- [ ] The window can be made as small as it allows: nothing lies over
      anything else.

Shutdown

- [ ] "Shut down" in the Menu with a Notepad that holds changes asks about
      them first; "Cancel" leaves everything as it was.
- [ ] `reboot` (or "Restart" in the Menu) shows the shutdown log
      (`Stopped ...`, `Unmounted /`, `Restarting`) and the machine starts
      again; files made before are still there.
- [ ] `shutdown` shows the same log, ending with `Powering off`, and the
      machine turns off.
- [ ] The next boot does not say that the volume was not unmounted cleanly.
- [ ] The power button of the machine (in QEMU `system_powerdown` at its
      monitor; in VMware *Shut Down Guest*, if that reaches a guest without
      VMware's tools, which nobody has tried): the same as *Shut down* in the
      Menu, with the question of a Notepad that holds changes and what *Cancel*
      does. The log has `The power button was pressed`.
- [ ] After `reg set 'system/power/power button' = nothing` a press is in the
      log with what keeps it from doing anything, and the machine stays on.
      `reg rm 'system/power/power button'` brings it back.

Another size of the screen (nobody has tried it anywhere but in QEMU; the machine of
`cargo xtask vmware`, and one of VirtualBox with each of its three graphics controllers)

- [ ] `dmesg` has `Started display driver (VMware SVGA II, ...)`; with VBoxSVGA and VBoxVGA it is
      `Bochs display`.
- [ ] Settings, *Display*, 1024x768: the window of the virtual machine gets that size, the picture is
      whole and sharp, the question is in the middle and counts down. No answer: after 15 seconds
      the old size is back, and every window is where it was.
- [ ] The same once more, with the pointer in all four corners, the Menu, and *Keep*.
- [ ] A window moved about quickly, and something typed into the Command Prompt: nothing old stays on
      the screen, nothing is missing at the lower and the right edge.
- [ ] One window maximized, another in the right half (system key and Right), 1920x1080, *Keep*: both
      fill what they should. After a restart the size is there.
- [ ] The largest size of the list; if it is larger than the monitor, wait for the way back.
- [ ] Full screen and back, the virtual machine suspended and resumed: the picture is right, and another
      change works.
- [ ] Locked and unlocked, signed out and in: all in the size that was kept. The shutdown says `Stopped
      display driver`.
- [ ] On a real computer *Display* says that the size counts from the next start, and so it does.

Sound (a machine with Intel HD Audio, which VMware calls *HD Audio*; for QEMU
see "Running in QEMU" in the README)

- [ ] The boot log has `Detected sound controller at ...`, lines about its
      codec, and `Started sound (...)`, before the desktop.
- [ ] `/samples/beep.app` plays the A that instruments are tuned by, for half a
      second, from both sides; `/samples/beep.app 440 10000` in two Command
      Prompts, the second with 1000 for the height: both are heard, without a
      crackle, also while windows are moved.
- [ ] The loudspeaker beside the clock while it plays: a click opens the panel;
      the slider, the wheel over the sign, and `M`: quieter, louder and silent,
      at once and without a click in the sound. After a restart it is as loud as
      it was.
- [ ] The keys for louder, softer and silent, if the keyboard has them and the
      host passes them on: the volume shows for two seconds above the taskbar,
      with a short tick, and Notepad in front can be typed into all the while.
- [ ] `/samples/beep.app list` in a second Command Prompt names the programs
      that play. The Task Manager has the task `sound` the whole time, and it
      uses nothing of the processor some seconds after the last one has ended.
- [ ] Shut down while something plays: it stops, and the log has `Stopped sound
      (... played, ran dry 0 times)`.

Printers (one on the network of the machine: a real one, or a system in between
that shares its own over IPP)

- [ ] Settings, "Printers", "Add a printer..." and its address, as it stands on
      the printer or in its own menu: it says what it is, and is in the list.
      An address where nothing is, and that of a router: a sentence each.
- [ ] "Print a test page": one page with the frame whole on all four sides and
      the colours in their order.
- [ ] Notepad, Ctrl+P: the printer is below "Save as PDF" and offers copies,
      both sides and colour if it has them. The window that shows how far it is
      stays until the paper is out; Notepad can be closed meanwhile.
- [ ] The paper taken out before a document of several pages: the window says
      so, and goes on when there is some. Another document given up with
      "Cancel": the printer stops, and has no job left.
- [ ] A PDF in the PDF Viewer, all of it and two pages of it.
- [ ] The printer removed from the list: Notepad does not offer it any more.

Installing DuffOS (a machine with the ISO image in its CD drive and an empty
disk of 1 GB or more; see "Installing DuffOS" in the README)

- [ ] The icon "Install DuffOS" on the desktop, and the same in the Menu. The
      list has the disk, with its name and size and "empty", and the CD is not
      in it.
- [ ] "Use the whole disk", the plan, which says what will be done, and the
      button, which stays grey until the box is ticked. The panel that asks
      once more has the keyboard on "Cancel"; that leaves everything as it was.
- [ ] Once more to the end, with Notepad open beside it, which goes on as
      usual. Then the CD out and "Restart now": DuffOS starts from the disk,
      and what is saved there is still there after another restart.
- [ ] From the CD again: the disk is described as one with DuffOS, and "Repair
      the DuffOS that is there" can be chosen. A file that was saved before is
      there after it.
- [ ] A second machine, in which another system is installed that leaves some
      gigabytes free: "Install beside what is there", with the slider and with
      "Another place" if there is one. Both systems start afterwards, the other
      one also from the list that shows for five seconds. **With a copy of that
      machine.**
- [ ] "Cancel" while the files are copied: the installation waits while it
      asks. In the other system nothing is missing.
- [ ] A disk of 6 GB or more: the plan has a third partition, for memory that is not
      in use for a while. Started from it, the log has a line `Started swap (...)`, and
      "About" says how much there is. On a machine with 512 MB, Pictures
      with large photographs, twice: the Task Manager shows swap in use, and
      everything goes on.
- [ ] With "Use FAT32, so that other systems can read the files" ticked, the other
      system shows the volume of DuffOS and reads what is on it.

The first start (the machine that DuffOS was installed on a moment ago; an image asks
nothing)

- [ ] *Welcome* opens in the middle of the screen, before the icons. Another
      language: the window speaks it at once. A keyboard, and the keys tried in the
      field; the place, with the time that the clock will show; an account, with the
      panel for the password; the name of the computer, made from that of the user;
      light or dark, at once.
- [ ] *Later*, or the button that closes the window: the icons come, and after a
      restart it asks again, with what was chosen before. *Start* on the last page:
      it never asks again.

Backup (a machine with a second disk, or a stick)

- [ ] In the Menu, *Backup*: the disk chosen behind *Disk*, **Back up now**. A file
      in Documents changed, and once more: the second backup takes little room.
- [ ] A backup opened with Enter, the older file marked, *Restore...*: it asks, with
      the size and the time of both. *Keep both* leaves two.
- [ ] The clock set one day on, and a restart: a notice says that a backup was made.
      The same with the disk taken out: a notice says that it is not there, once.
- [ ] The disk in another computer: in the folder `DuffOS Backup` the text files in
      `snapshots` can be read, and those pieces in `objects` whose name ends with
      `.gz` are unpacked by `gzip`. The others are as they were in the file.

Disks (a machine with a second disk that may be lost)

- [ ] It is in the Menu. The new disk is at the left, with its size, and all of it is
      free. *Whole disk*, *New partition table...* wants a word typed; then *New...*
      twice, one with FAT32 and one with DuffFS, whose size is dragged. Both show
      under "Computer" in the File Explorer, and files can be put on them.
- [ ] One formatted once more, one deleted: each question names what goes. The disk
      DuffOS runs from has nothing that can be pressed, and says why.
- [ ] *Make an image of this disk...* of a stick of 128 MB or so, and *Write an image
      to this disk...* of another one: afterwards the second has the same on it.
- [ ] Another system looks at the disk: its tools find nothing wrong with the table,
      and it reads the volume with FAT32.

Whose files are whose (a volume with DuffFS and two users)

- [ ] *Properties* of a file of one's own says who can do what. A text in
      `/Home/Documents` protected from being changed: Notepad cannot save it, and says
      why.
- [ ] A text that Anna saves in `/tmp`: Bruno reads it and changes it. She takes the
      tick at *Others can change it* away (*Properties*, *Rights...*): he reads it
      and cannot save it. The one at *Others can read it* as well: he cannot open
      it. `rights /tmp/<name>` at the prompt shows the same in letters each time.

A package that somebody has signed

- [ ] A key made with `cargo xtask keygen`, a package of `target/packages` in
      the folder of the programs signed with it (`cargo xtask sign`), and
      brought to the machine, by `curl -o` or on a stick: the Installer says
      "somebody unknown" with the fingerprint that `keygen` had named, and
      offers "Trust this maker from now on". With a name given, the next
      package of the same maker comes with that name.
- [ ] The same package without its signature, over the installed one: refused.
      Settings takes the program off, and then it can be installed.
- [ ] One byte of a signed package changed: refused, whoever made it.

Sticks (a machine with a USB controller, as `cargo xtask vmware --usb` writes
it, and a stick of the host handed to it, or a second disk on USB)

- [ ] Plugged in: a notice says that it was opened, a click on it shows its
      files, and `disks` at the prompt has it with its size.
- [ ] A folder copied to it, `eject` with its name, "can be taken out now", and
      pulled out: no other notice comes. Another computer reads the folder.
- [ ] Pulled out while a large file is copied to it: whoever copies says why it
      stopped, and a notice says that something may be missing. Plugged in
      again, it is checked, and what was there before is there.
- [ ] Files cut on the stick and pasted into Documents: they are here and no
      longer there. One of the stick deleted: the File Explorer asks first, and
      says that it does not go to the Recycle Bin.
- [ ] "Computer" in the File Explorer: a card for each disk, with its bar and
      the room that is left, and with the reason where one is not open. A click
      on such a card opens it, or says why not.
- [ ] A folder dragged from Documents to the stick has a plus beside the
      pointer and is copied; with Shift held there is no plus, and it is moved.
      Let go on the card of the stick it is on its top.
- [ ] The picture at the right edge of the card: its hint, and "STICK can be
      taken out now.". The card is gone, and there again when the stick was
      pulled out and plugged in.
- [ ] "Check..." in the menu of the card, "Hide", and the card shows how far it
      is. What was found is said by itself.
- [ ] The stick pulled out while a window shows a folder of it, while Notepad
      has a changed text of it, and while a panel for saving shows it: the
      window goes back to the disks, and saving the text says why not and
      offers another place.
- [ ] The switch in Settings, "System", off: a stick is found and not opened,
      until `disks -o` with its name.

Users

- [ ] Settings, "Users", "Create a user...", Anna: the panel of the system, not
      the window of Settings, asks for a password twice. Everything goes on as
      before, with the same files in `/Home`, and the Menu has "Lock" and "Sign
      out".
- [ ] The Windows key with L: the lock, with nothing of the windows to be seen.
      No key gets anywhere but to the panel: Alt+Tab, Alt+F4, the Windows key.
      A wrong password is refused in words, and after three of them each one
      takes longer. The right one brings everything back as it was. (A virtual
      machine may leave that key to the host; the Menu has the same.) With
      "Lock after..." and five minutes of doing nothing the lock comes by
      itself.
- [ ] After a restart: the panel comes before the desktop, and with the right
      password the desktop is there with its icons. "Restart" and "Shut down"
      on the panel work without one.
- [ ] "Create..." and Bruno, who is no administrator: it asks for Anna's
      password first. "Sign out" with something in a Notepad that is not saved
      asks about it. Bruno signs in: an empty home, the colours that the
      computer had before it had users, no window of Anna's and nothing to
      paste. `ls /Users/anna` is refused.
- [ ] What Bruno changes in "Appearance" is not to be seen when Anna signs in
      again.
- [ ] As Bruno, a size of the screen in Settings, a package in the Installer, a
      file put into `/docs` with the File Explorer, `admin` at the prompt: each
      asks for an administrator in the panel, with the reason in words. Escape:
      nothing has changed. Anna's password: it is done, and this one program
      does not ask again until it is closed.
- [ ] "Remove..." for Bruno, his files kept; then for Anna, the last one: the
      computer asks nobody any more, and all files are in `/Home`, those of
      Bruno in a folder below Documents.

An installed system

*Install DuffOS* makes such a disk (see above), and the first items are for
that. One with an update on it that waits for its first start comes from the
tests: `cargo xtask script` with a file of two lines, `option media target` and
`option target-disk 600 setup`, makes `build/target.img`, starts a machine
without a window from it and ends it at once. Put that file into a folder as
`duffos.img`, with a copy of `run.sh` or `run.ps1` from `packaging/qemu` beside
it: the copy starts it in a window, and what is written to the disk stays from
one start to the next. (This way is taken from the source of the tools; nobody
has gone it.)

- [ ] The first start has `Options of this start: duffos manager ...` in its log
      and, ten seconds after the desktop, `This start counts as good`. Nothing
      else tells it from a start of the image.
- [ ] F8 or the space bar while it starts: the list. *Safe mode* from it works,
      and the start after that is the usual one.
- [ ] `reboot safe`, `reboot choices` and `reboot firmware` at the prompt: each
      does what it says, without a key held down, and the start after it is the
      usual one. The machine switched off in the middle of the start in safe
      mode: the next one is not in safe mode.
- [ ] The machine switched off twice before the desktop is there: the third
      start shows the list by itself and says why.
- [ ] With a third line in that file, `option boot-files update test-mirror`,
      the disk has an update on it that waits. The first start is one of this
      version, which has a `.1` behind it; ten seconds after the desktop a
      notice says that it is used from now on, and "About" in Settings names
      both versions.
- [ ] F8 then, and the version before: it starts, with its own programs, and the
      start after that is one of the newer version again. The same with `reboot
      previous`, and with *The version before* on the page "Start".
- [ ] The same with `option boot-files update fails-at-start,test-mirror` and
      `option boot-options fails=panic`: the computer restarts by itself, the
      version before is there, and a notice says what happened.
- [ ] The machine switched off in the middle of the first start of an update, at
      as many different moments as one likes: the start after that works, and
      `cat /System/Apps/version.txt` names the version that "About" names.

Recovery (an installed system)

- [ ] `reboot recovery` at the prompt, or *Recovery* from the list that F8 shows: one
      window in place of the icons, with safe mode around it. What is grey says why.
      "Restart" leads to the usual start.
- [ ] *Check the disk*, "Restart now": a notice after the start, and a report behind a
      click on it.
- [ ] *Repair the start*: it says what was missing, or that nothing was.
- [ ] *Put the settings back*, after another colour and another size of the screen were
      chosen: both are as on a new system, the programs that were installed are still
      there, and the old files are in a folder that the last sentence names.
- [ ] On a computer with users it asks who one is, first, and somebody who is no
      administrator for the password of one.

A new version from a file (needs a build that knows whoever has signed the
file: see "Keys of whoever publishes DuffOS" in the README; with a build for
tests that is the key of the tests)

- [ ] `cargo xtask update-file` of a later version, signed, on the volume or on
      a stick: opened in the File Explorer, *Programs and Updates* says what it is and
      whose, writes it with a bar, and offers "Restart now". `/System/Apps/update.app`
      with its path at the Command Prompt does the same in words.
- [ ] After the restart it is the new version, a notice says so after ten
      seconds, and "About" names both. The boot manager can start the one
      before, unless that is older than 0.7.0 and the volume has DuffFS.
- [ ] "Go back..." in the window: the next start is the version before, with its
      programs, and the window there offers the way to the newer one.
- [ ] The machine switched off while the file is written: the version that ran
      starts, and the same file is taken afterwards.
- [ ] The same file in an ordinary build without keys, and one that nobody has
      signed: refused, each in a sentence.

A catalogue (a folder with packages, the list that `cargo xtask catalogue` makes of
it with a key, and any web server for that folder; a build that knows the key)

- [ ] `reg set system/update/source =` and its address (the README has all of it under
      "A catalogue on the network"): the page "Programs" has the list. One is
      installed, and starts.
- [ ] The cable out in the middle of a download, and the server switched off: a sentence
      each, and nothing is half installed. "Install" once more goes on.

The two file systems (the image has DuffFS; `cargo xtask vmware --file-system fat32`
makes one with FAT32. `cargo xtask run` would make the disk anew for every start)

- [ ] The log has `Mounted DuffFS volume "DUFFOS" as /`.
- [ ] A long copy, and the machine switched off in the middle of it: the next
      start completes what is in the journal, checks nothing, and takes no
      longer than others.
- [ ] After that, with the machine off, `cargo xtask volume check
      build/vmware/DuffOS-flat.vmdk` finds nothing.
- [ ] With FAT32 the log says `Mounted FAT32 volume "DUFFOS" as /` and `Rights of files
      are not kept on /`, and everything above works as well, but for those.

Panic screen (needs `cargo xtask vmware --features crash-test`)

- [ ] `crash` shows a full-screen report: reason, location, task, registers,
      and the same text on the serial port. The last lines say that the report
      was saved. The machine stays halted.
- [ ] Switched off and on again: a notification says that DuffOS had stopped,
      and `cat /System/Logs/failure.txt` shows the report. The same after
      `crash fault`, `crash stack`, `crash disk` and `crash writing`; the one
      before is `failure-1.txt` each time.

Live system (a machine with the ISO image in its CD drive and no disk; see
"From the ISO image" in the README)

- [ ] The boot log has `Loaded live image from the boot volume` and
      `Registered live image as disk 0 (RAM disk, ...)`, and no line that
      starts with `[FAILED]` or `[ WARN ]`.
- [ ] The desktop, the command prompt and the file explorer work as above.
- [ ] `echo test > /tmp/a.txt`, then `reboot`: after the restart
      `cat /tmp/a.txt` says that there is no such file.
- [ ] `shutdown` ends with `Stopped disk 0 (RAM disk; its contents are not
      kept)` and `Powering off`, and the machine turns off.

USB (a machine written by `cargo xtask vmware --usb`; see "With a USB
controller" in the README)

- [ ] The boot log has `Initialized USB controller`, `Detected USB disk on
      port 1 as disk 0`, `Started storage driver (USB, 1 disk)` and `Started
      USB keyboard driver`. VMware's two hubs should have a line `Started
      USB hub on port ...` each now; DuffOS could not use them when it was
      last started there, and warned about them. No line starts with
      `[FAILED]`.
- [ ] Typing works, Caps Lock included.
- [ ] `echo test > /tmp/a.txt`, then `reboot`: after the restart
      `cat /tmp/a.txt` shows the text.
- [ ] `shutdown` ends with `Stopped disk 0 (VMware Virtual Storage on USB
      port 1; write cache flushed, stopped)`, `Stopped USB controller` and
      `Powering off`.
- [ ] The boot log has `Started USB tablet driver` for VMware's USB mouse, and
      the pointer follows the mouse and is where that of the host is. (This
      item has never been ticked: see section 7.)

Network (a machine with an Intel network adapter on a network with a DHCP
server: VMware's NAT, which `cargo xtask vmware` sets, or QEMU's own
network, which `cargo xtask run` sets)

- [ ] The boot log has `Found network adapter at ... (Intel 82574L Gigabit
      Ethernet ..., MAC ...)`, `Routed the interrupt of the network adapter
      at ... (MSI, ...)`, `Started network adapter (... interrupts by MSI)`,
      `Started network (smoltcp 0.14.0; computer name duffos; address from
      DHCP)`, `Network link is up`, `Got an address from DHCP (...)` and
      `Set the clock from the network (...)`, in this order, before the
      desktop. None of them is a `[ WARN ]` or a `[FAILED]`.
- [ ] The sign beside the clock shows a cable that is in; with the pointer
      on it, "Connected:" and the address the log named.
- [ ] `ipconfig /all` shows the adapter, its MAC address, the address, the
      mask, the gateway, the name server, the lease and where the time
      comes from.
- [ ] `ping` with the address of the gateway: four answers and their sum.
- [ ] The firewall, with a program that is none of DuffOS: `cp /samples/knock.app /Home/mine.app`,
      `echo . >> /Home/mine.app`, then `/Home/mine.app tcp example.com 80 hello`. The question names
      `example.com` and port 80; *No*, and the program says that the firewall does not let it. In
      Settings, page *Firewall*, *Kept out*: *Allow*, and the same line gets through.
- [ ] `/Home/mine.app listen 5000` and *Only from my home network*: DuffOS asks whether this network is at home.
      With *Public*, another computer in the network gets no answer from this one, neither to a ping nor at port
      5000. With the switch *Home network* on, it gets both. (DuffOS was never in a real network with a firewall.)
- [ ] In a network whose provider gives IPv6: `ipconfig` has lines that begin with `IPv6`, with the network that other computers there
      have too; `ipconfig /all` names the router and a name server; from another computer at home `ping -6` with this
      address gets an answer, and from a telephone in the network of its provider none; after a restart the address
      is the same. `ping` and `curl` to a name that has both kinds, then `netstat`: the connection is one of IPv6. Settings,
      *Network*, shows the address. (DuffOS was never in such a network.)
- [ ] `nslookup example.com` gives addresses, and `ping example.com` names
      one of them (whether it answers depends on the network).
- [ ] `curl http://example.com/` prints a page, and so does
      `curl https://example.com/`. Ten well-known sites with `https`, and
      `curl -I` for the head alone. `https://expired.badssl.com/`,
      `wrong.host.badssl.com`, `self-signed.badssl.com` and
      `untrusted-root.badssl.com` are refused, each with what is wrong. (DuffOS
      has never spoken to a server of the internet over HTTPS.)
- [ ] `curl -o /tmp/file <address of a large file>`, the cable out in the
      middle of it and in again: `curl -C -o /tmp/file` with the same address
      goes on from there.
- [ ] The clock of the taskbar shows the time of the place.
- [ ] In the settings of the virtual machine, untick "Connected" for the
      network adapter: the log has `Network cable is out (gave up ...)`,
      the sign changes, and `ping` says that the cable is not connected.
      Ticked again: `Network cable is in`, and a line with the address.
- [ ] Settings, page "Network": three groups, Connection, Address and
      This computer, with what `ipconfig` showed. "Renew", beside the
      lease, says which server gave which address. With the switch off,
      the four values become fields in their places and "Renew" becomes
      "Apply"; an address typed into the first field and Enter: the log
      has `Set the address by hand`; the switch on again brings the
      address of the server back. A name with a - at its end is refused
      beside the heading "This computer".
- [ ] `ipconfig /release`, then `ipconfig`: no address, and how to get
      one; `ipconfig /renew`: the address again.
- [ ] The Task Manager shows the network in its fourth box; the amounts
      grow while `curl` fetches something.
- [ ] `/samples/knock.app random` shows two rows of numbers, and others the
      next time; `/samples/knock.app time` says what time it is in universal
      time.
- [ ] Shut down: the log has `Stopped network (...)` and `Stopped network
      adapter at ...` after the programs and before the input.
- [ ] A machine without a network adapter (taken out in its settings):
      the log has one line, `No network adapter found; the network is not
      used`, no warning, and `ipconfig` says the same in a sentence.

The network part was gone through on 10 December 2026 twice, by scripts
and the keyboard, with a test build (`test-mirror,start-windows`):

- in VMware Workstation 26 with the machine of `cargo xtask vmware`
  (`e1000e` on NAT): the five lines of the boot log in their order,
  with 192.168.36.130 from 192.168.36.254 (a lease of 30 minutes) and
  the time from a server of `pool.ntp.org`; `ipconfig /all`; four
  pings to the gateway, 192.168.36.2, which `arp` then lists; `nslookup
  example.com` (two addresses); two pings to `example.com`; `curl` with
  its page, on the screen and into `/tmp/page.html` (577 bytes), and
  with `https`, which it refuses; `netstat`; `ipconfig /release`,
  `ipconfig` and `ipconfig /renew`, with the sign of the taskbar
  following; the shutdown with `Stopped network` and `Stopped network
  adapter at 03:00.0`. Not done there, because `vmcli` has no mouse and
  no switch for the cable: the sign and the page of Settings by the
  mouse, the cable pulled, the Task Manager, an address by hand;
- in QEMU, on its own network left open (`cargo xtask script` with the
  options `cargo xtask run` gives, `build/scratch/open-network.txt`):
  the address 10.0.2.15 with gateway 10.0.2.2 and name server 10.0.2.3,
  the time from `pool.ntp.org`, `nslookup` and two pings with
  `example.com`, two pings to 10.0.2.2, `curl` with the page, into a
  file and with `https`.

That was with DuffOS 0.6.0, whose adapter did not interrupt and whose `curl`
had no HTTPS. The items about interrupts, random numbers, universal time and
encrypted addresses are of phase 7, and nobody has gone through them in
VMware.

What the scenarios do on the network of the lab (the cable, the switch,
the address by hand, the page of Settings, the Task Manager) was not
repeated by hand.

On VMware Workstation 26 the list was gone through with the disk image
while DuffOS was written. For the release files, less was repeated, and
with the files as `cargo xtask dist` builds them on the development
machine (the published ones are built by the CI from the same sources, and
the CI has no VMware): the virtual machine as it is packaged was started, a
file was written and read, and it was shut down, started again and
restarted, with the file still there; and the "Live system" part was gone
through with the ISO image on a machine with 128 MB of memory. Both through
VMware's command-line tools, so without the mouse, and both once more after
the build tool began to correct the folders `fatfs` writes.

With the desktop of phase 2 (windows, a taskbar, Notepad, the new File
Explorer) the keyboard items of "Desktop", "Notepad", "File explorer" and
"Shutdown" were gone through on VMware Workstation 26, again through the
command-line tools and with a test build that copies what the programs
show to the serial port: the Menu with Ctrl+Esc; Notepad typed into and
saved under a new name; a second Notepad opened from the Command Prompt
and closed with Alt+F4; Alt+Tab and Shift+Alt+Tab; a folder opened in the
File Explorer, a search by typing, a file renamed, its properties; a line
copied in Notepad and pasted onto the command line; the question about
unsaved work at shutdown, called off and then answered with "Don't save";
Restart from the Menu with the saved file still there afterwards; Shut
down from the Menu. The virtual machine as `cargo xtask dist` packages it
was unpacked from its zip file and started once: a text saved from
Notepad, read back at the Command Prompt, shutdown from the Menu. The
items that need the mouse were not gone through there (see section 7),
and the "Live system" and "Panic screen" parts were not repeated.

With phase 3 (Task Manager, one taskbar button per program, screen sizes,
Settings, icons on the desktop) the keyboard items of "Settings" and "Task
Manager" were gone through on VMware Workstation 26, the same way, with a
build that has the test features `test-mirror` and `crash-test`: the boot
log names 24 sizes, from 640x480 to 2048x1536, and says that the firmware
passes on no EDID; Ctrl+Shift+Esc opens the Task Manager; a Command Prompt
stalled with `crash stall` is shown as not responding and is ended by
force; two Notepads share a button; in Settings the buttons of the
taskbar, the date, the icons and the colour change at once; 1920x1080
chosen in the list and "Restart now" bring the system back at that size
with everything else as it was set; "Automatic" and another restart bring
1280x800 back; Shut down from the Menu. The items that need the pointer
(the small pictures of the windows, the icons on the desktop) were not
gone through there.

With phase 4 (programs outside the kernel, the registry, kinds of files,
the Installer) the keyboard items of "Programs" and "Installing" were
gone through on VMware Workstation 26, the same way, with a build that
has `test-mirror` and `crash-test`, milestone by milestone: the test of
user space in the boot log; `hello.app` and one mode of `faults.app`;
`reg` on an empty registry, values set and taken away; `crash program`
at a Command Prompt, which took that window alone with it; Peek put into
the Menu by a key and started from there; a text file opened in Notepad,
the chooser for `data.xyz` with the box ticked, `fake.app` refused; Clock
installed from its package with Enter in the File Explorer, started from
the Menu, replaced by the newer version, taken off in Settings while its
window was open (it went on showing the time until it was closed), and
the registry empty of it afterwards. What needs the pointer there (a double
click on a package or a program, "Open with" from the menu of a file,
the button "Uninstall") was done with Enter, the chooser that an unknown
ending brings, and the Delete key instead; with the mouse it ran in QEMU
only.

With phase 5 (a start with no window, the icons of the desktop as files)
the keyboard items of "The desktop" were gone through on VMware
Workstation 26, the same way, with a build that has `test-mirror`,
milestone by milestone: the lines of the boot log for a start without a
window; a Command Prompt from the Menu, `echo` and `ls /Home` in it; the
arrow keys down the icons, each marked in turn; Enter on "Notepad", on
"Command Prompt" (`ls /Home/Desktop` listed the seven shortcuts) and on
"Computer", which opened the File Explorer on `/`; Ctrl+Alt+D with a
window open, three times, each of which put it away and left the keyboard
on the icons, and a fourth time, which brought the last window back;
three icons chosen with Shift and Down and moved with Alt and the arrow
keys, two columns to the left and one cell down; Restart from the Menu,
after which the log names the same cells for them; a folder made with
Ctrl+Shift+N, named "Box" in place and opened with Enter in the File
Explorer; for the Recycle Bin, such a folder deleted with Delete ("binned
/Home/Desktop/Box", "the Recycle Bin holds something") and `Welcome.txt`
deleted the same way in the File Explorer; Enter on the icon of the bin,
whose list names both and where they were ("/System/Recycle: 2 items");
Shift+F10 and "Restore" on the text, which is in `/Home/Documents` again;
Shift+F10 on the icon of the bin, "Empty the Recycle Bin..." and Enter on
"Empty" ("Emptied the Recycle Bin: 1 thing is gone."); for the shortcuts
of programs, Clock installed from its package with Enter in the File
Explorer and the box of the Installer left ticked ("put clock on the
desktop as Clock.link", eight icons, the eighth with a picture of its
own); the letter C pressed until "Clock" was marked, and Enter, which
started the program; Clock taken off on the page "Apps" of Settings with
Delete, whose question says that its shortcut on the desktop goes too
("took off the desktop: Clock.link", seven icons again); Shut down from
the Menu, with three programs running and, other times, with one or none.
What needs the pointer there (a click and a double click on an icon, the
menu of the right button on an icon and on the background, the frame,
dragging, a drop on the bin, a click on the box of the Installer,
"Shortcut on the desktop" and "Paste shortcut" from their menus) ran in
QEMU only.

When dragging from one window to another was built (milestone 6 of phase
5), the machine was started once more on VMware Workstation 26, the same
way: the letter D and Enter on the desktop opened "Documents" in the File
Explorer; End marked `Welcome.txt`, Ctrl+X cut it ("Welcome.txt moves to
where you paste it."), Ctrl+Alt+D put the window away, and Ctrl+V on the
desktop moved the file there ("pasted Welcome.txt into /Home/Desktop",
eight icons, the eighth at cell 0.7, and one item left in the folder);
Shut down from the Menu, and the machine was off. No line of the log
failed. That shows that the system starts, works and turns off there with
the kernel's new code for the mouse in it, and nothing more: nothing was
dragged in VMware, because nothing but a hand moves the pointer there.

When the USB drivers were added, the "USB" part was gone through on VMware
Workstation 26 with the machine `cargo xtask vmware --usb` writes, again
through the command-line tools: all items but the last. Before that, with a
test build that copies what the command prompt shows to the serial port,
files of 220 KB, 880 KB and 3.5 MB were written to the USB disk there, read
back after a restart and removed; and a build that counted the reports of
the USB keyboard showed that VMware sends what is typed through that
keyboard, not through the PS/2 one that the machine also has. The machine
without a USB controller was started once more with the same kernel (boot,
a file written and read, shutdown). A machine with the three USB
controllers that VMware's settings dialog adds was started once as well;
its log is described in the README.

The parts "Archives", "Pictures", "PDF documents", "Player", "Calculator",
"Sound", "Printers", "Installing DuffOS", "A package that somebody has signed",
"Sticks", "Users", "An installed system", "A new version from a file", "What a
program may do", "The first start", "Backup", "Disks", "Whose files are whose",
"Recovery", "A catalogue" and "The two file systems" are new since then, and so is what "Italian" says about the
Command
Prompt and the Task Manager, what "Notepad" says about printing, what
"Settings" says about the sound, the power, the system and summer time, what "Task Manager"
says about memory that runs out and what "Shutdown" says about the power
button. Nobody has gone through them, in VMware or anywhere else. What they ask
for ran in scenarios, but for documents, photographs and music from elsewhere,
for paper, and for another system that is not one of the tests.
