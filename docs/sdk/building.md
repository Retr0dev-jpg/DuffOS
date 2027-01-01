# Building

Once, the Rust target for code without an operating system underneath, and the
one for programs that calculate with floating-point numbers:

```
rustup target add x86_64-unknown-none x86_64-unknown-linux-musl
```

Then, in this folder:

```
cargo xtask build
```

builds every program listed in `programs.txt` and says where the files are
(`target/x86_64-unknown-none/release/<package>`, or in the folder of the other
target), and makes the packages of the programs that go on the volume as one
(`target/packages/`). A plain `cargo build` does not build the programs: they
are built for DuffOS, not for this machine. `cargo test` runs the tests of what
does run here.

To try a program, build an image of the system: in `../DuffOS`,

```
cargo xtask run
```

builds the kernel and the programs, puts each program where `programs.txt`
says, and starts the system in QEMU. At the Command Prompt a program is
started by the path of its file:

```
/> /samples/hello.app /samples/hello.txt
/> cd samples
/samples> hello.app numbers.txt > /tmp/said.txt
/samples> faults.app
```

Ctrl+C ends a program that runs at the prompt; the Task Manager lists every
program and ends the one that is marked.

# A new program

```
cargo xtask new stopwatch
```

makes the folder `stopwatch` with a `Cargo.toml` and a `src/main.rs` that
opens a window and says hello in it, adds the package to the workspace
and a line to `programs.txt`:

```
stopwatch /samples/stopwatch.duff
```

With that line the next image of the system carries the package of the
program in `/samples`, where a double click in the File Explorer installs
it. The name is the id of the program: small letters, digits and `-`,
beginning with a letter.
