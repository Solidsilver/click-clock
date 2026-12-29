//! Everything that is kept, and what can be done with it.
use crate::{
    alarm::{Alarm, Change},
    time::{Deadline, Now, SECOND},
};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Run {
    Until(Deadline),
    /// What is left, in milliseconds.
    Paused(i64),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Timer {
    pub id: u32,
    pub name: String,
    pub length: i64,
    pub run: Run,
}

impl Timer {
    pub fn left(&self, now: &Now) -> i64 {
        match self.run {
            Run::Until(end) => end.left(now).max(0),
            Run::Paused(left) => left,
        }
    }

    pub fn is_paused(&self) -> bool {
        matches!(self.run, Run::Paused(_))
    }
}

/// A length that was used before, to start it again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Used {
    pub name: String,
    pub length: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stopwatch {
    /// When it was started, if it runs.
    pub since: Option<Deadline>,
    /// Milliseconds from before that.
    pub before: i64,
    pub laps: Vec<i64>,
}

impl Stopwatch {
    pub fn total(&self, now: &Now) -> i64 {
        self.before + self.since.map_or(0, |since| -since.left(now)).max(0)
    }

    /// The lap that isn't over.
    pub fn lap(&self, now: &Now) -> i64 {
        (self.total(now) - self.laps.iter().sum::<i64>()).max(0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// While the phone is in use too.
    pub full_screen: bool,
    /// Also from headphones, not only from the speaker.
    pub headphones: bool,
    /// Seconds until the full volume.
    pub rise: u16,
    pub vibrate: bool,
    pub timer_sound: String,
    /// Minutes, like the next two.
    pub snooze: u16,
    pub give_up: u16,
    /// How often an alarm that nobody answers snoozes by itself.
    pub again: u16,
    /// Minutes before an alarm. 0: no notice.
    pub notice: u16,
    /// A name from `ACCENTS` in click-clock-ui, or `system`.
    pub accent: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            full_screen: false,
            headphones: false,
            rise: 30,
            vibrate: true,
            timer_sound: "marimba".into(),
            snooze: 9,
            give_up: 10,
            again: 3,
            notice: 30,
            accent: "gold".into(),
        }
    }
}

impl Settings {
    /// To what makes sense, whoever wrote them.
    pub fn limit(&mut self) {
        self.rise = self.rise.min(120);
        self.snooze = self.snooze.clamp(1, 60);
        self.give_up = self.give_up.clamp(1, 60);
        self.again = self.again.min(10);
        self.notice = self.notice.min(120)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Alarm,
    Timer,
}

/// Something that rings, or that rang and was snoozed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bell {
    pub kind: Kind,
    /// Of the alarm or the timer. Both may be gone by now.
    pub id: u32,
    pub name: String,
    pub sound: String,
    /// When it was due at first, as a time of day.
    pub at: i64,
    /// Of the timer.
    pub length: i64,
    /// How often it already snoozed by itself.
    pub again: u16,
    /// When it gives up, or rings again.
    pub until: Deadline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Note {
    Notice,
    Bedtime,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub alarms: Vec<Alarm>,
    pub timers: Vec<Timer>,
    pub used: Vec<Used>,
    pub stopwatch: Stopwatch,
    pub settings: Settings,
    /// The first one is what the phone shows and plays.
    pub ringing: Vec<Bell>,
    pub snoozed: Vec<Bell>,
    /// Everything up to this time of day was looked at.
    pub checked: i64,
    /// Which start of the phone `Deadline::boot` belongs to.
    pub start: String,
    /// Which start those belong to that were made before the phone knew the time.
    pub unsure: String,
    /// Reminders that were given: which, of which alarm, and when that rings.
    pub noted: Vec<(Note, u32, i64)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    /// Adds it if its id is 0. It is on afterwards.
    SaveAlarm(Alarm),
    SwitchAlarm(u32, bool),
    /// None as the time: it doesn't ring that day. The usual time: as usual again.
    ChangeDay(u32, Date, Option<(i8, i8)>),
    DeleteAlarm(u32),
    /// One that was deleted, as it was.
    PutBack(Alarm),
    StartTimer(Used),
    PauseTimer(u32),
    ResumeTimer(u32),
    /// Milliseconds.
    ExtendTimer(u32, i64),
    RestartTimer(u32),
    DeleteTimer(u32),
    StartWatch,
    StopWatch,
    Lap,
    ResetWatch,
    /// What rings now: an alarm for the set time, a timer for a minute.
    Snooze,
    /// What rings now.
    Stop,
    /// A snoozed alarm.
    ForgetSnooze(u32),
    Set(Settings),
}

pub type Result<T = ()> = std::result::Result<T, &'static str>;

const GONE: &str = "It is not there any more";
const NO_TIME: &str = "The phone doesn’t know the time yet";
/// Letters of a name, and laps. Nobody needs more, and it has to fit into a message.
const NAME: usize = 100;
const LAPS: usize = 999;
/// How many lengths are remembered.
const USED: usize = 6;
pub const LONGEST: i64 = 100 * crate::time::HOUR - SECOND;

fn short(name: &str) -> String {
    name.trim().chars().take(NAME).collect()
}

impl State {
    pub fn new() -> Self {
        let used = [("Pasta", 11), ("Eggs", 7), ("Nap", 20), ("Tea", 4)];
        let used = used.map(|(name, minutes)| Used { name: name.into(), length: minutes * crate::time::MINUTE });
        Self { used: used.into(), ..Self::default() }
    }

    pub fn alarm(&self, id: u32) -> Option<&Alarm> {
        self.alarms.iter().find(|alarm| alarm.id == id)
    }

    fn alarm_mut(&mut self, id: u32) -> Result<&mut Alarm> {
        self.alarms.iter_mut().find(|alarm| alarm.id == id).ok_or(GONE)
    }

    fn timer_mut(&mut self, id: u32) -> Result<&mut Timer> {
        self.timers.iter_mut().find(|timer| timer.id == id).ok_or(GONE)
    }

    /// Never one that something still there has.
    fn free_id(&self) -> u32 {
        let alarms = self.alarms.iter().map(|alarm| alarm.id);
        let timers = self.timers.iter().map(|timer| timer.id);
        let bells = self.ringing.iter().chain(&self.snoozed).map(|bell| bell.id);
        alarms.chain(timers).chain(bells).max().unwrap_or(0) + 1
    }

    fn start(&mut self, used: Used, now: &Now) {
        let id = self.free_id();
        let run = Run::Until(Deadline::after(used.length, now));
        self.timers.insert(0, Timer { id, name: used.name.clone(), length: used.length, run });
        self.used.retain(|other| *other != used);
        self.used.insert(0, used);
        self.used.truncate(USED)
    }

    pub(crate) fn apply(&mut self, command: Command, now: &Now) -> Result {
        match command {
            Command::SaveAlarm(mut alarm) => {
                let (hour, minute) = alarm.time;
                if !(0..24).contains(&hour) || !(0..60).contains(&minute) {
                    return Err("There is no such time");
                }
                if !alarm.repeats() && !now.is_known() {
                    return Err(NO_TIME);
                }
                alarm.name = short(&alarm.name);
                (alarm.rang, alarm.rang_on) = (0, None);
                alarm.switch(true, now);
                if alarm.id == 0 {
                    alarm.id = self.free_id();
                    self.alarms.push(alarm)
                } else {
                    self.snoozed.retain(|bell| bell.kind != Kind::Alarm || bell.id != alarm.id);
                    // Later than now, so nothing that already rang comes back.
                    let old = self.alarm_mut(alarm.id)?;
                    *old = alarm
                }
            }
            Command::SwitchAlarm(id, on) => {
                let alarm = self.alarm_mut(id)?;
                if on && !alarm.repeats() && !now.is_known() {
                    return Err(NO_TIME);
                }
                alarm.switch(on, now);
                if !on {
                    self.snoozed.retain(|bell| bell.kind != Kind::Alarm || bell.id != id)
                }
            }
            Command::ChangeDay(id, date, to) => {
                let alarm = self.alarm_mut(id)?;
                if !alarm.repeats() {
                    return Err("Only a repeating alarm can change for a day");
                }
                if let Some(time) = to
                    && crate::time::moment(date, time, &now.zone).is_none_or(|at| at <= now.wall)
                {
                    return Err("That time has passed");
                }
                if to.is_some() && alarm.rang_on == Some(date) {
                    // It rang that day already, and is wanted once more.
                    alarm.rang_on = None
                }
                alarm.on = true;
                alarm.change = (to != Some(alarm.time)).then_some(Change { date, to })
            }
            Command::DeleteAlarm(id) => {
                self.alarm_mut(id)?;
                self.alarms.retain(|alarm| alarm.id != id);
                self.snoozed.retain(|bell| bell.kind != Kind::Alarm || bell.id != id)
            }
            Command::PutBack(mut alarm) => {
                if alarm.id == 0 || self.alarm(alarm.id).is_some() {
                    alarm.id = self.free_id()
                }
                alarm.on &= alarm.next(now.wall, &now.zone).is_some();
                self.alarms.push(alarm)
            }
            Command::StartTimer(mut used) => {
                if !(SECOND..=LONGEST).contains(&used.length) {
                    return Err("A timer lasts from a second to 99 hours");
                }
                used.name = short(&used.name);
                self.start(used, now)
            }
            Command::PauseTimer(id) => {
                let timer = self.timer_mut(id)?;
                timer.run = Run::Paused(timer.left(now))
            }
            Command::ResumeTimer(id) => {
                let timer = self.timer_mut(id)?;
                timer.run = Run::Until(Deadline::after(timer.left(now), now))
            }
            Command::ExtendTimer(id, by) => {
                let timer = self.timer_mut(id)?;
                let left = timer.left(now).saturating_add(by).clamp(SECOND, LONGEST);
                timer.length = timer.length.max(left);
                timer.run = if timer.is_paused() { Run::Paused(left) } else { Run::Until(Deadline::after(left, now)) }
            }
            Command::RestartTimer(id) => {
                let timer = self.timer_mut(id)?;
                timer.run = Run::Until(Deadline::after(timer.length, now))
            }
            Command::DeleteTimer(id) => {
                self.timer_mut(id)?;
                self.timers.retain(|timer| timer.id != id)
            }
            Command::StartWatch => {
                self.stopwatch.since.get_or_insert(Deadline::after(0, now));
            }
            Command::StopWatch => {
                self.stopwatch.before = self.stopwatch.total(now);
                self.stopwatch.since = None
            }
            Command::Lap => {
                if self.stopwatch.since.is_some() && self.stopwatch.laps.len() < LAPS {
                    let lap = self.stopwatch.lap(now);
                    self.stopwatch.laps.push(lap)
                }
            }
            Command::ResetWatch => self.stopwatch = Stopwatch::default(),
            Command::Snooze => {
                if self.ringing.is_empty() {
                    return Err(GONE);
                }
                let mut bell = self.ringing.remove(0);
                match bell.kind {
                    Kind::Alarm => {
                        // Someone is there.
                        bell.again = 0;
                        self.snooze(bell, now)
                    }
                    Kind::Timer => {
                        let (id, length) = (self.free_id(), crate::time::MINUTE);
                        let run = Run::Until(Deadline::after(length, now));
                        self.timers.insert(0, Timer { id, name: bell.name, length, run })
                    }
                }
            }
            Command::Stop => {
                if self.ringing.is_empty() {
                    return Err(GONE);
                }
                self.ringing.remove(0);
            }
            Command::ForgetSnooze(id) => self.snoozed.retain(|bell| bell.id != id),
            Command::Set(mut settings) => {
                settings.limit();
                self.settings = settings
            }
        }
        Ok(())
    }

    pub(crate) fn snooze(&mut self, mut bell: Bell, now: &Now) {
        bell.until = Deadline::after(i64::from(self.settings.snooze) * crate::time::MINUTE, now);
        self.snoozed.push(bell)
    }
}
