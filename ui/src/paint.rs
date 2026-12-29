//! What GTK has no widget for: the strip of the next 24 hours, and bars with time left.
use crate::look::{Color, Palette};
use click_clock_core::{Now, State, time::DAY, time::HOUR, words::Style};
use gtk::cairo::{Context, Error};
use std::f64::consts::PI;

type Res = Result<(), Error>;

pub fn set(c: &Context, color: Color) {
    c.set_source_rgb(color.0, color.1, color.2)
}

pub fn round(c: &Context, x: f64, y: f64, width: f64, height: f64, radius: f64) {
    let (right, bottom) = (x + width - radius, y + height - radius);
    c.new_path();
    c.arc(right, y + radius, radius, -PI / 2., 0.);
    c.arc(right, bottom, radius, 0., PI / 2.);
    c.arc(x + radius, bottom, radius, PI / 2., PI);
    c.arc(x + radius, y + radius, radius, PI, PI * 1.5);
    c.close_path()
}

#[derive(Clone, Copy)]
pub enum At {
    Start,
    Middle,
    End,
}

/// `font` as in `Click Clock Digits Medium 40px`, or without a family for that of the app. `y` is the top.
pub fn text(c: &Context, widget: &impl gtk::prelude::IsA<gtk::Widget>, font: &str, text: &str, at: At, x: f64, y: f64) {
    use gtk::prelude::WidgetExt;
    let layout = widget.create_pango_layout(Some(text));
    let mut description = layout.context().font_description().unwrap_or_default();
    description.merge(Some(&pango::FontDescription::from_string(font)), true);
    layout.set_font_description(Some(&description));
    let width = f64::from(layout.pixel_size().0);
    let x = match at {
        At::Start => x,
        At::Middle => x - width / 2.,
        At::End => x - width,
    };
    c.move_to(x, y);
    show(c, &layout)
}

pub fn show(c: &Context, layout: &pango::Layout) {
    pangocairo::functions::show_layout(c, layout)
}

/// The next 24 hours: until something rings, and the alarms after that.
pub fn strip(
    c: &Context,
    on: &gtk::DrawingArea,
    size: (f64, f64),
    look: &Palette,
    state: &State,
    now: &Now,
    style: Style,
) -> Res {
    let (width, height) = (size.0, size.1 - 26.);
    let x = |at: i64| (at - now.wall) as f64 / DAY as f64 * width;
    c.save()?;
    round(c, 0., 0., width, height, 10.);
    c.clip();
    set(c, look.lane);
    c.paint()?;
    let next = state.next_alarm(now).map(|(at, _)| at);
    if let Some(next) = next {
        set(c, look.accent);
        c.rectangle(0., 0., x(next).min(width), height);
        c.fill()?
    }
    // Whole hours, also in time zones that are half an hour off.
    let local = now.local();
    let past = i64::from(local.minute()) * 60_000 + i64::from(local.second()) * 1000 + i64::from(local.millisecond());
    let mut labels = vec![];
    for n in 1..=24 {
        let at = now.wall - past + n * HOUR;
        let (hour, place) = (click_clock_core::time::local(at, &now.zone).hour(), x(at));
        if place > width - 1. {
            break;
        }
        let long = hour % 6 == 0;
        set(c, if next.is_some_and(|next| at < next) { look.on_accent } else { look.tick });
        c.rectangle(place.round(), height - if long { 16. } else { 8. }, 1., 16.);
        if long {
            c.fill()?
        } else {
            c.fill_preserve()?;
            c.new_path()
        }
        if long {
            labels.push((hour, place))
        }
    }
    set(c, look.ink);
    let alarms = state.alarms.iter().filter_map(|alarm| alarm.next(now.wall, &now.zone)).map(|ring| ring.at);
    let snoozed = state.snoozed.iter().map(|bell| bell.until.wall);
    for at in alarms.chain(snoozed).filter(|at| Some(*at) != next && *at < now.wall + DAY) {
        c.rectangle(x(at) - 2., 0., 4., height);
        c.fill()?
    }
    c.restore()?;
    set(c, look.mid);
    for (hour, place) in labels {
        let label = if style.twelve { style.time((hour, 0)).replace(":00", "") } else { style.time((hour, 0)) };
        if (22.0..width - 22.).contains(&place) {
            text(c, on, "13px", &label, At::Middle, place, height + 6.)
        }
    }
    Ok(())
}

pub struct Bar<'a> {
    pub name: &'a str,
    /// On the right.
    pub until: &'a str,
    pub left: &'a str,
    /// From 0 to 1.
    pub part: f64,
    pub paused: bool,
}

/// A timer. Its words change color where the bar ends.
pub fn bar(c: &Context, on: &gtk::DrawingArea, (width, height): (f64, f64), look: &Palette, bar: &Bar) -> Res {
    c.save()?;
    round(c, 0., 0., width, height, 16.);
    c.clip();
    let end = width * bar.part.clamp(0., 1.);
    let (fill, ink) = if bar.paused { (look.fill, look.ink) } else { (look.accent, look.on_accent) };
    for (from, to, back, ink) in [(0., end, fill, ink), (end, width, look.lane, look.ink)] {
        c.save()?;
        c.rectangle(from, 0., to - from, height);
        c.clip();
        set(c, back);
        c.paint()?;
        set(c, ink);
        text(c, on, "Medium 15px", bar.name, At::Start, 16., 12.);
        text(c, on, "Medium 15px", bar.until, At::End, width - 16., 12.);
        text(c, on, "Click Clock Digits Medium 38px", bar.left, At::Start, 15., height - 54.);
        c.restore()?
    }
    c.restore()
}

/// A lap, as long as it took compared to the longest.
pub fn lap(
    c: &Context,
    on: &gtk::DrawingArea,
    (width, height): (f64, f64),
    look: &Palette,
    part: f64,
    texts: [&str; 3],
) -> Res {
    c.save()?;
    round(c, 0., 0., width, height, 12.);
    c.clip();
    set(c, look.lane);
    c.paint()?;
    set(c, look.fill);
    round(c, 0., 0., (width * part).max(24.), height, 12.);
    c.fill()?;
    c.restore()?;
    set(c, look.ink);
    text(c, on, "15px", texts[0], At::Start, 14., 13.);
    text(c, on, "14px", texts[1], At::Start, 44., 13.);
    text(c, on, "Semi-Bold 15px", texts[2], At::End, width - 14., 13.);
    Ok(())
}
