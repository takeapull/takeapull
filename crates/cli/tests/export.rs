//! `takeapull sessions` and `takeapull export`: sessions written as FIT
//! files, decoded with `fitparser`, an independent decoder, and checked
//! against what the session recorded.

mod common;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::UNIX_EPOCH;

use common::{data_dir, json_lines, run_err, run_ok, session_dirs, takeapull, workout};
use fitparser::profile::MesgNum;
use fitparser::{FitDataRecord, Value as Fit};
use serde_json::Value;
use takeapull_core::session::{EventType, Sample, step_results};
use takeapull_core::workout::{Category, Origin};
use takeapull_store::{SessionFiles, read_session, read_summary, rebuild_summary};

/// A session recorded by the wave 1 build before export existed: the
/// three-minute workout on the simulator, paused by hand from second 21
/// to 31 and with the first effort skipped at second 71.
fn wave1_session() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wave1-session")
}

/// A session of Recovery Spin 30, a workout the open library does not
/// hold: recorded on the simulator as an open-library workout, with the
/// warm-up skipped at second 13 and the main set at second 26, and ended
/// at second 41.
fn recovery_spin_session() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/recovery-spin-30-session")
}

// ---- decoding --------------------------------------------------------------

fn of_kind(messages: &[FitDataRecord], kind: MesgNum) -> Vec<&FitDataRecord> {
    messages.iter().filter(|m| m.kind() == kind).collect()
}

fn get<'a>(m: &'a FitDataRecord, name: &str) -> Option<&'a Fit> {
    m.fields()
        .iter()
        .find(|f| f.name() == name)
        .map(|f| f.value())
}

fn num(m: &FitDataRecord, name: &str) -> f64 {
    match get(m, name) {
        Some(Fit::UInt8(v)) => f64::from(*v),
        Some(Fit::UInt16(v)) => f64::from(*v),
        Some(Fit::UInt32(v)) => f64::from(*v),
        Some(Fit::SInt64(v)) => *v as f64,
        Some(Fit::Float64(v)) => *v,
        other => panic!("{:?} {name}: not a number: {other:?}", m.kind()),
    }
}

fn time(m: &FitDataRecord, name: &str) -> u64 {
    match get(m, name) {
        Some(Fit::Timestamp(t)) => u64::try_from(t.timestamp()).unwrap(),
        other => panic!("{name}: not a time: {other:?}"),
    }
}

fn text<'a>(m: &'a FitDataRecord, name: &str) -> &'a str {
    match get(m, name) {
        Some(Fit::String(s)) => s,
        other => panic!("{name}: not text: {other:?}"),
    }
}

/// What a FIT file says, in seconds from its start.
#[derive(Debug)]
struct Decoded {
    /// Start and elapsed seconds of each lap.
    laps: Vec<(u64, f64)>,
    /// Of each lap: timer seconds, work, average and maximum power, and
    /// average heart rate.
    lap_figures: Vec<[Option<f64>; 5]>,
    /// Timer events: type and second.
    timer: Vec<(String, u64)>,
    records: usize,
    elapsed_s: f64,
    timer_s: f64,
    avg_power_w: f64,
    max_power_w: f64,
    work_j: f64,
}

fn decode(bytes: &[u8], start: u64) -> Decoded {
    let messages = fitparser::from_bytes(bytes).unwrap_or_else(|e| panic!("not FIT: {e}"));
    let file_id = of_kind(&messages, MesgNum::FileId)[0];
    assert_eq!(time(file_id, "time_created"), start);
    let laps = of_kind(&messages, MesgNum::Lap)
        .iter()
        .map(|l| (time(l, "start_time") - start, num(l, "total_elapsed_time")))
        .collect();
    let lap_figures = of_kind(&messages, MesgNum::Lap)
        .iter()
        .map(|l| {
            [
                "total_timer_time",
                "total_work",
                "avg_power",
                "max_power",
                "avg_heart_rate",
            ]
            .map(|name| get(l, name).map(|_| num(l, name)))
        })
        .collect();
    let timer = of_kind(&messages, MesgNum::Event)
        .iter()
        .map(|m| {
            assert_eq!(text(m, "event"), "timer");
            (
                text(m, "event_type").to_owned(),
                time(m, "timestamp") - start,
            )
        })
        .collect();
    let sessions = of_kind(&messages, MesgNum::Session);
    assert_eq!(sessions.len(), 1);
    let s = sessions[0];
    assert_eq!(text(s, "sport"), "cycling");
    assert_eq!(text(s, "sub_sport"), "indoor_cycling");
    Decoded {
        laps,
        lap_figures,
        timer,
        records: of_kind(&messages, MesgNum::Record).len(),
        elapsed_s: num(s, "total_elapsed_time"),
        timer_s: num(s, "total_timer_time"),
        avg_power_w: num(s, "avg_power"),
        max_power_w: num(s, "max_power"),
        work_j: num(s, "total_work"),
    }
}

