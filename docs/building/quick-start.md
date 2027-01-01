# Quick start

You need:

* Rust, installed with [rustup](https://rustup.rs). The file
  `rust-toolchain.toml` selects the stable toolchain and adds the three
  targets by itself: `x86_64-unknown-uefi` for the kernel,
  `x86_64-unknown-none` for the programs, and `x86_64-unknown-linux-musl`
  for the programs that calculate with floating-point numbers. (That one is
  only a name for a compiler that uses the registers for them: nothing of
  Linux gets into a program.) Whoever builds with another toolchain than the
  file names adds them once: `rustup target add x86_64-unknown-uefi
  x86_64-unknown-none x86_64-unknown-linux-musl`.
* The programs: the repository
  [DuffOS-Apps](https://github.com/Retr0dev-jpg/DuffOS-Apps), fetched into
  a folder called `DuffOS Apps` next to the folder of this repository,
  which has to be called `DuffOS` (see [The programs](../internals/workspace.md#the-programs)):

  ```
  git clone https://github.com/Retr0dev-jpg/DuffOS.git
  git clone https://github.com/Retr0dev-jpg/DuffOS-Apps.git "DuffOS Apps"
  ```

  Every image holds the programs, so nothing that makes an image works
  without them. `--apps <folder>` or the variable `DUFFOS_APPS` names
  another place.
* QEMU (`qemu-system-x86_64`) with its UEFI firmware (OVMF). The Windows
  installer of QEMU brings the firmware along; on Linux it usually is the
  package `ovmf` or `edk2-ovmf`. Everything here was run with QEMU 11.1;
  phase 7 is run with the QEMU 8.2.2 of Ubuntu 24.04.
* Optionally VMware Workstation or VMware Player. The generated machine
  uses virtual hardware version 14, which Workstation 14 and everything
  newer opens; it was run with VMware Workstation 26.0.1.

All of this was done on Windows 11. The CI builds and boots DuffOS on
Linux as well (Ubuntu 24.04 with the QEMU and the OVMF of the
distribution; see [Releases and CI](releases.md)), where the `.sh`
scripts belong. macOS has not been tried:
the build tool looks for QEMU and its firmware where Homebrew keeps them,
and that is all that can be said.

Then, from the root of the repository:

```
cargo xtask run             # build everything and boot it in a QEMU window
cargo xtask run --headless  # the same without a window; the log goes to build/serial.log
cargo xtask run --iso       # boot the ISO image instead of the disk image
cargo xtask run --usb       # a machine whose disk, keyboard and mouse are USB devices
cargo xtask run --no-network  # a machine without a network adapter
cargo xtask vmware          # build everything and write a VMware machine to build/vmware
cargo xtask dist            # build everything and collect the files of a release in build/dist
cargo xtask update-file     # build everything and the file that an installed DuffOS is updated with
cargo xtask catalogue <folder>  # the list of the programs and updates in a folder, for a web server
cargo test                  # tests that run on the build machine
cargo xtask test            # tests that boot the system in QEMU
```

`cargo xtask help` lists every command and option. The `scripts` folder has
thin wrappers for the same commands, each as `.ps1` for PowerShell and as
`.sh` for a POSIX shell; they can be started from any folder:

| Script | What it runs |
|--------|--------------|
| `scripts/build` | `cargo xtask build`: the kernel, the boot manager and the programs |
| `scripts/image` | `cargo xtask image`: the kernel and the disk image |
| `scripts/iso` | `cargo xtask iso`: the kernel and the ISO image |
| `scripts/run-qemu` | `cargo xtask run`: QEMU with a window |
| `scripts/run-qemu-headless` | `cargo xtask run --headless`: QEMU without a window, serial log in `build/serial.log` |
| `scripts/vmware` | `cargo xtask vmware`: the VMware machine |
| `scripts/dist` | `cargo xtask dist`: the files of a release |
| `scripts/test` | `cargo test`, then `cargo xtask test` |

One more script has no `.ps1` twin, because it needs Linux and root:
`scripts/check-images.sh` has Linux, `fsck.vfat` and a second reader of DuffFS
look at the images, as a second opinion on what the build tool and DuffOS write
(see [TESTING.md](../testing/README.md)).
