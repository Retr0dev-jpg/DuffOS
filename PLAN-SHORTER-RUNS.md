# Shorter scenario runs: a proposal

Written on 2026-12-11, after 0.6.0 (commit `415695b`). Nothing but this
file was touched: no source, no workflow, no `cargo`. The user asked why
a check of a release takes so long. This file says where the time goes,
what would make it shorter, and the times to expect. What the scenarios
test does not change: every scenario runs as it does now, with the same
steps at the same pace, in the same QEMU.

**The user approved all of it** the same day: "Sì, tutto il piano". What
was built and how it was proven is in `PROGRESS.md`, under "Shorter
scenario runs".

## Where the time goes

All 144 scenarios run one after another, and three times for a release:

| Where | Now |
|-------|-----|
| Here, `cargo xtask test` | about 60 minutes; 57.7 of them inside the machines; the median scenario 17 s |
| GitHub, the CI for `main` | 74 minutes: the Windows job, 3 minutes of setup and 71.5 of scenarios; the Linux job takes 7 beside it |
| GitHub, the release workflow of the tag | 74 minutes more: the same CI again, for the same commit |

Measured on 2026-12-10: the full run here, and the runs 48561381236 and
48576522901 on GitHub.

Most of a scenario is the runner's own pace, not work of the machine:
keys of 75 ms each, the pointer moved in steps, waits. GitHub's runner is
a slower computer, and the median scenario still takes only 7% longer
there than here. The longest are `m7-disk-full` (247 s here, 332 s on
GitHub) and `p5-bin-full` (158 s and 329 s); no way of running them can
be shorter than they are.

## What is proposed

### 1. Here: several machines at once

`cargo xtask test` runs several QEMUs at once, each in a folder of its
own. The number is a quarter of the computer's processors, at most six:
six here (24 processors), one on GitHub's runners (4). `--jobs <n>`
chooses another number; `--jobs 1` is the runner as it is now.

- First, one after another: the programs, and the kernel once for each
  set of features the chosen scenarios ask for (eight sets for all 144),
  each kept as `build/kernels/<features>.efi`. So `cargo` never runs
  twice at once, and nothing is built while machines run.
- Then whichever machine is free takes the next scenario, in the order of
  the names. Each machine has the folder `build/machines/<n>/`, with its
  own disk image, ISO image, firmware variables and serial log. With one
  machine that folder is `build/` itself, as now, so that
  `scripts/check-images.sh written` goes on reading what a scenario left.
- The six scenarios that keep the image of the one before them (`option
  keep-image`, five chains such as `m4-power-loss-1` to `-3`) run right
  after it, on the same machine.
- The connection to QEMU's monitor (QMP) goes to a port the system
  chooses, as the network lab's already does; today it is always 45454.
- Screenshots and serial logs keep their names and places (`build/shots`,
  `build/logs`); no two scenarios share a name. The lines of a scenario,
  the lab's among them, are printed together when it ends, so that they
  do not mix.

Measured here: the same machine, started 1, 4, 6, 8 and 12 times at once,
reached its desktop in 2.5, 2.7, 3.0, 3.0 and 3.6 s. So with six at once
a machine is at most a fifth slower while it computes, and not slower at
all while it waits for the runner.

Expected: **about 12 minutes** for all 144 scenarios here, instead of 60
(with four at once about 16).

### 2. GitHub: the Windows job in six parts

The Windows job becomes six jobs side by side, each on a Windows runner of
its own and each with one QEMU at a time, as now. `cargo xtask test --part
<k>/6` takes every sixth scenario in the order of the names, beginning
with the k-th; the five chains stay whole, and a new scenario lands in a
part by itself. `cargo test` runs in the first part only. Each part keeps
its logs as `test-logs-windows-<k>`. The Linux job does not change.

Expected, with the times of run 48561381236: the longest part has 15.8
minutes of scenarios (its first build included) and 1.3 of setup:
**about 17 minutes** instead of 74. Four parts would give about 22, eight
about 14. The minutes of a public repository cost nothing; the six parts
use about 86 runner-minutes in all instead of 75.

### 3. The release: the scenarios once per commit

A tag is set on a commit whose CI for `main` has passed. The release
workflow looks for that run first: a run of `ci.yml` for a push to
`main`, on the tagged commit, that passed, and whose Windows parts all
used the commit of the programs that `scripts/apps-commit.txt` names
(each part keeps that commit as a small artifact, for 90 days). If there
is one, the scenarios are not run again. The Linux job runs as now: it
builds the release files with the programs named in `apps-commit.txt`,
checks and starts them, and they are published. If there is none (no such
run, it failed, it used other programs, its artifacts are gone), the
release runs everything, as now, and says why.

Expected: **about 10 minutes** instead of 74.

Possible as well, and not proposed: publishing the files that the run for
`main` built, which would save the Linux job too, about 9 minutes; the
published files would then come from another run than the tag's.

### Together

| | Now | Afterwards |
|-|-----|------------|
| Here | 60 min | about 12 min |
| CI for `main` | 74 min | about 17 min |
| Release of a tag | 74 min | about 10 min (17 if `main` has no fitting run) |
| A release in all | about 3.5 hours | about 40 minutes |

## Not proposed

- **WHPX** (hardware virtualization) for the scenarios. Measured: the
  machine reaches its desktop in 2.8 s under WHPX and in 2.5 s under
  emulation, because the scenarios wait for the runner more than for the
  processor. WHPX also needs another CPU model (`qemu64` instead of
  `max`), and on this computer a restart under it never comes back. It
  would change what the scenarios test and gain nothing.
- **A quicker pace** (shorter key presses, fewer waits): it changes what
  the scenarios test.
- **Several QEMUs at once on GitHub's runners**: they have 4 processors,
  and the scenarios were made to pass with one machine there. The parts
  give more for less risk.

## How it is proven

All the code first, then the runs:

1. `cargo test -p xtask`, with new tests (the parts, the chains, the
   folders), and Clippy as the CI runs it.
2. Here: all 144 scenarios six at once, three times, each with all
   passed and its time written down; then the scenarios of the Linux job
   with `--jobs 1`.
3. On GitHub: the changed `ci.yml` on a branch `ci-check`, started by
   hand with all scenarios: the six parts and the Linux job pass, with
   their times. The branch is deleted afterwards.
4. The check of the release (a script, `scripts/scenarios-passed.sh`),
   tried here with `gh`: against the run for `main` of 0.6.0 it has to
   answer "run everything" (that run kept no commit of the programs),
   against the run of `ci-check` it has to find it. The release workflow
   itself runs only for a tag: its first full proof is the next version,
   and if its check finds nothing there, the release does what it does
   today.
5. `README.md`, `TESTING.md`, and a note in `PROGRESS.md`.

What needs the user's word before it is done: the changes under
`.github/` (`ci.yml` and `release.yml`); a commit on the branch
`ci-check`, its push, and deleting the branch afterwards; downloading the
small artifacts of those two runs for step 4. No commit on `main`, no
push of `main`, no tag.
