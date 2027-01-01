# The documentation of DuffOS

Short pages, one for each subject. They lie beside the code and change with it. Each says in its first lines which
code it is about; the [table at the end](#from-the-code-to-the-pages) goes the other way.

## Using DuffOS

**The system**

* [What there is in DuffOS](guide/features.md)
* [Running in VMware](guide/vmware.md)
* [Installing DuffOS](guide/installing.md)
* [Starting an installed system](guide/starting.md)
* [Safe mode and Recovery](guide/safe-mode-and-recovery.md)
* [Programs and Updates](guide/updates.md)
* [Real hardware](guide/real-hardware.md)
* [Known limitations](guide/limitations.md)

**The desktop**

* [The desktop, its windows and the taskbar](guide/desktop.md)
* [Desktop icons, shortcuts and the Recycle Bin](guide/icons-and-recycle-bin.md)
* [Keyboard, mouse, touchpad and dragging](guide/input.md)
* [Settings](guide/settings.md)
* [Switching off, battery and saving power](guide/power.md)

**Programs**

* [Programs](guide/programs.md)
* [Permissions of programs](guide/permissions.md)
* [File Explorer](guide/file-explorer.md)
* [Small programs](guide/small-programs.md)
* [Command Prompt](guide/command-prompt.md)
* [Task Manager](guide/task-manager.md)
* [The registry](guide/registry.md)
* [Printing](guide/printing.md)

**Users and files**

* [Users](guide/users.md)
* [An encrypted disk](guide/encrypted-disk.md)
* [Sticks and disks](guide/sticks-and-disks.md)
* [DuffFS, the file system of DuffOS](guide/file-system.md)
* [Backup](guide/backup.md)
* [Swap](guide/swap.md)

**Network and devices**

* [The network](guide/network.md)
* [Firewall](guide/firewall.md)
* [Sound](guide/sound.md)
* [Camera](guide/camera.md)
* [Bluetooth](guide/bluetooth.md)
* [The log](guide/log.md)

## Writing programs

* [The SDK](sdk/README.md)
* [Building and trying a program](sdk/building.md)
* [The parts of a program](sdk/programs.md)
* [Permissions, servers and files](sdk/permissions.md)
* [Threads and windows](sdk/threads-and-windows.md)
* [Services of the system](sdk/services.md)
* [Printing and dragging](sdk/printing-and-dragging.md)
* [The network for programs](sdk/network.md)
* [Packages](sdk/packages.md)
* [Programs in C](sdk/c-programs.md)
* [Programs of the system](sdk/system-programs.md)
* [Releasing a program](sdk/releases.md)

## Building and releasing

* [Quick start](building/quick-start.md)
* [Building](building/building.md)
* [Running in QEMU](building/qemu.md)
* [The ISO image](building/iso-image.md)
* [What the CI does](building/ci.md)
* [Releases](building/releases.md)
* [Keys of whoever publishes DuffOS](building/keys.md)
* [Dependencies](building/dependencies.md)
* [Secure Boot with a key of your own](SECURE-BOOT.md)
* [Licences](../LICENSING.md)

## Testing

* [Testing](testing/README.md)
* [Tests on the build machine](testing/host-tests.md)
* [Scenarios in QEMU](testing/scenarios.md)
* [Options and steps of a scenario](testing/scenario-steps.md)
* [Groups of scenarios](testing/scenario-list.md)
* [Checking the images with another system](testing/image-checks.md)
* [What is not covered](testing/not-covered.md)

**By hand**

* [Checklist for a virtual machine](testing/manual-checklist.md)
* [Checklist for installing and disks](testing/manual-install.md)
* [Checklist for devices](testing/manual-hardware.md)
* [Checklist for laptops, power and speed](testing/manual-laptops.md)
* [A first try on a PC](testing/first-pc.md)
* [Untested hardware](testing/untested-hardware.md)

## How it works inside

* [The map of the repository](internals/workspace.md)
* [Boot sequence](internals/boot.md)
* [What the boot log says](internals/boot-log.md)
* [Shutdown sequence](internals/shutdown.md)
* [Memory layout](internals/memory-layout.md)
* [Tasks, levels and locks](internals/tasks.md)
* [How programs run](internals/user-space.md)
* [Disks and volumes](internals/storage.md)
* [Interrupts, the clock and the screen](internals/drivers.md)
* [Input, USB, Bluetooth and sound](internals/input-and-usb.md)
* [Firmware and power](internals/firmware-and-power.md)
* [The desktop](internals/desktop.md)
* [Network](internals/network.md)
* [Unsafe code and assembly](internals/unsafe-code.md)
* [Adding something to the system](internals/adding-to-the-system.md)
* [The format of DuffFS](DUFFFS.md)

## Why, and what next

* [Decisions](decisions/README.md)
* [Roadmap](roadmap.md)

## From the code to the pages

<!-- Written by `cargo xtask docs`. -->

| Code | Pages |
|---|---|
| `crates/abi` | [Known limitations](guide/limitations.md), [Adding something to the system](internals/adding-to-the-system.md), [How programs run](internals/user-space.md), [The SDK: writing programs for DuffOS](sdk/README.md) |
| `crates/aml` | [Firmware and power](internals/firmware-and-power.md) |
| `crates/archive` | [Small programs](guide/small-programs.md) |
| `crates/audio` | [Sound](guide/sound.md), [Input, USB, Bluetooth and sound](internals/input-and-usb.md) |
| `crates/backup` | [Backup](guide/backup.md) |
| `crates/bluetooth` | [Bluetooth](guide/bluetooth.md), [Input, USB, Bluetooth and sound](internals/input-and-usb.md) |
| `crates/boot` | [Safe mode and Recovery](guide/safe-mode-and-recovery.md), [Starting an installed system](guide/starting.md), [Boot sequence](internals/boot.md), [Firmware and power](internals/firmware-and-power.md) |
| `crates/bootui` | [Safe mode and Recovery](guide/safe-mode-and-recovery.md), [Starting an installed system](guide/starting.md) |
| `crates/calc` | [Small programs](guide/small-programs.md) |
| `crates/catalogue` | [Programs and Updates](guide/updates.md) |
| `crates/crypt` | [Dependencies](building/dependencies.md), [An encrypted disk](guide/encrypted-disk.md), [Disks and volumes](internals/storage.md) |
| `crates/desk` | [The desktop, its windows and the taskbar](guide/desktop.md), [Desktop icons, shortcuts and the Recycle Bin](guide/icons-and-recycle-bin.md), [The desktop](internals/desktop.md) |
| `crates/disks` | [Sticks and disks](guide/sticks-and-disks.md) |
| `crates/exe` | [Memory layout](internals/memory-layout.md), [How programs run](internals/user-space.md), [The parts of a program](sdk/programs.md), [Programs of the system](sdk/system-programs.md) |
| `crates/explorer` | [File Explorer](guide/file-explorer.md) |
| `crates/fetch` | [The network for programs](sdk/network.md) |
| `crates/fs` | [DuffFS, version 1](DUFFFS.md), [DuffFS, the file system of DuffOS](guide/file-system.md), [Sticks and disks](guide/sticks-and-disks.md), [Swap](guide/swap.md), [Disks and volumes](internals/storage.md), [Checking the images with another system](testing/image-checks.md) |
| `crates/gfx` | [Adding something to the system](internals/adding-to-the-system.md), [The desktop](internals/desktop.md), [Unsafe code and assembly](internals/unsafe-code.md) |
| `crates/guard` | [Firewall](guide/firewall.md), [Permissions of programs](guide/permissions.md), [Users](guide/users.md), [How programs run](internals/user-space.md), [Permissions, servers and files](sdk/permissions.md) |
| `crates/hid` | [Keyboard, mouse, touchpad and dragging](guide/input.md), [Input, USB, Bluetooth and sound](internals/input-and-usb.md), [Checklist for laptops, power and speed](testing/manual-laptops.md) |
| `crates/kcore` | [The desktop, its windows and the taskbar](guide/desktop.md), [Keyboard, mouse, touchpad and dragging](guide/input.md), [Task Manager](guide/task-manager.md), [The desktop](internals/desktop.md), [Interrupts, the clock and the screen](internals/drivers.md), [Firmware and power](internals/firmware-and-power.md), [Input, USB, Bluetooth and sound](internals/input-and-usb.md), [Memory layout](internals/memory-layout.md), [Network](internals/network.md), [Tasks, levels and locks](internals/tasks.md), [Unsafe code and assembly](internals/unsafe-code.md) |
| `crates/lang` | [The desktop](internals/desktop.md), [Services of the system](sdk/services.md) |
| `crates/licences` | [Dependencies](building/dependencies.md), [Packages](sdk/packages.md) |
| `crates/media` | [Small programs](guide/small-programs.md) |
| `crates/net` | [Firewall](guide/firewall.md), [The network](guide/network.md), [Network](internals/network.md), [The network for programs](sdk/network.md) |
| `crates/pack` | [Keys of whoever publishes DuffOS](building/keys.md), [Programs](guide/programs.md), [Programs and Updates](guide/updates.md), [The desktop](internals/desktop.md), [Packages](sdk/packages.md) |
| `crates/permits` | [Firewall](guide/firewall.md), [Permissions of programs](guide/permissions.md), [Adding something to the system](internals/adding-to-the-system.md), [Network](internals/network.md), [How programs run](internals/user-space.md), [Permissions, servers and files](sdk/permissions.md) |
| `crates/picture` | [Small programs](guide/small-programs.md) |
| `crates/player` | [Small programs](guide/small-programs.md) |
| `crates/power` | [Switching off, battery and saving power](guide/power.md), [Firmware and power](internals/firmware-and-power.md) |
| `crates/print` | [Printing](guide/printing.md), [Printing and dragging](sdk/printing-and-dragging.md) |
| `crates/random` | [How programs run](internals/user-space.md) |
| `crates/registry` | [The desktop, its windows and the taskbar](guide/desktop.md), [File Explorer](guide/file-explorer.md), [Known limitations](guide/limitations.md), [Printing](guide/printing.md), [Programs](guide/programs.md), [The registry](guide/registry.md), [Safe mode and Recovery](guide/safe-mode-and-recovery.md), [Settings](guide/settings.md), [Programs and Updates](guide/updates.md), [Adding something to the system](internals/adding-to-the-system.md), [The desktop](internals/desktop.md) |
| `crates/secrets` | [Dependencies](building/dependencies.md), [An encrypted disk](guide/encrypted-disk.md), [Disks and volumes](internals/storage.md) |
| `crates/setup` | [An encrypted disk](guide/encrypted-disk.md), [Installing DuffOS](guide/installing.md), [Swap](guide/swap.md), [Checklist for installing and disks](testing/manual-install.md) |
| `crates/shell` | [Command Prompt](guide/command-prompt.md), [Switching off, battery and saving power](guide/power.md), [The registry](guide/registry.md), [Adding something to the system](internals/adding-to-the-system.md) |
| `crates/text` | [Small programs](guide/small-programs.md) |
| `crates/tls` | [Dependencies](building/dependencies.md), [The network](guide/network.md), [The network for programs](sdk/network.md) |
| `crates/uvc` | [Camera](guide/camera.md), [Input, USB, Bluetooth and sound](internals/input-and-usb.md) |
| `kernel/src/acpi` | [Switching off, battery and saving power](guide/power.md), [Real hardware](guide/real-hardware.md), [Firmware and power](internals/firmware-and-power.md), [A first try on a PC](testing/first-pc.md), [Checklist for laptops, power and speed](testing/manual-laptops.md), [Untested hardware](testing/untested-hardware.md) |
| `kernel/src/apps` | [Programs](guide/programs.md), [Task Manager](guide/task-manager.md), [The desktop](internals/desktop.md), [Shutdown sequence](internals/shutdown.md), [How programs run](internals/user-space.md) |
| `kernel/src/arch` | [Interrupts, the clock and the screen](internals/drivers.md), [Firmware and power](internals/firmware-and-power.md), [Tasks, levels and locks](internals/tasks.md), [Unsafe code and assembly](internals/unsafe-code.md), [How programs run](internals/user-space.md), [Untested hardware](testing/untested-hardware.md) |
| `kernel/src/audio` | [Sound](guide/sound.md), [Input, USB, Bluetooth and sound](internals/input-and-usb.md), [Checklist for devices](testing/manual-hardware.md) |
| `kernel/src/bluetooth` | [Bluetooth](guide/bluetooth.md), [Input, USB, Bluetooth and sound](internals/input-and-usb.md), [Checklist for devices](testing/manual-hardware.md) |
| `kernel/src/boot` | [The ISO image](building/iso-image.md), [Real hardware](guide/real-hardware.md), [Safe mode and Recovery](guide/safe-mode-and-recovery.md), [Boot sequence](internals/boot.md), [A first try on a PC](testing/first-pc.md) |
| `kernel/src/bootfile` | [Interrupts, the clock and the screen](internals/drivers.md) |
| `kernel/src/clipboard` | [Keyboard, mouse, touchpad and dragging](guide/input.md), [The desktop](internals/desktop.md) |
| `kernel/src/crash` | [The log](guide/log.md), [Firmware and power](internals/firmware-and-power.md) |
| `kernel/src/disklock` | [An encrypted disk](guide/encrypted-disk.md), [Disks and volumes](internals/storage.md) |
| `kernel/src/display` | [Interrupts, the clock and the screen](internals/drivers.md) |
| `kernel/src/drivers` | [Camera](guide/camera.md), [Known limitations](guide/limitations.md), [The network](guide/network.md), [Real hardware](guide/real-hardware.md), [Settings](guide/settings.md), [Sound](guide/sound.md), [Adding something to the system](internals/adding-to-the-system.md), [Interrupts, the clock and the screen](internals/drivers.md), [Firmware and power](internals/firmware-and-power.md), [Input, USB, Bluetooth and sound](internals/input-and-usb.md), [Network](internals/network.md), [Disks and volumes](internals/storage.md), [A first try on a PC](testing/first-pc.md), [Checklist for a virtual machine](testing/manual-checklist.md), [Checklist for devices](testing/manual-hardware.md), [Checklist for laptops, power and speed](testing/manual-laptops.md), [Untested hardware](testing/untested-hardware.md) |
| `kernel/src/economy` | [Switching off, battery and saving power](guide/power.md), [Firmware and power](internals/firmware-and-power.md), [Checklist for laptops, power and speed](testing/manual-laptops.md) |
| `kernel/src/esp` | [Boot sequence](internals/boot.md) |
| `kernel/src/firmware` | [Firmware and power](internals/firmware-and-power.md) |
| `kernel/src/first_start` | [Installing DuffOS](guide/installing.md) |
| `kernel/src/fs` | [DuffFS, the file system of DuffOS](guide/file-system.md), [Disks and volumes](internals/storage.md) |
| `kernel/src/gui` | [The desktop, its windows and the taskbar](guide/desktop.md), [Keyboard, mouse, touchpad and dragging](guide/input.md), [Settings](guide/settings.md), [The desktop](internals/desktop.md), [Checklist for a virtual machine](testing/manual-checklist.md), [Checklist for laptops, power and speed](testing/manual-laptops.md) |
| `kernel/src/input` | [Keyboard, mouse, touchpad and dragging](guide/input.md), [Input, USB, Bluetooth and sound](internals/input-and-usb.md) |
| `kernel/src/installer` | [Installing DuffOS](guide/installing.md), [Programs](guide/programs.md) |
| `kernel/src/irq` | [Interrupts, the clock and the screen](internals/drivers.md) |
| `kernel/src/klog` | [The log](guide/log.md), [What the boot log says](internals/boot-log.md) |
| `kernel/src/lang` | [The desktop](internals/desktop.md) |
| `kernel/src/logfile` | [The log](guide/log.md) |
| `kernel/src/mm` | [Swap](guide/swap.md), [Memory layout](internals/memory-layout.md), [Unsafe code and assembly](internals/unsafe-code.md) |
| `kernel/src/net` | [Known limitations](guide/limitations.md), [The network](guide/network.md), [Adding something to the system](internals/adding-to-the-system.md), [Network](internals/network.md), [Checklist for devices](testing/manual-hardware.md) |
| `kernel/src/next_start` | [Starting an installed system](guide/starting.md), [Firmware and power](internals/firmware-and-power.md) |
| `kernel/src/panic` | [The log](guide/log.md) |
| `kernel/src/password` | [Users](guide/users.md), [How programs run](internals/user-space.md) |
| `kernel/src/power` | [Switching off, battery and saving power](guide/power.md), [Shutdown sequence](internals/shutdown.md) |
| `kernel/src/proof` | [Starting an installed system](guide/starting.md), [Shutdown sequence](internals/shutdown.md) |
| `kernel/src/random` | [How programs run](internals/user-space.md) |
| `kernel/src/registry` | [The registry](guide/registry.md), [The desktop](internals/desktop.md) |
| `kernel/src/rights` | [Firewall](guide/firewall.md), [Permissions of programs](guide/permissions.md), [Users](guide/users.md), [Network](internals/network.md), [How programs run](internals/user-space.md) |
| `kernel/src/room` | [Memory layout](internals/memory-layout.md) |
| `kernel/src/settings` | [Settings](guide/settings.md), [The desktop](internals/desktop.md) |
| `kernel/src/start` | [Safe mode and Recovery](guide/safe-mode-and-recovery.md), [Swap](guide/swap.md), [What the boot log says](internals/boot-log.md), [Boot sequence](internals/boot.md), [Disks and volumes](internals/storage.md), [A first try on a PC](testing/first-pc.md) |
| `kernel/src/sync` | [Tasks, levels and locks](internals/tasks.md) |
| `kernel/src/task` | [Known limitations](guide/limitations.md), [Tasks, levels and locks](internals/tasks.md) |
| `kernel/src/time` | [Interrupts, the clock and the screen](internals/drivers.md), [Tasks, levels and locks](internals/tasks.md) |
| `kernel/src/touchpad` | [Keyboard, mouse, touchpad and dragging](guide/input.md), [Input, USB, Bluetooth and sound](internals/input-and-usb.md) |
| `kernel/src/user` | [Known limitations](guide/limitations.md), [Task Manager](guide/task-manager.md), [Adding something to the system](internals/adding-to-the-system.md), [Memory layout](internals/memory-layout.md), [Tasks, levels and locks](internals/tasks.md), [How programs run](internals/user-space.md) |
| `kernel/src/users` | [Users](guide/users.md), [How programs run](internals/user-space.md) |
| `kernel/src/util` | [Unsafe code and assembly](internals/unsafe-code.md) |
| `kernel/src/versions` | [Starting an installed system](guide/starting.md), [Programs and Updates](guide/updates.md) |
| `kernel/src/volumes` | [Sticks and disks](guide/sticks-and-disks.md), [Shutdown sequence](internals/shutdown.md), [Disks and volumes](internals/storage.md) |
| `languages/` | [The map of the repository](internals/workspace.md) |
| `packaging/` | [Running in QEMU](building/qemu.md), [Releases](building/releases.md), [Running in VMware](guide/vmware.md), [The map of the repository](internals/workspace.md) |
| `rootfs/` | [The map of the repository](internals/workspace.md) |
| `scripts/` | [Building](building/building.md), [What the CI does](building/ci.md), [Quick start](building/quick-start.md), [Releases](building/releases.md), [The map of the repository](internals/workspace.md), [Testing](testing/README.md), [Checking the images with another system](testing/image-checks.md) |
| `sdk/` | [Keys of whoever publishes DuffOS](building/keys.md), [Printing](guide/printing.md), [Unsafe code and assembly](internals/unsafe-code.md), [How programs run](internals/user-space.md), [The map of the repository](internals/workspace.md), [The SDK: writing programs for DuffOS](sdk/README.md), [The network for programs](sdk/network.md), [Permissions, servers and files](sdk/permissions.md), [Printing and dragging](sdk/printing-and-dragging.md), [The parts of a program](sdk/programs.md), [Services of the system](sdk/services.md), [Programs of the system](sdk/system-programs.md), [Threads and windows](sdk/threads-and-windows.md), [Tests on the build machine](testing/host-tests.md) |
| `tests/` | [Secure Boot with a key of your own](SECURE-BOOT.md), [The map of the repository](internals/workspace.md), [Testing](testing/README.md), [Tests on the build machine](testing/host-tests.md), [What is not covered](testing/not-covered.md), [Groups of scenarios](testing/scenario-list.md), [Options and steps of a scenario](testing/scenario-steps.md), [Scenarios in QEMU](testing/scenarios.md) |
| `xtask/` | [Secure Boot with a key of your own](SECURE-BOOT.md), [Building](building/building.md), [The ISO image](building/iso-image.md), [Keys of whoever publishes DuffOS](building/keys.md), [Running in QEMU](building/qemu.md), [Quick start](building/quick-start.md), [Releases](building/releases.md), [Real hardware](guide/real-hardware.md), [Running in VMware](guide/vmware.md), [Adding something to the system](internals/adding-to-the-system.md), [Unsafe code and assembly](internals/unsafe-code.md), [The map of the repository](internals/workspace.md), [Building and trying a program](sdk/building.md), [Testing](testing/README.md), [Tests on the build machine](testing/host-tests.md), [Checking the images with another system](testing/image-checks.md), [Checklist for a virtual machine](testing/manual-checklist.md), [What is not covered](testing/not-covered.md), [Options and steps of a scenario](testing/scenario-steps.md), [Scenarios in QEMU](testing/scenarios.md) |
