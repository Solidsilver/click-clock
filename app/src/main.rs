//! Click Clock: alarms, timers and a stopwatch. It only shows and asks: the service keeps everything and rings, with or without
//! this window.
mod alarms;
mod editor;
mod pad;
mod parts;
mod settings;
mod sounds;
mod timers;
mod watch;
mod wheel;

use click_clock_ui::{
    Client, adw,
    adw::prelude::*,
    core::{Command, Kind, words::Style},
    gtk::{self, gio, glib},
    look::{self, Palette},
};
use std::{
    cell::{Cell, OnceCell, RefCell},
    fs,
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

const TABS: [(&str, &str, &str); 3] = [
    ("alarms", "Alarms", "click-clock-bell-symbolic"),
    ("timers", "Timers", "click-clock-timer-symbolic"),
    ("watch", "Stopwatch", "click-clock-stopwatch-symbolic"),
];

/// What every page can use.
pub struct App {
    pub client: Rc<Client>,
    pub window: adw::ApplicationWindow,
    pub nav: adw::NavigationView,
    pub look: Cell<Palette>,
    pub style: Cell<Style>,
    toasts: adw::ToastOverlay,
    whole: gtk::Stack,
    pages: gtk::Stack,
    ringing: gtk::Box,
    rings: gtk::Label,
    snooze: gtk::Button,
    timer: RefCell<Option<glib::SourceId>>,
    /// Looks at the clock for the page above the tabs, if there is one.
    above: RefCell<Option<Box<dyn Fn()>>>,
    alarms: OnceCell<alarms::Page>,
    timers: OnceCell<timers::Page>,
    watch: OnceCell<watch::Page>,
}

impl App {
    /// For what the user asked for. Whether it was done.
    pub async fn run(&self, command: Command) -> bool {
        let done = self.client.run(&command).await;
        if let Err(e) = &done {
            self.say(e)
        }
        done.is_ok()
    }

    pub fn send(self: &Rc<Self>, command: Command) {
        let app = self.clone();
        glib::spawn_future_local(async move {
            if !app.run(command).await {
                // Switches go back.
                app.update()
            }
        });
    }

    pub fn say(&self, text: &str) {
        self.toast(adw::Toast::new(text))
    }

    pub fn toast(&self, toast: adw::Toast) {
        toast.set_use_markup(false);
        toast.set_timeout(3);
        self.toasts.dismiss_all();
        self.toasts.add_toast(toast)
    }

    /// Whatever was said was about the page before.
    pub fn push(self: &Rc<Self>, page: &adw::NavigationPage, look: impl Fn() + 'static) {
        self.toasts.dismiss_all();
        self.above.replace(Some(Box::new(look)));
        self.nav.push(page);
        self.beat()
    }

    fn tab(&self) -> String {
        self.pages.visible_child_name().unwrap_or_default().into()
    }

    /// Something changed.
    fn update(self: &Rc<Self>) {
        let dark = adw::StyleManager::default().is_dark();
        if dark {
            self.window.add_css_class("dark")
        } else {
            self.window.remove_css_class("dark")
        }
        let Some(state) = self.client.state() else {
            self.whole.set_visible_child_name("gone");
            return;
        };
        self.whole.set_visible_child_name("here");
        self.look.set(Palette::new(dark, &state.settings.accent));
        self.style.set(look::style());
        if let Some(bell) = state.ringing.first() {
            let (kind, wait) = match bell.kind {
                Kind::Alarm => ("Alarm", format!("Snooze {}\u{a0}min", state.settings.snooze)),
                Kind::Timer => ("Timer", "+1\u{a0}min".into()),
            };
            parts::set(&self.rings, &format!("{} rings", if bell.name.is_empty() { kind } else { &bell.name }));
            self.snooze.set_label(&wait)
        }
        self.ringing.set_visible(!state.ringing.is_empty());
        drop(state);
        if let Some(alarms) = self.alarms.get() {
            alarms.stale()
        }
        self.beat()
    }

    /// Shows what time it is, and comes back when that looks different.
    fn beat(self: &Rc<Self>) {
        if let Some(timer) = self.timer.take() {
            timer.remove()
        }
        if self.window.is_suspended() {
            return;
        }
        if let Some(look) = &*self.above.borrow() {
            look()
        }
        let Some(state) = self.client.state() else { return };
        let now = self.client.now();
        let quiet = state.ringing.is_empty();
        let wait = match self.tab().as_str() {
            "timers" => self.timers.get().map(|page| page.show(self, &state, &now, quiet)),
            "watch" => self.watch.get().map(|page| page.show(self, &state, &now, quiet)),
            _ => self.alarms.get().map(|page| page.show(self, &state, &now, quiet)),
        };
        // Under another page, the tabs only have to be right when they come back.
        let wait = if self.above.borrow().is_some() { 1000 } else { wait.unwrap_or(1000).clamp(20, 61_000) as u64 };
        let app = Rc::downgrade(self);
        let timer = glib::timeout_add_local_once(Duration::from_millis(wait), move || {
            if let Some(app) = app.upgrade() {
                app.timer.take();
                app.beat()
            }
        });
        self.timer.replace(Some(timer));
    }

    /// The time of day jumps or looks different, or the colors do.
    fn restyle(self: &Rc<Self>) {
        self.update();
        self.window.queue_draw()
    }
}

/// Where the last tab is kept.
fn kept() -> PathBuf {
    glib::user_state_dir().join("click-clock/tab")
}

fn tabs(pages: &gtk::Stack) -> adw::ToggleGroup {
    let group = adw::ToggleGroup::builder().css_classes(["tabs"]).homogeneous(true).build();
    for (name, title, icon) in TABS {
        let inside = parts::column(2);
        inside.set_valign(gtk::Align::Center);
        inside.append(&gtk::Image::from_icon_name(icon));
        inside.append(&gtk::Label::new(Some(title)));
        group.add(adw::Toggle::builder().name(name).child(&inside).build())
    }
    let last = fs::read_to_string(kept()).unwrap_or_default();
    let last = TABS.iter().find(|(name, ..)| *name == last.trim()).unwrap_or(&TABS[0]).0;
    group.set_active_name(Some(last));
    pages.set_visible_child_name(last);
    group
}

fn gone(app: &Rc<App>) -> gtk::Widget {
    let again = parts::big("Start it", "", true);
    again.set_halign(gtk::Align::Center);
    let page = adw::StatusPage::builder()
        .title("Nothing will ring")
        .description("The service of Click Clock isn’t running, so there are no alarms and no timers.")
        .child(&again)
        .build();
    let app = app.clone();
    again.connect_clicked(move |_| {
        let app = app.clone();
        glib::spawn_future_local(async move {
            if let Err(e) = app.client.ask().await {
                app.say(&e)
            }
        });
    });
    page.upcast()
}

fn build(program: &adw::Application) {
    if let Some(window) = program.active_window() {
        window.present();
        return;
    }
    look::load();
    let Some(session) = program.dbus_connection() else {
        eprintln!("No session bus");
        return;
    };
    let window = adw::ApplicationWindow::builder()
        .application(program)
        .title("Click Clock")
        .default_width(360)
        .default_height(740)
        .css_classes(["click-clock"])
        .build();
    let pages = gtk::Stack::builder().vexpand(true).hhomogeneous(true).build();
    let rings = gtk::Label::builder().css_classes(["heading-big"]).ellipsize(gtk::pango::EllipsizeMode::End).build();
    let (snooze, stop) = (parts::big("Snooze", "", false), parts::big("Stop", "", false));
    stop.add_css_class("rings");
    let ringing = parts::column(4);
    ringing.append(&rings);
    ringing.append(&parts::actions(&[&snooze, &stop]));
    let app = Rc::new(App {
        client: Client::new(session),
        nav: adw::NavigationView::new(),
        look: Cell::new(Palette::new(true, "gold")),
        style: Cell::default(),
        toasts: adw::ToastOverlay::new(),
        whole: gtk::Stack::new(),
        pages,
        ringing,
        rings,
        snooze,
        timer: RefCell::default(),
        above: RefCell::default(),
        alarms: OnceCell::new(),
        timers: OnceCell::new(),
        watch: OnceCell::new(),
        window,
    });
    for (button, command) in [(&app.snooze, Command::Snooze), (&stop, Command::Stop)] {
        let app = app.clone();
        button.connect_clicked(move |_| app.send(command.clone()));
    }

    let alarms = alarms::Page::new(&app);
    let timers = timers::Page::new(&app);
    let watch = watch::Page::new(&app);
    app.pages.add_named(&alarms.root, Some("alarms"));
    app.pages.add_named(&timers.root, Some("timers"));
    app.pages.add_named(&watch.root, Some("watch"));
    let _ = (app.alarms.set(alarms), app.timers.set(timers), app.watch.set(watch));

    let tabs = tabs(&app.pages);
    let switch = app.clone();
    tabs.connect_active_name_notify(move |tabs| {
        let Some(name) = tabs.active_name() else { return };
        switch.pages.set_visible_child_name(&name);
        switch.beat();
        let path = kept();
        let _ = path.parent().map(fs::create_dir_all);
        if let Err(e) = fs::write(&path, name.as_str()) {
            eprintln!("{}: {e}", path.display())
        }
    });
    let bottom = parts::column(8);
    bottom.append(&app.ringing);
    let around = parts::line(0);
    tabs.set_hexpand(true);
    around.append(&tabs);
    around.set_margin_start(16);
    around.set_margin_end(16);
    around.set_margin_bottom(12);
    bottom.append(&around);
    bottom.set_margin_top(8);
    let all = parts::column(0);
    all.append(&app.pages);
    all.append(&parts::clamp(&bottom));
    app.nav.add(&adw::NavigationPage::builder().title("Click Clock").child(&all).build());
    app.whole.add_named(&gtk::Box::default(), Some("wait"));
    app.whole.add_named(&app.nav, Some("here"));
    app.whole.add_named(&gone(&app), Some("gone"));
    app.toasts.set_child(Some(&app.whole));
    app.window.set_content(Some(&app.toasts));

    let back = app.clone();
    app.nav.connect_popped(move |_, _| {
        back.above.take();
        back.beat()
    });
    let changed = app.clone();
    app.client.start(move || changed.update());
    let manager = adw::StyleManager::default();
    let restyle = app.clone();
    manager.connect_dark_notify(move |_| restyle.restyle());
    let restyle = app.clone();
    manager.connect_accent_color_rgba_notify(move |_| restyle.restyle());
    let seen = app.clone();
    app.window.connect_suspended_notify(move |window| {
        if !window.is_suspended() {
            seen.update()
        }
    });
    app.update();
    app.whole.set_visible_child_name("wait");
    app.window.present()
}

fn main() -> glib::ExitCode {
    let program = adw::Application::builder().application_id("io.github.solidsilver.ClickClock").build();
    program.connect_activate(build);
    let quit = gio::ActionEntry::builder("quit").activate(|program: &adw::Application, _, _| program.quit()).build();
    program.add_action_entries([quit]);
    program.set_accels_for_action("app.quit", &["<Control>q"]);
    program.run()
}
