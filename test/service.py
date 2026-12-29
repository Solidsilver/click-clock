"""Runs the service alone: does it ring on time, can it be heard, and does it stop?"""
import array, math, pathlib, subprocess, time
from phone import *

ring = pathlib.Path("/tmp/click-clock/click-clock-ring")
kept = ring.with_name("click-clock-ring.real")


def pactl(*of): return subprocess.run(["pactl", *of], capture_output=True, text=True, check=True).stdout


def loudness(sink):
    """The recorder sometimes gets nothing at first."""
    return heard(sink) or heard(sink)


def heard(sink, seconds=1.0):
    start = 0.8
    recorder = subprocess.Popen(["parec", "-d", sink + ".monitor", "--format=s16le", "--rate=16000", "--channels=1", "--latency-msec=50"], stdout=subprocess.PIPE)
    wait(start + seconds)
    recorder.terminate()
    data = recorder.stdout.read()
    data = data[:len(data) // 2 * 2]
    data = array.array("h", data[-int(seconds * 16000) * 2:])
    return math.sqrt(sum(sample * sample for sample in data) / max(len(data), 1)) / 32768


def level(sink):
    muted = "yes" in pactl("get-sink-mute", sink)
    return int(pactl("get-sink-volume", sink).split("%")[0].split()[-1]), muted


subprocess.run(["pulseaudio", "--start", "--exit-idle-time=-1", "-n", "-L", "module-native-protocol-unix",
    "-L", "module-null-sink sink_name=phone", "-L", "module-null-sink sink_name=buds sink_properties=device.bus=bluetooth"], check=True)
pactl("set-default-sink", "buds"); pactl("set-sink-volume", "phone", "20%"); pactl("set-sink-mute", "phone", "1")

print("From sleep, with the volume off")
state["dark"] = state["locked"] = True
service = Service("2026-12-28T06:44:44")
do(SaveAlarm=alarm("Work", 6, 45, 31))
check("next alarm for others", clock("NextAlarm") % 86400 % 3600 == 45 * 60 and clock("NextAlarmName") == "Work", clock("NextAlarm"))
check("may sleep before", not state["held"])
started = time.monotonic()
check("awake early", wait(8, lambda: state["held"]) and 4 < time.monotonic() - started < 8, time.monotonic() - started)
check("others know", clock("Soon") and not clock("Ringing"))
check("rings on time", wait(12, lambda: clock("Ringing")) and 15 < time.monotonic() - started < 17, time.monotonic() - started)
check("the screen comes on", wait(2, lambda: not state["dark"]))
early = loudness("phone")
check("the speaker is loud", level("phone") == (90, False), level("phone"))
check("it starts gently", 0.001 < early < 0.2, early)
check("nothing from the headphones", loudness("buds") < 0.0001)
check("vibrates", state["vibrates"] == "quiet", state["vibrates"])
wait(6)
check("gets louder", loudness("phone") > early * 1.3, loudness("phone"))
pactl("set-sink-volume", "phone", "-5%")
check("a volume key snoozes", wait(3, lambda: not clock("Ringing")) and len(get()["snoozed"]) == 1)
wait(1)
check("silent then", loudness("phone") < 0.0001 and state["vibrates"] is None)
check("volume as before", level("phone") == (20, True), level("phone"))
check("may sleep again", not state["held"])

print("In use")
wait(2)
state["locked"] = False
do(Set=dict(get()["settings"], rise=0, headphones=True))
do(StartTimer={"name": "Tea", "length": 2000})
check("timers for others", clock("Timers")[0][0] == "Tea")
check("a banner", wait(4, lambda: notes(True)))
(id, note), = notes(True).items()
check("its words", note["title"] == "Tea is done" and note["buttons"][2:] == ["snooze", "+1 min", "stop", "Stop"], note)
wait(0.8)
check("both outputs", min(loudness("phone"), loudness("buds")) > 0.05)
state["call"] = 1
wait(4)
quiet = loudness("buds")
check("quiet in a call", 0.001 < quiet < 0.06, quiet)
state["call"] = 0
wait(4)
check("loud after it", loudness("phone") > 0.05)
press(id, "stop")
check("stops", wait(2, lambda: not clock("Ringing")) and not notes(True))

print("The power button, and a crash")
do(StartTimer={"name": "", "length": 1000})
wait(2.5)
state["locked"] = True; set_dark(True)
wait(0.7)
check("peace", loudness("phone") < 0.0001 and clock("Ringing"))
check("not for long", wait(31, lambda: not state["dark"]))
wait(0.7)
check("loud again", loudness("phone") > 0.05)
service.end(kill=True)
state["held"].clear()
service = Service("2026-12-28T06:46:30")
check("rings again after a crash", wait(3, lambda: clock("Ringing")) and loudness("phone") > 0.05)
do(Stop=None)
wait(1)
check("the volume from before the crash", level("phone") == (20, True), level("phone"))

print("One after the other")
do(StartTimer={"name": "One", "length": 1000}); do(StartTimer={"name": "Two", "length": 1000})
wait(4, lambda: len(get()["ringing"]) == 2)
wait(1.5)
do(Stop=None)
wait(1.5)
check("the second one is loud too", level("phone") == (90, False) and loudness("phone") > 0.05, level("phone"))
check("and isn't snoozed by itself", [bell["name"] for bell in get()["ringing"]] == ["Two"], get()["ringing"])
do(Stop=None)
wait(1)
check("the volume from before both", level("phone") == (20, True), level("phone"))
second = subprocess.run(["/tmp/click-clock/click-clockd"], capture_output=True, text=True, timeout=5)
check("only one service", "is taken" in second.stderr, second)
service.end()

print("Without a ringing screen")
ring.rename(kept)
state["notes"].clear()
service = Service("2026-12-28T07:00")
do(StartTimer={"name": "Eggs", "length": 1000})
check("a banner instead", wait(4, lambda: notes(True)))
do(Stop=None)
service.end()
kept.rename(ring)

print("Without a sound server")
state["locked"] = False
subprocess.run(["pulseaudio", "--kill"])
service = Service("2026-12-28T07:05")
do(StartTimer={"name": "Eggs", "length": 1000})
check("the feedback service makes a sound", wait(8, lambda: state["vibrates"] == "full"), state["vibrates"])
do(Stop=None)
service.end()

print("Reminders")
state["notes"].clear()
service = Service("2026-12-29T06:14:57")
check("notice", wait(5, lambda: notes()), state["notes"])
(id, note), = notes().items()
check("its words", note["title"] == "Work at 6:45" and "Skip today" in note["buttons"], note)
press(id, "skip")
wait(0.5)
check("skipped", get()["alarms"][0]["change"] == {"date": "2026-12-29", "to": None}, get()["alarms"])
service.end()
service = Service("2027-01-01T12:00")
check("missed while it was off", wait(2, lambda: any(note["title"] == "Missed: Work" for note in notes().values())), state["notes"])
service.end()
print("FAILED: " + ", ".join(bad) if bad else "PASSED")
