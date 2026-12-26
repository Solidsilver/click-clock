"""Uses the app like a thumb would, and takes pictures into target/look."""
import datetime, os, pathlib, subprocess, time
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
        kept = pathlib.Path(os.environ["XDG_STATE_HOME"], "epoch/tab")
        kept.parent.mkdir(parents=True, exist_ok=True); kept.write_text(tab)
        self.kept = kept
        env = dict(os.environ, EPOCH_LOOK_NOW=now(), ADW_DEBUG_COLOR_SCHEME="prefer-dark" if dark else "prefer-light", ADW_DISABLE_PORTAL="1")
        if twelve: env["EPOCH_LOOK_TWELVE"] = "1"
        self.process = subprocess.Popen(["/tmp/epoch/epoch"], env=env)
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

service.end()
print("\n" + (f"BAD: {bad}" if bad else "PASSED"))
