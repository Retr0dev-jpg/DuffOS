# Untested hardware

**Code:** `kernel/src/drivers/`, `kernel/src/acpi/`, `kernel/src/arch/`, `bootmgr/`

**DuffOS has run in QEMU only, and up to 0.6.0 in VMware Workstation. It was never run on a real computer.** This page
says for each part what an emulator has shown and what has never run. What no test covers for other reasons is in
[What is not covered](not-covered.md); how to try the parts is in [A first try on a PC](first-pc.md) and the lists it names.

"The build tool plays it" means that `cargo xtask` pretends to be the device, after our own reading of the specification. If
we have read it wrongly, device and driver are wrong in the same way, and the test passes.

## The computer and its firmware

| Part | What has run | What never ran |
|---|---|---|
| Firmware | OVMF: boot manager, entries, Secure Boot, settings of the next start | any other. Some sort or forget their entries, write slowly, start `BOOTX64.EFI` whatever the entries say, or fail when a variable is written |
| Tables of the firmware (AML) | QEMU's, of 8 KiB, and those written for the tests | those of a real board, which are some thirty times as long and use hardware and locks together with the firmware. `acpi=off` leaves them out |
| Several processors | two to eight, emulated | real ones, more than eight, two kinds of cores |
| Guards against Spectre, Meltdown and the like | separate page tables, on emulated processors | most guards: QEMU offers no IBRS, STIBP, IBPB or `verw`. That they close anything was not measured |
| AVX-512, and the exception for a mistake in SSE | nothing | all: written, never run |
| 5-level paging | with a kernel changed for it | the kernel as it is: no firmware at hand turns it on |
| Resting and speed of the processors, the clock that does not tick | the first way to rest; 25 minutes without work | deeper rest, a speed that is set, what it saves, a whole day |
| Interrupts by message and by line | AHCI, NVMe, xHCI, network adapters | a real chipset; a line behind two bridges, or one that has to be switched on first |
| Random numbers of the firmware | what QEMU passes on | a real generator |

## Screen

| Part | What has run | What never ran |
|---|---|---|
| Order of the colours | blue-green-red | red-green-blue, bit masks, 30 bits: written, tested on the build machine at most |
| The size that a screen names (EDID) | tested on the build machine | on a machine: neither OVMF nor VMware's firmware passes an EDID on |
| Another size while the system runs | QEMU's `VGA`, `bochs-display` and `vmware-svga` | VMware, VirtualBox, Xen; more than one screen |
| How fast the desktop paints | nothing was measured | any real screen |

## Disks

| Part | What has run | What never ran |
|---|---|---|
| SATA, NVMe and USB disks | QEMU's, also failing and pulled out ones | a real NVMe disk, or one of VMware; USB disks over 2 TiB |
| Sectors of 4096 bytes | NVMe and USB in QEMU | SATA, but for a controller made up for it; a real one |
| DuffFS, **the usual file system** | power cuts at every write, hundreds of thousands of damaged volumes | a real disk. Against one that says a flush is done when it is not, no journal helps |
| The report of a panic on the disk | SATA and NVMe in QEMU | a real controller in the middle of something |
| An encrypted disk, and swap | SATA, NVMe and USB in QEMU | how long a password takes, how much a fast disk slows down, whether a keyboard is ready that early |
| Installing beside another system | a Windows and a Linux made for the tests, with a small program in their place | a real Windows or Linux, and what their updates do afterwards |

## USB

| Part | What has run | What never ran |
|---|---|---|
| xHCI controllers | QEMU's and VMware's | 64-byte contexts, scratchpad buffers, a controller that the firmware still uses, a warm reset, a stall on a bulk endpoint. Many real ones need some of these |
| Hubs | five in a row, of USB 1 | real ones of USB 2 and 3; **a slow device behind a fast hub**, as in most docks |
| Low-speed devices | nothing | many keyboards and mice with a cable |
| Sticks and card readers | disks of QEMU up to 1 GiB, a card reader that is played | any stick from a shop, and one that lies about its size or about what it has written |
| Mice, tablets, touch screens | QEMU's, and a few the build tool plays | real ones, which describe themselves in many ways |
| Streams (sound, cameras) | at 12 and 480 Mbit/s, up to 640x480 and ten pictures a second | USB 3, 1280x720, 30 pictures a second, a bus without room for a stream |
| Headsets, cameras, printers | those the build tool plays, and QEMU's loudspeaker | any real one. **Nothing was ever printed on paper** |

## Inside a laptop

| Part | What has run | What never ran |
|---|---|---|
| Battery, plug, lid, brightness, heat, fans | tables written for the tests (`tests/acpi/`) | any real one; screens whose firmware has no program for the brightness |
| Embedded controller | played by two devices of QEMU | a real one |
| Touchpads on I2C | a controller that a test kernel plays | **real controllers of Intel and AMD. Their clock, their private registers and their interrupts are partly guessed** |
| How a touchpad feels | nothing | the speeds and times at the top of `crates/hid/src/touchpad.rs`, which were made up on paper |
| Keys with Fn | events of the test tables | what real firmwares send |

## Network, Bluetooth and sound

| Part | What has run | What never ran |
|---|---|---|
| Intel adapters | 82540EM, 82545EM, 82574L, 82576 | all others in the table of [The network](../guide/network.md): written from documents |
| Realtek adapters | RTL8139C+ | those for PCI Express (RTL810xE, 8111, 8168), and the **RTL8125, which has the least behind it** |
| Links | 1000 Mbit/s, full duplex | 10 or 100 Mbit/s, half duplex, an adapter that does not come out of its reset |
| Printers on the network | those the build tool plays | real ones. Likely trouble: the back of the sheet, margins, a printer that wants a job made first |
| Bluetooth | an adapter and eight devices that the build tool plays | any real adapter, and the radio |
| Intel HD Audio | QEMU's controllers and its codecs with two or three parts | codecs of real computers, with some thirty; headphones plugged in while something plays; a codec that cannot change its volume |

What DuffOS has no driver for at all is in [Known limitations](../guide/limitations.md).
