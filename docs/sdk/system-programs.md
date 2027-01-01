# Programs of the system

**Code:** `DuffOS-Apps/settings/`, `DuffOS-Apps/choices/`, `DuffOS-Apps/.cargo/config.toml`, `sdk/src/rights.rs`, `crates/exe/`

The programs in `/System/Apps` come with DuffOS. They may do what the user may do, without permissions, unless their
note has an `asks` line: then they may do just that. This page is about what only they do, and about how every program
is linked.

Logic goes into a crate under `crates/` of `DuffOS`, where it is tested on the build machine; the folder of the program
has its window. What else a new program of the system needs is in
[Adding something to the system](../internals/adding-to-the-system.md#what-the-user-sees).

## Asking for an administrator

On a computer with users, a change for everybody, or of a file outside the home folder and `/tmp`, answers
`Error::NotAllowed`. Wrap it:

```rust
rights::with_administrator(&said!("Change the size of the screen"), || change())
```

If an administrator is what is missing, the system asks for one with that reason and the closure runs again. The
password goes to the system and to no program. A yes holds until the program ends, or until it calls
`rights::give_back`. After a no the error is `Error::Cancelled`: say nothing about it. On a computer without users
nobody is asked. A program that is not of the system cannot ask at all, and one that opens files of others for the
user, as Notepad does, should not.

## A new page in Settings

1. Write a file in `settings/src/pages/` with a type that has the trait `Page` (`settings/src/page.rs`): its title, its
   picture, what it paints, what the keyboard can be on (`type Part`), and `told`, the line that the scenarios read.
2. Add a line to the list `pages!` in `settings/src/pages/mod.rs`, below those that are there, so that each page keeps
   its row.
3. Write what it stores to `registry::settings_key(key)`. A matter of taste is then the user's own.
4. Keep the page small enough for the smallest window, or give it a bar.

The list at the left, Tab and buttons are done for you in `page.rs` and `frame.rs`, a switch in `switch.rs`, a
list to choose from in `choices/src/list.rs`. What Welcome asks as well (language, place, look) is in `choices/` too.
The name in the list has room for 14 characters; `name_in_list` gives a shorter one.

| Your page | Look at |
|---|---|
| has more than fits | `power.rs`, `pointer.rs`, `network.rs` |
| shows what changes by itself | `printers.rs`: `every_ms` and `tick` |
| stores nothing and asks the system at the click | `start.rs` |
| starts something that takes time | `bluetooth.rs` |
| has the system ask for a password | `encryption.rs` |

## How a program is linked

The options are in `.cargo/config.toml` of `DuffOS-Apps`, with the reason for each.

* A program is a position-independent ELF executable (`--pie`). The system loads it at another address each time.
* Addresses in its data are listed in the file (`--pack-dyn-relocs=relr`), and the system puts them right before it
  starts the program. No names are looked up. A shared library is something a program opens while it runs
  (`library` in the SDK).
* The system refuses a file whose parts overlap, lie outside the memory of a program, or are writable and executable at
  once.
* A program that is linked to one fixed address, as all were up to 0.6.0, still runs, always at that address.
  `cargo xtask` of the system puts none on the volume. DuffOS 0.6.0 refuses the programs of today.

When the system ends a program, the log names the instruction twice, as in `0x43b6328eb7e7 (+0x107e7)`: where it was this
time, and where it is in the file. The second number is what `llvm-objdump` and `addr2line` want.
