//! Linux has no dialog of its own for this either. The same small programs have one that show an alert: zenity, or kdialog
//! where KDE is.
use super::{ENDINGS, FILES, TITLE};
use std::{
    ffi::OsStr,
    io::Read,
    os::unix::ffi::OsStrExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

/// Nobody chooses faster. A program that is back sooner without a file has shown nothing.
const READS: Duration = Duration::from_millis(200);

/// The dialog that stands there.
static STANDS: Mutex<Option<Child>> = Mutex::new(None);

pub fn choose(_: Option<crate::alert::Over>) -> Option<Vec<PathBuf>> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let mut programs = [zenity(), kdialog()];
    if desktop.contains("KDE") {
        programs.reverse();
    }
    programs.into_iter().find_map(answer)
}

/// `*.zwo *.ZWO *.erg`, because they take a large letter for another one.
fn endings() -> String {
    let both = |own: &str| format!("*.{own} *.{}", own.to_uppercase());
    ENDINGS.map(both).join(" ")
}

fn zenity() -> Command {
    let mut own = Command::new("zenity");
    own.args(["--file-selection", "--multiple", "--separator", "\n"]);
    own.args(["--title", TITLE, "--file-filter"]);
    own.arg(format!("{FILES} | {}", endings()));
    own
}

fn kdialog() -> Command {
    let mut own = Command::new("kdialog");
    own.args(["--title", TITLE, "--multiple", "--separate-output"]);
    own.arg("--getopenfilename");
    own.arg(std::env::var_os("HOME").unwrap_or_else(|| ".".into()));
    own.arg(format!("{FILES} ({})", endings()));
    own
}

/// The files that were chosen, a line for each. None if the program is not there or cannot show anything.
fn answer(mut own: Command) -> Option<Vec<PathBuf>> {
    let begins = Instant::now();
    let mut program = own.stdout(Stdio::piped()).spawn().ok()?;
    let mut says = program.stdout.take()?;
    *stands() = Some(program);
    let mut said = Vec::new();
    // it says so at its end
    let read = says.read_to_end(&mut said);
    let ended = stands().take()?.wait().ok()?;
    read.ok()?;
    let lines = said
        .split(|own| *own == b'\n')
        .filter(|own| !own.is_empty());
    let files: Vec<PathBuf> = lines.map(|own| OsStr::from_bytes(own).into()).collect();
    match ended.success() && !files.is_empty() {
        true => Some(files),
        false => (begins.elapsed() >= READS).then(Vec::new),
    }
}

fn stands() -> std::sync::MutexGuard<'static, Option<Child>> {
    STANDS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The app goes, and nobody would hear the answer.
pub fn put_away() {
    if let Some(own) = &mut *stands() {
        // it may have one already
        let _ = own.kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program that says something, or takes a while, and ends with `code`.
    fn ends(does: &str, code: i32) -> Option<Vec<PathBuf>> {
        let mut own = Command::new("sh");
        own.args(["-c", &format!("{does}; exit {code}")]);
        answer(own)
    }

    #[test]
    fn a_line_is_a_file_and_a_dialog_without_one_is_not_a_missing_dialog() {
        let files = ends("printf '/a b/one.zwo\\n/a b/two.ERG\\n'", 0).unwrap();
        assert_eq!(
            files,
            [PathBuf::from("/a b/one.zwo"), "/a b/two.ERG".into()]
        );
        // somebody has looked, and closed it
        assert_eq!(ends("sleep 0.3", 1), Some(Vec::new()));
        // it could not be shown at all, or is not there
        assert_eq!(ends("true", 1), None);
        assert_eq!(answer(Command::new("/there/is/no/such/program")), None);
        // it goes with the app, and whoever comes later finds nothing to put away
        let begins = Instant::now();
        let asks = std::thread::spawn(|| ends("exec sleep 60", 0));
        while stands().is_none() {
            assert!(begins.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(20));
        }
        put_away();
        assert!(asks.join().unwrap().is_none_or(|own| own.is_empty()));
        assert!(begins.elapsed() < Duration::from_secs(30));
        put_away();
    }

    #[test]
    fn both_programs_look_for_the_same_files() {
        for own in [zenity(), kdialog()] {
            let has = |own: &OsStr| {
                own.to_string_lossy()
                    .contains("*.zwo *.ZWO *.erg *.ERG *.mrc")
            };
            assert!(own.get_args().any(has), "{own:?}");
        }
    }
}
