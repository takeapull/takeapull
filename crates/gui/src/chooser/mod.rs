//! The dialog of the system in which somebody chooses workout files. A picture and a test never come here.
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
use std::path::PathBuf;
#[cfg(all(windows, not(test)))]
use windows as system;

/// What stands over the dialog, and what the files are called that can be chosen.
#[cfg_attr(test, allow(dead_code))]
const TITLE: &str = "Open workouts";
#[cfg_attr(any(test, target_os = "macos"), allow(dead_code))]
const FILES: &str = "Workouts";
#[cfg_attr(test, allow(dead_code))]
const ENDINGS: [&str; 3] = ["zwo", "erg", "mrc"];

/// Lets somebody choose files, and `then` hears which: none if he has thought better of it, and None where this system has
/// nothing to choose them in. The window goes on meanwhile: a Mac tells when somebody has chosen, and elsewhere somebody else
/// waits for the answer.
#[cfg(all(target_os = "macos", not(test)))]
pub fn choose(_: Option<&Window>, then: impl FnOnce(Option<Vec<PathBuf>>) + 'static) {
    system::choose(then);
}

#[cfg(all(target_os = "macos", test))]
pub fn choose(_: Option<&Window>, then: impl FnOnce(Option<Vec<PathBuf>>) + 'static) {
    then(system::choose(None));
}

#[cfg(not(target_os = "macos"))]
pub fn choose(over: Option<&Window>, then: impl FnOnce(Option<Vec<PathBuf>>) + 'static) {
    let over = over.and_then(crate::alert::over);
    let (tells, told) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || tells.send(system::choose(over)));
    let waits = slint::spawn_local(async move { then(told.await.ok().flatten()) });
    if let Err(error) = waits {
        takeapull_core::text::note(format!("Nobody hears which files were chosen: {error}"));
    }
}

/// The dialog that stands there goes with the app. On Windows it goes by itself.
pub fn put_away() {
    #[cfg(all(any(target_os = "linux", target_os = "macos"), not(test)))]
    system::put_away();
}

/// A test asks nobody.
#[cfg(any(test, not(any(target_os = "macos", windows, target_os = "linux"))))]
mod system {
    use std::path::PathBuf;

    pub fn choose(_: Option<crate::alert::Over>) -> Option<Vec<PathBuf>> {
        None
    }
}
