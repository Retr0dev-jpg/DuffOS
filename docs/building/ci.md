# What the CI does

Every image holds the programs, and they are in a repository of their
own. Every job fetches it first, into the folder next to this one
(`scripts/fetch-apps.sh`): a branch is built with the branch of the same
name there, or with `main` where the programs have none; a tag is built
with the commit of the programs that `scripts/apps-commit.txt` names, and
not at all if the programs have no such commit, so that a release is not
made of whatever the programs happen to be that day. The programs carry
no tags of the system: what is released there are single programs, each
with a version of its own.

`.github/workflows/ci.yml` runs on every push to `main`, on every pull
request, and when somebody starts it by hand. It has three kinds of jobs:

| Started by | Linux | Scenarios on Linux | Scenarios on Windows |
|---|---|---|---|
| a push to `main` | yes | yes | |
| a pull request | yes | yes | |
| hand (GitHub: Actions, "CI", "Run workflow") | yes | yes; all of them, or those that parts of names choose | if one ticks the box |
| a tag, by way of the release | yes | unless they have passed already (see below) | |

* **Linux**, one job (Ubuntu 24.04). Builds the programs and the kernel. Runs
  Clippy with warnings counting as errors: over everything in this
  repository, the kernel without its test features, with four and with all of them, the SDK as programs use it, without
  windows, with them, and with what fetches from the web, and over the programs and
  their tool. Runs `cargo test` here and in the folder of the programs.
  Boots the disk image and the ISO image in the QEMU of the distribution
  (four of the scenarios). Runs four more scenarios that write to the
  disk, and has the volume checked each time DuffOS has shut down by a
  program that shares nothing with its driver (`duff-read`; for a volume with
  FAT32 it is `fsck.vfat` and Linux). Builds the release files and has the
  same programs check the images (`scripts/check-images.sh`): a root file system has to
  hold what is in `rootfs/`, every program where the list of the
  programs puts it, byte for byte as it was built, and the seven
  shortcuts of a new desktop with the folder of the Recycle Bin, and
  nothing else. Starts the QEMU
  package with its own `run.sh` and the ISO image as the CD of a machine
  with 192 MiB of memory, packs everything and keeps it with the run.
* **Scenarios on Linux**, sixteen jobs side by side. Eight run all scenarios
  of `cargo xtask test` with one processor in each machine, and eight run them
  with four, in the QEMU of the distribution. Each job takes every eighth
  scenario in the order of their names, four machines at a time where they have
  one processor and two where they have four, and waits four times as long as
  usual (`--patience 4`). Each job keeps the commit of the programs it ran with, which the
  release workflow reads.
* **Scenarios on Windows**, twelve jobs side by side, and only if somebody asks for them. Between them they run all
  scenarios in QEMU 11.1 for Windows, the build the first ones were written
  against; some of them depend on its firmware, on how much
  memory it keeps for itself for example. Each job takes every twelfth
  scenario in the order of their names (`cargo xtask test --part 2/12`),
  one machine at a time; the first also runs `cargo test`, here and in
  the folder of the programs. The installer of QEMU is checked against a
  fixed SHA-256 before it is run. A scenario that asks for the Windows
  hypervisor is skipped where QEMU cannot use it, and the output says
  why.

All of them keep the serial logs and the screenshots of their scenarios with
the run. The Rust version is fixed in the workflow, to the one all of this
was last run with, so that a new release of Rust cannot fail a build that
nobody changed.

The jobs with the scenarios on Linux are there since 26 December 2026, and take about an hour with
the thousand scenarios of today: 26 to 45 minutes for a job with one processor and 45 to 65 for one with four.
What each run found is in [TESTING.md](../testing/README.md). The jobs on Windows have run last on 11
December 2026, with the 144 scenarios of version 0.6.0, in 10 to 17 minutes each.
Today there are seven times as many, and nobody has tried whether twelve jobs are enough for them.


## 4. The CI

