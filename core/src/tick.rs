//! What happens as time passes.
use crate::{
    alarm::Ring,
    state::{Bell, Command, Kind, Note, Result, Run, State},
    time::{Deadline, MINUTE, Now, SECOND},
};

/// The phone wakes up this long before something rings.
pub const EARLY: i64 = 10 * SECOND;
/// A reminder to go to bed that comes later than this is none.
const LATE: i64 = 15 * MINUTE;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// It is in `State::ringing` now.
    Rings(Bell),
    /// Nobody answered, or the phone was off.
    Missed(Bell),
    Notice {
        alarm: u32,
        name: String,
        ring: Ring,
    },
    Bedtime {
        alarm: u32,
        name: String,
        ring: Ring,
    },
}

/// When to look again, in milliseconds from now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Due {
    /// Even if the phone sleeps then.
    pub wake: Option<i64>,
    /// Can wait until the phone is awake anyway.
    pub calm: Option<i64>,
}

fn sooner(due: &mut Option<i64>, wait: i64) {
    let wait = wait.max(0);
    *due = Some(due.map_or(wait, |due| due.min(wait)))
}

impl State {
    /// After a restart of the phone, only the time of day still means something. So it has to be known first.
    fn resume(&mut self, now: &Now) {
        if self.unsure != now.start {
            self.unsure = now.start.clone();
            // From an earlier start that never knew the time. Nobody knows how long ago that was.
            for deadline in self.deadlines().filter(|deadline| !deadline.has_wall()) {
                deadline.boot = now.boot
            }
        }
        if now.is_known() && self.start != now.start {
            self.start = now.start.clone();
            for deadline in self.deadlines().filter(|deadline| deadline.has_wall()) {
                deadline.follow_wall(now)
            }
        }
    }

    /// Whether what is left of a deadline can be told: always, but for older ones while the time isn't known.
    fn counts(&self, now: &Now) -> impl Fn(&Deadline) -> bool + use<> {
        let same = self.start == now.start;
        move |deadline| same || !deadline.has_wall()
    }

    fn deadlines(&mut self) -> impl Iterator<Item = &mut Deadline> {
        let timers = self.timers.iter_mut().filter_map(|timer| match &mut timer.run {
            Run::Until(end) => Some(end),
            Run::Paused(_) => None,
        });
        let bells = self.ringing.iter_mut().chain(&mut self.snoozed).map(|bell| &mut bell.until);
        timers.chain(bells).chain(&mut self.stopwatch.since)
    }

    /// Call it when something is due, after every command, and when the clock or the time zone was changed.
    pub fn tick(&mut self, now: &Now) -> Vec<Event> {
        let mut events = vec![];
        self.resume(now);
        if !now.is_known() {
            // Timers don't need the time of day.
            self.end_ringing(now, &mut events);
            self.ring_others(now, &mut events);
            return events;
        }
        for deadline in self.deadlines() {
            deadline.follow_clock(now)
        }
        if self.checked == 0 || self.checked > now.wall {
            self.checked = now.wall
        }
        self.end_ringing(now, &mut events);
        self.ring_alarms(now, &mut events);
        self.ring_others(now, &mut events);
        self.remind(now, &mut events);
        self.checked = now.wall;
        events
    }

    /// Does what someone asked for. What was due before that comes first.
    pub fn run(&mut self, command: Command, now: &Now) -> Result<Vec<Event>> {
        let mut events = self.tick(now);
        self.apply(command, now)?;
        events.extend(self.tick(now));
        Ok(events)
    }

    fn give_up(&self) -> i64 {
        i64::from(self.settings.give_up) * MINUTE
    }

    fn end_ringing(&mut self, now: &Now, events: &mut Vec<Event>) {
        let counts = self.counts(now);
        let (over, ringing) = self.ringing.drain(..).partition(|bell| counts(&bell.until) && bell.until.left(now) <= 0);
        self.ringing = ringing;
        for mut bell in Vec::<Bell>::into_iter(over) {
            if bell.kind == Kind::Alarm && bell.again < self.settings.again {
                bell.again += 1;
                self.snooze(bell, now)
            } else {
                events.push(Event::Missed(bell))
            }
        }
    }

