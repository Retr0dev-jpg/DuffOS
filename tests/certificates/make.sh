#!/bin/sh
# Makes the certificates that the tests of HTTPS use, and the keys to them.
#
# They were made with OpenSSL 3.0.13 (the four of those who sign and are out of
# date later than the others), and are kept beside this file, so that nobody
# needs OpenSSL to run a test. Running it again makes others in their place,
# which are as good:
#
#     sh tests/certificates/make.sh
#
# THE KEYS ARE KEYS OF A TEST. Everybody can read them, they open nothing, and
# nobody but the tests trusts whoever signed for them: "DuffOS lab root" is on
# no list, and its own key is thrown away at the end, so that nobody can sign
# anything else with it.
#
# All of it is DER: certificates `<name>.der`, keys `<name>.key.der` (PKCS #8).
# What each is, stands beside it below.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"

# Dates as `openssl ca` takes them.
always_from=20200101000000Z
always_until=20491231235959Z

# key <name> <algorithm> <option>: a new key.
key() {
    openssl genpkey -quiet -algorithm "$2" -pkeyopt "$3" -out "$1.key"
}

# sign <name> <key> <signer> <kind> <names> [<from> <until> [<sum>]]: a
# certificate for a key. The signer is the name of another certificate, or
# the certificate itself.
sign() {
    name=$1 key=$2 signer=$3 kind=$4 names=$5
    from=${6:-$always_from} until=${7:-$always_until} sum=${8:-sha256}
    mkdir -p issued
    : > index.txt
    echo "unique_subject = no" > index.txt.attr
    cat > ca.conf <<END
[ca]
default_ca = lab
[lab]
database = index.txt
new_certs_dir = issued
rand_serial = yes
default_md = $sum
policy = any
[any]
commonName = supplied
organizationName = optional
[req]
distinguished_name = who
prompt = no
[who]
O = Test certificates of DuffOS (trust nobody here)
CN = DuffOS lab $name
[signer]
basicConstraints = critical, CA:TRUE
keyUsage = critical, keyCertSign, cRLSign
subjectKeyIdentifier = hash
[selfmade]
basicConstraints = critical, CA:TRUE
subjectAltName = $names
[server]
basicConstraints = critical, CA:FALSE
keyUsage = critical, digitalSignature
extendedKeyUsage = serverAuth
subjectAltName = $names
[client]
basicConstraints = critical, CA:FALSE
keyUsage = critical, digitalSignature
extendedKeyUsage = clientAuth
subjectAltName = $names
END
    openssl req -new -config ca.conf -key "$key.key" -out "$name.csr"
    if [ "$signer" = "$name" ]; then
        set -- -selfsign -keyfile "$key.key"
    else
        set -- -cert "$signer.crt" -keyfile "$signer.key"
    fi
    openssl ca -batch -notext -config ca.conf -extensions "$kind" -startdate "$from" -enddate "$until" \
        "$@" -in "$name.csr" -out "$name.crt" 2> log || { cat log >&2; exit 1; }
    openssl x509 -in "$name.crt" -outform DER -out "$here/$name.der"
}

key root EC ec_paramgen_curve:P-256
key middle EC ec_paramgen_curve:P-384
key stranger EC ec_paramgen_curve:P-256
key past-root EC ec_paramgen_curve:P-256
key coming-root EC ec_paramgen_curve:P-256
key weak-middle RSA rsa_keygen_bits:1024
key p256 EC ec_paramgen_curve:P-256
key p384 EC ec_paramgen_curve:P-384
key rsa2048 RSA rsa_keygen_bits:2048
key rsa4096 RSA rsa_keygen_bits:4096
key rsa1536 RSA rsa_keygen_bits:1536

lab=DNS:files.lab,DNS:gateway.lab

# Those who sign: the root, which the tests trust, and one it has signed for.
sign root root root signer ""
sign middle middle root signer ""
# Servers that are what they say, each with another kind of key.
sign good p256 middle server "$lab"
sign good-p384 p384 middle server "$lab"
sign good-rsa2048 rsa2048 root server "$lab"
sign good-rsa4096 rsa4096 root server "$lab"
# One that is known by its address, and one for all names of a kind.
sign good-address p256 middle server IP:10.77.0.1
sign good-star p256 middle server "DNS:*.files.lab"
# It has run out in 2021, and it is not good before 2048.
sign expired p256 middle server "$lab" 20200101000000Z 20210101000000Z
sign notyet p256 middle server "$lab" 20480101000000Z 20491231235959Z
# The same of whoever has signed for a server, which is good itself.
sign past-root past-root past-root signer "" 20200101000000Z 20210101000000Z
sign under-past p256 past-root server "$lab"
sign coming-root coming-root coming-root signer "" 20480101000000Z 20491231235959Z
sign under-coming p256 coming-root server "$lab"
# It belongs to somebody else.
sign othername p256 middle server "DNS:www.example.org,DNS:example.org"
# It is not for a server.
sign client p256 middle client "$lab"
# Whoever has signed it is known to nobody.
sign stranger stranger stranger signer ""
sign unknown p256 stranger server "$lab"
# A server has made it for itself, as "openssl req -x509" and many a device do:
# one that may sign others.
sign selfmade p256 selfmade selfmade "$lab"
# The same as it should be: one that signs for nobody but this server.
sign homemade p256 homemade server "$lab"
# That server signs for somebody else. Whoever trusts it does so for its own
# names, and not for all of the web.
cp p256.key homemade.key
sign neighbour p384 homemade server "DNS:www.example.org"
# The server of a certificate signs for somebody else, which it may not.
cp p256.key good.key
sign cheat p384 good server "$lab"
# Its own key is too short, and that of whoever has signed it.
sign short rsa1536 root server "$lab"
sign weak-middle weak-middle root signer ""
sign short-signer p256 weak-middle server "$lab"
# Signed over a sum that can be forged.
sign sha1 p256 root server "$lab" "" "" sha1

# The keys of servers are kept; those of whoever signs are not.
for name in p256 p384 rsa1536 rsa2048 rsa4096; do
    openssl pkcs8 -topk8 -nocrypt -in "$name.key" -outform DER -out "$here/$name.key.der"
    chmod 644 "$here/$name.key.der"
done
