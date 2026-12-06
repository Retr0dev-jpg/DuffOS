#!/bin/sh
# Builds everything and collects the files of a release in build/dist: the
# ISO image, a folder for VMware and a folder for QEMU.
# Arguments are passed on to "cargo xtask dist".
cd "$(dirname "$0")/.." || exit 1
exec cargo xtask dist "$@"
