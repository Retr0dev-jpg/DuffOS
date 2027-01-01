# Programs in C

**Code:** `DuffOS-Apps/libc/`, `DuffOS-Apps/ports/`, `DuffOS-Apps/xtask/src/port.rs`

A program that somebody has written in C can be made into a program of DuffOS. Its sources are compiled with clang and
linked with the C library in `libc/`, which is written in Rust on the SDK. The port that exists is the language Lua.

## Making a port

**You need clang**, and `curl` to fetch the sources. Nothing else in either repository needs them. In `DuffOS Apps`:

```
cargo xtask port                      # the ports there are, and whether clang is there
cargo xtask port lua                  # fetches, compiles, makes the program and its package
cargo xtask port lua --look           # whether everything is there; fetches nothing
cargo xtask port lua --tests <folder> # fetches the tests of its authors into <folder>
```

`DUFFOS_CLANG` names the clang to use if the right one is not found. The sources are fetched once and held against the
SHA-256 sum in the port. The program and its package are in `target/ports/<id>/`; the package has the licence of the
authors in it.

## A port of your own

Make a folder `ports/<name>/` with a `port.txt`. `ports/lua/port.txt` is the example, and the head of
`DuffOS-Apps/xtask/src/port.rs` explains every line.

| Lines | What they say |
|---|---|
| `id`, `name`, `version` | Must be there, as in [the note of a program](programs.md#the-note) |
| `about`, `prompt`, `window`, `icon`, `asks`, `reaches`, `needs` and others | The rest of the note. Without a window the port wants `prompt = yes`, or there is no package of it |
| `address`, `sha256` | Where the sources come from. Without `address` they lie beside `port.txt` |
| `folder`, `files`, `switches` | What is compiled, and with which switches |
| `licence`, `licence_file`, `licence_begins` | Under which licence, and where its text is |
| `tests_address`, `tests_sha256` | The tests of the authors |

If the program uses a function that the library does not have, the command names all that are missing in one line.

## What the library has, and has not

There are 298 functions in twelve headers (`libc/include/`), all from the C standard but for `popen`, `pclose` and
`isatty`. What is not there is not declared.

* There is no `scanf`, nothing for the network, and no way to start a thread.
* `long double` is `double`.
* The stack has 1 MiB. The only locale is "C".
* No signal comes from outside. Writing into a pipe that nobody reads is the error `EPIPE`.
* An open file can be neither removed nor renamed.
* A command that was started with `popen` ends with its program if that is ended from outside.
* Nothing runs before `main`: a program with constructor functions is refused when it is made.

`system` and `popen` need the permission `programs`, and the files of the user need `files`, as for
[every program](permissions.md).
