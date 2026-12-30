//! The stopwatch. The time stays where it is, and the laps grow up from it.
use crate::{
    App,
    parts::{self, column, label},
};
use click_clock_ui::{
    adw::prelude::*,
    core::{Command, Now, State, time::HOUR, words},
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
    laps: RefCell<Vec<Row>>,
    time: gtk::Label,
    left: gtk::Button,
    right: gtk::Button,
    /// Whether the buttons are for a running one, and whether there is something to reset.
    now: Cell<Option<(bool, bool)>>,
}

struct Row {
    area: gtk::DrawingArea,
    shown: Rc<RefCell<(String, String, String, f64)>>,
}

impl Row {
    fn new(app: &Rc<App>) -> Self {
        let shown = Rc::new(RefCell::new(Default::default()));
        let area = gtk::DrawingArea::builder().content_height(44).accessible_role(gtk::AccessibleRole::Img).build();
        let (drawn, weak) = (shown.clone(), Rc::downgrade(app));
        area.set_draw_func(move |area, c, width, height| {
            let Some(app) = weak.upgrade() else { return };
            let (number, note, time, part): &(String, String, String, f64) = &drawn.borrow();
            let size = (f64::from(width), f64::from(height));
            let _ = paint::lap(c, area, size, &app.look.get(), *part, [number, note, time]);
        });
        Self { area, shown }
    }

    fn show(&self, number: usize, note: &str, time: i64, longest: i64, over: bool) {
        let part = time as f64 / longest.max(1) as f64;
        let new = (number.to_string(), note.to_owned(), words::stopwatch(time), part);
        if *self.shown.borrow() != new {
            if over {
                self.area.update_property(&[Property::Label(&format!("Lap {number}: {} {note}", new.2))])
            }
            self.shown.replace(new);
            self.area.queue_draw()
        }
    }
}

impl Page {
    pub fn new(app: &Rc<App>) -> Self {
        let list = column(8);
        list.set_margin_top(16);
        let scroll = parts::scroll(None, &list);
        let time = label("0:00.00", &["digits", "watch"]);
        time.set_xalign(0.5);
        time.set_margin_top(18);
        time.set_margin_bottom(10);
        let (left, right) = (parts::big("Lap", "", false), parts::big("Start", "click-clock-play-symbolic", true));
        let acts = parts::actions(&[&left, &right]);
        acts.set_homogeneous(true);
        let root = column(0);
        root.append(&scroll);
        root.append(&time);
        root.append(&parts::clamp(&acts));
        for (button, is_left) in [(&left, true), (&right, false)] {
            let weak = Rc::downgrade(app);
            button.connect_clicked(move |_| {
                let Some(app) = weak.upgrade() else { return };
                let Some(runs) = app.client.state().map(|state| state.stopwatch.since.is_some()) else { return };
                app.send(match (runs, is_left) {
                    (true, true) => Command::Lap,
                    (true, false) => Command::StopWatch,
                    (false, true) => Command::ResetWatch,
                    (false, false) => Command::StartWatch,
                })
            });
        }
        // The newest lap is the lowest.
        let last = Cell::new(0.);
        scroll.vadjustment().connect_changed(move |adjustment| {
            if last.replace(adjustment.upper()) != adjustment.upper() {
                adjustment.set_value(adjustment.upper())
            }
        });
        Self { root, acts, list, laps: RefCell::default(), time, left, right, now: Cell::default() }
    }

    pub fn show(&self, app: &Rc<App>, state: &State, now: &Now, quiet: bool) -> i64 {
        self.acts.set_visible(quiet);
        let watch = &state.stopwatch;
        let (total, runs) = (watch.total(now), watch.since.is_some());
        parts::set(&self.time, &words::stopwatch(total));
        // Or it would be wider than the phone.
        if total >= HOUR {
            self.time.add_css_class("long")
        } else {
            self.time.remove_css_class("long")
        }
        let buttons = Some((runs, total > 0 || runs));
        if self.now.replace(buttons) != buttons {
            self.left.set_visible(total > 0 || runs);
            parts::set_big(&self.left, if runs { "Lap" } else { "Reset" }, "");
            let (text, icon) = match (runs, total > 0) {
                (true, _) => ("Stop", "click-clock-pause-symbolic"),
                (_, true) => ("Continue", "click-clock-play-symbolic"),
                _ => ("Start", "click-clock-play-symbolic"),
            };
            parts::set_big(&self.right, text, icon)
        }

        // The one that isn't over counts as soon as there are others.
        let count = if watch.laps.is_empty() { 0 } else { watch.laps.len() + 1 };
        let mut rows = self.laps.borrow_mut();
        while rows.len() > count {
            if let Some(row) = rows.pop() {
                self.list.remove(&row.area)
            }
        }
        while rows.len() < count {
            let row = Row::new(app);
            self.list.append(&row.area);
            rows.push(row)
        }
        let lap = watch.lap(now);
        let longest = watch.laps.iter().copied().max().unwrap_or(0);
        let shortest = watch.laps.iter().copied().min().unwrap_or(0);
        for (n, row) in rows.iter().enumerate() {
            match watch.laps.get(n) {
                Some(time) => {
                    let note = match *time {
                        _ if watch.laps.len() < 2 || shortest == longest => "",
                        time if time == shortest => "fastest",
                        time if time == longest => "slowest",
                        _ => "",
                    };
                    row.show(n + 1, note, *time, longest.max(lap), true)
                }
                None => row.show(n + 1, "", lap, longest.max(lap), false),
            }
        }
        // Often enough for the last digit to look like it runs, without drawing every frame.
        if runs { 33 } else { 60_000 }
    }
}
