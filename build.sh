#!/bin/sh
# The programs for the phone, in target/phone/release
set -eu
cd "$(dirname "$0")"
sh cargo.sh build --release --locked --workspace
# Not on every phone
mkdir -p target/phone/lib
docker run --rm -v "$PWD/target/phone/lib:/out" click-clock-build sh -c 'cp -L /usr/lib/libgtk4-layer-shell.so.0 /out/'
ls -l target/phone/release/click-clock target/phone/release/click-clockd target/phone/release/click-clock-ring target/phone/lib
