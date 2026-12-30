//! Whole days and nights, as the service runs them.
use click_clock_core::{
    Alarm, Command, Days, EARLY, Event, Kind, Now, Settings, State, Used,
    jiff::{civil::DateTime, tz::TimeZone},
    time::{DAY, HOUR, MINUTE, SECOND},
    words::{self, Style},
};

struct Phone {
    state: State,
    now: Now,
    /// When what happened, as `Mon 06:45 rings Work`.
    log: Vec<String>,
}

fn at(text: &str, zone: &TimeZone) -> i64 {
    text.parse::<DateTime>().unwrap().to_zoned(zone.clone()).unwrap().timestamp().as_millisecond()
}

impl Phone {
    /// Wakes up only when the state asks for it.
    fn new(start: &str) -> Self {
        Self::in_zone(start, "America/Los_Angeles")
    }

    fn in_zone(start: &str, zone: &str) -> Self {
        let zone = TimeZone::get(zone).unwrap();
        let now = Now { wall: at(start, &zone), boot: 5000, start: "one".into(), zone };
        let mut phone = Self { state: State::new(), now, log: vec![] };
        phone.tick();
        phone
    }

    fn note(&mut self, events: Vec<Event>) {
        let time = self.now.local().strftime("%a %H:%M").to_string();
        for event in events {
            self.log.push(match event {
                Event::Rings(bell) => format!("{time} rings {}", bell.name),
                Event::Missed(bell) => format!("{time} missed {}", bell.name),
                Event::Notice { name, .. } => format!("{time} notice {name}"),
                Event::Bedtime { name, .. } => format!("{time} bed {name}"),
            })
        }
    }

    fn tick(&mut self) {
        let events = self.state.tick(&self.now);
        self.note(events)
    }

    fn run(&mut self, command: Command) {
        let events = self.state.run(command, &self.now).unwrap();
        self.note(events);
        // What is kept must come back the same.
        let kept = serde_json::to_string(&self.state).unwrap();
        assert_eq!(serde_json::from_str::<State>(&kept).unwrap(), self.state);
    }

    fn pass(&mut self, wait: i64) {
        self.now.wall += wait;
        self.now.boot += wait
    }

    fn until(&mut self, text: &str) {
        let end = at(text, &self.now.zone);
        let mut looks = 0;
        while self.now.wall < end {
            let due = self.state.due(&self.now);
            let wait = [due.wake, due.calm].into_iter().flatten().min().unwrap_or(DAY).max(1);
            self.pass(wait.min(end - self.now.wall));
            self.tick();
            looks += 1;
            assert!(looks < 2000, "it never rests: {due:?}")
        }
    }

    fn alarm(&mut self, name: &str, time: (i8, i8), days: Days) -> u32 {
        self.run(Command::SaveAlarm(Alarm { name: name.into(), time, days, ..Alarm::default() }));
        self.state.alarms.iter().find(|alarm| alarm.name == name).unwrap().id
    }

    fn set(&mut self, change: impl FnOnce(&mut Settings)) {
        let mut settings = self.state.settings.clone();
        change(&mut settings);
        self.run(Command::Set(settings))
    }

    fn quiet(&mut self) {
        self.set(|s| (s.notice, s.again, s.give_up) = (0, 0, 1))
    }

    fn rings(&self) -> Vec<&str> {
        self.log.iter().filter(|line| line.contains("rings")).map(|line| line.as_str()).collect()
    }
}

/// 2026-12-27 is a Sunday.
const SUNDAY: &str = "2026-12-27T23:25";

#[test]
fn weekdays_ring_on_weekdays() {
    let mut phone = Phone::new(SUNDAY);
    phone.quiet();
    phone.alarm("Work", (6, 45), Days::WORK);
    phone.until("2027-01-04T12:00");
    let days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Mon"].map(|day| format!("{day} 06:45 rings Work"));
    assert_eq!(phone.rings(), days);
}

#[test]
fn the_phone_wakes_early_and_rings_on_time() {
    let mut phone = Phone::new(SUNDAY);
    phone.quiet();
    phone.alarm("Work", (6, 45), Days::WORK);
    let wait = 7 * HOUR + 20 * MINUTE;
    assert_eq!(phone.state.due(&phone.now).wake, Some(wait - EARLY));
    phone.pass(wait - EARLY);
    phone.tick();
    assert!(phone.state.is_near(&phone.now) && phone.state.ringing.is_empty());
    assert_eq!(phone.state.due(&phone.now).wake, Some(EARLY));
    phone.pass(EARLY - 1);
    phone.tick();
    assert!(phone.state.ringing.is_empty());
    phone.pass(1);
    phone.tick();
    assert_eq!(phone.state.ringing.len(), 1);
    phone.run(Command::Stop);
    assert!(!phone.state.is_near(&phone.now));
}

