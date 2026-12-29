//! Wakes the phone, rings, and gives reminders. It keeps the state, and the app and the ringing screen only show it.
mod notes;
mod phone;
mod player;
mod sound;
mod store;
mod wake;

use click_clock_core::{Bell, Clock, Command, Event, Kind, Now, State, bus, words, words::Style};
use gio::prelude::*;
use glib::{ControlFlow, Variant};
use notes::{About, Notes, Text};
use phone::Phone;
use player::{Heard, Play, Player};
use std::{cell::RefCell, collections::HashMap, process::Child, rc::Rc, time::Duration, time::Instant};
use store::Store;
use wake::Wake;

/// The power button is good for this much silence.
const HUSH: Duration = Duration::from_secs(30);
/// The ringing screen comes before the light, so that the lock screen doesn't flash up.
const COVERED: Duration = Duration::from_millis(400);

/// The ringing screen has this long to end by itself.
const CLOSED: Duration = Duration::from_secs(2);

const ABOUT: &str = r#"<node>
  <interface name="io.github.solidsilver.ClickClock.Control">
    <method name="Get"><arg name="state" type="s" direction="out"/></method>
    <method name="Do"><arg name="command" type="s" direction="in"/></method>
    <method name="Preview"><arg name="sound" type="s" direction="in"/></method>
    <signal name="Changed"><arg name="state" type="s"/></signal>
  </interface>
  <interface name="io.github.solidsilver.ClickClock.Clock">
    <!-- When the next alarm rings, in seconds since 1970, snoozed ones included. 0: none -->
    <property name="NextAlarm" type="x" access="read"/>
    <property name="NextAlarmName" type="s" access="read"/>
    <!-- The running timers, the next one first: name, and when it rings -->
    <property name="Timers" type="a(sx)" access="read"/>
    <!-- Something rings now -->
    <property name="Ringing" type="b" access="read"/>
    <!-- Something rings now or within 10 seconds. The phone must not go back to sleep -->
    <property name="Soon" type="b" access="read"/>
  </interface>
</node>"#;

struct Service {
    clock: Clock,
    state: State,
    store: Store,
    wake: Wake,
    phone: Phone,
    notes: Notes,
    style: Option<gio::Settings>,
    /// What rings now.
    bell: Option<Bell>,
    player: Option<Player>,
    /// Counts what was played, so that what an old one says doesn't count.
    played: u32,
    hushed: Option<glib::SourceId>,
    since: Instant,
    screen: Option<Child>,
    /// The ringing screen ended although something rings.
    screen_failed: bool,
    /// Only the feedback service makes a sound now.
    sound_failed: bool,
    /// It was told that the state can't be saved.
    unsaved: bool,
    calls: Option<glib::SourceId>,
    told: HashMap<&'static str, Variant>,
    /// What the windows were told last.
    sent: String,
}

type Shared = Rc<RefCell<Service>>;

impl Service {
    fn style(&self) -> Style {
        Style { twelve: self.style.as_ref().is_some_and(|settings| settings.string("clock-format") == "12h") }
    }

