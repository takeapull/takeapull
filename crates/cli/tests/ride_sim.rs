//! `takeapull ride --sim`, run as the binary: what it prints and what it
//! leaves in the data directory.
//!
//! The rides run up to 120 times faster than real time, on one clock that
//! the engine and the simulator share and that waits for them: a busy
//! machine slows a ride down and does not change it, so the checks count
//! every row, and the same ride gives the same session every time.

mod common;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use common::{check, data_dir, events, json_lines, session_dirs, session_json, workout};
use serde_json::Value;

fn ride(data_dir: &Path, extra: &[&str]) -> Command {
    ride_at("120", data_dir, extra)
}

fn ride_at(speed: &str, data_dir: &Path, extra: &[&str]) -> Command {
    let mut command = Command::new(common::BIN);
    command
        .arg("ride")
        .arg(workout())
        .args(["--ftp", "250", "--sim", "--speed", speed, "--data-dir"])
        .arg(data_dir)
        .args(extra);
    command
}

#[test]
fn rides_to_the_end_and_records_the_session() {
    let data = data_dir("to-the-end");
    let output = ride(&data, &["--json"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    check(&output);
    let lines = json_lines(&output.stdout);
    let seconds: Vec<&Value> = lines.iter().filter(|l| l["type"] == "second").collect();
    // Every second ridden, none paused.
    assert_eq!(seconds.len(), 180);
    assert!(seconds.iter().all(|s| s["paused"] == false));
    assert!(
        seconds
            .iter()
            .enumerate()
            .all(|(t, s)| s["t_s"] == t && s["power_w"].is_number())
    );
    // The first five ease in: 60 % of 125 W to begin with.
    assert_eq!(seconds[0]["target_w"], 75);
    assert_eq!(seconds[4]["erg_on"], true);
    assert_eq!(seconds[70]["target_w"], 263);
    let steps = lines
        .iter()
        .filter(|l| l["type"] == "event" && l["event"] == "step")
        .count();
    assert_eq!(steps, 6);

    let summary = lines.last().unwrap();
    assert_eq!(summary["type"], "summary");
    assert_eq!(summary["end_reason"], "completed");
    assert_eq!(summary["completion_fraction"], 1.0);
    assert_eq!(summary["elapsed_s"], 180);
    assert_eq!(summary["riding_s"], 180);
    assert_eq!(summary["pause_count"], 0);
    assert_eq!(summary["sensor_drop_count"], 0);
    let average = summary["average_power_w"].as_f64().unwrap();
    assert!((160.0..200.0).contains(&average), "{average}");

    let dirs = session_dirs(&data);
    assert_eq!(dirs.len(), 1);
    assert_eq!(summary["session_dir"], dirs[0].to_str().unwrap());
    let session = session_json(&dirs[0]);
    assert_eq!(session["end_reason"], "completed");
    assert_eq!(session["source"], "simulator");
    assert_eq!(session["setup"]["trainer_model"], Value::Null);
    assert_eq!(session["schema_version"], 1);
    assert_eq!(session["ftp_source"], "manual");
    assert_eq!(session["max_hr"], Value::Null);
    assert_eq!(session["choice"], "file");
    assert_eq!(session["scheduled"], Value::Null);
    let elapsed = session["elapsed_s"].as_u64().unwrap();
    assert_eq!(elapsed, summary["elapsed_s"].as_u64().unwrap());
    let stream = fs::read_to_string(dirs[0].join("stream.csv")).unwrap();
    assert_eq!(stream.lines().count() as u64, elapsed + 1);
    let events = events(&dirs[0]);
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0]["type"], "stop");
    assert_eq!(events[0]["ref"], "completed");
}

