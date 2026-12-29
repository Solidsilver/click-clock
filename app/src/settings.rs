//! What is the same for all alarms and timers.
use crate::{
    App,
    parts::{self, block, choice, column, label},
    sounds,
};
use click_clock_ui::{
    adw::{self, prelude::*},
    core::{Command, Settings},
    gtk::{self, accessible::Property},
    look::ACCENTS,
    paint,
};
use std::{cell::RefCell, f64::consts::PI, rc::Rc};

pub fn button(app: &Rc<App>) -> gtk::Button {
    let button = parts::icon("click-clock-settings-symbolic", "Settings", &["big", "gear"]);
    let weak = Rc::downgrade(app);
    button.connect_clicked(move |_| {
        if let Some(app) = weak.upgrade() {
            open(&app)
        }
    });
    button
}

struct Now {
    app: Rc<App>,
    settings: RefCell<Settings>,
}

impl Now {
    fn change(&self, change: impl FnOnce(&mut Settings)) {
        change(&mut self.settings.borrow_mut());
        self.app.send(Command::Set(self.settings.borrow().clone()))
    }
}

type Number = fn(&mut Settings) -> &mut u16;

struct Step {
    title: &'static str,
    about: &'static str,
    number: Number,
    by: u16,
    from: u16,
    to: u16,
    says: fn(u16) -> String,
}

fn minutes(n: u16) -> String {
    format!("{n}\u{a0}min")
}

fn off(n: u16, unit: &str) -> String {
    if n == 0 { "Off".into() } else { format!("{n}\u{a0}{unit}") }
}

fn step(now: &Rc<Now>, step: Step) -> adw::ActionRow {
    let row = parts::row(step.title, step.about);
    let value = (step.says)(*(step.number)(&mut now.settings.borrow_mut()));
    let now = now.clone();
    parts::step(&row, &value, move |by| {
        let old = *(step.number)(&mut now.settings.borrow_mut());
        let new = if by > 0 { old + step.by } else { old.saturating_sub(step.by) }.clamp(step.from, step.to);
        if new != old {
            now.change(|settings| *(step.number)(settings) = new)
        }
        (step.says)(new)
    });
    row
}

fn accents(now: &Rc<Now>) -> gtk::ListBox {
    let list = parts::list();
    let accent = now.settings.borrow().accent.clone();
    let system = adw::SwitchRow::builder()
        .title("Same as the system")
        .subtitle("Follows GNOME’s accent color")
        .active(accent == "system")
        .build();
    list.append(&system);
    let grid = gtk::Grid::builder().column_homogeneous(true).row_spacing(4).build();
    let name = label("", &[]);
    let swatches: Rc<Vec<gtk::ToggleButton>> = Rc::new(
        (0..ACCENTS.len())
            .map(|n| {
                let area = gtk::DrawingArea::builder().content_width(48).content_height(48).build();
                let button = gtk::ToggleButton::builder().child(&area).css_classes(["swatch"]).build();
                button.set_halign(gtk::Align::Center);
                button.update_property(&[Property::Label(ACCENTS[n].1)]);
                let weak = button.downgrade();
                area.set_draw_func(move |area, c, width, height| {
                    let (x, y) = (f64::from(width) / 2., f64::from(height) / 2.);
                    paint::set(c, ACCENTS[n].2);
                    c.arc(x, y, 17., 0., 2. * PI);
                    let _ = c.fill();
                    if weak.upgrade().is_some_and(|button| button.is_active()) {
                        let ink = area.color();
                        c.set_source_rgb(ink.red().into(), ink.green().into(), ink.blue().into());
                        c.set_line_width(3.);
                        c.arc(x, y, 21.5, 0., 2. * PI);
                        let _ = c.stroke();
                    }
                });
                grid.attach(&button, n as i32 % 5, n as i32 / 5, 1, 1);
                button
            })
            .collect(),
    );
    for button in &swatches[1..] {
        button.set_group(Some(&swatches[0]))
    }
    let chosen = ACCENTS.iter().position(|(id, ..)| *id == accent).unwrap_or(0);
    swatches[chosen].set_active(true);
    name.set_text(ACCENTS[chosen].1);
    for (n, button) in swatches.iter().enumerate() {
        let (now, name) = (now.clone(), name.clone());
        button.connect_toggled(move |button| {
            if button.is_active() {
                name.set_text(ACCENTS[n].1);
                now.change(|settings| settings.accent = ACCENTS[n].0.into())
            }
        });
    }
    let all = column(8);
    all.append(&name);
    all.append(&grid);
    let set =
        [gtk::Box::set_margin_top, gtk::Box::set_margin_bottom, gtk::Box::set_margin_start, gtk::Box::set_margin_end];
    for set in set {
        set(&all, 12)
    }
    let own = gtk::ListBoxRow::builder().child(&all).activatable(false).focusable(false).build();
    own.set_visible(accent != "system");
    list.append(&own);
    let now = now.clone();
    system.connect_active_notify(move |system| {
        own.set_visible(!system.is_active());
        let chosen = swatches.iter().position(|button| button.is_active()).unwrap_or(0);
        let accent = if system.is_active() { "system" } else { ACCENTS[chosen].0 };
        now.change(|settings| settings.accent = accent.into())
    });
    list
}

