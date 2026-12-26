#!/bin/sh
# Makes sure this Mac has the certificate DiskRinse is signed with, and that its
# keychain is unlocked. Prints the keychain's path.
#
#   sh scripts/signing-identity.sh
#
# macOS remembers privacy choices (Full Disk Access above all) for a
# signature, not for a name. An ad-hoc signature is different in every build,
# so each rebuild silently dropped the access the user had granted. Signing
# every build with the same certificate keeps it.
#
# The certificate is self-signed and lives in its own keychain file under
# .signing/, which git ignores. Nothing is added to the login keychain or to
# the keychain search list. Whoever holds that folder can sign a build macOS
# will take for DiskRinse, so it stays on this Mac: never commit or share it.
# Deleting it is harmless, but the next build gets a new certificate and
# Full Disk Access has to be granted once more.
set -eu
cd "$(dirname "$0")/.."

name="DiskRinse Local Signing"
dir="$PWD/.signing"
keychain="$dir/diskrinse-signing.keychain-db"
secret="$dir/password"

umask 077

if [ ! -f "$keychain" ] || [ ! -f "$secret" ]; then
    rm -rf "$dir"
    mkdir -p "$dir"
    work=$(mktemp -d)
    trap 'rm -rf "$work"' EXIT

    # Only guards the keychain file against being read off a backup; anything
    # running as this user can read it here.
    /usr/bin/openssl rand -hex 24 > "$secret"
    password=$(cat "$secret")

    cat > "$work/cert.cnf" <<CNF
[req]
distinguished_name = dn
x509_extensions = ext
prompt = no
[dn]
CN = $name
[ext]
basicConstraints = critical,CA:false
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
CNF
    /usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -days 7300 \
        -keyout "$work/key.pem" -out "$work/cert.pem" -config "$work/cert.cnf" 2>/dev/null
    /usr/bin/openssl pkcs12 -export -name "$name" \
        -inkey "$work/key.pem" -in "$work/cert.pem" \
        -out "$work/identity.p12" -passout "pass:$password"

    security create-keychain -p "$password" "$keychain"
    # No timeout: it locks when the Mac restarts, and is unlocked below.
    security set-keychain-settings "$keychain"
    security unlock-keychain -p "$password" "$keychain"
    security import "$work/identity.p12" -k "$keychain" -P "$password" -T /usr/bin/codesign >/dev/null
    # Lets codesign use the key without a dialog asking for permission.
    security set-key-partition-list -S apple-tool:,apple: -s -k "$password" "$keychain" >/dev/null
    echo "created the signing certificate \"$name\" in .signing/" >&2
fi

security unlock-keychain -p "$(cat "$secret")" "$keychain"
if ! security find-identity -p codesigning "$keychain" | grep -q "\"$name\""; then
    echo "no \"$name\" certificate in $keychain; delete .signing/ to make a new one" >&2
    exit 1
fi
echo "$keychain"
