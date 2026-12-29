# Shortcuts for the scripts, which also work without just

# List these
default:
    @just --list --unsorted

# Lint and test everything, or only a part: service or app
test part="":
    sh test.sh {{part}}

# Build for the phone
build:
    sh build.sh

# Build, then install over SSH: just install user@phone
install +phone: build
    sh install.sh {{phone}}

# Build, then pack a release into target/dist
package: build
    sh package.sh

# Format the code
fmt:
    sh cargo.sh fmt --all

# Rewrite THIRD_PARTY_LICENSES.txt, after a change of libraries
licenses:
    sh cargo.sh fetch --locked
    docker run --rm -v click-clock-cargo:/root/.cargo/registry -v "$PWD:/src" -w /src click-clock-build python3 tools/licenses.py

# Make the font of the digits again, from Archivo
digits:
    curl -fsSLo tools/archivo.ttf 'https://github.com/google/fonts/raw/main/ofl/archivo/Archivo%5Bwdth%2Cwght%5D.ttf'
    docker run --rm -v "$PWD:/src" -w /src/tools click-clock-build sh -c 'apk add -q py3-fonttools && python3 digits.py'
