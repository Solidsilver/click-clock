"""Uses the app like a thumb would, and takes pictures into target/look."""
import datetime, json, os, pathlib, subprocess, time
from phone import *
from finger import Finger

NOW = datetime.datetime.fromisoformat("2026-12-27T23:25:00")
begun = time.monotonic()
def now(): return (NOW + datetime.timedelta(seconds=time.monotonic() - begun)).isoformat()


def shot(name):
    wait(0.5)
    subprocess.run(["grim", "-s", "2", f"/look/{name}.png"], check=True)


def tap(x, y, then=0.45):
    finger.tap(x, y); wait(then)


class App:
    def __init__(self, dark=True, twelve=False, tab="alarms"):
        kept = pathlib.Path(os.environ["XDG_STATE_HOME"], "click-clock/tab")
        kept.parent.mkdir(parents=True, exist_ok=True); kept.write_text(tab)
        self.kept = kept
        env = dict(os.environ, CLICK_CLOCK_LOOK_NOW=now(), ADW_DEBUG_COLOR_SCHEME="prefer-dark" if dark else "prefer-light", ADW_DISABLE_PORTAL="1")
        if twelve: env["CLICK_CLOCK_LOOK_TWELVE"] = "1"
        self.process = subprocess.Popen(["/tmp/click-clock/click-clock"], env=env)
        wait(2.5)

    def end(self):
        good = self.process.poll() is None
        self.process.terminate(); self.process.wait()
        check("the app ran until its end", good)
        wait(0.3)


def alarms(): return {a["name"]: a for a in get()["alarms"]}


subprocess.run(["pulseaudio", "--start", "--exit-idle-time=-1", "-n", "-L", "module-native-protocol-unix", "-L", "module-null-sink sink_name=phone"], check=True)
finger = Finger()
service = Service(now())
TAB = 730; ACT = 662

print("Empty")
app = App(); shot("empty"); app.end()

do(SaveAlarm=alarm("Gym", 5, 50, 0b0010100)); do(SaveAlarm=alarm("Work", 6, 45, 31)); do(SaveAlarm=alarm("Weekend", 9, 0, 96))
app = App(); shot("few"); app.end()
do(SaveAlarm=alarm("Call the dentist", 13, 30)); do(SaveAlarm=alarm("Early flight", 4, 15, bedtime=480))
all = alarms()
do(ChangeDay=[all["Gym"]["id"], "2026-12-30", None]); do(ChangeDay=[all["Weekend"]["id"], "2027-01-02", [8, 15]]); do(SwitchAlarm=[all["Early flight"]["id"], False])
do(StartTimer={"name": "Bread", "length": 90 * 60000}); do(StartTimer={"name": "Tea", "length": 4 * 60000}); do(StartTimer={"name": "Laundry", "length": 48 * 60000})
do(PauseTimer=get()["timers"][2]["id"]); do(StartWatch=None)

print("Alarms")
for look, dark, twelve in [("dark", True, False), ("light", False, True)]:
    app = App(dark, twelve)
    shot(f"alarms-{look}")
    tap(130, ACT); shot(f"new-{look}")
    app.end()
    app = App(dark, twelve, "timers"); shot(f"timers-{look}")
    tap(130, ACT)
    for x, y in [(66, 377), (180, 377), (294, 377), (180, 629)]: tap(x, y, 0.1)
    shot(f"pad-{look}"); app.end()
    wait(1); do(Lap=None)
    app = App(dark, twelve, "watch"); do(Lap=None); shot(f"watch-{look}")
    app.end()
    app = App(dark, twelve); tap(316, ACT); shot(f"settings-{look}"); app.end()


def typed(text):
    subprocess.run(["wtype", "-s", "100", text, "-s", "100", "-k", "Return"], check=True); wait(0.4)


print("A new alarm")
app = App(); before = set(alarms())
tap(130, ACT); tap(120, 290, 0.8); shot("typing"); typed("Run")
tap(36, 460); tap(306, 400)
finger.drag(138, 640, 138, 504); wait(0.8)
tap(240, 650); shot("new-run"); tap(268, 737, 1)
shot("saved")
run = alarms().get("Run", {})
check("it is saved", run.get("days") == 1 and run.get("bedtime") == 360 and run.get("time") == [9, 1], run)
check("nothing else changed", set(alarms()) == before | {"Run"})

