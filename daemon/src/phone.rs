//! What the rest of the phone does and is asked to do.
use gio::{Cancellable, DBusCallFlags as Flags, DBusConnection, prelude::*};
use glib::{Variant, VariantDict};

const SAVER: [&str; 3] = ["org.gnome.ScreenSaver", "/org/gnome/ScreenSaver", "org.gnome.ScreenSaver"];
const SESSION: [&str; 3] = ["org.gnome.SessionManager", "/org/gnome/SessionManager", "org.gnome.SessionManager"];
const LOGIN: [&str; 3] =
    ["org.freedesktop.login1", "/org/freedesktop/login1/session/auto", "org.freedesktop.login1.Session"];
const FEEDBACK: [&str; 3] = ["org.sigxcpu.Feedback", "/org/sigxcpu/Feedback", "org.sigxcpu.Feedback"];
/// feedbackd lets only listed programs vibrate while the phone is silent. This is the alert slider's name, which our own
/// programs share.
const FEEDBACK_NAME: &str = "org.sigxcpu.FbdAlertSlider";
const CALLS: [&str; 3] =
    ["org.mobian_project.CallAudio", "/org/mobian_project/CallAudio", "org.mobian_project.CallAudio"];
const BANNERS: &str = "org.gnome.desktop.notifications";

pub struct Phone {
    pub session: DBusConnection,
    system: Option<DBusConnection>,
    /// What keeps GNOME from sleeping and from turning the screen off.
    hold: Option<u32>,
    feedback: Option<u32>,
    banners: Option<gio::Settings>,
    pub dark: bool,
}

fn call(bus: &DBusConnection, to: [&str; 3], method: &str, of: Option<&Variant>) -> Result<Variant, glib::Error> {
    bus.call_sync(Some(to[0]), to[1], to[2], method, of, None, Flags::NONE, 2000, Cancellable::NONE)
}

fn property(bus: &DBusConnection, of: [&str; 3], name: &str) -> Option<Variant> {
    let to = [of[0], of[1], "org.freedesktop.DBus.Properties"];
    // Not started only for this question.
    let arguments = (of[2], name).to_variant();
    let flags = Flags::NO_AUTO_START;
    let got = bus.call_sync(Some(to[0]), to[1], to[2], "Get", Some(&arguments), None, flags, 1000, Cancellable::NONE);
    got.ok()?.child_value(0).as_variant()
}

impl Phone {
    pub fn new(session: DBusConnection) -> Self {
        let system = gio::bus_get_sync(gio::BusType::System, Cancellable::NONE).map_err(|e| eprintln!("{e}")).ok();
        let found = gio::SettingsSchemaSource::default().and_then(|schemas| schemas.lookup(BANNERS, true));
        let banners = found.map(|_| gio::Settings::new(BANNERS));
        let dark = call(&session, SAVER, "GetActive", None).ok().and_then(|got| got.child_value(0).get());
        Self { session, system, hold: None, feedback: None, banners, dark: dark.unwrap_or(false) }
    }

    /// Calls `then` with whether the screen is dark now.
    pub fn watch_screen(&self, then: impl Fn(bool) + 'static) -> gio::SignalSubscription {
        let flags = gio::DBusSignalFlags::NONE;
        self.session.subscribe_to_signal(
            Some(SAVER[0]),
            Some(SAVER[2]),
            Some("ActiveChanged"),
            None,
            None,
            flags,
            move |signal| {
                if let Some(dark) = signal.parameters.child_value(0).get() {
                    then(dark)
                }
            },
        )
    }

    /// Calls `then` when the time zone changes.
    pub fn watch_zone(&self, then: impl Fn() + 'static) -> Option<gio::SignalSubscription> {
        let (name, path) = ("org.freedesktop.timedate1", "/org/freedesktop/timedate1");
        let flags = gio::DBusSignalFlags::NONE;
        let properties = "org.freedesktop.DBus.Properties";
        let system = self.system.as_ref()?;
        Some(system.subscribe_to_signal(Some(name), Some(properties), None, Some(path), None, flags, move |_| then()))
    }

    /// Neither sleep nor a screen that turns itself off.
    pub fn keep_awake(&mut self, awake: bool) {
        match (awake, self.hold) {
            (true, None) => {
                // 4: sleep, 8: idle
                let of = ("io.github.solidsilver.ClickClock", 0u32, "An alarm", 12u32).to_variant();
                match call(&self.session, SESSION, "Inhibit", Some(&of)) {
                    Ok(got) => self.hold = got.child_value(0).get(),
                    Err(e) => eprintln!("can't keep the phone awake: {e}"),
                }
            }
            (false, Some(hold)) => {
                self.hold = None;
                if let Err(e) = call(&self.session, SESSION, "Uninhibit", Some(&(hold,).to_variant())) {
                    eprintln!("Uninhibit: {e}")
                }
            }
            _ => {}
        }
    }

    pub fn light_up(&self) {
        let lit = call(&self.session, SAVER, "FadeIn", None)
            .or_else(|_| call(&self.session, SAVER, "SetActive", Some(&(false,).to_variant())));
        if let Err(e) = lit {
            eprintln!("screen: {e}")
        }
    }

    pub fn is_locked(&self) -> bool {
        let hint = self.system.as_ref().and_then(|system| property(system, LOGIN, "LockedHint"));
        hint.and_then(|hint| hint.get()).unwrap_or(false)
    }

    /// Not in Do Not Disturb. Phosh then hides the urgent ones too.
    pub fn shows_banners(&self) -> bool {
        self.banners.as_ref().is_none_or(|settings| settings.boolean("show-banners"))
    }

    pub fn in_call(&self) -> bool {
        property(&self.session, CALLS, "AudioMode").and_then(|mode| mode.get::<u32>()) == Some(1)
    }

    /// Over and over. With `sound` if there is no other way to make one.
    pub fn vibrate(&mut self, sound: bool) {
        self.still();
        let hints = VariantDict::new(None);
        hints.insert("important", true);
        hints.insert("profile", if sound { "full" } else { "quiet" });
        let of = [FEEDBACK_NAME.to_variant(), "alarm-clock-elapsed".to_variant(), hints.end(), 0i32.to_variant()];
        match call(&self.session, FEEDBACK, "TriggerFeedback", Some(&Variant::tuple_from_iter(of))) {
            Ok(got) => self.feedback = got.child_value(0).get(),
            Err(e) => eprintln!("vibration: {e}"),
        }
    }

    pub fn still(&mut self) {
        if let Some(id) = self.feedback.take() {
            let _ = call(&self.session, FEEDBACK, "EndFeedback", Some(&(id,).to_variant()));
        }
    }
}
