# Packages

A program is distributed as a package: one file, ending `.duff`, with the
program and the files that go with it.

```
cargo xtask pack clock
```

builds the program and writes `target/packages/clock-2.0.0.duff`; a
second argument names another file to write. What goes in:

* the program, as `<id>.app`;
* every file in the folder `files/` of the package, if there is one, with
  its folders (three deep at most). `clock/files/readme.txt` ends up as
  `/Apps/Clock/readme.txt`;
* the texts of the program in other languages, if it has any:
  `languages/it/clock.txt` of this folder ends up as
  `/Apps/Clock/languages/it.txt`;
* `licences.txt`: which crates of others are in the program, and the texts of
  their licences, which most of them want beside it. The tool collects them from
  the folders of the crates (`../DuffOS/crates/licences`). If one has no licence,
  one that nobody has looked at, or no text of it, there is no package, and
  `cargo test` says so as well. The programs that are on the volume of the system
  have theirs in the file of the system, `/System/Apps/licences.txt`. What is
  taken over into this folder keeps its text beside its `Cargo.toml`, which
  names the licence.

Nothing about the package is written down twice: its id, name, version
and the sentence about it are read from the note of the program, which is
why a program without `id` cannot be packed. A program whose note asks for no
window cannot be either, unless it says `prompt: "yes"`: what is installed goes into the Menu, and
the Menu starts windows, or a Command Prompt for such a program.

The file is not compressed. It begins with a signature and the version of
the format; then come a short text that describes the program, the list
of the files with the length and the SHA-256 sum of each, a sum over all
of that, and the files themselves. The crate `duffos-pack` of the system
(`../DuffOS/crates/pack`) is the one place that knows the format: this
tool makes packages with it, the Installer reads them with it, and the
system uses it when it starts, to undo an installation that was cut off.

The sums show that a package arrived as it was made: one that was damaged on
the way is refused. They do not show who made it, and whoever can make a
package can make its sums. That is what a signature is for (below). What the
Installer installs, signed or not, can do what any program outside
`/System/Apps` can do: what the user allows it, of what its note asks for
([What a program may do](permissions.md)).

A line of `programs.txt` whose path ends with `.duff` puts the package of
a program on the volume instead of its file:

```
clock         /samples/clock-2.0.0.duff
clock-seconds /samples/clock-2.1.0.duff
```

In DuffOS, opening a package starts the Installer. It reads the whole package,
checks every sum, every name and every signature, says what the package holds,
who has signed it and what the program will be allowed to do if it is
installed, and asks, in its own window, with the buttons at the lower right;
then the program is in `/Apps/<its name>` and in the Menu. When
the question is about a program that is new there is a box at the lower left,
"Put a shortcut on the desktop", which is ticked: the program gets an icon
there, with the picture its note asks for. The shortcut is a text file that
names the program by its id (`program = clock`), so nothing in it has to change
when the program does. A version that is installed already is replaced after a
question, and what the program kept in the registry stays, and so does what the
user has allowed or refused it; only what the new version asks for beyond that
is shown again. The desktop is left as it is. Settings, on the page "Apps", lists what was installed, with its
version and what it holds on the volume, puts a shortcut to a program on the
desktop, and takes a program off the system again: its folder, its line in the
Menu, its shortcuts on the desktop, and its keys.

## Signing a package

A signature says that a package comes from whoever has a certain key, and that
nothing in it has changed since. It says nothing about whether the program is
any good.

```
cargo xtask keygen anna.key                                 in ../DuffOS, once
DUFFOS_SIGNING_KEY=/home/anna/keys/anna.key cargo xtask pack clock
```

* `keygen` asks for a passphrase and writes the secret half of the key into the
  file, which nobody can use without it. It refuses a folder that is in a
  repository. It names the fingerprint of the key, which is what others can
  compare. The README of the system has more about it, and about what the keys
  of DuffOS itself are for.
* `pack` and `release` sign what they make if the variable is set, and say so
  if it is not. A package that is there already is signed with `cargo xtask
  sign <file> --key <file of the key>` in `../DuffOS`. Several can sign one
  package.
* **The Installer says who it was**: by name if the computer knows the key,
  otherwise as somebody unknown, with the fingerprint, and offers to trust that
  maker from now on, under a name the user gives. A package that nobody has
  signed can be installed as well, after a question that says so.
* **From then on only the same key replaces the program.** An unsigned package,
  or one of somebody else, is refused until the user has taken the program off.
  So whoever loses the key cannot make a newer version any more for those who
  have the program: keep a copy.
* A signature that is wrong is worse than none: such a package is refused,
  whoever has made it.
* The key `tests/keys/test-maker.key` of the system is for its tests. Everybody
  has it, and only a test build believes it.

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

The line goes from the note into the package. The Installer refuses it as long
as something of that is missing or too old, names what it is, and fetches
nothing: the user installs the other program first. *Programs and Updates* does
fetch it: a program that is installed from a catalogue on the network brings
what it needs along, if the same catalogue has it, and the user is told before.
An older version of a
program can take the place of a newer one, and a program can be taken off,
although others need it; whoever does that, in Settings, with the Installer or
with `uninstall` at the prompt, is told which ones they are. When a program
starts nobody looks, so it should be able to say in words that the other one is
not there.

## How a package reaches a machine

The Installer takes a package from wherever a file can be: the disk DuffOS runs
from, or a stick.

* **With the image.** A line in `programs.txt` (above) puts the package into
  the image that `cargo xtask` builds in `../DuffOS`; a package that was built
  elsewhere is a file like any other, and a file put under `../DuffOS/rootfs/`
  is on the volume of the next image, in the same place.
* **On a stick.** Another system copies it onto one with FAT32, and DuffOS
  opens that when it is plugged in; a double click on the package there is
  enough. The stick has to be another one than the one DuffOS starts from: the
  volume of the image has DuffFS, which no other system reads. `cargo xtask
  volume write`, in `../DuffOS`, puts a file into that volume all the same. In
  the scenarios of the system files come and go on sticks that way, and a
  program was started from one; **a package was not installed from one yet**,
  and no real stick was tried at all.
* **Onto the disk, from another system.** A computer on which DuffOS was
  installed with FAT32, which is one of the ways of Install DuffOS and not the
  one that it offers, shows its volume to other systems as a drive, so a
  package can be copied onto it while DuffOS is not running from it. That has
  not been tried.
* **From a catalogue.** *Programs and Updates* shows what a catalogue on the
  network offers, installs it with what it needs, and brings it up to date. A
  catalogue is a file with a signature that names the packages and their sums;
  `cargo xtask catalogue` in `../DuffOS` makes one, and the README there says
  how. The scenarios of the system install from one that the build tool serves.
  **There is none for these programs yet**: which address it has, and with
  which key it is signed, is not decided.
* **Over the network by hand.** `curl -o /Home/clock.duff <address>` at the
  Command
  Prompt writes what a server has to a file: another computer on the same
  network that serves a folder, or, since the system can do HTTPS, the page of
  a release here, with the address of its `.duff` file. DuffOS 0.6.0 had no
  HTTPS and cannot do the second. A fetching that was cut off is gone on with
  by the same line and `-C`. The scenarios of the system fetch files this way,
  encrypted and not, and compare them byte for byte, from a server of the build
  tool; **a package was not fetched this way yet, and nothing was ever fetched
  from GitHub**. The Installer checks the sums and the signatures of a package
  wherever it came from.

On a live system (the ISO image) the volume is kept in memory: what is
installed there is gone when the machine is switched off.
