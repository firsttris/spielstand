#!/bin/sh
# Signs a release's agents: writes <file>.sig, a raw Ed25519 signature, next to each file, and
# checks it with the public keys the agents carry (install/release-key.pub), so a release never
# goes out that no agent would accept.
#
#   AGENT_SIGNING_KEY="$(cat key.pem)" install/sign.sh spielstand-agent-*
#
# Needs OpenSSL 3. The key is never written to the disk's permanent part or shown.
set -eu

[ -n "${AGENT_SIGNING_KEY:-}" ] || { echo "AGENT_SIGNING_KEY is not set: nothing was signed" >&2; exit 1; }
[ "$#" -gt 0 ] || { echo "usage: install/sign.sh <file>..." >&2; exit 1; }

umask 077
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
printf '%s\n' "$AGENT_SIGNING_KEY" >"$WORK/key.pem"
unset AGENT_SIGNING_KEY

openssl pkey -in "$WORK/key.pem" -pubout -out "$WORK/public.pem"
PUBLIC="$(openssl pkey -in "$WORK/key.pem" -pubout -outform DER | tail -c 32 | od -An -v -tx1 | tr -d ' \n')"
grep -qix "$PUBLIC" "${SPIELSTAND_RELEASE_KEYS:-$(dirname "$0")/release-key.pub}" ||
  { echo "install/release-key.pub does not have the public half of this key: $PUBLIC" >&2; exit 1; }

for FILE in "$@"; do
  openssl pkeyutl -sign -rawin -inkey "$WORK/key.pem" -in "$FILE" -out "$FILE.sig"
  openssl pkeyutl -verify -rawin -pubin -inkey "$WORK/public.pem" -in "$FILE" -sigfile "$FILE.sig" >/dev/null
  chmod 0644 "$FILE.sig"
  echo "signed $FILE"
done
