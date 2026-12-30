//! When a computer with Linux is switched off, Bluetooth ends together with the
//! programs, and then nobody can tell the trainer anything. `logind` says so a
//! little earlier to whoever asks, and waits for a few seconds, usually 5, for
//! whoever has asked for that as well. All of it happens on a thread of its
//! own: a bus that hangs must not hold up a ride.

use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use takeapull_core::text;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use zbus::Result;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::OwnedFd;

/// `logind` may be told to wait for much longer than its usual 5 s, Ubuntu does.
/// A trainer that says nothing for so long will not say anything any more, and
/// nobody waits half a minute for a computer to go off.
const HOLDS_UP: Duration = Duration::from_millis(4500);

/// `logind` waits until this file is closed.
type Holds = Mutex<Option<OwnedFd>>;

/// The computer goes on for as long as this is there, up to [`HOLDS_UP`] and the
/// limit of `logind`.
pub struct Session {
    told: UnboundedReceiver<()>,
    _holds: Arc<Holds>,
}

impl Session {
    pub fn new() -> Self {
        let (tells, told) = unbounded_channel();
        let holds = Arc::new(Holds::default());
        let own = Arc::downgrade(&holds);
        // It ends with the program.
        std::thread::spawn(move || {
            if let Err(error) = listen(&tells, &own) {
                text::note(format!("The end of the session will not be heard: {error}"));
            }
        });
        Self {
            told,
            _holds: holds,
        }
    }

    pub async fn ends(&mut self) {
        if self.told.recv().await.is_none() {
            std::future::pending().await
        }
    }
}

fn listen(tells: &UnboundedSender<()>, holds: &Weak<Holds>) -> Result<()> {
    let manager = Proxy::new_owned(
        Connection::system()?,
        "org.freedesktop.login1",
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    )?;
    // First of all, or the word could come between the two.
    let ends = manager.receive_signal("PrepareForShutdown")?;
    let why = "The trainer has to let go first";
    let file = manager.call("Inhibit", &("shutdown", "Take a Pull", why, "delay"))?;
    let Some(own) = holds.upgrade() else {
        return Ok(());
    };
    *own.lock().unwrap_or_else(PoisonError::into_inner) = Some(file);
    drop(own);
    for word in ends {
        // No: it was called off.
        if word.body().deserialize()? {
            if tells.send(()).is_err() {
                break;
            }
            std::thread::sleep(HOLDS_UP);
            let_go_on(holds);
        }
    }
    Ok(())
}

/// Nothing holds the computer up any more, whether the program still runs or
/// not.
fn let_go_on(holds: &Weak<Holds>) {
    if let Some(own) = holds.upgrade() {
        own.lock().unwrap_or_else(PoisonError::into_inner).take();
    }
}
