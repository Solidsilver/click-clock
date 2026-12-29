//! Keeps the state in a file.
use click_clock_core::State;
use std::{
    fs::{self, File},
    io::{self, Write},
    path::PathBuf,
};

pub struct Store {
    path: PathBuf,
    kept: State,
    /// Whether the file is one that can be read. A broken one must not replace the older copy.
    good: bool,
}

impl Store {
    pub fn open() -> (Self, State) {
        let path = glib::user_state_dir().join("click-clock/state.json");
        let old = path.with_extension("old");
        let good = fs::read(&path).is_ok_and(|text| serde_json::from_slice::<State>(&text).is_ok());
        let state = [&path, &old].into_iter().find_map(|path| {
            let text = fs::read(path).map_err(|e| (e.kind() != io::ErrorKind::NotFound).then(|| e.to_string()));
            let state = text.and_then(|text| serde_json::from_slice(&text).map_err(|e| Some(e.to_string())));
            state
                .map_err(|e| {
                    if let Some(e) = e {
                        eprintln!("{}: {e}", path.display());
                        // For a look at it later. The next save would replace it.
                        let _ = fs::copy(path, path.with_extension("broken"));
                    }
                })
                .ok()
        });
        let mut state: State = state.unwrap_or_else(State::new);
        state.settings.limit();
        (Self { path, kept: State::default(), good }, state)
    }

    fn write(&self, state: &State) -> io::Result<()> {
        let folder = self.path.parent().unwrap();
        fs::create_dir_all(folder)?;
        let new = self.path.with_extension("new");
        let mut file = File::create(&new)?;
        file.write_all(&serde_json::to_vec_pretty(state)?)?;
        file.sync_all()?;
        // A copy, so that there is a good one at every moment.
        let old = self.path.with_extension("old");
        if self.good {
            let _ = fs::remove_file(&old);
            let _ = fs::hard_link(&self.path, &old);
        }
        fs::rename(&new, &self.path)?;
        File::open(folder)?.sync_all()
    }

    /// Only if something changed. How far it looked isn't worth a write: alarms know themselves when they rang.
    pub fn save(&mut self, state: &State) -> io::Result<()> {
        if (State { checked: self.kept.checked, ..state.clone() }) == self.kept {
            return Ok(());
        }
        self.kept = state.clone();
        let done = self.write(state);
        match &done {
            Ok(()) => self.good = true,
            Err(e) => {
                eprintln!("{}: {e}", self.path.display());
                let _ = fs::remove_file(self.path.with_extension("new"));
                // Tried again next time.
                self.kept = State::default()
            }
        }
        done
    }
}
