//! Linux has no alert of its own. Most desktops bring a small program that shows a sentence with keys: zenity, or kdialog
//! where KDE is.
//!
//! Either can be put away without a key, which on a Mac and on Windows nobody can. A ride that is stored nowhere must not be
//! lost that way, so this counts as the first key: "Try again".
//!
//! Nor does it belong to our window: under Wayland no program can bring the window of another to the front, or lay its own
//! over it. What has to come forward is shown once more.
use std::{
    process::{Child, Command, ExitStatus},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

/// Nobody reads and answers faster. A program that is back sooner has shown nothing.
const READS: Duration = Duration::from_millis(200);
/// How often somebody looks whether there is an answer.
const LOOKS: Duration = Duration::from_millis(50);

pub fn show(sentence: &str, keys: &[&str], _: Option<super::Over>) -> Option<usize> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let mut programs = [zenity(sentence, keys), kdialog(sentence, keys)];
    if desktop.contains("KDE") {
        programs.reverse();
    }
    programs.into_iter().find_map(|own| answer(own, READS))
}

/// A program with what it is told, and what it ends with if somebody presses the second key.
type Program = (Command, i32);

fn zenity(sentence: &str, keys: &[&str]) -> Program {
    let mut own = Command::new("zenity");
    own.args(["--title", "Take a Pull", "--no-markup", "--width", "420"]);
    own.args(["--text", sentence]);
    match keys {
        // Escape is the key for "Cancel" there, and so is a window that is closed
        [first, second] => own.args(["--question", "--default-cancel"]).args([
            "--cancel-label",
            first,
            "--ok-label",
            second,
        ]),
        _ => own.arg("--info"),
    };
    (own, 0)
}

fn kdialog(sentence: &str, keys: &[&str]) -> Program {
    let mut own = Command::new("kdialog");
    own.args(["--title", "Take a Pull"]);
    match keys {
        // of two keys Escape would be the second one
        [first, second] => own
            .args(["--yes-label", first, "--no-label", second])
            .args(["--cancel-label", "Ask me again"])
            .args(["--warningyesnocancel", sentence]),
        _ => own.args(["--sorry", sentence]),
    };
    (own, 1)
}

/// Which key was pressed. None if the program is not there or cannot show anything: it is back sooner than anybody `reads`.
fn answer((mut own, second): Program, reads: Duration) -> Option<usize> {
    loop {
        let begins = Instant::now();
        let (ended, why) = stand(&mut own)?;
        match why {
            Why::Again => {}
            Why::Away => return Some(0),
            Why::ByItself => {
                let shown = begins.elapsed() >= reads;
                return shown.then_some(usize::from(ended.code() == Some(second)));
            }
        }
    }
}

/// Why a program has ended.
#[derive(Clone, Copy)]
enum Why {
    ByItself,
    /// It is to be shown once more, over everything else.
    Again,
    Away,
}

struct Standing {
    program: Child,
    why: Why,
}

/// The question that was asked last.
static STANDS: Mutex<Option<Arc<Mutex<Standing>>>> = Mutex::new(None);

fn hold<T>(own: &Mutex<T>) -> MutexGuard<'_, T> {
    own.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Starts a program and waits for its end.
fn stand(own: &mut Command) -> Option<(ExitStatus, Why)> {
    let program = own.spawn().ok()?;
    let why = Why::ByItself;
    let own = Arc::new(Mutex::new(Standing { program, why }));
    *hold(&STANDS) = Some(own.clone());
    loop {
        {
            let mut own = hold(&own);
            if let Some(ended) = own.program.try_wait().ok()? {
                return Some((ended, own.why));
            }
        }
        thread::sleep(LOOKS);
    }
}

fn end(why: Why) {
    let own = hold(&STANDS).clone();
    if let Some(own) = own {
        let mut own = hold(&own);
        own.why = why;
        // it may have an answer already
        let _ = own.program.kill();
    }
}

pub fn come_forward() {
    end(Why::Again);
}

pub fn put_away() {
    end(Why::Away);
}

pub fn over(_: &slint::Window) -> Option<super::Over> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::Folder;

    /// There is one question at a time, so these tests take turns.
    static TURN: Mutex<()> = Mutex::new(());

    /// A program that is there for longer than somebody `reads`, or not even that, and ends with `code`. A slow computer
    /// needs a while to start any program, so what shows nothing is compared with a reader who takes a minute.
    fn ends(code: i32, second: i32, stays: bool) -> Option<usize> {
        let mut own = Command::new("sh");
        let (waits, reads) = match stays {
            true => ("sleep 0.3;", READS),
            false => ("", Duration::from_secs(60)),
        };
        own.args(["-c", &format!("{waits} exit {code}")]);
        answer((own, second), reads)
    }

    #[test]
    fn a_ride_is_given_up_only_by_its_own_key() {
        let _turn = hold(&TURN);
        let keys = ["Try again", "Close without the ride"];
        // zenity: 0 is the key for "OK", 1 that for "Cancel" or a window that was closed, 5 the end of a time
        let (_, second) = zenity("", &keys);
        assert_eq!(
            [0, 1, 5].map(|code| ends(code, second, true)),
            [Some(1), Some(0), Some(0)]
        );
        // kdialog: 0 is "Yes", 1 "No", 2 "Cancel"
        let (_, second) = kdialog("", &keys);
        assert_eq!(
            [0, 1, 2].map(|code| ends(code, second, true)),
            [Some(0), Some(1), Some(0)]
        );
    }

    #[test]
    fn a_question_comes_again_in_front_or_goes() {
        let _turn = hold(&TURN);
        let folder = Folder::new("asks");
        let counts = folder.join("count");
        let shown = || std::fs::read_to_string(&counts).unwrap_or_default().len();
        let until = |count| {
            let begins = Instant::now();
            while shown() < count {
                assert!(begins.elapsed() < Duration::from_secs(5));
                thread::sleep(LOOKS);
            }
        };
        let mut own = Command::new("sh");
        own.args(["-c", "printf x >> \"$0\"; exec sleep 60"])
            .arg(&counts);
        let asks = thread::spawn(move || answer((own, 0), READS));
        until(1);
        come_forward();
        until(2);
        come_forward();
        until(3);
        put_away();
        assert_eq!(asks.join().unwrap(), Some(0));
        // whoever comes later finds nothing to do
        put_away();
        assert_eq!(shown(), 3);
    }

    #[test]
    fn a_program_that_shows_nothing_has_asked_nobody() {
        let _turn = hold(&TURN);
        assert_eq!(ends(0, 0, false), None);
        assert_eq!(ends(1, 1, false), None);
        let nowhere = Command::new("/there/is/no/such/program");
        assert_eq!(answer((nowhere, 0), READS), None);
    }

    #[test]
    fn the_sentence_goes_over_as_it_is() {
        let sentence = "This ride cannot be saved: /home/a & b/<c> is full.";
        for (own, _) in [zenity(sentence, &["OK"]), kdialog(sentence, &["OK"])] {
            assert!(own.get_args().any(|own| own == sentence), "{own:?}");
        }
    }
}
