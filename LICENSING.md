# Who may do what with DuffOS

Copyright (c) 2026 Retr0dev-jpg

DuffOS is free software. There are two licences, and each crate names its own in
its `Cargo.toml`:

| What | Licence |
|---|---|
| The kernel, the boot manager, the build tool, the scenarios, the documents, and every crate that says `license.workspace = true` | the GNU General Public License, version 3 and no other: [LICENSE](LICENSE) |
| What goes into the programs of others: the SDK (`sdk/`) and the crates it is made of (`abi`, `audio`, `boot`, `catalogue`, `exe`, `fetch`, `fs`, `gfx`, `kcore`, `lang`, `net`, `pack`, `permits`, `power`, `print`, `registry`, `secrets`, `text` and `tls` in `crates/`) | the MIT licence: [LICENSE-MIT](LICENSE-MIT) |

In short: everybody may use DuffOS, copy it, change it and sell it. Whoever hands on a
changed DuffOS hands on its source as well, under the same licence. What is
under the MIT licence may go into anything, also into what is not free. There is no warranty for any of
it. What counts is the text of the licences and not this summary.

The programs of the system are in a repository of their own,
[DuffOS-Apps](https://github.com/Retr0dev-jpg/DuffOS-Apps), under the same two licences.

## Programs for DuffOS

A program that only uses DuffOS is no part of it: one that makes its system
calls, is built with the SDK, the C library or the shared libraries, reads and
writes its files and its registry, or talks to its other programs. Whoever
writes one chooses the licence of it, and may sell it and keep its source.

As far as the GNU General Public License would ask for more, this is an
additional permission under its section 7, by the holder of the copyright.

## What others have written

The crates that DuffOS uses have licences of their own, and so has the font
(`rootfs/System/Fonts/OFL.txt`). `cargo xtask licences` lists them, and
`/System/Apps/licences.txt` on the disk of DuffOS has their texts.

The secret half of the key that updates of DuffOS are signed with is not part of
the source. Whoever makes a DuffOS of their own signs with a key of their own (see "Keys
of whoever publishes DuffOS" in the README).
