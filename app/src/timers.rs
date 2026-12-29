//! The timers as bars that get shorter, and lengths that were used before.
use crate::{
    App, pad,
    parts::{self, column, label, line},
    settings,
};
use click_clock_ui::{
    adw::prelude::*,
    core::{Command, Now, Run, State, Timer, Used, words},
    gtk::{self, accessible::Property},
    paint,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub struct Page {
    pub root: gtk::Box,
    acts: gtk::Box,
    list: gtk::Box,
    rows: RefCell<Vec<Row>>,
    /// Which one shows its buttons.
    open: Rc<Cell<u32>>,
    again: gtk::Label,
    chips: gtk::Grid,
    used: RefCell<Vec<Used>>,
}

#[derive(Clone, Default, PartialEq)]
struct Shown {
    name: String,
    until: String,
    left: String,
    part: f64,
    paused: bool,
}

struct Row {
    id: u32,
    root: gtk::Box,
    bar: gtk::Button,
    area: gtk::DrawingArea,
    pause: gtk::Button,
    more: gtk::Revealer,
    shown: Rc<RefCell<Shown>>,
}

impl Row {
    fn new(app: &Rc<App>, id: u32, open: &Rc<Cell<u32>>) -> Self {
        let shown = Rc::new(RefCell::new(Shown::default()));
        let area = gtk::DrawingArea::builder().content_height(96).hexpand(true).build();
        let (drawn, weak) = (shown.clone(), Rc::downgrade(app));
        area.set_draw_func(move |area, c, width, height| {
            let Some(app) = weak.upgrade() else { return };
            let shown = drawn.borrow();
            let bar = paint::Bar {
                name: &shown.name,
                until: &shown.until,
                left: &shown.left,
                part: shown.part,
                paused: shown.paused,
            };
            let _ = paint::bar(c, area, (f64::from(width), f64::from(height)), &app.look.get(), &bar);
        });
        let bar = gtk::Button::builder().child(&area).css_classes(["bar"]).build();
        let pause = parts::icon("click-clock-pause-symbolic", "Pause", &["soft", "pause"]);
        let top = line(8);
        top.append(&bar);
        top.append(&pause);
        let acts = line(8);
        acts.set_homogeneous(true);
        acts.set_margin_top(8);
        let commands = [
            ("+1\u{a0}min", Command::ExtendTimer(id, 60_000)),
            ("Restart", Command::RestartTimer(id)),
            ("Delete", Command::DeleteTimer(id)),
        ];
        for (name, command) in commands {
            let button = gtk::Button::builder().label(name).css_classes(["soft"]).build();
            let app = Rc::downgrade(app);
            button.connect_clicked(move |_| {
                if let Some(app) = app.upgrade() {
                    app.send(command.clone())
                }
            });
            acts.append(&button)
        }
        let more = gtk::Revealer::builder().child(&acts).transition_duration(160).build();
        let root = column(0);
        root.append(&top);
        root.append(&more);
        let (weak, open) = (Rc::downgrade(app), open.clone());
        bar.connect_clicked(move |_| {
            open.set(if open.get() == id { 0 } else { id });
            if let Some(app) = weak.upgrade() {
                app.beat()
            }
        });
        let weak = Rc::downgrade(app);
        pause.connect_clicked(move |_| {
            let Some(app) = weak.upgrade() else { return };
            let paused = app
                .client
                .state()
                .and_then(|state| state.timers.iter().find(|timer| timer.id == id).map(Timer::is_paused));
            match paused {
                Some(true) => app.send(Command::ResumeTimer(id)),
                Some(false) => app.send(Command::PauseTimer(id)),
                None => {}
            }
        });
        Self { id, root, bar, area, pause, more, shown }
    }

    fn show(&self, app: &App, timer: &Timer, now: &Now, open: bool) {
        let left = timer.left(now);
        let shown = Shown {
            name: if timer.name.is_empty() { words::length(timer.length) } else { timer.name.clone() },
            until: match timer.run {
                Run::Until(end) => format!("until {}", app.style.get().at(end.wall, &now.zone)),
                Run::Paused(_) => "Paused".into(),
            },
            left: words::countdown(left),
            part: left as f64 / timer.length.max(1) as f64,
            paused: timer.is_paused(),
        };
        self.more.set_reveal_child(open);
        self.bar.update_state(&[gtk::accessible::State::Expanded(Some(open))]);
        let old = self.shown.replace(shown);
        let shown = self.shown.borrow();
        if (&old.name, &old.until) != (&shown.name, &shown.until) {
            let (icon, says) = if shown.paused {
                ("click-clock-play-symbolic", "Resume")
            } else {
                ("click-clock-pause-symbolic", "Pause")
            };
            self.pause.set_icon_name(icon);
            self.pause.update_property(&[Property::Label(&format!("{says} {}", shown.name))]);
            self.bar.update_property(&[Property::Label(&format!("{}, {}", shown.name, shown.until))])
        }
        if old != *shown {
            self.area.queue_draw()
        }
    }
}

impl Page {
    pub fn new(app: &Rc<App>) -> Self {
        let list = column(10);
        let again = label("Start again", &["section"]);
        let chips = gtk::Grid::builder().column_spacing(8).row_spacing(8).column_homogeneous(true).build();
        let low = column(0);
        low.append(&list);
        low.append(&again);
        low.append(&chips);
        low.set_margin_top(14);
        let root = column(0);
        root.append(&parts::scroll(None, &low));
        let (add, gear) = (parts::big("New timer", "click-clock-plus-symbolic", true), settings::button(app));
        let weak = Rc::downgrade(app);
        add.connect_clicked(move |_| {
            if let Some(app) = weak.upgrade() {
                pad::open(&app)
            }
        });
        let acts = parts::actions(&[&add, &gear]);
        root.append(&parts::clamp(&acts));
        Self { root, acts, list, rows: RefCell::default(), open: Rc::default(), again, chips, used: RefCell::default() }
    }

    pub fn show(&self, app: &Rc<App>, state: &State, now: &Now, quiet: bool) -> i64 {
        self.acts.set_visible(quiet);
        let mut rows = self.rows.borrow_mut();
        rows.retain(|row| {
            let stays = state.timers.iter().any(|timer| timer.id == row.id);
            if !stays {
                self.list.remove(&row.root)
            }
            stays
        });
        for (n, timer) in state.timers.iter().enumerate() {
            if rows.get(n).is_none_or(|row| row.id != timer.id) {
                let row = match rows.iter().position(|row| row.id == timer.id) {
                    Some(n) => rows.remove(n),
                    None => {
                        let row = Row::new(app, timer.id, &self.open);
                        self.list.append(&row.root);
                        row
                    }
                };
                self.list.reorder_child_after(&row.root, n.checked_sub(1).map(|n| &rows[n].root));
                rows.insert(n, row)
            }
            rows[n].show(app, timer, now, self.open.get() == timer.id)
        }
        parts::set(&self.again, if rows.is_empty() { "Used before" } else { "Start again" });
        self.chips(app, &state.used);
        let next = state.timers.iter().filter(|timer| !timer.is_paused()).map(|timer| timer.left(now) % 1000);
        next.min().map_or(60_000, |ms| ms + 5)
    }

    fn chips(&self, app: &Rc<App>, used: &[Used]) {
        let used = &used[..used.len().min(4)];
        self.again.set_visible(!used.is_empty());
        if *self.used.borrow() == used {
            return;
        }
        self.used.replace(used.to_vec());
        while let Some(old) = self.chips.first_child() {
            self.chips.remove(&old)
        }
        for (n, used) in used.iter().enumerate() {
            let inside = column(0);
            inside.set_valign(gtk::Align::Center);
            let length = words::length(used.length);
            let name = label(if used.name.is_empty() { &length } else { &used.name }, &["name"]);
            name.set_ellipsize(gtk::pango::EllipsizeMode::End);
            inside.append(&name);
            if !used.name.is_empty() {
                inside.append(&label(&length, &["mid", "small"]))
            }
            let chip = gtk::Button::builder().child(&inside).css_classes(["soft", "used"]).build();
            let (weak, used) = (Rc::downgrade(app), used.clone());
            chip.connect_clicked(move |_| {
                if let Some(app) = weak.upgrade() {
                    app.send(Command::StartTimer(used.clone()))
                }
            });
            self.chips.attach(&chip, n as i32 % 2, n as i32 / 2, 1, 1)
        }
    }
}
