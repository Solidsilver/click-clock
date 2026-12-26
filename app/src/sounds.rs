//! Which sound: one of Epoch's own, or any file.
use crate::{
    App,
    parts::{self, column, label},
};
use epoch_ui::{
    adw::{self, prelude::*},
    core::SOUNDS,
    gtk::{self, gio, glib},
};
use std::{
    cell::RefCell,
    fs, io,
    path::{Path, PathBuf},
    rc::Rc,
};

/// Bigger ones are hardly sounds for an alarm, and would fill the phone.
const BIGGEST: u64 = 60 << 20;

/// Copies of the files that were chosen, so that an alarm still rings when the original is gone.
fn folder() -> PathBuf {
    glib::user_data_dir().join("epoch/sounds")
}

fn name(sound: &str) -> String {
    if let Some((_, name)) = SOUNDS.iter().find(|(id, _)| *id == sound) {
        return (*name).into();
    }
    Path::new(sound).file_stem().map_or_else(|| "Slow bell".into(), |name| name.to_string_lossy().into_owned())
}

fn own() -> Vec<String> {
    let files = fs::read_dir(folder()).into_iter().flatten().flatten().map(|file| file.path());
    let whole = files.filter(|path| path.extension().is_none_or(|end| end != "part"));
    let mut all: Vec<_> = whole.filter_map(|path| path.into_os_string().into_string().ok()).collect();
    all.sort_by_key(|path| name(path).to_lowercase());
    all
}

fn keep(from: &Path) -> io::Result<String> {
    let folder = folder();
    fs::create_dir_all(&folder)?;
    let name = from.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let to = folder.join(name);
    if to != from {
        let part = folder.join(".new.part");
        fs::copy(from, &part)?;
        fs::File::open(&part)?.sync_all()?;
        fs::rename(&part, &to)?;
    }
    to.into_os_string().into_string().map_err(|_| io::ErrorKind::InvalidFilename.into())
}

/// Shows the sound, and opens the list of all.
pub fn row(app: &Rc<App>, title: &str, sound: String, picked: impl Fn(String) + 'static) -> adw::ActionRow {
    let row = parts::row(title, "");
    let shown = label(&name(&sound), &["mid"]);
    shown.set_ellipsize(gtk::pango::EllipsizeMode::End);
    shown.set_max_width_chars(18);
    row.add_suffix(&shown);
    row.add_suffix(&gtk::Image::from_icon_name("epoch-right-symbolic"));
    row.set_activatable(true);
    let (now, picked) = (Rc::new(RefCell::new(sound)), Rc::new(picked));
    let weak = Rc::downgrade(app);
    row.connect_activated(move |row| {
        let Some(app) = weak.upgrade() else { return };
        let (now, shown, picked) = (now.clone(), shown.clone(), picked.clone());
        let sound = now.borrow().clone();
        choose(&app, row, sound, move |sound| {
            shown.set_text(&name(&sound));
            now.replace(sound.clone());
            picked(sound)
        })
    });
    row
}

/// A sheet from the bottom, with a button to close it where the thumb is.
pub fn sheet(title: &str, inside: &impl IsA<gtk::Widget>) -> (adw::Dialog, gtk::Button) {
    let grab = gtk::Box::builder().css_classes(["grab"]).halign(gtk::Align::Center).build();
    let done = parts::big("Done", "", true);
    let all = column(0);
    all.append(&grab);
    all.append(&parts::scroll(None, inside));
    let bottom = parts::actions(&[&done]);
    bottom.set_margin_bottom(14);
    all.append(&parts::clamp(&bottom));
    let sheet = adw::Dialog::builder()
        .title(title)
        .child(&all)
        .presentation_mode(adw::DialogPresentationMode::BottomSheet)
        .content_height(600)
        .default_widget(&done)
        .focus_widget(&done)
        .build();
    let weak = sheet.downgrade();
    done.connect_clicked(move |_| {
        if let Some(sheet) = weak.upgrade() {
            sheet.close();
        }
    });
    (sheet, done)
}

fn choose(app: &Rc<App>, on: &impl IsA<gtk::Widget>, now: String, picked: impl Fn(String) + 'static) {
    let list = parts::list();
    let picked: Rc<dyn Fn(String)> = Rc::new(picked);
    let first = gtk::CheckButton::new();
    let add = {
        let (app, list, picked, now) = (Rc::downgrade(app), list.downgrade(), picked.clone(), now.clone());
        move |sound: String, chosen: bool| {
            let Some(list) = list.upgrade() else { return };
            let row = parts::row(&name(&sound), "");
            let check = gtk::CheckButton::builder().group(&first).valign(gtk::Align::Center).build();
            check.set_active(chosen || sound == now);
            row.add_prefix(&check);
            row.set_activatable_widget(Some(&check));
            let (app, picked, pick) = (app.clone(), picked.clone(), sound.clone());
            check.connect_active_notify(move |check| {
                if check.is_active() {
                    picked(pick.clone())
                }
            });
            // Again for the one that is already chosen.
            row.connect_activated(move |_| {
                if let Some(app) = app.upgrade() {
                    app.client.preview(&sound)
                }
            });
            // Above the last one, which adds a file.
            let last = list.last_child().and_downcast::<gtk::ListBoxRow>();
            list.insert(&row, last.map_or(-1, |last| last.index()));
            if chosen {
                adw::prelude::ActionRowExt::activate(&row);
            }
        }
    };
    let more = parts::row("Your own file…", "");
    more.add_prefix(&gtk::Image::from_icon_name("epoch-plus-symbolic"));
    more.set_activatable(true);
    list.append(&more);
    let kept = own();
    let known = SOUNDS.iter().any(|(id, _)| *id == now) || kept.contains(&now);
    for sound in SOUNDS.iter().map(|(id, _)| (*id).to_owned()).chain(kept) {
        add(sound, false)
    }
    if !known {
        // Its file is gone, and it rings with the first one.
        let row = parts::row(&name(&now), "The file is gone. Slow bell rings instead");
        row.set_sensitive(false);
        list.insert(&row, 0)
    }
    let (sheet, _) = sheet("Sound", &list);
    let (weak, add) = (Rc::downgrade(app), Rc::new(add));
    more.connect_activated(move |_| {
        let (Some(app), add) = (weak.upgrade(), add.clone()) else { return };
        glib::spawn_future_local(async move {
            let filter = gtk::FileFilter::new();
            filter.set_name(Some("Sounds"));
            filter.add_mime_type("audio/*");
            let filters = gio::ListStore::from_iter([filter]);
            let files = gtk::FileDialog::builder().title("Your own sound").filters(&filters).build();
            // Closed without one.
            let Ok(file) = files.open_future(Some(&app.window)).await else { return };
            let Some(path) = file.path() else { return app.say("Only files on this phone") };
            if fs::metadata(&path).is_ok_and(|about| about.len() > BIGGEST) {
                return app.say("That file is too big");
            }
            let kept = gio::spawn_blocking(move || keep(&path)).await;
            match kept {
                Ok(Ok(sound)) => add(sound, true),
                Ok(Err(e)) => app.say(&format!("It can’t be copied: {e}")),
                Err(_) => app.say("It can’t be copied"),
            }
        });
    });
    let weak = Rc::downgrade(app);
    sheet.connect_closed(move |_| {
        if let Some(app) = weak.upgrade() {
            app.client.preview("")
        }
    });
    sheet.present(Some(on))
}
