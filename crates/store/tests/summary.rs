//! `summary.json`: written when a session ends, and made again from the
//! stream whenever it is missing, out of date or not this session's.

use std::fs;
use std::path::{Path, PathBuf};

use takeapull_core::session::{
    EndReason, Event, SUMMARY_VERSION, Sample, Session, SessionSink, SessionSummary, SessionTotals,
    Setup, Source, StartTime,
};
use takeapull_core::workout::{Origin, Scaling, Step, StepRole, TargetKind, Workout};
use takeapull_store::{
    STREAM_FILE, SUMMARY_FILE, Store, UNREADABLE_ROWS, new_session_id, read_session_json,
    read_summary, rebuild_summary, summary_of,
};

const FTP_W: u32 = 250;

/// A fresh, empty data directory for one test.
fn data_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("store-summary-{name}"));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn workout() -> Workout {
    let mut workout = Workout::new(Origin::UserCreated);
    workout
        .push(Step::steady(StepRole::Work, 60, TargetKind::Watts, 200.0))
        .push(Step::steady(
            StepRole::Recovery,
            60,
            TargetKind::Watts,
            120.0,
        ));
    workout
}

/// Two minutes with a pause, a gap in each reading and cadence and speed
/// to a fraction, as the engine rounds them.
fn rows() -> Vec<Sample> {
    (0..120u32)
        .map(|t| {
            let step = t / 60;
            let target = if step == 0 { 200 } else { 120 };
            let paused = (40..45).contains(&t);
            Sample {
                t_s: t,
                step_index: Some(step),
                target_power_w: Some(target),
                power_w: (t % 31 != 7).then_some(i32::from(target) + (t as i32 * 7) % 23 - 11),
                hr_bpm: (t % 17 != 3).then_some(120 + (t / 4) as u16),
                cadence_rpm: (t % 13 != 5).then(|| 85.0 + f64::from(t % 9) / 10.0),
                speed_kph: Some(30.0 + f64::from(t % 7) / 100.0),
                paused,
                erg_on: true,
                power_readings: None,
            }
        })
        .collect()
}

/// Records `rows` as the engine does: every row to the recorder and to the
/// totals, then the summary and the end. `end` as `None` leaves the session
/// open, as a crash would.
fn record(store: &Store, rows: &[Sample], end: Option<EndReason>) -> (PathBuf, SessionSummary) {
    let mut session = Session::starting(
        new_session_id(),
        &workout(),
        Scaling::new(FTP_W),
        Source::Simulator,
        Setup::default(),
    );
    session.set_start_time(&StartTime {
        started_at: "2026-12-10T17:00:00Z".into(),
        date: "2026-12-10".into(),
        weekday: 4,
        local_hour: 18,
    });
    let mut sink = store.session_sink();
    sink.start(&session).unwrap();
    let mut totals = SessionTotals::for_ftp(FTP_W);
    for row in rows {
        sink.sample(row).unwrap();
        totals.push_sample(row);
    }
    let dir = sink.dir().unwrap().to_path_buf();
    if let Some(reason) = end {
        let stop = Event::stop(rows.len() as u32 - 1, reason);
        sink.event(&stop).unwrap();
        totals.push_event(&stop);
        totals.finish(&mut session, reason, reason == EndReason::Completed);
        sink.summary(totals.summary()).unwrap();
        sink.finish(&session).unwrap();
    }
    (dir, totals.summary().clone())
}

fn file(dir: &Path) -> Vec<u8> {
    fs::read(dir.join(SUMMARY_FILE)).unwrap()
}

#[test]
fn the_summary_is_written_at_the_end_and_read_back() {
    let store = Store::open(data_dir("written")).unwrap();
    let (dir, live) = record(&store, &rows(), Some(EndReason::Completed));
    assert_eq!(live.elapsed_s, 120);
    assert_eq!(live.riding_s, 115);
    assert_eq!(live.ftp_w, Some(FTP_W));
    assert_eq!(live.steps.len(), 2);
    assert!(live.load.is_some());

    // One line of JSON, which says its version.
    let bytes = file(&dir);
    assert_eq!(bytes.iter().filter(|&&b| b == b'\n').count(), 1);
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(json["version"], SUMMARY_VERSION);
    assert_eq!(json["elapsed_s"], 120);

    // Read back, it is the summary the recorder was given, to the last
    // digit of every sum.
    assert_eq!(read_summary(&dir).unwrap(), live);
    let session = read_session_json(&dir).unwrap();
    assert_eq!(summary_of(&dir, &session).unwrap(), live);
    // Reading does not touch the file.
    assert_eq!(file(&dir), bytes);
}

