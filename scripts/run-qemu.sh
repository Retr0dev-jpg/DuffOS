#!/bin/sh
# Builds everything and boots it in a QEMU window. The serial log appears in
# this terminal and is kept in build/serial.log.
# Arguments are passed on to "cargo xtask run", for example: --memory 256
cd "$(dirname "$0")/.." || exit 1
exec cargo xtask run "$@"
