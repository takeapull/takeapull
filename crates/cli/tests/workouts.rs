//! `takeapull workout`, and `ride` by the name of a library workout.

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;

use common::{
    data_dir, json_lines, run_err, run_ok, session_dirs, session_json, takeapull, workout,
};
use serde_json::Value;

fn list(data: &Path) -> Vec<Value> {
    json_lines(run_ok(&mut takeapull(data, &["workout", "list", "--json"])).as_bytes())
}

fn library_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../workouts/library")
}

/// The keys of the open library: its `.zwo` files without the extension.
fn open_library_keys() -> BTreeSet<String> {
    fs::read_dir(library_dir())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "zwo"))
        .map(|p| p.file_stem().unwrap().to_string_lossy().into_owned())
        .collect()
}

const ZONES: [&str; 8] = ["RC", "EN", "TP", "SW", "TH", "VO", "AN", "SP"];

#[test]
fn the_open_library_is_listed_by_zone_level_and_load() {
    let data = data_dir("workout-list");
    let workouts = list(&data);
    // Every workout of the open library, once, and nothing else.
    let keys: BTreeSet<String> = workouts
        .iter()
        .map(|w| w["key"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(keys, open_library_keys());
    assert_eq!(workouts.len(), keys.len());
    for w in &workouts {
        assert_eq!(w["origin"], "open_library", "{w}");
        assert!(w["name"].is_string() && w["category"].is_string(), "{w}");
        assert_eq!(w["file"], Value::Null);
        // Every target is a share of FTP: an intensity without an FTP.
        assert!(w["planned_intensity"].as_f64().unwrap() > 0.4, "{w}");
        assert!(w["shape"].is_string() && w["structure"].is_string(), "{w}");
        // Recovery has no level; the zones that do are modelled.
        assert_eq!(w["level"].is_null(), w["zone"] == "RC", "{w}");
    }
    let recovery = &workouts[0];
    assert_eq!(recovery["key"], "rc-idle-30-20");
    assert_eq!(recovery["duration_s"], 1800);
    assert_eq!(recovery["title"], "RC IDLE");

    // By zone, then level, then load.
    let rank = |w: &Value| {
        (
            ZONES.iter().position(|z| w["zone"] == *z).unwrap(),
            w["level"].as_f64().unwrap_or(0.0),
            w["planned_load"].as_f64().unwrap(),
        )
    };
    for pair in workouts.windows(2) {
        assert!(
            rank(&pair[0]) <= rank(&pair[1]),
            "{} then {}",
            pair[0],
            pair[1]
        );
    }
    let by_key = |key: &str| workouts.iter().find(|w| w["key"] == key).unwrap();
    let pull = by_key("th-pull-60-4x6");
    assert_eq!(pull["zone"], "TH");
    assert_eq!(pull["shape"], "pull");
    assert_eq!(
        pull["title"],
        format!("TH {:.1} PULL", pull["level"].as_f64().unwrap())
    );
    let generated = by_key("th-delta-60-3x9");
    assert_eq!(generated["structure"], "3 × 9");
    assert_eq!(generated["level_version"], "level/v1");
    assert_eq!(generated["benchmark"], false);

    // One benchmark in each zone from endurance to anaerobic.
    let mut benchmarks: Vec<&str> = workouts
        .iter()
        .filter(|w| w["benchmark"] == true)
        .map(|w| w["zone"].as_str().unwrap())
        .collect();
    benchmarks.sort_unstable();
    assert_eq!(benchmarks, ["AN", "EN", "SW", "TH", "TP", "VO"]);

    let text = run_ok(&mut takeapull(&data, &["workout", "list"]));
    assert!(
        text.lines()
            .any(|l| l.starts_with("th-pull-60-2x15 ") && l.ends_with("  benchmark")),
        "{text}"
    );
    assert!(text.contains("Threshold Pull 4 × 6"), "{text}");
    assert!(text.contains("3:00:00"), "{text}");
    assert!(text.contains("TH ") && text.contains("DELTA"), "{text}");
}

#[test]
fn show_explains_the_level() {
    let data = data_dir("workout-show-level");
    let text = run_ok(&mut takeapull(
        &data,
        &["workout", "show", "th-delta-60-3x9"],
    ));
    let first = text.lines().next().unwrap();
    assert!(
        first.starts_with("TH ") && first.ends_with("DELTA  1:00:00  3 × 9"),
        "{text}"
    );
    assert!(text.contains("at or above 90 % of FTP"), "{text}");
    assert!(text.contains("Hardest at"), "{text}");
    assert!(text.contains("level/v1"), "{text}");

    let shown = json_lines(
        run_ok(&mut takeapull(
            &data,
            &["workout", "show", "th-delta-60-3x9", "--json"],
        ))
        .as_bytes(),
    )
    .remove(0);
    assert_eq!(shown["shape"], "delta");
    let level = &shown["level"];
    assert_eq!(level["version"], "level/v1");
    assert_eq!(level["floor_pct"], 90);
    assert_eq!(level["at_floor_s"], 27 * 60);
    assert_eq!(level["above_ftp_s"], 9 * 60);
    assert!(level["peak"]["reserve"].as_f64().unwrap() > 0.0);

    // Recovery has no level, and no lines about one.
    let text = run_ok(&mut takeapull(&data, &["workout", "show", "rc-idle-30-20"]));
    assert!(text.starts_with("RC IDLE  30:00  20\n"), "{text}");
    assert!(!text.contains("Level"), "{text}");
    assert!(!text.contains("benchmark"), "{text}");

    // A benchmark says so.
    let text = run_ok(&mut takeapull(
        &data,
        &["workout", "show", "th-pull-60-2x15"],
    ));
    assert!(text.contains("  a benchmark: plain and steady"), "{text}");
}

#[test]
fn import_then_list_show_and_ride_by_name() {
    let data = data_dir("workout-import");
    let stdout = run_ok(takeapull(&data, &["workout", "import"]).arg(workout()));
    assert!(stdout.contains("as three_minutes"), "{stdout}");
    let copy = data.join("workouts").join("three_minutes.zwo");
    assert_eq!(fs::read(&copy).unwrap(), fs::read(workout()).unwrap());
    // Once is enough.
    let stderr = run_err(takeapull(&data, &["workout", "import"]).arg(workout()));
    assert!(
        stderr.contains("already in the library as three_minutes"),
        "{stderr}"
    );

    let workouts = list(&data);
    assert_eq!(workouts.len(), open_library_keys().len() + 1);
    // No category, so no zone: listed last.
    let imported = workouts.last().unwrap();
    assert_eq!(imported["key"], "three_minutes");
    assert_eq!(imported["origin"], "imported_zwo");
    assert_eq!(imported["name"], "Three minutes");
    assert_eq!(imported["file"], copy.to_str().unwrap());

    run_ok(&mut takeapull(&data, &["config", "set", "ftp", "200"]));
    let shown = json_lines(
        run_ok(&mut takeapull(
            &data,
            &["workout", "show", "three minutes", "--json"],
        ))
        .as_bytes(),
    )
    .remove(0);
    assert_eq!(shown["key"], "three_minutes");
    assert_eq!(shown["duration_s"], 180);
    assert_eq!(shown["ftp_w"], 200);
    let steps = shown["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 6);
    assert_eq!(steps[0]["kind"], "ramp");
    assert_eq!(steps[0]["target_start_w"], 100.0);
    assert_eq!(steps[1]["start_s"], 60);
    assert_eq!(steps[1]["target_start"], 105.0);
    assert_eq!(steps[1]["target_start_w"], 210.0);
    assert!(shown["planned_load"].as_f64().unwrap() > 0.0);

    let text = run_ok(&mut takeapull(&data, &["workout", "show", "three_minutes"]));
    assert!(text.contains("105 % FTP (210 W)"), "{text}");
    assert!(text.contains("at FTP 200 W"), "{text}");

    // Ridden by name: an imported file keeps its origin and no name.
    let output = takeapull(&data, &["ride", "three_minutes", "--sim", "--speed", "120"])
        .arg("--json")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    common::check(&output);
    let session = session_json(&session_dirs(&data)[0]);
    assert_eq!(session["workout"]["origin"], "imported_zwo");
    assert_eq!(session["workout"]["name"], Value::Null);
    assert_eq!(session["planned_duration_s"], 180);
}

/// Starts a ride of `workout` on the simulator, ends it after its first
/// second and returns the session it left.
fn ride_a_second(data: &Path, workout: &str) -> Value {
    let mut child = takeapull(data, &["ride", workout, "--ftp", "250", "--sim", "--json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let stdout = BufReader::new(child.stdout.take().unwrap());
    let mut ended = false;
    // Read to the end: a closed pipe would fail the ride.
    for line in stdout.lines() {
        if !ended && line.unwrap().contains("\"type\":\"second\"") {
            stdin.write_all(b"q\n").unwrap();
            ended = true;
        }
    }
    assert!(child.wait().unwrap().success());
    session_json(&session_dirs(data)[0])
}

#[test]
fn an_open_library_workout_is_ridden_by_name_as_open_library() {
    let data = data_dir("workout-ride-library");
    let session = ride_a_second(&data, "Recovery Idle 20");
    assert_eq!(session["workout"]["origin"], "open_library");
    assert_eq!(session["workout"]["name"], "Recovery Idle 20");
    assert_eq!(session["planned_duration_s"], 1800);
    assert_eq!(session["end_reason"], "stopped_early");
}

#[test]
fn an_open_library_workout_is_ridden_by_path_as_open_library() {
    // A copy of a library file under the rider's own name, ridden by its
    // path: the same workout id, so the same open-library workout, and the
    // file's own name stays out of the session.
    let data = data_dir("workout-ride-library-file");
    let text = fs::read_to_string(library_dir().join("rc-idle-30-20.zwo"))
        .unwrap()
        .replace("Recovery Idle 20", "My easy day");
    assert!(text.contains("<name>My easy day</name>"));
    fs::create_dir_all(&data).unwrap();
    let own = data.join("easy.zwo");
    fs::write(&own, text).unwrap();

    let shown = json_lines(
        run_ok(&mut takeapull(
            &data,
            &["workout", "show", own.to_str().unwrap(), "--json"],
        ))
        .as_bytes(),
    )
    .remove(0);
    assert_eq!(shown["origin"], "open_library");
    assert_eq!(shown["name"], "Recovery Idle 20");

    let by_path = ride_a_second(&data, own.to_str().unwrap());
    assert_eq!(by_path["workout"]["origin"], "open_library");
    assert_eq!(by_path["workout"]["name"], "Recovery Idle 20");

    // The same record as when it is ridden by name.
    let other = data_dir("workout-ride-library-name");
    let by_name = ride_a_second(&other, "rc-idle-30-20");
    assert_eq!(by_path["workout"], by_name["workout"]);
    assert_eq!(by_path["workout_id"], by_name["workout_id"]);
}

#[test]
fn a_workout_that_is_not_there() {
    let data = data_dir("workout-missing");
    let stderr = run_err(&mut takeapull(&data, &["workout", "show", "hill climb"]));
    assert!(stderr.contains("no workout called"), "{stderr}");
    let stderr = run_err(&mut takeapull(
        &data,
        &["ride", "missing.zwo", "--sim", "--ftp", "250"],
    ));
    assert!(stderr.contains("missing.zwo: no such file"), "{stderr}");
    let stderr = run_err(&mut takeapull(&data, &["workout", "show", "threshold"]));
    assert!(stderr.contains("could be any of"), "{stderr}");
    assert!(stderr.contains("th-delta-60-3x9"), "{stderr}");

    // A key or a name the library does not hold is not found, and is not
    // taken for another workout; nothing is ridden or recorded.
    for query in ["recovery-spin-30", "Recovery Spin 30"] {
        let stderr = run_err(&mut takeapull(&data, &["workout", "show", query]));
        assert!(
            stderr.contains(&format!("no workout called {query:?}")),
            "{stderr}"
        );
    }
    let stderr = run_err(&mut takeapull(
        &data,
        &["ride", "recovery-spin-30", "--sim", "--ftp", "250"],
    ));
    assert!(
        stderr.contains("no workout called \"recovery-spin-30\""),
        "{stderr}"
    );
    assert!(session_dirs(&data).is_empty());
}

/// A file of somebody else can neither rule the terminal nor fill the memory.
#[test]
fn a_file_made_to_do_harm_does_none() {
    let data = data_dir("workout-harm");
    fs::create_dir_all(&data).unwrap();
    let file = |name: &str, title: &str, steps: &str| {
        let path = data.join(name);
        let text =
            format!("<workout_file><name>{title}</name><workout>{steps}</workout></workout_file>");
        fs::write(&path, text).unwrap();
        path
    };
    let step = r#"<SteadyState Duration="60" Power="0.5"/>"#;
    let evil = file("a.zwo", "\u{1b}[2J\u{9b}1AEasy\u{202e}", step);
    let evil = evil.to_str().unwrap();
    for args in [["workout", "show", evil], ["workout", "import", evil]] {
        let shown = run_ok(&mut takeapull(&data, &args));
        assert!(shown.contains("[2J1AEasy"), "{shown:?}");
        assert!(
            !shown.contains(['\u{1b}', '\u{9b}', '\u{202e}']),
            "{shown:?}"
        );
    }

    let forever = r#"<IntervalsT Repeat="4294967295" OnDuration="60" OnPower="\u{1b}[2J1"/>"#;
    let wrong = file("b.zwo", "b", &forever.replace("\\u{1b}", "\u{1b}"));
    let why = run_err(&mut takeapull(
        &data,
        &["workout", "show", wrong.to_str().unwrap()],
    ));
    assert!(why.contains("OnPower: `[2J1` is not a number"), "{why:?}");
    assert!(!why.contains('\u{1b}'), "{why:?}");
    let endless = file("c.zwo", "c", &forever.replace("\\u{1b}[2J", ""));
    let why = run_err(&mut takeapull(
        &data,
        &["workout", "import", endless.to_str().unwrap()],
    ));
    assert!(why.contains("longer than 24 hours"), "{why:?}");
}
