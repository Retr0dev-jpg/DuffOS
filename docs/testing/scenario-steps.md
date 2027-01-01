# Options and steps of a scenario

**Code:** `xtask/src/script/`, `xtask/src/lab.rs`, `xtask/src/lab_tls.rs`, `xtask/src/lab_printer.rs`, `xtask/src/usblab/`, `tests/acpi/`, `tests/certificates/`, `tests/secure-boot/`

This is the reference of what a [scenario](scenarios.md) can say. Each section names the file in `xtask/src/script/`
whose first comment has every detail. Words in `<...>` are values, those in `[...]` can be left out. A time `[secs]` is
how long a step waits at most.

## The machine: `options.rs`

| Option | What it does |
|---|---|
| `option features <list>` | builds the kernel with these [features](scenarios.md#builds-for-tests), with commas between them |
| `option memory <MiB>` | memory of the machine; 512 otherwise |
| `option cpu <model>` | processor by QEMU's name; `max` otherwise |
| `option accel <name>` | `tcg` (usual) or `whpx` |
| `option clock <date> <time>` | what the clock shows at the start: `2026-07-01 10:20:00` |
| `option acpi-table <name>` | one more table of the firmware, `tests/acpi/<name>.aml` |
| `option no-reboot` | QEMU ends when the guest restarts |
| `option needs x2apic` | skips the scenario where QEMU lacks this |
| `option qemu <arguments>` | any other argument of QEMU; `-smp <n>` for the processors |

With an ACPI table the machine has four bytes at the ports 0xe0 to 0xe3 that say what its devices do. `monitor "o /b 0xe1
55"` sets one, and `crash event <n>` has the firmware report it. What they mean stands in `tests/acpi/<name>.asl`. For
`laptop`: 0xe0 lid (bit 0), on battery (bit 1), no battery (bit 2); 0xe1 charge in per cent (0 is 100); 0xe2 temperature
(0 is 40 degrees); 0xe3 brightness (0 is 80 per cent).

## The firmware and the start: `firmware.rs`

| Option | What it does |
|---|---|
| `option keep-firmware` | goes on with the variables of the firmware that the scenario before left |
| `option secure-boot [setup]` | a firmware with Secure Boot and the certificate of the tests; with `setup` one without keys |
| `option signature <whose>` | who has signed kernel and boot manager: `none`, `test`, `another`, or `damaged` |
| `option boot-options <words>` | writes `\DUFFOS\OPTIONS.TXT` |
| `option free-memory <KiB>` | how much free memory the kernel begins with, a multiple of 4. Needs the feature `crash-test`. Use this, not `option memory`, for a system with too little |
| `option start-settings <what>` | the copy of the settings in `\DUFFOS\SETTINGS.TXT`: lines of it, `damaged` or `newer` |
| `option next-start <word>` | what the last start asked for, in `\DUFFOS\NEXT.TXT`: `safe`, `choices`, `recovery`, `check` or `damaged`. For disks without the boot manager |

## Disks before the start: `disk.rs`

| Option | What it does |
|---|---|
| `option media <what>` | starts from `disk` (usual), `iso`, `iso+disk`, `iso-as-disk` or `target`, the first further disk |
| `option keep-image` | goes on with the disks that the scenario before left |
| `option disk-bus <bus>` | `sata` (usual), `nvme`, `usb`, `usb2`, `usb@<port>` or `virtio`, for which there is no driver |
| `option sector-size <bytes>` | 512 or 4096. The image has 530 MiB with 4096 |
| `option file-system <name>` | `duff` (usual) or `fat32`. The ISO image always has FAT32 |
| `option disk-size <MiB>` | a disk larger than the image |
| `option disk-locked [silently]` | a USB disk whose switch against writing is on |
| `option swap <MiB>` | a partition for memory of programs |
| `option encrypt <password> [<key> [<MiB>]]` | encrypts the volume of the system. The feature `test-unlock` opens it without the question |
| `option users <name>[:<password>][:standard] ...` | users on the volume. The first is an administrator and has the files of `/Home` |
| `option add-file <host> <guest>` | puts a file of the repository on the volume |
| `option add-files <host> <folder> <n>` | the same file many times, as `001.txt` and so on |
| `option port <folder> <guest>`, `option port-tests <folder> <guest>` | builds a program in C from the folder of the programs; its own tests |
| `option boot-files <change>` | changes a disk with the boot manager: see below |

### Further disks

`option target-disk <MiB> [<contents>] [<bus>] [<sectors>] [later]` adds a disk. They are called `target`, `target2`,
`target3` and so on.

| Contents | What is on it |
|---|---|
| nothing said | zeros |
| `mbr` | the partition table of an old computer |
| `system`, `installed` | DuffOS as on the image; the same with identifiers of its own |
| `setup`, `windows+setup` | DuffOS as *Install DuffOS* puts it there, alone (512 MiB at least) or beside another system (700 MiB) |
| `windows`, `bitlocker`, `dynamic`, `damaged`, `linux` | another system, played by `tests/stand-in/` |
| `fat32:STICK`, `duff:STICK`, `fat32:STICK+duff:DATA` | volumes with a few files. `duff:SAFE:Password[:<key>]` is encrypted. `mbr/`, `whole/` or `redivided/` in front changes the partition table |
| `locked`, `strange`, `strange-table` | disks that cannot be opened, or that nobody should trust |
| `swap` | nothing but a partition for swap |

`<sectors>` is 512, 4096, `512-on-4096` or `4096-on-512`; the last two were made for the other size. With `later` a USB
disk is not there until `usb-plug target`. The bus `card` puts it into the card reader of the USB lab. To make a stick
slow: `monitor "block_set_io_throttle target 0 0 65536 0 0 0"`.

### Boot files

`option boot-files <change>` with one of these:

| Change | What it does |
|---|---|
| `update [<features>]` | a later version waits to be tried at this start |
| `update-without-programs [<features>]` | the same without its programs |
| `version [<features>]` | a later version is on the volume only |
| `before`, `damaged-before`, `older-before` | a version that was used before: whole, damaged, or from before DuffFS |
| `damaged-record`, `no-record`, `no-kernel` | the record of the start or the kernel is damaged or gone |
| `little-room <KB>`, `nearly-full <KB>` | leaves so much room on the EFI partition, or on the volume |

### Damage and failures

| Option | What it does |
|---|---|
| `option disk-fault <kind> <n> [<disk>]` | every `read` or `write` of sector n fails; `write:3` fails three times only. In place of a number: `free+<n>` from the free room on, `swap+<n>`, `record`, `kernel`, `start-settings`, `next-start` |
| `option zero-sector <n> [<disk>]` | fills a sector with zeros |
| `option damage <what> [<paths>] [<disk>]` | FAT32: `circle`, `folder`, `crossed`, `mark`. DuffFS: `lost`, `crowded`. Both: `size`, `names` |
| `option repair-cut-off`, `option newer-volume <what>` | a repair that was not finished; a volume of a later version, `only-to-read` or `unreadable` |
| `option formatted-over` | the encrypted partition looks as if Windows had formatted it |
| `option record-writes [<disk>]` | records every write, for `host-cuts` and `host-synced` |

## Packages and updates: `packages.rs`

`<makers>` is `test-maker`, whom a test build knows, `anna` or `eve`, whom nobody knows, several with `+`, or `nobody`.
A guest path `lab:/duffos/clock.duff` puts the file on the web server of the lab instead.

| Option | What it does |
|---|---|
| `option signed-package <sample> <makers> <guest> [<damage>]` | signs a package. Damage: `wrong-signature`, `for-an-update`, `longer` |
| `option signed-package <program>.app <makers> <guest> [<word>]` | makes a package of a program first. Word: `build-<n>`, `asks-<permissions>`, `asks-nothing`, `asks-permissions`, `before-<permissions>` (version 0.0.0), `called-<name>` |
| `option package-that-needs <program> <guest> <needs>` | adds a line such as `clock >= 2.1.0` |
| `option packages-of <program> <folder> <count> <needs>` | many small packages, for a long list |
| `option update-file <makers> <guest> [<features> [<what>]]` | an update to a later version in one file. What: `wrong-signature`, `kernel-none`, `kernel-another` |

## Keyboard, mouse and USB ports: `input.rs`

| Option or step | What it does |
|---|---|
| `option usb [<device>...]` | a USB controller with `keyboard`, `mouse`, `fast-keyboard`, `fast-mouse`, `tablet`, `pen-tablet`, `hub`, `network`, `adapter`, `loudspeaker`. `hub@1`, `keyboard@1.2` name the port. Three at most, disks included; what is behind a hub does not count |
| `option usb-interrupts <how>` | `msi-x` (usual), `msi` or `line` |
| `key <name>`, `key-down <name>`, `key-up <name>` | QEMU's names: `ret`, `esc`, `ctrl-c` |
| `type "<text>"`, `line "<text>"` | types; `line` waits until the prompt has the keyboard, and presses Enter |
| `keyboard <layout>` | types as on this layout from now on. The layout of the guest is set in the guest |
| `mouse-to <x> <y>`, `mouse-move <dx> <dy>`, `mouse-drag-to <x> <y>` | moves the pointer, or drags |
| `mouse-click`, `mouse-double-click`, `mouse-right-click`, `mouse-down`, `mouse-up` | buttons |
| `mouse-wheel <dz>`, `mouse-side-click back` or `forward` | the wheel, down if negative; side buttons, on a USB mouse only |
| `tablet-to <x> <y>` | the pointer of the USB tablet |
| `screen <width> <height>`, `resized <width> <height>` | tells the runner the size of the screen: after a restart, or while the system runs |
| `usb-plug <device>`, `usb-unplug <device>` | also for further disks on USB, by name |
| `usb-in-and-out <device> <times> "<text>" "<text>"` | in and out, waiting for a text each time |

The runner takes the screen for 1280x800, or 640x480 with the feature `small-screen`. Port 1 of the controller is port 5
in the log, and port 1 for devices of USB 3.

## Waiting, looking, ending: `expect.rs`

| Step | What it does |
|---|---|
| `wait-serial "<text>" [secs]` | waits for new text in the log (90 s) |
| `wait-aside "<text>" [secs]` | the same, and the next `wait-serial` begins at the same place |
| `wait-log "<text>" [secs]` | waits until the text is anywhere in the log |
| `expect-serial "<text>"`, `reject-serial "<text>"` | fails if the text is not there, or is |
| `at-most-lines <count> "<text>"` | fails if more lines have the text |
| `at-most <number> <limit> [<times> [<more>]]` | compares two numbers, written out or by the name from `{n:<name>}` |
| `wait-pixel <x> <y> <rrggbb> [secs]` | waits for a colour (10 s) |
| `wait-idle [secs]` | waits until no processor works (60 s). Not with an accelerator |
| `sleep <ms>` | waits for a time |
| `shot <name> [<device> [<head>]]` | a screenshot in `build/shots/` |
| `monitor "<command>"`, `expect-monitor "<command>" "<text>"` | a command for QEMU's monitor; fails unless the answer has the text |
| `wait-exit [secs]`, `quit` | waits until the machine has ended (60 s); ends it now |

## Looking at disks: `disk.rs` and others

Most of these come after the machine has ended (`wait-exit` or `quit`). They look at the volume of the system until
`host-on` names another.

| Step | What it checks |
|---|---|
| `host-on <disk> [<partition>]` | chooses `image`, `target` ... and a partition, such as `"EFI System"` |
| `host-file "<path>" "<text>"`, `host-missing "<path>"`, `host-ls "<dir>"` | a file has the text; a path is not there; lists a folder |
| `host-rights "<path>" "rw r- 2"` | rights of owner and others, and the number of the owner (DuffFS) |
| `host-same ["<partition>"]` | disk or partition is byte for byte as it was made |
| `host-same-outside "<partition>" ...`, `host-same-files "<partition>"` | everything but these is unchanged; every old file is still there |
| `host-table <disk> ["<text>" ...]`, `host-verify <disk> ["<partition>" ...]` | the partition table; the same with `sgdisk` and `fsck.vfat` (`foreign.rs`) |
| `host-image <disk> "<path>" <n> [part]` | the file is an image of the disk, but for n sectors |
| `host-swap <disk> <pages>` | so many pages were moved there, all encrypted |
| `host-unlock "<password>"`, `host-locked "<password>"`, `host-absent "<text>"` | this opens the volume; it does not; the text is nowhere on the disk |
| `host-cuts [<n>]` | lets the power go after every recorded write, or n of them, and wants a DuffFS volume in order each time |
| `host-synced <path> <text>` | while the machine runs: the file would survive a power cut now |
| `host-pages "<path>" ["<text>" ...]` | a PDF that DuffOS has printed |
| `host-bytes "<path>" <count>` | a file from `lab bytes` (`network.rs`) |
| `host-archive "<path>" "<text>" ["<name>"]` | an archive, by `unzip`, `tar` or `gzip` (`archives.rs`) |
| `host-backup "<store>" "<path>" "<original>" ...`, `host-backup-without "<store>" "<text>" ...` | the newest backup has just these files; no backup has the text (`backups.rs`) |
| `expect-memory "<text>"`, `reject-memory "<text>"`, `reject-disk-key` | while the machine runs: the text, or the key of a disk, is in its memory or not (`memory.rs`) |

Steps that need a program this computer lacks are passed over, and say so.

## The network lab: `network.rs`

`option network <kind>` gives the machine `none` (usual), `lab`, `silent` (a cable with nobody at the end) or `user`
(QEMU's own network, closed). `option adapter <model>` is `e1000` (usual), `e1000e`, `e1000-82545em`, `igb`, `rtl8139`,
or `pcnet` and `virtio-net-pci`, for which there is no driver.

The lab is a machine that the build tool plays, 10.77.0.1. Nothing leaves your computer. It offers DHCP (10.77.0.50 for
two hours), names (`gateway.lab`, `files.lab`, `time.lab`, `printer.lab`, `old-printer.lab`, `silent.lab`), time, a web
server on port 80, echo on port 7, and printers on port 631 and at 10.77.0.9 port 9100. 203.0.113.7 and 203.0.113.8 are
two servers on its Internet.

Change it with a step, or with the same words behind `option lab` before the start:

| Words | What they do |
|---|---|
| `lab dhcp off` or `on`, `lab names ...`, `lab time ...` | a service stops answering, or answers again |
| `lab lease <seconds>`, `lab time <date> <time>` | length of the leases; another time, in UTC |
| `lab name <name> <address>` | one more name |
| `lab file <path> "<text>"`, `lab bytes <path> <count>`, `lab chunks <path> "<text>"` | files of the web server |
| `lab page <path> <what>` | `redirect <to>`, `cut <count>`, `stall <count>`, `endless`, `spoil` |
| `lab catalogue <folder> <date> [<time>] [<makers>] [wrong-signature] [without <file>]...` | a signed catalogue of the packages there |
| `lab https <certificate> [1.2]`, `lab https off` | encrypts on port 443, with `good`, `expired`, `othername` and others. Trust them with `option add-file tests/certificates/root.der /System/Certificates/lab.der` |
| `lab printer paper out` or `in`, `lab printer thinks <ms>` | the printers |
| `lab router other` or `own` | the router is another device |
| `lab router6 on [<network>]`, `off`, `dhcp`, `taken <count>`, `many`, `rubbish` | a router for IPv6 |

These are steps only:

| Step | What it does |
|---|---|
| `cable out`, `cable in` | pulls the cable, puts it back |
| `lab connect <port> "<text>" [last or stay] [from <address>]` | connects to the machine and sends a line |
| `lab knock tcp <port>`, `udp <port>` or `ping`, with `[again] [from <address>]` | one frame, and what came back: open, closed, unreachable, answered, no answer |
| `lab heard`, `lab flood <count>`, `lab echo "<text>"` | counts the frames of the machine; sends nonsense; speaks over UDP |
| `wait-lab "<text>" [secs]`, `expect-lab "<text>"`, `reject-lab "<text>"` | what the lab says it has seen |
| `lab-pages <number> ["<text>" ...]`, `lab-printed <number> <file>` | a document that came to a printer |

## The USB lab: `usb_lab.rs`

`option usb-lab <device>` adds a USB device that the build tool plays. Words behind it, or behind `usb-lab plug`, change
how it behaves; the comment at the top of each file in `xtask/src/usblab/` explains them.

| Device | Words | Steps, each behind `usb-lab` |
|---|---|---|
| `nkro-keyboard` | | `key <name> [down or up]`, `type "<text>"` |
| `touchpad` | `hybrid`, `stubborn`, `without-mouse`, `rubbish` | `touch <x>,<y> [to <x>,<y>] in <ms> [pressed] [stays]`, `tap [<fingers>]`, `lift`; join with `and` and `then` |
| `echo` | `silent`, `stalls`, `full`, `many`, `with-keyboard` | `ring` |
| `printer` | `postscript`, `ipp`, `old`, `secret`, `rubbish`, `moody`; `slow`; `no-serial`, `another` | `paper out`, `paper in`, `say "<text>"` |
| `headset` | `converter`; `fast`, `slow`; `cd`; `nonsense`, `stalls`, `silent`, `late`; `keys` | |
| `camera` | `fast`, `bulk`; `two`; `slow`, `torn`, `rubbish`, `silent`, `refuses`, `h264` | |
| `card-reader` | a card for each slot, `empty` or `unusable`; `locked`, `locked-silently`, `restless` | `card <card> [in <slot>] [after <n> writes]`, `card out [of <slot>]`, `lock`, `unlock` |
| `bluetooth` | `old`, `another`, `vague`, `needs-file`, `low-energy`, `silent` | see below |
| `liar` | the name of its lie, from `xtask/src/usblab/liar.rs` | |

All can be pulled out and put back: `usb-lab unplug`, `usb-lab plug [<words>]`.

| Step | What it does |
|---|---|
| `wait-usb "<text>" [secs]`, `expect-usb "<text>"`, `reject-usb "<text>"` | what the USB lab says it was told |
| `usb-pages <number> ["<text>" ...]` | a document that came to the printer |
| `usb-sound <number> <Hz> <ms> [alone]` | a tone that the headset has played |

Before `usb-lab unplug`, wait for what comes of the last key or touch: reports that were not fetched are lost.

The steps for devices around the `bluetooth` adapter:

| Step behind `usb-lab` | What it does |
|---|---|
| `near`, `away`, `sleep` or `wake <device>` | switches it on, takes it away, has it sleep or call |
| `take <device>` | `key`, `type`, `move <right>,<down>`, `wheel <turns>`, `click`, `button down` or `up` are done with it |
| `type-the-number [<digits>]`, `show-the-number` | the number while pairing |
| `refuses`, `garbles`, `falls-silent`, `short-keys`, `forgets`, `impostor`, `decrypts`, `intrudes` or `good <device>` | it misbehaves from now on, or is good again |
| `stranger`, `dies`, `fails`, `babbles` | an unknown keyboard calls; the adapter itself goes wrong |

## Sound: `sound.rs`

`option sound [<device>...]` records what the machine plays in `sound.wav` in the folder of the machine, and adds `hda`,
`hda-line`, `hda-ich9`, `hda-micro`, `hda-empty` or `usb`.

| Step | What it does |
|---|---|
| `wait-sound <ms> [secs]` | waits until the machine has played so much longer |
| `host-sound <Hz> <ms> [alone] [left or right]` | the tone was heard so long; `440+1000` are two at once. Each step looks behind the place that the last one found |
| `host-silence [<ms>]` | nothing was heard, or silence for so long |
| `host-played-at-most <ms>` | no device played longer |