    /// `late`: since when it should ring.
    fn ring(&mut self, mut bell: Bell, late: i64, now: &Now, events: &mut Vec<Event>) {
        if late >= self.give_up() {
            return events.push(Event::Missed(bell));
        }
        bell.until = Deadline::after(self.give_up(), now);
        self.snoozed.retain(|other| (other.kind, other.id) != (bell.kind, bell.id));
        self.ringing.retain(|other| (other.kind, other.id) != (bell.kind, bell.id));
        // An alarm goes first, as a timer can wait.
        let place = match bell.kind {
            Kind::Alarm => self.ringing.iter().position(|other| other.kind == Kind::Timer),
            Kind::Timer => None,
        };
        self.ringing.insert(place.unwrap_or(self.ringing.len()), bell.clone());
        events.push(Event::Rings(bell))
    }

    fn ring_alarms(&mut self, now: &Now, events: &mut Vec<Event>) {
        let mut due = vec![];
        for alarm in &mut self.alarms {
            // Of several that passed while the phone was off, only the last counts.
            let (mut last, mut after) = (None, self.checked);
            while let Some(ring) = alarm.next(after, &now.zone).filter(|ring| ring.at <= now.wall) {
                after = ring.at;
                last = Some(ring)
            }
            // In another time zone, the time of one without days may already have passed.
            let lost = alarm.on && !alarm.repeats() && last.is_none() && alarm.next(now.wall, &now.zone).is_none();
            if lost {
                let at = alarm.date.and_then(|date| crate::time::moment(date, alarm.time, &now.zone));
                last = alarm.date.map(|date| Ring { at: at.unwrap_or(now.wall), date })
            }
            if let Some(ring) = last {
                alarm.rang = ring.at;
                alarm.rang_on = Some(ring.date);
                if !alarm.repeats() {
                    alarm.on = false;
                    alarm.date = None
                }
                due.push(Bell {
                    kind: Kind::Alarm,
                    id: alarm.id,
                    name: alarm.name.clone(),
                    sound: alarm.sound.clone(),
                    at: ring.at,
                    length: 0,
                    again: 0,
                    until: Deadline::after(0, now),
                })
            }
            if alarm.change.is_some_and(|change| change.date < now.today()) {
                alarm.change = None
            }
        }
        for bell in due {
            let late = now.wall - bell.at;
            self.ring(bell, late, now, events)
        }
    }

    fn ring_others(&mut self, now: &Now, events: &mut Vec<Event>) {
        let counts = self.counts(now);
        let (due, snoozed) = self.snoozed.drain(..).partition(|bell| counts(&bell.until) && bell.until.left(now) <= 0);
        self.snoozed = snoozed;
        for bell in Vec::<Bell>::into_iter(due) {
            let late = -bell.until.left(now);
            self.ring(bell, late, now, events)
        }
        let mut due = vec![];
        self.timers.retain(|timer| match timer.run {
            Run::Until(end) if counts(&end) && end.left(now) <= 0 => {
                due.push(Bell {
                    kind: Kind::Timer,
                    id: timer.id,
                    name: timer.name.clone(),
                    sound: String::new(),
                    at: end.wall,
                    length: timer.length,
                    again: 0,
                    until: end,
                });
                false
            }
            _ => true,
        });
        due.sort_by_key(|bell| bell.at);
        for mut bell in due {
            bell.sound = self.settings.timer_sound.clone();
            let late = -bell.until.left(now);
            self.ring(bell, late, now, events)
        }
    }

