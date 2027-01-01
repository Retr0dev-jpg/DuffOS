# Releases

What is released here are single programs. A
[release](https://github.com/Retr0dev-jpg/DuffOS-Apps/releases) is one program in one version, and the file to download
is its package. The release, its tag and the package are called by the id
and the version of the program, as the program says them of itself:
`clock-1.1.0`, `clock-1.1.0.duff`.

There is a release of every program that has a window and is not part of the
system: Clock, in both versions, and Peek. (Curves is newer than those releases
and has none yet.) There is none of the twenty-three programs of the system: they
come with the system, in every image of it, and the Installer refuses a package
whose program has the id of one of them. Hello, Faults, Copies, Threads, Knock and Beep
ask for no window and do not say that they belong into the prompt, so they cannot be packed. The
releases `clock-1.0.0` and `clock-1.1.0` are the clock before it had alarms, a
timer and a stopwatch; `clock-2.0.0` and `clock-2.1.0` are the one of DuffOS
0.6.0. **The Clock of today has the same two numbers and more in it** (Italian,
a notification for an alarm, the dark theme), so it needs new ones before it is
released. And no package that is built today runs on DuffOS 0.6.0, which takes
only programs that are linked to its one address ([How a program is
linked](system-programs.md#how-a-program-is-linked)).

A package from that page has not been installed on a machine yet. The
installations that were tried began with a package that the image carried or
that a server of the build tool had, built on the same machine (see "How a
package reaches a machine" above).

To release a program: set its version in the `Cargo.toml` of its folder
and in the table of the versions above, commit, push, and then tag the
commit and push the tag.

```
git tag clock-1.1.0
git push origin clock-1.1.0
```

`.github/workflows/release.yml` then fetches the system next to the
tagged commit, in the version the workflow names (`SYSTEM`, a tag of the
repository of the system: the programs are built against its SDK), runs
the tests and the lints of the tool, and runs

```
cargo xtask release clock-1.1.0
```

which builds the programs, makes the package of the one that says this id and
this version of itself, and stops if none does. The package is published with
its SHA-256 checksum, and with a few words that the tool writes from the note
of the program: what it is, what it needs, and whether it is signed.

What the workflow makes is not signed: a key belongs neither into this
repository nor into its secrets, but to whoever holds it, at home. To publish a
signed package, run the same command there with `DUFFOS_SIGNING_KEY` set, and
put the package, its checksum and its words on the page in the place of those
of the workflow. The checksum has to be made after signing, because that
changes the file. No package of the releases is signed so far.

The tag that `SYSTEM` names is that of DuffOS 0.7.0: a program can be released
as soon as that version of the system is.

The same workflow can be started by hand with the name of a release (on
GitHub: Actions, "Release of a program", "Run workflow"). It then builds
the package and keeps it with the run, and publishes nothing: a way to
see what a tag would publish.