// ---- what the session recorded ---------------------------------------------

/// Runs of rows by step: step, first row, rows.
fn step_runs(samples: &[Sample]) -> Vec<(u32, u32, u32)> {
    let mut runs: Vec<(u32, u32, u32)> = Vec::new();
    for s in samples {
        let step = s.step_index.unwrap();
        match runs.last_mut() {
            Some(run) if run.0 == step => run.2 += 1,
            _ => runs.push((step, s.t_s, 1)),
        }
    }
    runs
}

/// Each pause as its first paused row and the row after it, from the
/// `pause` and `resume` events.
fn pauses(files: &SessionFiles) -> Vec<(u32, u32)> {
    let end = files.samples.len() as u32;
    let mut pauses = Vec::new();
    let mut open = None;
    for e in &files.events {
        match e.kind {
            EventType::Pause => open = Some(e.t_s),
            EventType::Resume => {
                let paused = e.value_from.unwrap() as u32;
                let from = e.t_s + 1 - paused;
                // A pause asked for in the middle of a second shows from
                // the next row.
                let asked = open.take().unwrap();
                assert!(from == asked || from == asked + 1, "{asked} {from}");
                pauses.push((from, e.t_s + 1));
            }
            _ => {}
        }
    }
    if let Some(asked) = open {
        let from = files.samples[asked as usize..]
            .iter()
            .find(|s| s.paused)
            .unwrap()
            .t_s;
        pauses.push((from, end));
    }
    pauses
}

/// Checks a FIT file against the session it was written from.
fn check_against(bytes: &[u8], files: &SessionFiles) -> Decoded {
    let start = files
        .start_time()
        .unwrap()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let fit = decode(bytes, start);
    let samples = &files.samples;
    let elapsed = files.session.elapsed_s.unwrap();
    assert_eq!(samples.len() as u32, elapsed);

    // One lap per step played, as long as the step's rows.
    let runs = step_runs(samples);
    let laps: Vec<(u64, f64)> = runs
        .iter()
        .map(|&(_, first, rows)| (u64::from(first), f64::from(rows)))
        .collect();
    assert_eq!(fit.laps, laps);

    // Each lap says what the per-step result of the summary says: the
    // same span, riding time, work and power, and heart rate to the beat.
    let steps = step_results(samples);
    assert_eq!(fit.laps.len(), steps.len());
    for ((lap, figures), step) in fit.laps.iter().zip(&fit.lap_figures).zip(&steps) {
        assert_eq!(*lap, (u64::from(step.start_s), f64::from(step.elapsed_s)));
        let half_up = |v: Option<f64>| v.map(|v| (v + 0.5).floor());
        // The file has a power column, so a lap without power has work 0.
        let has_power = steps.iter().any(|s| s.power_w.count() > 0);
        assert_eq!(
            *figures,
            [
                Some(f64::from(step.riding_s)),
                has_power.then(|| step.power_w.sum()),
                half_up(step.power_w.average()),
                step.power_w.max(),
                half_up(step.hr_bpm.average()),
            ],
            "step {:?}",
            step.step_index
        );
    }

    // Every pause is a stop of the timer, and the end stops it too.
    let pauses = pauses(files);
    assert_eq!(pauses.len() as u32, files.session.pause_count.unwrap());
    let mut timer = vec![("start".to_owned(), 0)];
    for &(from, to) in &pauses {
        timer.push(("stop_all".to_owned(), u64::from(from)));
        if to < elapsed {
            timer.push(("start".to_owned(), u64::from(to)));
        }
    }
    if pauses.last().is_none_or(|&(_, to)| to < elapsed) {
        timer.push(("stop_all".to_owned(), u64::from(elapsed)));
    }
    assert_eq!(fit.timer, timer);
    for &(from, to) in &pauses {
        assert!(samples[from as usize..to as usize].iter().all(|s| s.paused));
    }

    // Totals over the rows outside pauses.
    let riding: Vec<&Sample> = samples.iter().filter(|s| !s.paused).collect();
    let paused_s = files.session.pause_total_s.unwrap();
    assert_eq!(riding.len() as u32, elapsed - paused_s);
    assert_eq!(fit.records, riding.len());
    assert_eq!(fit.elapsed_s, f64::from(elapsed));
    assert_eq!(fit.timer_s, f64::from(elapsed - paused_s));
    let power: Vec<f64> = riding
        .iter()
        .filter_map(|s| s.power_w)
        .map(f64::from)
        .collect();
    let work: f64 = power.iter().sum();
    assert_eq!(fit.work_j, work);
    assert_eq!(fit.avg_power_w, (work / power.len() as f64).round());
    assert_eq!(fit.max_power_w, power.iter().copied().fold(0.0, f64::max));
    fit
}

