# A new page in Settings

Each page of Settings is a file in `settings/src/pages/` with a type that has
the trait `Page`: what it is called, its picture, what it paints, what the
keyboard can be on (`type Part`) and what happens there, and the line the
scenarios read. What all pages have in common, such as the list at the left,
Tab and a button that acts when it is let go, is in `page.rs` and `frame.rs`; a
row that is on or off is in `switch.rs`, and a list to choose from in
`list.rs`. A new page is such a file and one line in the list `pages!` of
`pages/mod.rs`, at the place where it is to stand. What Welcome asks as well, the
language, the place and the look, is in the library `choices`, so that both have
the same lists and keep a choice in the same way. A page has to fit into the
smallest window. Three can have more than fits: *Power* moves by whole blocks
(`pages/power.rs`), and so does *Mouse and touchpad* (`pages/pointer.rs`), with
a bar, as *Network* has one (`pages/network.rs`). A page that shows what changes
by itself says how often it wants to look (`every_ms`); its `tick` gets the
`Place`, so it can ask something when an answer has come, as *Printers* does.
What it stores goes to `registry::settings_key(key)`, so that a matter of taste
is the user's own. A page that stores nothing and asks the system at the click
is *Start* (`pages/start.rs`). One that starts something which takes its time
and shows what has come of it is *Bluetooth* (`pages/bluetooth.rs`), and one
that has the system ask for a password *Encryption* (`pages/encryption.rs`). A
new page stands below those there are, so that each keeps its row.

# How a program is linked

`.cargo/config.toml` holds the options. The linker makes a position-independent
executable (`--pie`): every program is loaded somewhere else each time, in its
own address space. Its code finds everything from where it runs. In its data
stand addresses all the same, such as those of its texts and functions; the
linker writes down where they are (`--pack-dyn-relocs=relr`, one bit for most
of them), and the system puts them right before it loads the program. There is
nothing else it does at the start, and no names are looked up. A library of the
system is something a program asks for while it runs.

The file is an ELF executable with four parts to load (constants, code, tables
of addresses that are read-only once loaded, data). The system refuses a file
whose parts overlap, lie outside the memory of a program, or are writable and
executable at once, and one that wants an address written where it has no data.
Where the system ends a program, the log names the instruction twice: where it
was this time, and behind a plus where it is in the file
(`0x43b6328eb7e7 (+0x107e7)`), which is what `llvm-objdump` and `addr2line`
want.

A program that is linked to a fixed address, as all of them were up to DuffOS
0.6.0, still runs, and is always there. `cargo xtask` of the system puts none on
the volume. The other way round it does not work: DuffOS 0.6.0 refuses the
programs of today.
