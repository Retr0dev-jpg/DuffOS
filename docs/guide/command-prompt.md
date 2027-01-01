# Command prompt

**Command Prompt**

| Command | What it does |
|---------|--------------|
| `help [command]` | lists the commands, or says more about one. `rm` and the commands for files and text say the same themselves: `sort --help` |
| `ls [path]` | lists a folder (folders first, then files with their sizes) |
| `cd [path]` | changes the current folder; alone it goes to `/` |
| `pwd` | prints the current folder |
| `cat <file>...` | prints files |
| `mkdir <folder>...` | creates folders |
| `rm [-rf] <path>...` | removes files and empty folders; with `-r` whole folders, and then it asks at the prompt whether that is meant, unless there is an `-f`. What is removed is gone, and not in the Recycle Bin |
| `sync [path]` | waits until every change is safe on the disks, or on the one that the path leads to; without it the system sees to that by itself a moment later (see [Drivers and services](../internals/drivers.md)) |
| `disks [-a] [-o <name>]` | lists the volumes there are, and opens one (see **Sticks and other disks** above) |
| `eject <name>...` | closes a volume, so that its disk can be taken out |
| `check [--repair] <name>` | reads a whole volume and says what is damaged on it, and what a repair would do; with `--repair` it is repaired |
| `rights [-r] [-o <rights>] [-a <rights>] [-u <user>] <path>...` | shows whose files are and what the owner and all others can do with them (`rw r-  Anna  plan.txt`), or changes it: `-o r` leaves the owner the right to read alone, `-a -` takes everything from the others, `-r` goes through what is in a folder, `-u` gives it to somebody else, which takes an administrator |
| `admin` | on a computer with [users](users.md): has an administrator asked, and what is typed into this window may then change what is everybody's until the window is closed: `admin && rm /docs/old.txt`. Programs that are started from it ask for themselves |
| `uninstall [-f] <program>...` | takes a program off that was installed, by its name or its id. It names the programs that need it and asks first; with `-f` it does it at once |
| `echo [text]` | prints text |
| `notepad [file]` | opens Notepad, with the file if one is named |
| `clear` | clears the window |
| `dmesg` | prints the kernel log, boot messages included |
| `reg [key]` | shows what the registry holds at or below a key; `reg set key = value` stores a value, `reg rm key` takes it away (see [The registry](registry.md#the-registry)) |
| `ipconfig [/all]` | shows the network: the adapter, how it stands, the address, the mask, the gateway and the name servers; with `/all` also the address of the adapter on the cable (MAC), the speed, who gave the address and for how long, where the time comes from, and what was sent and received |
| `ipconfig /renew`, `ipconfig /release` | asks the DHCP server for the address anew; gives the address back, after which the computer has none until it is renewed |
| `ping [-n <count>] [-t] <name or address>` | asks a computer whether it answers, four times, `<count>` times, or with `-t` until Ctrl+C, and says how long each answer took |
| `nslookup <name>` | asks the name servers for the addresses of a name |
| `arp [-a]` | lists the machines that were heard on the cable, each with its MAC address |
| `netstat` | lists the sockets the programs have open: kind, both ends, state, program |
| `firewall` | who goes where on the network, and what was kept out; changes the mode, and says whether the network is at home (see [Firewall](firewall.md)) |
| `curl [-I] [-C] [-o <file>] <address>` | fetches what an `http://` or `https://` address names and prints it, or writes it into the file. It goes along when the server names another address, up to five times, but never from an encrypted one to one that is not. Until all of a file is there it is called `<file>.part`; `-C` goes on with one that was cut off. `-I` shows what the server says about the thing, and not the thing. `curl` is a program of its own, `/System/Apps/curl.app` |
| `cp [-rinv] <path>... <to>`, `mv [-inv] <path>... <to>` | copies files, with `-r` folders with everything in them; gives them another name or another place. A file that takes the place of another one does so in one step, when it is whole; a folder is never replaced. `mv` to another volume copies first, and removes a thing only when the copy is safe on the other disk |
| `calc [-d] <term>` | works out a term: `calc '2 * (3 + 4)'`. It has the functions of the Calculator and its fifty digits; angles are in radians here, and with `-d` in degrees |
| `touch`, `find`, `grep`, `head`, `tail`, `sort`, `uniq`, `wc`, `tee`, `basename`, `dirname`, `printf`, `seq`, `date`, `sleep`, `which`, `type` | the usual commands for files and text, with the letters they have on other systems such as Linux; `help find` says what `find` can do |
| `zip <archive> <path>...`, `unzip [-l] <archive> [-d <folder>]` | puts files and folders into a ZIP archive, and takes all of it out, into the current folder or another one; `-l` only lists it. The program Archive does it, without a window. A file that is there already stays as it is, and is named |
| `/samples/hello.app [words]` | a first word that ends with `.app`, or that has a `/` in it, names a program: it is started in the folder of the prompt, with the words after it; what it writes appears here, or goes to the file after `>` |
| `power [/brightness <0 to 100>]` | shows the battery, what it still holds and how long it lasts, the brightness and the temperature; sets the brightness of the screen |
| `reboot [safe\|recovery\|check\|choices\|previous\|firmware]` | shuts down and restarts the computer; a word says what the start after that does, and only that one: safe mode, [Recovery](safe-mode-and-recovery.md#recovery), a check of the disk, the choices, the version before, or the settings of the computer (see [The next start](starting.md#the-next-start)) |
| `shutdown` | shuts down and turns the computer off |

`> file` after a command writes its output to a file, `>> file` appends it:
`echo hello > note.txt`, `dmesg > boot.log`, `cat a b > both`. Names with
blanks go in quotes. Paths use `/`; `.` and `..` work, and `~` is `/Home`.

**The language of the prompt** is that of `sh` on other systems: several
commands in a line (`;`, `&&`, `||`, brackets), what one writes as what the
next one reads (`|`), patterns for the names of files (`*.txt`), variables,
sums, `if`, `for`, `while`, `case`, functions, and `trap` for what is to happen
at the end. A line that is not finished goes on at the prompt `>`.

```
/> sort names.txt | uniq -c | sort -rn | head -n 3
/> for file in *.log; do echo "== $file"; tail -n 2 "$file"; done
/> find /Home -name '*.txt' -size +1M
```

* **A script** is a text file with such lines. Its name ends in `.sh`, or it
  begins with `#!`, and it is started like a program: `hello.sh Anna`. What it
  changes, such as the folder and the variables, stays with it; `. hello.sh`
  runs the lines in the prompt itself. `/Home/.profile`, if there is one, runs
  whenever a prompt begins.
* `/System/Apps/prompt.app hello.sh Anna` runs a script in a window of its own,
  and `prompt.app -c "ls; pwd"` commands.
* `echo $?` says how the last command ended: 0 for well, 1 for not, 2 for a
  command that was called the wrong way, 126 and 127 for a program that could
  not be started, 130 after Ctrl+C.
* **Programs in a pipeline run at the same time**, and what one writes the next
  one reads: `first.app | second.app | sort > file`. The commands of the shell
  between them run one after the other, in their turn; what waits for one is
  kept in memory, 16 MiB at the most. `<` gives a program a file to read. One
  that writes for nobody any more is ended.
* **`&` at the end of a line leaves programs running in the background**, and the
  prompt is there again: `curl http://machine/file > file &`. `jobs` lists them,
  `fg` brings one to the front, `wait` waits for them, and `kill %1` ends one. When
  one is over a line says so before the next prompt. Ctrl+C is for what is in front
  only. Commands of the shell cannot run there.
* A program that asks something can be answered: a line is typed for it as one is for
  the prompt, and Ctrl+D says that no more comes.
* `export NAME=value` is for programs too, and `env NAME=value program.app` starts one
  with a variable that nothing else gets.
* An installed program is started by its short name, from any folder: `clock`.
* Names of files are compared without regard to large and small letters, as the
  volume does.
* **What a command tells the user is in the language of the system**: help,
  questions, reports, and what went wrong. What a command finds is the same in
  every language, so that a script does the same everywhere: the names of the
  commands and their letters, numbers with a point, and what `ls`, `cat`,
  `reg`, `set` and `wc` print, and `netstat` below its headings. A question of
  yes or no takes `y` in every language.

`/docs/shell.txt` on the volume has all of it, with examples and with what
differs from other systems.

Keys: Up and Down recall commands; Left, Right, Home, End, Backspace and
Delete edit the line; Page Up, Page Down and the mouse wheel scroll back.
Ctrl+C copies the selected text; with nothing selected it cancels the line
or ends the program that is running. Ctrl+V pastes onto the command line.
When a program ends with a code that is not zero, or is ended by the
system, the prompt says so, and why.

Mouse: dragging selects text, a double click selects what stands between
two blanks (a word, a whole path), the right button opens the menu with
Copy, Paste and Select all. The window can be resized; the text is
wrapped again at the new width.
