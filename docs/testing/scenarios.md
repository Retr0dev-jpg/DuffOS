# Scenarios in QEMU

**Code:** `tests/scenarios/`, `xtask/src/scenarios.rs`, `xtask/src/script/`, `xtask/src/lab.rs`, `xtask/src/usblab/`, `kernel/Cargo.toml`, `DuffOS-Apps/prompt/src/crash.rs`, `DuffOS-Apps/faults/`, `DuffOS-Apps/beep/`

A scenario is a text file that starts the real disk image or ISO image in QEMU without a window, types, moves the mouse,
and checks the serial log, the screen and, once the machine is off, its disks. This page says how to run scenarios and
how to write one. [Options and steps](scenario-steps.md) is the reference; [Groups of scenarios](scenario-list.md) says
which ones there are.

## Running them

You need QEMU and its firmware, as for `cargo xtask run` ([Running in QEMU](../building/qemu.md)), and `DuffOS Apps`
beside this folder. No scenario needs the internet.

```
cargo xtask test m4-reboot                 # those whose name contains "m4-reboot"
cargo xtask test n-fw s5-users             # several parts of names
cargo xtask test --smp 4 k-smp             # with four processors in each machine
cargo xtask test                           # all of them: hours on one computer
cargo xtask script tests/scenarios/m4-shell.txt   # one file, also one that is not in tests/scenarios
```

A scenario that goes on with the disks or the firmware of the one before it brings that one along: `m4-power-loss-3`
runs all three parts.

| Option | What it does |
|---|---|
| `--jobs <n>` | so many machines at once. Otherwise a quarter of the processors of the computer, at most 6 |
| `--part <k>/<n>` | only the k-th of n parts, as the CI divides them |
| `--smp <n>` | n processors |
| `--cpu <model>` | another processor of QEMU. `Haswell` takes the careful way into the kernel, with page tables of its own for programs |
| `--patience <n>` | every step that waits, waits n times as long. For a busy computer; a run that passes takes no longer |
| `--disk-bus <bus>` | the disk on `sata`, `nvme`, `usb` or `usb2` |
| `--sector-size 4096` | a disk with large sectors. Needs `--disk-bus nvme` or `usb`: QEMU has none on SATA |
| `--file-system fat32` | the volume of the system is FAT32, not DuffFS |

`--jobs` and `--part` are for `test` only. The others leave alone what a scenario says itself. With another disk or
sector size, scenarios that name places, sizes or SATA fail, and rightly.

After a change in the kernel run with one processor and with four: each finds faults that the other does not. After a
change in the way into the kernel add `--cpu Haswell` for `m2- m6- p4-faults k-smp-panic k-threads-faults`.

## Where the results are

| Place | What is there |
|---|---|
| `build/logs/<scenario>.log` | the serial log |
| `build/shots/` | the screenshots |
| `build/` | disk image, ISO image and serial log of the machine, if only one runs |
| `build/machines/<number>/` | the same for each machine, if several run |
| `build/kernels/<features>.efi`, `.map` | each kernel that was built, with its link map for the addresses of a panic |

The end of a run says how many passed, failed and were skipped. Skipped means that this computer lacks something, and
the reason is printed: a firmware with Secure Boot, `usb-redir` in QEMU, WHPX, an x2APIC (QEMU 9.0), or
what the programs in C need. `a9-c-library`, `a9-lua` and `a9-lua-suite` want clang; for the two with Lua fetch the
sources once, in the folder of the programs:
`cargo xtask port lua` and `cargo xtask port lua --tests <folder>`.

## When one fails

1. Read the last lines: they name the step and what it waited for. Then read the log.
2. Run it alone with `--jobs 1`, and with `--patience 3` if the computer was busy.
3. Look at the free room with `df`. When the disk of the computer is full, QEMU stops a machine without a word and the
   scenario waits until its time is over.
4. If sound has gaps with four processors, try `option qemu -accel tcg,thread=single`: if it passes then, the computer
   was too slow.

Change a scenario only if what it tests was meant to change, never to hide a fault.

## Writing one

Put a file into `tests/scenarios/`, with a name that begins with its [group](scenario-list.md). Begin with a comment that
says what it tests.

```
# The prompt writes a file, and it is on the disk after the shutdown.
option features test-mirror,start-windows
wait-serial "shell? /> " 120
line "echo kept > /tmp/kept.txt"
wait-serial "shell? /> " 20
line "shutdown"
wait-exit 60
reject-serial "kernel panic"
host-file "/tmp/kept.txt" "kept"
```

* One command in a line, `#` begins a comment, double quotes keep words together. `\"`, `\\` and `\n` work inside them.
* Lines with `option` say something about the machine before it starts. All others are steps, done in their order.
* `test-mirror` puts what programs show into the log; without it you see only what the kernel says. `start-windows`
  opens a File Explorer and a Command Prompt at the start. Leave it out to test a start as users have it.
* After every scenario the runner checks the volume of the system itself, unless the scenario has damaged it.

### Waiting

The computer may be busy, so wait for what you need and not for a time:

