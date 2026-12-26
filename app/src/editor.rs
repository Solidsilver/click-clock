//! One alarm: every time, or only the next.
use crate::{
    App,
    parts::{self, column, label, line},
    sounds,
    wheel::{self, Wheel},
};
use epoch_ui::{
    adw::{self, prelude::*},
    core::{Alarm, Change, Command, Days, Now, jiff::civil::Date, time, words},
    gtk::{self, Align, accessible::Property, glib},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

struct Editor {
    app: Rc<App>,
    /// As it was. None: a new one.
    old: Option<Alarm>,
    /// With what was changed here, but not the time.
    alarm: RefCell<Alarm>,
    /// The day that can be different, of one that repeats.
    date: Option<Date>,
    /// It is about that day alone.
    only: Cell<bool>,
    skip: Cell<bool>,
    twelve: bool,
    hour: Wheel,
    minute: Wheel,
    half: Option<Wheel>,
    wheels: gtk::Overlay,
    when: gtk::Label,
    bedtime: adw::ActionRow,
}

/// Minutes: off, then from 6 to 11 hours.
fn bedtime(old: u16, by: i32) -> u16 {
    match (old, by > 0) {
        (0, true) => 360,
        (_, true) => (old + 30).min(660),
        (..=360, false) => 0,
        (_, false) => old - 30,
    }
}

fn hours(minutes: u16) -> String {
    match (minutes / 60, minutes % 60) {
        (0, 0) => "Off".into(),
        (hours, 0) => format!("{hours}\u{a0}h"),
        (hours, _) => format!("{hours}.5\u{a0}h"),
    }
}

impl Editor {
    fn time(&self) -> (i8, i8) {
        let hour = self.hour.value() as i8;
        let hour = match &self.half {
            // The first one is 12.
            Some(half) => hour + 12 * half.value() as i8,
            None => hour,
        };
        (hour, self.minute.value() as i8)
    }

    fn set_time(&self, (hour, minute): (i8, i8)) {
        self.hour.set(if self.twelve { hour % 12 } else { hour } as usize);
        self.minute.set(minute as usize);
        if let Some(half) = &self.half {
            half.set((hour / 12) as usize)
        }
    }

    /// The alarm as it would be, and when it rings then.
    fn draft(&self, now: &Now) -> (Alarm, Option<i64>) {
        let mut alarm = self.alarm.borrow().clone();
        if let Some(date) = self.date.filter(|_| self.only.get()) {
            alarm = self.old.clone().unwrap_or_default();
            alarm.on = true;
            let to = (!self.skip.get()).then(|| self.time());
            alarm.change = (to != Some(alarm.time)).then_some(Change { date, to });
            let at = match to {
                Some(to) => time::moment(date, to, &now.zone).filter(|at| *at > now.wall),
                None => alarm.next(now.wall, &now.zone).map(|ring| ring.at),
            };
            return (alarm, at);
        }
        alarm.time = self.time();
        (alarm.rang, alarm.rang_on) = (0, None);
        alarm.switch(true, now);
        let at = alarm.next(now.wall, &now.zone).map(|ring| ring.at);
        (alarm, at)
    }

    fn show(&self) {
        let now = self.app.client.now();
        let (alarm, at) = self.draft(&now);
        let text = match at {
            Some(at) if self.only.get() && self.skip.get() => {
                let day = words::day(time::local(at, &now.zone).date(), &now);
                format!("Next {day}, in {}", words::wait_text(at - now.wall))
            }
            Some(at) => format!("Rings in {}", words::wait_text(at - now.wall)),
            None => "That time has passed".into(),
        };
        parts::set(&self.when, &text);
        let about = match alarm.bedtime {
            0 => "Before this alarm".into(),
            before => {
                let (hour, minute) = self.time();
                let at = (i32::from(hour) * 60 + i32::from(minute) - i32::from(before)).rem_euclid(1440);
                format!("At {}", self.app.style.get().time(((at / 60) as i8, (at % 60) as i8)))
            }
        };
        if self.bedtime.subtitle().as_deref() != Some(&about) {
            self.bedtime.set_subtitle(&about)
        }
    }

    /// The wheels do nothing for a day without it.
    fn turnable(&self) {
        let on = !(self.only.get() && self.skip.get());
        self.wheels.set_sensitive(on);
        self.wheels.set_opacity(if on { 1. } else { 0.4 })
    }

    fn save(self: &Rc<Self>) {
        let now = self.app.client.now();
        let (alarm, at) = self.draft(&now);
        if at.is_none() {
            return self.app.say("That time has passed");
        }
        let says = self.when.text();
        let command = match (&self.old, self.date.filter(|_| self.only.get())) {
            (Some(old), Some(date)) => Command::ChangeDay(old.id, date, (!self.skip.get()).then(|| self.time())),
            _ => Command::SaveAlarm(alarm),
        };
        let app = self.app.clone();
        glib::spawn_future_local(async move {
            if app.run(command).await {
                app.nav.pop();
                app.say(&says)
            }
        });
    }
}

/// Puts a deleted alarm back.
async fn restore(app: &App, old: Alarm) {
    let mut new = old.clone();
    new.id = 0;
    if !app.run(Command::SaveAlarm(new)).await {
        return;
    }
    // The service told about it before it answered.
    let Some(id) = app.client.state().and_then(|state| state.alarms.iter().map(|alarm| alarm.id).max()) else { return };
    if !old.on {
        app.run(Command::SwitchAlarm(id, false)).await;
    } else if let Some(change) = old.change {
        app.run(Command::ChangeDay(id, change.date, change.to)).await;
    }
}

fn delete(app: &Rc<App>, old: Alarm) {
    let app = app.clone();
    glib::spawn_future_local(async move {
        if !app.run(Command::DeleteAlarm(old.id)).await {
            return;
        }
        app.nav.pop();
        let toast = adw::Toast::builder().title("Alarm deleted").button_label("Undo").build();
        let undo = app.clone();
        toast.connect_button_clicked(move |_| {
            let (app, old) = (undo.clone(), old.clone());
            glib::spawn_future_local(async move { restore(&app, old).await });
        });
        app.toast(toast)
    });
}

/// The day that can be changed, and the time then if it already is. Also for one that is off.
fn next_day(alarm: &Alarm, now: &Now) -> Option<(Date, Option<Change>)> {
    if !alarm.repeats() {
        return None;
    }
    let mut on = alarm.clone();
    if !on.on {
        on.switch(true, now)
    }
    let usual = on.next_usual(now.wall, &now.zone).map(|ring| ring.date);
    if let Some(change) = on.change {
        let comes = match change.to {
            Some(to) => time::moment(change.date, to, &now.zone).is_some_and(|at| at > now.wall),
            None => usual == Some(change.date),
        };
        if comes {
            return Some((change.date, Some(change)));
        }
    }
    usual.map(|date| (date, None))
}

pub fn open(app: &Rc<App>, old: Option<Alarm>) {
    let now = app.client.now();
    let next = old.as_ref().and_then(|alarm| next_day(alarm, &now));
    let change = next.and_then(|(_, change)| change);
    let alarm = old.clone().unwrap_or_else(|| Alarm { time: (7, 0), sound: "bell".into(), ..Alarm::default() });
    let (hour, minute) = change.and_then(|change| change.to).unwrap_or(alarm.time);

    let twelve = app.style.get().twelve;
    let numbers = |of: std::ops::Range<i8>| of.map(|n| n.to_string()).collect::<Vec<_>>();
    let hour_wheel = if twelve {
        let hours = (0..12).map(|n| if n == 0 { "12".into() } else { n.to_string() }).collect();
        Wheel::new("Hour", hours, hour as usize % 12, true, 1.)
    } else {
        Wheel::new("Hour", numbers(0..24), hour as usize, true, 1.)
    };
    let minutes = (0..60).map(|n| format!("{n:02}")).collect();
    let minute_wheel = Wheel::new("Minute", minutes, minute as usize, true, 0.);
    let half = twelve.then(|| Wheel::new("AM or PM", vec!["AM".into(), "PM".into()], hour as usize / 12, false, 0.5));
    let turning = line(4);
    turning.set_halign(Align::Center);
    let colon = label(":", &["digits", "colon"]);
    turning.append(&hour_wheel.area);
    turning.append(&colon);
    turning.append(&minute_wheel.area);
    if let Some(half) = &half {
        turning.append(&half.area)
    }
    let band = gtk::Box::builder().css_classes(["band"]).valign(Align::Center).build();
    band.set_height_request(wheel::ROW as i32);
    let ground = gtk::Box::builder().height_request(wheel::HEIGHT).orientation(gtk::Orientation::Vertical).build();
    band.set_vexpand(true);
    ground.append(&band);
    let wheels = gtk::Overlay::builder().child(&ground).vexpand(false).build();
    wheels.add_overlay(&turning);

    let editor = Rc::new(Editor {
        app: app.clone(),
        date: next.map(|(date, _)| date),
        only: Cell::new(change.is_some()),
        skip: Cell::new(change.is_some_and(|change| change.to.is_none())),
        twelve,
        hour: hour_wheel,
        minute: minute_wheel,
        half,
        wheels,
        when: gtk::Label::builder().css_classes(["mid"]).build(),
        bedtime: parts::row("Bedtime notice", ""),
        alarm: RefCell::new(alarm),
        old,
    });
    for wheel in [Some(&editor.hour), Some(&editor.minute), editor.half.as_ref()].into_iter().flatten() {
        let weak = Rc::downgrade(&editor);
        wheel.connect_changed(move || {
            if let Some(editor) = weak.upgrade() {
                editor.show()
            }
        })
    }

    // Every time
    let always = column(12);
    let name = adw::EntryRow::builder().title("Name").text(&editor.alarm.borrow().name).build();
    let weak = Rc::downgrade(&editor);
    name.connect_changed(move |name| {
        if let Some(editor) = weak.upgrade() {
            editor.alarm.borrow_mut().name = name.text().into()
        }
    });
    let list = parts::list();
    list.append(&name);
    let sound = editor.alarm.borrow().sound.clone();
    let weak = Rc::downgrade(&editor);
    list.append(&sounds::row(app, "Sound", sound, move |sound| {
        if let Some(editor) = weak.upgrade() {
            editor.alarm.borrow_mut().sound = sound
        }
    }));
    let weak = Rc::downgrade(&editor);
    let value = hours(editor.alarm.borrow().bedtime);
    parts::step(&editor.bedtime, &value, move |by| {
        let Some(editor) = weak.upgrade() else { return String::new() };
        let new = bedtime(editor.alarm.borrow().bedtime, by);
        editor.alarm.borrow_mut().bedtime = new;
        editor.show();
        hours(new)
    });
    list.append(&editor.bedtime);
    always.append(&list);
    let days = gtk::Box::builder().spacing(6).homogeneous(true).css_classes(["days"]).build();
    for day in words::DAYS {
        let long = words::weekday(day);
        let button = gtk::ToggleButton::builder().label(&long[..1]).active(editor.alarm.borrow().days.has(day)).build();
        button.update_property(&[Property::Label(long)]);
        let weak = Rc::downgrade(&editor);
        button.connect_toggled(move |button| {
            if let Some(editor) = weak.upgrade() {
                let mut days: Days = editor.alarm.borrow().days;
                days.set(day, button.is_active());
                editor.alarm.borrow_mut().days = days;
                editor.show()
            }
        });
        days.append(&button)
    }
    always.append(&days);

    // Only that day
    let day = editor.date.map(|date| words::day(date, &now)).unwrap_or_default();
    let once = parts::list();
    let skip = adw::SwitchRow::builder()
        .title(format!("Skip {day}"))
        .subtitle("The alarm stays on for later days")
        .active(editor.skip.get())
        .build();
    let weak = Rc::downgrade(&editor);
    skip.connect_active_notify(move |skip| {
        if let Some(editor) = weak.upgrade() {
            editor.skip.set(skip.is_active());
            editor.turnable();
            editor.show()
        }
    });
    once.append(&skip);
    once.set_valign(Align::End);
    let which = gtk::Stack::builder().vhomogeneous(false).build();
    which.add_named(&always, Some("always"));
    which.add_named(&once, Some("once"));
    which.set_visible_child_name(if editor.only.get() { "once" } else { "always" });

    let head = line(8);
    let title = match &editor.old {
        None => "New alarm",
        Some(old) if old.name.is_empty() => "Alarm",
        Some(old) => &old.name,
    };
    let title = label(title, &["heading-big"]);
    title.set_hexpand(true);
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    head.append(&title);
    if let Some(old) = editor.old.clone() {
        let button = gtk::Button::builder().label("Delete").css_classes(["delete"]).build();
        let weak = Rc::downgrade(app);
        button.connect_clicked(move |_| {
            if let Some(app) = weak.upgrade() {
                delete(&app, old.clone())
            }
        });
        head.append(&button)
    }
    head.set_height_request(64);
    head.set_margin_start(16);
    head.set_margin_end(4);

    let fixed = column(0);
    fixed.set_margin_start(16);
    fixed.set_margin_end(16);
    fixed.set_margin_bottom(14);
    if editor.date.is_some() {
        let (weak, shown) = (Rc::downgrade(&editor), which.clone());
        let names = [format!("Only {day}"), "Every time".to_owned()];
        let scope = parts::choice(&names.each_ref().map(String::as_str), u32::from(!editor.only.get()), move |n| {
            let Some(editor) = weak.upgrade() else { return };
            editor.only.set(n == 0);
            shown.set_visible_child_name(if n == 0 { "once" } else { "always" });
            // The time of the one day isn't that of the others.
            if n == 1
                && let Some(old) = editor.old.as_ref().filter(|_| change.is_some())
            {
                editor.set_time(old.time)
            }
            editor.turnable();
            editor.show()
        });
        scope.set_margin_top(12);
        fixed.append(&scope)
    }
    editor.wheels.set_margin_top(4);
    editor.wheels.set_margin_bottom(4);
    fixed.append(&editor.wheels);
    fixed.append(&editor.when);
    let (cancel, save) = (parts::big("Cancel", "", false), parts::big("Save", "", true));
    cancel.set_hexpand(false);
    let buttons = line(8);
    buttons.set_margin_top(10);
    buttons.append(&cancel);
    buttons.append(&save);
    fixed.append(&buttons);
    let all = column(0);
    all.append(&parts::clamp(&head));
    all.append(&parts::scroll(None, &which));
    all.append(&parts::clamp(&fixed));

    let page = adw::NavigationPage::builder().title("Alarm").child(&all).build();
    parts::typing(&name, &editor.wheels);
    editor.turnable();
    editor.show();
    let weak = Rc::downgrade(app);
    cancel.connect_clicked(move |_| {
        if let Some(app) = weak.upgrade() {
            app.nav.pop();
        }
    });
    // The page keeps the editor, and this button goes with the page.
    let own = editor.clone();
    save.connect_clicked(move |_| own.save());
    let weak = Rc::downgrade(&editor);
    glib::timeout_add_seconds_local(5, move || match weak.upgrade() {
        Some(editor) => {
            editor.show();
            glib::ControlFlow::Continue
        }
        None => glib::ControlFlow::Break,
    });
    page.connect_showing(move |_| {
        save.grab_focus();
    });
    let sounds = Rc::downgrade(app);
    page.connect_hidden(move |_| {
        if let Some(app) = sounds.upgrade() {
            app.client.preview("")
        }
    });
    app.push(&page)
}
