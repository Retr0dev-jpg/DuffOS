# Decisions: testing

**Code:** `tests/scenarios/`, `xtask/src/scenarios.rs`, `xtask/src/script/`, `xtask/src/lab.rs`, `xtask/src/sound.rs`, `xtask/tests/`

Why DuffOS is tested the way it is. How you run and write tests is in [Testing](../testing/README.md) and
[Scenarios](../testing/scenarios.md).

## The surroundings

### The network of the tests is part of the tests

**Question:** What does a scenario talk to that needs a network?

**Choice:** To the build tool, not to the internet. QEMU hands every frame to a thread of the runner, which plays a machine at
10.77.0.1 with DHCP, names, time and a web server. QEMU's own network cannot be told to stay silent or to shorten a lease.

**What follows:** The scenarios run without the internet and can switch each service off or change it. That DuffOS gets on with a
real router is not shown by them.

### Sound is looked for, not compared

**Question:** How does a test know that the right thing was heard?

**Choice:** The runner takes the file in which QEMU has written what was played. It asks whether a tone is in it, for how long, and
whether anything else is.

**What follows:** No recording has to be kept or made anew. Tests need sounds with clear tones, such as those of `beep.app`.

## Writing scenarios

### A scenario waits for what happens, not for a time

**Question:** When is a picture taken, or the next key pressed?

**Choice:** When the log says what was waited for, or when QEMU says that every processor rests (`wait-idle`).

**What follows:** Scenarios pass on a busy computer, and with one processor as with four. `sleep` is only for something that must
not come.

### A scenario does not name numbers it is not about

**Question:** Should the free space and the size of files stand in a scenario?

**Choice:** No, they change with every program that grows. `{n}` stands for any number, and a number that is compared gets a name.

**What follows:** A change of a program breaks only the scenarios that are about it.

## What no scenario can show

### Mistakes that stay invisible get a test of their own

**Question:** How are faults found that almost never do harm, such as a page that a processor was not told to forget?

**Choice:** By looking for them on purpose: the boot maps addresses twice and checks, `faults.app` does the same for the memory of a
program, and `xtask/tests/barriers.rs` reads the source for assembly that lets the compiler move memory accesses across it.

**What follows:** That all scenarios pass proves nothing about such a fault. Whoever finds another kind adds a test that provokes
it.

### DuffFS has a second reader, written from the document

**Question:** Who checks a file system whose driver and tests have the same author?

**Choice:** A reader that shares nothing with the driver and was written by somebody who saw only [the
description](../DUFFFS.md). It lies in `crates/fs/tests/duff_reader/`.

**What follows:** A change of the format is made in the document, the driver and the reader. If the two read something else, either
one of them or the document is wrong.
