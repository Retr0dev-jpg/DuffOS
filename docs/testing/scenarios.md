# 2. Scenarios in QEMU

A scenario boots the real disk image or the real ISO image in QEMU without
a window, types and moves the mouse through QEMU's monitor, and checks the
serial log, the screen (screenshots) and, after the machine is off, the
contents of the disk image.

```
cargo xtask test            # all scenarios; how long that takes is said below
cargo xtask test m6         # those whose name contains "m6"
cargo xtask test m4-reboot m8-iso                   # several parts of names
cargo xtask test --jobs 1   # one machine at a time, well over an hour for all
cargo xtask test --smp 4    # every machine with four processors, unless its scenario says how many
cargo xtask test --patience 3                       # wait three times as long, on a computer that is busy
cargo xtask test --disk-bus nvme m4                 # the disk on another bus: sata, nvme, usb, usb2
cargo xtask test --disk-bus nvme --sector-size 4096 m4   # on a disk with sectors of 4096 bytes
cargo xtask test --file-system fat32 m4             # the volume of the system is FAT32, and not DuffFS
cargo xtask test --cpu Haswell m4                   # another processor: this one takes the careful way into the kernel
cargo xtask test --part 2/8 # every eighth scenario, from the second: what a job of the CI runs
cargo xtask script tests/scenarios/m4-shell.txt     # a single one, with its steps shown
```

Serial logs are kept in `build/logs/<scenario>.log`, screenshots in
`build/shots/`. A scenario that is chosen brings the one before it along if
it goes on with its disks (`cargo xtask test m4-power-loss-3` runs all
three). The options and steps a scenario can use are described at the top
of the files in `xtask/src/script/`, one file for each area:

| File | What it has |
|------|-------------|
| `options.rs` | the processor, the memory, the clock of the machine, the features of the kernel, what the scenario needs of QEMU |
| `firmware.rs` | what the firmware remembers from the scenario before; Secure Boot, and who has signed the boot files; the options of a start, and the settings it finds beside them |
| `disk.rs` | what the machine starts from, its disks and their file system, a partition for swap, files and users put on the volume beforehand, other systems, disks that somebody brings along, an installed DuffOS, sectors that cannot be read or written, volumes that are damaged; looking at the disks after the machine is off, and at every moment in which its power could have gone |
| `foreign.rs` | having the programs of another system look at the disks |
| `packages.rs` | packages that somebody has signed, or that need others, and an update of the system in one file, made for the scenario |
| `archives.rs` | looking at an archive on the volume with `unzip`, `tar` or `gzip` |
| `backups.rs` | putting files of a backup together with `gzip` and `sha256sum`, comparing them with those they were made from, and looking for what must not be in any |
| `input.rs` | the USB ports, with hubs; the keyboard, the mouse, plugging in and pulling out, once or a hundred times |
| `usb_lab.rs` | a USB device that the runner plays, a printer, a headset and a camera among them, what somebody does with it, and what it has printed or played |
| `network.rs` | the network adapter and its cable; the lab, with its printers |
| `sound.rs` | what the machine plays on, and listening to what it has played |
| `memory.rs` | looking for a text in the memory of the machine |
| `expect.rs` | waiting for a text, for the colour of a point of the screen or until the machine has nothing to do; looking for a text, in the log or in the answer of a command to QEMU's monitor; comparing two numbers; screenshots; the end of the machine |

A new option or step is a function in the file of its area, a line in its
table `AREA`, and its description at the top; a test of `xtask` asks for
the description.

**Several machines at once.** `cargo xtask test` runs a quarter as many
machines at once as the computer has processors, at most six; `--jobs` says
another number. First it builds, one thing after the other, the programs and a
kernel for each set of features the chosen scenarios ask for, and keeps each
kernel as `build/kernels/<features>.efi` with its link map beside it. Nothing
is built while machines run, so Cargo never runs twice at once. Then whichever
machine is free takes the next scenario in the order of the names. Each machine
has a folder of its own, `build/machines/<number>/`, with its disk image, its
ISO image, the variables of its firmware and its serial log; when only one
machine runs, that folder is `build/` itself, as before, so that what a
scenario left on `build/duffos.img` can be looked at afterwards (section 3).
The 90 scenarios that go on with the disks of the one before them (`option
keep-image`: most of the `-2` ones, `m4-power-loss-3` and `i1-panic-7` among
them) run right after it, on the same machine. With several machines the lines
of a scenario are printed together when it has ended, the lab's among them;
with one, as they come. Each machine talks to its QEMU over a connection on a
port the system chooses, and so does its lab.

Six at once is what this computer (24 processors) was measured with. The
same machine, started 1, 4, 6, 8 and 12 times at once, reached its desktop
in 2.5, 2.7, 3.0, 3.0 and 3.6 seconds. In the runs of the 144 scenarios of
that time with six at once (with the computer in ECO mode), the median
scenario took 1.1 to 1.2 times as long as with one machine: most of a
scenario is waiting for the runner's own pace, which six machines do not
slow down. The short ones that compute most, the starts from the ISO image
among them, took up to three times as long, and passed. (On a machine with
four processors, under Linux and without an accelerator, the 246 of the second
wave of phase 7 with two at once took 52 minutes, and 67 with `--smp 4`, while
the machine did other work as well. A scenario that computes much can come
close to the time it may take then.)

Scenarios build the kernel with test-only features. They are never part of
a normal build:

