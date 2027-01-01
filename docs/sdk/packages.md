# Packages

**Code:** `crates/pack/`, `crates/licences/`, `DuffOS-Apps/xtask/src/main.rs`, `DuffOS-Apps/installer/`, `DuffOS-Apps/clock/`, `DuffOS-Apps/clock-seconds/`

A package is one file, ending `.duff`, with a program and the files that go with it. The Installer of DuffOS installs the
program from it. What the user sees of that is in [Programs](../guide/programs.md).

## Making one

In `DuffOS Apps`:

```
cargo xtask pack clock
```

builds the program and writes `target/packages/clock-2.2.0.duff`. A second argument names another file to write. Id, name,
version and description come from the [note of the program](programs.md#the-note), so nothing is written down twice.

To have the package on the volume of the image that you build, give `programs.txt` a path that ends with `.duff`:

```
clock         /samples/clock-2.2.0.duff
```

**It is refused** if

* the note has neither a `window` nor `prompt: "yes"`: what is installed goes into the Menu,
* a crate in it has no licence, one that nobody has looked at (`crates/licences/src/known.rs`), or no text of it,
* this version was [published](releases.md#what-can-be-released) with something else in it.

## What goes in

| In the package | Where it comes from |
|---|---|
| `<id>.app` | The program |
| its other files | The folder `files/` of the program, folders in it three deep at most. `clock/files/readme.txt` becomes `/Apps/Clock/readme.txt` |
| `languages/<language>.txt` | The [texts in other languages](services.md#texts-in-other-languages), from `DuffOS-Apps/languages/` |
| `licences.txt` | The crates of others in the program, with the texts of their licences. The tool writes it |

A package has 256 files at most and is not compressed. It begins with a head that names every file with its length and its
SHA-256 sum. `crates/pack/src/lib.rs` describes the format, and is the one place that knows it.

The sums show that a package arrived as it was made. They do not show who made it: that takes a signature.

## Signing

A signature says that a package comes from whoever has a certain key, and that nothing in it has changed since. It does not
say that the program is good.

1. Make a key, once, in `DuffOS`. It asks for a passphrase, refuses a folder that is in a repository, and names the
   fingerprint, which you publish so that others can compare it:

   ```
   cargo xtask keygen <folder>/anna.key
   ```

2. Name the key when you pack, in `DuffOS Apps`. `release` signs in the same way:

   ```
   DUFFOS_SIGNING_KEY=<folder>/anna.key cargo xtask pack clock
   ```

   In PowerShell set the variable first: `$env:DUFFOS_SIGNING_KEY = "<folder>/anna.key"`.

A package that is there already you sign in `DuffOS` with `cargo xtask sign <file> --key <file of the key>`. Up to four
makers can sign one package; if one signature is wrong, the package is refused.

* **From then on only the same key replaces the program.** An unsigned package, or one of somebody else, is refused until
  the user has uninstalled the program. Whoever loses the key cannot make a new version for those who have the program, so
  keep a copy ([where keys belong](../building/keys.md#making-a-key)).
* The Installer shows the name of a maker that the computer knows. Otherwise it says *somebody unknown* with the fingerprint,
  and the user can choose to trust that maker.
* An unsigned package can be installed too, and the Installer says that nobody has signed it.
* `tests/keys/test-maker.key` is public. Only a test build believes it.

## What a program needs

```rust
duffos_sdk::program! {
    main: main,
    id: "words",
    name: "Words",
    version: env!("CARGO_PKG_VERSION"),
    window: "480x320",
    needs: "dictionary >= 1.0, system >= 0.7.0",
}
```

`system` is DuffOS itself. Only "at least this version" can be said, and a need without a version takes any.

* The Installer refuses the package while something is missing or too old, and names it. It fetches nothing.
* [Programs and Updates](../guide/updates.md) fetches what is needed along with the program, if the same catalogue has it.
* **Nobody looks when the program starts.** The user can uninstall the other program or put an older version in its place,
  after a warning. So your program should be able to say in words that it is not there.

## Getting a package to a computer

| Way | How |
|---|---|
| In the image | A line in `programs.txt`, as above. Any other file goes under `rootfs/` in `DuffOS`, at the same place as on the volume |
| On a stick | Copy it onto a stick with FAT32 and open it there. Not the stick that DuffOS starts from: other systems cannot read DuffFS |
| Into a volume, from the computer that builds | `cargo xtask volume write` in `DuffOS` |
| Over the network | `curl -o /Home/clock.duff <address>` at the Command Prompt. The same line with `-C` goes on after a break |
| From a catalogue | A signed list on a web server. [How to make one](../building/keys.md#a-catalogue-on-the-network). None exists for these programs yet |

**No package was installed from a stick yet, and none was ever fetched from GitHub.** The Installer checks sums and
signatures wherever the file came from.

On a live system (the ISO image) what you install is gone when the computer is switched off.
