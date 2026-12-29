//! Small parts that several pages use.
use click_clock_ui::{
    adw,
    adw::prelude::*,
    gtk::{self, Align, Orientation, accessible::Property},
};

pub fn column(spacing: i32) -> gtk::Box {
    gtk::Box::new(Orientation::Vertical, spacing)
}

pub fn line(spacing: i32) -> gtk::Box {
    gtk::Box::new(Orientation::Horizontal, spacing)
}

pub fn label(text: &str, classes: &[&str]) -> gtk::Label {
    gtk::Label::builder().label(text).css_classes(classes).xalign(0.).build()
}

/// As wide as the page, up to where it would look lost on a big screen.
pub fn clamp(child: &impl IsA<gtk::Widget>) -> adw::Clamp {
    adw::Clamp::builder().maximum_size(480).tightening_threshold(480).child(child).build()
}

/// A page that scrolls. What is in `low` starts from the bottom if there is room.
pub fn scroll(high: Option<&gtk::Widget>, low: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    let all = column(0);
    if let Some(high) = high {
        all.append(high)
    }
    low.set_valign(Align::End);
    low.set_vexpand(true);
    all.append(low);
    all.set_margin_start(16);
    all.set_margin_end(16);
    gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).child(&clamp(&all)).build()
}

/// The row of buttons above the tabs.
pub fn actions(buttons: &[&gtk::Button]) -> gtk::Box {
    let row = line(8);
    for button in buttons {
        row.append(*button)
    }
    row.set_margin_top(8);
    row.set_margin_start(16);
    row.set_margin_end(16);
    row
}

pub fn big(text: &str, icon: &str, main: bool) -> gtk::Button {
    let button = gtk::Button::builder().hexpand(true).css_classes(["big"]).build();
    if main {
        button.add_css_class("main")
    }
    set_big(&button, text, icon);
    button
}

pub fn set_big(button: &gtk::Button, text: &str, icon: &str) {
    if icon.is_empty() {
        button.set_label(text);
        return;
    }
    let inside = line(8);
    inside.set_halign(Align::Center);
    inside.append(&gtk::Image::from_icon_name(icon));
    inside.append(&gtk::Label::new(Some(text)));
    button.set_child(Some(&inside));
    button.update_property(&[Property::Label(text)])
}

pub fn icon(name: &str, says: &str, classes: &[&str]) -> gtk::Button {
    let button = gtk::Button::builder().icon_name(name).css_classes(classes).build();
    button.update_property(&[Property::Label(says)]);
    button
}

pub fn list() -> gtk::ListBox {
    gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build()
}

/// `title` as it is, not as markup.
pub fn row(title: &str, about: &str) -> adw::ActionRow {
    adw::ActionRow::builder().use_markup(false).title(title).subtitle(about).title_lines(0).subtitle_lines(0).build()
}

/// A number with less and more. `by` gets -1 or 1, and says what it is then.
pub fn step(row: &adw::ActionRow, value: &str, by: impl Fn(i32) -> String + 'static) {
    let (less, more) = (gtk::Button::with_label("−"), gtk::Button::with_label("+"));
    let shown = gtk::Label::builder().label(value).css_classes(["value"]).build();
    let by = std::rc::Rc::new(by);
    for (button, way, says) in [(&less, -1, "Less"), (&more, 1, "More")] {
        button.set_css_classes(&["step"]);
        button.set_valign(Align::Center);
        button.update_property(&[Property::Label(&format!("{}: {says}", row.title()))]);
        let (shown, by) = (shown.clone(), by.clone());
        button.connect_clicked(move |_| {
            let text = by(way);
            shown.set_text(&text);
            shown.announce(&text, gtk::AccessibleAnnouncementPriority::Medium)
        });
    }
    let all = line(0);
    for part in [less.upcast_ref::<gtk::Widget>(), shown.upcast_ref(), more.upcast_ref()] {
        all.append(part)
    }
    row.add_suffix(&all)
}

/// One of a few, side by side.
pub fn choice(of: &[&str], active: u32, picked: impl Fn(u32) + 'static) -> adw::ToggleGroup {
    let group = adw::ToggleGroup::builder().css_classes(["choice"]).homogeneous(true).hexpand(true).build();
    for name in of {
        group.add(adw::Toggle::builder().label(*name).build())
    }
    group.set_active(active);
    group.connect_active_notify(move |group| picked(group.active()));
    group
}

/// A row whose choice needs the whole width.
pub fn block(title: &str, group: &impl IsA<gtk::Widget>) -> gtk::ListBoxRow {
    let all = column(8);
    all.append(&label(title, &[]));
    all.append(group);
    for set in
        [gtk::Box::set_margin_top, gtk::Box::set_margin_bottom, gtk::Box::set_margin_start, gtk::Box::set_margin_end]
    {
        set(&all, 12)
    }
    gtk::ListBoxRow::builder().child(&all).activatable(false).focusable(false).build()
}

pub fn set(label: &gtk::Label, text: &str) {
    if label.text() != text {
        label.set_text(text)
    }
}

/// Around a page of its own.
pub fn page_margins(all: &gtk::Box) {
    all.set_margin_top(20);
    all.set_margin_start(16);
    all.set_margin_end(16);
    all.set_margin_bottom(14)
}

/// While something is typed into `entry`, the keyboard needs the room of `hides`.
pub fn typing(entry: &adw::EntryRow, hides: &impl IsA<gtk::Widget>) {
    let focus = gtk::EventControllerFocus::new();
    let set = {
        let (entry, hides) = (entry.downgrade(), hides.as_ref().downgrade());
        move |on: bool| {
            if let Some(hides) = hides.upgrade() {
                hides.set_visible(!on)
            }
            if let Some(entry) = entry.upgrade() {
                if on { entry.add_css_class("typing") } else { entry.remove_css_class("typing") }
            }
        }
    };
    let off = set.clone();
    focus.connect_enter(move |_| set(true));
    focus.connect_leave(move |_| off(false));
    entry.add_controller(focus);
    entry.connect_entry_activated(|entry| {
        if let Some(root) = entry.root() {
            root.set_focus(gtk::Widget::NONE)
        }
    });
}
