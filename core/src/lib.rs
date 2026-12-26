//! Alarms, timers and the stopwatch of Epoch. It never asks for the time itself: whoever uses it says what time it is,
//! and it says what rings, and when to ask again.
mod alarm;
mod state;
mod tick;
pub mod time;
pub mod words;

pub use alarm::{Alarm, Change, Days, Ring};
pub use state::{Bell, Command, Kind, LONGEST, Note, Result, Run, Settings, State, Stopwatch, Timer, Used};
pub use tick::{Due, EARLY, Event};
pub use time::{Deadline, Now};

pub use jiff;
