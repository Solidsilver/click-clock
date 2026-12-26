//! What time it is, as given by whoever uses this crate.
use jiff::{
    Timestamp, Zoned,
    civil::{Date, Time},
    tz::TimeZone,
};
use serde::{Deserialize, Serialize};

pub const SECOND: i64 = 1000;
pub const MINUTE: i64 = 60 * SECOND;
pub const HOUR: i64 = 60 * MINUTE;
pub const DAY: i64 = 24 * HOUR;

/// Before 2025 the phone doesn't know the time yet. That is so for a moment after it starts.
const KNOWN: i64 = 1_735_689_600_000;

#[derive(Clone, Debug)]
pub struct Now {
    /// The time of day: milliseconds since 1970. It can jump when the clock is set.
    pub wall: i64,
    /// Milliseconds since the phone started, sleep included. It never jumps.
    pub boot: i64,
    /// Different after every start of the phone.
    pub start: String,
    pub zone: TimeZone,
}

impl Now {
    pub fn is_known(&self) -> bool {
        self.wall >= KNOWN
    }

    pub fn local(&self) -> Zoned {
        local(self.wall, &self.zone)
    }

    pub fn today(&self) -> Date {
        self.local().date()
    }
}

pub fn local(wall: i64, zone: &TimeZone) -> Zoned {
    Timestamp::from_millisecond(wall).unwrap_or(Timestamp::UNIX_EPOCH).to_zoned(zone.clone())
}

/// A time that doesn't exist because the clock goes forward is as much later, and of two the first counts.
pub fn moment(date: Date, (hour, minute): (i8, i8), zone: &TimeZone) -> Option<i64> {
    let at = date.to_datetime(Time::new(hour, minute, 0, 0).ok()?).to_zoned(zone.clone()).ok()?;
    Some(at.timestamp().as_millisecond())
}

/// A moment that comes after some time has passed, whatever happens to the time of day.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deadline {
    pub boot: i64,
    /// The same as a time of day. Only this one means something after a restart of the phone.
    pub wall: i64,
}

impl Deadline {
    pub fn after(wait: i64, now: &Now) -> Self {
        Self { boot: now.boot + wait, wall: now.wall + wait }
    }

    /// Not when it was made before the phone knew the time. Then only `boot` means something.
    pub(crate) fn has_wall(&self) -> bool {
        self.wall >= KNOWN
    }

    pub fn left(&self, now: &Now) -> i64 {
        self.boot - now.boot
    }

    /// The clock may have been set.
    pub(crate) fn follow_clock(&mut self, now: &Now) {
        let wall = now.wall + self.left(now);
        // Both clocks are never read at exactly the same time.
        if (wall - self.wall).abs() > SECOND / 2 {
            self.wall = wall
        }
    }

    /// The phone was restarted.
    pub(crate) fn follow_wall(&mut self, now: &Now) {
        self.boot = now.boot + self.wall - now.wall
    }
}
