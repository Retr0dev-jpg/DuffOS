# Dependencies

**Code:** `Cargo.toml`, `kernel/Cargo.toml`, `crates/tls/`, `crates/secrets/`, `crates/crypt/`, `crates/licences/`, `.cargo/config.toml`, `DuffOS-Apps/pdf/`

Nearly all of DuffOS is written in the two repositories. This page lists the crates from outside that they name, what each
is for, and why it was not written here. The exact versions are in the `Cargo.toml` of the crate that uses them.

## Adding one

* Only for a good reason: cryptography, a format with years of corner cases, or plain data.
* Without default features, and pinned to one version (`"=1.2.3"`). What goes into the kernel or a program has to be
  `no_std`.
* With a licence that fits. `cargo xtask licences` names a crate without a licence or without its text, or with a licence
  that nobody has looked at, and the build stops at it. The licences that were looked at are in
  `crates/licences/src/known.rs`.
* Add it to this page.

Many licences ask for their text beside the program. The build tool collects them for every image and update in
`/System/Apps/licences.txt`, which *Settings > About > Licences...* opens. A package has a `licences.txt` of its own.

## The kernel

It has ten: these five, and those of passwords and encrypted disks below.

| Crate | Licence | For | Why not written here |
|---|---|---|---|
| `uefi` | MIT or Apache-2.0 | the calls to the firmware; also in the boot manager, which has nothing else from outside | a large interface, exactly specified |
| `noto-sans-mono-bitmap` | MIT; the font OFL 1.1 | the font, as bitmaps; also in every program with a window | a font is data, not code |
| `chacha20` | MIT or Apache-2.0 | the cipher behind the random numbers | of RustCrypto, and audited |
| `zeroize` | Apache-2.0 or MIT | wipes passwords and keys from memory; also in every program with a window | the compiler may drop a write that nobody reads |
| `smoltcp` | 0BSD | the TCP/IP stack, with DHCP and DNS | years against real networks; see [Design decisions](../decisions/README.md) |

`smoltcp` has a fixed list of features in `kernel/Cargo.toml`. Finding an address of IPv6 is not among them: that is our
own, `crates/net/src/slaac.rs`.

### Passwords, swap and encrypted disks

These are in the kernel, in the build tool, and in the programs that make or change an
[encrypted disk](../guide/encrypted-disk.md).

| Crate | Licence | For |
|---|---|---|
| `argon2`, `chacha20poly1305`, `base64ct` | MIT or Apache-2.0 | `crates/secrets`: a key made of a password (Argon2id), and the key of a disk wrapped with it |
| `subtle` | BSD-3-Clause | comparing two hashes without showing where they differ |
| `aes` | MIT or Apache-2.0 | `crates/crypt`: the cipher of swap and of encrypted disks. The mode around it, XTS, is written here, because the crate for it is four times slower; the tests compare the two |

A mistake in cryptography shows nowhere, so none of the ciphers is written here. They are told in `.cargo/config.toml` to
do without vector instructions: the kernel does not touch those registers, and the compiler gives up on some of the
crates otherwise.

## Programs

| Crate | Licence | For |
|---|---|---|
| `libm` | MIT | sine, square root and the like, for programs that say `float` |
| `miniz_oxide` | MIT, Apache-2.0 or Zlib | packing for ZIP, gzip and PNG: Archive, Backup, Camera, PDF Viewer |
| `zune-png`, `zune-jpeg`, `zune-core` | MIT, Apache-2.0 or Zlib | the insides of PNG and JPEG, by way of `crates/picture` |
| `weezl` | MIT or Apache-2.0 | the packing of GIF |
| `nanomp3-core` | MIT or Apache-2.0 | one frame of an MP3, by way of `crates/media`. WAV, FLAC and Ogg Vorbis are written here |
| `ed25519-dalek` | BSD-3-Clause | the signatures of packages, updates and catalogues, for programs with the feature `signatures` or `catalogue` of the SDK |

### HTTPS

`crates/tls` brings the largest body of code from outside. It is all Rust, without a C compiler, and lies in one shared
library, so that the programs that fetch something do not carry it.

| Crate | Licence | For |
|---|---|---|
| `rustls`, with `rustls-webpki` | Apache-2.0, ISC or MIT; ISC | the protocol, TLS 1.3 and 1.2, and checking the certificates |
| `webpki-roots` | CDLA-Permissive-2.0 | whom Mozilla trusts to sign certificates |
| `aes-gcm`, `chacha20poly1305` | MIT or Apache-2.0 | the ciphers of a connection |
| `x25519-dalek`; `p256`, `p384` | BSD-3-Clause; MIT or Apache-2.0 | agreeing on a key, and checking signatures. **`p256` and `p384` were never audited**, as their authors say |
| `rsa` | MIT or Apache-2.0 | checking signatures. Its known weakness is in the half with a secret key, which no program calls. The build tool does, to sign for Secure Boot on your own computer |
| `sha2`, `hmac`, `once_cell` | MIT or Apache-2.0 | sums, and keys made of them; a small helper |

The list of `webpki-roots` is as old as the DuffOS it was built into.

### The PDF Viewer

Its library is `DuffOS-Apps/pdf/`.

| Crate | Licence | For |
|---|---|---|
| `hayro-syntax` | Apache-2.0 or MIT | the objects of a document, also of a damaged or locked one |
| `hayro-interpret`, `hayro-font` | Apache-2.0 or MIT | what a page says, and the older kinds of fonts. **Taken over** into `pdf/` and changed: they wanted a standard library, and could not be stopped in the middle of a page. `DuffOS-Apps/pdf/TAKEN-OVER.md` says what was changed |
| `skrifa`, `hayro-cmap`, `hayro-postscript` | MIT or Apache-2.0 | the outlines of the letters, and which letter is meant |
| `tiny-skia`, `kurbo` | BSD-3-Clause; Apache-2.0 or MIT | lines, curves and turned pictures. Filling an outline is written here (`DuffOS-Apps/pdf/src/fill.rs`), because damaged documents ended the crate |
| `phf`, `siphasher`, `smallvec`, `bitflags`, `bytemuck`, `once_cell`, `libm` | MIT, Apache-2.0 or Zlib | small helpers of those above |

The fourteen fonts that a document may use without bringing them are those of PDFium, by Foxit, under a licence of the
BSD kind.

## The font

Noto Sans Mono, Copyright 2022 The Noto Project Authors, under the [SIL Open Font License 1.1](https://openfontlicense.org).
The build tool makes the files `/System/Fonts/noto-sans-mono-16.font`, `-20`, `-24` and `-32` from the crate. The licence
has to go wherever the font goes, so its text, `rootfs/System/Fonts/OFL.txt`, lies beside them.

## Build tool and tests only

| Crate | For |
|---|---|
| `fatfs` | makes and fills FAT32 volumes, and checks our own driver in the tests. It writes the entries `.` and `..` in a way that `fsck.vfat` reports as damage; `xtask/src/fatfix.rs` puts that right |
| `smoltcp`, with `std` | the network of the scenarios, `xtask/src/lab.rs` |
| `rustls-rustcrypto` | the cryptography of the server that HTTPS is tested against, so that both ends do not share a mistake |
| `xts-mode` | the other XTS that `crates/crypt` is compared with |

The [CI](ci.md) uses only actions of GitHub itself, and programs of the runner: QEMU, OVMF, `zip`, `unzip`, `fsck.vfat`,
`sgdisk` and `sbverify`.
