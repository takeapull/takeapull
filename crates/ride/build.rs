//! Tells the app which commit it is built from, where that is known.

use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    out.status.success().then(|| text.trim().to_owned())
}

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    // Not the commit of another repository that these sources lie in.
    let own = git(&["rev-parse", "--show-prefix"]).is_some_and(|dir| dir == "crates/ride/");
    let commit = own.then(|| git(&["rev-parse", "--short=9", "HEAD"]));
    let commit = commit.flatten().map(|own| format!("+{own}"));
    // It grows with every commit and every checkout.
    let log = own.then(|| git(&["rev-parse", "--git-path", "logs/HEAD"]));
    if let Some(log) = log.flatten() {
        println!("cargo::rerun-if-changed={log}");
    }
    let commit = commit.unwrap_or_default();
    println!("cargo::rustc-env=TAKEAPULL_COMMIT={commit}");
}
