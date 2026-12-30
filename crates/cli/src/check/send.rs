//! What the system does on the way of a report to the project: its browser and
//! its clipboard. The form and what goes along are those of
//! `takeapull_ride::check::form`.

use std::io::Write;
use std::process::{Command, Stdio};

use takeapull_ride::check::browser;

/// Hands an address to the browser of the system. A test sends nothing to anybody.
pub fn open(address: &str) -> bool {
    !cfg!(test) && browser::open(address)
}

fn quiet(command: &mut Command) -> &mut Command {
    command.stdout(Stdio::null()).stderr(Stdio::null())
}

/// Puts the report on the clipboard with a program that the system has.
pub fn copy(report: &str) -> bool {
    if cfg!(test) {
        return false;
    }
    let programs: &[(&str, &[&str])] = match std::env::consts::OS {
        "macos" => &[("pbcopy", &[])],
        "windows" => &[("clip", &[])],
        _ => &[
            ("wl-copy", &[]),
            ("xclip", &["-selection", "clipboard"]),
            ("xsel", &["--clipboard", "--input"]),
        ],
    };
    programs.iter().any(|(program, args)| {
        let mut command = Command::new(program);
        let started = quiet(command.args(*args)).stdin(Stdio::piped()).spawn();
        let Ok(mut child) = started else {
            return false;
        };
        let written = child
            .stdin
            .take()
            .is_some_and(|mut own| own.write_all(report.as_bytes()).is_ok());
        written && child.wait().is_ok_and(|status| status.success())
    })
}