#[test]
fn one_without_days_rings_once() {
    let mut phone = Phone::new(SUNDAY);
    phone.quiet();
    let id = phone.alarm("Dentist", (23, 25), Days::default());
    // The time is just now, so it is for tomorrow.
    phone.until("2027-01-03T00:00");
    assert_eq!(phone.rings(), ["Mon 23:25 rings Dentist"]);
    assert!(!phone.state.alarm(id).unwrap().on);
    phone.run(Command::SwitchAlarm(id, true));
    phone.until("2027-01-06T00:00");
    assert_eq!(phone.rings().len(), 2);
}

#[test]
fn a_new_alarm_never_rings_for_the_past() {
    let mut phone = Phone::new(SUNDAY);
    phone.quiet();
    // Nothing looked at the time for an hour.
    phone.pass(HOUR);
    phone.alarm("Work", (0, 10), Days::ALL);
    assert_eq!(phone.log, Vec::<String>::new());
    // Nor is there a notice for one that is less than that away.
    phone.set(|s| s.notice = 30);
    phone.pass(HOUR);
    phone.alarm("Soon", (1, 45), Days::ALL);
    assert_eq!(phone.log, Vec::<String>::new());
}

#[test]
fn a_day_is_skipped_or_changed() {
    let mut phone = Phone::new(SUNDAY);
    phone.quiet();
    let id = phone.alarm("Work", (6, 45), Days::WORK);
    let day = |text: &str| text.parse().unwrap();
    phone.run(Command::ChangeDay(id, day("2026-12-28"), None));
    phone.until("2026-12-29T00:00");
    assert_eq!(phone.rings(), Vec::<&str>::new());
    assert_eq!(phone.state.alarm(id).unwrap().change, None);
    // Earlier: not again at the usual time, even if another day is changed in between.
    phone.run(Command::ChangeDay(id, day("2026-12-29"), Some((6, 0))));
    phone.until("2026-12-29T06:30");
    phone.run(Command::ChangeDay(id, day("2026-12-30"), Some((8, 15))));
    phone.until("2026-12-31T12:00");
    assert_eq!(phone.rings(), ["Tue 06:00 rings Work", "Wed 08:15 rings Work", "Thu 06:45 rings Work"]);
    let passed = Command::ChangeDay(id, day("2026-12-31"), Some((6, 0)));
    assert!(phone.state.run(passed, &phone.now).is_err());
}

#[test]
fn snoozing() {
    let mut phone = Phone::new(SUNDAY);
    phone.set(|s| s.notice = 0);
    phone.alarm("Work", (6, 45), Days::WORK);
    phone.until("2026-12-28T06:45");
    phone.run(Command::Snooze);
    assert!(phone.state.ringing.is_empty());
    assert_eq!(phone.state.next_alarm(&phone.now).unwrap().0, phone.now.wall + 9 * MINUTE);
    phone.until("2026-12-28T06:54");
    phone.run(Command::Stop);
    phone.until("2026-12-28T12:00");
    assert_eq!(phone.log, ["Mon 06:45 rings Work", "Mon 06:54 rings Work"]);
    phone.until("2026-12-29T06:46");
    phone.run(Command::Snooze);
    let id = phone.state.snoozed[0].id;
    phone.run(Command::ForgetSnooze(id));
    phone.until("2026-12-29T12:00");
    assert_eq!(phone.log.len(), 3);
}

#[test]
fn nobody_answers() {
    let mut phone = Phone::new(SUNDAY);
    phone.set(|s| s.notice = 0);
    phone.alarm("Work", (6, 45), Days::WORK);
    phone.until("2026-12-28T12:00");
    let expected = ["06:45 rings", "07:04 rings", "07:23 rings", "07:42 rings", "07:52 missed"];
    assert_eq!(phone.log, expected.map(|line| format!("Mon {line} Work")));
    assert!(phone.state.ringing.is_empty() && phone.state.snoozed.is_empty());
}

