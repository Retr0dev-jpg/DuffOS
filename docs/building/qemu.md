# Running in QEMU

**Code:** `xtask/src/qemu.rs`, `xtask/src/qemu/`, `packaging/qemu/`

`cargo xtask run` builds DuffOS and starts it in QEMU. Click into the window to give it the mouse; Ctrl+Alt+G gives it
back. The log appears in the terminal and in `build/serial.log`.

## Options

| Option | Meaning |
|---|---|
| `--headless` | no window; the log goes only to `build/serial.log` |
| `--iso` | start the ISO image from a CD drive, without a disk |
| `--usb` | disk, keyboard and mouse on a USB controller, and no PS/2 |
| `--memory <MiB>` | memory of the machine (default 512) |
| `--smp <n>` | number of processors (default 1); DuffOS uses all of them |
| `--cpu <model>` | another processor, such as `Nehalem` (default `max`; `qemu64` with `whpx`) |
| `--accel whpx` | the hypervisor of Windows (default `tcg`, which is slower and works everywhere) |
| `--no-network` | no network adapter |
| `--no-reboot` | end QEMU when DuffOS restarts |
| `--file-system fat32`, `--swap <MiB>` | how the disk image is made: see [Building](building.md#options) |

## Where QEMU is looked for

QEMU: the variable `QEMU`, then `PATH`, then `C:\Program Files\qemu`. The firmware: the variables `OVMF_CODE` and
`OVMF_VARS` (set both), then the folders of QEMU, then the usual places of Linux distributions.

## Starting it by hand

This is what the build tool starts, in `build/`:

```
qemu-system-x86_64 -machine q35 -accel tcg -cpu max -m 512M -rtc base=localtime \
    -drive if=pflash,format=raw,unit=0,readonly=on,file=<edk2-x86_64-code.fd> \
    -drive if=pflash,format=raw,unit=1,file=ovmf-vars.fd \
    -drive id=disk0,if=none,format=raw,file=duffos.img \
    -device ide-hd,drive=disk0,bus=ide.0 \
    -netdev user,id=net0 \
    -device e1000e,netdev=net0,id=nic0,mac=52:54:00:12:34:56,romfile= \
    -serial file:serial.log
```

* **The machine has to be `q35`.** It has the AHCI controller that the disk is attached to. The older type `pc` has only
  an IDE controller, for which DuffOS has no driver.
* `ovmf-vars.fd` is a copy of the variables of the firmware, which the machine writes to.
* `romfile=` leaves out a boot ROM that the adapter does not need here.

### Another disk

For an NVMe disk put this in place of the line with `ide-hd`:

```
    -device nvme,drive=disk0,serial=disk0 \
```

For the ISO image, these two in place of the two lines for the disk:

```
    -drive id=cd0,if=none,format=raw,media=cdrom,readonly=on,file=duffos.iso \
    -device ide-cd,drive=cd0,bus=ide.1 \
```

### USB

`--usb` makes the machine that comes closest to a PC started from a stick. The line with `ide-hd` becomes:

```
    -machine i8042=off \
    -device qemu-xhci,id=xhci \
    -device usb-storage,id=usb-disk,drive=disk0,bus=xhci.0 \
    -device usb-kbd,usb_version=1,id=usb-keyboard,bus=xhci.0 \
    -device usb-mouse,usb_version=1,id=usb-mouse,bus=xhci.0 \
```

`usb_version=1` makes keyboard and mouse full-speed devices, as nearly all real ones are. Together with `--iso` the ISO
image stays in its CD drive.

### Network

The machine is on QEMU's own "user" network, which needs no rights and no setup on your computer. QEMU gives DuffOS the
address 10.0.2.15 and is the gateway (10.0.2.2) and the name server (10.0.2.3). DuffOS reaches what your computer
reaches. The gateway answers a `ping`; whether others do depends on what your computer lets QEMU send.

Instead of `e1000e` you can take `e1000`, `e1000-82545em`, `igb` or `rtl8139`. Without a network the two lines are
`-net none`.

### Sound

The machine has nothing to play sound on. These lines add it, and write what is played into a file:

```
    -audiodev wav,id=sound,path=sound.wav,out.frequency=48000 \
    -device intel-hda -device hda-duplex,audiodev=sound \
```

To hear it at once, replace the first line by what your QEMU has for your computer (`-audiodev help` lists it, for
Windows `dsound`). **That was never tried.**

The [scenarios](../testing/scenarios.md) start many more kinds of machines.
