//! What the phone shows while something rings: over everything, the lock screen too. The service starts it a bit before,
//! and it ends by itself.
mod slide;

use click_clock_ui::{
    Client, adw,
    adw::prelude::*,
    core::{Bell, Command, Kind, words},
    gtk::{self, Align, Orientation, gio, glib},
    look::{self, Palette},
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use slide::Slide;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

struct Ring {
    window: gtk::Window,
    client: Rc<Client>,
    what: gtk::Label,
    digits: gtk::Label,
    about: gtk::Label,
    snooze: gtk::Label,
    until: gtk::Label,
    slide: Slide,
    /// What it shows: a slide only counts for that.
    shown: RefCell<Option<(Kind, u32, i64, u16)>>,
    /// It took the answer, and waits for the service.
    answered: Cell<bool>,
    main: glib::MainLoop,
}

fn label(class: &str) -> gtk::Label {
    gtk::Label::builder().css_classes([class]).justify(gtk::Justification::Center).build()
}

impl Ring {
    fn new(client: Rc<Client>, main: glib::MainLoop) -> Rc<Self> {
        let window = gtk::Window::builder().css_classes(["click-clock", "dark", "ring"]).build();
        window.init_layer_shell();
        window.set_namespace(Some("click-clock-ring"));
        window.set_layer(Layer::Overlay);
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            window.set_anchor(edge, true)
        }
        window.set_exclusive_zone(-1);
        // The power button stays Phosh's.
        window.set_keyboard_mode(KeyboardMode::None);

        let (what, digits, about) = (label("what"), label("digits"), label("lead"));
        what.set_ellipsize(pango_end());
        let (snooze, until) = (label("name"), label("small"));
        let inside = gtk::Box::builder().orientation(Orientation::Vertical).valign(Align::Center).build();
        inside.append(&snooze);
        inside.append(&until);
        let button = gtk::Button::builder().child(&inside).css_classes(["snooze"]).build();
        let slide = Slide::new();
        let all = gtk::Box::builder().orientation(Orientation::Vertical).build();
        all.set_margin_start(16);
        all.set_margin_end(16);
        all.set_margin_top(92);
        all.set_margin_bottom(34);
        for part in [&what, &digits, &about] {
            all.append(part)
        }
        all.append(&gtk::Box::builder().vexpand(true).build());
        all.append(&button);
        slide.area.set_margin_top(14);
        all.append(&slide.area);
        let clamp = adw::Clamp::builder().maximum_size(480).child(&all).build();
        window.set_child(Some(&clamp));

        let ring = Rc::new(Self {
            window,
            client,
            what,
            digits,
            about,
            snooze,
            until,
            slide,
            shown: RefCell::default(),
            answered: Cell::new(false),
            main,
        });
        let weak = Rc::downgrade(&ring);
        button.connect_clicked(move |_| {
            if let Some(ring) = weak.upgrade() {
                ring.answer(Command::Snooze)
            }
        });
        let weak = Rc::downgrade(&ring);
        ring.slide.connect_done(move || {
            if let Some(ring) = weak.upgrade() {
                ring.answer(Command::Stop)
            }
        });
        ring
    }

    fn answer(self: &Rc<Self>, command: Command) {
        if self.answered.replace(true) {
            return;
        }
        let ring = self.clone();
        glib::spawn_future_local(async move {
            if let Err(e) = ring.client.run(&command).await {
                eprintln!("{e}");
                ring.slide.back()
            }
            ring.answered.set(false)
        });
    }

    fn show(&self, bell: &Bell, settings: &click_clock_ui::core::Settings) {
        let (now, style) = (self.client.now(), look::style());
        self.slide.look(Palette::new(true, &settings.accent));
        let name = |other: &str| if bell.name.is_empty() { other.to_owned() } else { bell.name.clone() };
        match bell.kind {
            Kind::Alarm => {
                let time = now.local();
                let (digits, half) = style.parts((time.hour(), time.minute()));
                let size = if digits.len() > 4 { 94 } else { 116 };
                self.what.set_text(&name("Alarm"));
                self.digits.set_markup(&format!("<span size=\"{}\">{digits}</span>", size * 768));
                let date = words::date(now.wall, &now.zone);
                self.about.set_text(&if half.is_empty() { date } else { format!("{half}, {date}") });
                let wait = i64::from(settings.snooze);
                self.snooze.set_text("Snooze");
                let until = style.at(now.wall + wait * 60_000, &now.zone);
                self.until.set_text(&format!("{wait}\u{a0}min, until {until}"))
            }
            Kind::Timer => {
                self.what.set_text(&format!("{} is done", name("Timer")));
                self.digits.set_markup(&format!("<span size=\"{}\">0:00</span>", 116 * 768));
                self.about.set_text(&format!(
                    "{}, done at {}",
                    words::length(bell.length),
                    style.at(bell.at, &now.zone)
                ));
                self.snooze.set_text("+1\u{a0}min");
                self.until.set_text("Then it rings again")
            }
        }
    }

    /// Whether to go on.
    fn follow(&self) -> bool {
        let Some(state) = self.client.state() else {
            // The service starts again after a crash, and then this too.
            self.window.set_visible(false);
            return false;
        };
        match state.ringing.first() {
            Some(bell) => {
                let shown = Some((bell.kind, bell.id, bell.at, bell.again));
                if self.shown.replace(shown) != shown {
                    self.slide.back()
                }
                self.show(bell, &state.settings);
                if !self.window.is_visible() {
                    self.window.present()
                }
                true
            }
            None => {
                self.window.set_visible(false);
                self.slide.back();
                state.is_near(&self.client.now())
            }
        }
    }
}

fn pango_end() -> gtk::pango::EllipsizeMode {
    gtk::pango::EllipsizeMode::End
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    adw::init()?;
    look::load();
    adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);
    let main = glib::MainLoop::new(None, false);
    let client = Client::new(gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)?);
    let ring = Ring::new(client.clone(), main.clone());
    let follow = ring.clone();
    client.start(move || {
        if !follow.follow() {
            follow.main.quit()
        }
    });
    // The minute changes, and what should have rung may have been stopped before.
    let follow = ring.clone();
    glib::timeout_add_local(Duration::from_secs(1), move || {
        if follow.client.state().is_some() && !follow.follow() {
            follow.main.quit()
        }
        glib::ControlFlow::Continue
    });
    main.run();
    Ok(())
}
