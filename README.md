<div align="center">

<img src="assets/icon.svg" width="64" height="64" alt="">

# Click Clock

Alarms, timers and a stopwatch for Linux phones.

![Status: Beta](https://img.shields.io/badge/status-beta-blue) [![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](LICENSE)

[Install](#install) · [Development](#development) · [AI use](#ai-use) · [Credits](CREDITS.md)

</div>

- Skip the next alarm or change its time for one day without changing your weekly schedule.
- Run several timers at once and record laps with the stopwatch.
- Tap to snooze or slide to stop an alarm from the lock screen.

![Alarms, a one-day change, timers and a ringing alarm](docs/app.png)

You can close the app and your alarms and timers will still ring. **After a restart, log in before you rely on an alarm.** The background service starts with your user session.

So far, Click Clock has only been tested on a OnePlus 6T running Phosh. Keep a backup alarm until you’ve tested yours with the phone asleep.

## Install

The phone needs systemd and a Wayland desktop that supports layer shell, such as Phosh.

### From another computer

For an Alpine-based phone running systemd, use Docker to build and SSH to install. Replace `user@phone` with your phone’s SSH login and address.

```sh
sh build.sh
sh install.sh user@phone
```

The build defaults to your computer’s CPU architecture. For an ARM64 phone on a different architecture, use `CLICK_CLOCK_PLATFORM=linux/arm64 sh build.sh` for the first build.

### On the phone

A native build needs Rust 1.93+, Cargo, pkg-config and the development files for GTK 4.16+, libadwaita 1.10+, Pango 1.56+, gtk4-layer-shell and libpulse. On Alpine-based systems, install them with

```sh
sudo apk add rust cargo pkgconf gtk4.0-dev libadwaita-dev gtk4-layer-shell-dev pulseaudio-dev
```

Build and install as your regular user.

```sh
cargo build --release --locked --workspace
sh install.sh
```

Both methods install the programs in `~/.local/bin` and enable the background service. Check that it’s running with `systemctl --user status click-clockd.service`.

## Development

Run `sh test.sh` with Docker to check formatting, run Clippy and the Rust tests, and test the service and app under headless Phoc. Logs and screenshots go in `target/look/`.

If you have [just](https://just.systems/), `just` lists shortcuts for this and other tasks.

## AI use

<a href="https://0rwx.com/"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/ai-use/AI-X-dark.svg"><img src="docs/ai-use/AI-X-light.svg" alt="0rwx: X, AI made" width="96"></picture></a>

This project is rated **X (AI made)** on the [0rwx scale](https://0rwx.com/). The code and tests were written with Claude Opus 5.6, this README with GPT 6.3 Astra, and Gemini 4 Neon looked for bugs. I haven't reviewed the code line by line.

I decided how alarms behave and what to leave out, shaped the design through mockups before any code was written, and tried it on my own phone, which now wakes me up.

## License

Click Clock is licensed under the [GNU GPL, version 3 or later](LICENSE), without warranty. See [Credits](CREDITS.md) for third-party licenses.