/// Without a directory a ride on the simulator goes into that of the
/// simulator. The rider's own is read, for his FTP, and stays as it is.
#[cfg(unix)]
#[test]
fn a_simulated_ride_is_not_among_the_real_ones() {
    let home = data_dir("home");
    let (own, simulator) = if cfg!(target_os = "macos") {
        let library = home.join("Library/Application Support");
        (
            library.join("Take-a-Pull"),
            library.join("Take-a-Pull-Simulator"),
        )
    } else {
        let share = home.join(".local/share");
        (share.join("takeapull"), share.join("takeapullsimulator"))
    };
    let takeapull = |args: &[&str]| {
        let mut command = Command::new(common::BIN);
        command
            .args(args)
            .env("HOME", &home)
            .env_remove("XDG_DATA_HOME");
        command.stdin(Stdio::null());
        command
    };
    let path = workout();
    let line = ["ride", path.to_str().unwrap(), "--sim", "--speed", "120"];
    // Nothing is made where there was nothing.
    let error = common::run_err(&mut takeapull(&line));
    assert!(error.contains("no FTP") && !own.exists(), "{error}");
    common::run_ok(&mut takeapull(&["config", "set", "ftp", "230"]));
    common::run_ok(&mut takeapull(&line));
    assert_eq!(session_dirs(&own).len(), 0);
    let dirs = session_dirs(&simulator);
    assert_eq!(dirs.len(), 1);
    assert_eq!(session_json(&dirs[0])["ftp_used_w"], 230);
}

/// `session.json` without what differs from one ride to the next: the
/// session id and the time of the start.
fn without_id_and_start(dir: &Path) -> Value {
    let mut session = session_json(dir);
    for field in ["session_id", "started_at", "date", "weekday", "local_hour"] {
        assert!(!session[field].is_null(), "{field}");
        session[field] = Value::Null;
    }
    session
}

#[test]
fn the_same_ride_gives_the_same_session() {
    let mut rides = Vec::new();
    for (name, speed) in [("same-1", "120"), ("same-2", "120"), ("same-slow", "40")] {
        let data = data_dir(name);
        let output = ride_at(speed, &data, &[])
            .stdin(Stdio::null())
            .output()
            .unwrap();
        check(&output);
        rides.push(session_dirs(&data).remove(0));
    }
    let first = &rides[0];
    for other in &rides[1..] {
        for file in ["stream.csv", "events.jsonl"] {
            assert_eq!(
                fs::read_to_string(first.join(file)).unwrap(),
                fs::read_to_string(other.join(file)).unwrap(),
                "{file} of {}",
                other.display()
            );
        }
        assert_eq!(without_id_and_start(first), without_id_and_start(other));
    }
    // Another seed is another ride.
    let data = data_dir("same-other-seed");
    check(
        &ride(&data, &["--seed", "2"])
            .stdin(Stdio::null())
            .output()
            .unwrap(),
    );
    assert_ne!(
        fs::read_to_string(first.join("stream.csv")).unwrap(),
        fs::read_to_string(session_dirs(&data)[0].join("stream.csv")).unwrap()
    );
}

#[test]
fn text_lines_and_a_summary() {
    let data = data_dir("text");
    let output = ride(&data, &[]).stdin(Stdio::null()).output().unwrap();
    check(&output);
    let stdout = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<&str> = stdout.lines().collect();
    assert!(
        lines[0].contains("time") && lines[0].contains("3 s"),
        "{stdout}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.contains(" W ") && l.contains("2/6 work")),
        "{stdout}"
    );
    for device in ["trainer", "heart-rate sensor"] {
        let said = |status| stdout.matches(&format!("{device}: {status}\n")).count();
        assert_eq!((said("connecting"), said("connected")), (1, 1), "{stdout}");
    }
    assert!(stdout.contains("Summary (completed):"), "{stdout}");
    assert!(stdout.contains("weighted"), "{stdout}");
    assert!(stdout.contains("Session saved in"), "{stdout}");
}