#[test]
fn rebuilt_from_the_stream_it_is_the_live_one() {
    let store = Store::open(data_dir("rebuilt")).unwrap();
    let (dir, live) = record(&store, &rows(), Some(EndReason::StoppedEarly));
    let session = read_session_json(&dir).unwrap();
    let written = file(&dir);

    // The rows as the stream holds them give the same summary: the file
    // is a copy of what the stream says, and nothing else.
    let rebuilt = rebuild_summary(&dir, &session).unwrap();
    assert_eq!(rebuilt, live);
    assert_eq!(rebuilt.steps, live.steps);

    // Missing, as for a session recorded before the file existed: made
    // from the stream, and written for the next reader, byte for byte.
    fs::remove_file(dir.join(SUMMARY_FILE)).unwrap();
    assert_eq!(summary_of(&dir, &session).unwrap(), live);
    assert_eq!(file(&dir), written);
}

#[test]
fn a_summary_that_cannot_be_trusted_is_made_again() {
    let store = Store::open(data_dir("stale")).unwrap();
    let all = rows();
    let (dir, live) = record(&store, &all, Some(EndReason::Completed));
    let session = read_session_json(&dir).unwrap();
    let written = file(&dir);
    let path = dir.join(SUMMARY_FILE);
    let put = |summary: &SessionSummary| {
        fs::write(&path, serde_json::to_vec(summary).unwrap()).unwrap();
    };

    // From a build with another version of the summary. That of a later
    // one is not used either, and stays.
    let mut json: serde_json::Value = serde_json::from_slice(&written).unwrap();
    json["work_j"] = 1.into();
    for (version, stays) in [(SUMMARY_VERSION + 1, true), (SUMMARY_VERSION - 1, false)] {
        json["version"] = version.into();
        let other = serde_json::to_vec(&json).unwrap();
        fs::write(&path, &other).unwrap();
        assert_eq!(summary_of(&dir, &session).unwrap(), live);
        assert_eq!(file(&dir), if stays { other } else { written.clone() });
    }

    // Of another shape altogether, or not JSON.
    for bytes in [
        &b"{\"version\": 0, \"watts\": [1, 2, 3]}"[..],
        b"not json",
        b"",
    ] {
        fs::write(&path, bytes).unwrap();
        assert_eq!(summary_of(&dir, &session).unwrap(), live);
        assert_eq!(file(&dir), written);
    }

    // Of other rows than the session has: one row more, as when a crash
    // cut the last line of the stream after the summary was written.
    let mut longer = live.clone();
    longer.push(&Sample {
        t_s: 120,
        power_w: Some(999),
        ..Sample::default()
    });
    put(&longer);
    assert_eq!(summary_of(&dir, &session).unwrap(), live);
    assert_eq!(file(&dir), written);

    // For another FTP than the session was ridden at: its load is wrong.
    put(&SessionSummary::from_rows(Some(FTP_W + 10), &all));
    assert_eq!(summary_of(&dir, &session).unwrap(), live);
    // Several sessions in one: not the summary of a session.
    let mut two = live.clone();
    two.merge(&live);
    put(&two);
    assert_eq!(summary_of(&dir, &session).unwrap(), live);
    assert_eq!(file(&dir), written);
}

#[test]
fn a_session_that_is_not_over_gets_its_summary_when_it_is_closed() {
    let store = Store::open(data_dir("open")).unwrap();
    let all = rows();
    let (dir, live) = record(&store, &all, None);
    let session = read_session_json(&dir).unwrap();
    assert!(!session.is_finished());
    // Asked for, it is made from the rows so far, and not kept: more rows
    // may come.
    assert_eq!(summary_of(&dir, &session).unwrap(), live);
    assert!(!dir.join(SUMMARY_FILE).exists());

    // Recovery closes it and writes its summary, from the rows it read:
    // the one the recorder would have written, to the last byte.
    let recovery = store.recover().unwrap();
    assert_eq!(recovery.closed.len(), 1);
    let mut json = serde_json::to_vec(&live).unwrap();
    json.push(b'\n');
    assert_eq!(file(&dir), json);
    let session = read_session_json(&dir).unwrap();
    assert_eq!(session.end_reason, Some(EndReason::AppClosed));
    // So it is read, not made: the stream is not needed.
    let stream = dir.join(STREAM_FILE);
    let away = dir.join("stream.away");
    fs::rename(&stream, &away).unwrap();
    assert_eq!(summary_of(&dir, &session).unwrap(), live);
    assert_eq!(read_summary(&dir).unwrap(), live);

    // Without a summary and without a stream there is nothing to make it
    // from.
    fs::remove_file(dir.join(SUMMARY_FILE)).unwrap();
    assert!(summary_of(&dir, &session).is_err());
    fs::rename(&away, &stream).unwrap();
    assert_eq!(summary_of(&dir, &session).unwrap(), live);
}

