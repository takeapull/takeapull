//! `takeapull check` on the simulator, as a rider runs it: what is shown, the
//! file it writes, and that no way of ending it leaves a load.
//!
//! None of these touches Bluetooth. Each has a folder of its own, also as the
//! home folder: the command has nothing to do with the data of the app.

mod common;

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use common::{BIN, run_err, run_ok};

/// What names the home folder.
const HOME: &str = if cfg!(windows) { "USERPROFILE" } else { "HOME" };

/// `takeapull check <args>` in a new, empty folder, with nobody at the keys.
fn check(name: &str, args: &[&str]) -> (Command, PathBuf) {
    let folder = common::data_dir(&format!("check-{name}"));
    fs::create_dir_all(&folder).unwrap();
    let mut command = Command::new(BIN);
    command
        .arg("check")
        .args(args)
        .current_dir(&folder)
        .env(HOME, &folder)
        .stdin(Stdio::null());
    (command, folder)
}

const SIM: [&str; 5] = ["--sim", "--speed", "200", "--easy", "100"];

#[test]
fn a_simulated_trainer_gets_its_result_and_its_report() {
    let (mut command, folder) = check("good", &SIM);
    let shown = run_ok(&mut command);
    for text in [
        "show whether it works with Take a Pull",
        "Any key stops the test at once",
        "KEEP THE SAME RHYTHM. The trainer brakes now. Stay in this gear.",
        "TURN THE PEDALS FASTER",
        "STOP PEDALLING",
        "unplug your trainer: without power it lets go",
        "the report begins here",
        "You can get off the bike.",
        "\n   W O R K S\n",
        "It changed the load each time the app asked, let go at the end, and",
        "\n   No load             Showed power\n   Load on             Braked\n",
        "\n   Reconnect           Found again\n",
        "so it cannot be sent",
        "left without a load",
    ] {
        assert!(shown.contains(text), "{text} is missing in\n{shown}");
    }
    let report = fs::read_to_string(folder.join("trainer-report.txt")).unwrap();
    for line in report.lines() {
        assert!(shown.contains(line), "not shown: {line}");
    }
    assert!(report.contains("\nridden on: a simulated trainer\n"));

    // The next one does not write over it.
    let (first, before) = (folder.join("trainer-report.txt"), report);
    let mut command = Command::new(BIN);
    command
        .arg("check")
        .args(SIM)
        .args(["--like", "not-supported"]);
    command.current_dir(&folder).env(HOME, &folder);
    run_ok(command.stdin(Stdio::null()));
    assert_eq!(fs::read_to_string(&first).unwrap(), before);
    let second = fs::read_to_string(folder.join("trainer-report-2.txt")).unwrap();
    assert!(second.contains("\nverdict: works in part\n"), "{second}");
    let mut left: Vec<_> = fs::read_dir(&folder).unwrap().collect();
    left.retain(|own| own.as_ref().unwrap().file_name() != "trainer-report.txt");
    assert_eq!(left.len(), 1, "nothing else is written: {left:?}");
}

/// What the rider reads of the brake at the end is what is on it, and the exit
/// code says the same.
#[test]
fn the_last_word_is_true() {
    for (like, word, left) in [
        ("good", "You can get off the bike.", "without a load"),
        (
            "goes-away",
            "Your trainer may still brake.",
            "with a load of 100 W",
        ),
        (
            "keeps-the-load",
            "Your trainer may still brake.",
            "with a load of",
        ),
        (
            "taken-over",
            "Your trainer may still brake.",
            "with a load of 100 W",
        ),
        ("power-only", "No load was set.", "without a load"),
    ] {
        let args = [&SIM[..], &["--like", like]].concat();
        let (mut command, _) = check(&format!("word-{like}"), &args);
        let output = command.output().unwrap();
        let code = if left == "without a load" { 0 } else { 1 };
        assert_eq!(output.status.code(), Some(code), "{like}");
        assert!(output.stderr.is_empty(), "{like}: {output:?}");
        let shown = String::from_utf8(output.stdout).unwrap();
        let shown = shown.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(shown.contains(word), "{like}: {shown}");
        assert!(
            shown.contains(&format!("was left {left}")),
            "{like}: {shown}"
        );
        if left != "without a load" {
            assert!(!shown.contains("get off the bike"), "{like}: {shown}");
        }
    }
}

