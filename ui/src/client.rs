//! The way to the service, which keeps everything.
use click_clock_core::{Clock, Command, Now, State, bus};
use gtk::{gio, glib, prelude::*};
use std::{
    cell::{OnceCell, Ref, RefCell},
    rc::Rc,
    time::Duration,
};

pub struct Client {
    session: gio::DBusConnection,
    clock: RefCell<Clock>,
    /// None until the service has answered.
    state: RefCell<Option<State>>,
    changed: OnceCell<Box<dyn Fn()>>,
    kept: RefCell<Vec<gio::SignalSubscription>>,
}

impl Client {
    /// `changed` is called for every change, and when the service comes or goes.
    pub fn new(session: gio::DBusConnection) -> Rc<Self> {
        Rc::new(Self {
            session,
            clock: RefCell::new(Clock::new()),
            state: RefCell::default(),
            changed: OnceCell::new(),
            kept: RefCell::default(),
        })
    }

    pub fn start(self: &Rc<Self>, changed: impl Fn() + 'static) {
        let _ = self.changed.set(Box::new(changed));
        let weak = Rc::downgrade(self);
        let flags = gio::DBusSignalFlags::NONE;
        let (name, path) = (Some(bus::NAME), Some(bus::PATH));
        self.kept.borrow_mut().push(self.session.subscribe_to_signal(
            name,
            Some(bus::CONTROL),
            Some("Changed"),
            path,
            None,
            flags,
            move |signal| {
                if let Some(client) = weak.upgrade() {
                    client.take(&signal.parameters.child_value(0).get::<String>().unwrap_or_default())
                }
            },
        ));
        let (here, gone) = (Rc::downgrade(self), Rc::downgrade(self));
        // It starts the service, if that is installed.
        let flags = gio::BusNameWatcherFlags::AUTO_START;
        gio::bus_watch_name_on_connection(
            &self.session,
            bus::NAME,
            flags,
            move |_, _, _| {
                if let Some(client) = here.upgrade() {
                    glib::spawn_future_local(async move { client.ask().await.ok() });
                }
            },
            move |_, _| {
                if let Some(client) = gone.upgrade() {
                    // It starts again by itself after a crash. Not worth a word if that is quick.
                    let old = client.state.take();
                    drop(old);
                    let client = client.clone();
                    glib::timeout_add_local_once(Duration::from_secs(2), move || client.tell());
                }
            },
        );
    }

    fn tell(&self) {
        if let Some(changed) = self.changed.get() {
            changed()
        }
    }

    fn take(&self, state: &str) {
        match serde_json::from_str(state) {
            Ok(state) => {
                self.clock.borrow_mut().read_zone();
                self.state.replace(Some(state));
                self.tell()
            }
            Err(e) => eprintln!("state: {e}"),
        }
    }

    async fn call(&self, method: &str, of: Option<glib::Variant>) -> Result<glib::Variant, glib::Error> {
        let flags = gio::DBusCallFlags::NONE;
        let name = Some(bus::NAME);
        self.session.call_future(name, bus::PATH, bus::CONTROL, method, of.as_ref(), None, flags, 5000).await
    }

    /// Gets everything again. Starts the service if it isn't running.
    pub async fn ask(&self) -> Result<(), String> {
        let got = self.call("Get", None).await.map_err(|e| {
            eprintln!("{e}");
            "It doesn’t start".to_owned()
        })?;
        self.take(&got.child_value(0).get::<String>().unwrap_or_default());
        Ok(())
    }

    pub fn state(&self) -> Option<Ref<'_, State>> {
        Ref::filter_map(self.state.borrow(), Option::as_ref).ok()
    }

    pub fn now(&self) -> Now {
        self.clock.borrow().now()
    }

    /// Asks the service to do it. `Err` has words for whoever asked.
    pub async fn run(&self, command: &Command) -> Result<(), String> {
        let of = (serde_json::to_string(command).unwrap(),).to_variant();
        self.call("Do", Some(of)).await.map(drop).map_err(|mut e| {
            gio::DBusError::strip_remote_error(&mut e);
            e.message().to_owned()
        })
    }

    /// Plays a sound for some seconds. An empty name ends it.
    pub fn preview(self: &Rc<Self>, sound: &str) {
        let (client, of) = (self.clone(), (sound,).to_variant());
        glib::spawn_future_local(async move {
            if let Err(e) = client.call("Preview", Some(of)).await {
                eprintln!("{e}")
            }
        });
    }
}