#[test]
fn reminders() {
    let mut phone = Phone::new("2026-12-27T20:00");
    phone.set(|s| s.again = 0);
    let alarm = Alarm { name: "Work".into(), time: (6, 45), days: Days::WORK, bedtime: 480, ..Alarm::default() };
    phone.run(Command::SaveAlarm(alarm));
    // For going to bed, the phone wakes up. For the notice it doesn't.
    assert_eq!(phone.state.due(&phone.now).wake, Some(2 * HOUR + 45 * MINUTE));
    phone.until("2026-12-28T06:44");
    assert_eq!(phone.log, ["Sun 22:45 bed Work", "Mon 06:15 notice Work"]);
    let ring = at("2026-12-28T06:45", &phone.now.zone);
    assert!(phone.state.is_ahead(1, ring, &phone.now));
    phone.run(Command::ChangeDay(1, "2026-12-28".parse().unwrap(), None));
    assert!(!phone.state.is_ahead(1, ring, &phone.now));
    phone.until("2026-12-28T20:00");
    assert!(phone.rings().is_empty());
}

#[test]
fn several_timers() {
    let mut phone = Phone::new(SUNDAY);
    phone.set(|s| s.again = 0);
    let start = |name: &str, minutes| Command::StartTimer(Used { name: name.into(), length: minutes * MINUTE });
    phone.run(start("Tea", 4));
    phone.run(start("Bread", 90));
    phone.run(start("Pasta", 11));
    let bread = phone.state.timers[1].id;
    phone.until("2026-12-27T23:26");
    phone.run(Command::PauseTimer(bread));
    phone.until("2026-12-27T23:30");
    phone.run(Command::Snooze);
    assert_eq!(phone.state.timers.len(), 3);
    phone.until("2026-12-27T23:31");
    phone.run(Command::Stop);
    phone.run(Command::ExtendTimer(phone.state.timers[0].id, MINUTE));
    phone.until("2026-12-27T23:38");
    phone.run(Command::Stop);
    phone.run(Command::ResumeTimer(bread));
    assert_eq!(phone.state.timers[0].left(&phone.now), 89 * MINUTE);
    assert_eq!(phone.log, ["Sun 23:29 rings Tea", "Sun 23:31 rings Tea", "Sun 23:37 rings Pasta"]);
    // Used lengths come once, the last one first.
    assert_eq!(phone.state.used[0].name, "Pasta");
    assert_eq!(phone.state.used.iter().filter(|used| used.name == "Tea").count(), 1);
}

#[test]
fn an_alarm_goes_before_a_timer() {
    let mut phone = Phone::new("2026-12-28T06:40");
    phone.set(|s| (s.notice, s.again) = (0, 0));
    phone.alarm("Work", (6, 45), Days::WORK);
    phone.run(Command::StartTimer(Used { name: "Tea".into(), length: 4 * MINUTE }));
    phone.until("2026-12-28T06:45");
    let ringing: Vec<_> = phone.state.ringing.iter().map(|bell| bell.kind).collect();
    assert_eq!(ringing, [Kind::Alarm, Kind::Timer]);
}

#[test]
fn a_timer_ignores_a_change_of_the_clock() {
    let mut phone = Phone::new(SUNDAY);
    phone.quiet();
    phone.run(Command::StartTimer(Used { name: "Tea".into(), length: 4 * MINUTE }));
    phone.now.wall += 3 * HOUR;
    phone.tick();
    assert_eq!(phone.state.timers[0].left(&phone.now), 4 * MINUTE);
    phone.pass(4 * MINUTE);
    phone.tick();
    assert_eq!(phone.log, ["Mon 02:29 rings Tea"]);
}

#[test]
fn after_a_restart() {
    let mut phone = Phone::new(SUNDAY);
    phone.quiet();
    phone.alarm("Work", (6, 45), Days::WORK);
    phone.run(Command::StartTimer(Used { name: "Nap".into(), length: 20 * MINUTE }));
    phone.run(Command::StartWatch);
    // It starts within five minutes, but only finds out the time later.
    let wall = phone.now.wall + 5 * MINUTE;
    phone.now = Now { wall: 1000, boot: 1000, start: "two".into(), zone: phone.now.zone.clone() };
    phone.tick();
    assert!(phone.log.is_empty());
    phone.now.wall = wall;
    phone.tick();
    assert_eq!(phone.state.timers[0].left(&phone.now), 15 * MINUTE);
    assert_eq!(phone.state.stopwatch.total(&phone.now), 5 * MINUTE);
    phone.until("2026-12-28T12:00");
    assert_eq!(phone.rings(), ["Sun 23:45 rings Nap", "Mon 06:45 rings Work"]);
}

