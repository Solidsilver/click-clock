# Everything needed to build and test Click Clock. cargo.sh builds this image the first time it runs.
FROM docker.io/library/alpine:3.25
RUN apk add --no-cache \
  rust cargo rust-clippy rustfmt pkgconf \
  gtk4.0-dev libadwaita-dev gtk4-layer-shell-dev pulseaudio-dev \
  appstream desktop-file-utils \
  dbus phoc grim wtype python3 py3-gobject3 pulseaudio pulseaudio-utils \
  tzdata gsettings-desktop-schemas adwaita-icon-theme font-adwaita
