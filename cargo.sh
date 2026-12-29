#!/bin/sh
# Cargo in a container with GTK and libadwaita, for machines without them. Example: sh cargo.sh test
# The container has the machine's own CPU type, so an ARM64 phone needs an ARM64 machine (or CLICK_CLOCK_PLATFORM=linux/arm64).
set -eu
cd "$(dirname "$0")"
platform=${CLICK_CLOCK_PLATFORM:+--platform=$CLICK_CLOCK_PLATFORM}
docker image inspect click-clock-build >/dev/null 2>&1 || docker build $platform -t click-clock-build - < Dockerfile
exec docker run --rm $platform -v click-clock-cargo:/root/.cargo/registry -v "$PWD:/src" -w /src \
  -e CARGO_TARGET_DIR=/src/target/phone click-clock-build cargo "$@"
