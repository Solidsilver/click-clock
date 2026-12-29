//! Asks the phone for the time.
use crate::Now;
use jiff::tz::TimeZone;
use std::fs;

pub struct Clock {
    zone: TimeZone,
    start: String,
    /// Only in tests.
    ahead: i64,
}

fn read(clock: libc::clockid_t) -> i64 {
    let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: writes only to `time`.
    unsafe { libc::clock_gettime(clock, &mut time) };
    time.tv_sec * 1000 + time.tv_nsec / 1_000_000
}

impl Default for Clock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock {
    pub fn new() -> Self {
        let start = fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default().trim().into();
        let mut clock = Self { zone: TimeZone::UTC, start, ahead: 0 };
        clock.read_zone();
        #[cfg(feature = "look")]
        if let Ok(time) = std::env::var("CLICK_CLOCK_LOOK_NOW") {
            let time: jiff::civil::DateTime = time.parse().expect("CLICK_CLOCK_LOOK_NOW");
            let time = time.to_zoned(clock.zone.clone()).unwrap().timestamp().as_millisecond();
            clock.ahead = time - read(libc::CLOCK_REALTIME)
        }
        clock
    }

    /// Again when it was changed. jiff itself would only notice after minutes.
    pub fn read_zone(&mut self) {
        let zone = fs::read("/etc/localtime").map_err(|e| e.to_string());
        match zone.and_then(|data| TimeZone::tzif("local", &data).map_err(|e| e.to_string())) {
            Ok(zone) => self.zone = zone,
            Err(e) => eprintln!("/etc/localtime: {e}"),
        }
    }

    pub fn now(&self) -> Now {
        Now {
            wall: read(libc::CLOCK_REALTIME) + self.ahead,
            boot: read(libc::CLOCK_BOOTTIME),
            start: self.start.clone(),
            zone: self.zone.clone(),
        }
    }
}