print("Only one day")
do(DeleteAlarm=run["id"]); wait(3)
tap(80, 423); shot("work"); tap(100, 457); shot("work-once")
finger.drag(240, 640, 240, 572); wait(0.8); tap(268, 737, 1)
check("changed", alarms()["Work"]["change"] == {"date": "2026-12-28", "to": [6, 46]}, alarms()["Work"])
wait(3); tap(80, 423); shot("work-again"); tap(310, 395); shot("work-skip"); tap(268, 737, 1); shot("skipped")
check("skipped", alarms()["Work"]["change"] == {"date": "2026-12-28", "to": None}, alarms()["Work"])
wait(3); tap(80, 423); tap(260, 457); tap(268, 737, 1)
check("as usual again", alarms()["Work"]["change"] is None and alarms()["Work"]["time"] == [6, 45], alarms()["Work"])
wait(3); tap(320, 423); check("off", wait(3, lambda: not alarms()["Work"]["on"]))
tap(320, 423); check("on", wait(3, lambda: alarms()["Work"]["on"]))
tap(80, 423); tap(320, 32, 1); shot("deleted"); check("deleted", "Work" not in alarms())
tap(260, 598, 1); check("back again", alarms().get("Work", {}).get("time") == [6, 45], alarms())
wait(3)

print("Timers")
tap(180, TAB, 0.6); check("the tab is kept", app.kept.read_text() == "timers")
tap(100, 200, 0.8); shot("timer-open")
shot("timers")
do(DeleteTimer=get()["timers"][0]["id"]); do(DeleteTimer=get()["timers"][0]["id"]); do(DeleteTimer=get()["timers"][0]["id"]); wait(0.5); shot("timers-none")
tap(130, ACT); tap(66, 490, 0.1); shot("pad-1"); tap(220, 737, 1)
timers = get()["timers"]; check("a timer", len(timers) == 1 and timers[0]["length"] in (4000, 1000, 7000), timers)
do(DeleteTimer=timers[0]["id"]); do(StartTimer={"name": "Eggs", "length": 3000})
wait(6, lambda: get()["ringing"]); shot("rings-in-app"); tap(268, ACT, 0.6); check("stopped in the app", not get()["ringing"])
shot("after")

print("Settings")
tap(316, ACT, 0.8); finger.drag(180, 600, 180, 300); subprocess.run(["true"])
shot("settings-2"); app.end()

print("Over the lock screen")
state["dark"] = state["locked"] = True; set_dark(True)
do(StartTimer={"name": "Pasta", "length": 13000}); wait(16, lambda: get()["ringing"]); wait(1.5); shot("ring-timer")
finger.drag(50, 704, 200, 704); wait(0.5); check("half the way isn't enough", get()["ringing"])
finger.move(50, 704); finger.press(True); wait(0.1); finger.move(120, 704); finger.move(190, 704); shot("ring-slide"); finger.press(False); wait(0.5)
finger.drag(50, 704, 350, 704); wait(1); check("slid", not get()["ringing"]); shot("ring-gone")
at = datetime.datetime.fromisoformat(now()) + datetime.timedelta(seconds=75)
do(SaveAlarm=alarm("Work", at.hour, at.minute)); state["dark"] = state["locked"] = True
check("rings", wait(90, lambda: get()["ringing"])); wait(1.5); shot("ring-alarm")
tap(180, 540, 1); check("snoozed", len(get()["snoozed"]) == 1 and not get()["ringing"])
app = App(); shot("snoozed"); tap(315, 60, 1); check("forgotten", not get()["snoozed"]); shot("forgotten")

print("Without the service")
service.end(True); wait(3); shot("gone"); app.end()

print("A stopwatch for hours")
kept = pathlib.Path(os.environ["XDG_STATE_HOME"], "click-clock/state.json"); old = json.loads(kept.read_text())
old["stopwatch"] = {"since": None, "before": 45296780, "laps": [44000000]}; kept.write_text(json.dumps(old))
service = Service(now()); check("it is still there", get()["stopwatch"]["before"] == 45296780, get()["stopwatch"])
app = App(tab="watch"); shot("watch-long"); app.end(); service.end()
print("\n" + (f"BAD: {bad}" if bad else "PASSED"))
