# DuffOS Apps

The programs of [DuffOS](https://github.com/Retr0dev-jpg/DuffOS): each of
them a Rust crate that is built into one file, a `.app`, which the system
loads into an address space of its own and runs outside the kernel.

This folder is a Cargo workspace next to the repository of the system. It
needs that repository beside it, under the name `DuffOS`: the SDK every
program is built against lives there (`../DuffOS/sdk`), because it is one
half of every system call and changes together with the other half.

The two repositories are fetched into one folder, and this one under the
name the system looks for, which has a blank where the name of the
repository has a hyphen:

```
git clone https://github.com/Retr0dev-jpg/DuffOS.git
git clone https://github.com/Retr0dev-jpg/DuffOS-Apps.git "DuffOS Apps"
```

They belong together commit by commit. The CI of the system builds a
branch with the branch of the same name here, or with `main` where there
is none; a version of the system names the commit of the programs it is
made with in a file of its own (`scripts/apps-commit.txt` there). So this
repository carries no tags of the system: what is tagged and released
here are single programs, each with a version of its own
([Releases](releases.md)).

| Folder | What it is |
|---|---|
| `notepad/`, `explorer/`, `prompt/`, `settings/`, `taskmgr/` | The five programs of the desktop. They go to `/System/Apps` on the volume, and the Menu always lists them. The Command Prompt runs files with commands too: `prompt.app <file>` in a window that stays until Enter, `prompt.app -c <commands>` in one that ends with them. Its language and its commands are in `crates/shell` of the system. In a test build of the system it has the command `crash`, whose words are at the top of `prompt/src/crash.rs` and of the files beside it. The File Explorer shows the disks of the computer as well, and what can be done with one is in `explorer/src/disks.rs`. Settings has twenty-one pages ([A new page in Settings](system-programs.md)). |
| `calc/` | The sixth, the Calculator, which the Menu lists too: with the keys of a pocket calculator, with functions, and with whole numbers in four bases. What it works out and what its keys do is in `crates/calc` of the system. |
| `installer/` | The seventh program of the system: installs a program from its package, into the Menu and, unless the user clears the box that offers it, with a shortcut on the desktop. It says who has signed the package, as far as this computer knows, and what the program asks to be allowed. The File Explorer starts it for a file whose name ends with `.duff`. |
| `desktop/` | The eighth: the icons on the background of the screen, which are the files and folders of `/Home/Desktop`. The system starts it with the desktop, behind every window, and starts it again when it ends. It also starts what is due without anybody's asking: a backup, and the look for new versions. The Menu does not list it. |
| `message/` | The ninth: a question of another program, or something the user has to know, in a window of its own. A program starts it with the text and the buttons, and reads the answer from the code it ends with. It is also the panel in which the user chooses a file for a program that is not of the system: such a program cannot see what is in it. |
| `regedit/` | The tenth, which the Menu lists too: the Registry Editor. The registry as folders and values, with the defaults of the system shown where nothing is stored; a value is changed, made or deleted there. |
| `archive/` | The eleventh: shows what is in a ZIP, tar or gzip archive, unpacks all or some of it, makes one and adds to one. The File Explorer starts it for its *Extract here* and *Compress to ZIP*, and works on meanwhile. At the Command Prompt it writes lines and has no window; there it is `zip` and `unzip`. What is opened out of an archive is a copy, which goes with the window; one that somebody has changed is asked about (`archive/src/opened.rs`). What is done with an archive is in `crates/archive` of the system. |
| `pictures/` | The twelfth: shows BMP, PNG, JPEG and GIF files, those that move too, and goes on to the next one of the folder. The File Explorer starts it for them. What reads a picture is in `crates/picture`, what makes it larger and smaller in `crates/gfx` of the system. |
| `curl/` | The thirteenth, which has no window: fetches what an address on the web names, encrypted or not, to the screen or into a file. The command `curl` of the Command Prompt starts it. What it does is in `crates/fetch` of the system; this folder is only its beginning and its end. |
| `pdf-viewer/` | The fourteenth, the PDF Viewer: shows PDF documents, with their outline and their links, finds words, copies text, prints. The File Explorer starts it for a file whose name ends with `.pdf`. The pages are drawn in a thread that can end without the program (`src/desk.rs`; see [Threads](threads-and-windows.md)), since a document can be damaged or made to do harm. What others have written in it is in the file of the system with the licences, which the program shows (see [Packages](packages.md)). |
| `player/` | The fifteenth: plays WAV, FLAC, MP3 and Ogg Vorbis, the files of a folder one after the other and without a gap, with title, artist, cover, seeking, repeating and a volume of its own. The keys for music that many keyboards have work whatever window is in front. The File Explorer starts it for them. The way from the files to the sound is in `crates/player` of the system, with its tests; the folder has the window, and the thread that reads the covers. |
| `print/` | The sixteenth: brings what a program has printed to a printer on the network or on a USB cable, in a window that says how far it is and what the printer lacks. The panel to print starts it (`sdk::print`), the user does not. How a printer is talked to is in `crates/print` of the system; this folder has the USB cable (`src/usb.rs`). With `--plugged` it asks those that are plugged in who they are, and prints nothing. |
| `setup/` | The seventeenth, Install DuffOS, which the Menu lists too: puts the system that runs on a disk, for itself or beside the systems that are there, or repairs one. The files and settings of the one who installs can go along, or everybody's with the accounts, and it leaves a note for Welcome of what is still to be asked. The new volume can be encrypted: the program shows the recovery key and asks it back, and the password only the system hears. What it does to a disk, and in which order, is in `crates/setup` of the system. |
| `update/` | The eighteenth, Programs and Updates, which the Menu lists too: says which versions of DuffOS there are, takes a new one from the network or from the file it comes in, checks who has made it, says whether Secure Boot may refuse it, writes it beside the one that runs, has the next start try it, and goes back to the one before. It installs programs from the network with what they need, and brings them up to date. At the Command Prompt, with a file, it writes lines and has no window; with `--check`, as the desktop starts it once a day if the user wants that, it only tells of what is new. What such a file is, is in `crates/pack` of the system, what a list of what there is on the network, in `crates/catalogue`. |
| `disks/` | The nineteenth, Disks, which the Menu lists too: shows the disks of the computer and how they are divided, formats, makes and deletes partitions, makes a new partition table and repairs one, writes an image to a disk and makes an image of one, and looks for damage on a volume. What can be done with a disk, and what is lost by it, is in `crates/disks` of the system. |
| `recovery/` | The twentieth, Recovery: goes back to the version before, has the disk checked, puts the settings back, takes a program off, repairs the start. It opens in place of the icons in a start for recovery; the Menu does not list it. What the repair of the start writes, and in which order, is in `crates/setup/src/mend.rs` of the system. |
| `camera/` | The twenty-first, Camera, which the Menu lists too: shows what a camera on the USB sees and takes pictures, which go to the folder Pictures. How a camera is spoken to, and how its pictures are put together, is in `crates/uvc` of the system. |
| `welcome/` | The twenty-second, the guide of the first start, which no menu lists: on a computer that DuffOS has just been installed on, the system opens it before the icons of the desktop show. It asks for the language, the keyboard, the place, who uses the computer, its name and the look, one page each (`src/pages/`). |
| `backup/` | The twenty-third, Backup, which the Menu lists too: keeps copies of the files of a user on another disk, shows each backup like a folder and puts back what is wanted of it. The Desktop has it make one when one is due. For a disk that is locked the system asks for the password, if somebody is there who wants something of it. What a backup is made of, and how it stays whole, is in `crates/backup` of the system. |
| `choices/` | A library, not a program: what Settings and Welcome have in common. The languages, places and looks there are to choose from, the list they stand in, and how a choice is kept. |
| `tls/` | A library of the system, not a program: encrypted connections, for all programs that fetch something. What it does is in `crates/tls` of the system; this folder is only its beginning. |
| `files/` | A library, not a program: what the File Explorer and the Desktop have in common. The kinds of files and their pictures, what opening a file means, copying, moving and deleting (to the Recycle Bin or for good), also between disks and with one that is gone, a shortcut to a thing put on the desktop, the questions that are asked about it, asking which program a file is opened with (Pictures does that too), and having Archive unpack or make an archive. |
| `drives/`, `check/` | Two libraries, not programs. In the first is what Disks and Install DuffOS have in common: the disks there are, how one is drawn, and the thread that writes to one. In the second is what Disks and the File Explorer have in common: the look for damage on a volume, its questions, and what it says of the findings. |
| `pdf/` | A library, all of the PDF Viewer that needs no window: draws the pages of PDF documents, and reads their text, their outline and their links. Two folders in it are crates of others that were taken over, because they need a standard library as they are (`pdf/TAKEN-OVER.md` says which, from where and what was changed). |
| `hello/` | The first program: says where it runs, prints the files named after it, ends with a code. With `--look` it says how the user wants things to look. Its note asks for no window; with `--windows` it opens three while it runs, a main window, another one and a tool, and says what is done to each ([Several windows](threads-and-windows.md#several-windows)). |
| `copies/` | Starts copies of itself while the memory of the computer is full, with no page left for them, then one, then two, until a copy runs: so memory runs out at every page that a start needs. It does nothing else, and is as small as a program can be. |
| `threads/` | A program that does several things at the same time ([Threads](threads-and-windows.md)). Without a word it goes through what threads can do and says of each whether it came out right; `threads.app load <seconds>` does all of it at once; `eight` ends in a moment, every other time while its eight threads are still at work, `busy` has eight that never end, `alone` has threads that end without the program, and `full-stack`, `fault` and `panic` show what becomes of the program when one of them does what it may not. It has no window. |
| `peek/` | A small program with a window: shows any file as text or as numbers. It draws its own picture and says that it opens every kind of file. Ctrl+O lets the user choose one, and a file can be dropped on its window or pasted there; the arrow keys go to the next file of the folder, which is what it asks a permission for ([Files that the user chooses](permissions.md#files-that-the-user-chooses)). |
| `knock/` | A small program for the network: sends a line to a port of a machine and shows the answer, over TCP or UDP, or listens on a port and answers who connects. It shows the network of the SDK, and the scenarios of the system use it to hold a connection open while the program is ended. It also fetches a page or a file from the web (`knock.app page <address> [<file>]`) and opens two encrypted connections at once (`knock.app two <machine> <machine>`), which is how a program does it with the SDK, and shows random numbers of the system and the time in universal time. It has no window. |
| `curves/` | Three curves that move: a sine, a cosine, and a wave made of eight sines; `curves.app -1.75` says how fast, and which way. It shows how a program calculates with floating-point numbers (see "Floating-point numbers" below), and with every picture it does one calculation again whose result has to stay the same: another program uses the same registers, and the system keeps them apart. |
| `beep/` | Plays tones ([Sound](services.md#sound)): one as high, as long and as loud as its arguments say, or one until Ctrl+C. The other words show what the system does with a program that does it badly, which is late, stops, ends too soon, does what it may not or wants too many sounds at once; `beep.app list` says what plays and who. The words are at the top of `beep/src/main.rs`. It has no window. |
| `clock/` | A program that is distributed as a package: Clock 2.0.0, which brings a text file along (`clock/files/`). Four pages: the time, alarms, a timer, and a stopwatch with laps. An alarm, and a timer that is over, are told by a notification too; the name of a page as its argument (`clock.app Timer`) opens that one. |
| `clock-seconds/` | Clock 2.1.0: the source of `clock`, built so that the page Clock can show the seconds too. It is there so that a newer version can be installed over an older one. |
| `faults/` | Does on purpose what a program may not do (reads kernel memory, divides by zero, asks the processor where the kernel has its tables, never ends ...), to show that the system ends it and nothing else. Some modes show what a program may do: `vector` keeps numbers in the vector registers while another program does the same, and `registers` in all others while it calls the system, `replace` puts files in the place of others, `notify` tells the user something, and more of it than it may, `level` asks to go before other programs, and `loop-low` works without an end and says first that nobody waits for it. Others try what threads, further windows and disks do not give: one thread takes memory away that another one is just handing to the system, a program ends in the middle of it, windows of somebody else are drawn into, numbers at the edges of what there can be go into every call there is, sounds are asked for that cannot be (`sound`). Two are for what is to stay in front of every program: `windows-flicker` opens a window and closes it again all the time, and `windows-behind` wants a menu and the front although it has lost the keyboard. `read-kernel <address>` reads at a place that the test names. `places` looks whether it is somewhere else each time it is started. `hold` takes all the memory it gets and goes on using it, until the system ends it because others need it (`hold <n>` keeps so many KiB and does nothing with them), and `memory-kept` takes it to the last page and only keeps it. `usb` asks for USB devices, which a program that is not of the system gets only with a permission, and `volumes` looks for a way to the files of the system over another volume. `shared` runs together with copies of itself that come to their ends in every way, and `libraries` opens the library `tls` in every way there is; `libraries-full` does that with hardly any memory left. `permissions` does something with each permission that the program asks for and more, and counts what was open; `hand-on` and `take` hand files to other programs over the clipboard, and read those that nobody has pasted yet; `choosers` and `choose-busy` have the user choose a file. That makes 58 modes, which `faults.app` alone lists. Beside them there are some that take words of their own: `reach <file>` tries seventeen ways to a file that is not its to use, and says which were open, `given <file>` says what it may do with a file and with what lies beside it, `with <program> <words>` has another program do it, `reads-again <file>` reads until its permission is taken away, and `pattern <MiB> <n>` fills more memory than the computer may have and looks whether all of it stays as it was. It also writes damaged copies of itself, a library that is too old (`library older <file>`), and packages that are wrong, for the system and the Installer to refuse. The scenarios of the system run every mode of it but `sse`, for which QEMU does not do what a processor does. |
| `libc/` | The C library, for programs that others have written in C ([Programs in C](c-programs.md)). It is written in Rust, on the SDK; in C are only its headers, `libc/include`, and `libc/tests/every`, a program that calls every function, for the tests. |
| `ports/` | What DuffOS has to know about a program in C to make a package of it: a folder with a `port.txt` for each. `ports/lua` is the language Lua. The sources are never in here. |
| `languages/` | The texts of the programs in other languages: a folder for each language, a file for each program ([Texts in other languages](services.md#texts-in-other-languages)). |
| `xtask/` | The tool of this folder (`cargo xtask ...`). |
| `programs.txt` | The list of the programs, and where each goes on the volume of DuffOS. |
| `.cargo/config.toml` | How a program is compiled and linked. |

## The programs and their versions

| Program | Version | Folder | Where it is |
|---|---|---|---|
| Notepad | 0.7.0 | `notepad/` | Part of the system: `/System/Apps/notepad.app` |
| File Explorer | 0.7.0 | `explorer/` | Part of the system: `/System/Apps/explorer.app` |
| Command Prompt | 0.7.0 | `prompt/` | Part of the system: `/System/Apps/prompt.app` |
| Calculator | 0.7.0 | `calc/` | Part of the system: `/System/Apps/calc.app` |
| Settings | 0.7.0 | `settings/` | Part of the system: `/System/Apps/settings.app` |
| Task Manager | 0.7.0 | `taskmgr/` | Part of the system: `/System/Apps/taskmgr.app` |
| Installer | 0.7.0 | `installer/` | Part of the system: `/System/Apps/installer.app` |
| Desktop | 0.7.0 | `desktop/` | Part of the system: `/System/Apps/desktop.app` |
| Message | 0.7.0 | `message/` | Part of the system: `/System/Apps/message.app` |
| Archive | 0.7.0 | `archive/` | Part of the system: `/System/Apps/archive.app`. The File Explorer starts it for ZIP, tar and gzip archives |
| Pictures | 0.7.0 | `pictures/` | Part of the system: `/System/Apps/pictures.app`. The File Explorer starts it for BMP, PNG, JPEG and GIF files |
| PDF Viewer | 0.7.0 | `pdf-viewer/` | Part of the system: `/System/Apps/pdf.app`. The File Explorer starts it for PDF files |
| Player | 0.7.0 | `player/` | Part of the system: `/System/Apps/player.app`. The File Explorer starts it for WAV, FLAC, MP3 and Ogg Vorbis files |
| Camera | 0.7.0 | `camera/` | Part of the system: `/System/Apps/camera.app` |
| Disks | 0.7.0 | `disks/` | Part of the system: `/System/Apps/disks.app` |
| Backup | 0.7.0 | `backup/` | Part of the system: `/System/Apps/backup.app`. The Desktop starts it for a backup that is due |
| Install DuffOS | 0.7.0 | `setup/` | Part of the system: `/System/Apps/setup.app` |
| Print | 0.7.0 | `print/` | Part of the system: `/System/Apps/print.app`. The panel to print starts it |
| Programs and Updates | 0.7.0 | `update/` | Part of the system: `/System/Apps/update.app`. Installs programs from the network and brings them up to date, takes a new version of DuffOS from there or from a file, and goes back to the one before. Started at the Command Prompt with such a file it has no window |
| Recovery | 0.7.0 | `recovery/` | Part of the system: `/System/Apps/recovery.app`. Opens in place of the icons in a start for recovery; not in the Menu |
| Welcome | 0.7.0 | `welcome/` | Part of the system: `/System/Apps/welcome.app`. The system starts it on a computer that DuffOS was installed on, until its questions are answered; not in the Menu |
| curl | 0.7.0 | `curl/` | Part of the system: `/System/Apps/curl.app`. The command `curl` of the Command Prompt starts it; it has no window. |
| Registry Editor | 0.7.0 | `regedit/` | Part of the system: `/System/Apps/regedit.app` |
| Clock | 2.2.0 | `clock/` | A package; the image of the system carries it in `/samples` as `clock-2.2.0.duff`. The last one that was released is [`clock-2.0.0.duff`](https://github.com/Retr0dev-jpg/DuffOS-Apps/releases/tag/clock-2.0.0). The clock before alarms, timer and stopwatch is [`clock-1.0.0.duff`](https://github.com/Retr0dev-jpg/DuffOS-Apps/releases/tag/clock-1.0.0) |
| Clock | 2.3.0 | `clock-seconds/` | A package; the image of the system carries it in `/samples` as `clock-2.3.0.duff`. The last one that was released is [`clock-2.1.0.duff`](https://github.com/Retr0dev-jpg/DuffOS-Apps/releases/tag/clock-2.1.0), and the one before [`clock-1.1.0.duff`](https://github.com/Retr0dev-jpg/DuffOS-Apps/releases/tag/clock-1.1.0) |
| Peek | 0.7.0 | `peek/` | In the image of the system as `/samples/peek.app`. The last package that was released is [`peek-0.6.0.duff`](https://github.com/Retr0dev-jpg/DuffOS-Apps/releases/tag/peek-0.6.0) |
| Hello | 0.7.0 | `hello/` | In the image of the system as `/samples/hello.app`. It has no window, so there is no package of it |
| Faults | 0.7.0 | `faults/` | In the image of the system as `/samples/faults.app`. It has no window, so there is no package of it |
| Copies | 0.7.0 | `copies/` | In the image of the system as `/samples/copies.app`. It has no window, so there is no package of it |
| Threads | 0.7.0 | `threads/` | In the image of the system as `/samples/threads.app`. It has no window, so there is no package of it |
| Knock | 0.7.0 | `knock/` | In the image of the system as `/samples/knock.app`. It has no window, so there is no package of it |
| Curves | 0.7.0 | `curves/` | In the image of the system as `/samples/curves.app` |
| Beep | 0.7.0 | `beep/` | In the image of the system as `/samples/beep.app`. It has no window, so there is no package of it |
| Encrypted connections | 0.7.0 | `tls/` | Part of the system: `/System/Libraries/tls.dlib`, the library that programs open for `https://` |

The twenty-three programs of the system, the library `tls`, Peek, Hello, Faults,
Copies, Threads, Knock, Curves and Beep carry the version of the system they belong to,
which is the version of this workspace (`[workspace.package]` in `Cargo.toml`).
Clock has a version of its own, in the `Cargo.toml` of its folder. `cargo test`
holds this table against those files and against `programs.txt`: a version that
is raised and a program that is added each want their row here.