/// Puts a recorded session directory into a fresh data directory.
fn copy_session(from: &Path, data: &Path, name: &str) -> PathBuf {
    let dir = data.join("sessions").join(name);
    fs::create_dir_all(&dir).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        fs::copy(&path, dir.join(path.file_name().unwrap())).unwrap();
    }
    dir
}

// ---- tests -----------------------------------------------------------------

#[test]
fn a_session_from_the_wave_1_build_exports() {
    let data = data_dir("export-wave1");
    let dir = copy_session(&wave1_session(), &data, "20261210T092658Z-f825c2a4");
    let out = data.join("wave1.fit");
    let stdout = run_ok(&mut takeapull(
        &data,
        &["export", "f825c2a4", "--out", out.to_str().unwrap()],
    ));
    assert!(stdout.contains("6 laps, 1 pauses"), "{stdout}");
    let files = read_session(&dir).unwrap();
    let fit = check_against(&fs::read(&out).unwrap(), &files);
    // The pause by hand from second 21 to 31, and the first effort cut
    // short by the skip.
    assert_eq!(
        fit.timer,
        [
            ("start".to_owned(), 0),
            ("stop_all".to_owned(), 22),
            ("start".to_owned(), 32),
            ("stop_all".to_owned(), 162),
        ]
    );
    assert_eq!(fit.laps.len(), 6);
    assert!(fit.laps[1].1 < 30.0, "{:?}", fit.laps);
    // Export leaves the session as it was.
    for file in ["session.json", "stream.csv", "events.jsonl"] {
        assert_eq!(
            fs::read(dir.join(file)).unwrap(),
            fs::read(wave1_session().join(file)).unwrap(),
            "{file}"
        );
    }

    // Without --out, beside the session's files.
    run_ok(&mut takeapull(&data, &["export", "last"]));
    assert_eq!(
        fs::read(dir.join("activity-simulated.fit")).unwrap(),
        fs::read(&out).unwrap()
    );
    assert!(!dir.join("activity.fit").exists());

    // Into a folder, under the name of the session. Both say that nobody rode it.
    let folder = data.join("folder");
    fs::create_dir(&folder).unwrap();
    let own = ["export", "last", "--out", folder.to_str().unwrap()];
    run_ok(&mut takeapull(&data, &own));
    let name = dir.file_name().unwrap().to_str().unwrap();
    let there = folder.join(format!("{name}-simulated.fit"));
    assert_eq!(fs::read(there).unwrap(), fs::read(&out).unwrap());
    let messages = fitparser::from_bytes(&fs::read(&out).unwrap()).unwrap();
    let mut named = messages[0].fields().iter();
    let named = named.find(|own| own.name() == "product_name").unwrap();
    assert_eq!(named.value().to_string(), "Take a Pull simulator");
}

