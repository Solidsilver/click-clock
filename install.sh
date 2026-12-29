#!/bin/sh
# Installs the built programs for one user, and starts the service. No root needed.
# Everything is checked before anything is replaced, and a failed install puts the old files back.
#   install.sh                            on this computer, from "cargo build --release"
#   install.sh user@phone [ssh options]   on a phone over SSH, from "sh build.sh"
# In a downloaded release, both take the programs that came with it.
set -eu
cd "$(dirname "$0")"
from=target/release lib=
[ $# = 0 ] || { from=target/phone/release; lib=target/phone/lib; }
[ ! -d programs ] || { from=programs; lib=programs; }
stage=$(mktemp -d); trap 'rm -rf "$stage"' EXIT
for program in click-clock click-clockd click-clock-ring; do
  [ -x "$from/$program" ] || { echo "$from/$program is missing. Build it first." >&2; exit 1; }
  cp "$from/$program" "$stage"
done
[ -z "$lib" ] || cp "$lib/libgtk4-layer-shell.so.0" "$stage"
cp -R pkg/. "$stage"
there() {
  if [ $# = 1 ]; then sh -c "$1"; return; fi
  script=$1; shift
  ssh -o ConnectTimeout=10 "$@" "$script"
}
# macOS would add files of its own
mac=; [ "$(uname)" != Darwin ] || mac=--no-xattrs
COPYFILE_DISABLE=1 tar $mac -cf - -C "$stage" . |
there 'set -eu
command -v systemctl >/dev/null || { echo "Click Clock needs systemd. Nothing was changed." >&2; exit 1; }
bin=$HOME/.local/bin
share=$HOME/.local/share
systemd=$HOME/.config/systemd/user
mkdir -p "$bin" "$share/applications" "$share/metainfo" "$share/icons/hicolor/scalable/apps" "$share/click-clock/fonts" "$share/click-clock/lib" "$share/dbus-1/services" "$systemd"
stage=$(mktemp -d "$bin/.click-clock.XXXXXX")
trap "rm -rf \"$stage\"" EXIT
trap "exit 1" HUP INT TERM
mkdir "$stage/new" "$stage/old"
tar -C "$stage/new" -xf -
cd "$stage/new"
chmod 755 click-clock click-clockd click-clock-ring
sed -i "s|^Exec=.*|Exec=$bin/click-clock|" io.github.solidsilver.ClickClock.desktop

# One line per file: where it is staged, then where it goes. The programs come last.
files="io.github.solidsilver.ClickClock.svg $share/icons/hicolor/scalable/apps/io.github.solidsilver.ClickClock.svg"
for f in fonts/*; do files="$files
$f $share/click-clock/$f"; done
# Not every phone has it. Whoever builds on the phone does
if [ -e libgtk4-layer-shell.so.0 ]; then files="$files
libgtk4-layer-shell.so.0 $share/click-clock/lib/libgtk4-layer-shell.so.0"; fi
files="$files
io.github.solidsilver.ClickClock.desktop $share/applications/io.github.solidsilver.ClickClock.desktop
io.github.solidsilver.ClickClock.metainfo.xml $share/metainfo/io.github.solidsilver.ClickClock.metainfo.xml
io.github.solidsilver.ClickClock.Daemon.service $share/dbus-1/services/io.github.solidsilver.ClickClock.Daemon.service
click-clockd.service $systemd/click-clockd.service
click-clock-ring $bin/click-clock-ring
click-clock $bin/click-clock
click-clockd $bin/click-clockd"

echo "$files" | while read -r from to; do
  [ -s "$from" ] || { echo "Missing from the package: $from. Nothing was changed." >&2; exit 1; }
done
for program in click-clock click-clockd click-clock-ring; do
  libs=$(LD_LIBRARY_PATH=. ldd "./$program" 2>&1) || { echo "$libs" >&2; echo "$program cannot run on this phone. Nothing was changed." >&2; exit 1; }
  case $libs in *"not found"*) echo "$libs" | grep "not found" >&2; echo "Libraries are missing. Nothing was changed." >&2; exit 1;; esac
done

started() {
  systemctl --user daemon-reload && systemctl --user enable click-clockd.service && systemctl --user restart click-clockd.service &&
  sleep 2 && systemctl --user is-active --quiet click-clockd.service
}
restore() {
  echo "The install failed. Putting the previous version back." >&2
  echo "$files" | while read -r from to; do
    if [ -e "$stage/old/$from" ]; then mv -f "$stage/old/$from" "$to"
    elif [ ! -e "$stage/new/$from" ]; then rm -f "$to"
    fi
  done
  if [ -e "$bin/click-clockd" ]; then started || true
  else systemctl --user disable --now click-clockd.service 2>/dev/null || true; systemctl --user daemon-reload || true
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
if ! started; then journalctl --user -u click-clockd.service -n 20 --no-pager >&2 || true; exit 1; fi
trap "rm -rf \"$stage\"" EXIT
if journalctl --user -u click-clockd.service --since "-10s" --no-pager 2>/dev/null | grep -q "wake the phone"; then
  echo "WARNING: Click Clock runs, but it may not wake the phone from sleep: CAP_WAKE_ALARM is missing." >&2
fi
echo "Click Clock is installed, and its service runs."' "$@"
