//! Notifications.
use click_clock_core::Kind;
use gio::{Cancellable, DBusCallFlags as Flags, DBusConnection, prelude::*};
use glib::{Variant, VariantDict};

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

/// What a notification is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum About {
    Ringing,
    /// The alarm, and when it rings.
    Ahead(u32, i64),
    Bedtime(u32, i64),
    /// Which, and when it was due.
    Missed(Kind, u32, i64),
    /// The state can't be saved.
    Trouble,
}

pub struct Notes {
    bus: DBusConnection,
    shown: Vec<(u32, About)>,
}

pub struct Text<'a> {
    pub title: &'a str,
    pub body: &'a str,
    /// Their ids and labels.
    pub buttons: &'a [(&'a str, &'a str)],
}

impl Notes {
    pub fn new(bus: DBusConnection) -> Self {
        Self { bus, shown: vec![] }
    }

    pub fn show(&mut self, about: About, text: &Text) {
        self.close(|other| *other == about);
        let urgent = about == About::Ringing;
        let hints = VariantDict::new(None);
        hints.insert("urgency", if urgent { 2u8 } else { 1u8 });
        hints.insert("desktop-entry", "io.github.solidsilver.ClickClock");
        if urgent {
            // Click Clock makes the sound and the vibration.
            hints.insert("suppress-sound", true);
            hints.insert("x-phosh-fb-profile", "silent");
            hints.insert("category", "x-gnome.alarm")
        }
        let mut buttons = vec!["default", "Open"];
        buttons.extend(text.buttons.iter().flat_map(|(id, label)| [*id, *label]));
        let of = [
            "Click Clock".to_variant(),
            0u32.to_variant(),
            "io.github.solidsilver.ClickClock".to_variant(),
            text.title.to_variant(),
            text.body.to_variant(),
            buttons.to_variant(),
            hints.end(),
            (if urgent { 0i32 } else { -1 }).to_variant(),
        ];
        let of = Variant::tuple_from_iter(of);
        let done =
            self.bus.call_sync(Some(NAME), PATH, NAME, "Notify", Some(&of), None, Flags::NONE, 2000, Cancellable::NONE);
        match done {
            Ok(got) => self.shown.extend(got.child_value(0).get().map(|id: u32| (id, about))),
            Err(e) => eprintln!("notification: {e}"),
        }
    }

    pub fn close(&mut self, which: impl Fn(&About) -> bool) {
        let (over, shown) = self.shown.drain(..).partition(|(_, about)| which(about));
        self.shown = shown;
        for (id, _) in Vec::<(u32, About)>::into_iter(over) {
            let of = (id,).to_variant();
            let none = Cancellable::NONE;
            self.bus.call(Some(NAME), PATH, NAME, "CloseNotification", Some(&of), None, Flags::NONE, 2000, none, |_| {})
        }
    }

    /// Calls `then` with the notification and the id of the button, or None if it was swiped away.
    pub fn watch(&self, then: impl Fn(u32, Option<String>) + 'static) -> gio::SignalSubscription {
        let flags = gio::DBusSignalFlags::NONE;
        self.bus.subscribe_to_signal(Some(NAME), Some(NAME), None, Some(PATH), None, flags, move |signal| {
            let Some(id) = signal.parameters.try_child_value(0).and_then(|id| id.get()) else { return };
            let second = signal.parameters.try_child_value(1);
            match signal.signal_name {
                "ActionInvoked" => then(id, second.and_then(|button| button.get())),
                // 2: by someone. Others are timeouts, and our own.
                "NotificationClosed" if second.and_then(|why| why.get()) == Some(2u32) => then(id, None),
                _ => {}
            }
        })
    }

    /// Removes it from the list, as it is gone or answered.
    pub fn take(&mut self, id: u32) -> Option<About> {
        let place = self.shown.iter().position(|(other, _)| *other == id)?;
        Some(self.shown.remove(place).1)
    }
}