    fn clock_values(&self, now: &Now) -> HashMap<&'static str, Variant> {
        let next = self.state.next_alarm(now);
        let mut timers: Vec<_> = self.state.timers.iter().filter(|timer| !timer.is_paused()).collect();
        timers.sort_by_key(|timer| timer.left(now));
        // Not from what is left, which would be another second now and then.
        let end = |timer: &click_clock_core::Timer| match timer.run {
            click_clock_core::Run::Until(end) => (end.wall + 500) / 1000,
            click_clock_core::Run::Paused(_) => 0,
        };
        let timers: Vec<_> = timers.into_iter().map(|timer| (timer.name.clone(), end(timer))).collect();
        HashMap::from([
            ("NextAlarm", next.map_or(0, |(at, _)| at / 1000).to_variant()),
            ("NextAlarmName", next.map_or("", |(_, name)| name).to_variant()),
            ("Timers", timers.to_variant()),
            ("Ringing", (!self.state.ringing.is_empty()).to_variant()),
            ("Soon", self.state.is_near(now).to_variant()),
        ])
    }

    fn tell(&mut self, now: &Now) {
        let values = self.clock_values(now);
        let changed: HashMap<_, _> = values
            .iter()
            .filter(|(name, value)| self.told.get(*name) != Some(value))
            .map(|(n, v)| (*n, v.clone()))
            .collect();
        if !changed.is_empty() {
            let of = (bus::CLOCK, changed, Vec::<String>::new()).to_variant();
            self.emit("org.freedesktop.DBus.Properties", "PropertiesChanged", &of);
            self.told = values
        }
        let state = serde_json::to_string(&State { checked: 0, ..self.state.clone() }).unwrap();
        if state != self.sent {
            self.emit(bus::CONTROL, "Changed", &(&state,).to_variant());
            self.sent = state
        }
    }

    fn emit(&self, interface: &str, signal: &str, of: &Variant) {
        if let Err(e) = self.phone.session.emit_signal(None, bus::PATH, interface, signal, Some(of)) {
            eprintln!("{signal}: {e}")
        }
    }

    fn remind(&mut self, event: &Event, now: &Now) {
        let style = self.style();
        let called = |name: &str, other: &str| if name.is_empty() { other.to_owned() } else { name.to_owned() };
        match event {
            Event::Rings(bell) => println!("rings: {:?} {}", bell.kind, bell.id),
            Event::Missed(bell) => {
                println!("missed: {:?} {}", bell.kind, bell.id);
                let kind = if bell.kind == Kind::Alarm { "alarm" } else { "timer" };
                let title =
                    if bell.name.is_empty() { format!("Missed {kind}") } else { format!("Missed: {}", bell.name) };
                let day = words::day(click_clock_core::time::local(bell.at, &now.zone).date(), now);
                let at = style.at(bell.at, &now.zone);
                let body = if day == "today" { format!("At {at}") } else { format!("On {day} at {at}") };
                self.notes.show(
                    About::Missed(bell.kind, bell.id, bell.at),
                    &Text { title: &title, body: &body, buttons: &[] },
                )
            }
            Event::Notice { alarm, name, ring } => {
                let title = format!("{} at {}", called(name, "Alarm"), style.at(ring.at, &now.zone));
                let skip = format!("Skip {}", words::day(ring.date, now));
                let repeats = self.state.alarm(*alarm).is_some_and(|alarm| alarm.repeats());
                let skip = if repeats { skip.as_str() } else { "Turn off" };
                let text = Text { title: &title, body: "The next alarm", buttons: &[("skip", skip), ("ok", "OK")] };
                self.notes.show(About::Ahead(*alarm, ring.at), &text)
            }
            Event::Bedtime { alarm, name, ring } => {
                let (wait, at) = (words::wait_text(ring.at - now.wall), style.at(ring.at, &now.zone));
                let body = format!("{wait} until {} at {at}", called(name, "the alarm"));
                let text = Text { title: "Time for bed", body: &body, buttons: &[] };
                self.notes.show(About::Bedtime(*alarm, ring.at), &text)
            }
        }
    }

    /// Whether it needs the whole screen, or a banner is enough.
    fn fills_screen(&self) -> bool {
        self.state.settings.full_screen || self.phone.dark || self.phone.is_locked() || !self.phone.shows_banners()
    }

    fn banner(&mut self) {
        let Some(bell) = &self.bell else { return };
        let zone = self.clock.now().zone;
        let at = self.style().at(bell.at, &zone);
        let snooze = format!("Snooze {} min", self.state.settings.snooze);
        let (title, body, snooze) = match bell.kind {
            Kind::Alarm => (if bell.name.is_empty() { "Alarm".into() } else { bell.name.clone() }, at, snooze.as_str()),
            Kind::Timer => {
                let title = if bell.name.is_empty() { "Timer".into() } else { bell.name.clone() };
                (format!("{title} is done"), words::length(bell.length), "+1 min")
            }
        };
        let text = Text { title: &title, body: &body, buttons: &[("snooze", snooze), ("stop", "Stop")] };
        self.notes.show(About::Ringing, &text)
    }

    /// As it should be while something rings.
    fn vibrate(&mut self) {
        if self.sound_failed || self.state.settings.vibrate {
            self.phone.vibrate(self.sound_failed)
        } else {
            self.phone.still()
        }
    }

    fn save(&mut self, state: &State) {
        match self.store.save(state) {
            Ok(()) => {
                if std::mem::take(&mut self.unsaved) {
                    self.notes.close(|about| *about == About::Trouble)
                }
            }
            Err(e) => {
                if !std::mem::replace(&mut self.unsaved, true) {
                    let body = format!("{e}. After a restart, the last changes would be gone.");
                    let text = Text { title: "Alarms can’t be saved", body: &body, buttons: &[] };
                    self.notes.show(About::Trouble, &text)
                }
            }
        }
    }

    fn silence(&mut self) {
        self.player = None;
        self.sound_failed = false;
        self.phone.still();
        for source in [self.hushed.take(), self.calls.take()].into_iter().flatten() {
            source.remove()
        }
    }
}

