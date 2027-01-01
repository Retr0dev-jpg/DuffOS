# Command Prompt

**Code:** `DuffOS-Apps/prompt/`, `crates/shell/`, `DuffOS-Apps/curl/`

The Command Prompt is a window in which you type commands. Its language is that of `sh` on Linux and other systems, and most commands
have the names and the options they have there; those for the network have the names of Windows.

`help` lists all commands, and `help <command>` explains one. The full manual with many examples is `/docs/shell.txt`, on your system.

## Files and folders

| Command | What it does |
|---------|--------------|
| `ls [path]`, `cd [path]`, `pwd` | list a folder; go to one; say where you are. `cd` alone goes to `/` |
| `cat <file>...` | print files |
| `mkdir <folder>...`, `touch <file>...` | make folders; make empty files |
| `cp [-rinv] <path>... <to>` | copy; `-r` for folders with everything in them |
| `mv [-inv] <path>... <to>` | move or rename |
| `rm [-rf] <path>...` | **delete for good, not to the Recycle Bin**. `-r` also deletes full folders and asks first; `-f` does not ask |
| `find [path]... [question]...` | find files by name, size or age |
| `zip <archive> <path>...`, `unzip [-l] <archive> [-d <folder>]` | pack; unpack, or list with `-l`. A file that is there already stays as it is |
| `rights [-r] [-o <rights>] [-a <rights>] [-u <user>] <path>...` | show or change who can read (`r`) and write (`w`): `-o` the owner, `-a` all others, `-u` a new owner, `-r` everything in a folder |
| `notepad [file]` | open Notepad |

`cp` and `mv` never replace a folder, and a file only when the new one is complete. `mv` to another disk removes the original only when
the copy is safe.

For text there are `grep`, `head`, `tail`, `sort`, `uniq`, `wc`, `tee`, `echo`, `printf`, `seq`, `basename` and `dirname`.
`sort --help`, for example, explains one.

## Disks

| Command | What it does |
|---------|--------------|
| `disks [-a] [-o <name>]` | list the volumes; `-o` opens one. Its files are in `/Volumes/<name>` |
| `eject <name>...` | close a volume before you take the disk out |
| `check [--repair] <name>` | look for damage on a volume; `--repair` repairs it |
| `sync [path]` | wait until everything is safe on the disk |

More is in [Sticks and disks](sticks-and-disks.md).

## Network

| Command | What it does |
|---------|--------------|
| `ipconfig [/all]` | show the adapter, its address, the gateway and the name servers |
| `ipconfig /renew`, `ipconfig /release` | ask the DHCP server for an address; give it back |
| `ping [-n <count>] [-t] <name or address>` | ask a computer whether it answers: four times, `<count>` times, or until Ctrl+C |
| `nslookup <name>` | the addresses of a name |
| `arp`, `netstat` | the machines on the cable; the connections of the programs |
| `firewall` | who goes where, and what was kept out; see [Firewall](firewall.md) |
| `curl [-I] [-C] [-o <file>] <address>` | fetch a web address and print it, or write it to a file. `-C` continues a file that was cut off, `-I` shows only what the server says about it |

`curl` follows up to five redirects, but never from `https` to `http`. A file is called `<file>.part` until it is complete.

## System

| Command | What it does |
|---------|--------------|
| `reg [key]`, `reg set <key> = <value>`, `reg rm <key>` | show, set or remove a setting; see [The registry](registry.md) |
| `admin` | on a computer with [users](users.md): ask an administrator, so that this window may change what belongs to everybody, until you close it. Programs you start from it ask for themselves |
| `uninstall [-f] [-d] <program>...` | remove an installed program, after a question; `-f` does not ask, `-d` also deletes the files it kept in `AppData` |
| `power [/brightness <0 to 100>]` | show battery, brightness and temperature; set the brightness |
| `dmesg` | print [the log](log.md) since the start |
| `reboot [safe\|recovery\|check\|choices\|previous\|firmware]` | restart; the word is for [the next start](starting.md#the-next-start) only |
| `shutdown` | turn the computer off |
| `calc [-d] <term>` | work out a term, as the [Calculator](small-programs.md#calculator) does: `calc '2 * (3 + 4)'`. Angles are in radians, with `-d` in degrees |
| `date`, `sleep`, `which`, `type`, `clear` | the time; wait; what a name would start; clear the window |

## Start programs

Type the path of the program, and after it what you want to hand to it: `/samples/hello.app Anna`. An installed program starts from any
folder by its short name, such as `clock`.

* If a program waits for input, type a line. Ctrl+D says that there is no more.
* `&` at the end runs a program in the background: `curl -o film.mp4 http://files.lab/film.mp4 &`. `jobs` lists them, `fg` brings one back,
  `wait` waits for them and `kill %1` ends one. Commands of the prompt itself cannot run there.
* `export NAME=value` sets a variable for the programs that follow, `env NAME=value program.app` for one only.

## Combine commands

```
/> dmesg > boot.log
/> echo again >> note.txt
/> sort names.txt | uniq -c | sort -rn | head -n 3
/> for file in *.log; do echo "== $file"; tail -n 2 "$file"; done
/> find /Home -name '*.txt' -size +1M
```

You have `;`, `&&`, `||`, `|`, `<`, `>`, `>>`, brackets, patterns such as `*.txt`, variables, `$(( ))` for whole numbers, `if`, `for`,
`while`, `case`, functions and `trap`. Lists as variables and `local` are missing.

* Paths use `/`, and `~` is your home folder, `/Home`. Put names with blanks in quotes. Large and small letters are the same in
  the names of files.
* If a line is not finished, the prompt `>` asks for the rest. Ctrl+C gets you out of it.
* Programs joined with `|` run at the same time. Commands of the prompt run one after the other, and what one writes for the next
  may be 16 MiB at most.

## Scripts

A script is a text file with commands. Its name ends in `.sh`, or it begins with `#!`. Start it like a program: `hello.sh Anna`.

* A script has its own folder and variables. `. hello.sh` runs its lines in your prompt instead.
* `/Home/.profile`, if you make one, runs whenever a prompt begins.
* `/System/Apps/prompt.app hello.sh Anna` runs a script in a window of its own, and `prompt.app -c "ls; pwd"` runs commands.
* `$?` says how the last command ended:

| `$?` | Meaning |
|------|---------|
| 0 | well |
| 1 | something went wrong |
| 2 | the command was called the wrong way |
| 126, 127 | the program could not be started |
| 130 | Ctrl+C |

Help, questions and messages are in the language of the system. What a command finds (`ls`, `reg`, `wc` and so on) is the same in every
language, and `y` is always yes. So let a script look at `$?` and not at the words of a message.

## Keys and mouse

| To | Do this |
|----|---------|
| bring back earlier commands | Up, Down |
| scroll | Page Up, Page Down, or the wheel |
| select | drag; or double-click for a word or a whole path |
| copy and paste | Ctrl+C, Ctrl+V, or the right mouse button |
| cancel a line, or stop a program | Ctrl+C with nothing selected |
| write the path of a file | drag the file onto the window |