#[test]
fn a_session_of_a_workout_not_in_the_library_is_listed_and_exported_whole() {
    let data = data_dir("export-not-in-library");
    let dir = copy_session(&recovery_spin_session(), &data, "20261216T211138Z-9ee7ad0c");
    let stderr = run_err(&mut takeapull(
        &data,
        &["workout", "show", "recovery-spin-30"],
    ));
    assert!(stderr.contains("no workout called"), "{stderr}");

    // Listed by the name it was recorded with.
    let listed = json_lines(run_ok(&mut takeapull(&data, &["sessions", "--json"])).as_bytes());
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["workout"], "Recovery Spin 30");
    assert_eq!(
        listed[0]["workout_id"],
        "abac70d39a6590f0e5cf4a6cfdf9cb5f7badff82a1170247b137b6a8d2c053cc"
    );
    assert_eq!(listed[0]["end_reason"], "stopped_early");
    let text = run_ok(&mut takeapull(&data, &["sessions"]));
    assert!(text.contains("Recovery Spin 30"), "{text}");
    assert!(text.contains("0:42"), "{text}");

    // Read back with its name, origin and steps; the steps still give the
    // workout ID it was recorded with.
    let files = read_session(&dir).unwrap();
    let record = files.session.workout.as_ref().unwrap();
    assert_eq!(record.origin, Origin::OpenLibrary);
    assert_eq!(record.name.as_deref(), Some("Recovery Spin 30"));
    assert_eq!(record.category, Some(Category::Recovery));
    assert_eq!(record.planned_duration_s, 1800);
    let durations: Vec<u32> = record.steps.iter().map(|s| s.step.duration_s).collect();
    assert_eq!(durations, [300, 1200, 300]);
    assert_eq!(record.to_workout().id(), record.workout_id);
    assert_eq!(files.session.workout_id, Some(record.workout_id));

    // Exported: one lap a step played.
    let stdout = run_ok(&mut takeapull(&data, &["export", "last"]));
    assert!(stdout.contains("3 laps, 0 pauses"), "{stdout}");
    let fit = check_against(
        &fs::read(dir.join("activity-simulated.fit")).unwrap(),
        &files,
    );
    assert_eq!(fit.laps, [(0, 14.0), (14, 13.0), (27, 15.0)]);

    // Listing and export leave the recorded files as they were.
    for file in ["session.json", "stream.csv", "events.jsonl"] {
        assert_eq!(
            fs::read(dir.join(file)).unwrap(),
            fs::read(recovery_spin_session().join(file)).unwrap(),
            "{file}"
        );
    }
}