/// Starts the ringing screen. It shows what rings by itself, and ends when nothing does.
fn open_screen(shared: &Shared) {
    let mut service = shared.borrow_mut();
    if service.screen_failed || service.screen.is_some() {
        return;
    }
    let program = std::env::current_exe().map(|exe| exe.with_file_name("click-clock-ring"));
    match program.and_then(|program| std::process::Command::new(program).spawn()) {
        Ok(child) => {
            let id = child.id();
            let pid = glib::Pid(id as _);
            service.screen = Some(child);
            drop(service);
            let shared = shared.clone();
            glib::child_watch_add_local(pid, move |_, code| {
                let mut service = shared.borrow_mut();
                if service.screen.as_ref().is_none_or(|child| child.id() != id) {
                    // It was sent away.
                    return;
                }
                service.screen = None;
                if service.bell.is_some() {
                    eprintln!("the ringing screen ended: {code}");
                    service.screen_failed = true;
                    drop(service);
                    // Otherwise there would be no way to stop it.
                    display(&shared)
                }
            });
        }
        Err(e) => {
            eprintln!("click-clock-ring: {e}");
            service.screen_failed = true
        }
    }
}

/// Shows what rings, one way or the other.
fn display(shared: &Shared) {
    let service = shared.borrow();
    if service.bell.is_none() {
        return;
    }
    let (fills, dark, failed) = (service.fills_screen(), service.phone.dark, service.screen_failed);
    let open = service.screen.is_some();
    drop(service);
    if (fills || open) && !failed {
        open_screen(shared);
    }
    let mut service = shared.borrow_mut();
    if !(fills || open) || service.screen_failed {
        service.banner()
    } else {
        service.notes.close(|about| *about == About::Ringing)
    }
    drop(service);
    if dark {
        let shared = shared.clone();
        glib::timeout_add_local_once(COVERED, move || {
            let service = shared.borrow();
            if service.bell.is_some() {
                service.phone.light_up()
            }
        });
    }
}

