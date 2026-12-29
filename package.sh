#!/bin/sh
# Packs what build.sh built, with the installer, into target/dist
set -eu
cd "$(dirname "$0")"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' app/Cargo.toml)
grep -q "<release version=\"$version\"" pkg/*.metainfo.xml || { echo "The metainfo file says nothing about $version." >&2; exit 1; }
cpu=$(sh cargo.sh -vV | sed -n 's/^host: \([^-]*\).*/\1/p')
name=click-clock-$version-alpine-$cpu
stage=$(mktemp -d); trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/$name/programs" target/dist
for program in click-clock click-clockd click-clock-ring; do cp "target/phone/release/$program" "$stage/$name/programs"; done
cp target/phone/lib/libgtk4-layer-shell.so.0 "$stage/$name/programs"
cp -R pkg install.sh LICENSE CREDITS.md THIRD_PARTY_LICENSES.txt "$stage/$name"
# macOS would add files of its own
mac=; [ "$(uname)" != Darwin ] || mac=--no-xattrs
COPYFILE_DISABLE=1 tar $mac -czf "target/dist/$name.tar.gz" -C "$stage" "$name"
echo "target/dist/$name.tar.gz"