#[test]
fn a_simulated_ride_with_a_pause_and_a_skip_exports() {
    let data = data_dir("export-ride");
    let workout = workout();
    let mut child = takeapull(
        &data,
        &["ride", workout.to_str().unwrap(), "--ftp", "250", "--sim"],
    )
    .args(["--speed", "30", "--json", "--fit"])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .spawn()
    .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    // Pause and resume by the clock; skip ten seconds into the second step,
    // counted in that step, so that a longer pause cannot move the skip to
    // another one.
    let mut script = vec![(20, "p"), (30, "p")];
    let mut in_second_step = 0;
    let mut lines = Vec::new();
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        let line: Value = serde_json::from_str(&line.unwrap()).unwrap();
        if line["type"] == "second" {
            let t = line["t_s"].as_u64().unwrap();
            if let Some(i) = script.iter().position(|&(at, _)| at == t) {
                let (_, command) = script.remove(i);
                stdin.write_all(format!("{command}\n").as_bytes()).unwrap();
            }
            if line["step"] == 1 {
                in_second_step += 1;
                if in_second_step == 10 {
                    stdin.write_all(b"s\n").unwrap();
                }
            }
        }
        lines.push(line);
    }
    assert!(child.wait().unwrap().success());
    let summary = lines.last().unwrap();
    assert_eq!(summary["type"], "summary");
    assert_eq!(summary["skipped_step_count"], 1);
    // The pause by hand, and no other.
    assert_eq!(summary["pause_count"], 1);

    let dir = session_dirs(&data).remove(0);
    let name = dir.file_name().unwrap().to_str().unwrap().to_owned();
    let listed = json_lines(run_ok(&mut takeapull(&data, &["sessions", "--json"])).as_bytes());
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["session"], name);
    assert_eq!(listed[0]["end_reason"], "completed");
    assert_eq!(listed[0]["elapsed_s"], summary["elapsed_s"]);
    // The list is read from the summary the ride left, and says what the
    // ride said at its end.
    for figure in [
        "riding_s",
        "work_kj",
        "average_power_w",
        "max_power_w",
        "weighted_power_w",
        "intensity",
        "load",
        "average_hr_bpm",
    ] {
        assert_eq!(listed[0][figure], summary[figure], "{figure}");
        assert!(!summary[figure].is_null(), "{figure}");
    }

    // The summary on disk is the one the engine made while riding: made
    // again from the recorded stream, it is the same to the last byte.
    let session = takeapull_store::read_session_json(&dir).unwrap();
    let rebuilt = rebuild_summary(&dir, &session).unwrap();
    let mut json = serde_json::to_vec(&rebuilt).unwrap();
    json.push(b'\n');
    assert_eq!(fs::read(dir.join("summary.json")).unwrap(), json);
    assert_eq!(read_summary(&dir).unwrap(), rebuilt);
    assert_eq!(rebuilt.ftp_w, Some(250));
    // One result per step played, and the end of the ride printed them.
    let steps = summary["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 6);
    assert_eq!(rebuilt.steps.len(), 6);
    for (printed, step) in steps.iter().zip(&rebuilt.steps) {
        assert_eq!(printed["step"], step.step_index.unwrap());
        assert_eq!(printed["riding_s"], step.riding_s);
        let mean = step.power_w.average().unwrap();
        assert_eq!(printed["average_power_w"], (mean * 10.0).round() / 10.0);
        // The simulated trainer holds a target once it is there.
        assert!(step.mean_abs_error_w().is_some(), "{step:?}");
    }
    assert!(rebuilt.steps[0].in_band_share().unwrap() > 0.5);

    // `ride --fit` wrote it at the end; `export` writes the same.
    let fit_file = dir.join("activity-simulated.fit");
    assert_eq!(summary["fit_file"], fit_file.to_str().unwrap());
    let out = data.join("export.fit");
    run_ok(&mut takeapull(
        &data,
        &["export", &name, "--out", out.to_str().unwrap()],
    ));
    let bytes = fs::read(&out).unwrap();
    assert_eq!(bytes, fs::read(&fit_file).unwrap());

    let files = read_session(&dir).unwrap();
    let fit = check_against(&bytes, &files);
    // Laps match the steps: all six played, the skipped one cut short.
    assert_eq!(fit.laps.len(), 6);
    assert!(fit.laps[1].1 < 30.0, "{:?}", fit.laps);
    // The pause by hand is the one stop of the timer; `check_against` has
    // compared its seconds with the recording. Typed when second 20 and
    // second 30 were printed, neither command can land earlier. How much
    // later depends on the load of the machine: the ride runs at 30 times
    // real time.
    let pauses = pauses(&files);
    assert_eq!(pauses.len(), 1);
    let (from, to) = pauses[0];
    assert!(from >= 20 && to >= 30 && from < to, "{pauses:?}");
    // Totals agree with what the ride reported.
    assert_eq!(fit.elapsed_s, summary["elapsed_s"].as_f64().unwrap());
    assert_eq!(fit.timer_s, summary["riding_s"].as_f64().unwrap());
    assert_eq!(
        fit.avg_power_w,
        summary["average_power_w"].as_f64().unwrap().round()
    );
    assert_eq!(fit.max_power_w, summary["max_power_w"].as_f64().unwrap());
    assert_eq!(
        (fit.work_j / 100.0).round() / 10.0,
        summary["work_kj"].as_f64().unwrap()
    );
}

