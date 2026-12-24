#!/bin/sh
# Makes the keys and certificates that the scenarios and tests of Secure Boot use,
# and a small program that is signed with one of them.
#
# They were made once, with OpenSSL 3.0.13, sbsign 0.9.4 and Rust 1.98.1, and are
# kept beside this file, so that nobody needs those to run a test. Running it again
# makes others in their place, which are as good:
#
#     sh tests/secure-boot/make.sh
#
# THE KEYS ARE KEYS OF A TEST. Everybody can read them, so everybody can sign with
# them: a computer whose firmware knows one of the certificates starts whatever
# anybody wants. `cargo xtask` signs with them for the machines of the scenarios and
# for nothing else; it refuses them for an image. How to make a key of your own is in
# docs/SECURE-BOOT.md.
#
# Keys (PKCS #8, `<name>.key.der`) and certificates (`<name>.cer`) are DER.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"

# certificate <name> <who>: a key and the certificate for it, by the command of the
# guide.
certificate() {
    openssl req -x509 -newkey rsa:2048 -sha256 -nodes -days 9000 -subj "/CN=$2/" -keyout "$1.pem" -out "$1.crt"
    openssl pkcs8 -topk8 -nocrypt -in "$1.pem" -outform DER -out "$here/$1.key.der"
    openssl x509 -in "$1.crt" -outform DER -out "$here/$1.cer"
}

# The firmware of the scenarios knows this one.
certificate test "DuffOS TEST KEY, everybody has it"
# And nobody knows this one.
certificate another "Another TEST KEY, everybody has it"

# A program that does nothing, as it is and signed by a tool that has nothing to do
# with this project: what is read and written here is held against that.
rustc --edition 2024 --target x86_64-unknown-uefi -C opt-level=s -C panic=abort -o small.efi "$here/small.rs"
sbsign --key test.pem --cert test.crt --output "$here/small-signed.efi" small.efi
cp small.efi "$here/small.efi"
chmod 644 "$here"/*.der "$here"/*.cer "$here"/*.efi
