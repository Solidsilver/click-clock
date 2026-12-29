//! The first page: how long until something rings, the next 24 hours, and the alarms.
use crate::{
    App, editor,
    parts::{self, column, label, line},
    settings,
};
use click_clock_ui::{
    adw::prelude::*,
    core::{Alarm, Command, Kind, Now, State, words, words::Style},
    gtk::{self, Align, accessible::Property},
    paint,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub struct Page {
    pub root: gtk::Box,
    acts: gtk::Box,
    lead: gtk::Label,
    hero: gtk::Label,
    about: gtk::Label,
    /// Stops the alarm that rings again.
    forget: gtk::Button,
    forgets: Rc<Cell<u32>>,
    strip: gtk::DrawingArea,
    /// The minute it was drawn for.
    drawn: Cell<i64>,
    list: gtk::Box,
    rows: RefCell<Vec<Row>>,
}

struct Row {
    id: u32,
    root: gtk::Box,
    open: gtk::Button,
    digits: gtk::Label,
    half: gtk::Label,
    was: gtk::Label,
    name: gtk::Label,
    about: gtk::Label,
    switch: gtk::Switch,
    /// Its switch is being set to what the service says.
    setting: Rc<Cell<bool>>,
}

/// What an alarm does next, under its name.
fn about(alarm: &Alarm, state: &State, now: &Now, style: Style) -> String {
    if let Some(bell) = state.snoozed.iter().find(|bell| bell.kind == Kind::Alarm && bell.id == alarm.id) {
        return format!("Snoozed until {}", style.at(bell.until.wall, &now.zone));
    }
    let (next, usual) = (alarm.next(now.wall, &now.zone), alarm.next_usual(now.wall, &now.zone));
    match next {
        Some(next) if alarm.changed(next).is_some() => {
            format!("Only {}, then {} again", words::day(next.date, now), style.time(alarm.time))
        }
        Some(next) if alarm.change.is_some_and(|c| c.to.is_none() && usual.is_some_and(|u| u.date == c.date)) => {
            let usual = usual.map(|usual| words::day(usual.date, now)).unwrap_or_default();
            format!("Skips {usual}, next {}", words::day(next.date, now))
        }
        Some(next) if !alarm.repeats() => format!("Once, {}", words::day(next.date, now)),
        _ if alarm.repeats() => words::repeats(alarm.days),
        _ => "Once".into(),
    }
}

impl Row {
    fn new(app: &Rc<App>, id: u32) -> Self {
        let (digits, half, was) = (label("", &["digits"]), label("", &["half"]), label("", &["digits", "was"]));
        let time = line(4);
        for part in [&digits, &half, &was] {
            part.set_valign(Align::Baseline);
            time.append(part)
        }
        was.set_margin_start(6);
        let (name, about) = (label("", &["name"]), label("", &["mid", "small"]));
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        about.set_wrap(true);
        let inside = column(0);
        inside.append(&time);
        inside.append(&name);
        inside.append(&about);
        let open = gtk::Button::builder().child(&inside).hexpand(true).build();
        let switch = gtk::Switch::builder().valign(Align::Center).build();
        let root = line(12);
        root.set_css_classes(&["alarm"]);
        root.append(&open);
        root.append(&switch);
        let edit = Rc::downgrade(app);
        open.connect_clicked(move |_| {
            if let Some(app) = edit.upgrade() {
                let alarm = app.client.state().and_then(|state| state.alarm(id).cloned());
                editor::open(&app, alarm)
            }
        });
        let setting = Rc::new(Cell::new(false));
        let (sets, app) = (setting.clone(), Rc::downgrade(app));
        switch.connect_active_notify(move |switch| {
            if let Some(app) = app.upgrade().filter(|_| !sets.get()) {
                app.send(Command::SwitchAlarm(id, switch.is_active()))
            }
        });
        Self { id, root, open, digits, half, was, name, about, switch, setting }
    }

    fn show(&self, alarm: &Alarm, state: &State, now: &Now, style: Style) {
        let changed = alarm.next(now.wall, &now.zone).and_then(|ring| alarm.changed(ring));
        let (digits, half) = style.parts(changed.unwrap_or(alarm.time));
        parts::set(&self.digits, &digits);
        parts::set(&self.half, half);
        self.half.set_visible(!half.is_empty());
        self.was.set_visible(changed.is_some());
        parts::set(&self.was, &style.parts(alarm.time).0);
        let name = if alarm.name.is_empty() { "Alarm" } else { &alarm.name };
        parts::set(&self.name, name);
        let about = about(alarm, state, now, style);
        if self.about.text() != about {
            self.about.set_text(&about);
            let time = style.time(changed.unwrap_or(alarm.time));
            self.open.update_property(&[Property::Label(&format!("{time}, {name}. {about}"))])
        }
        self.switch.update_property(&[Property::Label(name)]);
        if alarm.on {
            self.root.remove_css_class("off")
        } else {
            self.root.add_css_class("off")
        }
        self.setting.set(true);
        self.switch.set_active(alarm.on);
        self.setting.set(false)
    }
}

impl Page {
    pub fn new(app: &Rc<App>) -> Self {
        let (lead, hero, about) = (label("", &["lead"]), label("", &["hero"]), label("", &["lead"]));
        about.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let words = column(0);
        words.set_hexpand(true);
        for part in [&lead, &hero, &about] {
            words.append(part)
        }
        let forget = gtk::Button::builder().label("Stop").css_classes(["soft"]).valign(Align::Center).build();
        let top = line(8);
        top.append(&words);
        top.append(&forget);
        top.set_margin_top(14);
        let strip = gtk::DrawingArea::builder()
            .content_height(74)
            .margin_top(14)
            .margin_bottom(6)
            .accessible_role(gtk::AccessibleRole::Img)
            .build();
        strip.update_property(&[Property::Label("The next 24 hours")]);
        let weak = Rc::downgrade(app);
        strip.set_draw_func(move |area, c, width, height| {
            let Some(app) = weak.upgrade() else { return };
            let Some(state) = app.client.state() else { return };
            let size = (f64::from(width), f64::from(height));
            let _ = paint::strip(c, area, size, &app.look.get(), &state, &app.client.now(), app.style.get());
        });
        let high = column(0);
        high.append(&top);
        high.append(&strip);
        let list = column(0);
        let root = column(0);
        root.append(&parts::scroll(Some(high.upcast_ref()), &list));
        let (add, gear) = (parts::big("New alarm", "click-clock-plus-symbolic", true), settings::button(app));
        let acts = parts::actions(&[&add, &gear]);
        root.append(&parts::clamp(&acts));
        let weak = Rc::downgrade(app);
        add.connect_clicked(move |_| {
            if let Some(app) = weak.upgrade() {
                editor::open(&app, None)
            }
        });
        let forgets = Rc::new(Cell::new(0));
        let (id, weak) = (forgets.clone(), Rc::downgrade(app));
        forget.connect_clicked(move |_| {
            if let Some(app) = weak.upgrade() {
                app.send(Command::ForgetSnooze(id.get()))
            }
        });
        Self {
            root,
            acts,
            lead,
            hero,
            about,
            forget,
            forgets,
            strip,
            drawn: Cell::default(),
            list,
            rows: RefCell::default(),
        }
    }

    pub fn show(&self, app: &Rc<App>, state: &State, now: &Now, quiet: bool) -> i64 {
        let style = app.style.get();
        self.acts.set_visible(quiet);
        let next = state.next_alarm(now);
        let snoozed = next.as_ref().and_then(|(at, _)| state.snoozed.iter().find(|bell| bell.until.wall == *at));
        self.forget.set_visible(snoozed.is_some());
        if let Some(bell) = snoozed {
            self.forgets.set(bell.id)
        }
        match next {
            Some((at, name)) => {
                parts::set(&self.lead, if snoozed.is_some() { "Rings again in" } else { "Rings in" });
                let wait: String = words::wait(at - now.wall)
                    .iter()
                    .map(|(number, unit)| {
                        format!("{number}<span size=\"18432\" letter_spacing=\"0\"> {unit}</span><span size=\"9000\">  </span>")
                    })
                    .collect();
                self.hero.add_css_class("digits");
                if self.hero.label() != wait {
                    self.hero.set_markup(&wait)
                }
                let day = words::day(click_clock_ui::core::time::local(at, &now.zone).date(), now);
                let name = if name.is_empty() { "Alarm" } else { name };
                parts::set(&self.about, &format!("{name}, {day} {}", style.at(at, &now.zone)))
            }
            None => {
                parts::set(&self.lead, "Nothing will ring");
                self.hero.remove_css_class("digits");
                parts::set(&self.hero, "No alarm");
                parts::set(&self.about, if state.alarms.is_empty() { "Add one" } else { "Turn one on, or add one" })
            }
        }
        self.rows(app, state, now);
        if self.drawn.replace(now.wall / 60_000) != now.wall / 60_000 {
            self.strip.queue_draw()
        }
        // Snoozed ones don't ring on a full minute.
        if snoozed.is_some() { 1000 } else { 60_000 - now.wall % 60_000 + 505 }
    }

    fn rows(&self, app: &Rc<App>, state: &State, now: &Now) {
        let mut alarms: Vec<_> = state.alarms.iter().collect();
        alarms.sort_by_key(|alarm| (alarm.time, alarm.id));
        let mut rows = self.rows.borrow_mut();
        if !rows.iter().map(|row| row.id).eq(alarms.iter().map(|alarm| alarm.id)) {
            let mut old = std::mem::take(&mut *rows);
            let mut before: Option<gtk::Box> = None;
            for alarm in &alarms {
                let row = match old.iter().position(|row| row.id == alarm.id) {
                    Some(n) => old.remove(n),
                    None => {
                        let row = Row::new(app, alarm.id);
                        self.list.append(&row.root);
                        row
                    }
                };
                self.list.reorder_child_after(&row.root, before.as_ref());
                before = Some(row.root.clone());
                rows.push(row)
            }
            for row in old {
                self.list.remove(&row.root)
            }
        }
        for (row, alarm) in rows.iter().zip(alarms) {
            row.show(alarm, state, now, app.style.get())
        }
    }

    /// Whatever it shows may be different now.
    pub fn stale(&self) {
        self.drawn.set(0)
    }
}
