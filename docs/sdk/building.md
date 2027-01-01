# Building and trying a program

**Code:** `DuffOS-Apps/xtask/`, `DuffOS-Apps/programs.txt`, `DuffOS-Apps/.cargo/config.toml`, `xtask/src/programs.rs`

Programs are built in the repository `DuffOS-Apps`, and tried in an image that is built in `DuffOS`. Both lie in one
folder, under the names `DuffOS Apps` and `DuffOS` ([how to fetch them](README.md#start-your-own)).

## Once

```
rustup target add x86_64-unknown-none x86_64-unknown-linux-musl
```

The first target is for code without an operating system underneath. The second is for programs that calculate with
floating-point numbers; nothing of Linux gets into them.

## Commands

In `DuffOS Apps`:

| Command | What it does |
|---|---|
| `cargo xtask new <name>` | Starts a program from the template: the folder, its name in the workspace, a line in `programs.txt` |
| `cargo xtask build` | Builds every program in `programs.txt`, and the packages among them |
| `cargo xtask pack <package> [<file>]` | Builds one program and makes its [package](packages.md) |
| `cargo xtask words` | Says which texts have no translation |
| `cargo test` | The tests of what runs on the build machine |
| `cargo xtask help` | All commands |

Programs are written to `target/x86_64-unknown-none/release/<package>`, those with floating-point numbers to
`target/x86_64-unknown-linux-musl/release/<package>`, packages to `target/packages/`. A plain `cargo build` does not
build the programs: they are made for DuffOS, not for your machine.

## The list of programs

`programs.txt` has one line for each program: the name of its crate and its place on the volume.

```
hello         /samples/hello.app
curves  float /samples/curves.app
stopwatch     /samples/stopwatch.duff
```

* `float` in the middle means the second target. The crate then wants the feature `float` of the SDK too.
* A path that ends with `.duff` stands for a package: the program and what lies in its folder `files/`.
* The name you give to `cargo xtask new` is the id of the program: small letters, digits and `-`, beginning with a
  letter.
* A program you add to the repository also needs a row in the table of its `README.md`; `cargo test` holds the two
  against each other.

## Trying it

In `DuffOS`, `cargo xtask run` builds the kernel and the programs, puts each program where the list says, and starts
the system in [QEMU](../building/qemu.md). Start a program at the Command Prompt by the path of its file:

```
/> /samples/hello.app /samples/hello.txt
/> cd samples
/samples> hello.app numbers.txt > /tmp/said.txt
```

Ctrl+C ends a program that runs at the prompt. The Task Manager lists every program and can end the one you mark.
