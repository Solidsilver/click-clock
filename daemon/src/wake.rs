//! Timers of the kernel. One of them wakes the phone from sleep.
//!
//! This is all that Click Clock asks of the phone to wake up. Something more reliable can take its place here.
use click_clock_core::Due;
use std::{
    fs::File,
    io::{self, Read},
    os::fd::{AsRawFd, FromRawFd, RawFd},
};

struct Timer(File);

impl Timer {
    fn new(clock: libc::clockid_t) -> io::Result<Self> {
        // SAFETY: takes numbers, and gives a descriptor of our own.
        match unsafe { libc::timerfd_create(clock, libc::TFD_NONBLOCK | libc::TFD_CLOEXEC) } {
            -1 => Err(io::Error::last_os_error()),
            fd => Ok(Self(unsafe { File::from_raw_fd(fd) })),
        }
    }

    /// In milliseconds. None turns it off.
    fn set(&self, wait: Option<i64>) {
        // 0 would turn it off as well.
        let wait = wait.map_or(0, |wait| wait.max(1));
        self.arm(0, wait)
    }

    fn arm(&self, flags: libc::c_int, at: i64) {
        // SAFETY: all zeros is valid, and the call only reads it.
        let done = unsafe {
            let mut when: libc::itimerspec = std::mem::zeroed();
            when.it_value.tv_sec = (at / 1000) as _;
            when.it_value.tv_nsec = (at % 1000 * 1_000_000) as _;
            libc::timerfd_settime(self.0.as_raw_fd(), flags, &when, std::ptr::null_mut())
        };
        if done < 0 {
            eprintln!("timer: {}", io::Error::last_os_error())
        }
    }
}

pub struct Wake {
    /// Wakes the phone.
    wake: Timer,
    /// Goes off late if the phone sleeps.
    calm: Timer,
    /// Never goes off, but tells when the clock is set.
    jump: Timer,
}

impl Wake {
    pub fn new() -> io::Result<Self> {
        let wake = Timer::new(libc::CLOCK_BOOTTIME_ALARM).or_else(|e| {
            eprintln!("Alarms can't wake the phone: {e}. The service needs CAP_WAKE_ALARM.");
            Timer::new(libc::CLOCK_BOOTTIME)
        })?;
        let wake = Self { wake, calm: Timer::new(libc::CLOCK_BOOTTIME)?, jump: Timer::new(libc::CLOCK_REALTIME)? };
        wake.watch_clock();
        // Only for this service. A window that has it too may not ask the desktop whether it is dark or light.
        // SAFETY: takes numbers.
        unsafe { libc::prctl(libc::PR_CAP_AMBIENT, libc::PR_CAP_AMBIENT_CLEAR_ALL, 0, 0, 0) };
        Ok(wake)
    }

    fn watch_clock(&self) {
        let never = i64::from(i32::MAX) * 1000;
        self.jump.arm(libc::TFD_TIMER_ABSTIME | libc::TFD_TIMER_CANCEL_ON_SET, never)
    }

    pub fn set(&self, due: Due) {
        self.wake.set(due.wake);
        self.calm.set(due.calm)
    }

    pub fn fds(&self) -> [RawFd; 3] {
        [&self.wake, &self.calm, &self.jump].map(|timer| timer.0.as_raw_fd())
    }

    /// Call when one of them has something to read. Whether the clock was set.
    pub fn read(&self) -> bool {
        let mut set = false;
        for timer in [&self.wake, &self.calm, &self.jump] {
            let read = (&timer.0).read(&mut [0; 8]);
            if read.is_err_and(|e| e.raw_os_error() == Some(libc::ECANCELED)) {
                println!("the clock was set");
                self.watch_clock();
                set = true
            }
        }
        set
    }
}