/// What the command prints, without what is another one each time: the seconds
/// that are left and the report, and every number.
fn without_numbers(shown: &str) -> String {
    let mut out = String::new();
    let mut in_report = false;
    for line in shown.lines() {
        if line.contains("the report ends here") {
            in_report = false;
        }
        if in_report || line.contains(" s left") {
            continue;
        }
        in_report |= line.contains("the report begins here");
        let mut was_digit = false;
        for own in line.chars() {
            if !own.is_ascii_digit() {
                out.push(own);
            } else if !was_digit {
                out.push('0');
            }
            was_digit = own.is_ascii_digit();
        }
        out.push('\n');
    }
    out
}

/// From the first line to the last. To renew the file, copy what this test
/// prints.
#[test]
fn whole_checks_are_printed_as_they_stand_in_the_file() {
    let mut all = String::new();
    for (like, keys) in [
        ("good", ""),
        ("shifts-down", "y\ny\ny\n"),
        ("no-rhythm", ""),
        ("not-supported", ""),
        ("range-too-high", ""),
        ("no-link", ""),
        ("stays-away", ""),
        ("comes-back", ""),
        ("goes-away", ""),
        ("keeps-the-load", ""),
        ("overshoots", ""),
    ] {
        // Without --easy, so that it is asked for.
        let args = ["--sim", "--speed", "200", "--like", like];
        let (mut command, folder) = check(&format!("whole-{like}"), &args);
        fs::write(folder.join("keys"), format!("\n{keys}")).unwrap();
        let keys = fs::File::open(folder.join("keys")).unwrap();
        let output = command.stdin(keys).output().unwrap();
        let shown = String::from_utf8(output.stdout).unwrap();
        let code = output.status.code().unwrap();
        all += &format!("== {like}, code {code}\n{}\n", without_numbers(&shown));
    }
    let file = include_str!("check_shown.txt");
    if all != file {
        println!("{all}");
        let mut lines = all.lines().zip(file.lines()).enumerate();
        let other = lines.find(|(_, (own, other))| own != other);
        panic!("another text, first in {other:#?}");
    }
}

/// "н" and "υ" are the key of "y" on a Russian and on a Greek keyboard.
#[test]
fn a_keyboard_with_other_letters_is_named_when_a_question_comes_again() {
    let hint = "Please set your keyboard to Latin letters.";
    let question = "Did you change gear while you pedalled faster? Press y or n:";
    let yes = "The lighter gear may have kept the load the same";
    for (n, (keys, asked, hints, is_yes)) in [
        ("н\ny\nn\n", 2, 1, true),
        ("да\nυ\ny\nn\n", 3, 2, true),
        // No answer is guessed, and nothing is said when nothing comes again.
        ("н\nн\nн\nn\n", 3, 2, false),
        // These have other reasons.
        ("x\n7\ny\nn\n", 3, 0, true),
        ("n\nn\n", 1, 0, false),
    ]
    .into_iter()
    .enumerate()
    {
        let args = [&SIM[..], &["--like", "shifts-down"]].concat();
        let (mut command, folder) = check(&format!("letters-{n}"), &args);
        fs::write(folder.join("keys"), keys).unwrap();
        let shown = run_ok(command.stdin(fs::File::open(folder.join("keys")).unwrap()));
        assert_eq!(shown.matches(question).count(), asked, "{keys}: {shown}");
        assert_eq!(shown.matches(hint).count(), hints, "{keys}: {shown}");
        assert_eq!(shown.contains(yes), is_yes, "{keys}: {shown}");
    }
}

