# The documentation of DuffOS

Short pages, one for each subject. They lie beside the code and change with it. Each says in its first lines which
code it is about; the [table at the end](#from-the-code-to-the-pages) goes the other way.

## Using DuffOS

* [DuffOS](guide/features.md)
* [Running in VMware](guide/vmware.md)
* [Installing DuffOS](guide/installing.md)
* [Starting an installed system](guide/starting.md)
* [Using DuffOS](guide/desktop.md)
* [Icons and recycle bin](guide/icons-and-recycle-bin.md)
* [Input](guide/input.md)
* [Settings](guide/settings.md)
* [File explorer](guide/file-explorer.md)
* [Small programs](guide/small-programs.md)
* [Command prompt](guide/command-prompt.md)
* [Task manager](guide/task-manager.md)
* [Registry](guide/registry.md)
* [Printing](guide/printing.md)
* [Programs](guide/programs.md)
* [Permissions of programs](guide/permissions.md)
* [Programs and Updates](guide/updates.md)
* [Users](guide/users.md)
* [An encrypted disk](guide/encrypted-disk.md)
* [Sticks and disks](guide/sticks-and-disks.md)
* [DuffFS](guide/file-system.md)
* [Backup](guide/backup.md)
* [Swap](guide/swap.md)
* [The network](guide/network.md)
* [Firewall](guide/firewall.md)
* [Sound](guide/sound.md)
* [Camera](guide/camera.md)
* [Bluetooth](guide/bluetooth.md)
* [Power](guide/power.md)
* [The log](guide/log.md)
* [Safe mode](guide/safe-mode-and-recovery.md)
* [Real hardware](guide/real-hardware.md)
* [Known limitations](guide/limitations.md)

## Writing programs

* [The SDK](sdk/README.md)
* [Building](sdk/building.md)
* [A program](sdk/programs.md)
* [What a program may do](sdk/permissions.md)
* [Threads](sdk/threads-and-windows.md)
* [Floating-point numbers](sdk/services.md)
* [Printing](sdk/printing-and-dragging.md)
* [The network](sdk/network.md)
* [Packages](sdk/packages.md)
* [Programs in C](sdk/c-programs.md)
* [A new page in Settings](sdk/system-programs.md)
* [Releases](sdk/releases.md)

## Building and releasing

* [Quick start](building/quick-start.md)
* [Building](building/building.md)
* [Running in QEMU](building/qemu.md)
* [The ISO image](building/iso-image.md)
* [What the CI does](building/ci.md)
* [Releases and CI](building/releases.md)
* [Keys of whoever publishes DuffOS](building/keys.md)
* [Dependencies](building/dependencies.md)
* [Licence](building/licence.md)
* [Secure Boot with a key of your own](SECURE-BOOT.md)

## Testing

* [Testing](testing/README.md)
* [Testing DuffOS](testing/host-tests.md)
* [2. Scenarios in QEMU](testing/scenarios.md)
* [Scenario list](testing/scenario-list.md)
* [3. A second opinion on the images](testing/image-checks.md)
* [5. Manual checklist](testing/manual-checklist.md)
* [6. A first try on a PC](testing/first-pc.md)
* [Code that has only met an emulator, or nothing at all](testing/untested-hardware.md)
* [7. What is not covered](testing/not-covered.md)

## How it works inside

* [Architecture](internals/workspace.md)
* [Boot sequence](internals/boot.md)
* [Shutdown sequence](internals/shutdown.md)
* [Memory layout](internals/memory-layout.md)
* [Tasks](internals/tasks.md)
* [User space](internals/user-space.md)
* [Drivers and services](internals/drivers.md)
* [Storage](internals/storage.md)
* [Input and usb](internals/input-and-usb.md)
* [Firmware and power](internals/firmware-and-power.md)
* [Desktop](internals/desktop.md)
* [Network](internals/network.md)
* [Unsafe code](internals/unsafe-code.md)
* [Adding to the system](internals/adding-to-the-system.md)
* [The format of DuffFS](DUFFFS.md)

## Why, and what next

* [Decisions](decisions/README.md)
* [Roadmap](roadmap.md)

## From the code to the pages

<!-- Written by `cargo xtask docs`. -->
