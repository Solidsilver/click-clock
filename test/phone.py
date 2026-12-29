"""Stand-ins for the parts of the phone that Click Clock talks to, and what they were asked to do."""
import json, os, subprocess, time
import gi
gi.require_version("Gio", "2.0")
from gi.repository import Gio, GLib

session = Gio.bus_get_sync(Gio.BusType.SESSION)
system = Gio.bus_get_sync(Gio.BusType.SYSTEM)
log, state = [], {"dark": False, "locked": False, "call": 0, "notes": {}, "held": set(), "vibrates": None}
bad = []


def check(what, good, more=""):
    print(("ok: " if good else "BAD: ") + what + ("" if good else f" ({more})"), flush=True)
    if not good: bad.append(what)


def own(bus, name, path, xml, call, get=None):
    info = Gio.DBusNodeInfo.new_for_xml(f"<node>{xml}</node>")
    def called(_c, _s, _p, _i, method, of, invocation):
        invocation.return_value(call(method, of.unpack()))
    for interface in info.interfaces:
        bus.register_object(path, interface, called, (lambda _c, _s, _p, _i, name: get(name)) if get else None, None)
    Gio.bus_own_name_on_connection(bus, name, Gio.BusNameOwnerFlags.NONE, None, None)


def set_dark(dark):
    if dark != state["dark"]:
        state["dark"] = dark
        session.emit_signal(None, "/org/gnome/ScreenSaver", "org.gnome.ScreenSaver", "ActiveChanged", GLib.Variant("(b)", (dark,)))


def saver(method, of):
    if method == "GetActive": return GLib.Variant("(b)", (state["dark"],))
    log.append("light")
    set_dark(False)


def manager(method, of):
    if method == "Inhibit":
        state["held"].add(7); log.append(f"hold {of[3]}")
        return GLib.Variant("(u)", (7,))
    state["held"].discard(of[0]); log.append("let go")


def feedback(method, of):
    if method == "TriggerFeedback":
        state["vibrates"] = of[2]["profile"]
        return GLib.Variant("(u)", (3,))
    state["vibrates"] = None


def notifications(method, of):
    if method == "Notify":
        state["last"] = state.get("last", 0) + 1
        state["notes"][state["last"]] = {"title": of[3], "body": of[4], "buttons": of[5], "urgent": of[6]["urgency"] == 2}
        return GLib.Variant("(u)", (state["last"],))
    state["notes"].pop(of[0], None)


own(session, "org.gnome.ScreenSaver", "/org/gnome/ScreenSaver", """<interface name="org.gnome.ScreenSaver"><method name="GetActive"><arg type="b" direction="out"/></method>
<method name="FadeIn"/><signal name="ActiveChanged"><arg type="b"/></signal></interface>""", saver)
own(session, "org.gnome.SessionManager", "/org/gnome/SessionManager", """<interface name="org.gnome.SessionManager"><method name="Inhibit"><arg type="s" direction="in"/>
<arg type="u" direction="in"/><arg type="s" direction="in"/><arg type="u" direction="in"/><arg type="u" direction="out"/></method><method name="Uninhibit"><arg type="u" direction="in"/></method></interface>""", manager)
own(session, "org.sigxcpu.Feedback", "/org/sigxcpu/Feedback", """<interface name="org.sigxcpu.Feedback"><method name="TriggerFeedback"><arg type="s" direction="in"/><arg type="s" direction="in"/>
<arg type="a{sv}" direction="in"/><arg type="i" direction="in"/><arg type="u" direction="out"/></method><method name="EndFeedback"><arg type="u" direction="in"/></method></interface>""", feedback)
own(session, "org.freedesktop.Notifications", "/org/freedesktop/Notifications", """<interface name="org.freedesktop.Notifications"><method name="Notify"><arg type="s" direction="in"/><arg type="u" direction="in"/>
<arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="as" direction="in"/><arg type="a{sv}" direction="in"/><arg type="i" direction="in"/><arg type="u" direction="out"/></method>
<method name="CloseNotification"><arg type="u" direction="in"/></method></interface>""", notifications)
own(session, "org.mobian_project.CallAudio", "/org/mobian_project/CallAudio", '<interface name="org.mobian_project.CallAudio"><property name="AudioMode" type="u" access="read"/></interface>',
    lambda *_: None, lambda _: GLib.Variant("u", state["call"]))
own(system, "org.freedesktop.login1", "/org/freedesktop/login1/session/auto", '<interface name="org.freedesktop.login1.Session"><property name="LockedHint" type="b" access="read"/></interface>',
    lambda *_: None, lambda _: GLib.Variant("b", state["locked"]))


def wait(seconds, until=lambda: False):
    """Whether `until` came true."""
    end = time.monotonic() + seconds
    while time.monotonic() < end and not until():
        while GLib.MainContext.default().iteration(False): pass
        time.sleep(0.01)
    return until()


def call(method, of, reply):
    done = []
    session.call("io.github.solidsilver.ClickClock.Daemon", "/io/github/solidsilver/ClickClock/Daemon", "io.github.solidsilver.ClickClock.Control", method, of, None, 0, 5000, None, lambda bus, result: done.append(result))
    wait(5, lambda: done)
    return session.call_finish(done[0])


def do(**command):
    """do(Stop=None) or do(SaveAlarm={...})"""
    (name, of), = command.items()
    text = json.dumps(name if of is None else {name: of})
    call("Do", GLib.Variant("(s)", (text,)), None)


def get():
    return json.loads(call("Get", None, "(s)").unpack()[0])


def clock(name):
    done = []
    session.call("io.github.solidsilver.ClickClock.Daemon", "/io/github/solidsilver/ClickClock/Daemon", "org.freedesktop.DBus.Properties", "Get", GLib.Variant("(ss)", ("io.github.solidsilver.ClickClock.Clock", name)), None, 0, 5000, None,
                 lambda bus, result: done.append(result))
    wait(5, lambda: done)
    return session.call_finish(done[0]).unpack()[0]


def press(note, button):
    state["notes"].pop(note, None)
    session.emit_signal(None, "/org/freedesktop/Notifications", "org.freedesktop.Notifications", "ActionInvoked", GLib.Variant("(us)", (note, button)))


def notes(urgent=False):
    return {id: note for id, note in state["notes"].items() if note["urgent"] == urgent}


class Service:
    """click-clockd, at the time of day that is given."""
    def __init__(self, now):
        self.process = subprocess.Popen(["/tmp/click-clock/click-clockd"], env=dict(os.environ, CLICK_CLOCK_LOOK_NOW=now))
        up = lambda: session.call_sync("org.freedesktop.DBus", "/", "org.freedesktop.DBus", "NameHasOwner", GLib.Variant("(s)", ("io.github.solidsilver.ClickClock.Daemon",)), None, 0, 1000, None).unpack()[0]
        if not wait(5, up): raise SystemExit("click-clockd doesn't start")

    def end(self, kill=False):
        self.process.kill() if kill else self.process.terminate()
        self.process.wait()
        wait(0.3)


def alarm(name, hour, minute, days=0, **more):
    return dict({"id": 0, "time": [hour, minute], "name": name, "days": days, "sound": "beeps"}, **more)
