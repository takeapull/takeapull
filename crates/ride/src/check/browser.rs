//! The browser of the system, which has to show the form for a report.

use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// On Linux the program that opens an address may be the browser itself, and
/// last as long as that. One that finds no browser is over long before this.
const FAILS_WITHIN: Duration = Duration::from_secs(2);
const LOOKS_EVERY: Duration = Duration::from_millis(50);

/// Hands an address to the browser. Returns whether one took it, as far as the
/// system tells, and waits for that.
pub fn open(address: &str) -> bool {
    let (program, first) = match std::env::consts::OS {
        "macos" => ("open", None),
        // a shell would read the signs in the address
        "windows" => ("rundll32", Some("url.dll,FileProtocolHandler")),
        _ => ("xdg-open", None),
    };
    let mut own = Command::new(program);
    own.args(first).arg(address);
    own.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let lasts = cfg!(target_os = "linux").then_some(FAILS_WITHIN);
    own.spawn().is_ok_and(|own| has_opened(own, lasts))
}

/// `lasts`: once it runs for so long, it has opened something.
fn has_opened(mut own: Child, lasts: Option<Duration>) -> bool {
    let Some(lasts) = lasts else {
        return own.wait().is_ok_and(|own| own.success());
    };
    let begins = Instant::now();
    loop {
        match own.try_wait() {
            Ok(Some(own)) => return own.success(),
            Ok(None) if begins.elapsed() < lasts => thread::sleep(LOOKS_EVERY),
            Ok(None) => return true,
            Err(_) => return false,
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_program_that_ends_with_a_fault_has_opened_nothing() {
        let short = Some(Duration::from_millis(500));
        let runs = |what: &str| Command::new("sh").args(["-c", what]).spawn().unwrap();
        for lasts in [None, Some(Duration::from_secs(20))] {
            assert!(!has_opened(runs("exit 3"), lasts));
            assert!(has_opened(runs("exit 0"), lasts));
        }
        // a browser that stays open
        assert!(has_opened(runs("sleep 2"), short));
    }
}
