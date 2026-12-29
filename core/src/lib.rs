//! Alarms, timers and the stopwatch of Click Clock. Nothing here but `Clock` asks for the time: whoever uses it says what time it
//! is, and it says what rings, and when to ask again.
mod alarm;
mod clock;
mod state;
mod tick;
pub mod time;
pub mod words;

pub use alarm::{Alarm, Change, Days, Ring};
pub use clock::Clock;
pub use state::{Bell, Command, Kind, LONGEST, Note, Result, Run, Settings, State, Stopwatch, Timer, Used};
pub use tick::{Due, EARLY, Event};
pub use time::{Deadline, Now};

pub use jiff;

/// The sounds that Click Clock makes itself: how they are kept, and their names. Any other sound is a path.
pub const SOUNDS: [(&str, &str); 4] =
    [("bell", "Slow bell"), ("marimba", "Marimba"), ("rise", "Rising"), ("beeps", "Beeps")];

/// Where the service is on the session bus.
pub mod bus {
    pub const NAME: &str = "io.github.solidsilver.ClickClock.Daemon";
    pub const PATH: &str = "/io/github/solidsilver/ClickClock/Daemon";
    /// For Click Clock's own windows. The state and the commands are JSON.
    pub const CONTROL: &str = "io.github.solidsilver.ClickClock.Control";
    /// For other programs, like the clock on the dark screen.
    pub const CLOCK: &str = "io.github.solidsilver.ClickClock.Clock";
}