fn play(shared: &Shared, bell: &Bell) {
    let mut service = shared.borrow_mut();
    service.silence();
    service.since = Instant::now();
    service.played += 1;
    let (played, settings) = (service.played, service.state.settings.clone());
    let (sender, heard) = async_channel::unbounded();
    // A timer is expected, so it needn't be gentle for long.
    let rise = if bell.kind == Kind::Alarm { settings.rise } else { settings.rise.min(5) };
    let play = Play { sound: bell.sound.clone(), rise, headphones: settings.headphones, preview: false };
    let call = service.phone.in_call();
    service.player = Some(Player::new(play, call, sender));
    service.vibrate();
    let weak = Rc::downgrade(shared);
    service.calls = Some(glib::timeout_add_seconds_local(2, move || {
        let Some(shared) = weak.upgrade() else { return ControlFlow::Break };
        let service = shared.borrow();
        if let Some(player) = &service.player {
            player.low(service.phone.in_call())
        }
        ControlFlow::Continue
    }));
    drop(service);
    let weak = Rc::downgrade(shared);
    glib::spawn_future_local(async move {
        loop {
            let news = heard.recv().await;
            let Some(shared) = weak.upgrade() else { return };
            if shared.borrow().played != played || shared.borrow().player.is_none() {
                return;
            }
            match news {
                Ok(Heard::VolumeKey) => run(&shared, Command::Snooze),
                other => {
                    let failed = !matches!(other, Ok(Heard::Playing));
                    let ended = other.is_err();
                    if let Ok(Heard::Failed(e)) = other {
                        eprintln!("sound: {e}")
                    }
                    let mut service = shared.borrow_mut();
                    if std::mem::replace(&mut service.sound_failed, failed) != failed && service.hushed.is_none() {
                        // The sound of the feedback service, better than none.
                        service.vibrate()
                    }
                    if ended {
                        return;
                    }
                }
            }
        }
    });
}

/// Call after everything that may have changed the state.
fn follow(shared: &Shared, events: &[Event]) {
    let mut service = shared.borrow_mut();
    let now = service.clock.now();
    let near = service.state.is_near(&now);
    let bell = service.state.ringing.first().cloned();
    let same = |a: &Bell, b: &Bell| (a.kind, a.id, a.at, a.again) == (b.kind, b.id, b.at, b.again);
    let new = match (&bell, &service.bell) {
        (Some(new), Some(old)) => !same(new, old),
        (new, old) => new.is_some() != old.is_some(),
    };
    if new {
        if service.bell.is_none()
            && !service.fills_screen()
            && let Some(mut early) = service.screen.take()
        {
            // The phone was unlocked in the last moment. A banner is enough then.
            let _ = early.kill();
        }
        service.bell = bell.clone();
        if bell.is_none() {
            let weak = Rc::downgrade(shared);
            glib::timeout_add_local_once(CLOSED, move || {
                let Some(shared) = weak.upgrade() else { return };
                let mut service = shared.borrow_mut();
                let near = service.state.is_near(&service.clock.now());
                if let Some(screen) = service.screen.as_mut().filter(|_| !near) {
                    eprintln!("the ringing screen hangs");
                    let _ = screen.kill();
                }
            });
            service.silence();
            service.screen_failed = false;
            service.notes.close(|about| *about == About::Ringing)
        }
    }
    // Before all that takes time, as the phone may just be on its way back to sleep. The clock on the dark screen decides
    // about that within 0.3 s, and the session can take longer to answer.
    service.tell(&now);
    service.phone.keep_awake(near);
    for event in events {
        service.remind(event, &now)
    }
    let state = service.state.clone();
    service.notes.close(|about| match about {
        About::Ahead(alarm, at) | About::Bedtime(alarm, at) => !state.is_ahead(*alarm, *at, &now),
        _ => false,
    });
    service.save(&state);
    // All that took a moment, and a timer that starts from an old one would be late.
    let due = state.due(&service.clock.now());
    service.wake.set(due);
    let ready = near && service.fills_screen();
    drop(service);
    if let Some(bell) = bell.filter(|_| new) {
        play(shared, &bell);
        display(shared)
    } else if ready {
        // It takes a moment to start.
        open_screen(shared)
    }
}

