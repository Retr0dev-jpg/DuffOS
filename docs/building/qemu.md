# Running in QEMU

```
cargo xtask run                        # window; the serial log also appears in the terminal
cargo xtask run --headless             # no window; serial log in build/serial.log
cargo xtask run --iso                  # the ISO image in a CD drive, no disk
cargo xtask run --usb                  # disk, keyboard and mouse on a USB controller
cargo xtask run --memory 256           # guest RAM in MiB (default 512)
cargo xtask run --accel whpx           # hardware virtualization on Windows (default: tcg)
cargo xtask run --cpu Nehalem          # another CPU model
cargo xtask run --smp 4                # so many processors (default 1); DuffOS uses all of them
cargo xtask run --no-reboot            # leave QEMU when the guest restarts
cargo xtask run --no-network           # no network adapter
cargo xtask run --file-system fat32    # the volume of the system is FAT32 (default: duff, DuffFS)
cargo xtask run --swap 256             # a partition of 256 MiB for memory that is moved to the disk
```

The build tool looks for QEMU in the environment variable `QEMU`, in `PATH`
and in `C:\Program Files\qemu`, and for the firmware in `OVMF_CODE` and
`OVMF_VARS`, next to QEMU, and in the usual places of Linux distributions.

What it starts is equivalent to this, run inside `build/`:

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

The machine type has to be `q35`: its chipset has the AHCI controller the
disk is attached to (`bus=ide.0` is the first port of that controller, not
an IDE bus). The older default machine type `pc` has an IDE controller only,
for which DuffOS has no driver. The disk can be an NVMe disk as well:
`-device nvme,drive=disk0,serial=disk0` in place of the line with `ide-hd`.
(The scenarios have an option for that, `--disk-bus nvme`; see
[TESTING.md](../testing/README.md).)

The two lines before the last give the machine a network: an Intel 82574L
adapter (`e1000e`; `e1000`, `e1000-82545em`, `igb` and `rtl8139` work as
well) on QEMU's own "user" network, which needs no rights and no setup on
the computer it runs on. QEMU is the DHCP server (it gives 10.0.2.15), the
gateway (10.0.2.2) and the name server (10.0.2.3) of that network, and
passes connections on to wherever the computer itself can reach. The gateway
answers a ping; whether a machine beyond it does depends on what the
computer lets QEMU send. On the development machine (Windows 11, QEMU 11.1)
this was gone through once by hand: the address and the name server from
QEMU, the clock set from `pool.ntp.org`, `nslookup` and `ping` with
`example.com` (it answered), and its page with `curl`, on the screen and
into a file. `romfile=` leaves out a boot ROM the adapter has no use for
here. With `--no-network` the two lines are `-net none`, and the machine has
no adapter.

The machine has nothing to play sound on. Two devices and a place where QEMU
sends the sound give it that, added to the line above:

```
    -audiodev wav,id=sound,path=sound.wav,out.frequency=48000 \
    -device intel-hda -device hda-duplex,audiodev=sound \
```

This writes what is played into a file, as the scenarios do. To hear it at once,
the first line names what your QEMU has for your computer instead (`-audiodev
help` lists that; for Windows it is `dsound`). That way was not tried.

With `--iso` the two lines for the disk are replaced by a CD drive:

```
    -drive id=cd0,if=none,format=raw,media=cdrom,readonly=on,file=duffos.iso \
    -device ide-cd,drive=cd0,bus=ide.1 \
```

Here the kind of drive does not matter to DuffOS, only to the firmware,
which does the reading: the same file was also started as the contents of a
USB stick (`-device qemu-xhci -device usb-storage,drive=...`) and of a SATA
disk.

With `--usb` the machine is the one a current PC started from a USB stick
comes closest to: no SATA disk and no PS/2 controller, and everything on
one xHCI controller. The line with `ide-hd` is replaced by these:

```
    -machine i8042=off \
    -device qemu-xhci,id=xhci \
    -device usb-storage,id=usb-disk,drive=disk0,bus=xhci.0 \
    -device usb-kbd,usb_version=1,id=usb-keyboard,bus=xhci.0 \
    -device usb-mouse,usb_version=1,id=usb-mouse,bus=xhci.0 \
```

(`usb_version=1` makes keyboard and mouse full-speed devices; left to
itself QEMU makes them high-speed ones, which hardly any real keyboard or
mouse is.) Together with `--iso` the ISO image stays in its CD drive, and
keyboard and mouse are the USB devices.

Click into the window to give it the mouse; Ctrl+Alt+G gives it back.
