# What the CI does

**Code:** `.github/workflows/`, `scripts/fetch-apps.sh`, `scripts/scenarios-passed.sh`, `scripts/apps-commit.txt`, `scripts/check-images.sh`

GitHub builds DuffOS, tests it and starts it in QEMU. `ci.yml` does the work; `release.yml` runs it for a tag and
publishes what it built (see [Releases](releases.md)).

## When it runs

| Started by | Linux | Scenarios on Linux | Scenarios on Windows |
|---|---|---|---|
| a push to `main`, a pull request | yes | all | no |
| hand | yes | all, or those you choose | if you ask for them |
| a tag, through `release.yml` | yes | unless they have passed already | no |

A new run stops one that is still going for the same branch.

To start it by hand: Actions, "CI", "Run workflow". Write parts of the names of scenarios, separated by spaces, to run
only those, and tick the box for Windows. It takes about an hour with all scenarios.

## Which programs it builds with

Every image holds the programs, so each job first fetches `DuffOS-Apps` into the folder beside this one
(`scripts/fetch-apps.sh`):

* **A branch** is built with the branch of the same name there, or with `main` if there is none. For a pull request the
  name is that of the branch it comes from.
* **A tag** is built with the commit that `scripts/apps-commit.txt` names. If the programs have no such commit, the job
  fails.

So push the branch of the programs first, and then the one of the system.

## The job for Linux

One job on Ubuntu 24.04, with the QEMU and the OVMF of the distribution, stopped after 60 minutes:

1. Build the programs, the kernel and the boot manager.
2. Clippy, with warnings as errors: all crates; the kernel without features, with four of them and with all; the boot
   manager; the SDK alone and with `gui`, `gui,web` and `signatures`; the programs and their tool.
3. `cargo test` in both repositories, and for the SDK with `gui`.
4. The scenarios `m4-reboot`, `m6-shutdown`, `m8-iso-boot` and `m8-iso-usb-stick`.
5. Scenarios that write to the disk (`m4-shell`, `m7-disk-full`, `m4-power-loss-1` and `-2`), and after each group
   `scripts/check-images.sh written`.
6. `cargo xtask dist`, and `scripts/check-images.sh` for the images
   ([what it checks](../testing/image-checks.md)).
7. Start the QEMU package with its own `run.sh`, and the ISO image as the CD of a machine with 192 MiB of memory. Both
   have to write `Started desktop` to the log. The log of the ISO image must have no line with `[FAILED]` or `[ WARN ]`.
8. Pack the files of a release and keep them.

Clippy does not look at the SDK with `catalogue`, `permissions` or `disk-lock` by themselves. If you change what these
are for, run it yourself:

```
cargo clippy --package duffos-sdk --target x86_64-unknown-none --features catalogue,permissions,disk-lock -- -D warnings
```

## The scenarios on Linux

Sixteen jobs side by side, each stopped after 90 minutes. Eight run the scenarios with one processor in each machine,
and eight run them again with four. Part 3 with four processors, for example, is:

```
cargo xtask test --smp 4 --jobs 2 --patience 4 --part 3/8
```

`--part 3/8` takes every eighth scenario in the order of their names, beginning with the third. `--jobs` is how many
machines run at once: four where each has one processor, two where each has four. `--patience 4` waits four times as long
as the scenarios say, so one that waits for a line that never comes can hold its job up for a long time.

A part goes on after a scenario has failed, and the other parts run to their end.

## The scenarios on Windows

Twelve jobs side by side, each stopped after two hours, with QEMU 11.1 for Windows. They run one machine at a time; the
first job also runs `cargo test` in both repositories. The installer of QEMU is checked against a fixed SHA-256 sum.

**They have not run since version 0.6.0.** There are about seven times as many scenarios now. Nobody has tried whether
twelve jobs are enough, and some scenarios will probably fail for reasons of Windows.

## What a run keeps

| Name | What is in it | Days |
|---|---|---|
| `release-files` | the files of a release | 14 |
| `test-logs-linux` | logs and screenshots of the job for Linux | 14 |
| `test-logs-<processors>-<part>` | the same of a part of the scenarios on Linux | 7 |
| `test-logs-windows-<part>` | the same on Windows | 14 |
| `programs-<processors>-<part>` | the commit of the programs that the part ran with | 90 |

When a scenario fails, fetch the logs of its part and read [When one fails](../testing/scenarios.md#when-one-fails).

## Scenarios that have passed already

For a tag, `release.yml` does not run the scenarios again if they have passed for the same commit.
`scripts/scenarios-passed.sh` looks for a run that

* was started by a push to `main`, for the tagged commit, and passed as a whole;
* ran every part with the programs that `scripts/apps-commit.txt` names.

It says in the log what it found. Without such a run the release runs the scenarios itself. A run that you started by
hand does not count. The job for Linux always runs, because it builds the files that are published.

## When you change a workflow

* The version of Rust is fixed in `ci.yml` (`RUSTUP_TOOLCHAIN`), so that a new release of Rust cannot fail a build that
  nobody changed. `DuffOS-Apps` has the same line in its own workflow: change both.
* Only actions of GitHub itself are used.
* The CI has no key of DuffOS, and must never get one: see [Keys](keys.md).
