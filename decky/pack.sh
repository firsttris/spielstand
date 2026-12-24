#!/bin/sh
# Builds spielstand-decky.zip as Decky Loader installs it (decky-plugin-template, README.md,
# "Distribution"): one folder with the manifest, the backend and the built page.
set -eu
cd "$(dirname "$0")"
bun run build
OUT="$(mktemp -d)"
trap 'rm -rf "$OUT"' EXIT
mkdir -p "$OUT/Spielstand/dist"
cp plugin.json main.py README.md ../LICENSE "$OUT/Spielstand/"
# Decky shows the version of package.json; the workspace's is the only one that is kept.
VERSION="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' ../Cargo.toml)"
sed "s/\"version\": \"0.0.0\"/\"version\": \"$VERSION\"/" package.json >"$OUT/Spielstand/package.json"
cp dist/index.js "$OUT/Spielstand/dist/"
rm -f spielstand-decky.zip
(cd "$OUT" && python3 -m zipfile -c spielstand-decky.zip Spielstand)
mv "$OUT/spielstand-decky.zip" spielstand-decky.zip
python3 -m zipfile -l spielstand-decky.zip
