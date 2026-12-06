#!/bin/sh
# Builds the kernel and the bootable disk image: build/duffos.img
# Arguments are passed on to "cargo xtask image".
cd "$(dirname "$0")/.." || exit 1
exec cargo xtask image "$@"
