#!/bin/sh
# Copies the built programs to the phone, for its user only, and starts the service. No root needed.
# Everything is checked before anything is replaced, and a failed install puts the old files back.
# install.sh [address]
set -eu
cd "$(dirname "$0")"
stage=$(mktemp -d); trap 'rm -rf "$stage"' EXIT
cp target/phone/release/epoch target/phone/release/epochd target/phone/release/epoch-ring target/phone/lib/libgtk4-layer-shell.so.0 "$stage"
cp -R pkg/. "$stage"
COPYFILE_DISABLE=1 tar --no-xattrs -cf "$stage.tar" -C "$stage" . ; mv "$stage.tar" "$stage/all.tar"
ssh -o ConnectTimeout=10 -o BatchMode=yes -o HostKeyAlias=wilson "user@${1:-wilson}" 'set -eu
bin=$HOME/.local/bin
share=$HOME/.local/share
systemd=$HOME/.config/systemd/user
mkdir -p "$bin" "$share/applications" "$share/icons/hicolor/scalable/apps" "$share/epoch/fonts" "$share/epoch/lib" "$share/dbus-1/services" "$systemd"
stage=$(mktemp -d "$bin/.epoch.XXXXXX")
trap "rm -rf \"$stage\"" EXIT
trap "exit 1" HUP INT TERM
mkdir "$stage/new" "$stage/old"
tar -C "$stage/new" -xf -
cd "$stage/new"
chmod 755 epoch epochd epoch-ring
sed -i "s|^Exec=.*|Exec=$bin/epoch|" mobi.wilson.Epoch.desktop

# One line per file: where it is staged, then where it goes. The programs come last.
files="mobi.wilson.Epoch.svg $share/icons/hicolor/scalable/apps/mobi.wilson.Epoch.svg"
for f in fonts/*; do files="$files
$f $share/epoch/$f"; done
files="$files
mobi.wilson.Epoch.desktop $share/applications/mobi.wilson.Epoch.desktop
mobi.wilson.Epoch.Daemon.service $share/dbus-1/services/mobi.wilson.Epoch.Daemon.service
epochd.service $systemd/epochd.service
libgtk4-layer-shell.so.0 $share/epoch/lib/libgtk4-layer-shell.so.0
epoch-ring $bin/epoch-ring
epoch $bin/epoch
epochd $bin/epochd"

echo "$files" | while read -r from to; do
  [ -s "$from" ] || { echo "Missing from the package: $from. Nothing was changed." >&2; exit 1; }
done
for program in epoch epochd epoch-ring; do
  libs=$(LD_LIBRARY_PATH=. ldd "./$program" 2>&1) || { echo "$libs" >&2; echo "$program cannot run on this phone. Nothing was changed." >&2; exit 1; }
  case $libs in *"not found"*) echo "$libs" | grep "not found" >&2; echo "Libraries are missing. Nothing was changed." >&2; exit 1;; esac
done

started() {
  systemctl --user daemon-reload && systemctl --user enable epochd.service && systemctl --user restart epochd.service &&
  sleep 2 && systemctl --user is-active --quiet epochd.service
}
restore() {
  echo "The install failed. Putting the previous version back." >&2
  echo "$files" | while read -r from to; do
    if [ -e "$stage/old/$from" ]; then mv -f "$stage/old/$from" "$to"
    elif [ ! -e "$stage/new/$from" ]; then rm -f "$to"
    fi
  done
  if [ -e "$bin/epochd" ]; then started || true
  else systemctl --user disable --now epochd.service 2>/dev/null || true; systemctl --user daemon-reload || true
  fi
}
mkdir -p "$stage/old/fonts"
echo "$files" | while read -r from to; do
  if [ -e "$to" ]; then cp -p "$to" "$stage/old/$from"; fi
done
trap "restore; rm -rf \"$stage\"" EXIT
# The stage is in the same home folder, so each move is atomic
echo "$files" | while read -r from to; do mv -f "$from" "$to"; done
touch "$share/icons/hicolor"
if ! started; then journalctl --user -u epochd.service -n 20 --no-pager >&2 || true; exit 1; fi
trap "rm -rf \"$stage\"" EXIT
if journalctl --user -u epochd.service --since "-10s" --no-pager 2>/dev/null | grep -q "wake the phone"; then
  echo "WARNING: Epoch runs, but it may not wake the phone from sleep: CAP_WAKE_ALARM is missing." >&2
fi
echo "Epoch is installed, and its service runs."' < "$stage/all.tar"
