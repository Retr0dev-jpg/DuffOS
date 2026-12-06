#!/bin/sh
# Builds the kernel and the bootable ISO image: build/duffos.iso
# Arguments are passed on to "cargo xtask iso".
cd "$(dirname "$0")/.." || exit 1
exec cargo xtask iso "$@"
