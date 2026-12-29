#!/bin/bash
# One-time setup: creates the self-signed "MediaManager Local Signing" certificate in the login keychain.
# package-app.sh signs with it, so macOS takes every build for the same app and keeps its permissions for folders
# and network drives. The keychain still asks once per build: it goes by the build unless Apple issued the certificate.
set -euo pipefail

name="MediaManager Local Signing"
keychain="$HOME/Library/Keychains/login.keychain-db"
openssl=/usr/bin/openssl # LibreSSL: its .p12 files are the kind `security import` reads

trusted() { ids="$(security find-identity -v -p codesigning)"; grep -qF "\"$name\"" <<<"$ids"; }

if trusted; then
  echo "\"$name\" already exists and is trusted. Nothing to do."
  exit 0
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# Present but untrusted (e.g. the password prompt was cancelled): trust it, never make a second one, or codesign finds two
# identities with the same name.
if ! security find-certificate -c "$name" -p "$keychain" > "$work/cert.pem" 2>/dev/null; then
  cat > "$work/cfg" <<EOF
[req]
distinguished_name=dn
x509_extensions=ext
prompt=no
[dn]
CN=$name
[ext]
basicConstraints=critical,CA:false
keyUsage=critical,digitalSignature
extendedKeyUsage=critical,codeSigning
EOF
  "$openssl" req -x509 -newkey rsa:2048 -nodes -days 7300 -config "$work/cfg" \
    -keyout "$work/key.pem" -out "$work/cert.pem"
  pass="$("$openssl" rand -hex 16)"
  "$openssl" pkcs12 -export -inkey "$work/key.pem" -in "$work/cert.pem" -out "$work/id.p12" -passout "pass:$pass"
  security import "$work/id.p12" -k "$keychain" -P "$pass" -T /usr/bin/codesign
fi

echo "macOS now asks for your password once, to trust the certificate for code signing."
security add-trusted-cert -r trustRoot -p codeSign -k "$keychain" "$work/cert.pem" || true
trusted || { echo "The certificate is not trusted for code signing; package-app.sh falls back to ad hoc. If this happens again, delete it in Keychain Access and run this again." >&2; exit 1; }
echo "Done. scripts/package-app.sh now signs with \"$name\"."
