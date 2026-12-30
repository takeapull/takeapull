//! A fault in the program itself, which Rust calls a panic. What it is stands in the terminal, where nobody looks who has
//! opened a window, so the system says it too. A driver or a library that is not as it should be ends like that as well.
use crate::{
    alert::{self, Says},
    anew,
    feed::live::WayOut,
};
use anyhow::{Error, Result, anyhow};
use std::{
    panic::{self, AssertUnwindSafe, PanicHookInfo},
    sync::{
        Mutex, OnceLock, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

/// So long the trainer has for letting go, if the program cannot wait for it properly any more.
const LETS_GO: Duration = Duration::from_secs(1);

/// Somebody has seen the window.
static SEEN: AtomicBool = AtomicBool::new(false);
/// What went wrong, on its way to `caught`.
static FIRST: Mutex<Option<String>> = Mutex::new(None);
static WAY_OUT: OnceLock<WayOut> = OnceLock::new();

pub fn window_is_there() {
    SEEN.store(true, Ordering::Relaxed);
}

/// From now on the ride ends before anything is said of a fault.
pub fn know_way_out(own: WayOut) {
    let _ = WAY_OUT.set(own);
}

/// What there is to say of an error now.
pub fn says() -> Says {
    Says(match SEEN.load(Ordering::Relaxed) {
        true => alert::FAILED,
        false => alert::BLIND,
    })
}

/// Listens for faults of this thread, which is the one with the window. One of any other thread does not end the program.
pub fn heed() {
    let (own, usual) = (thread::current().id(), panic::take_hook());
    panic::set_hook(Box::new(move |fault| {
        usual(fault);
        if thread::current().id() != own {
            return;
        }
        let first = FIRST.lock().unwrap_or_else(PoisonError::into_inner).take();
        match first {
            None => keep(Some(told(fault))),
            // There is no way back to `caught` through the system, which has called the program, and Rust ends it right
            // after this.
            Some(first) => say_last(first),
        }
    }));
}

/// Does something, and makes an error of a fault in it.
pub fn caught<T>(does: impl FnOnce() -> Result<T>) -> Result<T> {
    panic::catch_unwind(AssertUnwindSafe(does)).unwrap_or_else(|_| {
        let first = FIRST.lock().unwrap_or_else(PoisonError::into_inner).take();
        Err(error(first.unwrap_or_else(|| UNKNOWN.into())))
    })
}

const UNKNOWN: &str = "there is a fault in the program";

fn keep(first: Option<String>) {
    *FIRST.lock().unwrap_or_else(PoisonError::into_inner) = first;
}

fn error(why: String) -> Error {
    anyhow!(why).context(says())
}

fn told(fault: &PanicHookInfo<'_>) -> String {
    let own = fault.payload();
    let text = own.downcast_ref::<&str>().map(ToString::to_string);
    let text = text.or_else(|| own.downcast_ref::<String>().cloned());
    text.unwrap_or_else(|| UNKNOWN.into())
}

fn say_last(why: String) {
    if let Some(own) = WAY_OUT.get() {
        own.take();
        thread::sleep(LETS_GO);
    }
    let error = error(why);
    if !anew::fails(&error) {
        alert::say(&alert::sentence(&error));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    const WHAT: &str = "TAKEAPULL_TEST_FAULT";

    /// As if a system had called the program.
    extern "C" fn called() {
        panic!("deep inside");
    }

    /// Not a test by itself: the next one runs it in a program of its own, because it is for the whole program what is done
    /// about a fault.
    #[test]
    #[ignore = "another test runs it"]
    fn goes_wrong() {
        let Ok(what) = std::env::var(WHAT) else {
            return;
        };
        heed();
        let _ = thread::spawn(|| panic!("in another thread")).join();
        let ran = caught(|| match what.as_str() {
            "plain" => panic!("no {}", "library"),
            "seen" => {
                window_is_there();
                panic!("later")
            }
            "called" => {
                called();
                Ok(())
            }
            _ => Err(anyhow!("an error")),
        });
        println!("[{}]", alert::sentence(&ran.unwrap_err()));
    }

    #[test]
    fn a_fault_reaches_the_rider_as_a_sentence() {
        let says = |what: &str| {
            let own = std::env::current_exe().unwrap();
            let mut own = Command::new(own);
            own.args([
                "--exact",
                "fault::tests::goes_wrong",
                "--ignored",
                "--nocapture",
            ]);
            let ran = own.env(WHAT, what).output().unwrap();
            let text = |own: &[u8]| String::from_utf8_lossy(own).into_owned();
            (text(&ran.stdout), text(&ran.stderr), ran.status.success())
        };
        let (out, _, _) = says("plain");
        let blind = "Take a Pull cannot open a window here:";
        assert!(out.contains(&format!("[{blind} no library.]")), "{out}");
        let (out, _, _) = says("seen");
        assert!(out.contains("[Take a Pull had to close.]"), "{out}");
        let (out, _, _) = says("none");
        assert!(
            out.contains("[Take a Pull cannot start: an error.]"),
            "{out}"
        );
        // Rust ends the program, and before that the sentence is said; a test has only the terminal for it
        let (_, errors, is_well) = says("called");
        assert!(
            !is_well && errors.contains(&format!("\n{blind} deep inside.")),
            "{errors}"
        );
    }
}
