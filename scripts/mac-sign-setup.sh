#!/usr/bin/env bash
# Sets up Mac code signing on a GitHub macOS runner with the Alphavito code-signing certificate (the
# same self-signed certificate that signs the Windows app), in a temporary keychain.
#
# Why sign with it rather than leave the app unsigned: macOS ties the Accessibility permission (and the
# keychain's trust in the app) to the app's signature. With a stable certificate every update keeps the
# same identity, so people allow Accessibility once instead of after every update. The certificate is not
# from Apple, so macOS still shows the "cannot verify" warning on the first open.
#
# Input:  PFX_B64 (the .pfx as base64) and PFX_PASS (its password) in the environment.
# Output: APPLE_SIGNING_IDENTITY (the certificate's SHA-1 fingerprint) in $GITHUB_ENV for the Tauri build.
set -euo pipefail
: "${PFX_B64:?PFX_B64 is empty}"
: "${PFX_PASS?PFX_PASS is not set}"

OSSL="$(brew --prefix openssl@3 2>/dev/null)/bin/openssl"
[ -x "$OSSL" ] || OSSL=openssl
work="${RUNNER_TEMP:-/tmp}/mac-sign"
rm -rf "$work"
mkdir -p "$work"
chmod 700 "$work"
trap 'rm -f "$work/c.pfx" "$work/key.pem"' EXIT

printf '%s' "$PFX_B64" | base64 --decode > "$work/c.pfx"
pk() { "$OSSL" pkcs12 -in "$work/c.pfx" -passin env:PFX_PASS "$@" 2>/dev/null || "$OSSL" pkcs12 -legacy -in "$work/c.pfx" -passin env:PFX_PASS "$@"; }
pk -nocerts -nodes -out "$work/key.pem"
pk -clcerts -nokeys -out "$work/cert.pem"

kc="$work/alphavito-sign.keychain-db"
kcpass="$(uuidgen)"
security create-keychain -p "$kcpass" "$kc"
security set-keychain-settings -lut 21600 "$kc"
security unlock-keychain -p "$kcpass" "$kc"
security import "$work/key.pem" -k "$kc" -T /usr/bin/codesign
security import "$work/cert.pem" -k "$kc"
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$kcpass" "$kc" > /dev/null
# shellcheck disable=SC2046
security list-keychains -d user -s "$kc" $(security list-keychains -d user | tr -d '"')
# codesign only uses a certificate that the Mac trusts for code signing.
sudo security add-trusted-cert -d -r trustRoot -p codeSign -k /Library/Keychains/System.keychain "$work/cert.pem"

fp="$("$OSSL" x509 -in "$work/cert.pem" -noout -fingerprint -sha1 | cut -d= -f2 | tr -d ':')"
security find-identity -p codesigning "$kc"
echo "Signing with certificate $fp"
echo "APPLE_SIGNING_IDENTITY=$fp" >> "$GITHUB_ENV"
