#!/bin/sh
# Starts DuffOS in QEMU on Linux and macOS. Further arguments are passed on
# to QEMU, for example:  ./run.sh -m 256M
#
# QEMU is looked for in the QEMU environment variable and on the PATH. The
# UEFI firmware (OVMF) is taken from the OVMF_CODE and OVMF_VARS environment
# variables, or from the places where QEMU and the usual packages put it.

# QEMU runs in this folder, so that the files here need no path.
cd "$(dirname "$0")" || exit 1

qemu=${QEMU:-qemu-system-x86_64}
if ! command -v "$qemu" >/dev/null 2>&1; then
    echo "QEMU not found: install it, add it to PATH, or set the QEMU environment variable." >&2
    exit 1
fi

code=${OVMF_CODE:-}
vars=${OVMF_VARS:-}
if [ -z "$code" ] || [ -z "$vars" ]; then
    code=
    share=$(dirname "$(command -v "$qemu")")/../share/qemu
    for pair in \
        "$share/edk2-x86_64-code.fd:$share/edk2-i386-vars.fd" \
        "/usr/share/qemu/edk2-x86_64-code.fd:/usr/share/qemu/edk2-i386-vars.fd" \
        "/usr/share/OVMF/OVMF_CODE_4M.fd:/usr/share/OVMF/OVMF_VARS_4M.fd" \
        "/usr/share/OVMF/OVMF_CODE.fd:/usr/share/OVMF/OVMF_VARS.fd" \
        "/usr/share/edk2/x64/OVMF_CODE.4m.fd:/usr/share/edk2/x64/OVMF_VARS.4m.fd" \
        "/usr/share/edk2/ovmf/OVMF_CODE.fd:/usr/share/edk2/ovmf/OVMF_VARS.fd" \
        "/opt/homebrew/share/qemu/edk2-x86_64-code.fd:/opt/homebrew/share/qemu/edk2-i386-vars.fd"
    do
        if [ -f "${pair%%:*}" ] && [ -f "${pair#*:}" ]; then
            code=${pair%%:*}
            vars=${pair#*:}
            break
        fi
    done
    if [ -z "$code" ]; then
        echo "UEFI firmware (OVMF) not found: set OVMF_CODE and OVMF_VARS." >&2
        exit 1
    fi
fi

# The firmware gets a fresh store for its settings on every start.
cp "$vars" ovmf-vars.fd || exit 1
chmod u+w ovmf-vars.fd || exit 1

# A comma in a file name has to be doubled for QEMU.
code=$(printf '%s' "$code" | sed 's/,/,,/g')
exec "$qemu" -machine q35 -cpu max -m 512M -rtc base=localtime\
    -drive "if=pflash,format=raw,unit=0,readonly=on,file=$code" \
    -drive "if=pflash,format=raw,unit=1,file=ovmf-vars.fd" \
    -drive "id=disk0,if=none,format=raw,file=duffos.img" \
    -device "ide-hd,drive=disk0,bus=ide.0" \
    -netdev "user,id=net0" -device "e1000e,netdev=net0,romfile=" \
    -serial "file:serial.log" "$@"
