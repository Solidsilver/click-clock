//! A column of numbers to turn with the thumb.
use click_clock_ui::{
    adw,
    adw::prelude::*,
    gtk::{self, accessible::Property, gdk, glib, pango},
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
};

pub const ROW: f64 = 68.;
pub const HEIGHT: i32 = 192;
/// How long the finger's speed is measured, in microseconds.
const RECENT: i64 = 90_000;

struct Inside {
    of: Vec<String>,
    /// After the last one comes the first again.
    round: bool,
    font: &'static str,
    /// 0 is left, 1 is right.
    side: f64,
    /// Which one is in the middle, also between two.
    at: Cell<f64>,
    /// Where it comes to rest.
    rest: Cell<f64>,
    from: Cell<f64>,
    moves: RefCell<VecDeque<(i64, f64)>>,
    turn: RefCell<Option<adw::TimedAnimation>>,
    changed: RefCell<Option<Box<dyn Fn()>>>,
}

#[derive(Clone)]
pub struct Wheel {
    pub area: gtk::DrawingArea,
    inside: Rc<Inside>,
}

impl Wheel {
    pub fn new(says: &str, of: Vec<String>, value: usize, round: bool, side: f64) -> Self {
        let digits = of.iter().all(|text| text.bytes().all(|b| b.is_ascii_digit()));
        let area = gtk::DrawingArea::builder()
            .content_width(if digits { 104 } else { 76 })
            .content_height(HEIGHT)
            .focusable(true)
            .accessible_role(gtk::AccessibleRole::SpinButton)
            .build();
        area.update_property(&[
            Property::Label(says),
            Property::ValueMin(0.),
            Property::ValueMax(of.len() as f64 - 1.),
        ]);
        let inside = Rc::new(Inside {
            of,
            round,
            font: if digits { "Click Clock Digits Medium 52px" } else { "Semi-Bold 22px" },
            side,
            at: Cell::new(value as f64),
            rest: Cell::new(value as f64),
            from: Cell::default(),
            moves: RefCell::default(),
            turn: RefCell::default(),
            changed: RefCell::default(),
        });
        let wheel = Self { area, inside };
        wheel.says();
        let inside = wheel.inside.clone();
        wheel.area.set_draw_func(move |area, c, width, height| {
            let (width, height, at) = (f64::from(width), f64::from(height), inside.at.get());
            let color = area.color();
            let layout = area.create_pango_layout(None);
            let mut font = layout.context().font_description().unwrap_or_default();
            font.merge(Some(&pango::FontDescription::from_string(inside.font)), true);
            layout.set_font_description(Some(&font));
            for n in at.round() as i64 - 2..=at.round() as i64 + 2 {
                let Some(text) = inside.text(n) else { continue };
                layout.set_text(text);
                let (wide, high) = layout.pixel_size();
                let away = n as f64 - at;
                let fade = (1.12 - away.abs() * 0.85).clamp(0., 1.);
                c.set_source_rgba(color.red().into(), color.green().into(), color.blue().into(), fade);
                let room = width - f64::from(wide) - 24.;
                c.move_to(12. + room * inside.side, height / 2. + away * ROW - f64::from(high) / 2.);
                click_clock_ui::paint::show(c, &layout)
            }
        });
        wheel.listen();
        wheel
    }