#[test]
fn off_at_the_time() {
    let mut phone = Phone::new(SUNDAY);
    phone.set(|s| (s.notice, s.again) = (0, 0));
    phone.alarm("Work", (6, 45), Days::WORK);
    // Off until Wednesday. Only the last one counts, and it is too late to ring.
    phone.pass(2 * DAY + 10 * HOUR);
    phone.tick();
    assert_eq!(phone.log, ["Wed 09:25 missed Work"]);
    // A few minutes late it still rings.
    phone.pass(DAY - 2 * HOUR - 35 * MINUTE);
    phone.tick();
    assert_eq!(phone.log[1], "Thu 06:50 rings Work");
}

#[test]
fn set_back_a_little_it_does_not_ring_twice() {
    let mut phone = Phone::new(SUNDAY);
    phone.set(|s| (s.notice, s.again) = (0, 0));
    phone.alarm("Work", (6, 45), Days::WORK);
    phone.alarm("Once", (6, 45), Days::default());
    phone.until("2026-12-28T06:45");
    phone.run(Command::Stop);
    phone.run(Command::Stop);
    phone.now.wall -= 30 * SECOND;
    phone.tick();
    phone.until("2026-12-28T12:00");
    assert_eq!(phone.rings().len(), 2);
}

#[test]
fn a_clock_that_was_far_ahead() {
    let mut phone = Phone::new(SUNDAY);
    phone.quiet();
    phone.alarm("Work", (6, 45), Days::WORK);
    phone.now.wall += 400 * DAY;
    phone.tick();
    phone.now.wall -= 400 * DAY;
    phone.tick();
    phone.log.clear();
    phone.until("2026-12-28T12:00");
    assert_eq!(phone.rings(), ["Mon 06:45 rings Work"]);
}

#[test]
fn when_the_clocks_change() {
    // On March 14, 2027 there is no 2:30 in Los Angeles, and on November 7 there are two 1:30.
    let mut phone = Phone::new("2027-03-13T12:00");
    phone.quiet();
    phone.alarm("Early", (2, 30), Days::ALL);
    phone.until("2027-03-15T12:00");
    assert_eq!(phone.rings(), ["Sun 03:30 rings Early", "Mon 02:30 rings Early"]);
    let mut phone = Phone::new("2027-11-06T12:00");
    phone.quiet();
    phone.alarm("Early", (1, 30), Days::ALL);
    phone.until("2027-11-08T12:00");
    assert_eq!(phone.rings(), ["Sun 01:30 rings Early", "Mon 01:30 rings Early"]);
}

#[test]
fn travelling() {
    let mut phone = Phone::in_zone("2026-12-28T08:00", "America/New_York");
    phone.quiet();
    phone.alarm("Work", (7, 0), Days::ALL);
    phone.until("2026-12-29T08:00");
    // It is 5:00 in Los Angeles. It rang today, so it doesn't at 7:00 there.
    phone.now.zone = TimeZone::get("America/Los_Angeles").unwrap();
    phone.tick();
    phone.until("2026-12-30T12:00");
    assert_eq!(phone.rings(), ["Tue 07:00 rings Work", "Wed 07:00 rings Work"]);
    // Eastwards, the time of one without days passes on the way. It isn't lost without a word.
    let id = phone.alarm("Call", (13, 0), Days::default());
    phone.now.zone = TimeZone::get("Europe/Berlin").unwrap();
    phone.tick();
    assert!(phone.log.last().unwrap().ends_with("missed Call"), "{:?}", phone.log);
    assert!(!phone.state.alarm(id).unwrap().on);
}

#[test]
fn laps() {
    let mut phone = Phone::new(SUNDAY);
    phone.run(Command::StartWatch);
    phone.pass(61_200);
    phone.run(Command::Lap);
    phone.pass(58_400);
    phone.run(Command::Lap);
    phone.pass(1000);
    phone.run(Command::StopWatch);
    phone.pass(HOUR);
    phone.run(Command::StartWatch);
    phone.pass(500);
    assert_eq!(phone.state.stopwatch.laps, [61_200, 58_400]);
    assert_eq!(phone.state.stopwatch.lap(&phone.now), 1500);
    assert_eq!(words::stopwatch(phone.state.stopwatch.total(&phone.now)), "2:01.10");
    assert_eq!(words::stopwatch(HOUR + 5079), "1:00:05.07");
}