fn open(app: &Rc<App>) {
    let Some(settings) = app.client.state().map(|state| state.settings.clone()) else { return };
    let now = Rc::new(Now { app: app.clone(), settings: RefCell::new(settings.clone()) });
    let all = column(0);
    let section = |title: &str, list: &gtk::ListBox| {
        all.append(&label(title, &["section"]));
        all.append(list)
    };

    let ringing = parts::list();
    let to = now.clone();
    let busy = choice(&["Banner", "Full screen"], settings.full_screen.into(), move |n| {
        to.change(|settings| settings.full_screen = n == 1)
    });
    ringing.append(&block("While you use the phone", &busy));
    let to = now.clone();
    let out = choice(&["Speaker only", "Headphones too"], settings.headphones.into(), move |n| {
        to.change(|settings| settings.headphones = n == 1)
    });
    ringing.append(&block("With headphones on, ring from", &out));
    ringing.append(&step(
        &now,
        Step {
            title: "Volume rise",
            about: "",
            number: |s| &mut s.rise,
            by: 10,
            from: 0,
            to: 120,
            says: |n| off(n, "s"),
        },
    ));
    let vibrate = adw::SwitchRow::builder().title("Vibrate").active(settings.vibrate).build();
    let to = now.clone();
    vibrate.connect_active_notify(move |row| to.change(|settings| settings.vibrate = row.is_active()));
    ringing.append(&vibrate);
    let to = now.clone();
    ringing.append(&sounds::row(app, "Timer sound", settings.timer_sound, move |sound| {
        to.change(|settings| settings.timer_sound = sound)
    }));
    section("Ringing", &ringing);

    let snooze = parts::list();
    for (title, about, number, from, to, says) in [
        ("Snooze for", "", (|s| &mut s.snooze) as Number, 1, 60, minutes as fn(u16) -> String),
        ("Stop ringing after", "", |s| &mut s.give_up, 1, 60, minutes),
        (
            "Snooze by itself",
            "If unanswered",
            |s| &mut s.again,
            0,
            10,
            |n| match n {
                0 => "Never".into(),
                1 => "Once".into(),
                n => format!("{n}\u{a0}times"),
            },
        ),
    ] {
        snooze.append(&step(&now, Step { title, about, number, by: 1, from, to, says }))
    }
    section("Snooze", &snooze);

    let before = parts::list();
    before.append(&step(
        &now,
        Step {
            title: "Notice",
            about: "With a skip button",
            number: |s| &mut s.notice,
            by: 5,
            from: 0,
            to: 120,
            says: |n| off(n, "min"),
        },
    ));
    section("Before an alarm", &before);
    section("Accent", &accents(&now));
    let (sheet, _) = sounds::sheet("Settings", &all);
    sheet.present(Some(&app.window))
}
