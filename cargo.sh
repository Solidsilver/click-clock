#!/bin/sh
# Cargo in the ARM64 container with the phone's libraries. Example: sh cargo.sh test
# The wilson-rust image comes from the op6t-nura repository: fingerprint/rust/build.sh.
set -eu
cd "$(dirname "$0")"
docker image inspect epoch-build >/dev/null 2>&1 || printf 'FROM wilson-rust\nRUN apk add --no-progress gtk4-layer-shell-dev\n' | docker build -q -t epoch-build - >/dev/null
exec docker run --rm -v wilson-cargo:/root/.cargo/registry -v "$PWD:/src" -w /src -e CARGO_TARGET_DIR=/src/target/phone epoch-build cargo "$@"
