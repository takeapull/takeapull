//! Keeps the computer awake under a ride.
//!
//! macOS slows a program down whose window nobody sees: its timers come late, and with them the second of the engine, the
//! target for the trainer and the tones. It also lets the display sleep when nobody touches the keys, and on a trainer
//! nobody does. A ride asks for neither of it, from "Start" until the trainer has let go. Windows and Linux do much the same.
//!
//! A lid that is closed counts more than any wish. [`Beat`] tells afterwards that the computer has slept, and
//! [`sleepless`] for how long.
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as system;
#[cfg(target_os = "macos")]
use mac as system;
use std::{
    sync::Arc,
    time::{Duration, SystemTime},
};
use tokio::time::Instant;
#[cfg(windows)]
use windows as system;

/// A pause, or a wait for the first pedal stroke, of this length lets the display sleep.
const DIMS: Duration = Duration::from_secs(600);

/// What stays awake.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keeps {
    /// This program, at its full speed, and the computer with it.
    App,
    Display,
}

impl Keeps {
    /// Why, for whoever asks the system who keeps it awake.
    fn why(self) -> &'static str {
        match self {
            Self::App => "A ride is under way",
            Self::Display => "The numbers of a ride are read from afar",
        }
    }
}

/// It stays awake until this is dropped.
pub type Held = Box<dyn Send>;
pub type Holds = Arc<dyn Fn(Keeps) -> Held + Send + Sync>;

/// What stays awake for one ride.
pub struct Stays {
    holds: Holds,
    display: Option<Held>,
    /// When the display may sleep, on a pause.
    dims: Option<Instant>,
    _app: Held,
}

impl Stays {
    /// For a ride that waits for its first pedal stroke.
    pub fn new(holds: Holds, now: Instant) -> Self {
        Self {
            display: Some(holds(Keeps::Display)),
            dims: Some(now + DIMS),
            _app: holds(Keeps::App),
            holds,
        }
    }

    pub fn pause(&mut self, now: Instant) {
        self.dims = self.display.is_some().then_some(now + DIMS);
    }

    pub fn go_on(&mut self) {
        self.dims = None;
        let holds = &self.holds;
        self.display.get_or_insert_with(|| holds(Keeps::Display));
    }

    pub fn dims(&self) -> Option<Instant> {
        self.dims
    }

    pub fn dim(&mut self) {
        (self.dims, self.display) = (None, None);
    }
}

/// Two beats are never this far apart, unless the computer slept.
const SLEPT: Duration = Duration::from_secs(5);

/// Tells whether the computer slept between two beats. By the time of day: the clock of the timers stands still
/// meanwhile on some systems and not on others. A clock that somebody sets forward counts as sleep, too.
pub struct Beat {
    wall: Box<dyn Fn() -> Duration + Send>,
    last: Duration,
}

impl Beat {
    pub fn of_the_system() -> Self {
        let since = |at: SystemTime| at.duration_since(SystemTime::UNIX_EPOCH);
        Self::by(move || since(SystemTime::now()).unwrap_or_default())
    }

    /// For what runs on the clock of a simulator.
    pub fn never() -> Self {
        Self::by(|| Duration::ZERO)
    }

    /// `wall`: a time of day, from any beginning.
    pub fn by(wall: impl Fn() -> Duration + Send + 'static) -> Self {
        Self {
            last: wall(),
            wall: Box::new(wall),
        }
    }

    /// To be called some times a second.
    pub fn has_slept(&mut self) -> bool {
        let now = (self.wall)();
        let last = std::mem::replace(&mut self.last, now);
        now.saturating_sub(last) >= SLEPT
    }
}

/// Goes on while the computer sleeps, on every system, and nobody can set it. From any beginning.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[allow(unsafe_code)]
pub fn sleepless() -> Duration {
    #[cfg(target_os = "macos")]
    const OWN: libc::clockid_t = libc::CLOCK_MONOTONIC_RAW;
    #[cfg(target_os = "linux")]
    const OWN: libc::clockid_t = libc::CLOCK_BOOTTIME;
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: it only writes the time there. Both systems have had this clock for ten years and more.
    unsafe { libc::clock_gettime(OWN, &raw mut now) };
    Duration::new(now.tv_sec as u64, now.tv_nsec as u32)
}

/// The same. The clock of the timers goes on in the sleep of Windows.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn sleepless() -> Duration {
    static FROM: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    FROM.get_or_init(std::time::Instant::now).elapsed()
}

/// Asks the system for it.
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
pub fn hold(keeps: Keeps) -> Held {
    Box::new(system::Asked::new(keeps))
}

/// Nothing is asked of other systems.
#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
pub fn hold(_: Keeps) -> Held {
    Box::new(())
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    /// What the system knows of this program.
    fn asked() -> Vec<String> {
        let own = std::process::Command::new("pmset")
            .args(["-g", "assertions"])
            .output()
            .unwrap();
        let mine = format!("pid {}(", std::process::id());
        let own = String::from_utf8_lossy(&own.stdout).into_owned();
        own.lines()
            .filter(|own| own.contains(&mine))
            .map(str::to_owned)
            .collect()
    }

    #[test]
    #[ignore = "asks the system of this computer to stay awake for a moment"]
    fn the_system_is_asked_and_told_when_it_is_over() {
        let has = |what: &str| asked().iter().any(|own| own.contains(what));
        assert!(asked().is_empty(), "{:?}", asked());
        let app = hold(Keeps::App);
        assert!(has("PreventUserIdleSystemSleep") && !has("PreventUserIdleDisplaySleep"));
        let display = hold(Keeps::Display);
        assert!(has("PreventUserIdleDisplaySleep"), "{:?}", asked());
        // on another thread than it began on
        std::thread::spawn(move || drop(display)).join().unwrap();
        assert!(has("PreventUserIdleSystemSleep") && !has("PreventUserIdleDisplaySleep"));
        drop(app);
        assert!(asked().is_empty(), "{:?}", asked());
    }
}