#[test]
fn a_damaged_session_is_summed_over_the_rows_that_read() {
    let store = Store::open(data_dir("damaged")).unwrap();
    let all = rows();
    let (dir, _) = record(&store, &all, None);
    // The row of second 50 went wrong on its way to the disk: line 52,
    // after the header and seconds 0 to 49.
    let stream = dir.join(STREAM_FILE);
    let mut lines: Vec<Vec<u8>> = fs::read(&stream)
        .unwrap()
        .split(|&b| b == b'\n')
        .map(<[u8]>::to_vec)
        .collect();
    lines[51] = b"50,0,200,\xff\xfe".to_vec();
    fs::write(&stream, lines.join(&b'\n')).unwrap();

    let recovery = store.recover().unwrap();
    let [closed] = recovery.closed.as_slice() else {
        panic!("{recovery:?}");
    };
    assert_eq!(closed.lines_unreadable, 1);
    let session = read_session_json(&dir).unwrap();
    assert_eq!(
        session.quality_flags,
        Some(vec![UNREADABLE_ROWS.to_owned()])
    );
    assert_eq!(session.elapsed_s, Some(119));

    // The summary recovery wrote is that of the 119 rows that read, with
    // the load of the ride's FTP.
    let mut readable = all;
    readable.remove(50);
    let expected = SessionSummary::from_rows(Some(FTP_W), &readable);
    let written: SessionSummary = serde_json::from_slice(&file(&dir)).unwrap();
    assert_eq!(written, expected);
    assert!(expected.load.is_some());
    assert_eq!(summary_of(&dir, &session).unwrap(), expected);
    // Made again from the damaged stream, it leaves the same line out.
    fs::remove_file(dir.join(SUMMARY_FILE)).unwrap();
    assert_eq!(rebuild_summary(&dir, &session).unwrap(), expected);
    assert_eq!(summary_of(&dir, &session).unwrap(), expected);
    assert_eq!(read_summary(&dir).unwrap(), expected);
}

/// A ride of the time before the settled values, as version 1 left it: the
/// first reader makes its summary again from the rows. What was in it is
/// the same, the new values are there, and from then on it is read.
#[test]
fn a_summary_of_version_1_is_made_again_from_its_rows() {
    let old = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../cli/tests/fixtures/recovery-spin-30-session");
    let dir = data_dir("version-1");
    fs::create_dir_all(&dir).unwrap();
    for file in fs::read_dir(&old).unwrap() {
        let file = file.unwrap();
        fs::copy(file.path(), dir.join(file.file_name())).unwrap();
    }
    let json = |bytes: &[u8]| serde_json::from_slice::<serde_json::Value>(bytes).unwrap();
    let before = json(&file(&dir));
    assert_eq!(before["version"], 1);

    let session = read_session_json(&dir).unwrap();
    let summary = summary_of(&dir, &session).unwrap();
    assert_eq!(summary, rebuild_summary(&dir, &session).unwrap());
    let written = file(&dir);
    let mut after = json(&written);
    assert_eq!(after["version"], SUMMARY_VERSION);
    after["version"] = 1.into();
    for (step, own) in after["steps"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .zip(&summary.steps)
    {
        let step = step.as_object_mut().unwrap();
        for name in ["settled_target_w", "settled_power_w"] {
            let stat = step.remove(name).unwrap();
            assert_eq!(stat["count"], own.riding_s - 5, "{name}");
        }
    }
    assert_eq!(after, before);

    assert_eq!(summary_of(&dir, &session).unwrap(), summary);
    assert_eq!(file(&dir), written);
}
