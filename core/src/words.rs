//! Times as the app, the notifications and the ringing screen say them.
use crate::{
    alarm::Days,
    time::{DAY, HOUR, MINUTE, Now, SECOND, local},
};
use jiff::{
    civil::{Date, Weekday},
    tz::TimeZone,
};

pub const DAYS: [Weekday; 7] = [
    Weekday::Monday,
    Weekday::Tuesday,
    Weekday::Wednesday,
    Weekday::Thursday,
    Weekday::Friday,
    Weekday::Saturday,
    Weekday::Sunday,
];

/// How the phone writes the time of day.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub twelve: bool,
}

impl Style {
    /// The digits, and AM or PM if needed.
    pub fn parts(self, (hour, minute): (i8, i8)) -> (String, &'static str) {
        if !self.twelve {
            return (format!("{hour}:{minute:02}"), "");
        }
        (format!("{}:{minute:02}", (hour + 11) % 12 + 1), if hour < 12 { "AM" } else { "PM" })
    }

    pub fn time(self, time: (i8, i8)) -> String {
        let (digits, half) = self.parts(time);
        if half.is_empty() { digits } else { format!("{digits}\u{a0}{half}") }
    }

    pub fn at(self, wall: i64, zone: &TimeZone) -> String {
        let at = local(wall, zone);
        self.time((at.hour(), at.minute()))
    }
}

pub fn weekday(day: Weekday) -> &'static str {
    let names = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
    names[day.to_monday_zero_offset() as usize]
}

/// `tomorrow`, `Friday`, or `Jan 9` if it is a week or more away.
pub fn day(date: Date, now: &Now) -> String {
    let away = date.since(now.today()).map_or(0, |span| span.get_days());
    match away {
        0 => "today".into(),
        1 => "tomorrow".into(),
        2..=6 => weekday(date.weekday()).into(),
        _ => date.strftime("%b %-d").to_string(),
    }
}

/// Monday, December 28
pub fn date(wall: i64, zone: &TimeZone) -> String {
    local(wall, zone).strftime("%A, %B %-d").to_string()
}

pub fn repeats(days: Days) -> String {
    match days {
        Days::WORK => "Weekdays".into(),
        Days::WEEKEND => "Weekends".into(),
        Days::ALL => "Every day".into(),
        days => {
            let names: Vec<_> = DAYS.into_iter().filter(|day| days.has(*day)).map(|day| &weekday(day)[..3]).collect();
            names.join(", ")
        }
    }
}

/// The numbers and units of a wait: at most two, minutes rounded up, so that it never says 0.
pub fn wait(wait: i64) -> Vec<(i64, &'static str)> {
    // Up to a moment more doesn't count, or 7 h 20 min would start as 21.
    let minutes = ((wait - SECOND / 2).max(1) as u64).div_ceil(MINUTE as u64) as i64;
    let (days, hours, minutes) = (minutes / (DAY / MINUTE), minutes / 60 % 24, minutes % 60);
    let all = [(days, "d"), (hours, "h"), (if days > 0 { 0 } else { minutes }, "min")];
    all.into_iter().filter(|(number, _)| *number > 0).collect()
}

pub fn wait_text(ms: i64) -> String {
    let parts: Vec<_> = wait(ms).iter().map(|(number, unit)| format!("{number}\u{a0}{unit}")).collect();
    parts.join(" ")
}

/// 11 min, 1 h 30 min, 45 s: a length someone set.
pub fn length(ms: i64) -> String {
    let all = [(ms / HOUR, "h"), (ms / MINUTE % 60, "min"), (ms / SECOND % 60, "s")];
    let parts: Vec<_> = all.iter().filter(|(n, _)| *n > 0).map(|(n, unit)| format!("{n}\u{a0}{unit}")).collect();
    parts.join(" ")
}

/// What is left of a timer. 0:00 only when it is over.
pub fn countdown(ms: i64) -> String {
    clock((ms.max(0) as u64).div_ceil(SECOND as u64) as i64)
}

fn clock(seconds: i64) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

/// With hundredths.
pub fn stopwatch(ms: i64) -> String {
    format!("{}.{:02}", clock(ms / SECOND), ms / 10 % 100)
}