Every image holds the programs, which are in a repository of their own
(`Retr0dev-jpg/DuffOS-Apps`). Every job fetches it first, into the folder next
to this one (`scripts/fetch-apps.sh`): a branch is built with the branch of
the same name there or with `main`, a tag with the commit of the programs
that `scripts/apps-commit.txt` names, and it fails if they have no such
commit. Rust is installed with three targets, `x86_64-unknown-uefi` for the
kernel, `x86_64-unknown-none` for the programs, and
`x86_64-unknown-linux-musl` for those with floating-point numbers. (Some calls
of Clippy are not in the workflow yet, and whoever changes what they are for makes
them by hand: for the newer test features of the kernel, for the boot manager, the
application that stands for another system and the programs with floating-point
numbers, each for the target it is built for, and for the SDK with `signatures`,
`catalogue` and `permissions`.)

The first runs with the programs were on 7 December 2026: one on a
branch made for trying the workflow, in both repositories, with seven
scenarios on Windows, and the one for `main` (commit `bd41ed7`), with
all 104 scenarios on Windows in 36 minutes and the Linux job in 6. Both
jobs passed in both runs. Version 0.4.0 was released on 8 December 2026
from commit `5083df4`: the run for `main` and the run of the release
workflow for the tag each passed in both jobs, with all 104 scenarios on
Windows (39 and 44 minutes) and the Linux job in 8. For the tag, both
jobs fetched the commit of the programs that `scripts/apps-commit.txt`
names. Version 0.5.0 was tagged on 10 December 2026 on commit `bb14bd3`,
with the programs at `ff0021b`: the run for `main` passed in both jobs,
with all 126 scenarios on Windows in 65 minutes and the Linux job in 7,
and so did the run of the release workflow for the tag (51 minutes and
8). Version 0.6.0 was tagged on 10 December 2026 on commit `415695b`,
with the programs at `6d55d7d`: the run for `main` passed in both jobs,
with all 144 scenarios on Windows in 74 minutes and the Linux job in 7,
the network among them for the first time on GitHub's machines.
So did the run of the release workflow for the tag (74 minutes and 9).

