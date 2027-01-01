# Running in VMware

**Code:** `xtask/src/vmware.rs`, `packaging/vmware/`

DuffOS runs in VMware Workstation and Player, in a machine with UEFI firmware. **Version 0.7.0 was not tried there
yet; the last one that was is 0.6.0**, in VMware Workstation, with one processor.

## The ready-made machine

1. Take `DuffOS-<version>-vmware.zip` from the
   [latest release](https://github.com/Retr0dev-jpg/DuffOS/releases/latest) and unpack it. Or build the machine
   yourself with `cargo xtask vmware`, which writes it to `build/vmware/`.
2. Choose *File > Open* in VMware, open `DuffOS.vmx` and power it on.
3. Click into the window, or press Ctrl+G, to give the machine keyboard and mouse. Ctrl+Alt gives them back.

| File | What it is |
|---|---|
| `DuffOS.vmx` | the machine |
| `DuffOS.vmdk` | the description of the disk |
| `DuffOS-flat.vmdk` | the contents of the disk; what you save is kept here |
| `serial.log` | [the log](log.md), which VMware writes from the serial port |

Power the machine off before you run `cargo xtask vmware` again. That writes the disk anew, so what you saved on it is
lost.

After a panic of the kernel VMware can say that the guest operating system has disabled the CPU. That is expected:
power the machine off.

## A machine made by hand

| Setting | Value |
|---|---|
| Guest operating system | Other > Other 64-bit |
| Firmware | **UEFI**, Secure Boot **off** |
| Processors | 1 or more |
| Memory | 512 MB |
| Hard disk | on a **SATA** controller: *Use an existing virtual disk*, `DuffOS.vmdk`. IDE and SCSI do not work. NVMe was not tried in VMware |
| USB controller | remove it; keyboard and mouse are then PS/2 devices, which is what was tried most |
| Network adapter | NAT or another choice; the type has to be `e1000e` or `e1000`. `vmxnet3` and `vlance` are not used |
| Sound card | DuffOS has a driver for *HD Audio*, which was not tried in VMware. The ready-made machine has no sound card |
| Serial port | optional: *Use output file* keeps the log |

In the New Virtual Machine wizard choose *Custom (advanced)*, compatibility *Workstation 14.x* or later, and *I will
install the operating system later*. Remove the USB controller afterwards, in the settings of the machine.

The same as lines of a `.vmx` file:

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

## From the ISO image

Make the machine as above, but without a hard disk. Give it a CD/DVD drive on the SATA controller with
`DuffOS-<version>.iso` (or `build/duffos.iso`), and 192 MB of memory or more:

```
memsize = "192"
sata0:0.deviceType = "cdrom-image"
sata0:0.fileName = "DuffOS-<version>.iso"
```

Nothing is kept after a restart. To keep a system, add an empty hard disk on the SATA controller as well and
[install DuffOS](installing.md) on it. **Nobody has tried that in VMware.**

## With a USB controller

`cargo xtask vmware --usb` writes a second machine to `build/vmware-usb/`, for testing the USB drivers. It has no SATA
controller; the disk and the keyboard are USB devices. In place of the `sata0` lines it has:

```
usb_xhci.present = "TRUE"
usb_xhci:0.present = "TRUE"
usb_xhci:0.deviceType = "disk"
usb_xhci:0.fileName = "DuffOS.vmdk"
usb_xhci:0.readonly = "FALSE"
keyboard.vusb.enable = "TRUE"
```

`usb_xhci` is what VMware calls "USB 3.1". Its settings have no place for a disk on it, so the lines have to be written
into the file. If you add a controller in the settings of VMware, the two older kinds come along (`usb`, `ehci`);
DuffOS names them in the log and uses only the xHCI one.

With 0.6.0 the disk and the keyboard worked. VMware also puts a USB mouse and two hubs on this controller, which 0.6.0
did not use and 0.7.0 has drivers for. **That was not run in VMware yet.** If it works, the log has a line
`Started USB tablet driver` and two that begin with `Started USB hub on port`.
