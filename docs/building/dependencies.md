# Dependencies

The kernel has ten dependencies outside this repository: the five in this
table before `libm`, four that its users brought and one that swap brought,
which are in the table under *Passwords, swap and encrypted disks* further
down. Two of the five, the font and `zeroize`, are in
every program with a window as well. One more is in programs only, those that
say `float`, and the last three rows are in single programs. HTTPS and the PDF
Viewer have tables of their own:

| Crate | Used for | Why not written here |
|-------|----------|----------------------|
| [`uefi`](https://crates.io/crates/uefi) (without default features) | the calls to the firmware before `ExitBootServices`: Graphics Output Protocol, loaded image, configuration tables, memory map; the types of its services for the calls afterwards, which the kernel makes itself | the UEFI structures and calling conventions are a large, exactly specified interface; a maintained binding is safer than a private copy of it, and most of it is used during a few milliseconds of the boot only |
| [`noto-sans-mono-bitmap`](https://crates.io/crates/noto-sans-mono-bitmap) 0.4 (licence MIT; the font in it has one of its own, see below) | the font: pre-rendered bitmaps of the characters of ASCII and Latin-1, regular and bold, 16 pixels high | a font is data, not code; drawing 189 characters twice by hand adds nothing |
| [`chacha20`](https://crates.io/crates/chacha20) 0.10.2 (without default features; licence MIT or Apache-2.0) | the cipher that makes the random numbers from what was collected | a cipher that is written once more is a cipher nobody has looked at; this one is of the project RustCrypto and has been audited |
| [`zeroize`](https://crates.io/crates/zeroize) 1.9.2 (without default features; licence Apache-2.0 or MIT) | wipes memory in a way the compiler does not leave out: what is typed as a password (in the panel of the system, and in the field for one in a program, as the PDF Viewer has for a locked document) and what it is worked through in, and what the cipher of the random numbers leaves behind | the compiler may drop a write that nobody reads; that it does not is all this crate is about |
| [`smoltcp`](https://crates.io/crates/smoltcp) 0.14.0 (without default features; licence 0BSD) | the TCP/IP stack of the network: Ethernet frames, ARP, IPv4, ICMP, UDP, TCP, and its clients for DHCP and DNS | a stack that has been run against real networks for years is worth more than one written in a few weeks; see [Design decisions](../decisions/README.md) |
| [`libm`](https://crates.io/crates/libm) 0.2.16 (without default features, with `arch`; licence MIT) | in programs with floating-point numbers only: sine, square root, logarithm and the other functions that `core` does not have, as `duffos_sdk::float::math` | it is of the Rust project itself, in Rust alone, and is what Rust uses where there is no C library; functions like these are right to the last bit only after years of others looking at them |
| [`miniz_oxide`](https://crates.io/crates/miniz_oxide) 0.8.9 (without default features; licence MIT, Apache-2.0 or Zlib) | in Archive and in Backup, by way of `crates/archive`, in Camera, by way of `crates/picture`, and in the PDF Viewer: packing and unpacking what ZIP, gzip and PNG rest on (deflate) | the library that comes with Rust uses the same one, and it has been fed with damaged data for years |
| [`zune-png`](https://crates.io/crates/zune-png) 0.5.3, [`zune-jpeg`](https://crates.io/crates/zune-jpeg) 0.5.17 and [`zune-core`](https://crates.io/crates/zune-core) 0.5.6 (each MIT, Apache-2.0 or Zlib), [`weezl`](https://crates.io/crates/weezl) 0.1.10 (MIT or Apache-2.0), all without default features | in Pictures, by way of `crates/picture`: the insides of PNG and JPEG, and the way a GIF is packed; all of them are in Player too, for the covers, and the one for JPEG in the PDF Viewer and in Camera, whose cameras send photographs | these formats have corners that take years to be found; BMP and everything around the insides are written here |
| [`nanomp3-core`](https://crates.io/crates/nanomp3-core) 0.2.0 (MIT or Apache-2.0) | in Player, by way of `crates/media`: what is in one frame of an MP3; finding the frames, what stands before and behind them, and WAV, FLAC and Ogg Vorbis are written here | the tables and filters of MP3 are long and exactly specified; the crate has no `unsafe` in it, needs neither memory nor a system, and 5,000,000 frames of noise did not end it |

All of them are `no_std`. `uefi` pulls in a few small helper crates for its
types and no further run-time code. The boot manager has `uefi` and nothing
else from outside. `chacha20` brings `rand_core` and `cpufeatures` with it
(each MIT or Apache-2.0), beside `cfg-if` and `zeroize`; it is told to use its
form without vector instructions, which the kernel does not touch
(`.cargo/config.toml`). `smoltcp` brings four small crates with it: `managed`
(0BSD), `heapless` with `hash32` and `stable_deref_trait` (each MIT or
Apache-2.0), beside `byteorder` (Unlicense or MIT), `bitflags` and `cfg-if`
(each MIT or Apache-2.0), which were here before. It is built with a fixed list
of features (`kernel/Cargo.toml`): IPv4 and IPv6 over Ethernet, the sockets for ICMP,
UDP, TCP, DHCP and DNS, and the answer to echo requests; not its way to find an address of IPv6, which is
our own (`crates/net/src/slaac.rs`); no logging, and no floating point. `Cargo.lock` also names the crates of its optional
features (`defmt` and what that needs), which are not built. `uefi` is a
dependency of `crates/bootui` too, which asks the firmware for keys and is part
of the kernel and of the boot manager. The font and `zeroize` are dependencies
of `crates/gfx`, so the programs carry them too. They and the SDK have no other
dependency outside this repository but `libm`, for the programs that ask for
it, what archives, pictures, MP3 files and PDF documents take, for the programs
that open them, what checks a signature, for those that have the feature
`signatures` or `catalogue` (the Installer, `update.app` and `desktop.app`),
and what HTTPS takes, for the library `tls`: the stack and the cipher of the
random numbers are in the kernel alone.

**HTTPS** (`crates/tls`) is the largest body of code from outside: 60 crates in
the library that has it, all of them Rust, and none that runs a C compiler. A
program that fetches something (`curl`, Print, Programs and Updates and
`knock.app` so far) has the
half of the crate that calls the library, and none of them. Those the library
asks for by name are in this table; each is pinned to one version and comes
without default features:

| Crate | Used for | Why not written here |
|-------|----------|----------------------|
| [`rustls`](https://crates.io/crates/rustls) 0.23.49 (Apache-2.0, ISC or MIT), with `rustls-webpki` 0.103.17 (ISC) for the certificates | the protocol, TLS 1.3 and 1.2: what is said in which order, and which certificate is believed | the rules are many, and a mistake in them shows nowhere until somebody looks for it; others have looked at this one for years |
| [`webpki-roots`](https://crates.io/crates/webpki-roots) 1.0.12 (CDLA-Permissive-2.0) | whom Mozilla trusts, about 120 who sign certificates for the web | it is a list, and somebody has to keep it |
| [`aes-gcm`](https://crates.io/crates/aes-gcm) 0.11.1 and [`chacha20poly1305`](https://crates.io/crates/chacha20poly1305) 0.11.0 (each MIT or Apache-2.0) | the two ciphers of a connection | of the project RustCrypto, like most that follow. A security firm looked at both in 2020, in older versions, and found nothing of weight |
| [`x25519-dalek`](https://crates.io/crates/x25519-dalek) 3.0.0 (BSD-3-Clause); [`p256`](https://crates.io/crates/p256) and [`p384`](https://crates.io/crates/p384) 0.14.0 (each MIT or Apache-2.0) | how two that have never met agree on a key; the last two also check signatures | as above; but the curves of the last two were **never audited**, as their authors say |
| [`rsa`](https://crates.io/crates/rsa) 0.10.0 (MIT or Apache-2.0) | checking the signatures under most certificates. The known weakness of this crate is in the half that has a secret key, which no program calls; the build tool does, to sign for Secure Boot on the computer of whoever has the key | as above; audited in 2019, and changed a lot since |
| [`ed25519-dalek`](https://crates.io/crates/ed25519-dalek) 3.0.0 (BSD-3-Clause) | signatures of the kind Ed25519 under certificates; and those of packages and of new versions of the system: the programs that install check them (the feature `signatures` of the SDK), and the build tool makes them | as above; it is of the project that `x25519-dalek` is of |
| [`sha2`](https://crates.io/crates/sha2) 0.11.3 and [`hmac`](https://crates.io/crates/hmac) 0.13.0 (each MIT or Apache-2.0) | sums over what was said, and keys made of them | as above |
| [`once_cell`](https://crates.io/crates/once_cell) 1.21.4 (MIT or Apache-2.0) | keeps what is wrong with a certificate until it is said | `rustls` brings it anyway |

The server that the tests and the scenarios talk to has the same protocol and
the cryptography of
[`rustls-rustcrypto`](https://crates.io/crates/rustls-rustcrypto) 0.1.0-pre.0
(Apache-2.0, ISC or MIT), so that both ends do not have the same mistakes in
the piece that joins the two; it is in no program.

**Most of these licences ask for their text beside a program that is handed
on.** The build tool collects them with every image and every update: it asks
Cargo which crates are in the kernel, the boot manager and the programs, reads
the texts and the names in the folders of those crates, and writes one file,
`/System/Apps/licences.txt`, with the library of Rust and the font in it as
well. *Settings > About > Licences...* opens it, and so does *Licences...* in the
menu of the PDF Viewer. A package has a `licences.txt` of its own, with what is in
that program. A crate without a licence, with one that nobody has looked at (the
list is `crates/licences/src/known.rs`), or without its text stops the build
and is named. `cargo xtask licences` says all of it, with the crates that only
the build needs apart.

**The PDF Viewer** has 38 crates from outside in it: the font and `zeroize`,
which every program with a window has, 34 others from crates.io, and two that
were taken over from there. 12 more take part while it is compiled only. Those
its library asks for by name:

| Crate | Used for | Why not written here |
|-------|----------|----------------------|
| [`hayro-syntax`](https://crates.io/crates/hayro-syntax) 0.10.0 (Apache-2.0 or MIT), which brings readers for the pictures in a document (`hayro-jpeg2000`, `hayro-jbig2`, `hayro-ccitt`, `zune-jpeg`) | the objects of a document, also of a damaged one, and what is locked with a password | the format has thirty years of corners, and most programs that write it have made some of their own |
| [`hayro-interpret`](https://crates.io/crates/hayro-interpret) 0.10.0 and [`hayro-font`](https://crates.io/crates/hayro-font) 0.6.0 (each Apache-2.0 or MIT), **taken over** into `pdf/` of the programs | what a page says, step by step, and the older kinds of fonts | as above. The two want a standard library, which no program here has, and could not be stopped in the middle of a page; what was changed is in `pdf/TAKEN-OVER.md` |
| [`skrifa`](https://crates.io/crates/skrifa) 0.50.0 (MIT or Apache-2.0), [`hayro-cmap`](https://crates.io/crates/hayro-cmap) 0.1.2 and [`hayro-postscript`](https://crates.io/crates/hayro-postscript) 0.2.0 (each Apache-2.0 or MIT) | the outlines of the letters, and which letter is meant | as above |
| [`tiny-skia`](https://crates.io/crates/tiny-skia) 0.12.0 (BSD-3-Clause), [`kurbo`](https://crates.io/crates/kurbo) 0.13.2 (Apache-2.0 or MIT) | lines, dashes, pictures that are turned, and most of the ways in which one thing shines through another; the curves of an outline | a line with dashes, joints and ends has many cases that are easily got wrong. Filling an outline is written here (`pdf/src/fill.rs`): with lines that lead far away from the page, as damaged documents have them, the crate ended the program |
| [`phf`](https://crates.io/crates/phf) 0.13.1 (MIT), [`siphasher`](https://crates.io/crates/siphasher) 1.0.5, [`smallvec`](https://crates.io/crates/smallvec) 1.16.7, [`bitflags`](https://crates.io/crates/bitflags) 2.13.2, [`once_cell`](https://crates.io/crates/once_cell) 1.21.4 (each MIT or Apache-2.0), [`bytemuck`](https://crates.io/crates/bytemuck) 1.25.2 (Zlib, Apache-2.0 or MIT), `libm` | tables that are made while the program is built, sums over names, short lists, and the like, which the two that were taken over ask for; `bytemuck` hands the pixels to `tiny-skia` | the others bring most of them anyway |

The fourteen fonts that a document may use without bringing them are those of
PDFium, by Foxit, under a licence of the BSD kind.

**Passwords, swap and encrypted disks.** `crates/secrets` is in the kernel since
there are users, and `crates/crypt` since memory goes to the disk (see
[Swap](../guide/swap.md)). Both are also in the programs that make or change an [encrypted
disk](../guide/encrypted-disk.md), *Install DuffOS* and Settings, and in the build tool. Each of
these is pinned to one version and comes without default features:

| Crate | Used for | Why not written here |
|-------|----------|----------------------|
| [`argon2`](https://crates.io/crates/argon2) 0.6.0 and [`chacha20poly1305`](https://crates.io/crates/chacha20poly1305) 0.11.0, with [`base64ct`](https://crates.io/crates/base64ct) 1.8.3 (each MIT or Apache-2.0) and [`subtle`](https://crates.io/crates/subtle) 2.6.1 (BSD-3-Clause) | `crates/secrets`: a key made of a password (Argon2id), the key of a disk wrapped with it, the text that is kept of a password, two hashes compared in a time that does not say where they differ | a mistake in cryptography shows nowhere; these are the crates of the project RustCrypto and of those it builds on, and what comes out of them is held here against the examples of the standards |
| [`aes`](https://crates.io/crates/aes) 0.9.4 (MIT or Apache-2.0) | `crates/crypt`: the cipher of the pages in swap, and of an encrypted disk; the mode around it, XTS, is written here, because the crate for it hands over one block at a time and is four times slower | as above |

`zeroize` is in both of them as well, and in `guard`, `bluetooth` and `registry`,
which have the keys of paired devices for a moment; `miniz_oxide` is in `backup`, by
way of `archive`, and in `uvc`, by way of `picture`. `setup` and `disks` have the
crates of this table, by way of `secrets` and `crypt`, and no others from outside.
None at all have `hid`, `aml`, `audio` and `power`, which the kernel uses, and
`calc`; `catalogue` has only what checks its signature, by way of `pack`, and
`print` only the font and `zeroize`, by way of `gfx`. The ciphers are told, like
`chacha20`, to use their forms without vector instructions, for the kernel and for
programs (`.cargo/config.toml`); without that the compiler gives up on two of them.
The tests of `crypt` compare it with another implementation of the same mode,
`xts-mode` 0.6.0 (MIT).

**The font** is Noto Sans Mono, Copyright 2022 The Noto Project Authors
(<https://github.com/notofonts/latin-greek-cyrillic>), under the
[SIL Open Font License 1.1](https://openfontlicense.org). It is not only in
the kernel and the programs: the build tool turns the same crate, with more
characters and sizes, into the four files
`/System/Fonts/noto-sans-mono-16.font`, `-20`, `-24` and `-32` (318
characters each, 71 to 285 KB). The licence asks to go wherever the font
goes, so its text lies beside them, as `/System/Fonts/OFL.txt`
(`rootfs/System/Fonts/OFL.txt` in this repository).

The build tool and the tests use `smoltcp` as well, with `std`, for the
network the scenarios give a machine (`xtask/src/lab.rs`), and the font
crate for the font files, and one more crate, on the host only:

| Crate | Used for |
|-------|----------|
| [`fatfs`](https://crates.io/crates/fatfs) | formatting and filling the FAT32 file systems of the build tool: the first partition of the disk image, the ISO image, and the volume of the system where `--file-system fat32` asks for it; reading them back in test scenarios; cross-checking the kernel's FAT32 driver in its tests |

The small application that stands for another system in some scenarios
(`tests/stand-in`) is built with `uefi`, like the kernel; it is in no image
of DuffOS.

`fatfs` 0.3.6, the newest release, writes the start of a folder in a way
that every reader at hand accepts and `fsck.vfat` reports as damage: the
entries `.` and `..` each get a long-name entry and so are not the first
two, and `..` names the root folder by its real cluster number instead of
0. The build tool puts that right in every folder after `fatfs` has written
a volume (`xtask/src/fatfix.rs`), and the CI has `fsck.vfat` check the
result. Folders that DuffOS makes itself never had the flaw.

Everything else is written here: memory management, interrupt handling, the
scheduler, the drivers, the code of FAT32, DuffFS and GPT, the ACPI parsers and
the interpreter behind them, the boot manager, the window system, the shell and
the explorer; the loader of executables, the system calls and the SDK, the
registry, the package format with its SHA-256; in the build tool, the partition
tables, the ISO 9660 image and the VMware files. USB support brought no
dependency with it: the xHCI driver, the handling of devices and hubs, the
drivers for keyboards, mice and tablets with what reads their descriptions, and
the mass-storage driver with its SCSI commands are written here, from the
specifications, and so are the driver for NVMe, the start of the further
processors, and the languages. Of the network, the drivers of the adapters, the
SNTP client, HTTP and everything around the stack are written here; the stack
is not, and neither are the protocol and the cryptography of HTTPS. Of the
random numbers, collecting them and deciding when there are enough is written
here; the cipher is not.

The CI uses nothing but GitHub's own actions (`checkout`, `cache`,
`upload-artifact`, `download-artifact`) and programs of the runner: QEMU, OVMF,
`zip`, and for a second opinion `fsck.vfat` on the file systems with FAT32,
`sgdisk` on the partition tables, `sbverify` on the signatures for Secure Boot
and `unzip` on the archives. For DuffFS, which no other system knows, the second
opinion is `duff-read` (`crates/fs/tests/duff_reader`), written from the
document of the format by somebody who had not read the driver.