    /// Which reminders come when: which, the alarm, when to give it, and for what.
    fn notes(&self, now: &Now) -> Vec<(Note, u32, i64, Ring)> {
        let notice = i64::from(self.settings.notice) * MINUTE;
        let mut notes = vec![];
        for alarm in &self.alarms {
            let Some(ring) = alarm.next(now.wall, &now.zone) else { continue };
            if notice > 0 {
                notes.push((Note::Notice, alarm.id, ring.at - notice, ring))
            }
            if alarm.bedtime > 0 {
                notes.push((Note::Bedtime, alarm.id, ring.at - i64::from(alarm.bedtime) * MINUTE, ring))
            }
        }
        notes.retain(|(note, id, _, ring)| !self.noted.contains(&(*note, *id, ring.at)));
        notes
    }

    fn remind(&mut self, now: &Now, events: &mut Vec<Event>) {
        self.noted.retain(|(_, _, at)| *at > now.wall);
        for (note, id, at, ring) in self.notes(now) {
            if at > now.wall {
                continue;
            }
            self.noted.push((note, id, ring.at));
            let name = self.alarm(id).map(|alarm| alarm.name.clone()).unwrap_or_default();
            match note {
                // One that is set for in ten minutes needs no notice, and neither does one that is about to ring.
                Note::Notice if self.checked < at && ring.at - now.wall > MINUTE => {
                    events.push(Event::Notice { alarm: id, name, ring })
                }
                Note::Bedtime if now.wall - at < LATE && self.checked < at => {
                    events.push(Event::Bedtime { alarm: id, name, ring })
                }
                _ => {}
            }
        }
    }

    /// Whether the notice for this is still right.
    pub fn is_ahead(&self, alarm: u32, at: i64, now: &Now) -> bool {
        self.alarm(alarm).and_then(|alarm| alarm.next(now.wall, &now.zone)).is_some_and(|ring| ring.at == at)
    }

    /// What rings next, snoozed alarms included: when, and its name.
    pub fn next_alarm(&self, now: &Now) -> Option<(i64, &str)> {
        let alarms = self.alarms.iter().filter_map(|a| Some((a.next(now.wall, &now.zone)?.at, a.name.as_str())));
        let snoozed = self.snoozed.iter().map(|bell| (bell.until.wall, bell.name.as_str()));
        alarms.chain(snoozed).min_by_key(|(at, _)| *at)
    }

    pub fn due(&self, now: &Now) -> Due {
        let mut due = Due::default();
        for wait in self.waits(now) {
            sooner(&mut due.wake, if wait > EARLY { wait - EARLY } else { wait })
        }
        let counts = self.counts(now);
        for bell in self.ringing.iter().filter(|bell| counts(&bell.until)) {
            sooner(&mut due.wake, bell.until.left(now))
        }
        if !now.is_known() {
            // The change of the clock is noticed, but better to look now and then.
            due.calm = Some(MINUTE);
            return due;
        }
        for (note, _, at, _) in self.notes(now) {
            sooner(if note == Note::Bedtime { &mut due.wake } else { &mut due.calm }, at - now.wall)
        }
        due
    }

    /// Whether something rings, or will in a moment. The phone must not sleep then.
    pub fn is_near(&self, now: &Now) -> bool {
        // A bit more than `EARLY`: during a long sleep, the two clocks don't go exactly alike.
        !self.ringing.is_empty() || self.waits(now).any(|wait| wait <= EARLY + 2 * SECOND)
    }

    /// How long until each thing rings.
    fn waits(&self, now: &Now) -> impl Iterator<Item = i64> {
        let known = now.is_known();
        let alarms = self.alarms.iter().filter(move |_| known);
        let alarms = alarms.filter_map(|alarm| Some(alarm.next(now.wall, &now.zone)?.at - now.wall));
        let timers = self.timers.iter().filter_map(|timer| match timer.run {
            Run::Until(end) => Some(end),
            Run::Paused(_) => None,
        });
        let ends = timers.chain(self.snoozed.iter().map(|bell| bell.until)).filter(self.counts(now));
        alarms.chain(ends.map(|end| end.left(now)))
    }
}
