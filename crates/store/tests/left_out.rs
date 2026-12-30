//! A line that cannot be read costs that line and not the ride.

use std::fs;
use std::path::{Path, PathBuf};

use takeapull_core::session::{
    EndReason, Event, PauseCause, Sample, Session, SessionSink, SessionSummary, Setup, Source,
};
use takeapull_core::workout::{Origin, Scaling, Workout};
use takeapull_store::{
    EVENTS_FILE, STREAM_FILE, SUMMARY_FILE, Store, new_session_id, read_session,
    read_session_counted, read_session_json, summary_counted, summary_of,
};

fn data_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("left-out-{name}"));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn row(t_s: u32) -> Sample {
    Sample {
        t_s,
        step_index: Some(0),
        power_w: Some(150 + t_s as i32),
        ..Sample::default()
    }
}

/// A finished ride of ten seconds with a pause, and no `summary.json`.
fn ride(store: &Store) -> PathBuf {
    let mut sink = store.session_sink();
    let mut session = Session::starting(
        new_session_id(),
        &Workout::new(Origin::UserCreated),
        Scaling::new(200),
        Source::Simulator,
        Setup::default(),
    );
    sink.start(&session).unwrap();
    for t_s in 0..10 {
        sink.sample(&row(t_s)).unwrap();
    }
    sink.event(&Event::pause(4, PauseCause::Manual)).unwrap();
    sink.event(&Event::stop(9, EndReason::StoppedEarly))
        .unwrap();
    session.end_reason = Some(EndReason::StoppedEarly);
    session.elapsed_s = Some(10);
    sink.finish(&session).unwrap();
    sink.dir().unwrap().to_path_buf()
}

#[test]
fn a_bad_line_costs_that_line() {
    let store = Store::open(data_dir("lines")).unwrap();
    let dir = ride(&store);
    let session = read_session_json(&dir).unwrap();
    let (whole, left_out) = read_session_counted(&dir).unwrap();
    assert_eq!((whole.samples.len(), left_out), (10, 0));

    // As a full disk used to leave it: half of second 3 with second 4 on
    // the same line.
    let stream = fs::read_to_string(dir.join(STREAM_FILE)).unwrap();
    let mut lines: Vec<&str> = stream.lines().collect();
    let glued = format!("{}{}", &lines[4][..5], lines[5]);
    lines.splice(4..6, [glued.as_str()]);
    fs::write(dir.join(STREAM_FILE), lines.join("\n") + "\n").unwrap();
    let events = fs::read_to_string(dir.join(EVENTS_FILE)).unwrap();
    fs::write(dir.join(EVENTS_FILE), format!("{{\"t_s\":1,{events}")).unwrap();

    let (files, left_out) = read_session_counted(&dir).unwrap();
    let rows: Vec<Sample> = [0, 1, 2, 5, 6, 7, 8, 9].map(row).to_vec();
    assert_eq!(files.samples, rows);
    assert_eq!(files.events, [Event::stop(9, EndReason::StoppedEarly)]);
    assert_eq!(left_out, 2);
    assert_eq!(read_session(&dir).unwrap(), files);

    // The summary is that of the rows that read, however often it is asked
    // for, and says each time that a line is missing.
    for _ in 0..2 {
        let (summary, left_out) = summary_counted(&dir, &session).unwrap();
        assert_eq!(summary, SessionSummary::from_rows(Some(200), &rows));
        assert_eq!(left_out, 1);
        assert_eq!(summary_of(&dir, &session).unwrap(), summary);
    }
}

#[test]
fn a_stream_without_a_row_that_reads_is_an_error() {
    let store = Store::open(data_dir("nothing")).unwrap();
    let dir = ride(&store);
    let session = read_session_json(&dir).unwrap();
    let _ = fs::remove_file(dir.join(SUMMARY_FILE));
    let stream = fs::read_to_string(dir.join(STREAM_FILE)).unwrap();
    fs::write(dir.join(STREAM_FILE), stream.replacen("t_s", "seconds", 1)).unwrap();
    let error = read_session(&dir).unwrap_err().to_string();
    assert!(error.contains("stream.csv, line 2"), "{error}");
    assert!(summary_of(&dir, &session).is_err());

    // The events alone are not the ride.
    fs::write(dir.join(STREAM_FILE), stream).unwrap();
    fs::write(dir.join(EVENTS_FILE), "{\n[\n").unwrap();
    let (files, left_out) = read_session_counted(&dir).unwrap();
    assert_eq!((files.samples.len(), left_out), (10, 2));
}