/// The rider shifts down to turn the pedals faster, and is asked for it.
#[test]
fn the_word_of_the_rider_decides_about_the_gear() {
    let question = "Did you change gear while you pedalled faster?";
    for (keys, checks, once_more, verdict, gear) in [
        ("n\n", 1, 0, "works", "unchanged, says the rider"),
        // Changed, and no wish to ride again.
        ("y\nn\n", 1, 1, "unclear", "changed, says the rider"),
        // Changed, ridden again, and changed again: there is no third time.
        ("y\ny\ny\n", 2, 1, "unclear", "changed, says the rider"),
        // Nobody answers.
        ("", 1, 0, "unclear", "asked, and not sure"),
    ] {
        let args = [&SIM[..], &["--like", "shifts-down"]].concat();
        let (mut command, folder) = check(&format!("gear-{}", keys.len()), &args);
        fs::write(folder.join("keys"), keys).unwrap();
        let shown = run_ok(command.stdin(fs::File::open(folder.join("keys")).unwrap()));
        for (text, times) in [
            (question, checks),
            ("TURN THE PEDALS FASTER", checks),
            ("Try once more?", once_more),
        ] {
            assert_eq!(shown.matches(text).count(), times, "{keys:?}: {shown}");
        }
        let report = fs::read_to_string(folder.join("trainer-report.txt")).unwrap();
        assert!(
            report.contains(&format!("\nverdict: {verdict}\n")),
            "{report}"
        );
        assert!(report.contains(&format!("\ngear: {gear}\n")), "{report}");
        assert!(!folder.join("trainer-report-2.txt").exists());
    }
}

/// The trace goes into a pipe whose reader leaves in the middle.
#[cfg(unix)]
#[test]
fn a_trace_that_cannot_be_written_hides_no_result() {
    let (mut command, folder) = check("trace", &SIM);
    let pipe = folder.join("trace.txt");
    assert!(
        Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap()
            .success()
    );
    let reads = pipe.clone();
    let reader = std::thread::spawn(move || {
        use std::io::Read;
        let mut first = [0; 1];
        fs::File::open(reads)
            .unwrap()
            .read_exact(&mut first)
            .unwrap();
    });
    let shown = run_ok(command.arg("--trace").arg(&pipe));
    reader.join().unwrap();
    for text in [
        "\n   W O R K S\n",
        "The trace could not be written",
        "You can get off the bike.",
    ] {
        assert!(shown.contains(text), "{text} is missing in\n{shown}");
    }
}

#[test]
fn nothing_on_the_screen_names_the_home_folder() {
    let (mut command, folder) = check("home", &SIM);
    #[cfg(unix)]
    let written_otherwise = {
        let link = common::data_dir("check-link");
        let _ = fs::remove_file(&link);
        std::os::unix::fs::symlink(&folder, &link).unwrap();
        link
    };
    #[cfg(windows)]
    let written_otherwise = PathBuf::from(folder.to_str().unwrap().to_uppercase());
    for home in [folder, written_otherwise] {
        let shown = run_ok(command.env(HOME, &home)).to_lowercase();
        for name in ["check-home", "check-link"] {
            assert!(!shown.contains(name), "{home:?}: {shown}");
        }
        assert!(shown.contains(".txt, in your home folder"), "{shown}");
    }
}

#[test]
fn a_real_trainer_needs_a_terminal() {
    // This ends before Bluetooth is opened.
    let (mut command, _) = check("no-terminal", &[]);
    let error = run_err(&mut command);
    assert!(error.contains("terminal window"), "{error}");
}

#[test]
fn an_easy_power_that_is_not_easy_is_refused() {
    let (mut command, _) = check("hard", &["--sim", "--easy", "200"]);
    let error = run_err(&mut command);
    assert!(error.contains("from 50 to 110"), "{error}");
}

