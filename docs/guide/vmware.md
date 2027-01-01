# Running in VMware

## The quick way

```
cargo xtask vmware
```

writes a complete virtual machine to `build/vmware/`:

| File | What it is |
|------|------------|
| `DuffOS.vmx` | the machine |
| `DuffOS.vmdk` | the description of the disk |
| `DuffOS-flat.vmdk` | the contents of the disk, a copy of `build/duffos.img` |

Open `DuffOS.vmx` in VMware Workstation or Player (File > Open) and power it
on. The serial port of the machine is written to `build/vmware/serial.log`.
The machine must be powered off when `cargo xtask vmware` runs again.

That machine has a SATA disk and no USB controller, so that its keyboard
and mouse are PS/2 devices. A second one, for the USB drivers, is written
by

```
cargo xtask vmware --usb
```

to `build/vmware-usb/`, with the same three files: it has no SATA
controller but a USB 3 controller, the disk is a USB disk on it, and the
keyboard is a USB keyboard (see [With a USB controller](#with-a-usb-controller)).

## The settings, for a machine made by hand

| Setting | Value |
|---------|-------|
| Guest operating system | Other > Other 64-bit |
| Firmware type | **UEFI** (not BIOS), Secure Boot **off** |
| Processors | 1 or more; DuffOS uses all of them. (In VMware it was only run with one) |
| Memory | 512 MB (128 MB works too; below 96 MB VMware does not start a UEFI machine at all) |
| Hard disk controller | **SATA**. (There is a driver for NVMe disks since phase 7; VMware's NVMe controller was never tried with it) |
| Hard disk | "Use an existing virtual disk": `build/vmware/DuffOS.vmdk` |
| USB controller | remove it (keyboard and mouse are then PS/2 devices), or see [With a USB controller](#with-a-usb-controller) |
| Network adapter | **NAT**, or any other choice; the adapter has to be `e1000e` or `e1000` (see below). Without an adapter DuffOS starts as well, without a network |
| Sound card | what VMware calls *HD Audio* is a device that DuffOS has a driver for since phase 7. It was never tried there; without a sound card everything else is the same |
| Printer | not used; remove it or leave it |
| Serial port (optional) | "Use output file", to keep the log |

Step by step in the New Virtual Machine wizard: choose *Custom (advanced)*;
hardware compatibility *Workstation 14.x* or later; *I will install the
operating system later*; guest *Other*, version *Other 64-bit*; firmware
*UEFI* without Secure Boot; one processor; 512 MB; network *NAT*; SCSI
controller as proposed (it stays unused); disk type **SATA**; *Use an
existing virtual disk* and pick `DuffOS.vmdk` (keep its format if asked).
Afterwards remove the USB controller in the settings of the machine.

The same settings as lines of a `.vmx` file:

```
guestOS = "other-64"
firmware = "efi"
uefi.secureBoot.enabled = "FALSE"
memsize = "512"
sata0.present = "TRUE"
sata0:0.present = "TRUE"
sata0:0.fileName = "DuffOS.vmdk"
usb.present = "FALSE"
ethernet0.present = "TRUE"
ethernet0.virtualDev = "e1000e"
ethernet0.connectionType = "nat"
ethernet0.startConnected = "TRUE"
ethernet0.addressType = "generated"
serial0.present = "TRUE"
serial0.fileType = "file"
serial0.fileName = "serial.log"
```

Why these matter: DuffOS boots only through UEFI; a disk has to be on an
AHCI controller, which is what VMware's SATA controller is, on an NVMe
controller, which was not tried in VMware, or be a USB disk, and not on an
IDE or SCSI controller; and without a USB controller VMware makes the
keyboard and the mouse PS/2 devices, which is the simplest machine and the
one that was tried most. The network adapter has to be one of Intel's, which
the line `ethernet0.virtualDev` says: `e1000e` (an 82574L) or `e1000` (an
82545EM). A machine made with the wizard for a guest *Other 64-bit* gets
`e1000` by itself. The other two (`vmxnet3`, which is VMware's own, and
`vlance`, an AMD PCnet) are named in the log and left alone. Of several
adapters DuffOS uses one, the first with a cable in it. The machine as
`cargo xtask vmware` writes it (`e1000e` on NAT) was gone through by
keyboard in VMware Workstation 26, with DuffOS 0.6.0: the address from
VMware's DHCP server, the time from the network, a ping to the gateway and
to `example.com`, `nslookup`, `curl` with a page of the internet, giving the
address back and renewing it, and the shutdown. The driver has changed since
(this adapter now interrupts, instead of being looked at 100 times a second)
and has not been run in VMware again. VMware's `e1000` was not tried; it is
the same model as QEMU's `e1000-82545em`, which a scenario starts.

## With a USB controller

`cargo xtask vmware --usb` writes a machine with these lines in place of
the three `sata0` lines:

```
usb.present = "FALSE"
usb_xhci.present = "TRUE"
usb_xhci:0.present = "TRUE"
usb_xhci:0.deviceType = "disk"
usb_xhci:0.fileName = "DuffOS.vmdk"
usb_xhci:0.readonly = "FALSE"
keyboard.vusb.enable = "TRUE"
```

`usb_xhci` is the controller VMware's settings call "USB 3.1" (xHCI);
`usb.present = "FALSE"` leaves out the two older ones. The `usb_xhci:0`
lines make the virtual disk a USB disk on its first port; VMware's settings
dialog has no place for that, so it has to be written into the file. The
last line gives the machine a USB keyboard, through which VMware then sends
everything that is typed.

What DuffOS 0.6.0 found on that controller, from the log of such a machine:

```
[  OK  ] Initialized USB controller at 03:00.0 (xHCI 1.0, 8 ports, 64 of 127 device slots, 64-bit addresses, 32-byte contexts)
[  OK  ] Detected USB device on port 1: Virtual USB Mass Storage [0e0f:0005], SuperSpeed, mass storage
[ INFO ] USB device on port 5 is not used: VMware Virtual USB Mouse [0e0f:0003], full-speed, input device without the boot protocol
[  OK  ] Detected USB device on port 6: VMware Virtual USB Keyboard [0e0f:0006], full-speed, keyboard
[ WARN ] USB hub on port 7 (VMware Virtual USB Hub [0e0f:0002], full-speed) — hubs are not supported; the devices behind it are not reached
[ WARN ] USB hub on port 8 (VMware Virtual USB Hub [0e0f:0002], high-speed) — hubs are not supported; the devices behind it are not reached
[  OK  ] Enumerated USB devices (5 connected, 2 in use, 8 ports)
[  OK  ] Detected USB disk on port 1 as disk 0 (VMware Virtual Storage, 128.0 MiB, 262144 sectors)
```

* The disk and the keyboard are used. This is the machine the USB drivers
  were checked with in VMware; see [Testing](../testing/README.md).
* VMware's USB mouse reports positions on the screen instead of movement and
  has no boot protocol, so DuffOS 0.6 left it alone. Since phase 7 DuffOS
  reads what a device says about its own reports, and uses mice and tablets
  like this one: the line should end in `input device` now, one that begins
  with `Started USB tablet driver` should follow it, and the pointer should
  stand where the pointer of the host is. **That was not run in VMware yet**,
  and nothing that can be scripted moves the pointer there. The machine still
  has its PS/2 mouse.
* The two hubs are VMware's place for devices of the host computer that are
  handed to the machine (Removable Devices). DuffOS 0.6 did not look behind
  hubs, and said so in the two warnings. Since phase 7 it does: in their
  place there should be two lines `Started USB hub on port 7 (... ports,
  tier 1)`, and a stick or a keyboard handed over that way should be found.
  **That was not run in VMware yet**; QEMU has no hub like the second of
  these two, which is a high-speed one. The hubs were there in every machine
  that had the USB keyboard, and not in the one without it.

A USB controller added in VMware's settings dialog brings all three kinds
along (`usb.present`, `ehci.present` and `usb_xhci.present` for "USB
3.1"). That was tried with the SATA disk and DuffOS 0.6: the two older
controllers are named in the log as not used, the third is started and
finds VMware's USB mouse, and the keyboard goes on working as a PS/2
device.

## From the ISO image

A machine for the ISO image is made the same way, with these differences:
no hard disk; a CD/DVD drive with "Use ISO image file" set to
`build/duffos.iso` (or the `DuffOS-<version>.iso` of a release); 128 MB of
memory or more. Firmware UEFI, Secure Boot off and no USB controller, as
above. As lines of a `.vmx` file:

```
guestOS = "other-64"
firmware = "efi"
uefi.secureBoot.enabled = "FALSE"
memsize = "128"
sata0.present = "TRUE"
sata0:0.present = "TRUE"
sata0:0.deviceType = "cdrom-image"
sata0:0.fileName = "duffos.iso"
usb.present = "FALSE"
```

This is the machine the ISO image was tried with in VMware Workstation, the
CD drive on the SATA controller.

Notes:

* Click into the window (or press Ctrl+G) to give the machine the keyboard
  and the mouse; Ctrl+Alt gives them back.
* After a kernel panic DuffOS halts the processor for good. VMware then
  shows a dialog saying that the CPU has been disabled by the guest
  operating system. That is expected; power the machine off.
* What was verified in VMware Workstation, and what was not, is listed in
  [Testing](../testing/README.md).
