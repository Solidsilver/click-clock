#!/bin/sh
# Lints and tests, then runs the service and the app against stand-ins for the phone. Pictures are in target/look.
# test.sh service, or test.sh app: only that.
set -eu
cd "$(dirname "$0")"
if [ -z "${1:-}" ]; then
 sh cargo.sh fmt --all --check
 sh cargo.sh clippy --locked --workspace --all-targets --all-features -- -D warnings
 sh cargo.sh test --locked --workspace
fi
features=epochd/look,epoch/look,epoch-ring/look
sh cargo.sh build --workspace --features $features --target-dir target/look-build
mkdir -p target/look
in_phone() {
 docker run --rm --security-opt seccomp=unconfined --cap-add WAKE_ALARM -v "$PWD/test:/test:ro" -v "$PWD/pkg/fonts:/fonts:ro" -v "$PWD/target/look:/look" \
 -v "$PWD/target/look-build/debug:/built:ro" -e RUN="$1" epoch-build sh -c '
apk add --no-progress grim wtype adwaita-icon-theme pulseaudio pulseaudio-utils py3-gobject3 tzdata gsettings-desktop-schemas >/dev/null 2>&1 || exit 1
cp /usr/share/zoneinfo/America/Los_Angeles /etc/localtime
export XDG_RUNTIME_DIR=/tmp/run HOME=/tmp/home XDG_CONFIG_HOME=/tmp/home/config XDG_STATE_HOME=/tmp/home/state GSETTINGS_BACKEND=keyfile NO_AT_BRIDGE=1 EPOCH_FONTS=/fonts
export WLR_BACKENDS=headless WLR_RENDERER=pixman LIBGL_ALWAYS_SOFTWARE=1 GSK_RENDERER=cairo PYTHONDONTWRITEBYTECODE=1
mkdir -p $HOME/config/gtk-4.0 /tmp/epoch; printf "[Settings]\ngtk-decoration-layout=:\ngtk-font-name=Adwaita Sans 11\n" > $HOME/config/gtk-4.0/settings.ini
mkdir -p -m 700 $XDG_RUNTIME_DIR; cp /built/epochd /tmp/epoch/
for name in epoch epoch-ring; do if [ -f /built/$name ]; then cp /built/$name /tmp/epoch/; else printf "#!/bin/sh\nsleep 100\n" > /tmp/epoch/$name; chmod 755 /tmp/epoch/$name; fi; done
export DBUS_SYSTEM_BUS_ADDRESS=$(dbus-daemon --session --fork --print-address)
timeout 600 dbus-run-session -- phoc -C /test/phoc.ini -E "sh -c \"python3 /test/$RUN.py > /tmp/out 2>&1\"" >/tmp/phoc.log 2>&1
cat /tmp/out; tail -1 /tmp/out | grep -qx PASSED'
}
for run in ${1:-service app}; do in_phone "$run"; done
