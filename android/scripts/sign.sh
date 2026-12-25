#!/usr/bin/env bash
# Signs an app with BackRow's own key, and writes the list that phones read to find it.
# Usage: sign.sh UNSIGNED.apk OUT VERSION
# KEY is the key file (PKCS #12) in base64, KEY_PASSWORD its password. apksigner has to be on PATH.
set -euo pipefail
unsigned=$1 out=$2 version=$3
expected=$(cat "${RELEASE_KEY:-$(dirname "$0")/../release-key.sha256}")
mkdir -p "$out"
key=$(mktemp)
trap 'rm -f "$key"' EXIT
base64 -d <<< "${KEY:?}" > "$key"
apksigner sign --ks "$key" --ks-type PKCS12 --ks-pass env:KEY_PASSWORD \
  --v4-signing-enabled false --out "$out/BackRow.apk" "$unsigned"

# Phones refuse an update signed with any other key.
signer=$(apksigner verify --print-certs "$out/BackRow.apk" | sed -n 's/.*certificate SHA-256 digest: //p')
[ "$signer" = "$expected" ] || { echo "Signed with $signer, not BackRow's $expected"; exit 1; }

sha512=$(openssl dgst -sha512 -binary "$out/BackRow.apk" | base64 -w0)
cat > "$out/android.yml" <<LIST
version: $version
files:
  - url: ../android-v$version/BackRow.apk
    sha512: $sha512
    size: $(stat -c %s "$out/BackRow.apk")
path: ../android-v$version/BackRow.apk
sha512: $sha512
LIST
cat "$out/android.yml"
