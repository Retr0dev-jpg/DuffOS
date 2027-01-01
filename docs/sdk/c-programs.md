# Programs in C

A program that somebody has written in C can be made into one of DuffOS:

```
cargo xtask port                      # the ports there are, and whether clang is there
cargo xtask port lua                  # makes lua-5.4.7.duff
cargo xtask port lua --tests <folder> # fetches the tests of its authors
```

It fetches the sources from their authors, once, holds them against the sum in `ports/<name>/port.txt`,
compiles them with clang and links them with the library in `libc/`. **It needs clang**, and `curl` for
the sources; everything else here needs neither. `cargo xtask help` says what can stand in a `port.txt`.
The package has the licence of the authors in it, and `licences.txt` for what is in the library.

**What there is**: 298 functions in twelve headers, all of them from the C standard but for `popen`, `pclose`
and `isatty`. Dates know summer time. What is not there is not
declared, and `cargo xtask port` names all that a program misses in one line.

**What is not like elsewhere** stands at the head of `libc/src/lib.rs`. In short: `long double` is `double`; there is one
thread, one locale and a stack of 1 MiB; no signal comes from outside, and writing into a pipe that nobody
reads is the error `EPIPE`; a file that is open can be neither removed nor renamed; a command that was
started with `popen` is ended with its program if that is ended from outside. There is no `scanf`, and nothing for
the network. `system` and `popen` need the permission `programs`, and files outside the folder of the
program `files`, as for every program (`asks` in `port.txt`).