#[test]
fn commands_on_stdin_pause_and_end_the_ride() {
    let data = data_dir("commands");
    let mut child = ride(&data, &["--json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let stdout = BufReader::new(child.stdout.take().unwrap());
    let mut lines = Vec::new();
    let (mut paused, mut ended) = (false, false);
    for line in stdout.lines() {
        let line: Value = serde_json::from_str(&line.unwrap()).unwrap();
        if line["type"] == "second" {
            let t = line["t_s"].as_u64().unwrap();
            if t == 20 && !paused {
                stdin.write_all(b"p\n").unwrap();
                paused = true;
            }
            if t == 40 && !ended {
                stdin.write_all(b"q\n").unwrap();
                ended = true;
            }
        }
        lines.push(line);
    }
    assert!(child.wait().unwrap().success());
    let summary = lines.last().unwrap();
    assert_eq!(summary["end_reason"], "stopped_early");
    let elapsed = summary["elapsed_s"].as_u64().unwrap();
    assert!(elapsed >= 41, "{elapsed}");
    let dir = &session_dirs(&data)[0];
    let session = session_json(dir);
    assert_eq!(session["end_reason"], "stopped_early");
    assert_eq!(session["completed"], false);
    let events = events(dir);
    // Paused by hand, and still paused at the end: no resume.
    assert_eq!(events.len(), 2, "{events:?}");
    assert_eq!(events[0]["type"], "pause");
    assert_eq!(events[0]["ref"], "manual");
    assert_eq!(events[1]["type"], "stop");
}

/// The link goes under a target, and the ride is ended without it. The next one
/// on the same folder says so before anything else, and is over that as soon as
/// the trainer has let go.
#[test]
fn a_ride_after_one_that_ended_in_doubt_says_so_at_once() {
    let data = data_dir("doubt");
    let written = data.join("doubt.json");
    let mut child = ride(&data, &["--json", "--sim-drop", "trainer:20:3000"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        let line: Value = serde_json::from_str(&line.unwrap()).unwrap();
        if line["event"] == "pause" {
            // While it still runs, and not only at its end. A task of its own
            // writes it, so that no disk holds up the ride.
            let since = std::time::Instant::now();
            while !written.exists() {
                assert!(since.elapsed().as_secs() < 5, "nothing is written");
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            stdin.write_all(b"q\n").unwrap();
        }
    }
    child.wait().unwrap();
    let doubt: Value = serde_json::from_str(&fs::read_to_string(&written).unwrap()).unwrap();
    // No real trainer is warned of it.
    assert_eq!(doubt["trainers"][0]["simulated"], true);

    for is_first in [true, false] {
        let output = ride(&data, &["--json"])
            .stdin(Stdio::null())
            .output()
            .unwrap();
        check(&output);
        let said = String::from_utf8(output.stderr).unwrap();
        let doubt = said.find("Your trainer may still brake.");
        assert_eq!(doubt.is_some(), is_first, "{said}");
        if let Some(at) = doubt {
            assert!(at < said.find("Simulated trainer").unwrap(), "{said}");
        }
        assert!(!written.exists());
    }
}

#[test]
fn a_trainer_drop_holds_the_ride_until_the_trainer_is_back() {
    let data = data_dir("trainer-drop");
    let trace = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cli-trainer-drop-trace.txt");
    let trace_arg = trace.to_str().unwrap();
    let mut child = ride_at(
        "60",
        &data,
        &[
            "--json",
            "--sim-drop",
            "trainer:40:30",
            "--trace",
            trace_arg,
        ],
    )
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .spawn()
    .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let stdout = BufReader::new(child.stdout.take().unwrap());
    let mut lines = Vec::new();
    let mut pressed = false;
    for line in stdout.lines() {
        let line: Value = serde_json::from_str(&line.unwrap()).unwrap();
        // The rider presses p as soon as the ride pauses for the loss.
        if line["event"] == "pause" && line["cause"] == "trainer_lost" && !pressed {
            stdin.write_all(b"p\n").unwrap();
            pressed = true;
        }
        lines.push(line);
    }
    assert!(child.wait().unwrap().success());
    assert!(pressed);
    let at = |event: &str| {
        lines
            .iter()
            .position(|l| l["type"] == "event" && l["event"] == event)
            .unwrap_or_else(|| panic!("no {event}"))
    };
    // The resume typed while the trainer was lost was refused; the ride
    // went on once the trainer was back and the rider pedalled.
    let refused = at("command_refused");
    assert_eq!(lines[refused]["reason"], "trainer_lost");
    assert!(at("pause") < refused && refused < at("sensor_reconnect"));
    assert!(at("sensor_reconnect") < at("resume"));
    // Paused from the loss to the resume, and no 3-second power meanwhile.
    let (pause_t, resume_t) = (
        lines[at("pause")]["t_s"].as_u64().unwrap(),
        lines[at("resume")]["t_s"].as_u64().unwrap(),
    );
    let seconds: Vec<&Value> = lines.iter().filter(|l| l["type"] == "second").collect();
    for second in &seconds[pause_t as usize + 1..=resume_t as usize] {
        assert_eq!(second["paused"], true, "{second}");
        assert_eq!(second["power_3s_w"], Value::Null, "{second}");
    }
    // Lost for 30 s, then a second to connect.
    let paused = resume_t - pause_t;
    assert!((30..=33).contains(&paused), "{paused}");

    let summary = lines.last().unwrap();
    assert_eq!(summary["end_reason"], "completed");
    assert_eq!(summary["sensor_drop_count"], 1);
    assert_eq!(summary["pause_count"], 1);
    let dir = &session_dirs(&data)[0];
    let events = events(dir);
    let kinds: Vec<(&str, &str)> = events
        .iter()
        .map(|e| (e["type"].as_str().unwrap(), e["ref"].as_str().unwrap_or("")))
        .collect();
    assert_eq!(
        kinds,
        [
            ("sensor_drop", "trainer"),
            ("pause", "trainer_lost"),
            ("sensor_reconnect", "trainer"),
            ("resume", "trainer_lost"),
            ("stop", "completed"),
        ]
    );

    // The trace has the ride's side of it; the simulator has no device
    // tasks to trace.
    let traced = fs::read_to_string(&trace).unwrap();
    for wanted in [
        format!("ride        t_s {pause_t}: pause trainer_lost"),
        "sensor_reconnect trainer".to_string(),
        format!("ride        t_s {resume_t}: resume trainer_lost"),
    ] {
        assert!(traced.contains(&wanted), "{wanted:?} not in\n{traced}");
    }
}

#[test]
fn a_session_cut_off_by_a_crash_is_closed_on_the_next_ride() {
    let data = data_dir("crash");
    let mut child = ride(&data, &["--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let stdout = BufReader::new(child.stdout.take().unwrap());
    for line in stdout.lines() {
        if line.unwrap().contains("\"t_s\":30,") {
            break;
        }
    }
    // As sudden as a crash: no chance to finish.
    child.kill().unwrap();
    child.wait().unwrap();
    let crashed = session_dirs(&data)[0].clone();
    assert_eq!(session_json(&crashed)["end_reason"], Value::Null);

    let output = ride(&data, &["--json"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    check(&output);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Closed a session cut off by a crash"),
        "{stderr}"
    );
    let closed = session_json(&crashed);
    assert_eq!(closed["end_reason"], "app_closed");
    assert!(closed["elapsed_s"].as_u64().unwrap() >= 30);
    assert_eq!(session_dirs(&data).len(), 2);
}

/// A ride whose terminal was there for 30 seconds of it. `true`: it is still
/// there, and is read to the end.
#[cfg(unix)]
fn ride_in_a_terminal(data: &Path, speed: &str, stays: bool) -> std::process::Child {
    let mut child = ride_at(speed, data, &["--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    assert!(lines.any(|line| line.unwrap().contains("\"t_s\":30,")));
    if stays {
        std::thread::spawn(move || lines.for_each(drop));
    } else {
        // It has printed into nothing by then.
        drop((lines, child.stderr.take()));
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    child
}

/// Whoever ends the ride, and whether anybody still reads what it prints: it is
/// stored whole and closed.
#[cfg(unix)]
#[test]
fn a_ride_that_a_signal_ends_is_closed() {
    for (signal, stays, code) in [
        ("INT", true, 0),
        ("INT", false, 1),
        ("TERM", true, 130),
        ("TERM", false, 130),
        ("HUP", true, 130),
        ("HUP", false, 130),
    ] {
        let what = format!("{signal}, the terminal stays: {stays}");
        let data = data_dir(&format!("signal-{signal}-{stays}"));
        let mut child = ride_in_a_terminal(&data, "60", stays);
        let pid = child.id().to_string();
        let sent = Command::new("kill").args(["-s", signal, &pid]).status();
        assert!(sent.unwrap().success());
        let begun = std::time::Instant::now();
        assert_eq!(child.wait().unwrap().code(), Some(code), "{what}");
        assert!(begun.elapsed().as_secs() < 4, "{what}");
        let dir = &session_dirs(&data)[0];
        assert!(!dir.join(".lock").exists(), "{what}");
        let session = session_json(dir);
        assert_eq!(session["end_reason"], "stopped_early", "{what}");
        let stream = fs::read_to_string(dir.join("stream.csv")).unwrap();
        let seconds: Vec<_> = stream.lines().skip(1).collect();
        assert!(seconds.len() > 30, "{what}");
        assert_eq!(session["elapsed_s"], seconds.len(), "{what}");
        for (t, line) in seconds.iter().enumerate() {
            assert!(line.starts_with(&format!("{t},")), "{what}: {line}");
        }
        let kinds: Vec<Value> = events(dir).iter().map(|own| own["type"].clone()).collect();
        assert_eq!(kinds, ["stop"], "{what}");
    }
}

/// The signal comes while the trainer lets go, or some time after the summary
/// could not be printed. Where all can be printed, as on Windows after its
/// console was closed, only the signal tells.
#[cfg(unix)]
#[test]
fn an_end_from_outside_after_ctrl_c_is_one() {
    let start = |n: u32| {
        let data = data_dir(&format!("late-{n}"));
        let closes = !n.is_multiple_of(4);
        // A program that has printed all is over once the trainer has let go:
        // slow enough for the signal to come before that.
        let speed = if closes { "2" } else { "0.5" };
        let child = ride_at(speed, &data, &["--json"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        (n, closes, data, child)
    };
    let end =
        |(n, closes, data, mut child): (u32, bool, std::path::PathBuf, std::process::Child)| {
            let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
            assert!(lines.any(|line| line.unwrap().contains("\"t_s\":1,")));
            let then = if closes {
                drop((lines, child.stderr.take()));
                // Up to 0.16 s: well within what it waits for the signal.
                format!("sleep 0.{:03}; kill -s HUP", 5 * n)
            } else {
                std::thread::spawn(move || lines.for_each(drop));
                format!("sleep 0.0{}; kill -s TERM", n / 4)
            };
            let pid = child.id();
            let both = format!("kill -s INT {pid}; {then} {pid}");
            let sent = Command::new("sh").args(["-c", &both]).status();
            assert!(sent.unwrap().success());
            assert_eq!(child.wait().unwrap().code(), Some(130), "{both}");
            let dir = &session_dirs(&data)[0];
            assert!(!dir.join(".lock").exists(), "{both}");
            assert_eq!(session_json(dir)["end_reason"], "stopped_early", "{both}");
        };
    // One after the other: on macOS a program that starts at the same moment
    // can inherit the pipe of another and hold it open.
    let rides: Vec<_> = (0..32).map(start).collect();
    std::thread::scope(|scope| {
        for ride in rides {
            scope.spawn(move || end(ride));
        }
    });
}

/// As with `takeapull ride ... | head`.
#[cfg(unix)]
#[test]
fn a_ride_that_nobody_reads_is_ridden_to_the_end() {
    let data = data_dir("nobody-reads");
    let child = ride_in_a_terminal(&data, "120", false);
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    let dir = &session_dirs(&data)[0];
    assert!(!dir.join(".lock").exists());
    assert_eq!(session_json(dir)["end_reason"], "completed");
}

/// No file can grow beyond some kilobytes, as on a full disk: what the ride
/// says of its files at the end is what is in them.
#[cfg(unix)]
#[test]
fn a_ride_that_is_not_all_saved_says_how_much_is() {
    let limited = |name: &str, extra: &[&str]| {
        let data = data_dir(name);
        let own = ride(&data, extra);
        let mut command = Command::new("bash");
        // Without the signal the write fails instead.
        command.args(["-c", "trap '' XFSZ; ulimit -f 5; exec \"$@\"", "bash"]);
        command.arg(own.get_program()).args(own.get_args());
        let output = command.stdin(Stdio::null()).output().unwrap();
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let dirs = session_dirs(&data);
        assert_eq!(dirs.len(), 1, "{dirs:?}");
        let stream = fs::read_to_string(dirs[0].join("stream.csv")).unwrap();
        // Without the head, and without a last line that was cut.
        let rows = stream.matches('\n').count() - 1;
        assert!((10..180).contains(&rows), "{rows}");
        assert!(!dirs[0].join("activity-simulated.fit").exists());
        (output, rows)
    };
    let (output, rows) = limited("part", &["--fit"]);
    let shown = String::from_utf8(output.stdout).unwrap();
    let part = format!(
        "Only the first {}:{:02} of 3:00 are saved in ",
        rows / 60,
        rows % 60
    );
    assert!(shown.contains(&part), "{part}: {shown}");
    assert!(!shown.contains("Session saved"), "{shown}");
    let (output, rows) = limited("part-json", &["--json"]);
    let last = json_lines(&output.stdout).pop().unwrap();
    assert_eq!(last["saved_s"], rows, "{last}");
}

#[test]
fn a_workout_above_the_cap_is_refused() {
    let data = data_dir("cap");
    let output = ride(&data, &["--max-watts", "250"]).output().unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("263 W") && stderr.contains("--max-watts"),
        "{stderr}"
    );
}
