//! What asks a program to end from outside its window or its prompt. Whoever
//! listens has to let go of the trainer before it ends.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

use std::io;
use std::time::Duration;

#[cfg(target_os = "linux")]
use linux::Session;
#[cfg(windows)]
use windows::Session;

/// How long after its terminal is gone a program may have to wait for the
/// signal that says so: the shell between the two ends first.
pub const SIGNAL_LATE: Duration = Duration::from_millis(500);

/// The exit code of a program that was ended from outside.
pub const ENDED_FROM_OUTSIDE: u8 = 130;

/// Who asks for the end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// The rider, with Ctrl-C.
    CtrlC,
    /// Nobody may be there any more: the terminal was closed, the system ends
    /// the program, or the rider logs out or switches the computer off.
    FromOutside,
}

/// Everything that ends a program unless it listens. As long as this is there
/// the system leaves the end to the program, also when nobody waits for
/// [`Signals::next`]: keep it until the trainer has let go. Without it a second
/// signal would end the program at once on Windows. The end of the session waits
/// for it as well, for some seconds.
pub struct Signals {
    listeners: Listeners,
    session: Session,
    from_outside: bool,
}

impl Signals {
    /// Call it inside a tokio runtime.
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            listeners: Listeners::new()?,
            session: Session::new(),
            from_outside: false,
        })
    }

    pub async fn next(&mut self) -> Asked {
        let by = tokio::select! {
            by = self.listeners.next() => by,
            () = self.session.ends() => Asked::FromOutside,
        };
        self.from_outside |= by == Asked::FromOutside;
        by
    }

    /// Waits until the end is asked for from outside, unless it was before.
    pub async fn from_outside(&mut self) {
        while !self.from_outside {
            self.next().await;
        }
    }
}

/// A Mac quits every program with a window before it goes on, and a terminal ends
/// those in it.
#[cfg(not(any(windows, target_os = "linux")))]
struct Session;

#[cfg(not(any(windows, target_os = "linux")))]
impl Session {
    fn new() -> Self {
        Self
    }

    async fn ends(&mut self) {
        std::future::pending().await
    }
}

#[cfg(unix)]
struct Listeners([tokio::signal::unix::Signal; 3]);

#[cfg(unix)]
impl Listeners {
    fn new() -> io::Result<Self> {
        use tokio::signal::unix::{SignalKind, signal};
        Ok(Self([
            signal(SignalKind::interrupt())?,
            signal(SignalKind::terminate())?,
            signal(SignalKind::hangup())?,
        ]))
    }

    async fn next(&mut self) -> Asked {
        let [interrupt, terminate, hangup] = &mut self.0;
        tokio::select! {
            _ = interrupt.recv() => Asked::CtrlC,
            _ = terminate.recv() => Asked::FromOutside,
            _ = hangup.recv() => Asked::FromOutside,
        }
    }
}

/// The same on Windows, which gives a program some 5 s after its window was
/// closed.
#[cfg(windows)]
struct Listeners {
    ctrl_c: tokio::signal::windows::CtrlC,
    ctrl_break: tokio::signal::windows::CtrlBreak,
    close: tokio::signal::windows::CtrlClose,
    logoff: tokio::signal::windows::CtrlLogoff,
    shutdown: tokio::signal::windows::CtrlShutdown,
}

#[cfg(windows)]
impl Listeners {
    fn new() -> io::Result<Self> {
        use tokio::signal::windows;
        Ok(Self {
            ctrl_c: windows::ctrl_c()?,
            ctrl_break: windows::ctrl_break()?,
            close: windows::ctrl_close()?,
            logoff: windows::ctrl_logoff()?,
            shutdown: windows::ctrl_shutdown()?,
        })
    }

    async fn next(&mut self) -> Asked {
        tokio::select! {
            _ = self.ctrl_c.recv() => Asked::CtrlC,
            _ = self.ctrl_break.recv() => Asked::CtrlC,
            _ = self.close.recv() => Asked::FromOutside,
            _ = self.logoff.recv() => Asked::FromOutside,
            _ = self.shutdown.recv() => Asked::FromOutside,
        }
    }
}
