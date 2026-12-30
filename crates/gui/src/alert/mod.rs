//! One sentence of the system over everything else, for what no screen of the app can say: its window is not there yet, or no
//! longer. A picture and a test never come here. Where the system has no such thing, or none that this app knows, the
//! terminal has to do.
#[cfg(any(target_os = "linux", all(test, unix)))]
#[cfg_attr(test, allow(dead_code))]
mod linux;
#[cfg(all(target_os = "macos", not(test)))]
mod mac;
#[cfg(all(windows, not(test)))]
mod windows;

#[cfg(all(target_os = "linux", not(test)))]
use linux as system;
#[cfg(all(target_os = "macos", not(test)))]
use mac as system;
use slint::Window;
use std::fmt::{self, Display, Formatter};
use takeapull_core::text;
#[cfg(all(windows, not(test)))]
use windows as system;

pub const OPEN: &str = "Take a Pull is already open.";
/// No window could be opened. The reason belongs behind it.
pub const BLIND: &str = "Take a Pull cannot open a window here";
pub const FAILED: &str = "Take a Pull had to close.";
/// The one sentence for that in the app: `DOUBT` of the check of a trainer.
pub const HOLDS: &str =
    "Your trainer may still brake. If the pedals are heavy, stop pedalling and unplug it.";
/// The same on the summary, where no text ends with a full stop.
pub const HOLDS_IN_SHORT: &str =
    "Your trainer may still brake. If the pedals are heavy, stop pedalling and unplug it";

/// What is said of an error, in place of the error itself.
#[derive(Clone, Copy, Debug)]
pub struct Says(pub &'static str);

impl Display for Says {
    fn fmt(&self, to: &mut Formatter<'_>) -> fmt::Result {
        to.write_str(self.0)
    }
}

/// Why the app is not there, in one sentence.
pub fn sentence(error: &anyhow::Error) -> String {
    match error.downcast_ref::<Says>() {
        Some(Says(BLIND)) => format!("{BLIND}: {}.", plain(&error.root_cause().to_string())),
        Some(own) => own.to_string(),
        None => format!("Take a Pull cannot start: {}.", plain(&reasons(error))),
    }
}

/// The error and what is behind it. Some name their own reason in what they say, and nobody needs it twice.
fn reasons(error: &anyhow::Error) -> String {
    let mut own = error.to_string();
    for reason in error.chain().skip(1).map(ToString::to_string) {
        if !own.ends_with(&reason) {
            own = format!("{own}: {reason}");
        }
    }
    own
}

/// Without the full stop that the sentence has already.
fn plain(reason: &str) -> &str {
    reason.trim_end_matches('.')
}

/// Whether nobody has seen anything of the app, because it had no window.
pub fn is_blind(error: &anyhow::Error) -> bool {
    matches!(error.downcast_ref(), Some(Says(BLIND)))
}

/// Says something, until somebody puts it away.
pub fn say(sentence: &str) {
    show(sentence, &["OK"], None);
}

/// What becomes of a ride that is stored nowhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    TryAgain,
    GiveUp,
}

/// Asks whether a ride is to be stored once more. `without`: what the other key is called. None where nobody can be asked.
pub fn ask(sentence: &str, without: &str) -> Option<Answer> {
    ask_over(None, sentence, without)
}

fn ask_over(over: Option<Over>, sentence: &str, without: &str) -> Option<Answer> {
    show(sentence, &["Try again", without], over).map(meant)
}

fn meant(pressed: usize) -> Answer {
    match pressed {
        0 => Answer::TryAgain,
        _ => Answer::GiveUp,
    }
}

/// The window that a question belongs to, as the system calls it. Only Windows wants to know.
pub type Over = isize;

/// The same while the window is there, and `then` hears the answer. A Mac tells when somebody has answered. Elsewhere
/// somebody else asks, because a window that does not answer looks as if it had hung.
#[cfg(all(target_os = "macos", not(test)))]
pub fn ask_beside(
    _: Option<&Window>,
    sentence: String,
    without: &'static str,
    then: impl FnOnce(Option<Answer>) + 'static,
) {
    let keys = ["Try again", without];
    let said = sentence.clone();
    system::show_beside(&sentence, &keys, move |pressed| {
        if pressed.is_none() {
            text::note(&said);
        }
        then(pressed.map(meant));
    });
}

