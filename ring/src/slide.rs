//! Slide to stop: a tap or a brush of the hand isn't enough.
use click_clock_ui::{
    adw,
    adw::prelude::*,
    gtk::{self, gdk, glib},
    look::Palette,
    paint::{self, At},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

const HEIGHT: f64 = 84.;
/// Of the way.
const ENOUGH: f64 = 0.8;

struct Inside {
    look: Cell<Palette>,
    /// How far, from 0 to 1.
    at: Cell<f64>,
    back: RefCell<Option<adw::TimedAnimation>>,
    done: RefCell<Option<Box<dyn Fn()>>>,
}

#[derive(Clone)]
pub struct Slide {
    pub area: gtk::DrawingArea,
    inside: Rc<Inside>,
}

impl Slide {
    pub fn new() -> Self {
        let area = gtk::DrawingArea::builder()
            .content_height(HEIGHT as i32)
            .hexpand(true)
            .focusable(true)
            .accessible_role(gtk::AccessibleRole::Button)
            .build();
        area.update_property(&[gtk::accessible::Property::Label("Slide to stop")]);
        let inside = Rc::new(Inside {
            look: Cell::new(Palette::new(true, "gold")),
            at: Cell::new(0.),
            back: RefCell::default(),
            done: RefCell::default(),
        });
        let slide = Self { area, inside };
        let inside = slide.inside.clone();
        slide.area.set_draw_func(move |area, c, width, _| {
            let (look, width) = (inside.look.get(), f64::from(width));
            let end = HEIGHT + inside.at.get() * (width - HEIGHT);
            paint::round(c, 0., 0., width, HEIGHT, 28.);
            paint::set(c, look.lane);
            let _ = c.fill();
            paint::set(c, look.ink);
            paint::text(
                c,
                area,
                "Semi-Bold 20px",
                "Slide to stop",
                At::Middle,
                (width + HEIGHT) / 2.,
                HEIGHT / 2. - 13.,
            );
            paint::round(c, 0., 0., end, HEIGHT, 28.);
            paint::set(c, look.accent);
            let _ = c.fill();
            paint::set(c, look.on_accent);
            c.set_line_width(3.);
            c.set_line_cap(gtk::cairo::LineCap::Round);
            c.set_line_join(gtk::cairo::LineJoin::Round);
            let tip = end - HEIGHT / 2. + 4.;
            c.move_to(tip - 7., HEIGHT / 2. - 8.);
            c.line_to(tip + 1., HEIGHT / 2.);
            c.line_to(tip - 7., HEIGHT / 2. + 8.);
            let _ = c.stroke();
        });
        let drag = gtk::GestureDrag::new();
        let moved = slide.clone();
        drag.connect_drag_update(move |drag, x, _| {
            // Only from the handle, not from anywhere on the way.
            if drag.start_point().is_some_and(|(start, _)| start <= HEIGHT * 1.5) {
                if let Some(back) = moved.inside.back.take() {
                    back.pause()
                }
                moved.set(x / (f64::from(moved.area.width()) - HEIGHT))
            }
        });
        let end = slide.clone();
        drag.connect_drag_end(move |_, _, _| if end.inside.at.get() >= ENOUGH { end.finish() } else { end.back() });
        slide.area.add_controller(drag);
        let keys = gtk::EventControllerKey::new();
        let pressed = slide.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if matches!(key, gdk::Key::Return | gdk::Key::space | gdk::Key::KP_Enter) {
                pressed.finish();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        slide.area.add_controller(keys);
        slide
    }

    fn set(&self, at: f64) {
        self.inside.at.set(at.clamp(0., 1.));
        self.area.queue_draw()
    }

    fn finish(&self) {
        self.set(1.);
        if let Some(done) = &*self.inside.done.borrow() {
            done()
        }
    }

    /// To the start.
    pub fn back(&self) {
        let from = self.inside.at.get();
        if from == 0. {
            return;
        }
        let slide = self.clone();
        let target = adw::CallbackAnimationTarget::new(move |at| slide.set(at));
        let back = adw::TimedAnimation::new(&self.area, from, 0., 220, target);
        back.play();
        self.inside.back.replace(Some(back));
    }

    pub fn look(&self, look: Palette) {
        if self.inside.look.replace(look) != look {
            self.area.queue_draw()
        }
    }

    pub fn connect_done(&self, done: impl Fn() + 'static) {
        self.inside.done.replace(Some(Box::new(done)));
    }
}