#[test]
fn unknown_or_missing_settings_are_no_trouble() {
    let state: State = serde_json::from_str(r#"{"settings":{"snooze":5,"later":1},"alarms":[{"id":3}]}"#).unwrap();
    assert_eq!((state.settings.snooze, state.settings.give_up, state.alarms.len()), (5, 10, 1));
}

#[test]
fn how_times_are_said() {
    let phone = Phone::new(SUNDAY);
    let (day, twelve) = (Style::default(), Style { twelve: true });
    assert_eq!(day.time((6, 5)), "6:05");
    let times = [(0, 0), (9, 30), (12, 0), (23, 59)].map(|time| twelve.time(time).replace('\u{a0}', " "));
    assert_eq!(times, ["12:00 AM", "9:30 AM", "12:00 PM", "11:59 PM"]);
    let wait = |ms| words::wait_text(ms).replace('\u{a0}', " ");
    assert_eq!(wait(7 * HOUR + 20 * MINUTE), "7 h 20 min");
    assert_eq!(wait(7 * HOUR + 19 * MINUTE + 1000), "7 h 20 min");
    assert_eq!((wait(0), wait(2 * DAY + 3 * HOUR), wait(DAY)), ("1 min".into(), "2 d 3 h".into(), "1 d".into()));
    assert_eq!(words::length(90 * MINUTE + 5000).replace('\u{a0}', " "), "1 h 30 min 5 s");
    assert_eq!(
        (words::countdown(1), words::countdown(0), words::countdown(3_601_000)),
        ("0:01".into(), "0:00".into(), "1:00:01".into())
    );
    let of = |text: &str| words::day(text.parse().unwrap(), &phone.now);
    assert_eq!(
        [of("2026-12-27"), of("2026-12-28"), of("2027-01-02"), of("2027-01-03")],
        ["today", "tomorrow", "Saturday", "Jan 3"]
    );
    assert_eq!(words::repeats(Days(0b1010)), "Tue, Thu");
}

#[test]
fn a_timer_from_before_the_time_is_known() {
    let mut phone = Phone::new("2026-12-28T06:00");
    phone.run(Command::StartTimer(Used { name: "Old".into(), length: 20 * MINUTE }));
    let known = phone.now.wall;
    phone.now = Now { wall: 1000, boot: 1000, start: "two".into(), zone: phone.now.zone.clone() };
    phone.tick();
    let once = Alarm { time: (7, 0), ..Alarm::default() };
    assert!(phone.state.run(Command::SaveAlarm(once), &phone.now).is_err());
    phone.log.clear();
    phone.run(Command::StartTimer(Used { name: "Short".into(), length: MINUTE }));
    phone.run(Command::StartTimer(Used { name: "New".into(), length: 10 * MINUTE }));
    phone.run(Command::StartWatch);
    assert_eq!(phone.state.due(&phone.now).wake, Some(MINUTE - EARLY));
    phone.pass(MINUTE);
    phone.tick();
    assert_eq!(phone.state.ringing[0].name, "Short");
    phone.run(Command::Stop);
    // Now it finds out.
    phone.now.wall = known + 5 * MINUTE;
    phone.tick();
    assert_eq!(phone.state.stopwatch.total(&phone.now), MINUTE);
    phone.log.clear();
    phone.until("2026-12-28T06:30");
    assert_eq!(
        phone.log,
        ["Mon 06:14 rings New", "Mon 06:20 rings Old", "Mon 06:24 missed New", "Mon 06:30 missed Old"]
    );
}

#[test]
fn another_time_after_it_rang() {
    let mut phone = Phone::new("2026-12-28T06:00");
    let id = phone.alarm("Work", (6, 45), Days::WORK);
    phone.until("2026-12-28T06:46");
    phone.run(Command::Stop);
    phone.run(Command::ChangeDay(id, phone.now.today(), Some((7, 30))));
    phone.log.clear();
    phone.until("2026-12-28T07:31");
    assert_eq!(phone.log, ["Mon 07:00 notice Work", "Mon 07:30 rings Work"]);
    phone.run(Command::Stop);
    assert!(phone.state.run(Command::ChangeDay(id, phone.now.today(), Some((99, 0))), &phone.now).is_err());
}

#[test]
fn a_deleted_one_comes_back_as_it_was() {
    let mut phone = Phone::new("2026-12-28T06:00");
    let id = phone.alarm("Work", (6, 45), Days::WORK);
    let tomorrow = phone.now.today().tomorrow().unwrap();
    phone.run(Command::ChangeDay(id, tomorrow, None));
    let off = phone.alarm("Off", (9, 0), Days(0));
    phone.run(Command::SwitchAlarm(off, false));
    for id in [id, off] {
        let old = phone.state.alarm(id).unwrap().clone();
        phone.run(Command::DeleteAlarm(id));
        phone.run(Command::PutBack(old.clone()));
        assert_eq!(phone.state.alarm(id), Some(&old));
    }
}