| Feature | What it adds |
|---------|--------------|
| `test-mirror` | copies to the serial port what the desktop and the programs do: which window is in front, where a window is after it was moved or resized, every menu with its items and what was chosen, every question a window asks and the answer, every notification, what the Command Prompt prints, what a File Explorer shows, where the caret of a Notepad is, what goes to the clipboard, what the Installer found in a package and who has signed it. It also knows the maker of the tests (`tests/keys`), whom no other build does. The programs are built once, without features: a test kernel tells a program at its start that it is one, and answers a call (`TEST_LINE`) that every other kernel refuses. It also measures how quickly windows react (`desktop\| timing: ...`). And it watches the order in which the locks of the kernel are taken: two that are taken in one order here and in the other there stop it, although it may take a year until two processors hang on them; at the shutdown it says how many there were. When a volume is marked as clean it says that, too (`fs\| / is marked as clean`) |
| `crash-test` | the shell command `crash`. The prompt is a program and can do none of this itself: it asks the kernel (`TEST_KERNEL`), which only this build does. `crash` brings the kernel down in several ways, makes the shutdown code skip its first methods, makes a Command Prompt stop answering (`crash stall`), makes it do what a program may not do or give up (`crash program`, `crash program panic`), takes a lock of the kernel twice or two in both orders (`crash lock`, `crash mutex`, `crash lock order`), panics in the middle of a line of the log (`crash log`), has the kernel use the registers for vectors in the middle of a call (`crash registers`), writes the kernel's test program to a file (`crash test-program <path>`), counts page frames around fifty runs of a program (`crash programs`), and has all processors get in each other's way for some time, halting and starting them again meanwhile (`crash stress <seconds> <restarts>`). For the report of a panic: `crash disk` panics in the middle of a request to the disk, `crash writing` while another task writes a file, and `crash report damaged` and `crash report misplaced` spoil what the kernel has noted about the place for it. `crash keys` has the desktop say how long it took from a key, a click and a movement of the mouse to the screen since the last time, and what it has painted (`desktop\| painted: 11 pictures, 6112 pixels drawn in 6807 us, 7456 pixels to the screen in 501 us`, also in `dmesg`); `crash shares` and `crash shares work` say how the processors were shared out among the programs for three seconds, in which the prompt sleeps or computes. `crash firmware` lists what the firmware can start; `crash firmware next <number>` has the next start take another entry, `install`, `remove` and `wrong` make one (of DuffOS, or under another name), take it away and ask for what no program may have; `spoil`, `hang`, `write` and `run` make the firmware crash or stand still, write to its code, and run it where it must not run. `crash scheduler` panics while a processor has the scheduler to itself: another one than the one that panics, if there are several. Besides, such a kernel takes no more of the free memory than `option free-memory` says (below, "Little memory"). |
| `small-screen` | uses at most 640x480 pixels of the screen |
| `force-x2apic` | switches the local APIC to x2APIC mode before setting it up, as some firmware does and that of QEMU and VMware does not |
| `force-msi-x` | has the network adapter 82574L interrupt by the messages of its table (MSI-X), which its driver leaves alone otherwise |
| `lose-messages` | sends the interrupts of PCI devices, by message or by a line, to a processor that does not exist, which is what it looks like if a chipset or a firmware keeps them from arriving, or names the wrong line |
| `no-messages` | has every device interrupt by its line, as if none had messages |
| `force-pch` | takes the 82574L of QEMU for the adapter in a chipset with an I219, which no emulator has, to run what the driver does for those alone |
| `force-i210` | takes the 82576 of QEMU for an I210, for the same reason |
| `fixed-places` | loads every program at the address that all of them had up to 0.6, for the scenarios that say at which address something is |
| `next-version`, `fails-at-start` | make an update: the first says that it is `<version>.1`, and the boot manager is built with it as well; the second does not get to the desktop, in the way that `fails=` in `\DUFFOS\OPTIONS.TXT` names (`die`, `stall`, `early`, `panic`, `hang`, `hang-early`), gets there and stands still (`hang-late` its desktop, `hang-system` the kernel's own task), or gets there and cannot write it down (`note`). Such a version comes onto the disk with `option boot-files update`, with its programs, beside the one the scenario starts from, or in one file with `option update-file`, for the program that takes it |
| `sleeping-adapter` | sends the network adapter to sleep (D3) before its driver gets it, as a firmware or a system that ran before may leave it |
| `stream-test` | plays numbered packets to a USB loudspeaker and asks a USB network adapter for frames, to run the streams of the USB driver before there is a driver for either |
| `stand-in-guards` | takes the processor for one that offers IBRS, IBPB, STIBP and `verw`, which no processor of QEMU does without KVM, and another register for the one that IBRS and STIBP are in: so it can be seen that it is right on every way into the kernel and out of it |
| `test-unlock` | opens an encrypted disk with the password that stands in `\DUFFOS\OPTIONS.TXT` (`unlock=`, `unlock-key=`), for the scenarios that are about what comes after the question. No build that is given out has it |
| `played-i2c` | plays an I2C controller and what hangs behind it, a touchpad or a keyboard, since no emulator has either; the tables, the search, the driver and all that comes after it are the real ones. How the hand is moved stands at the top of `kernel/src/drivers/i2c/played.rs` |
| `sleeping-controllers` | plays that the firmware has left the controllers for disks, USB, sound and the network asleep, and the bridges: in that state nothing but the configuration space answers, and after it everything is forgotten. No controller of QEMU does that by itself |
| `messages-stop` | loses the interrupts of every PCI device after its first hundred |
| `check-painting` | the desktop paints every picture of the screen once more, all of it and from the back to the front, and compares it with the one that it has painted with as little work as it needs: a pixel that differs ends in the panic `the picture is wrong at x,y`. `d8-painting-twice` carries it. It is worth a run over other scenarios after a change in how the desktop paints; each picture costs twice as much then |
| `ask-alone` | asks for the password of a disk before the desktop starts, as an encrypted disk does, on one that is not encrypted; the right one is always the same (`kernel/src/gui/desktop/guard/trial.rs`) |
| `start-windows` | opens a File Explorer and a Command Prompt at the start, as the system did by itself up to 0.4. The scenarios that were written against those two windows carry it, and so do most of the new ones, which need a prompt to type into (723 of the 869); the scenarios of phase 5 (`p5-*`) do not, and start with no window, as the system of a user does. In such a build the Desktop is started after the two, as program 9 |

The command `crash` has more words for what programs could do to the kernel
and to the disks (the heads of `prompt/src/crash.rs` and `disks.rs` in
`DuffOS Apps` have all of them):

| Command | What it does |
|---------|--------------|
| `crash disks` | lists the disks, and says which one the system was started from and which has its volume |
| `crash disks refused <disk>` | asks for everything that is not given, and says how many of the refusals were right. Nothing is written |
| `crash disks write <disk> <first> <sectors>` | claims these sectors, fills them and reads them again. **What was there is gone** |
| `crash disks hold ...`, `crash disks busy ...` | claims them and keeps them; claims them and writes without an end, until the program or the disk is gone |
| `crash disks exchanged <disk> <folder>` | reads the disk until it is gone, and again by the same number when another one is there: a program that had the first does not get the second in its place |
| `crash programs <n> <path> [argument]` | starts a program so many times, one run after the other, and says what memory is free before and after. One run may take a minute and a half; a program that has not ended by then is ended |
| `crash memory back` | writes a file of 8 MiB in one go and reads it again, for which the kernel needs a piece of memory as large, and says what of it has not come back |
| `crash memory end` | the kernel takes one megabyte after the other and keeps them, until the system has ended a program to have enough again |
| `crash memory refuse <per mille> [<first>]` | from now on, or from the request after the next `first` on, so many of a thousand requests that the kernel makes for memory find none, while the system goes on; `0` ends that. Says how many it were |
| `crash memory most <ms>` | the kernel takes the largest piece that anybody could have of its memory, as for the file of a large program, and gives it back after that time |
| `crash memory short <pages> <ms>` | the kernel takes so much at once that so many pages are missing from what it has to have left |
| `crash memory trial <rounds>` | does in each round what a user and programs do, and says how much of it was done and how much was refused, which is no mistake while requests are. A program that does not end within ten minutes is one |
| `crash free` | nothing at all: says how many page frames are free and how much of its heap the kernel uses, for a scenario that does something else between two of these |
| `crash update <version>` | has the next start try a version that lies in `/System/Versions`, as the program that takes one from a file does. `option boot-files version` puts one there |
| `crash picture`, `crash menu` | hands the system pictures for the window that lie where the program has no memory, and one whose memory a second thread takes away; asks for a menu on no screen |
| `crash event` | waits for a key nearly for ever, with a limit so large that it once stopped the kernel |
| `crash event <n> [<times>] [in <seconds>]` | is something else: the firmware reports its event `n`, so many times one after the other, at once or after so many seconds |
| `crash way places` | has a program read a dozen parts of the kernel, one after the other, and says what the processor found there: a page that is not for programs, or none |
| `crash way nmis <seconds> <programs>` | has so many programs keep numbers in all their registers, while one processor sends the others interrupts that nothing can mask, so that they come between any two instructions of the way into the kernel and out of it. In such a build they come back; the kernel stops if one finds the wrong page tables. With one processor it sends none, and the monitor of QEMU can (`k-way-one`) |
| `crash way nowhere` | the way out of the kernel leads where the processor refuses to go: a panic, with a whole report |
| `crash guard <question>`, `crash guard in <seconds> <question>` | has the system ask one of the eleven questions of its panel (`sign in`, `lock`, `allow`, `allow others`, `permission`, `change password`, `new password`, `disk password`, `disk`, `recovery key`, `damaged`), at once or after a while, in which the prompt goes on |
| `crash detached <path> [<argument>]...` | starts a program and lets go of it at once |
| `crash users` | the users there are |
| `crash users create <standard \| administrator> <name>` | makes one, as Settings does. Without users the first is an administrator, and gets the files that are there. The panel asks for the new password, and with users before that for one of an administrator |
| `crash users password <number>`, `rename <number> <name>`, `picture <number> <picture>`, `allow <number> <standard \| administrator>` | changes one |
| `crash users remove <number> <keep \| delete>` | removes one, and keeps the files or deletes them |
| `crash users lock`, `crash users sign out` | what System+L and the Menu do |
| `crash users cut <changes>`, `crash users hold <changes> <seconds>` | when one of these has changed the disk so many times, the computer restarts as if the power had failed, or nothing goes on for so long: what others do in the middle of it can be tried then |
| `crash usb` | the interfaces of USB devices that a program can take, and who has them |
| `crash usb echo <device> <bytes>`, `bell`, `refused`, `many`, `hold`, `wait <device> [<milliseconds>]`, `send <device> <bytes> <milliseconds>`, `threads`, `again <device> <times>` | uses one as a program does that drives a device itself: the device `echo` of the USB lab (the head of `prompt/src/usb.rs` says what each does) |
| `crash usb hold <device> <interface>` | takes this interface of any device and keeps it until the prompt ends, for what another program says then |
| `crash usb memory` | notes what memory is free, and says the next time whether it is less: for devices that are plugged in and pulled out many times |
| `crash volumes` | lists every part of every disk, with all that the system says of it and the name its volume has, or would get |
| `crash volumes refused <name>`, `crash volumes <n> <name>` | asks for everything about volumes that nobody gets, and says how many of the refusals were right; opens this volume so many times, writes to it and closes it again, and says what memory has not come back |
| `crash acpi <name>`, `crash acpi on <name>`, `crash acpi off <name>` | has the kernel write to its log what a device of the tables of the firmware uses (lines, addresses, supplies), or switch it on or off; `00:1f.2` is a PCI device. `crash acpi-off` is something else: it takes the ways to switch the computer off away from the kernel |

`faults.app` has 55 modes; without a word it lists them. The new ones ask for
what threads, windows and disks do not give: `threads`, `taken-away`,
`reads-on`, `leave`, `vector-threads`, `edges`, `long-data`, `windows`,
`windows-leave`, `many-windows` and `disks`. `edges` goes by the list of the
calls in the contract, so it tries every call that comes later by itself.
`places` starts itself twelve times and compares where it is each time. Four
came after them: `registers`, which keeps numbers in all registers but those of
`vector` while it calls the system, also for so many seconds (`registers
<seconds>`); `sound`, which asks for sounds that cannot be; `windows-flicker`,
which opens a window and closes it again all the time; and `windows-behind`,
which wants a menu and the front when it has lost the keyboard, and says what
it learns. `read-kernel <address>` reads at a place that somebody else knows.
`hold` takes all the memory it gets and uses it in two threads, one of which
has the kernel write there, until the system ends it to have memory again
(`hold <n>` keeps that many KiB and does nothing with them); `memory-kept`
takes all of it, to the last page, and keeps it; `usb` asks for devices on the
USB, and for what a program does with one that is not of the system. `reach
<file>` is no mode of its own: it tries seventeen ways to a file or a folder that
is not for this program, from looking at it and writing behind its end to
putting a file of its own in its place, opening it to all and starting it, and says
which of them
the system has not refused. `volumes` looks for a way to the files of the
system over the names of another volume. `shared` runs together with copies of
itself, which come and go in every way while they have its code; `shared-full`
starts them while there is no memory left but for a page, two, and so on;
`libraries` and `libraries-full` do both with the library `tls`; and `library
older <file>` writes one whose table is of an older version, for whoever wants
to put it in the place of the right one. `pattern <MiB> <n>` fills so much memory
with numbers and looks so many times whether they are all still there, for swap.

What programs may do has words of its own. `permissions` does something with each
permission it asks for, and more, and says what came of it; `reads-again <file>`
goes on reading a file and says when it may and when it may not. `hand-on` and
`take` put files on the clipboard for a program that may do more with them, and
read some that nobody has pasted. `choosers` asks for panels that cannot be, and
`choose-busy` for one in front of a window where something happens all the time;
`choose open|save|folder` lets the user choose, and says what the program may do
with that. `given <file>...` says the same of the files that are named behind it,
and of what lies beside them, and `makes <folder>` of a folder it makes.
`prompt <words>`, `with <program> <words>...`, `together <file> <program>...` and
`too-early <file> <program>` start other programs, to see what those get. What is
named behind a program the user has pointed at, and that is a permission: a `=` in
front of a path (`reach =<file>`) has the program know it and nothing else. The
samples are not asked about, so a scenario that wants the question makes a file of
its own of one, which is a byte longer.

`beep.app` shows what the system does
with a program that is wrong about its sound; the head of `beep/src/main.rs`
has all of its words.

In a build with `crash-test` the Desktop has one key more: F12, pressed
while the keyboard is with the desktop, makes it write where no program
has memory. `p5-desktop-fault` uses it.


**Numbers that a scenario is not about.** The free space of a volume, the
size of a program and the number of icons change with every program that
grows or is added. In every text a scenario looks for, `{n}` stands for a
number, whatever it is: digits, with a point or a comma between two of
them, and always all of them. `{n:<name>}` is a number that is remembered:
the same name means the same number from then on. `m7-disk-full` shows
that way that a volume that was filled to the last piece and emptied again
has all of its room back: "{n:free} MiB free" at the first start and after
the restart, whatever the number is. Once it was seen, such a number can be used
in what is typed and in the paths that are looked at on a disk, too:
`ls /System/Versions/{n:old}`. A number the scenario *is* about is written out.

A number can also be held against another one: `at-most <number> <limit>
[<times> [<more>]]` fails unless the first is no larger than the second,
taken so many times and with so many more on top. Each is written out or the
name of one that `{n:<name>}` has remembered. `k-levels` says that way that a
menu may take twice as long beside three busy programs as without them, and
8 ms, on whatever computer that is measured.

In a list, `{more}` behind a name stands for more names, or for none:
`desktop{more}; on` is still the list of the tasks when the system has one more
of its own.

**Further disks.** `option target-disk <MiB> [<contents>] [<bus>] [<sectors>]`
gives the machine a disk beside the one it starts from: empty, with the
partition table of an older computer (`mbr`), with the system on it, as if the
disk image had been written to it (`system`), with the system installed on it,
which is the same with identifiers of its own (`installed`), or with another
system, divided the way Windows does it (`windows`), with BitLocker on it
(`bitlocker`), as a dynamic disk (`dynamic`) or with both copies of its table
damaged (`damaged`), or the way Linux does it (`linux`), with free room in two
places, or with nothing but a partition for swap (`swap`); on SATA, USB, NVMe or
virtio. With `setup` DuffOS is on it as *Install
DuffOS* puts it there, with the boot manager, and with `windows+setup` beside
the other system; its volume is DuffFS, or FAT32 if the scenario or
`--file-system` says so. They are called `target`, `target2` and so on. With `option media target`
the machine starts from the first of them and has no disk image, and with
`option keep-image` a scenario finds the disks as the one before it left them.
After the machine is off, the steps that look at files from the host
(`host-file`, `host-ls`, `host-missing` ...) look at the volume `DuffOS` of the
disk image; `host-on <disk> [<partition>]` sends them to another disk (`image`
is the first one) or to another partition, such as `"EFI System"`. `host-table`
checks both copies of a partition table, and `host-same` that a disk, or a
partition, is byte for byte what it was. `host-same-outside "<partition>" ...`
wants that of everything but these partitions, the free room among it; only the
partition table may have more in it. `host-same-files "<partition>"` wants
every file that was there with what it held, and more files may be there. For
all three the runner keeps a copy of a disk with another system beside it, as
`<file>.made`. `host-verify <disk> ["<partition>" ...]` has `sgdisk` look at the
table and `fsck.vfat` at these partitions, where the computer has the two.
`host-rights "<path>" "rw r- 2"` looks at what a volume with DuffFS says of a
file: what its owner can do, what the others can, and the number of the owner.
`option add-file <host> <guest>` puts a file of the build
machine on the volume before the start; where it is large the image is made larger
for it, so that the scenario finds the room that it has otherwise.
`option port <folder> <guest>` makes the program of a port (`ports/lua` in the folder of the
programs) and puts it there, as a package if `<guest>` ends in `.duff`, and `option port-tests
<folder> <guest>` puts the tests of its authors there. Both need clang and the archive of the sources,
which no scenario fetches: before `a9-lua` and `a9-lua-suite` run `cargo xtask port lua` and `cargo
xtask port lua --tests <folder>` once. Without them, and on Windows, such a scenario is left out
and says why.
`option disk-fault <kind> free+<n>`
makes a sector fail that is counted from the free room of the volume, where the
files go that the scenario writes: which sector that is changes with every
program that grows. `swap+<n>` is counted from the first page that is moved to the
disk. `option disk-fault write record` means the sector of the
boot record, and `read kernel` one in the middle of the kernel that is used. `write:<n>` and `read:<n>` in place of `write` and `read` have the
first n requests fail and none after that: a disk that is all right again a
moment later. `option boot-files <change>` does something to a disk with the
boot manager before the start: `update` leaves a whole later version there, as
an update does, with its programs on the volume and its kernel, which has the
test features one names, on the EFI partition, to be tried at the next start;
`update-without-programs` leaves the programs out; `version` only puts it on
the volume, for a program that takes it from there. `before` has a version there
that was used before this one, and `older-before` one from before DuffFS, which
could not read the volume. `little-room <KB>` fills the EFI partition until only so
much is free, and `nearly-full <KB>` the volume. `damaged-record`,
`no-record` and `no-kernel` are what they are called.

**Swap.** `option swap <MiB>` gives the disk image a third partition, which
programs can have memory on; the usual image has none. `host-swap <disk> <pages>`
looks at it after the machine is off: at least so many pages have to have been
there, and all of them have to look like noise. `option memory` and `faults.app
pattern` do the rest.

**Little memory.** `option memory <MiB>` is what the machine has, and how much of
that is left for the kernel depends on the firmware of QEMU and on the size of
the kernel, which is another one after every change. So a scenario that wants to
know what happens where there is too little says `option free-memory <KiB>`: that
much the kernel has when it begins. The machine stays as large as any other, and
the kernel takes the first pages of the free memory up to that number and leaves
the rest alone, with a warning in the log. The number is a multiple of 4,
which is a page. The option is the word `free-memory=<KiB>` in
`\DUFFOS\OPTIONS.TXT`, beside those of `option boot-options` if there are any,
and only a kernel with the feature `crash-test` knows it: the runner refuses the
option without that, and any other DuffOS passes over the word.

**Volumes that are damaged on purpose.** `option zero-sector` takes the first copy
of something away. `option damage` is for what there is only once: on FAT32
`circle <file>` leads the end of a file back to its start, `size <file>` has it say
that it is much larger, `folder <folder>` leads one to nothing, `crossed <file>
<file>` has two run into each other, and `mark` says only that the volume was in
use; on DuffFS `lost <path>` takes away what the volume knows of a file or folder.
The name of a disk behind that means another disk than the image.

**Disks that somebody brings along.**
`option target-disk 80 fat32:STICK+duff:Data usb` is a stick with two volumes,
each with its name, a text `hello.txt` and a folder `Letters`. With `mbr/` in
front of that it has the partition table of older computers, as a stick from a
shop has, and with `whole/` none: there the volume begins with the first sector.
`strange` and `strange-table` are disks that nobody should trust, and `locked` is
one that begins like a volume with a password and is none. `duff:SAFE:Password` is
a volume that is encrypted, which that password opens, with its recovery key as a
fourth word if one wants. With `later` behind it a disk on USB is not there when
the machine starts: `usb-plug target` plugs it in, also at a port one names
(`target@3`, `target@1.2` behind a hub), and `usb-unplug target` pulls it out.
What was written to it is there when it comes again, and `host-on target` looks at
it from the host. How slow such a stick is, so that something can be pulled out in
the middle of it, is said to QEMU while the machine runs:
`monitor "block_set_io_throttle target 0 0 65536 0 0 0"` has it write 64 KiB in a
second.

**Many times.** What stands between `repeat <times>` and `end` is done so many
times. A `sleep` in there can say a second number, `sleep 100 7`: that many
milliseconds more at each round, so that something else is interrupted each
time. `s2-stick-many` pulls a stick out two hundred times that way.
`usb-in-and-out <device> <times> "<text>" "<text>"` plugs a device of QEMU in
and pulls it out again, and waits for a text in the log each time.

**Packages and updates that are signed.** `option signed-package <sample>
<makers> <guest>` puts a package of `/samples` on the volume once more, signed
by `test-maker`, whom a test build knows, or by `anna` or `eve`, whom nobody
knows, or by two of them (`test-maker+eve`); a word behind it says what is
wrong with it. `option package-that-needs <program> <guest> <needs>` writes a
line of what it needs into a package. `option update-file <makers> <guest>`
makes an update of the system in one file, as `cargo xtask update-file` does: a
version that is one later, with a kernel of its own, which can have the test
features one names. Such a file has 31 MB; the image is made larger for the second
one. Who has signed the kernel and the boot manager, for the
firmware, is another matter: that is `option signature`, below. With
`kernel-none` or `kernel-another` behind the features those of the update are
signed by nobody, or by somebody else than those the machine starts with.

A program that is on the volume can be made a package of, too: `option
signed-package /samples/hello.app anna /Home/a.duff build-1`. What stands behind
that says how it differs: `build-<n>` is another build of the same version,
`asks-files-read+network` one that asks for these permissions and no others
(`asks-nothing`, and `asks-permissions` for one that does not say),
`asks-network@api.chat.example+*.chat.example` one that names these servers as well, and
`before-files-read+network` the same as version 0.0.0, which the one on the volume
is an update of. Signed by `nobody` it is a package without a signature. `option
packages-of <program> <folder> <count> <needs>` makes many small ones of one
program, for a list that is long. With `lab:/duffos/clock.duff` as the place the
package goes to the web server of the lab instead of the volume, for a
`lab catalogue` (see "The network of the scenarios" below).

**An encrypted disk.** `option encrypt <password> [<recovery key> [<MiB>]]` has
the volume of the system encrypted, on the disk image or on a further disk; with a
number behind the key it takes so many MiB of memory to try the password, in place
of the least there is. With `option users` it is the password of the first one,
too. The scenarios that are not about the question carry the feature
`test-unlock`. `option formatted-over` has somebody format the partition for
Windows afterwards. The runner knows the key, so `host-file` and all the other
steps that look at a volume go through the encryption; if DuffOS has made the
volume itself, `host-unlock "<password>"` opens it for them, and
`host-locked "<password>"` fails if that opens it. `host-absent "<text>"` fails if
the text is anywhere on the disk as it is, and `reject-disk-key` if the key, or
half of it, lies in the memory of the machine in one piece. `wait-serial` keeps a
recovery key that the system shows with `{key:<name>}`, and `type` types it. By
hand, `cargo xtask volume <file> --password <password>` does what it does with any
other volume, and takes the recovery key as well.

**Users.** `option users <name>[:<password>][:standard] ...` puts users on the
volume before the start, as in `option users Anna:Quark-7-Zebra
Bruno::standard`: the first is an administrator and has the files that are
otherwise in `/Home`, the homes of the others are empty, and whoever has no
password says none. The lists are written by `duffos-guard`, as the system
writes them (`xtask/src/accounts.rs`). It needs a new disk image, and so not
`option keep-image`. What the kernel says of a sign-in, a lock and the panel is
in the log; `wait-serial "guard| ..."` has what stands in the panel.

**The file system.** The volume of the system is DuffFS, as on every image. `option
file-system fat32` makes it FAT32, for the scenarios that are about that one, and
`cargo xtask test --file-system fat32` does so for all that do not name one
themselves (the ISO image has FAT32 always). A step behind the word `on-fat32`
or `on-duff` is only done on that one, for the few lines of the log in which
the two differ. After every scenario the runner looks at the volume that the system
was on. On DuffFS it reads it with the driver and with the second reader, and on
the disk image with FAT32 it has the check of the driver look: it has to be in
order, also where the
machine did not end by itself. (Not after one that damages the volume on
purpose.) `option newer-volume` and `option repair-cut-off` make a volume that
a version to come has made, and one whose repair was begun and not finished; the
second one works with FAT32 as well, with an `option damage` beside it.

**Power cuts.** `option record-writes` has QEMU write down all that the disk of
the system is told to write, and when it is told to empty its cache. `host-cuts`
then lets the power go after every single write (or at so many moments, if a
number stands behind it), and looks each time at what may be on the disk: all of
what was written since the last flush, nothing of it, all but one write, some of
its sectors. Each of these DuffFS volumes has to be in order without a repair,
and as it was after one of its changes. `s2-duff-cuts` looks at 587 of them that
way, in a few seconds. `host-synced <path> <text>` asks in the middle of a
session whether a file would be there if the power went now; it works on FAT32
as well.

**Archives.** `host-archive "<path>" "<text>"` has `unzip`, `tar` or `gzip` of
the computer look at an archive that DuffOS has made. A program that is not
there is passed over, with a line that says so.

**Backups.** `host-backup "<store>" "<path>" "<original>" ...` puts the files
together again that the newest backup in the folder `<store>` has below
`<path>`, with `gzip` and `sha256sum` of the computer and without a line of what
DuffOS uses for it, and compares them with what the volume of the system has
below `<original>`: no file more, none less, and each the same. That is what
somebody could do who has nothing but the stick. `host-backup-without
"<store>" "<text>" ...` fails if one of the texts is in any backup there, a
password for one. Both run after `exit`, on the partition that `host-on` names,
and are passed over with a line where one of the two programs is missing.

**What was printed.** `host-pages "<path>" ["<text>" ...]` reads a PDF file
that DuffOS has printed, says a line for each page (`page 1: A4, grey, 2480 x
3508 dots, 63 of 1000 drawn`) and fails unless every text is in that. It reads
what `duffos-print` writes, and no other PDF. `lab-pages <number> ["<text>"
...]` says the same of the document that came as the so-manyth to a printer of
the lab, whatever language it is in, and `lab-printed <number> <file>` wants it
to be a file of the repository, to the last byte.

**PDF documents.** Those in `tests/files/pdf` are made by `make.py` beside
them, which needs `reportlab` and `pypdf`; they are in the repository so that
nobody else needs the two. `a9-pdf-samples` takes the ones that the tests of
the library have, in `DuffOS Apps`. The places of the links and of the words
are written down in the scenarios: a guide that is made anew wants them looked
up again.

**Room on the computer.** A machine whose image cannot be written because the
disk of the computer is full does not fail: QEMU stops it without a word, and
the scenario waits until its time is over. `a9-archive-make` and
`a9-archive-cancel` once looked as if they hung for that reason. `df` is the
first thing to look at when scenarios that write much stand still.

**Disks with large sectors.** The last word of `option target-disk` is 512
(when nothing is said) or 4096, or `512-on-4096` or `4096-on-512`: made for
the one size and read with the other, as if the disk had been on another
adapter. `option sector-size 4096` is the same for the disk the machine starts
from: the image has 530 MiB then, since a FAT32 volume with such sectors needs
264, and takes no more room on the computer than what is on it. QEMU has no
such disk on SATA. `cargo xtask test --disk-bus nvme --sector-size 4096` runs
every scenario on one that does not say itself how its disk is attached; those
that name places, sizes or SATA fail there, and rightly.

**The firmware.** Each scenario has a firmware that remembers nothing, as on a
new computer; `option keep-firmware` goes on with the one of the scenario
before. `option secure-boot` gives a firmware with Secure Boot, which has the
certificate of the scenarios (`tests/secure-boot`) and starts nothing that is
not signed with the key to it, and with `setup` one that waits for keys; where
QEMU has none, the scenario is skipped. What a scenario puts on a disk is
signed for such a firmware, by the build tool itself; `option signature none`,
`another` or `damaged` says who has signed it instead, and `test` has it signed
also where the firmware does not ask. `option boot-options <words>` writes the
file with the options of a start. `option start-settings` writes the copy of
the settings that a start has to know, `\DUFFOS\SETTINGS.TXT`: with lines of
it, `damaged` or `newer`; `option disk-fault write start-settings` has every
write to it fail. `option next-start <word>` writes what the start before has
asked this one for, `\DUFFOS\NEXT.TXT`: `safe`, `choices`, `recovery` or
`check`, or `damaged`, with a checksum that is wrong; `option disk-fault write
next-start` keeps anybody from taking it out again. On a disk with the boot
manager the wish is in the boot record, and a scenario has to ask for it
itself.

**Hubs.** A device of `option usb`, `usb-plug` or `option disk-bus` can have
its port behind its name: `hub@1`, `keyboard@1.2`, `usb@1.3`. The numbers
are QEMU's: port 1 of the controller is port 5 for the system, or port 1 for
a device of USB 3, so `keyboard@1.2` is "on port 5-2" in the log. `option
usb-interrupts msi-x|msi|line` says how the controller interrupts. The
devices `adapter` and `loudspeaker` are a network adapter and a loudspeaker on
USB, for the streams.

**Keys and pointers.** `type` and `line` press the keys that have the
characters on an American keyboard, or on the one the step `keyboard <layout>`
has named before; what the system makes of the keys is another matter, and is
set there. `line` is for the Command Prompt: before it types it waits until the
prompt has the keyboard, which takes a moment after its start, after Alt+F4, and
when a program with a window has just ended. It does not wait after Alt+Tab: keys
that are pressed behind it go to the window it has put in front, as they do for a
person. `mouse-side-click
back|forward` presses a button at the side of the mouse, which only one on USB
has. `tablet-to <x> <y>` puts the pointer of the tablet (`option usb tablet`)
on a point of the screen.

**The USB lab.** `option usb-lab <device>` gives the machine a USB device that no
emulator has and the runner plays: `nkro-keyboard`, a keyboard with a bit for
every key and without the boot protocol; `touchpad`, one for five fingers; `echo`,
which no driver of the system wants and which gives back what it gets, for what
programs do with a device; `printer`, `headset` and `camera`, which are described
below; `bluetooth`, an adapter with devices around it; or `liar`, a device that is
wrong in one of 30 ways (the table is at the top of `xtask/src/usblab/liar.rs`).
QEMU has a device `usb-redir` for that, which hands every request over a
connection to somebody else; where a QEMU was built without it, the scenario is
skipped. `usb-lab key`, `type`, `touch` and `tap` do with the device what a hand
does (`key` also with the keys for the volume, for music and for the brightness:
`volumeup`, `audioplay`, `brightnessdown`), `usb-lab unplug` and `plug` pull it
out and put it back (for `echo` with a word that says how it behaves: `silent`,
`stalls`, `full`, `many`, `with-keyboard`), `usb-lab ring` rings its bell, and
`wait-usb`, `expect-usb` and `reject-usb` read what the lab says it was told. That
shows that the drivers go with **our own reading** of the specifications; a real
device can differ from both.

The `touchpad` becomes another one with a word behind it: `hybrid`, which needs
several reports for a hand, `stubborn`, which refuses to say where the fingers
are, `without-mouse`, which does so and is no mouse either, and `rubbish`.
Gestures can follow each other at once with `then`
(`usb-lab tap then touch 70,40 to 44,29 in 1500` is a drag) and end with `stays`:
the fingers stay on the pad until `usb-lab lift`, or until it is pulled out.

The adapter for `bluetooth` is the one of the tests of `crates/bluetooth`, with
the plug of a USB device. Around it are a `keyboard`, a `mouse`, a `console`,
which shows a number, an `old-keyboard` from before Bluetooth 2.1, a
`plain-keyboard`, which can neither show nor take a number, `headphones`, a
`small-mouse`, which only speaks Low Energy, and `disguised`, a "mouse" with keys.
The first two are switched on at the start; `usb-lab near`, `away`, `sleep` and
`wake` do what they say to one of them, and `usb-lab take <device>` has `key`,
`type`, `move` and `click` come from it. `usb-lab type-the-number` and
`show-the-number` are what whoever sits before the computer does while one is
paired. The rest is what should not be: `refuses`, `garbles`, `falls-silent`,
`short-keys`, `forgets`, `impostor`, `decrypts`, `intrudes` and `stranger` for a
device, `dies`, `fails` and `babbles` for the adapter, which can also be `old`,
`another`, `vague`, `needs-file`, `low-energy` or `silent` from the beginning. All
of it is described at the top of `xtask/src/script/usb_lab.rs`. Every key that is
made there is the text `Do not tell anyo`, so that a scenario can look for it in
the log, in the files and in the memory of the machine.

The `printer` of the lab is what stands behind it in the option: an ordinary
one, which reads PCL and PostScript; `postscript`, which reads nothing else;
`ipp`, which speaks IPP over its cable; `old`, which has nothing to say;
`secret`, which knows a language of its maker alone; `rubbish`, whose every
word makes no sense; or `moody`, which always says that something is wrong and
prints all the same. `slow` has it take its time, `no-serial` leaves out the
number by which it is known again, and `another` is one of the same make with
another number. Pulled out and plugged in again with the same words it is the
same printer, and still has the half of a document that it had. `usb-lab paper
out` and `paper in` do what they say, `usb-lab say "<text>"` has it say a line
of its language, and `usb-pages <number> ["<text>" ...]` reads the document
that came as the so-manyth, as `lab-pages` does it for one of the network.

The `headset` has a clock of its own, which QEMU's loudspeaker has not, and
says how fast that is. With `fast` or `slow` the clock is wrong by two
thousandths, much more than that of a real one; with `nonsense` what it says of
it cannot be. `stalls` refuses whatever it is asked or told about its sound,
and `silent` does not answer that at all. With `converter` it is a box with a
socket, by version 2 of the specification and at 480 Mbit/s, and with `cd` one
for 44,100 frames a second and no other rate. It counts how often it ran dry
and how often it got more than it can keep, and writes down what it has played:
`usb-sound <number> <Hz> <ms> [alone]` looks for a tone in what it played when
it played for the so-manyth time.

The `camera` films eight coloured bars, and counts its pictures below them in
eight squares, white for a one: so whoever looks at a screenshot sees whether the
colours are right, whether left is left, and whether the pictures go on. It has
photographs of 640x480 and 320x240, YUY2 in 320x240 and 160x120, and NV12 in
176x144, at 12 Mbit/s. `fast` has it at 480 Mbit/s, with 640x480 in YUY2 ten times
a second; `bulk` sends over a bulk endpoint; `two` gives it a second eye, for the
dark. The others make trouble: `slow` sends a picture in two seconds, `torn` loses
every fiftieth packet, `rubbish` sends what nobody can read, `silent` nothing,
`refuses` agrees to nothing, and `h264` has only a form that DuffOS does not read.
The words stand behind `option usb-lab camera` or `usb-lab plug`, and `wait-usb`
hears what it was told to send, `on`, and `off after <n> pictures`.

**Sound.** `option sound <device>...` gives the machine something to play on
and has QEMU write down what it plays, in `sound.wav` in the folder of the
machine: `hda` (a controller for Intel HD Audio), `hda-line`, `hda-ich9`,
`hda-micro`, `hda-empty` or `usb`; what each of them is stands at the top of
`xtask/src/script/sound.rs`. After the machine is off, `host-sound <Hz> <ms>`
fails unless a tone of that height was heard for so long, on both sides, or,
with `left` or `right` behind it, on that side and not on the other; `440+1000`
are two at once, and `alone` allows nothing else beside them. Each step looks
behind the place that the one before it has found, so several of them also say
in which order something was heard. `host-silence` wants nothing or so many
milliseconds of silence, and `host-played-at-most <ms>` is for a device that
should have stopped. `beep.app` plays the tones. An emulated machine on a busy
computer does not play without a gap, so one of ten pieces of 50 ms may be
without the tone: that a real one plays without gaps is not tested by any of
this. With four processors QEMU has a thread for each, and where the computer
has none left for one of them there are gaps enough for a scenario to fail (the
log then says how often the sound ran dry). If it passes with `option qemu
-accel tcg,thread=single`, which lets the four take turns in one thread, it was
the computer and not the system. To hear something oneself there is section 5.
The songs for Player are in `tests/files/sounds`, each a tone of its own, so
that one can hear which one is played; `make.py` beside them makes them with
`ffmpeg` and Pillow, and they are in the repository so that nobody else needs
the two.

**The memory of the machine.** `reject-memory "<text>"` looks through all of
the machine's memory and fails if the text lies there somewhere, as bytes, as
characters or letter by letter in the keys that typed it; `expect-memory` fails
if it does not, and shows that the search finds something. The scenarios of the
panel look for the passwords that were typed there.

**Tables of the firmware.** `option acpi-table <name>` has the firmware hand
over one more table, `tests/acpi/<name>.aml`: `laptop`, `i2c`, `controller` or
`damaged`; `reach`, which reaches for what belongs to the kernel, `endless`,
whose methods never end, `switch`, two devices with one supply, and `stray`,
which has a device pull its line for ever; `events`, with buttons, a lid and
methods that misbehave; `ec`, `ec-quiet` and `ec-stray`, which have an
embedded controller, with `ecdt`, the table that says where it is before any
device is asked; `batteries`, a laptop with two batteries, one of which can be
taken out; `plug`, a computer with two fans and no battery; and `touchpad`,
`touchpad-line`, `touchpad-trouble` and `touchpad-habits`, laptops with devices on
I2C buses, which go with the test feature `played-i2c`. The machine then
has four bytes at ports of its own that say what the devices in it do, all 0 at
first, and `monitor "o /b 0xe1 55"` changes one, after which `crash event <n>`
has the firmware say that something is new. For `laptop` they are as follows,
and for the others they stand at the top of their files:

| Port | What it says |
|------|--------------|
| 0xE0 | bit 0: the lid is closed; bit 1: the computer runs on its battery; bit 2: the battery is not there; more bits are described in `laptop.asl` |
| 0xE1 | how full the battery is, in per cent; 0 is 100 |
| 0xE2 | the temperature in degrees; 0 is 40 |
| 0xE3 | the brightness that was set, in per cent; 0 is 80 |

`expect-monitor "<command>" "<text>"` gives QEMU's monitor a command and looks
for a text in the answer.

**Waiting.** A scenario runs on computers that are busy, and with one
processor or several, so it waits for what it needs and not for a time:

* before a `shot`: `wait-idle`, which goes on when no processor of the
  machine has anything to do. What the log says is not on the screen yet at
  that moment. (It asks QEMU, and only its emulation can say.)
* before a key or a click: the line of the log that says that the menu is
  open or that the window has the keyboard, or, where nothing says it, the
  colour of a point (`wait-pixel`). `wait-serial` waits for a line that is
  still to come; where two programs speak and either may be first, one of
  the two lines is for `wait-aside`; `wait-log` takes one that is there
  already, and so is only for what may be old. The runner says when a wait
  found a text that was there before the last key: nothing was waited for
  then;
* between two commands at the prompt: the prompt. A window keeps 64 keys for
  a program that is busy and loses the rest;
* `sleep` where the time itself is what is tested, and nowhere else.
  `wait-idle` sees who works and not who waits for a time: a notification
  that goes after eight seconds, or a program that looks at something every
  half second, lets the machine rest meanwhile.

What depends on the time of day sets the clock of its machine (`option clock
2026-07-01 10:20:00`). `resized` tells the runner that the screen has
another size without a restart, and `shot <name> <device>` takes the picture
of a second display adapter; no scenario needs either yet.

**What a scenario needs of QEMU.** `option needs <what>` names something
that not every QEMU gives; so far that is `x2apic`. The runner asks the
QEMU at hand, and where it is missing the scenario is skipped with the
reason, and so are those that go on with its disks. `m4-whpx` is skipped
in the same way where its accelerator is missing. A run says at its end
how many passed, failed and were skipped.

**More than one processor.** `--smp <n>` gives every machine `n` processors
whose scenario does not name a number itself, and DuffOS uses all of them.
Every scenario is meant to pass with one processor and with four; both are
worth a run after a change in the kernel, because what two processors do to
each other shows with several only, and what a program does to the one that
waits for it with one.

**Another processor.** `--cpu <model>` gives every machine whose scenario names
none a processor of this model of QEMU. The one it has otherwise needs no page
tables without the kernel, so the careful way from a program into the kernel is
taken by the scenarios `k-way*` and a few more, and by no other. After a change
there, whole sessions are worth a run on a processor of 2013 as well:

```
cargo xtask test --cpu Haswell m2- m6- p4-faults k-smp-panic k-threads-faults
```

**A computer that is busy.** A step that waits has a time after which it
gives up, and on a computer that has other work a scenario can fail by that
alone. `--patience <n>` for `cargo xtask test` and `cargo xtask script` has
every such step wait `n` times as long: for a text, for the colour of a
point, until the machine rests or has ended, and for a line of the lab. What
is looked for stays the same, a step that finds it goes on at once, and
`sleep` stays as long as it is; so a run that would pass anyway takes no
longer. What the system itself does within a certain time on a slow machine,
it does not change.

**The network of the scenarios.** No scenario needs the internet. A
machine has no network adapter unless its scenario asks for one with
`option network`:

| Kind | What the machine gets |
|------|-----------------------|
| `none` (when nothing is said) | no adapter, as every machine before 0.6 |
| `lab` | an adapter whose cable ends in the build tool: QEMU hands every frame to a thread of the runner over a connection of the build machine to itself (`-netdev socket`), and that thread is a machine of its own, built on `smoltcp`: 10.77.0.1, with the mask 255.255.255.0 |
| `silent` | the same cable with nobody on the other end: the lab, mute |
| `user` | QEMU's own network, closed (`restrict=on`): QEMU gives 10.0.2.15 and answers a ping at 10.0.2.2, names no gateway and no name server, and nothing leaves the build machine |

`option adapter` chooses the adapter by QEMU's name: `e1000` (when
nothing is said), `e1000e`, `e1000-82545em`, `igb`, `rtl8139`, or `pcnet`
and `virtio-net-pci`, for which DuffOS has no driver. The address of the
adapter on the cable is always 52:54:00:12:34:56. A second adapter comes
from a line `option qemu`, and has the first place on the bus then.