#[test]
fn sessions_lists_and_export_picks() {
    let data = data_dir("export-pick");
    let text = run_ok(&mut takeapull(&data, &["sessions"]));
    assert!(text.contains("No sessions yet"), "{text}");
    assert!(run_err(&mut takeapull(&data, &["export", "last"])).contains("no sessions yet"));

    copy_session(&wave1_session(), &data, "20261210T092658Z-f825c2a4");
    copy_session(&wave1_session(), &data, "20261211T080000Z-0a0b0c0d");
    // Recorded before summaries existed: the sessions have none yet.
    let dirs = session_dirs(&data);
    assert!(dirs.iter().all(|d| !d.join("summary.json").exists()));
    let text = run_ok(&mut takeapull(&data, &["sessions"]));
    assert!(text.contains("20261210T092658Z-f825c2a4"), "{text}");
    assert!(text.contains("2:42"), "{text}");
    assert!(text.contains("78 %"), "{text}");
    assert!(text.contains("simulator"), "{text}");
    // Listing made them, from the streams; the next listing reads them and
    // says the same, with both sessions added up in the last line.
    let summaries: Vec<_> = dirs.iter().map(|d| read_summary(d).unwrap()).collect();
    assert_eq!(summaries[0], summaries[1]);
    assert_eq!(summaries[0].elapsed_s, 162);
    assert_eq!(summaries[0].riding_s, 152);
    let written: Vec<_> = dirs
        .iter()
        .map(|d| fs::read(d.join("summary.json")).unwrap())
        .collect();
    assert_eq!(run_ok(&mut takeapull(&data, &["sessions"])), text);
    for (dir, bytes) in dirs.iter().zip(&written) {
        assert_eq!(&fs::read(dir.join("summary.json")).unwrap(), bytes);
        // The stream is not needed for the list any more.
        fs::rename(dir.join("stream.csv"), dir.join("stream.away")).unwrap();
    }
    assert_eq!(run_ok(&mut takeapull(&data, &["sessions"])), text);
    for dir in &dirs {
        fs::rename(dir.join("stream.away"), dir.join("stream.csv")).unwrap();
    }
    let average = summaries[0].average_power_w().unwrap();
    assert!(text.contains(&format!("{average:.0} W")), "{text}");
    let total = text.lines().last().unwrap();
    assert!(total.starts_with("2 sessions: 5:04 riding, "), "{total}");

    let stderr = run_err(&mut takeapull(&data, &["export", "20261"]));
    assert!(stderr.contains("could be any of"), "{stderr}");
    let stderr = run_err(&mut takeapull(&data, &["export", "nothing-like-it"]));
    assert!(stderr.contains("no session matches"), "{stderr}");
    let stdout = run_ok(&mut takeapull(&data, &["export", "last"]));
    assert!(stdout.contains("20261211T080000Z-0a0b0c0d"), "{stdout}");

    // A finished ride with a line that cannot be read keeps all the others,
    // and both the list and the export say what is missing.
    let elsewhere = data_dir("export-bad-line");
    let dir = copy_session(&wave1_session(), &elsewhere, "20261211T090000Z-0b0c0d0e");
    let stream = fs::read_to_string(dir.join("stream.csv")).unwrap();
    fs::write(
        dir.join("stream.csv"),
        stream.replacen("\n99,", "\n99,0,", 1),
    )
    .unwrap();
    let _ = fs::remove_file(dir.join("summary.json"));
    for command in [&["sessions"][..], &["export", "last"]] {
        let output = takeapull(&elsewhere, command).output().unwrap();
        common::check(&output);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("warning: 1 line of "), "{stderr}");
        assert!(stderr.contains("could not be read and is left out"));
    }

    // An unfinished session is closed first, as on a ride.
    let open = copy_session(&wave1_session(), &data, "20261212T080000Z-0e0f0a0b");
    let session = fs::read_to_string(open.join("session.json")).unwrap();
    fs::write(
        open.join("session.json"),
        session.replace("\"end_reason\": \"completed\"", "\"end_reason\": null"),
    )
    .unwrap();
    let output = takeapull(&data, &["export", "0e0f0a0b"]).output().unwrap();
    common::check(&output);
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("Closed a session cut off by a crash")
    );

    // One cut off with a row that cannot be read: closed without that row,
    // and both the closing and the list say so.
    let damaged = copy_session(&wave1_session(), &data, "20261213T080000Z-0c0d0e0f");
    let session = fs::read_to_string(damaged.join("session.json")).unwrap();
    fs::write(
        damaged.join("session.json"),
        session.replace("\"end_reason\": \"completed\"", "\"end_reason\": null"),
    )
    .unwrap();
    let stream = fs::read_to_string(damaged.join("stream.csv")).unwrap();
    let mut lines: Vec<&str> = stream.split('\n').collect();
    lines[100] = "99,not a row";
    fs::write(damaged.join("stream.csv"), lines.join("\n")).unwrap();
    let output = takeapull(&data, &["sessions"]).output().unwrap();
    common::check(&output);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("could not be read"), "{stderr}");
    let text = String::from_utf8(output.stdout).unwrap();
    let flagged: Vec<&str> = text
        .lines()
        .filter(|l| l.contains("unreadable rows left out"))
        .collect();
    assert_eq!(flagged.len(), 1, "{text}");
    assert!(
        flagged[0].starts_with("20261213T080000Z-0c0d0e0f"),
        "{text}"
    );
    assert!(flagged[0].contains("2:41"), "{text}");
    // Recovery left its summary, of the 161 rows that read.
    assert_eq!(read_summary(&damaged).unwrap().elapsed_s, 161);
    let listed = json_lines(run_ok(&mut takeapull(&data, &["sessions", "--json"])).as_bytes());
    let flags: Vec<&Value> = listed.iter().map(|l| &l["quality_flags"]).collect();
    assert_eq!(
        flags[3],
        &serde_json::json!(["unreadable_rows"]),
        "{flags:?}"
    );
    assert!(flags[..3].iter().all(|f| f.is_null()), "{flags:?}");
}
