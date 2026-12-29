//! Fonts, colors, and how the phone writes the time.
use adw::prelude::*;
use click_clock_core::words::Style;
use gtk::{gdk, gio, glib};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color(pub f64, pub f64, pub f64);

impl Color {
    pub const fn hex(hex: u32) -> Self {
        Self(((hex >> 16) & 255) as f64 / 255., ((hex >> 8) & 255) as f64 / 255., (hex & 255) as f64 / 255.)
    }

    fn light(self) -> f64 {
        let part = |v: f64| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * part(self.0) + 0.7152 * part(self.1) + 0.0722 * part(self.2)
    }

    /// What can be read best on it.
    pub fn ink(self) -> Self {
        if self.light() > 0.179 { Self::hex(0x000000) } else { Self::hex(0xffffff) }
    }
}

/// Click Clock's gold, then GNOME's own.
pub const ACCENTS: [(&str, &str, Color); 10] = [
    ("gold", "Gold", Color::hex(0xf5b83d)),
    ("blue", "Blue", Color::hex(0x3584e4)),
    ("teal", "Teal", Color::hex(0x2190a4)),
    ("green", "Green", Color::hex(0x3a944a)),
    ("yellow", "Yellow", Color::hex(0xc88800)),
    ("orange", "Orange", Color::hex(0xed5b00)),
    ("red", "Red", Color::hex(0xe62d42)),
    ("pink", "Pink", Color::hex(0xd56199)),
    ("purple", "Purple", Color::hex(0x9141ac)),
    ("slate", "Slate", Color::hex(0x6f8396)),
];

/// For what is drawn by hand. The rest is in style.css.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub ink: Color,
    pub mid: Color,
    pub lane: Color,
    /// A part of a lane that isn't time left.
    pub fill: Color,
    pub tick: Color,
    pub accent: Color,
    pub on_accent: Color,
}

impl Palette {
    pub fn new(dark: bool, accent: &str) -> Self {
        let system = adw::StyleManager::default().accent_color_rgba();
        let system = Color(system.red().into(), system.green().into(), system.blue().into());
        let accent = match ACCENTS.iter().find(|(name, ..)| *name == accent) {
            Some(("gold", ..)) if !dark => Color::hex(0xf2ae2a),
            Some((.., color)) => *color,
            None => system,
        };
        let [ink, mid, lane, fill, tick] = if dark {
            [0xf4f3f0, 0xa9a8a4, 0x1d1d20, 0x55555b, 0x4b4b50]
        } else {
            [0x17181a, 0x5b5e64, 0xe6e7ea, 0xc9ccd2, 0xa5a8ae]
        }
        .map(Color::hex);
        Self { ink, mid, lane, fill, tick, accent, on_accent: accent.ink() }
    }
}

/// Call at startup.
pub fn load() {
    gio::resources_register_include!("click-clock.gresource").expect("compiled in");
    let data = [glib::user_data_dir()].into_iter().chain(glib::system_data_dirs()).map(|d| d.join("click-clock/fonts"));
    let given = std::env::var_os("CLICK_CLOCK_FONTS").map(PathBuf::from);
    if let Some(folder) = given.into_iter().chain(data).find(|folder| folder.is_dir()) {
        for font in ["Medium", "SemiBold"] {
            let path = folder.join(format!("ClickClockDigits-{font}.ttf"));
            if let Err(e) = pango::prelude::FontMapExt::add_font_file(&pangocairo::FontMap::default(), &path) {
                eprintln!("{}: {e}", path.display())
            }
        }
    }
    let Some(display) = gdk::Display::default() else { return };
    gtk::IconTheme::for_display(&display).add_resource_path("/io/github/solidsilver/ClickClock/icons");
    let css = gtk::CssProvider::new();
    css.load_from_resource("/io/github/solidsilver/ClickClock/style.css");
    gtk::style_context_add_provider_for_display(&display, &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION)
}

fn interface() -> Option<gio::Settings> {
    let schema = "org.gnome.desktop.interface";
    gio::SettingsSchemaSource::default()?.lookup(schema, true).map(|_| gio::Settings::new(schema))
}

pub fn style() -> Style {
    #[cfg(debug_assertions)]
    if std::env::var_os("CLICK_CLOCK_LOOK_TWELVE").is_some() {
        return Style { twelve: true };
    }
    Style { twelve: interface().is_some_and(|settings| settings.string("clock-format") == "12h") }
}