fn tick(shared: &Shared) {
    let mut service = shared.borrow_mut();
    let now = service.clock.now();
    let events = service.state.tick(&now);
    drop(service);
    follow(shared, &events)
}

fn try_run(shared: &Shared, command: Command) -> click_clock_core::Result {
    let mut service = shared.borrow_mut();
    let now = service.clock.now();
    let events = service.state.run(command, &now);
    drop(service);
    match events {
        Ok(events) => follow(shared, &events),
        Err(e) => {
            tick(shared);
            return Err(e);
        }
    }
    Ok(())
}

fn run(shared: &Shared, command: Command) {
    if let Err(e) = try_run(shared, command) {
        eprintln!("{e}")
    }
}

/// The screen went on or off. Off while something rings: someone pressed the power button for some peace.
fn screen_changed(shared: &Shared, dark: bool) {
    let mut service = shared.borrow_mut();
    service.phone.dark = dark;
    if !dark || service.bell.is_none() || service.since.elapsed() < Duration::from_secs(1) {
        return;
    }
    if let Some(player) = &service.player {
        player.hush(true)
    }
    service.phone.still();
    if let Some(old) = service.hushed.take() {
        old.remove()
    }
    let weak = Rc::downgrade(shared);
    service.hushed = Some(glib::timeout_add_local_once(HUSH, move || {
        let Some(shared) = weak.upgrade() else { return };
        let mut service = shared.borrow_mut();
        service.hushed = None;
        if let Some(player) = &service.player {
            player.hush(false)
        }
        if service.bell.is_some() {
            service.vibrate()
        }
        drop(service);
        display(&shared)
    }));
    drop(service);
    // The banner isn't enough any more.
    if shared.borrow().fills_screen() {
        open_screen(shared);
        shared.borrow_mut().notes.close(|about| *about == About::Ringing)
    }
}

fn answered(shared: &Shared, id: u32, button: Option<String>) {
    let about = shared.borrow_mut().notes.take(id);
    match (about, button.as_deref()) {
        (Some(About::Ringing), Some("stop")) => run(shared, Command::Stop),
        // Swiped away: not stopped, as that may not have been meant.
        (Some(About::Ringing), Some("snooze") | None) => run(shared, Command::Snooze),
        (Some(About::Ahead(alarm, at)), Some("skip")) => {
            let service = shared.borrow();
            let now = service.clock.now();
            let next = service.state.alarm(alarm).and_then(|alarm| alarm.next(now.wall, &now.zone));
            let repeats = service.state.alarm(alarm).is_some_and(|alarm| alarm.repeats());
            drop(service);
            if let Some(ring) = next.filter(|ring| ring.at == at) {
                let skip = Command::ChangeDay(alarm, ring.date, None);
                run(shared, if repeats { skip } else { Command::SwitchAlarm(alarm, false) })
            }
        }
        (Some(about), Some("default")) => {
            let program = std::env::current_exe().map(|exe| exe.with_file_name("click-clock"));
            match program.and_then(|program| std::process::Command::new(program).spawn()) {
                Ok(child) => drop(glib::child_watch_add_local(glib::Pid(child.id() as _), |_, _| {})),
                Err(e) => eprintln!("click-clock: {e}"),
            }
            if about == About::Ringing {
                shared.borrow_mut().banner()
            }
        }
        _ => {}
    }
}

