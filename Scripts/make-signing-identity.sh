#!/bin/bash
# Creates a stable self-signed code-signing identity ("DictaFlow Dev") in the login
# keychain so that macOS keeps Accessibility grants across rebuilds.
#
# Why: an ad-hoc signature is pinned to the binary's cdhash. Every rebuild produces a
# new cdhash, so System Settings keeps showing DictaFlow as allowed while the running
# binary no longer matches — push-to-talk silently stops working. With a certificate,
# TCC keys on "identifier + certificate leaf", which does not change between builds.
#
# This adds a certificate and a trust setting to YOUR login keychain. Nothing is sent
# anywhere; the private key never leaves the keychain. Remove it again with:
#   security delete-identity -c "DictaFlow Dev"
set -euo pipefail

NAME="DictaFlow Dev"
KEYCHAIN="$HOME/Library/Keychains/login.keychain-db"

if security find-identity -v -p codesigning 2>/dev/null | grep -q "$NAME"; then
    echo "identity \"$NAME\" already present"
    exit 0
fi

# Homebrew's OpenSSL writes PKCS#12 with algorithms macOS cannot read ("MAC
# verification failed"). /usr/bin/openssl is LibreSSL and writes legacy SHA1/3DES.
OPENSSL=/usr/bin/openssl

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

"$OPENSSL" req -x509 -newkey rsa:2048 -sha256 -days 3650 -nodes \
    -keyout "$TMP/key.pem" -out "$TMP/cert.pem" \
    -subj "/CN=$NAME/O=DictaFlow/OU=Local development" \
    -addext "keyUsage=critical,digitalSignature" \
    -addext "extendedKeyUsage=critical,codeSigning" \
    -addext "basicConstraints=critical,CA:false" >/dev/null 2>&1

"$OPENSSL" pkcs12 -export -inkey "$TMP/key.pem" -in "$TMP/cert.pem" \
    -out "$TMP/identity.p12" -passout pass:voiceforge >/dev/null 2>&1

# -f pkcs12 is required: without it security reports "MAC verification failed".
security import "$TMP/identity.p12" -k "$KEYCHAIN" -P voiceforge -f pkcs12 \
    -T /usr/bin/codesign -T /usr/bin/security >/dev/null

# Allow codesign to use the key without a password prompt on every build.
security set-key-partition-list -S apple-tool:,apple: -s -k "" "$KEYCHAIN" >/dev/null 2>&1 || true

security add-trusted-cert -r trustRoot -p codeSign -k "$KEYCHAIN" "$TMP/cert.pem" >/dev/null

echo "created code-signing identity: $NAME"
security find-identity -v -p codesigning | grep "$NAME"
