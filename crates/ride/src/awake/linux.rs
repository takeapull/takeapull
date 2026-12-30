//! Linux is asked over D-Bus, and which of its programs listens depends on the desktop. Whatever has been asked for ends
//! with the connection. All of it happens on a thread of its own: a bus that hangs must not hold up a ride.
use super::Keeps;
use std::{
    collections::HashMap,
    convert::Infallible,
    sync::mpsc::{Sender, channel},
};
use takeapull_core::text;
use zbus::{
    Result,
    blocking::Connection,
    zvariant::{OwnedFd, Value},
};

const NAME: &str = "Take a Pull";
/// What the portal calls the sleep of the computer, and that of the display.
const SLEEP: u32 = 4;
const IDLE: u32 = 8;

/// The system is asked until this is dropped.
pub struct Asked(#[expect(dead_code, reason = "its end is what counts")] Sender<Infallible>);

/// Whatever has to stay there meanwhile.
type Stays = Box<dyn Send>;

impl Asked {
    pub fn new(keeps: Keeps) -> Self {
        let (own, ends) = channel();
        std::thread::spawn(move || {
            let asked = match keeps {
                Keeps::App => [login(keeps), portal(keeps, SLEEP)],
                Keeps::Display => [screen(keeps), portal(keeps, IDLE)],
            };
            if let [Err(first), Err(second)] = &asked {
                text::note(format!(
                    "Nothing here keeps the computer awake: {first}; {second}"
                ));
            }
            let _ = ends.recv();
        });
        Self(own)
    }
}

/// The computer does not sleep because nobody touches it.
fn login(keeps: Keeps) -> Result<Stays> {
    let bus = Connection::system()?;
    let manager = "org.freedesktop.login1.Manager";
    let told = bus.call_method(
        Some("org.freedesktop.login1"),
        "/org/freedesktop/login1",
        Some(manager),
        "Inhibit",
        &("idle", NAME, keeps.why(), "block"),
    )?;
    // it ends when this file is closed
    let file: OwnedFd = told.body().deserialize()?;
    Ok(Box::new(file))
}

/// The display stays on.
fn screen(keeps: Keeps) -> Result<Stays> {
    let bus = Connection::session()?;
    let name = "org.freedesktop.ScreenSaver";
    let path = "/org/freedesktop/ScreenSaver";
    bus.call_method(
        Some(name),
        path,
        Some(name),
        "Inhibit",
        &(NAME, keeps.why()),
    )?;
    Ok(Box::new(bus))
}

/// The same for desktops that have only the portal, which also knows the sleep of the computer.
fn portal(keeps: Keeps, what: u32) -> Result<Stays> {
    let bus = Connection::session()?;
    let options = HashMap::from([("reason", Value::from(keeps.why()))]);
    bus.call_method(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.portal.Inhibit"),
        "Inhibit",
        &("", what, options),
    )?;
    Ok(Box::new(bus))
}
