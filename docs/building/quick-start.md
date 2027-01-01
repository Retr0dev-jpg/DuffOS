# Quick start

**Code:** `xtask/`, `scripts/`, `rust-toolchain.toml`

From nothing to DuffOS in a window of QEMU. It is built on Windows 11 and on Linux (Ubuntu 24.04, in the
[CI](ci.md)). The build tool also looks for the firmware of QEMU where Homebrew puts it, but **macOS was never tried**.

## What you need

* **Rust**, installed with [rustup](https://rustup.rs). `rust-toolchain.toml` picks the stable toolchain and its three
  targets by itself. With another toolchain, add them once:

  ```
  rustup target add x86_64-unknown-uefi x86_64-unknown-none x86_64-unknown-linux-musl
  ```

  The first is for the kernel, the second for the programs, the third for programs with floating-point numbers. Nothing
  of Linux gets into those: the target is only the name of a compiler that uses the registers for such numbers.
* **QEMU** (`qemu-system-x86_64`) and its UEFI firmware, OVMF. The Windows installer of QEMU brings the firmware along;
  on Linux it is usually the package `ovmf` or `edk2-ovmf`. QEMU 11.1 (Windows) and 8.2.2 (Ubuntu) were used.
* **Both repositories**, side by side, in folders with exactly these names:

  ```
  git clone https://github.com/Retr0dev-jpg/DuffOS.git
  git clone https://github.com/Retr0dev-jpg/DuffOS-Apps.git "DuffOS Apps"
  ```

  Every image holds the programs, so no image can be made without the second one. If it lies elsewhere, name the place
  with `--apps <folder>` or the variable `DUFFOS_APPS`.
* VMware Workstation or Player only if you want to run it [there](../guide/vmware.md).

## Build and start

From the root of `DuffOS`:

```
cargo xtask run             # build everything and start it in a QEMU window
cargo xtask run --headless  # without a window; the log goes to build/serial.log
cargo xtask run --iso       # start the ISO image instead of the disk image
```

More options are in [Running in QEMU](qemu.md), the other commands in [Building](building.md). `cargo xtask help` lists
them all.

## Test

```
cargo test                  # the tests that run on the build machine
cargo xtask test m4-shell   # one scenario, which starts DuffOS in QEMU
cargo xtask test            # all scenarios: this takes hours on one computer
```

See [Testing](../testing/README.md).

## The scripts

`scripts/` has short forms of these commands, each as `.ps1` for PowerShell and as `.sh`. You can start them from any
folder, and they pass their arguments on.

| Script | What it runs |
|---|---|
| `build`, `image`, `iso`, `vmware`, `dist` | `cargo xtask` with the same word |
| `run-qemu` | `cargo xtask run` |
| `run-qemu-headless` | `cargo xtask run --headless` |
| `test` | `cargo test`, then `cargo xtask test` |

`scripts/check-images.sh` needs Linux and root: it
[checks the images with another system](../testing/image-checks.md).
