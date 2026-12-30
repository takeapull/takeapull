//! What another program shows: a folder, a file, a page of the system, that of a newer version, or the form for a report.
use crate::{newer::RELEASES, stage::Outside};
#[cfg(not(test))]
use std::sync::mpsc::channel;
use std::{process::Command, sync::mpsc::Receiver};
use takeapull_core::text;
#[cfg(not(test))]
use takeapull_ride::check::browser;

/// Hands something over to the program of the system that shows it.
pub fn show(what: &Outside) {
    let page = match (cfg!(target_os = "macos"), what) {
        (_, Outside::Newer) => RELEASES,

        (true, Outside::Permission) => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Bluetooth"
        }
        (true, _) => "x-apple.systempreferences:com.apple.BluetoothSettings",
        (false, Outside::Permission) => "ms-settings:privacy-radios",
        (false, _) => "ms-settings:bluetooth",
    };
    let opens = match (what, std::env::consts::OS) {
        // no two systems agree on such a page there
        (Outside::Bluetooth | Outside::Permission, "linux") => return,
        (_, "macos") => "open",
        (_, "windows") => "explorer",
        _ => "xdg-open",
    };
    let mut opens = Command::new(opens);
    #[cfg(windows)]
    if let Outside::File(file) = what {
        use std::os::windows::process::CommandExt;
        // it takes quotes around the path and not around the whole
        opens.raw_arg(format!("/select,\"{}\"", file.display()));
    }
    let opens = match what {
        Outside::Folder(folder) => opens.arg(folder),
        Outside::File(file) => match std::env::consts::OS {
            "macos" => opens.arg("-R").arg(file),
            "windows" => &mut opens,
            _ => opens.arg(file.parent().unwrap_or(file)),
        },
        Outside::Bluetooth | Outside::Permission | Outside::Newer => opens.arg(page),
        // that has an answer: see `open`
        Outside::Form(_) => return,
    };
    if let Err(error) = opens.spawn() {
        text::note(format!("Nothing opens {what:?}: {error}"));
    }
}

/// Opens an address in the browser, on a thread of its own, and says there whether one has taken it.
#[cfg(not(test))]
pub fn open(address: String) -> Receiver<bool> {
    let (tell, opened) = channel();
    std::thread::spawn(move || tell.send(browser::open(&address)));
    opened
}

/// A test sends nothing to anybody.
#[cfg(test)]
pub fn open(address: String) -> Receiver<bool> {
    unreachable!("a test opens no browser: {address}")
}