What the lab is, to the machine:

| Service | What it does | What a scenario can change |
|---------|--------------|----------------------------|
| DHCP server | gives 10.77.0.50 for two hours, with the mask, itself as the gateway, as the name server and as the time server; says in its notes which name the computer sent | `lab dhcp off` and `on`; `lab lease <seconds>` |
| Name server | knows `gateway.lab`, `files.lab`, `time.lab` and `printer.lab` (all 10.77.0.1), `old-printer.lab` (10.77.0.9) and `silent.lab` (10.77.0.99, an address nobody has); every other name is answered with "no such name" | `lab name <name> <address>` |
| Two servers on its Internet, 203.0.113.7 and 203.0.113.8 | have the echo and nothing else, and no names: a scenario gives them some. 10.77.0.1 is a device at home for the firewall | `lab name <name> 203.0.113.7` |
| A router | is 10.77.0.1, whose hardware address tells the machine which network it is in | `lab router other` and `own` |
| A router for IPv6, `fe80::1` | is none until a scenario says so; then it announces 2001:db8:77::/64 and itself as the name server, and echo, web and names are there over IPv6 as well | `lab router6 on [<network>]`, `off`, `dhcp`, `taken <count>`, `many`, `rubbish` |
| Time server (SNTP) | says the time of the build machine | `lab time <date> <time>` for another time, which then runs on; `lab time off` and `on` |
| Web server, port 80 | has no file until a scenario gives it one; answers 404 otherwise; sends the rest of a file to whoever has its beginning | `lab file <path> "<text>"`; `lab bytes <path> <count>` for a file whose bytes the runner can check on the disk later (`host-bytes`); `lab chunks <path> "<text>"` for an answer in pieces; `lab page <path> redirect <to>` for one that sends on; `lab page <path> cut <count>` for a file that ends after so many bytes, each time it is asked for, `stall <count>` for one where nothing more comes then, `endless` for one that goes on for ever, and `spoil` for one with a wrong byte in the middle; `lab catalogue <folder> <date>` for a signed list of the packages and updates in that folder, by other makers, with a wrong signature or without one of the files, if the words behind it say so |
| The same, encrypted, port 443 | nobody is there until a scenario says so; shows the certificate it names (`good`, `expired`, `othername` and 17 more in `xtask/src/lab_tls.rs`). `option add-file tests/certificates/root.der /System/Certificates/lab.der` has the machine trust whoever signed the good ones | `lab https <certificate>`, with `1.2` behind it for a server that knows nothing newer; `lab https off` |
| Printers, port 631 | eleven that speak IPP, each at a path of its own (`/ipp/print`, `air`, `laser`, `studio`, `secret`, `refuses`, `busy`, `vanishes`, `silent`, `rubbish`, `endless`): four that read one of the languages or two, and seven that do not do as they should; the head of `xtask/src/lab_printer.rs` says what each does. With `lab https <certificate>` they encrypt for whoever wants it. None says anything by itself, as no real one does | `lab printer paper out` and `in`; `lab-pages`, `lab-printed` |
| A printer at 10.77.0.9, port 9100 | prints what comes and answers nothing | the same |
| Echo, port 7 | sends back what it gets, over TCP (four connections at once) and over UDP | `lab echo "<text>"` sends this to whoever has spoken to it last over UDP |
| Echo requests | answered (`ping 10.77.0.1`) | |
| A caller | `lab connect <port> "<text>"`: connects to a port of the machine, sends the text as a line and notes what came back, or that it was refused. With an empty text it connects and says nothing; with `last` behind the text it closes its side after the line, and still hears the answer; with `stay` it keeps the connection. `from <address>` says who it is: 10.77.0.1, 10.77.0.9 or one of the two on the Internet | |
| Somebody who knocks | `lab knock tcp <port>`, `udp <port>` or `ping`, with `again` from the port of the last one, and `from <address>`: sends a single frame and says what came back (open, closed, unreachable, answered, no answer). `lab heard` says how many frames the machine has sent since it was asked last, but for ARP and DHCP. `lab flood <count>` sends frames of all kinds to all ports | |

