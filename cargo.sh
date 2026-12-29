#!/bin/sh
# Cargo in a container with GTK and libadwaita, for machines without them. Example: sh cargo.sh test
# The container has the machine's own CPU type, so an ARM64 phone needs an ARM64 machine (or EPOCH_PLATFORM=linux/arm64).
set -eu
cd "$(dirname "$0")"
platform=${EPOCH_PLATFORM:+--platform=$EPOCH_PLATFORM}
docker image inspect epoch-build >/dev/null 2>&1 || docker build $platform -t epoch-build - < Dockerfile
exec docker run --rm $platform -v epoch-cargo:/root/.cargo/registry -v "$PWD:/src" -w /src \
  -e CARGO_TARGET_DIR=/src/target/phone epoch-build cargo "$@"
