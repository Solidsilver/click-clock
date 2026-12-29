<img src="assets/icon.svg" width="64" height="64" alt="">

# Epoch

Alarms, timers and a stopwatch for Linux phones, first for the OnePlus 6T with Phosh.

What you read is at the top, what you touch is at the bottom. The accent color is time that is left, or something that rings. Nothing else has it.

![Alarms, one day of an alarm, timers, and an alarm that rings](docs/app.png)

| Part | |
| --- | --- |
| [core](core/src/lib.rs) | What rings when. No clock, no interface, only rules and their [tests](core/tests/day.rs) |
| [daemon](daemon/src/main.rs) | `epochd`, the service. Keeps everything, wakes the phone ([wake](daemon/src/wake.rs)), and plays and vibrates ([player](daemon/src/player.rs)) |
| [ring](ring/src/main.rs) | `epoch-ring`, what the phone shows while something rings, over the lock screen |
| [app](app/src/main.rs) | `epoch`, GTK4 and libadwaita. Only shows and asks: everything rings without it |
| [ui](ui/src/lib.rs) | What the last two share |
| [design/mockups](design/mockups) | `epoch.html` is the design that the app follows |

## Build and install

It needs Linux with systemd, and a Phosh or other Wayland desktop with layer shell. To build it: Rust 1.92 or later, GTK 4.16, libadwaita 1.10, Pango 1.56, gtk4-layer-shell and PulseAudio's library.

```sh
# Alpine or postmarketOS
sudo apk add rust cargo pkgconf gtk4.0-dev libadwaita-dev gtk4-layer-shell-dev pulseaudio-dev

cargo build --release --locked --workspace
sh install.sh                 # for your user, in ~/.local. No root needed
```

### On a phone, from another computer

With Docker, no other packages are needed. The first run builds an Alpine image, which takes a while.

```sh
sh build.sh                   # for Alpine-based systems such as postmarketOS
sh install.sh user@phone      # copies it over SSH. Options for ssh can follow
```

The build is for the CPU type of the computer. For an ARM64 phone, build on an ARM64 computer or set `EPOCH_PLATFORM=linux/arm64`.

### Checks

`sh test.sh` runs the linters, the tests, the service, and the app used by a pointer in a headless Phosh compositor. It needs Docker, and leaves pictures in `target/look`.

### Files

It is installed in `~/.local/bin` as `epoch`, `epochd` and `epoch-ring`. Alarms and timers are in `~/.local/state/epoch/state.json`, copies of your own sounds in `~/.local/share/epoch/sounds`.

## Behaviour

- **Sound:** always, however quiet or muted the phone is: from the speaker, louder over 30 seconds, and the volume is as before afterwards. Headphones can ring too. In a call it is quiet until the call ends.
- **Screen:** full screen when the phone is locked or dark, a banner when it is in use. Snooze is a tap, stop is a slide.
- **Buttons:** a volume key snoozes, the power button silences for 30 seconds. The alert slider does nothing.
- **Nobody there:** after 10 minutes an alarm snoozes by itself, three times, and then says that it was missed. Also if the phone was off.
- **One day:** a repeating alarm can ring at another time or not at all on its next day, and is as usual after that.
- **Time:** alarms follow the time zone and the clock. Timers don't care about either, and survive a restart.
- **If something fails:** without its ringing screen there is a banner, without a sound server feedbackd plays. After a crash the service is back within a second or two and goes on ringing.
- **Not without a login:** after a restart of the phone, nothing rings until its user has logged in.

## For other programs

On the session bus, `mobi.wilson.Epoch.Daemon` at `/mobi/wilson/Epoch/Daemon` has the interface `mobi.wilson.Epoch.Clock`. Its properties say when they change:

| Property | Type | |
| --- | --- | --- |
| `NextAlarm` | `x` | When it rings, in seconds since 1970, snoozed ones included. 0: none |
| `NextAlarmName` | `s` | |
| `Timers` | `a(sx)` | The running ones, the next one first: name, and when it rings |
| `Ringing` | `b` | |
| `Soon` | `b` | It rings now or within 10 seconds. The phone must not go back to sleep |

```sh
busctl --user introspect mobi.wilson.Epoch.Daemon /mobi/wilson/Epoch/Daemon
```

## Privacy

No accounts, no analytics, and it never uses the network.

## Not tested yet

It has only run on one phone, a OnePlus 6T. There, morning alarms and timers rang, from the speaker, over the lock screen and as a banner. **Keep a second alarm until you trust it on yours.** Still to be seen:

- Headphones
- The power button while it rings
- Drain of the battery overnight

## How it was made

Epoch was built largely with AI coding tools, mostly Claude Code. A person chose what to build, directed the design, and tried it on a real phone. Most of the code, tests, and docs were written by the tools.

## Font

Digits are from [Archivo](https://github.com/Omnibus-Type/Archivo), under the [Open Font License](pkg/fonts/EpochDigits-OFL.txt). [digits.py](tools/digits.py) makes them.
