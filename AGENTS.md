# Working on DuffOS

For whoever changes this repository, person or AI agent. Read this page, then only the pages for the part you
work on: [docs/README.md](docs/README.md) has a table that leads from a folder of the code to its pages.

## The two repositories

* **DuffOS** (this one): kernel, boot manager, libraries, SDK, build tool, tests, and all documentation.
* **DuffOS-Apps**: the programs. It lies beside this one, in a folder called `DuffOS Apps`. They belong together
  commit by commit; `scripts/apps-commit.txt` names the commit a version is made with.

## Where things are

| Folder | What it is |
|---|---|
| `kernel/` | The kernel, which is also the UEFI application: hardware and glue |
| `crates/` | Logic without hardware, in libraries that are tested on the build machine |
| `bootmgr/` | What the firmware starts on an installed system: chooses the version |
| `sdk/` | What programs are built with: the other half of the system calls |
| `xtask/` | The build tool, `cargo xtask`, and the runner of the scenarios |
| `rootfs/`, `languages/` | The files of the volume, and the translations |
| `tests/scenarios/` | Scripts that start DuffOS in QEMU and use it. Each begins with a comment that says what it tests |
| `packaging/`, `scripts/` | What a release is packed with, and small helpers |

[The map of the repository](docs/internals/workspace.md) says what is in the parts of the kernel and in each crate.

## Rules

* Rust only, no C. Assembly only where the processor leaves no choice.
* `unsafe` only in small documented modules, and every block has a `// SAFETY:` comment that says why it holds.
* Logic goes into a crate under `crates/`, with unit tests. The kernel has no floating point.
* English everywhere: code, comments, log, documents. A text that a user reads goes through `lang` and gets its
  Italian line in `languages/it/`; `cargo xtask words` says what is missing.
* Icons are drawn, never emoji.
* **Never run `cargo fmt`**: the sources are not formatted with rustfmt.
* A crate from outside only for a good reason, with a pinned version and a licence that fits
  ([dependencies](docs/building/dependencies.md)).
* A scenario is changed only if what it tests was meant to change, never to hide a fault.
* Do not say that something works unless you ran it. Say what you could not run.
* Nothing under `.github/`, no tag and no release without the owner's word.

### Comments

* A comment says why, not what, in whole sentences.
* **Touch a comment only if it has become false, or names a path that is gone. Then change the wrong words and
  nothing else.** Do not put it in other words, shorten it or improve it: whoever wrote it chose those words.
* If a page of the documentation changes by a few words, the comment in the code stays as it is.
* Say in your report which comments you changed, before and after.

### Documentation

* One short page for each subject. Change the page together with the code it is about.
* Each page names its code in a line that begins with `**Code:**`. A test fails if a path in there, a link, or a
  page that a comment names does not exist, and if a folder of the code has no page. `cargo xtask docs` writes
  the table in `docs/README.md` anew.
* A choice that somebody could open again gets a card in [docs/decisions](docs/decisions/README.md): what the
  question was, what was chosen, what follows from it.
* Plans and diaries are not kept: what is done is in the history of Git, what is open is in the
  [roadmap](docs/roadmap.md).

## Checking a change

Never run two `cargo` commands at once in one checkout, and change no sources while scenarios run.

```
cargo test                          # everything that runs on the build machine, and the check of the documents
cargo test -p <crate>               # one crate
cargo clippy --workspace --exclude duffos-kernel --all-targets -- -D warnings
cargo clippy --package duffos-kernel --target x86_64-unknown-uefi -- -D warnings
cargo xtask run                     # start it in QEMU
cargo xtask test <part of a name>   # the scenarios whose name has this in it
cargo xtask test --smp 4 <...>      # the same with four processors: a change of the kernel wants both
```

All scenarios together take hours on one computer: run those of your part, and leave the rest to the CI.
[Testing](docs/testing/README.md) and [Scenarios](docs/testing/scenarios.md) say how they work.

## Several at once

Each works in a worktree and on a branch of their own, with both repositories side by side. Agree on who changes
which files before you begin; commit small steps, with a first line that says what changed for whoever uses it.
