//! A new timer: its length is typed like on a microwave.
use crate::{
    App,
    parts::{self, column, label, line},
};
use epoch_ui::{
    adw::{self, prelude::*},
    core::{Command, LONGEST, Used},
    gtk::{self, Align, accessible::Property, gdk, glib},
};
use std::{cell::RefCell, rc::Rc};

struct Pad {
    app: Rc<App>,
    /// Hours, minutes, seconds: number and unit.
    shown: [(gtk::Label, gtk::Label); 3],
    typed: RefCell<String>,
    name: adw::EntryRow,
    start: gtk::Button,
}

impl Pad {
    fn length(&self) -> i64 {
        let typed = format!("{:0>6}", self.typed.borrow());
        let part = |from| typed[from..from + 2].parse::<i64>().unwrap_or(0);
        ((part(0) * 3600 + part(2) * 60 + part(4)) * 1000).min(LONGEST)
    }

    fn key(&self, key: &str) {
        let mut typed = self.typed.borrow_mut();
        if key.is_empty() {
            typed.pop();
        } else if typed.len() + key.len() <= 6 && !(typed.is_empty() && key.starts_with('0')) {
            typed.push_str(key)
        }
        drop(typed);
        self.show()
    }

    fn show(&self) {
        let typed = self.typed.borrow().len();
        let digits = format!("{:0>6}", self.typed.borrow());
        for (n, (number, unit)) in self.shown.iter().enumerate() {
            parts::set(number, &digits[n * 2..n * 2 + 2]);
            for label in [number, unit] {
                if typed > 4 - n * 2 { label.add_css_class("on") } else { label.remove_css_class("on") }
            }
        }
        let length = self.length();
        self.start.set_sensitive(length > 0);
        let now = self.app.client.now();
        self.start.set_label(&if length > 0 {
            format!("Start, until {}", self.app.style.get().at(now.wall + length, &now.zone))
        } else {
            "Start".into()
        })
    }

    fn go(self: &Rc<Self>) {
        let (pad, length) = (self.clone(), self.length());
        if length == 0 {
            return;
        }
        glib::spawn_future_local(async move {
            if pad.app.run(Command::StartTimer(Used { name: pad.name.text().into(), length })).await {
                pad.app.nav.pop();
            }
        });
    }
}

pub fn open(app: &Rc<App>) {
    let shown = [(); 3].map(|()| (label("00", &["digits"]), label("", &["unit"])));
    let typed = line(10);
    typed.set_css_classes(&["typed"]);
    typed.set_halign(Align::Center);
    typed.set_vexpand(true);
    typed.set_valign(Align::End);
    for ((number, unit), name) in shown.iter().zip(["h", "min", "s"]) {
        unit.set_text(name);
        let part = line(3);
        for label in [number, unit] {
            label.set_valign(Align::Baseline);
            part.append(label)
        }
        typed.append(&part)
    }
    let name = adw::EntryRow::builder().title("Name").build();
    let list = parts::list();
    list.append(&name);
    let keys = gtk::Grid::builder().row_spacing(8).column_spacing(8).column_homogeneous(true).build();
    let (cancel, start) = (parts::big("Cancel", "", false), parts::big("Start", "", true));
    let pad = Rc::new(Pad { app: app.clone(), shown, typed: RefCell::default(), name, start });
    for (n, key) in ["1", "2", "3", "4", "5", "6", "7", "8", "9", "00", "0", ""].into_iter().enumerate() {
        let button = if key.is_empty() {
            parts::icon("epoch-erase-symbolic", "Delete a digit", &["key"])
        } else {
            gtk::Button::builder().label(key).css_classes(["key", "digits"]).build()
        };
        button.set_height_request(76);
        let weak = Rc::downgrade(&pad);
        button.connect_clicked(move |_| {
            if let Some(pad) = weak.upgrade() {
                pad.key(key)
            }
        });
        keys.attach(&button, n as i32 % 3, n as i32 / 3, 1, 1)
    }
    let title = label("New timer", &["heading-big"]);
    let all = column(12);
    for part in [title.upcast_ref::<gtk::Widget>(), typed.upcast_ref(), list.upcast_ref(), keys.upcast_ref()] {
        all.append(part)
    }
    let buttons = line(8);
    buttons.append(&cancel);
    buttons.append(&pad.start);
    cancel.set_hexpand(false);
    all.append(&buttons);
    parts::page_margins(&all);
    let page = adw::NavigationPage::builder().title("New timer").child(&parts::clamp(&all)).build();
    pad.show();

    let weak = Rc::downgrade(app);
    cancel.connect_clicked(move |_| {
        if let Some(app) = weak.upgrade() {
            app.nav.pop();
        }
    });
    let weak = Rc::downgrade(&pad);
    pad.start.connect_clicked(move |_| {
        if let Some(pad) = weak.upgrade() {
            pad.go()
        }
    });
    parts::typing(&pad.name, &keys);
    // A keyboard works too, unless the name is being typed.
    let typing = gtk::EventControllerKey::new();
    typing.set_propagation_phase(gtk::PropagationPhase::Capture);
    // The page keeps the pad.
    let own = pad.clone();
    typing.connect_key_pressed(move |_, key, _, _| {
        if own.name.has_css_class("typing") {
            return glib::Propagation::Proceed;
        }
        match key {
            gdk::Key::BackSpace => own.key(""),
            gdk::Key::Return | gdk::Key::KP_Enter if own.length() > 0 => own.go(),
            _ => match key.to_unicode().filter(char::is_ascii_digit) {
                Some(digit) => own.key(&digit.to_string()),
                None => return glib::Propagation::Proceed,
            },
        }
        glib::Propagation::Stop
    });
    page.add_controller(typing);
    // The end moves on while nothing is pressed.
    let weak = Rc::downgrade(&pad);
    glib::timeout_add_seconds_local(1, move || match weak.upgrade() {
        Some(pad) => {
            pad.show();
            glib::ControlFlow::Continue
        }
        None => glib::ControlFlow::Break,
    });
    keys.update_property(&[Property::Label("Length")]);
    page.connect_showing(move |_| {
        keys.child_focus(gtk::DirectionType::TabForward);
    });
    app.nav.push(&page)
}
