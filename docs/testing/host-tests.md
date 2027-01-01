# Tests on the build machine

**Code:** `crates/`, `sdk/`, `xtask/`, `tests/keys/`, `tests/certificates/`, `tests/acpi/`, `tests/frozen/`

Everything that does not touch hardware is in ordinary Rust crates and is tested without starting DuffOS. The kernel
itself builds for UEFI only and has no such tests: its logic belongs in a crate.

```
cargo test                                     # everything
cargo test -p duffos-net                       # one crate
cargo test --release -p duffos-fs -- --ignored # the long ones of a crate
```

The programs have a few tests of their own, for their build tool, the PDF library, the C library and the alarms of
Clock: run `cargo test` in `DuffOS Apps` too.

On Windows `cargo test` ends in `duffos-aml`, where one test needs more stack than a thread has there
([roadmap](../roadmap.md)).

## Long tests and other programs

Some 50 tests are marked as ignored, each with its reason, because they take from half a minute to an hour or need
something special. Run those of a crate by hand after a change in what they look at. `duffos-fs` takes longest: its
power cuts go on for up to 48 minutes, and one test needs more than half a GiB of memory. Examples in the documentation
of the SDK also count as ignored; they are there to be read.

Many tests ask another program what is right: Python, `bc`, `dash`, the programs of GNU, `unzip`, `ffmpeg`, ImageMagick,
`fsck.vfat`, `sbverify` and others. If your computer does not have one, that comparison is passed over. The four
ignored tests of `duffos-tls` that talk to OpenSSL need it.

`cargo test` runs the tests of `duffos-crypt` and `duffos-secrets` a second time, with the form of the ciphers that the
kernel uses.

## What each crate covers

What a crate does is at the top of its `src/lib.rs`.

### Kernel, start and disks

| Crate | What its tests cover |
|---|---|
| `duffos-kcore` | the logic of the drivers and the kernel: ACPI tables, AHCI, NVMe, xHCI, hubs, network adapters, I2C; scheduler, mutexes, lock order, threads, swap, heap; keyboard layouts, mouse, drag and drop, EDID. Made-up devices answer late, never or with lies |
| `duffos-abi` | numbers and layouts of the system calls. `crates/abi/tests/frozen.rs` holds them against `contract-<version>.txt`, **which is never edited** |
| `duffos-exe` | executables and libraries: good ones, damaged ones, cut ones, those of older versions |
| `duffos-aml` | the programs in ACPI tables, with the answers of ACPICA, the interpreter of other systems |
| `duffos-boot`, `duffos-bootui` | which disk is the root, boot options, the record of starts, updates and going back, Secure Boot; the list of choices |
| `duffos-fs` | GPT, FAT32 and DuffFS: random operations against a model, the power cut after every write, failing disks, repair, owners and rights |
| `duffos-duff-reader` | the second reader of DuffFS, which shares nothing with the driver |
| `duffos-setup`, `duffos-disks` | installing, repairing and partitioning beside other systems, with the power cut at every write |
| `duffos-crypt`, `duffos-secrets` | ciphers by the examples of their standards, the key area of an encrypted disk, recovery keys |
| `duffos-random` | random numbers, and when enough was collected |

### Devices, network and security

| Crate | What its tests cover |
|---|---|
| `duffos-hid`, `duffos-bluetooth`, `duffos-uvc` | what keyboards, mice, touchpads, Bluetooth devices and cameras say, damaged too |
| `duffos-audio`, `duffos-power` | mixing, rates, codecs and USB sound; batteries and temperatures |
| `duffos-net`, `duffos-fetch`, `duffos-tls` | addresses, time and summer time, HTTP, downloads that break off, encrypted connections and bad certificates |
| `duffos-guard`, `duffos-permits` | the panel that asks for passwords, who may use which path, permissions of programs |
| `duffos-pack`, `duffos-catalogue` | packages, signatures, installing and updating with a cut after every step, lists of programs |
| `duffos-registry` | the text of the registry, every setting, its default and wrong values |

### Desktop and programs

| Crate | What its tests cover |
|---|---|
| `duffos-gfx`, `duffos-desk` | drawing, themes, fonts, painting only what has changed; icons, shortcuts, the Recycle Bin, notifications |
| `duffos-text`, `duffos-explorer` | the text behind Notepad and every field; what the File Explorer shows, copies and moves |
| `duffos-shell` | the language of the prompt against `dash`, its commands against those of GNU, Italian messages |
| `duffos-lang` | translations, dates and numbers in each language |
| `duffos-archive`, `duffos-backup` | archives of other programs, backups that are cut off or damaged |
| `duffos-picture`, `duffos-media`, `duffos-player`, `duffos-print`, `duffos-calc` | pictures, sound files, playing lists, pages for printers and PDF, sums; each against other programs |
| `duffos-sdk` | the parts of the SDK that are no system calls |

### Build tool

| Crate | What its tests cover |
|---|---|
| `duffos-licences` | that every crate of others has a known licence |
| `xtask` | the images, signing, the runner of the scenarios with its lab, and that every scenario can be read. Every option and step has to be described. It also reads the source of the kernel for risky assembly, and checks the translations and the documents |

## Files the tests use

| Folder | What it is |
|---|---|
| `tests/keys/` | `test-maker.key` signs packages and updates; `lies/` has files with keys that say what they may not |
| `tests/secure-boot/` | two keys with certificates for the firmware, `test` and `another` |
| `tests/certificates/` | certificates of web servers, good and bad, made by `make.sh` |
| `tests/acpi/` | ACPI tables and the answers of ACPICA. After a change to a table or a question run `cargo xtask acpi-tables`, which needs `iasl` and `acpiexec`; with `--check` it only says what would differ |
| `tests/frozen/` | programs of DuffOS 0.6.0, which have to go on running. They are never rebuilt |

**The keys of the tests are public**, so a signature made with them says nothing. Only a build with test features
believes them. An ordinary build knows the key of DuffOS alone: two tests in `crates/pack/` and the scenarios
`s5-signed-ordinary`, `i4-update-ordinary` and `i5-catalogue-ordinary` hold that. See
[Keys of whoever publishes DuffOS](../building/keys.md).

## Looking at pictures and volumes

Two tests write something for a person:

```
# every question of the panel that asks for passwords, as a picture
DUFFOS_PICTURES=<folder> cargo test -p duffos-guard --test panel
# disk images before and after an installation
DUFFOS_SETUP_IMAGES=<folder> cargo test --release -p duffos-setup -- --ignored images_for_other_tools
```
