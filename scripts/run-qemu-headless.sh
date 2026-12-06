#!/bin/sh
# Builds everything and boots it in QEMU without a window. The serial log
# goes to build/serial.log. QEMU runs until the system is shut down or this
# script is stopped with Ctrl+C.
# Arguments are passed on to "cargo xtask run --headless".
cd "$(dirname "$0")/.." || exit 1
exec cargo xtask run --headless "$@"