The same words after `option lab` are told to the lab before the machine
starts. The lab keeps notes of what it sees (`DHCP: gave 10.77.0.50 to
52:54:00:12:34:56 (2 h; computer name duffos)`, `echo: 10.77.0.50 is
gone (it closed the connection)`), which the output of the runner shows
and the steps `wait-lab`, `expect-lab` and `reject-lab` read; that is
how a scenario knows that the other side of a connection was told when a
program was ended. `cable out` and `cable in` pull the cable and put it
back (QEMU's `set_link`).

The scenarios were written against QEMU 11.1 for Windows and the firmware
that comes with it. A few depend on that firmware: the `m8-iso-memory-*`
scenarios on how much memory it keeps for itself, since it is the firmware that
reads the live image. (The `m7-memory-*` did, too, and on the size of the kernel,
until they said how much memory the kernel has when it begins, and not how much
the machine has: see "Little memory" above.) `m7-x2apic` needs QEMU 9.0 or
newer; with an older one it is skipped. The CI runs all of them in that QEMU
build and in that of Ubuntu 24.04.

On 22 December 2026 all 147 of that time ran under Linux, with the QEMU
8.2.2 and the firmware of Ubuntu 24.04 and without an accelerator: 140
passed, `m4-whpx` and `m7-x2apic` were skipped, and the five scenarios of too
little memory failed, which gave the machine a certain size then. On 23
December 2026 all 186 ran there: 177 passed, the same two were skipped, and
seven failed. Five were the memory scenarios; the other two, `m7-disk-timeout`
and `m9-usb-disk-timeout`, had found a fault, and passed when it was corrected
(see `PROGRESS.md`). At the end of
the second wave, on the same day and the same computer, all 246 ran twice,
with one processor in each machine and with four: 234 passed each time,
`m4-whpx` and `m7-x2apic` were skipped, and ten failed. Five were the memory
scenarios again. The other five, not the same ones both times, were faults
of the scenarios: a sector that was to fail lay in another file since the
system had grown (`m7-disk-read-error`, `m7-disk-write-error`,
`m9-usb-disk-read-error`, `m9-usb-disk-write-error`, `s2-nvme-write-error`),
and with four processors on a busy computer a time was too short (the three
`i6-*`, `k-float`, `s2-sync-3`). They were corrected and pass, with one
processor and with four. What the 311 of the first part of the third wave did
is in `PROGRESS.md`.

The 26 of its second part, the 61 of the first part of the fourth wave, the 54
of the second, the 76 of the first and the 123 of the second part of the
fifth, the 112 of the sixth, the 48 of the seventh, the 65 of the eighth, the 29 of the ninth,
the 22 of the tenth, the 17 of the first part of the eleventh the 28 of the twelfth, the 6 and 10 of the two parts of the thirteenth and the 26, 16 and 14 of the three parts of the fourteenth, with which there are 1044, are there too.

The `m9-usb-*` scenarios name the ports their devices are found on, which
follows from how QEMU's `qemu-xhci` controller is built: four sockets, each
with a SuperSpeed port (1 to 4) and a USB 2 port (5 to 8), so a keyboard in
the first socket is "on port 5". QEMU puts a hub of its own between the
controller and a device that takes the last free socket. DuffOS would find
the device there, but on another port than the scenario names; the build
tool therefore refuses a machine with more than three USB devices at the
controller itself. What is on a hub that the scenario names does not count.
