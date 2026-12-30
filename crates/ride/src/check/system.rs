//! What the report says of the computer: the version of its system. Its name and
//! its processor a program knows by itself.

use std::env::consts::OS;
use std::process::Command;

/// As the system says it. The report keeps its first two numbers. `None`: it
/// does not say.
pub fn os_version() -> Option<String> {
    let said = |program: &str, args: &[&str]| {
        let output = Command::new(program).args(args).output().ok()?;
        String::from_utf8(output.stdout).ok()
    };
    match OS {
        "macos" => said("sw_vers", &["-productVersion"]),
        // "Microsoft Windows [Version 10.0.22631.4460]"
        "windows" => {
            let text = said("cmd", &["/c", "ver"])?;
            let own = text.split("10.0.").nth(1)?;
            let build: u32 = own.split(['.', ']']).next()?.parse().ok()?;
            Some(if build >= 22_000 { "11" } else { "10" }.into())
        }
        // Of the kernel, which the Bluetooth of the system belongs to.
        _ => std::fs::read_to_string("/proc/sys/kernel/osrelease").ok(),
    }
}