fn serve(shared: &Shared) -> Result<(), glib::Error> {
    let about = gio::DBusNodeInfo::for_xml(ABOUT)?;
    let session = shared.borrow().phone.session.clone();
    for name in [bus::CONTROL, bus::CLOCK] {
        let (calls, values) = (shared.clone(), shared.clone());
        let interface = about.lookup_interface(name).unwrap();
        session
            .register_object(bus::PATH, &interface)
            .method_call(move |_, _, _, _, method, of, call| {
                let text = of.try_child_value(0).and_then(|text| text.get::<String>()).unwrap_or_default();
                let failed = |e: &str| glib::Error::new(gio::IOErrorEnum::Failed, e);
                match method {
                    "Get" => {
                        let state = serde_json::to_string(&calls.borrow().state).unwrap();
                        call.return_value(Some(&(state,).to_variant()))
                    }
                    "Do" => {
                        let done = serde_json::from_str(&text).map_err(|e| failed(&e.to_string()));
                        let done = done.and_then(|command| try_run(&calls, command).map_err(failed));
                        call.return_gerror_or_nothing(done)
                    }
                    _ => {
                        preview(&calls, text);
                        call.return_value(None)
                    }
                }
            })
            .property(move |_, _, _, _, name| {
                let service = values.borrow();
                service.clock_values(&service.clock.now()).remove(name).unwrap()
            })
            .build()?;
    }
    Ok(())
}

trait Answer {
    fn return_gerror_or_nothing(self, done: Result<(), glib::Error>);
}

impl Answer for gio::DBusMethodInvocation {
    fn return_gerror_or_nothing(self, done: Result<(), glib::Error>) {
        match done {
            Ok(()) => self.return_value(None),
            Err(e) => self.return_gerror(e),
        }
    }
}

/// Someone chooses a sound. An empty name ends it.
fn preview(shared: &Shared, sound: String) {
    let mut service = shared.borrow_mut();
    if service.bell.is_some() {
        return;
    }
    let play = Play { sound, rise: 0, headphones: true, preview: true };
    service.player = (!play.sound.is_empty()).then(|| Player::new(play, false, async_channel::unbounded().0))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let main = glib::MainLoop::new(None, false);
    let session = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)?;
    let (store, state) = Store::open();
    let schema = "org.gnome.desktop.interface";
    let found = gio::SettingsSchemaSource::default().and_then(|schemas| schemas.lookup(schema, true));
    let shared = Rc::new(RefCell::new(Service {
        clock: Clock::new(),
        state,
        store,
        wake: Wake::new()?,
        phone: Phone::new(session.clone()),
        notes: Notes::new(session.clone()),
        style: found.map(|_| gio::Settings::new(schema)),
        bell: None,
        player: None,
        played: 0,
        hushed: None,
        since: Instant::now(),
        screen: None,
        screen_failed: false,
        sound_failed: false,
        unsaved: false,
        calls: None,
        told: HashMap::new(),
        sent: String::new(),
    }));
    serve(&shared)?;
    for fd in shared.borrow().wake.fds() {
        let shared = shared.clone();
        glib_unix::unix_fd_add_local(fd, glib::IOCondition::IN | glib::IOCondition::ERR, move |_, _| {
            if shared.borrow().wake.read() {
                // The windows have to look at the clock again.
                shared.borrow_mut().sent.clear()
            }
            tick(&shared);
            ControlFlow::Continue
        });
    }
    let (screen, zone, answer) = (shared.clone(), shared.clone(), shared.clone());
    let service = shared.borrow();
    let _kept = (
        service.phone.watch_screen(move |dark| screen_changed(&screen, dark)),
        service.phone.watch_zone(move || {
            zone.borrow_mut().clock.read_zone();
            zone.borrow_mut().sent.clear();
            tick(&zone)
        }),
        service.notes.watch(move |id, button| answered(&answer, id, button)),
    );
    drop(service);
    // Only now, as whoever waits for the name wants everything to be there.
    let (quit, start) = (main.clone(), shared.clone());
    let flags = gio::BusNameOwnerFlags::NONE;
    let _name = gio::bus_own_name_on_connection(
        &session,
        bus::NAME,
        flags,
        // Not before, or two of them could ring.
        move |_, _| {
            tick(&start);
            if start.borrow().bell.is_none() {
                std::thread::spawn(player::put_back);
            }
        },
        move |_, name| {
            eprintln!("{name} is taken");
            quit.quit()
        },
    );
    main.run();
    Ok(())
}