#[cfg(unix)]
#[test]
fn a_signal_takes_the_load_away() {
    use std::io::{BufRead, BufReader};

    for signal in ["INT", "TERM", "HUP"] {
        let args = ["--sim", "--speed", "20", "--easy", "100"];
        let (mut command, folder) = check(&format!("signal-{signal}"), &args);
        let mut child = command.stdout(Stdio::piped()).spawn().unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        // In the middle of the higher target.
        let mut targets = 0;
        while targets < 2 {
            let line = lines.next().expect("it ended early").unwrap();
            targets += u32::from(line.contains("KEEP THE SAME RHYTHM"));
        }
        let pid = child.id().to_string();
        let sent = Command::new("kill").args(["-s", signal, &pid]).status();
        assert!(sent.unwrap().success());
        let rest: Vec<String> = lines.map(Result::unwrap).collect();
        let status = child.wait().unwrap();
        assert_eq!(status.code(), Some(130), "{signal}: {rest:?}");
        // It says what it has seen so far.
        for text in [
            "   N O T     F I N I S H E D",
            "   Load on             Braked",
            "   More load           Not tried",
        ] {
            assert!(rest.iter().any(|own| own == text), "{signal}: {rest:?}");
        }
        let last = rest.last().unwrap();
        assert!(last.contains("left without a load"), "{signal}: {rest:?}");
        assert!(!folder.join("trainer-report.txt").exists());
    }
}

/// As with `takeapull check --sim | head`, or with a terminal that is closed and
/// whose signal comes later than the first failed print.
#[cfg(unix)]
#[test]
fn a_check_that_nobody_reads_says_so_unless_its_terminal_was_closed() {
    for (hangs_up, code) in [(false, 1), (true, 130)] {
        let name = format!("nobody-reads-{hangs_up}");
        let (mut command, folder) = check(&name, &SIM);
        let mut child = command.stdout(Stdio::piped()).spawn().unwrap();
        drop(child.stdout.take());
        if hangs_up {
            while !folder.join("trainer-report.txt").exists() {
                assert!(child.try_wait().unwrap().is_none());
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
            let pid = child.id().to_string();
            let sent = Command::new("kill").args(["-s", "HUP", &pid]).status();
            assert!(sent.unwrap().success());
        }
        assert_eq!(child.wait().unwrap().code(), Some(code), "{hangs_up}");
    }
}

#[test]
fn a_report_makes_a_row_of_the_table() {
    let (_, folder) = check("row", &[]);
    let file = folder.join("report.txt");
    let row = |report: &str, args: &[&str]| {
        fs::write(&file, report).unwrap();
        let mut command = Command::new(BIN);
        command.arg("check").arg("--row").arg(&file).args(args);
        command.stdin(Stdio::null());
        command
    };
    let report = "Take a Pull trainer report, format 1\n\nverdict: works\nmake: CDZN Tech Co.,Ltd\nmodel: T2\n\
                  firmware: 1.2.5\ndate: 2026-12-24\nsystem: macos 26.6, aarch64\n\
                  ridden on: a real trainer\n";
    assert_eq!(
        run_ok(&mut row(report, &["--by-us", "--named", "Cycplus T2"])),
        "| Cycplus T2 | 1.2.5 | works | macOS | 2026-12-24 | by us |\n"
    );
    assert_eq!(
        run_ok(&mut row(report, &["--link", "../../issues/7"])),
        "| CDZN Tech Co.,Ltd T2 | 1.2.5 | works | macOS | 2026-12-24 \
         | [by a rider](../../issues/7) |\n"
    );
    // The window does not ask for a model, so its report may have none.
    let nameless = report.replace("model: T2", "model: -");
    let error = run_err(&mut row(&nameless, &["--by-us"]));
    assert!(error.contains("\"model\""), "{error}");
    assert_eq!(
        run_ok(&mut row(&nameless, &["--by-us", "--named", "Cycplus T2"])),
        "| Cycplus T2 | 1.2.5 | works | macOS | 2026-12-24 | by us |\n"
    );
    let simulated = report.replace("a real trainer", "a simulated trainer");
    let error = run_err(&mut row(&simulated, &[]));
    assert!(error.contains("simulated"), "{error}");
}
