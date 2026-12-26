//! One alarm, and when it rings.
use crate::time::{DAY, Now, local, moment};
use jiff::{
    ToSpan,
    civil::{Date, Weekday},
    tz::TimeZone,
};
use serde::{Deserialize, Serialize};

/// Days of the week, one bit each from Monday on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Days(pub u8);

impl Days {
    pub const WORK: Self = Self(0b001_1111);
    pub const WEEKEND: Self = Self(0b110_0000);
    pub const ALL: Self = Self(0b111_1111);

    pub fn is_empty(self) -> bool {
        self.0 & Self::ALL.0 == 0
    }

    pub fn has(self, day: Weekday) -> bool {
        self.0 >> day.to_monday_zero_offset() & 1 == 1
    }

    pub fn set(&mut self, day: Weekday, on: bool) {
        let bit = 1 << day.to_monday_zero_offset();
        if on { self.0 |= bit } else { self.0 &= !bit }
    }
}

/// Something else than usual on one day.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub date: Date,
    /// None: it doesn't ring that day.
    pub to: Option<(i8, i8)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alarm {
    /// 0 for a new one.
    pub id: u32,
    pub time: (i8, i8),
    pub name: String,
    pub days: Days,
    pub on: bool,
    /// The name of a built-in sound, or a path.
    pub sound: String,
    /// Minutes of sleep before it. 0: no reminder.
    pub bedtime: u16,
    /// Only for one with days.
    pub change: Option<Change>,
    /// Only for one without days: when it rings.
    pub date: Option<Date>,
    /// The last time it was due, so that it doesn't ring twice when the clock is set back a little.
    pub rang: i64,
    /// For one with days, the day of that. It rings once a day at most, also after a change or in another time zone.
    pub rang_on: Option<Date>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ring {
    pub at: i64,
    pub date: Date,
}

impl Alarm {
    pub fn repeats(&self) -> bool {
        !self.days.is_empty()
    }

    /// The first time after `after` when it rings.
    pub fn next(&self, after: i64, zone: &TimeZone) -> Option<Ring> {
        self.find(after, zone, self.change)
    }

    /// The same without the change for one day.
    pub fn next_usual(&self, after: i64, zone: &TimeZone) -> Option<Ring> {
        self.find(after, zone, None)
    }

    fn find(&self, after: i64, zone: &TimeZone, change: Option<Change>) -> Option<Ring> {
        if !self.on {
            return None;
        }
        // One further ahead comes from a clock that was wrong.
        let trust = self.rang - after < DAY;
        let after = if trust { after.max(self.rang) } else { after };
        if !self.repeats() {
            let date = self.date?;
            return moment(date, self.time, zone).filter(|at| *at > after).map(|at| Ring { at, date });
        }
        let first = local(after, zone).date();
        (0..=15).find_map(|day| {
            let date = first.checked_add(day.days()).ok()?;
            if !self.days.has(date.weekday()) || trust && self.rang_on == Some(date) {
                return None;
            }
            let time = match change.filter(|change| change.date == date) {
                Some(change) => change.to?,
                None => self.time,
            };
            moment(date, time, zone).filter(|at| *at > after).map(|at| Ring { at, date })
        })
    }

    /// Switches it. Either way, a change for one day is gone. One without days gets the next day on which its time is
    /// still to come.
    pub fn switch(&mut self, on: bool, now: &Now) {
        self.on = on;
        self.change = None;
        self.date = None;
        if on && !self.repeats() {
            let today = now.today();
            self.date = (0..=2).filter_map(|day| today.checked_add(day.days()).ok()).find(|date| {
                // It may have been moved back after it rang.
                moment(*date, self.time, &now.zone).is_some_and(|at| at > now.wall)
            });
            self.rang = 0
        }
    }

    /// The time on this day, if it is changed for it.
    pub fn changed(&self, ring: Ring) -> Option<(i8, i8)> {
        self.change.filter(|change| change.date == ring.date)?.to
    }
}