`.github/workflows/ci.yml` has three kinds of jobs. A push to `main` starts the
first and the third, a pull request all of them. By hand (Actions, "CI", "Run
workflow") one starts the first and the second, for all scenarios or for those that
parts of names choose, and the third if one ticks the box:

| Job | What it runs |
|-----|--------------|
| Linux (Ubuntu 24.04, QEMU and OVMF of the distribution) | the build of the programs and of the kernel; Clippy over all crates, the kernel with and without its test features, the SDK for the programs' target without `gui`, with it, and with `gui` and `web`, the programs and their tool, warnings as errors; `cargo test` here and in the folder of the programs; the scenarios `m4-reboot`, `m6-shutdown`, `m8-iso-boot` and `m8-iso-usb-stick`; `scripts/check-images.sh written` after `m4-shell`, after `m7-disk-full`, and after `m4-power-loss-1` and `-2`; `cargo xtask dist`; `scripts/check-images.sh`; the `run.sh` of the QEMU package, and the ISO image of the release as the CD of a machine with 128 MiB of memory, each until the desktop is reported on the serial port |
| Scenarios on Linux (the same QEMU 8.2.2, without an accelerator), sixteen jobs side by side | all scenarios twice: eight jobs with one processor in each machine, four machines at a time, and eight with four, two at a time; each job every eighth scenario (`cargo xtask test --smp <1 or 4> --jobs <4 or 2> --patience 4 --part <k>/8`) |
| Windows (QEMU 11.1), six jobs side by side | all scenarios between them, each job every sixth in the order of their names (`cargo xtask test --jobs 1 --part <k>/6`), one machine at a time; the first job also `cargo test` here and in the folder of the programs |

The serial logs and screenshots of the scenarios are kept with each run, as
`test-logs-linux`, `test-logs-<processors>-<part>` (for seven days) and
`test-logs-windows-1` to `-6`. Each Windows job also
keeps the commit of the programs it ran with, as `programs-windows-<k>`,
for 90 days.

**The scenarios on Linux** have run in the CI three times, on 26 and 27 December
2026, each time started by hand. The first run was on the second part of wave 5 (commit
`5fa0ceb`) with its 651 scenarios. It took 35 minutes from the start to the end: 17 to 24 minutes for a job with one
processor, 26 to 35 for one with four. Of 1,298 runs 1,280 passed (`m4-whpx` and
`m7-x2apic` were skipped, with one processor and with four). These 18 failed:

| Scenario | Why, and what became of it |
|---|---|
| `m7-memory-51m`, `-52m`, `-53m`, `-73m`, each twice | they depended on the firmware of QEMU and on the size of the kernel. They are `m7-memory-no-heap`, `-no-task`, `-no-desktop` and `-one-program` now, and depend on neither |
| `a9-archive-make`, twice | a fault: the `unzip` of Ubuntu spoilt the accents in the names of an archive that DuffOS had made. Corrected; the job **Linux** ended at the same fault, in a test of `duffos-archive` |
| `k-float-old`, twice, `e-ec-nothing`, `n-random-seed` | too little chance on a fast computer whose processor has no generator of random numbers. The first two, which are about something else, have a processor with one now |
| `e-power-presses`, `k-levels`, `a9-archive` | too strict for a fast computer. Corrected |
| `b-usb-lab-keyboard` | QEMU 8.2.2 ended by itself, as it does now and then with several processors |

The second run was on wave 6 (commit `1328b14`, the programs at `f39852b`) with its
763 scenarios, and took 42 minutes: 18 to 29 for a job with one processor, 32 to 42
for one with four. The job **Linux** passed as a whole, in 34 minutes, for the first
time with anything of phase 7: 3,965 tests of the build machine in both
repositories, the eight scenarios, the check of the images that Linux itself mounts,
the files of a release and their start. Of 1,526 runs 1,512 passed, 4 were skipped,
and 10 failed:

| Scenario | Why |
|---|---|
| `m7-memory-51m`, `-52m`, `-53m`, `-64m`, each twice | they stood at amounts of memory that were measured with another firmware, and are the same four that have other names now, `m7-memory-no-program` for the last |
| `n-random-seed`, `e-events-cpu`, with one processor | too little chance on a fast computer without a generator; corrected with wave 8 |

What had failed in the first run and was corrected passed.

The third run was on wave 7 (commit `7df95f9`, the programs at `6e01861`) with its
811 scenarios, and took 78 minutes, an hour of which one job waited for a line that
did not come: with `--patience 4` a wait of 900 seconds is one of 3,600. The other
jobs took 23 to 30 minutes with one processor and 32 to 49 with four. The job
**Linux** passed as a whole, in 36 minutes, with 4,077 tests of the build machine. Of
1,622 runs 1,593 passed, 4 were skipped, and 25 failed:

| Scenario | Why, and what became of it |
|---|---|
| `m7-memory-51m`, `-52m`, `-53m`, `-64m`, each twice; `n-random-seed` and `e-events-cpu` with one processor | as in the second run |
| `k-swap-too-large`, with one processor | **a fault of DuffOS**: while two programs exchanged their pages with the disk and a large file was opened, the memory keeper ended one of them, although there was room on the disk. It passed with four processors, and in both runs before. Corrected with the eleventh wave (10.35) |
| `s2-vol-4k`, `-explorer`, `-full`, `-stick`, each twice | they counted the texts in `/docs`, which are two more since the seventh wave. They compare with what is there now |
| `p5-bin-full`, twice | the files with which it fills the disk had no room any more, because the system has grown. They are smaller now |
| `s2-fat-update-2`, twice | it looked for a value in the registry that an update does not bring any more |
| `a9-backup-closed` with one processor, `s5-admin-install-2` with four | two programs write a line each, and the scenario asked for one order. Corrected |

The last four rows were corrected after the run and have passed since where the waves are
put together, with one processor and with four; the runs before it on that computer had
been of the new scenarios and of those that the wave could have touched, and these had
been overlooked.

The fourth run was on wave 8 (commit `97abfe0`, the programs at `93ba826`) with its
876 scenarios, and took 55 minutes: the jobs 25 to 36 with one processor, one of them
55, and 37 to 50 with four. The job **Linux** passed as a whole, with 4,311 tests of the
build machine. Of 1,752 runs 1,740 passed, 4 were skipped, and 8 failed, all of them for
faults of the scenarios:

| Scenario | Why, and what became of it |
|---|---|
| `s2-disks`, twice | it looked for the sentence from before there were encrypted disks: whoever opens a locked one is asked for its password now, or told that its key area is damaged |
| `i5-catalogue-many-it`, twice | it had the number that the sample program Peek had before |
| `b-touchpad-scroll`, twice | the click was a pixel beside the place that was written down. It is in the same window, which is what counts |
| `p4-install` with one processor | two programs write a line each, and the scenario asked for one order |
| `d8-swap-it` with one processor | the place of the disk that cannot be read held a page of a program that never wanted it back, so nothing happened. The place is one now where only the test has pages, also in `k-swap-read-error` |

They were corrected and have passed since on the computer the waves are put together on,
with one processor and with four. What was corrected after the third run passed:
`n-random-seed` and `e-events-cpu` on such a fast computer, and the scenarios of too
little memory. `k-swap-too-large` passed as well; the fault it had found was corrected with the
eleventh wave.

Wave 9 ran three times, on 27 December. The first run stopped in the build: Cargo
writes in colours there, and what reads the licences took them for one. The second (commit
`8d68894`, 904 scenarios) had 10 failures in 1,808 runs, the third (`21857a6`, 905 scenarios,
53 minutes, 4,399 tests of the build machine) one in 1,810 and 4 that were skipped:

| Scenario | Why, and what became of it |
|---|---|
| `s2-encrypted-sign-out-2`, `-4`, `a9-backup-sign-out` with four processors, `s5-admin-computer`, twice | the checker of the order of the locks, which only test kernels have, had room for 128 names, and 150 is what there is. It has room for 256, and a test counts them |
| `s5-admin`, `n-net-web`, with four processors | **a fault of DuffOS**: it changed the timer from "once" to "again and again" while next to nothing was left on it, and QEMU let it come every hundred nanoseconds from then on, and did nothing else. Corrected (10.36). It is rare: it was there in the third run as well, and did not show |
| `m8-iso-boot`, twice | it wrote more than the volume of the live system has room for now. It writes less |
| `k-memory-menu` with one processor | it closed a window that was not there yet |
| `i3-printer-usb-bad` with four processors, in the third run | two programs write a line each, and the scenario asked for one order |

The job **Linux** of the third run passed its tests and stopped at `scripts/check-images.sh`, which
did not know the file with the licences yet. All of this was corrected afterwards, and a
fourth run (`0cf2e15`) had the 337 scenarios around it, all of which passed with one and with four
processors, and the job **Linux** to its end.

Wave 10 ran on the same day (`eab3ef9`, the programs at `44bbe28`), with its 927 scenarios and 4,549
tests of the build machine, in 53 minutes. The job **Linux** passed as a whole. Of 1,854 runs 1,845
passed, 8 were skipped, the two scenarios with Lua among them, and one failed: `i1-panic-6` with four
processors. It wanted DuffFS to complete a change from its journal after a panic in the middle of a write, and
this time the change was not that far yet, so there was nothing to complete. The volume was in order.
A second run (`e9f78ab`) had what was corrected after that and the scenarios around it. One of them failed, with one
processor: `s1-card-same-name` wanted the second card to have the number of the first one, which a
program still held on to. Both scenarios were corrected and pass.

The first part of wave 11 ran on 28 December (`4e6ff5b`, the programs at `a2c87e0`): 944 scenarios and 4,574 tests of the
build machine, in 47 minutes. The job **Linux** passed as a whole. Of 1,888 runs 1,879 passed, 8 were skipped,
and one failed: `n-random-none` with one processor. It has a computer on which nothing is uncertain, and
expects that there never are random numbers; but it typed four long lines, and the moments of the keys come
from outside. They were enough this time. It types one line now. That such a computer does not find enough by itself
was tried again, with nobody at the keyboard for four minutes: it had not found enough at the end of them.

The firewall ran on 29 December (`69bde63`, the programs at `72de8c6`): 971 scenarios and 4,672 tests of the build machine, in
80 minutes, of which 30 went by waiting for one that had failed. Of 1,942 runs 1,930 passed, 8 were skipped, and four failed, of three scenarios:

* `m8-iso-boot`, with one processor and with four, and in the job **Linux** as well: **a fault of DuffOS.** What the system and its
  programs have grown by had taken the room on the disk of the live system, of which 2.6 MiB were left. A larger one cost a computer with 128 MiB
  its File Explorer. So what is empty on that disk takes no memory any more, and it has 10 MiB free.
* `k-swap-write-error`, with one processor: **a fault of DuffOS.** When the place on the disk for memory could not be written, a small program
  had to go for a large one, most of which was there already, and the large one had to go all the same a moment later.
* `b-touchpad-settings`, with four processors: the scenario tapped the pad less than 400 ms after the last key, and that is ignored on purpose.

All three were corrected and passed here, with one processor and with four. A second run (`4370c41`) had them and
all that start from the live medium or are about memory: 113 scenarios, with one processor and with four, and all passed, as the job **Linux** did.

The first part of IPv6 ran on 29 December too (`6e08c6d`, the programs at `7bfb3c0`): 978 scenarios and 4,706 tests of the build
machine, in 55 minutes. 974 scenarios passed with one processor and 974 with four, 4 were left out each time, and
none failed.

The second part, IPv6 for programs, and the size of the screen ran on the same day (`82977d6`, the programs at `6ccdf04`): 988
scenarios and 4,741 tests of the build machine, in 58 minutes. 984 scenarios passed with one processor and 984 with four, 4 were
left out each time, and none failed.

The first part of the corrections ran on 30 December (`e55adee`, the programs at `1ba217d`): 1014 scenarios and 4,801 tests of the
build machine, in 61 minutes. With one processor 1010 passed and none failed; with four 1008, and two failed that asked for too much of a
fast computer and of one with 128 MiB (`p5-desktop-stopped`, `m8-iso-memory-full`; corrected). 4 were left out each time.

The second part ran on the same day (`a77aac2`, the programs at `7f70ff9`): 1030 scenarios and 4,823 tests of the build machine, in 64
minutes. With one processor 1021 passed and five failed, with four 1022 and four, all for the same two reasons: the volume of the system has
no room any more for the image of a stick of 40 MB (`a9-disks-image`, `-dying`, `-ended`, `-pulled`), and a disk that was to be slow was told so
too late (`s2-start-waits-fat32`). Corrected. 4 were left out each time.

The third part ran on the same day (`5bc7c00`, the programs at `6c40b23`): 1044 scenarios and 4,924 tests of the build machine (from
this run on those of the SDK with its windows are among them), in 64 minutes. With one processor and with four 1039 passed, one failed, and 4 were left out:

* `m8-iso-memory-full`, with four: **DuffOS had grown.** Started from the CD with 128 MiB and four processors, the icons of the desktop
  found no room any more. So 192 MiB are asked for since, and the scenario has one processor.
* `d8-swap-it`, with one: the place on the disk that cannot be read held memory of the Task Manager, and not of the program of the test. The Task
  Manager is closed before now.

Then the first run for `main` with all of phase 7, version 0.7.0 (`0336329`, the programs at `ff11bcf`), in 65 minutes: 1040 scenarios passed with one processor
and 1040 with four, 4 were left out each time, none failed, and all of the 4,924 tests passed.
The same with the key of DuffOS and its licences in it (`8d7d294`, the programs at `7a8acdf`, 31 December), in 67 minutes, with 4,928 tests.

**The jobs on Windows** have run last on 11 December 2026, with the 144 scenarios of
version 0.6.0: 23 to 27 for each job, in 10 to 17 minutes. Since 0.7.0 they are twelve, each is
stopped after two hours, and they run only if somebody starts them by hand and asks for them. With the scenarios
of today they were never tried: some will fail for reasons of their own.

The release workflow (`release.yml`, for a tag) runs this CI too, with
one difference: when the CI of a push to `main` has passed for the tagged
commit, and each of its jobs with scenarios on Linux ran with the programs that
`scripts/apps-commit.txt` names, the scenarios are not run again.
`scripts/scenarios-passed.sh` looks for that run and says in the log what
it found; without such a run the release runs them. The Linux job,
which builds, checks and starts the files that are published, always runs.
