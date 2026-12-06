#!/bin/sh
# Builds the kernel: target/x86_64-unknown-uefi/release/duffos-kernel.efi
# Arguments are passed on to "cargo xtask build".
cd "$(dirname "$0")/.." || exit 1
exec cargo xtask build "$@"