| Before | Use |
|---|---|
| a key or a click | `wait-serial` for the line that says that the window or the menu is there; `wait-pixel` where no line says it |
| a `shot` | `wait-idle`: what the log says is not on the screen yet |
| the next command at the prompt | `wait-serial` for the prompt. A window keeps 64 keys and loses the rest |
| a line whose order with another program is not fixed | `wait-aside` for one of the two |
| something that must not come | `sleep`. Nowhere else |

`wait-log` also takes lines that are already there. `wait-idle` does not see programs that wait for a time, such as a
notification that goes after eight seconds.

### Numbers that change

Do not write out free space, file sizes or counts that change with every program. In every text that is looked for:

| Write | It stands for |
|---|---|
| `{n}` | any number |
| `{n:<name>}` | a number that is remembered: the same name has to be the same number from then on |
| `{key:<name>}` | a recovery key, remembered in the same way |
| `{more}` | behind a name in a list: more names, or none |

You can use a remembered number in `type`, `line` and the paths of `host-` steps, and compare two with `at-most`.

### Repeating, and steps for one file system

`repeat <times>` ... `end` does the steps between them so many times. `sleep 100 7` in there is 7 ms longer each round.
`on-fat32` or `on-duff` in front of a step does it only on that file system.

### A new option or step

Add a function to the file of its area in `xtask/src/script/`, a line in its table `AREA`, and a description at the top
of the file. A test fails without the description. Then add it to [Options and steps](scenario-steps.md).

## Builds for tests

`option features` builds the kernel with features that no released build has:

| Feature | What it does |
|---|---|
| `test-mirror` | copies to the log what programs and the desktop show, measures how quickly windows react, and stops the kernel when two locks are taken in both orders. Believes the key of the tests |
| `start-windows` | opens a File Explorer and a Command Prompt at the start |
| `crash-test` | gives the prompt the command `crash`, lets `option free-memory` work, and makes F12 on the desktop crash the desktop |
| `small-screen` | uses 640x480 at most |
| `check-painting` | paints every picture twice and panics at a wrong pixel. Worth a run after a change in the desktop |
| `next-version`, `fails-at-start` | a later version for updates; one that fails in the way that `fails=` in the boot options names (`kernel/src/start/failure.rs`) |
| `ask-alone`, `test-unlock` | asks for the password of a disk on one that is not encrypted; opens an encrypted disk by `unlock=` in the boot options |
| `lose-messages`, `messages-stop`, `no-messages` | interrupts of devices never arrive, stop after the first hundred, or use lines only |
| `sleeping-adapter`, `sleeping-controllers` | the firmware has left the network adapter, or all controllers and bridges, asleep |
| `force-x2apic`, `force-msi-x`, `force-pch`, `force-i210` | code for hardware that QEMU lacks, run on what it has |
| `stand-in-guards` | pretends that the processor has the guards IBRS, IBPB, STIBP and `verw` |
| `played-i2c` | plays I2C controllers with touchpads and keyboards (`kernel/src/drivers/i2c/played.rs`) |
| `stream-test` | tries the streams of the USB driver |
| `fixed-places` | loads programs at the address that all had up to 0.6 |
| `brief-look` | finds too few random numbers at the start |

### The command `crash`

It makes the kernel, the prompt or a disk fail on purpose. The comments at the top of `DuffOS-Apps/prompt/src/crash.rs`
and of the files beside it describe every form.

| Command | What it is for |
|---|---|
| `crash`, `crash fault`, `crash stack`, `crash lock`, `crash mutex`, `crash scheduler`, `crash disk`, `crash writing` | a panic, and where it happens |
| `crash program`, `crash stall`, `crash hang` | the prompt itself does what it may not, or no longer answers |
| `crash skip <n>`, `crash acpi-off` | the next shutdown passes over its first ways |
| `crash memory ...`, `crash free`, `crash programs <n> <path>` | memory that is taken, refused or lost |
| `crash stress <seconds> <n>`, `crash shares`, `crash keys` | processors under load, how they are shared out, how quickly the screen follows |
| `crash guard <question>` | a question of the panel for passwords |
| `crash users ...`, `crash volumes ...`, `crash files ...` | what Settings and the system do with users, volumes and open files |
| `crash disks ...` | the disks without the file system. **`write`, `scratch` and `busy` destroy what is there** |
| `crash usb ...`, `crash firmware ...`, `crash event <n>`, `crash acpi ...`, `crash way ...`, `crash update <version>` | USB devices, firmware, ACPI events, the way into the kernel, an update for the next start |

`faults.app` does what a program may not do: `faults.app` alone lists its modes, `DuffOS-Apps/faults/src/main.rs`
describes them. `beep.app` plays tones, and misbehaves while it does.

## Known limits

* The first scenarios were written against QEMU 11.1 for Windows; the CI runs them in the QEMU 8.2.2 of Ubuntu 24.04.
  Today's were never all run under Windows. See [What the CI does](../building/ci.md).
* `m8-iso-memory-*` depend on how much memory the firmware keeps for itself.
* `m9-usb-*` name ports as QEMU's controller has them: four sockets, each one port for USB 3 (1 to 4) and one for USB 2
  (5 to 8). The build tool refuses more than three devices at the controller, because QEMU adds a hub for the fourth.
* The USB lab, the network lab and the played devices follow our own reading of the specifications. That a real device
  works they do not show.
* That sound has no gaps on a real computer no scenario shows: one of ten pieces of 50 ms may be missing.
