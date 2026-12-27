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

## Build

Needs Docker and the `wilson-rust` image of the op6t-nura repository.

```sh
sh test.sh                 # lints, tests, the service, and the app used by a pointer, with pictures in target/look
sh build.sh
sh install.sh [address]    # to the phone, for its user. No root needed
```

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

## Not tested yet

On the OnePlus 6T, a timer rang from the speaker over the lock screen and as a banner, was stopped from both, and the volume was as before afterwards. Still to be seen there:

- Waking from suspend, and ringing on time after hours of it
- How loud the speaker is at full volume, the vibration, and headphones
- The power button while it rings
- Drain of the battery overnight

## Font

Digits are from [Archivo](https://github.com/Omnibus-Type/Archivo), under the [Open Font License](pkg/fonts/EpochDigits-OFL.txt). [digits.py](tools/digits.py) makes them.
