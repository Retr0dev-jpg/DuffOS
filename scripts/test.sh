#!/bin/sh
# Runs the tests: first those of the build machine, then the scenarios that
# boot the system in QEMU. Arguments are passed on to "cargo xtask test", so
# "scripts/test.sh m6" runs only the scenarios whose name contains "m6".
cd "$(dirname "$0")/.." || exit 1
cargo test || exit 1
exec cargo xtask test "$@"