    /// For what the area itself keeps.
    fn weak(&self) -> impl Fn() -> Option<Self> + 'static + use<> {
        let (area, inside) = (self.area.downgrade(), Rc::downgrade(&self.inside));
        move || Some(Self { area: area.upgrade()?, inside: inside.upgrade()? })
    }

    fn listen(&self) {
        let drag = gtk::GestureDrag::new();
        let weak = self.weak();
        drag.connect_drag_begin(move |_, _, _| {
            let Some(wheel) = weak() else { return };
            wheel.halt();
            wheel.inside.from.set(wheel.inside.at.get());
            wheel.inside.moves.borrow_mut().clear()
        });
        let weak = self.weak();
        drag.connect_drag_update(move |drag, _, y| {
            let Some(wheel) = weak() else { return };
            if y.abs() > 8. {
                drag.set_state(gtk::EventSequenceState::Claimed);
            }
            let now = glib::monotonic_time();
            let mut moves = wheel.inside.moves.borrow_mut();
            moves.push_back((now, y));
            while moves.front().is_some_and(|(at, _)| now - at > RECENT) {
                moves.pop_front();
            }
            drop(moves);
            let to = wheel.limit(wheel.inside.from.get() - y / ROW);
            wheel.turn_to(to);
            wheel.rest(to.round())
        });
        let weak = self.weak();
        drag.connect_drag_end(move |drag, _, y| {
            let Some(wheel) = weak() else { return };
            if y.abs() <= 8. {
                // A tap on the one above or below.
                let start = drag.start_point().map_or(0., |(_, y)| y) - f64::from(HEIGHT) / 2.;
                return wheel.glide((wheel.inside.at.get() + (start / ROW).round()).round());
            }
            let moves = wheel.inside.moves.borrow();
            let speed = match (moves.front(), moves.back()) {
                (Some(a), Some(b)) if b.0 > a.0 && glib::monotonic_time() - b.0 < 50_000 => {
                    -(b.1 - a.1) / ROW / (b.0 - a.0) as f64 * 1e6
                }
                _ => 0.,
            };
            drop(moves);
            wheel.glide((wheel.inside.at.get() + speed * 0.28).round())
        });
        self.area.add_controller(drag);
        let scroll = gtk::EventControllerScroll::new(
            gtk::EventControllerScrollFlags::VERTICAL | gtk::EventControllerScrollFlags::DISCRETE,
        );
        let weak = self.weak();
        scroll.connect_scroll(move |_, _, by| {
            if let Some(wheel) = weak() {
                wheel.glide(wheel.inside.rest.get() + by)
            }
            glib::Propagation::Stop
        });
        self.area.add_controller(scroll);
        let keys = gtk::EventControllerKey::new();
        let weak = self.weak();
        keys.connect_key_pressed(move |_, key, _, _| {
            let by = match key {
                gdk::Key::Down | gdk::Key::KP_Down => 1.,
                gdk::Key::Up | gdk::Key::KP_Up => -1.,
                gdk::Key::Page_Down => 5.,
                gdk::Key::Page_Up => -5.,
                _ => return glib::Propagation::Proceed,
            };
            if let Some(wheel) = weak() {
                wheel.glide(wheel.inside.rest.get() + by)
            }
            glib::Propagation::Stop
        });
        self.area.add_controller(keys)
    }

    fn limit(&self, to: f64) -> f64 {
        if self.inside.round { to } else { to.clamp(0., self.inside.of.len() as f64 - 1.) }
    }

    fn turn_to(&self, at: f64) {
        self.inside.at.set(at);
        self.area.queue_draw()
    }

    fn halt(&self) {
        if let Some(turn) = self.inside.turn.take() {
            turn.pause()
        }
    }

    fn rest(&self, at: f64) {
        let old = self.value();
        self.inside.rest.set(at);
        if self.value() != old {
            self.says();
            if let Some(changed) = &*self.inside.changed.borrow() {
                changed()
            }
        }
    }

    fn glide(&self, to: f64) {
        self.halt();
        let (from, to) = (self.inside.at.get(), self.limit(to));
        self.rest(to);
        let weak = self.weak();
        let target = adw::CallbackAnimationTarget::new(move |at| {
            if let Some(wheel) = weak() {
                wheel.turn_to(at)
            }
        });
        let long = (200. + (to - from).abs() * 45.).min(900.);
        let turn = adw::TimedAnimation::new(&self.area, from, to, long as u32, target);
        turn.play();
        self.inside.turn.replace(Some(turn));
    }

    fn says(&self) {
        let text = self.inside.of[self.value()].clone();
        self.area.update_property(&[Property::ValueNow(self.value() as f64), Property::ValueText(&text)])
    }

    pub fn value(&self) -> usize {
        (self.inside.rest.get() as i64).rem_euclid(self.inside.of.len() as i64) as usize
    }

    /// Without a word to `connect_changed`.
    pub fn set(&self, value: usize) {
        self.halt();
        self.inside.rest.set(value as f64);
        self.turn_to(value as f64);
        self.says()
    }

    pub fn connect_changed(&self, changed: impl Fn() + 'static) {
        self.inside.changed.replace(Some(Box::new(changed)));
    }
}

impl Inside {
    fn text(&self, n: i64) -> Option<&str> {
        let count = self.of.len() as i64;
        let n = if self.round { n.rem_euclid(count) } else { n };
        self.of.get(usize::try_from(n).ok()?).map(String::as_str)
    }
}