#[cfg(all(target_os = "macos", test))]
pub fn ask_beside(
    _: Option<&Window>,
    sentence: String,
    without: &'static str,
    then: impl FnOnce(Option<Answer>) + 'static,
) {
    then(ask(&sentence, without));
}

#[cfg(not(target_os = "macos"))]
pub fn ask_beside(
    over: Option<&Window>,
    sentence: String,
    without: &'static str,
    then: impl FnOnce(Option<Answer>) + 'static,
) {
    let over = over.and_then(self::over);
    let (tells, told) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || tells.send(ask_over(over, &sentence, without)));
    let waits = slint::spawn_local(async move { then(told.await.ok().flatten()) });
    if let Err(error) = waits {
        text::note(format!("Nobody hears the answer: {error}"));
    }
}

#[cfg(not(target_os = "macos"))]
pub fn over(window: &Window) -> Option<Over> {
    system::over(window)
}

/// The question that stands there comes to the front.
pub fn come_forward() {
    system::come_forward();
}

/// The question that stands there goes, as if somebody had said "Try again".
pub fn put_away() {
    system::put_away();
}

/// Another window of the app takes the place of this one and comes to the front. Elsewhere than on a Mac it does so by itself.
#[cfg_attr(not(all(target_os = "macos", not(test))), expect(unused_variables))]
pub fn give_way(process: u32) {
    #[cfg(all(target_os = "macos", not(test)))]
    system::give_way(process);
}

/// Which key was pressed. Enter is the first one. What cannot be shown is in the terminal, if there is one.
fn show(sentence: &str, keys: &[&str], over: Option<Over>) -> Option<usize> {
    let pressed = system::show(sentence, keys, over);
    if pressed.is_none() {
        text::note(sentence);
    }
    pressed
}

/// A test asks nobody.
#[cfg(any(test, not(any(target_os = "macos", windows, target_os = "linux"))))]
#[cfg_attr(target_os = "macos", allow(dead_code))]
mod system {
    pub fn show(_: &str, _: &[&str], _: Option<super::Over>) -> Option<usize> {
        None
    }

    pub fn over(_: &slint::Window) -> Option<super::Over> {
        None
    }

    pub fn come_forward() {}

    pub fn put_away() {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::{Context, anyhow};

    #[test]
    fn an_error_is_one_sentence() {
        let error = anyhow!("only one at a time").context(Says(OPEN));
        assert_eq!(sentence(&error), OPEN);
        let error = anyhow!("no room").context("there can be no trace");
        let said = "Take a Pull cannot start: there can be no trace: no room.";
        assert_eq!(sentence(&error), said);
        let error = Err::<(), _>(error).context(Says(BLIND)).unwrap_err();
        let said = "Take a Pull cannot open a window here: no room.";
        assert_eq!(sentence(&error), said);
        assert!(is_blind(&error) && !is_blind(&anyhow!(BLIND)));
        assert_eq!(ask("", ""), None);
    }

    #[test]
    fn of_the_brake_there_is_one_sentence() {
        use takeapull_ride::check::words::{DOUBT, plain};
        assert_eq!(HOLDS, plain(DOUBT));
        assert_eq!(HOLDS.strip_suffix('.'), Some(HOLDS_IN_SHORT));
    }

    #[test]
    fn a_reason_is_said_once() {
        let path = std::env::temp_dir().join("takeapull-there-is-none.zwo");
        let error = takeapull_store::load_workout(&path).unwrap_err();
        let reason = std::error::Error::source(&error).unwrap().to_string();
        assert!(error.to_string().ends_with(&reason));
        let said = sentence(&error.into());
        assert_eq!(said.matches(&reason).count(), 1, "{said}");
        assert!(
            said.starts_with("Take a Pull cannot start: ") && said.ends_with(&format!("{reason}."))
        );
        let error = anyhow!("There is none.").context(Says(BLIND));
        assert_eq!(sentence(&error), format!("{BLIND}: There is none."));
    }
}
