//! Session files written, read back and recovered after a crash.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chrono::NaiveDate;
use takeapull_core::session::{
    EndReason, Event, EventType, PauseCause, RrRow, Sample, Sensor, Session, SessionSink,
    SessionTotals, Setup, Source, StartTime, StepRecord,
};
use takeapull_core::workout::{Origin, Scaling, Step, StepRole, TargetKind, Workout};
use takeapull_store::{
    EVENTS_FILE, FileSink, KEPT_FROM_S, LOCK_FILE, RR_FILE, SESSION_FILE, STREAM_FILE,
    SYNC_EVERY_ROWS, Store, UNREADABLE_ROWS, new_session_id, open_library_workouts, read_rr,
    write_rr,
};

/// A fresh, empty data directory for one test.
fn data_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("store-{name}"));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn session(id: &str) -> Session {
    let mut workout = Workout::new(Origin::UserCreated);
    workout
        .push(Step::steady(StepRole::Work, 5, TargetKind::Watts, 200.0))
        .push(Step::steady(StepRole::Work, 5, TargetKind::Watts, 100.0));
    let mut session = Session::starting(
        id,
        &workout,
        Scaling::new(250),
        Source::Simulator,
        Setup::default(),
    );
    session.set_start_time(&StartTime {
        started_at: "2026-12-10T17:00:00Z".into(),
        date: "2026-12-10".into(),
        weekday: 4,
        local_hour: 18,
    });
    session
}

fn sample(t_s: u32, paused: bool) -> Sample {
    Sample {
        t_s,
        step_index: Some(t_s / 5),
        target_power_w: Some(if t_s < 5 { 200 } else { 100 }),
        power_w: (!paused).then_some(198 + t_s as i32),
        hr_bpm: Some(130),
        cadence_rpm: Some(if paused { 0.0 } else { 88.5 }),
        speed_kph: None,
        paused,
        erg_on: true,
        power_readings: Some(4),
    }
}

/// Six seconds with a pause and a heart-rate drop in them.
fn record(sink: &mut impl SessionSink, session: &Session) -> (Vec<Sample>, Vec<Event>) {
    sink.start(session).unwrap();
    let samples: Vec<Sample> = (0..6).map(|t| sample(t, t == 2 || t == 3)).collect();
    let events = vec![
        Event::pause(1, PauseCause::Manual),
        Event::sensor_drop(2, Sensor::HeartRate),
        Event::resume(3, PauseCause::Manual, 2),
    ];
    for t in 0..6 {
        for e in events.iter().filter(|e| e.t_s == t) {
            sink.event(e).unwrap();
        }
        sink.sample(&samples[t as usize]).unwrap();
    }
    (samples, events)
}

fn read_stream(dir: &Path) -> Vec<Sample> {
    let text = fs::read_to_string(dir.join(STREAM_FILE)).unwrap();
    assert!(text.ends_with('\n'));
    let mut lines = text.lines();
    let header = lines.next().unwrap();
    assert_eq!(header, Sample::csv_header());
    lines
        .map(|l| Sample::from_csv(header, l).unwrap())
        .collect()
}

fn read_events(dir: &Path) -> Vec<Event> {
    fs::read_to_string(dir.join(EVENTS_FILE))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn read_session(dir: &Path) -> Session {
    serde_json::from_slice(&fs::read(dir.join(SESSION_FILE)).unwrap()).unwrap()
}

#[test]
fn the_workout_ridden_last_is_known() {
    let store = Store::open(data_dir("last-workout")).unwrap();
    assert_eq!(store.last_workout().unwrap(), None);
    let library = open_library_workouts();
    // the last one is a workout that is nowhere in the library
    let known = [&library[3].workout, &library[70].workout];
    let ridden = known.into_iter().map(Some).chain([None]).enumerate();
    for (day, workout) in ridden {
        let mut own = session(&new_session_id());
        own.workout_id = workout.map_or(own.workout_id, |own| Some(own.id()));
        own.started_at = Some(format!("2026-12-1{day}T17:00:00Z"));
        own.date = Some(format!("2026-12-1{day}"));
        own.elapsed_s = Some(KEPT_FROM_S);
        own.end_reason = Some(EndReason::StoppedEarly);
        store.add_session(&own, &[], &[]).unwrap();
        // tried a day later, and no ride
        own.started_at = Some(format!("2026-12-2{day}T17:00:00Z"));
        own.pause_total_s = Some(1);
        store.add_session(&own, &[], &[]).unwrap();
    }
    assert_eq!(store.session_dirs().unwrap().len(), 6);
    let day = NaiveDate::from_ymd_opt(2026, 12, 11);
    let last = store.last_workout().unwrap();
    assert_eq!(last, Some((known[1].clone(), day)));
}

#[test]
fn a_session_is_three_files() {
    let store = Store::open(data_dir("three-files")).unwrap();
    let id = new_session_id();
    let mut sink = store.session_sink();
    assert_eq!(sink.dir(), None);
    let mut session = session(&id);
    let (samples, mut events) = record(&mut sink, &session);
    let dir = sink.dir().unwrap().to_path_buf();
    assert_eq!(dir.parent().unwrap(), store.sessions_dir());
    let name = dir.file_name().unwrap().to_str().unwrap();
    assert_eq!(name, format!("20261210T170000Z-{}", &id[..8]));

    // While it records: the start written, rows and events on disk.
    assert_eq!(read_session(&dir), session);
    assert_eq!(read_stream(&dir), samples);
    assert_eq!(read_events(&dir), events);
    assert!(dir.join(LOCK_FILE).exists());

    let stop = Event::stop(5, EndReason::StoppedEarly);
    sink.event(&stop).unwrap();
    events.push(stop);
    let mut totals = SessionTotals::new();
    samples.iter().for_each(|s| totals.push_sample(s));
    events.iter().for_each(|e| totals.push_event(e));
    totals.finish(&mut session, EndReason::StoppedEarly, false);
    sink.finish(&session).unwrap();

    assert_eq!(read_session(&dir), session);
    assert_eq!(read_events(&dir), events);
    assert!(!dir.join(LOCK_FILE).exists());
    let mut files: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort();
    assert_eq!(files, [EVENTS_FILE, SESSION_FILE, STREAM_FILE]);
    // Nothing to recover in a finished session.
    assert!(store.recover().unwrap().closed.is_empty());
    assert_eq!(store.session_dirs().unwrap(), [dir]);
}

#[test]
fn the_stream_is_the_dataset_columns() {
    let store = Store::open(data_dir("columns")).unwrap();
    let mut sink = store.session_sink();
    record(&mut sink, &session("columns"));
    let text = fs::read_to_string(sink.dir().unwrap().join(STREAM_FILE)).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines[0],
        "t_s,step_index,target_power_w,power_w,hr_bpm,cadence_rpm,speed_kph,paused,erg_on,power_readings"
    );
    assert_eq!(lines[1], "0,0,200,198,130,88.5,,0,1,4");
    assert_eq!(lines[3], "2,0,200,,130,0,,1,1,4");
}

#[test]
fn a_crashed_session_is_closed_on_the_next_start() {
    let store = Store::open(data_dir("crash")).unwrap();
    let mut sink = store.session_sink();
    let started = session("crashed");
    let (samples, events) = record(&mut sink, &started);
    let dir = sink.dir().unwrap().to_path_buf();

    // Still recording: recovery leaves it alone.
    let recovery = store.recover().unwrap();
    assert!(recovery.closed.is_empty() && recovery.failed.is_empty());

    // The app dies in the middle of writing a row and an event.
    drop(sink);
    let append = |file: &str, text: &str| {
        let mut f = OpenOptions::new()
            .append(true)
            .open(dir.join(file))
            .unwrap();
        f.write_all(text.as_bytes()).unwrap();
    };
    append(STREAM_FILE, "6,1,100,2");
    append(EVENTS_FILE, "{\"t_s\":6,\"type\":\"intens");

    let recovery = store.recover().unwrap();
    assert!(recovery.failed.is_empty());
    let [closed] = recovery.closed.as_slice() else {
        panic!("{:?}", recovery.closed);
    };
    assert_eq!(closed.dir, dir);
    assert_eq!(closed.lines_dropped, 2);
    assert_eq!(closed.lines_unreadable, 0);
    let session = &closed.session;
    assert_eq!(session.quality_flags, None);
    assert_eq!(session.end_reason, Some(EndReason::AppClosed));
    assert_eq!(session.completed, Some(false));
    assert_eq!(session.elapsed_s, Some(6));
    assert_eq!(session.pedaling_s, Some(4));
    assert_eq!(session.pause_count, Some(1));
    assert_eq!(session.pause_total_s, Some(2));
    assert_eq!(session.sensor_drop_count, Some(1));
    // Still dropped at the crash: counted to the last row.
    assert_eq!(session.sensor_drop_total_s, Some(4));
    // Steps 0 and 1 played 3 and 1 seconds, of 5 each, at 200 and 100 W.
    let fraction = session.completion_fraction.unwrap();
    assert!((fraction - (3.0 * 200.0 + 100.0) / 1500.0).abs() < 1e-9);
    assert_eq!(read_session(&dir), *session);
    // The cut lines are gone, the rest kept, and the end recorded.
    assert_eq!(read_stream(&dir), samples);
    let mut expected = events;
    expected.push(Event::stop(5, EndReason::AppClosed));
    assert_eq!(read_events(&dir), expected);
    assert!(!dir.join(LOCK_FILE).exists());

    // Closed once.
    assert!(store.recover().unwrap().closed.is_empty());
}

/// The stream as it was before the power readings of a second were counted.
fn without_readings(dir: &Path) {
    let path = dir.join(STREAM_FILE);
    let text = fs::read_to_string(&path).unwrap();
    let shorter = |line: &str| line.rsplit_once(',').unwrap().0.to_owned() + "\n";
    let text: String = text.lines().map(shorter).collect();
    assert!(text.starts_with("t_s,") && text.lines().next().unwrap().ends_with(",erg_on"));
    fs::write(path, text).unwrap();
}

#[test]
fn a_ride_from_before_the_readings_were_counted_is_read_and_closed_as_ever() {
    let store = Store::open(data_dir("uncounted")).unwrap();
    // The same ride in both shapes, both cut off by a crash.
    let ends = [false, true].map(|is_old| {
        let mut sink = store.session_sink();
        record(&mut sink, &session(if is_old { "old" } else { "new" }));
        let dir = sink.dir().unwrap().to_path_buf();
        drop(sink);
        if is_old {
            without_readings(&dir);
        }
        let closed = store.recover_session(&dir).unwrap().unwrap();
        assert_eq!((closed.lines_dropped, closed.lines_unreadable), (0, 0));
        let mut files = takeapull_store::read_session(&dir).unwrap();
        let counted = files.samples.iter().map(|own| own.power_readings);
        assert!(counted.eq([(!is_old).then_some(4); 6]));
        // Only these tell the two apart.
        files.dir = PathBuf::new();
        files.session.session_id.clear();
        files
            .samples
            .iter_mut()
            .for_each(|own| own.power_readings = None);
        let kept = takeapull_store::read_summary(&dir).unwrap();
        fs::remove_file(dir.join("summary.json")).unwrap();
        assert_eq!(takeapull_store::read_summary(&dir).unwrap(), kept);
        (files, kept)
    });
    assert_eq!(ends[0], ends[1]);
}

#[test]
fn a_crash_after_a_sleep_does_not_hide_the_sleep() {
    let store = Store::open(data_dir("slept")).unwrap();
    let mut sink = store.session_sink();
    record(&mut sink, &session("slept"));
    sink.event(&Event::clock_gap(5, 600, 0)).unwrap();
    drop(sink);
    let closed = &store.recover().unwrap().closed[0].session;
    let flags = closed.quality_flags.as_deref();
    assert_eq!(flags, Some(&["clock_gaps".to_owned()][..]));
}

#[test]
fn a_stop_already_written_keeps_its_reason() {
    let store = Store::open(data_dir("stopped")).unwrap();
    let mut sink = store.session_sink();
    let mut workout_done = session("stopped");
    workout_done.workout.as_mut().unwrap().steps.truncate(1);
    record(&mut sink, &workout_done);
    sink.event(&Event::stop(5, EndReason::Completed)).unwrap();
    let dir = sink.dir().unwrap().to_path_buf();
    drop(sink);

    let recovery = store.recover().unwrap();
    let session = &recovery.closed[0].session;
    assert_eq!(session.end_reason, Some(EndReason::Completed));
    assert_eq!(session.completed, Some(true));
    let stops = read_events(&dir)
        .into_iter()
        .filter(|e| e.kind == EventType::Stop)
        .count();
    assert_eq!(stops, 1);
}

/// Everything in a directory, to see that nothing was touched.
fn contents(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let entries = fs::read_dir(dir).unwrap().map(|own| own.unwrap().path());
    let mut files: Vec<_> = entries.map(|p| (p.clone(), fs::read(p).unwrap())).collect();
    files.sort();
    files
}

#[test]
fn of_two_directories_of_one_session_the_longer_counts() {
    // How many rows the first and the second have, and which of them counts.
    for (n, (rows, second_counts)) in [([4, 6], true), ([6, 2], false), ([6, 6], true)]
        .into_iter()
        .enumerate()
    {
        let store = Store::open(data_dir(&format!("twins-{n}"))).unwrap();
        // One that has begun in the same second is another session.
        let mut other = store.session_sink();
        record(&mut other, &session("other"));
        drop(other);
        let twin = session("1b4e28ba-2fa1-11d2-883f-0016d3cca427");
        let dirs = rows.map(|rows| {
            let mut sink = store.session_sink();
            sink.start(&twin).unwrap();
            (0..rows).for_each(|t_s| sink.sample(&sample(t_s, false)).unwrap());
            sink.dir().unwrap().to_path_buf()
        });
        assert!(dirs[1].to_str().unwrap().ends_with("-2"));
        let [longer, shorter] = match second_counts {
            true => [&dirs[1], &dirs[0]],
            false => [&dirs[0], &dirs[1]],
        };
        let before = contents(shorter);
        let recovery = store.recover().unwrap();
        assert!(recovery.failed.is_empty(), "{:?}", recovery.failed);
        let closed: Vec<_> = recovery.closed.iter().map(|own| &own.dir).collect();
        assert!(closed.len() == 2 && closed.contains(&longer), "{closed:?}");
        // It is only not shown: not closed, not removed, and not found later.
        assert_eq!(contents(shorter), before);
        for _ in 0..2 {
            let shown = store.session_dirs().unwrap();
            assert!(shown.len() == 2 && shown.contains(longer), "{shown:?}");
            assert!(store.recover().unwrap().closed.is_empty());
        }
    }
}

#[test]
fn a_directory_that_cannot_be_read_hides_no_other() {
    let store = Store::open(data_dir("twins-unread")).unwrap();
    let dirs = [6, 4].map(|rows| {
        let mut sink = store.session_sink();
        sink.start(&session("same")).unwrap();
        (0..rows).for_each(|t_s| sink.sample(&sample(t_s, false)).unwrap());
        sink.dir().unwrap().to_path_buf()
    });
    assert_eq!(store.session_dirs().unwrap(), dirs[..1]);
    fs::write(dirs[0].join(SESSION_FILE), "{").unwrap();
    assert_eq!(store.session_dirs().unwrap(), dirs);
}

#[test]
fn a_crash_before_the_first_row_still_closes() {
    let store = Store::open(data_dir("no-rows")).unwrap();
    let mut sink = store.session_sink();
    sink.start(&session("no-rows")).unwrap();
    let dir = sink.dir().unwrap().to_path_buf();
    drop(sink);
    // Even the header was cut short.
    fs::write(dir.join(STREAM_FILE), "t_s,step_in").unwrap();

    let recovery = store.recover().unwrap();
    let session = &recovery.closed[0].session;
    assert_eq!(session.elapsed_s, Some(0));
    assert_eq!(session.end_reason, Some(EndReason::AppClosed));
    assert!(read_stream(&dir).is_empty());
}

#[test]
fn broken_directories_are_reported_and_the_rest_closed() {
    let store = Store::open(data_dir("broken")).unwrap();
    let sessions = store.sessions_dir();
    // Cut off before session.json was written: nothing to close.
    fs::create_dir(sessions.join("a-empty")).unwrap();
    fs::write(sessions.join("a-empty").join(LOCK_FILE), "").unwrap();
    // Unfinished, with a session.json that is not one.
    fs::create_dir(sessions.join("b-garbage")).unwrap();
    fs::write(sessions.join("b-garbage").join(LOCK_FILE), "").unwrap();
    fs::write(sessions.join("b-garbage").join(SESSION_FILE), "{").unwrap();
    let mut sink = store.session_sink();
    record(&mut sink, &session("crashed"));
    drop(sink);

    let recovery = store.recover().unwrap();
    assert_eq!(recovery.closed.len(), 1);
    assert_eq!(recovery.failed.len(), 1);
    assert_eq!(recovery.failed[0].0, sessions.join("b-garbage"));
}

/// Replaces line `n` of a file, counted from 0, and leaves the others as
/// they are.
fn replace_line(path: &Path, n: usize, line: &[u8]) {
    let old = fs::read(path).unwrap();
    let mut lines: Vec<&[u8]> = old.split(|&b| b == b'\n').collect();
    lines[n] = line;
    fs::write(path, lines.join(&b'\n')).unwrap();
}

#[test]
fn a_line_that_cannot_be_read_costs_only_itself() {
    let store = Store::open(data_dir("bad-line")).unwrap();
    let mut sink = store.session_sink();
    let (samples, events) = record(&mut sink, &session("badline"));
    let dir = sink.dir().unwrap().to_path_buf();
    drop(sink);
    let stream_path = dir.join(STREAM_FILE);
    let events_path = dir.join(EVENTS_FILE);

    // The row of second 2 and the second event went wrong, and the app
    // wrote on: three more rows and an event, then half a row at the crash.
    replace_line(&stream_path, 3, b"2,0,200,\xff\xfe");
    replace_line(&events_path, 1, b"{\"t_s\":2,\"type\":\"sensor_dr");
    let damaged_stream = fs::read(&stream_path).unwrap();
    let damaged_events = fs::read(&events_path).unwrap();
    OpenOptions::new()
        .append(true)
        .open(&stream_path)
        .unwrap()
        .write_all(b"6,1,100,2")
        .unwrap();

    let recovery = store.recover().unwrap();
    assert!(recovery.failed.is_empty());
    let [closed] = recovery.closed.as_slice() else {
        panic!("{:?}", recovery.closed);
    };
    // Only the half row is cut off. The two bad lines are where they were,
    // with every line after them.
    assert_eq!(closed.lines_dropped, 1);
    assert_eq!(closed.lines_unreadable, 2);
    assert_eq!(fs::read(&stream_path).unwrap(), damaged_stream);
    let stop = Event::stop(5, EndReason::AppClosed);
    let mut expected_events = damaged_events;
    expected_events.extend_from_slice(&serde_json::to_vec(&stop).unwrap());
    expected_events.push(b'\n');
    assert_eq!(fs::read(&events_path).unwrap(), expected_events);

    // The session is closed from the five rows and the two events that
    // read, and says that some did not.
    let session = &closed.session;
    assert_eq!(
        session.quality_flags,
        Some(vec![UNREADABLE_ROWS.to_owned()])
    );
    assert_eq!(session.end_reason, Some(EndReason::AppClosed));
    assert_eq!(session.elapsed_s, Some(5));
    assert_eq!(session.pedaling_s, Some(4));
    assert_eq!(session.pause_count, Some(1));
    assert_eq!(session.pause_total_s, Some(1));
    assert_eq!(session.sensor_drop_count, Some(0));
    assert_eq!(read_session(&dir), *session);

    // It reads back without the bad lines.
    let files = takeapull_store::read_session(&dir).unwrap();
    let mut readable = samples;
    readable.remove(2);
    assert_eq!(files.samples, readable);
    assert_eq!(files.events, [events[0].clone(), events[2].clone(), stop]);
    assert!(store.recover().unwrap().closed.is_empty());
}

/// What a power cut leaves of a session being recorded: of the stream and
/// the events, what was synced and nothing that was only written.
fn cut_the_power(sink: FileSink) -> PathBuf {
    let dir = sink.dir().unwrap().to_path_buf();
    let synced = sink.synced().unwrap();
    drop(sink);
    for (file, len) in [
        (STREAM_FILE, synced.stream_len),
        (EVENTS_FILE, synced.events_len),
    ] {
        let file = OpenOptions::new().write(true).open(dir.join(file)).unwrap();
        assert!(len <= file.metadata().unwrap().len());
        file.set_len(len).unwrap();
    }
    dir
}

fn len(dir: &Path, file: &str) -> u64 {
    fs::metadata(dir.join(file)).unwrap().len()
}

#[test]
fn the_files_are_synced_every_30_rows_at_a_pause_and_at_the_end() {
    let store = Store::open(data_dir("synced")).unwrap();
    let mut sink = store.session_sink();
    assert_eq!(sink.synced(), None);
    let mut session = session("synced");
    sink.start(&session).unwrap();
    let dir = sink.dir().unwrap().to_path_buf();
    let synced = |sink: &FileSink| {
        let synced = sink.synced().unwrap();
        (synced.stream_len, synced.events_len)
    };
    let written = || (len(&dir, STREAM_FILE), len(&dir, EVENTS_FILE));

    // From the start, the header.
    let header = Sample::csv_header().len() as u64 + 1;
    assert_eq!(synced(&sink), (header, 0));

    // Rows and events are written at once and synced later: at the 30th
    // row, the stream and the events together.
    sink.event(&Event::sensor_drop(0, Sensor::HeartRate))
        .unwrap();
    for t in 0..SYNC_EVERY_ROWS - 1 {
        sink.sample(&sample(t, false)).unwrap();
    }
    assert_eq!(synced(&sink), (header, 0));
    assert!(written().0 > header && written().1 > 0);
    sink.sample(&sample(SYNC_EVERY_ROWS - 1, false)).unwrap();
    assert_eq!(synced(&sink), written());

    // A pause syncs at once; what follows waits again.
    let at_30 = written();
    for t in 30..35 {
        sink.sample(&sample(t, false)).unwrap();
    }
    assert_eq!(synced(&sink), at_30);
    sink.event(&Event::pause(35, PauseCause::Manual)).unwrap();
    assert_eq!(synced(&sink), written());
    let at_pause = written();
    sink.sample(&sample(35, true)).unwrap();
    sink.event(&Event::resume(36, PauseCause::Manual, 1))
        .unwrap();
    sink.event(&Event::stop(35, EndReason::StoppedEarly))
        .unwrap();
    assert_eq!(synced(&sink), at_pause);
    assert!(written().0 > at_pause.0 && written().1 > at_pause.1);

    // And the end.
    session.end_reason = Some(EndReason::StoppedEarly);
    sink.finish(&session).unwrap();
    assert_eq!(synced(&sink), written());
}

#[test]
fn a_power_cut_loses_only_what_was_not_synced() {
    let store = Store::open(data_dir("power-cut")).unwrap();
    let mut sink = store.session_sink();
    sink.start(&session("powercut")).unwrap();
    // 75 seconds: a pause over seconds 40 and 41, and a change of intensity
    // in second 72.
    let events = [
        Event::pause(40, PauseCause::Manual),
        Event::resume(42, PauseCause::Manual, 2),
        Event::intensity_change(72, 100, 90),
    ];
    let samples: Vec<Sample> = (0..75).map(|t| sample(t, t == 40 || t == 41)).collect();
    for sample in &samples {
        for e in events.iter().filter(|e| e.t_s == sample.t_s) {
            sink.event(e).unwrap();
        }
        sink.sample(sample).unwrap();
    }
    let dir = cut_the_power(sink);

    let recovery = store.recover().unwrap();
    assert!(recovery.failed.is_empty());
    let [closed] = recovery.closed.as_slice() else {
        panic!("{:?}", recovery.closed);
    };
    // Synced at row 30, at the pause, and 30 rows after the pause: seconds
    // 0 to 69 are there and whole, the last five and the change of
    // intensity are not, and nothing is cut short or unreadable.
    assert_eq!(closed.lines_dropped, 0);
    assert_eq!(closed.lines_unreadable, 0);
    assert_eq!(read_stream(&dir), samples[..70]);
    assert_eq!(
        read_events(&dir),
        [
            events[0].clone(),
            events[1].clone(),
            Event::stop(69, EndReason::AppClosed)
        ]
    );
    let session = &closed.session;
    assert_eq!(session.end_reason, Some(EndReason::AppClosed));
    assert_eq!(session.elapsed_s, Some(70));
    assert_eq!(session.pause_count, Some(1));
    assert_eq!(session.pause_total_s, Some(2));
    assert_eq!(session.intensity_change_count, Some(0));
    assert_eq!(session.quality_flags, None);
    assert_eq!(read_session(&dir), *session);
}

#[test]
fn a_power_cut_in_the_first_seconds_leaves_a_session_that_closes() {
    let store = Store::open(data_dir("power-cut-early")).unwrap();
    let mut sink = store.session_sink();
    sink.start(&session("cutearly")).unwrap();
    for t in 0..10 {
        sink.sample(&sample(t, false)).unwrap();
    }
    let dir = cut_the_power(sink);

    let recovery = store.recover().unwrap();
    let session = &recovery.closed[0].session;
    assert_eq!(session.elapsed_s, Some(0));
    assert_eq!(session.end_reason, Some(EndReason::AppClosed));
    assert!(read_stream(&dir).is_empty());
    assert_eq!(read_events(&dir), [Event::stop(0, EndReason::AppClosed)]);
}

#[test]
fn recovery_opens_no_file_of_a_finished_session() {
    let store = Store::open(data_dir("thousand")).unwrap();
    let sessions = store.sessions_dir();
    // A thousand finished sessions: directories without a lock file. Their
    // session.json cannot be parsed, so reading even one of them would
    // show up as a failure.
    for n in 0..1000 {
        let dir = sessions.join(format!("20250101T000000Z-{n:08}"));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join(SESSION_FILE), "never read").unwrap();
    }
    // One crashed session among them, and one that is being recorded.
    let mut crashed = store.session_sink();
    record(&mut crashed, &session("crashed"));
    let crashed_dir = crashed.dir().unwrap().to_path_buf();
    drop(crashed);
    let mut live = store.session_sink();
    record(&mut live, &session("live"));

    let recovery = store.recover().unwrap();
    assert!(recovery.failed.is_empty(), "{:?}", recovery.failed);
    let [closed] = recovery.closed.as_slice() else {
        panic!("{:?}", recovery.closed);
    };
    assert_eq!(closed.dir, crashed_dir);
    assert_eq!(store.session_dirs().unwrap().len(), 1002);
}

#[test]
fn a_session_left_open_by_an_earlier_build_is_closed() {
    // What the first build of the store left after a crash: an unlocked
    // lock file, a session.json without an end, and the two files written
    // without a sync, the last row cut short.
    let store = Store::open(data_dir("earlier-build")).unwrap();
    let dir = store.sessions_dir().join("20261209T060000Z-earlier0");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join(LOCK_FILE), "").unwrap();
    let started = serde_json::to_vec_pretty(&session("earlier0")).unwrap();
    fs::write(dir.join(SESSION_FILE), started).unwrap();
    fs::write(
        dir.join(STREAM_FILE),
        "t_s,step_index,target_power_w,power_w,hr_bpm,cadence_rpm,speed_kph,paused,erg_on\n\
         0,0,200,198,130,88.5,,0,1\n\
         1,0,200,199,130,88.5,,0,1\n\
         2,0,20",
    )
    .unwrap();
    fs::write(
        dir.join(EVENTS_FILE),
        "{\"t_s\":1,\"type\":\"pause\",\"value_from\":null,\"value_to\":null,\"ref\":\"manual\"}\n",
    )
    .unwrap();

    let recovery = store.recover().unwrap();
    assert!(recovery.failed.is_empty());
    let [closed] = recovery.closed.as_slice() else {
        panic!("{:?}", recovery.closed);
    };
    assert_eq!(closed.dir, dir);
    assert_eq!(closed.lines_dropped, 1);
    assert_eq!(closed.session.end_reason, Some(EndReason::AppClosed));
    assert_eq!(closed.session.elapsed_s, Some(2));
    assert_eq!(closed.session.pause_count, Some(1));
    assert_eq!(read_session(&dir), closed.session);
    assert!(!dir.join(LOCK_FILE).exists());
}

#[test]
fn the_newest_session_is_closed_even_without_its_lock_file() {
    let store = Store::open(data_dir("lost-lock")).unwrap();
    let mut sink = store.session_sink();
    record(&mut sink, &session("lostlock"));
    let dir = sink.dir().unwrap().to_path_buf();
    drop(sink);
    // As after a copy that skips hidden files.
    fs::remove_file(dir.join(LOCK_FILE)).unwrap();

    let recovery = store.recover().unwrap();
    assert!(recovery.failed.is_empty());
    let [closed] = recovery.closed.as_slice() else {
        panic!("{:?}", recovery.closed);
    };
    assert_eq!(closed.session.end_reason, Some(EndReason::AppClosed));
    assert_eq!(closed.session.elapsed_s, Some(6));
    assert!(!dir.join(LOCK_FILE).exists());
}

#[test]
fn a_session_that_is_too_short_is_left_as_it_is() {
    let store = Store::open(data_dir("too-short")).unwrap();
    // Four of its six seconds are ridden. One has lost its lock file.
    let mut dirs = Vec::new();
    for id in ["short-1", "short-2"] {
        let mut sink = store.session_sink();
        record(&mut sink, &session(id));
        dirs.push(sink.dir().unwrap().to_path_buf());
    }
    fs::remove_file(dirs[1].join(LOCK_FILE)).unwrap();
    let mut half = OpenOptions::new()
        .append(true)
        .open(dirs[0].join(STREAM_FILE))
        .unwrap();
    half.write_all(b"6,1,100,2").unwrap();
    let files = || -> Vec<_> {
        let all = dirs.iter().flat_map(|own| fs::read_dir(own).unwrap());
        let mut all: Vec<_> = all
            .map(|own| own.unwrap().path())
            .map(|own| (fs::read(&own).unwrap(), own))
            .collect();
        all.sort();
        all
    };
    let before = files();
    let recovery = store.recover_from(5).unwrap();
    assert!(recovery.closed.is_empty() && recovery.failed.is_empty());
    assert_eq!(files(), before);
    // One of them alone, and then all that are long enough.
    let closed = store.recover_session(&dirs[0]).unwrap().unwrap();
    assert_eq!((&closed.dir, closed.lines_dropped), (&dirs[0], 1));
    assert_eq!(store.recover_session(&dirs[0]).unwrap(), None);
    let recovery = store.recover_from(4).unwrap();
    assert_eq!(recovery.closed.len(), 1);
    assert_eq!(recovery.closed[0].dir, dirs[1]);
}

#[test]
fn closing_keeps_what_only_a_later_version_knows() {
    let store = Store::open(data_dir("later")).unwrap();
    let mut sink = store.session_sink();
    record(&mut sink, &session("later"));
    let dir = sink.dir().unwrap().to_path_buf();
    drop(sink);
    let path = dir.join(SESSION_FILE);
    let json = |path: &Path| -> serde_json::Value {
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
    };
    let mut later = json(&path);
    later["wind"] = "from the left".into();
    later["setup"]["tyre"] = 28.into();
    fs::write(&path, serde_json::to_vec(&later).unwrap()).unwrap();
    assert_eq!(store.recover().unwrap().closed.len(), 1);
    let closed = json(&path);
    assert_eq!(closed["end_reason"], "app_closed");
    assert_eq!(closed["wind"], later["wind"]);
    assert_eq!(closed["setup"], later["setup"]);
}

#[test]
fn a_lock_left_on_a_finished_session_is_removed() {
    let store = Store::open(data_dir("stale-lock")).unwrap();
    let mut sink = store.session_sink();
    let mut session = session("stalelock");
    record(&mut sink, &session);
    session.end_reason = Some(EndReason::StoppedEarly);
    sink.finish(&session).unwrap();
    let dir = sink.dir().unwrap().to_path_buf();
    drop(sink);
    // The power went between the end and the removal of the lock.
    fs::write(dir.join(LOCK_FILE), "").unwrap();

    let recovery = store.recover().unwrap();
    assert!(recovery.closed.is_empty() && recovery.failed.is_empty());
    assert!(!dir.join(LOCK_FILE).exists());
    assert_eq!(read_session(&dir), session);
}

#[test]
fn sessions_started_in_the_same_second_get_their_own_directory() {
    let store = Store::open(data_dir("same-second")).unwrap();
    let mut a = store.session_sink();
    let mut b = store.session_sink();
    a.start(&session("samesame-1")).unwrap();
    b.start(&session("samesame-2")).unwrap();
    assert_ne!(a.dir(), b.dir());
    assert!(b.dir().unwrap().ends_with("20261210T170000Z-samesame-2"));
    // Rows before the start are refused.
    let mut c = store.session_sink();
    assert!(c.sample(&sample(0, false)).is_err());
}

#[test]
fn a_session_goes_on_in_another_file_with_all_that_was_before_it() {
    let store = Store::open(data_dir("catch-up")).unwrap();
    let mut first = store.session_sink();
    let session = session("feedbeef-1");
    let (samples, events) = record(&mut first, &session);
    let rr = [0, 1, 3].map(intervals);
    rr.iter().for_each(|own| first.rr(own).unwrap());
    let mut second = store.session_sink();
    // There is nothing to go on with before the session has started.
    assert!(second.catch_up(&samples, &events, &rr).is_err());
    second.start(&session).unwrap();
    second
        .catch_up(&samples[..4], &events[..2], &rr[..2])
        .unwrap();
    second.rr(&rr[2]).unwrap();
    let synced = second.synced().unwrap();
    let stream = fs::metadata(second.dir().unwrap().join(STREAM_FILE)).unwrap();
    assert_eq!(synced.stream_len, stream.len());
    second.event(&events[2]).unwrap();
    samples[4..]
        .iter()
        .for_each(|own| second.sample(own).unwrap());
    for file in [STREAM_FILE, EVENTS_FILE, RR_FILE, SESSION_FILE] {
        let [a, b] = [&first, &second].map(|own| fs::read(own.dir().unwrap().join(file)).unwrap());
        assert!(a == b, "{file}");
    }
}

/// What one message of a chest strap brings.
fn intervals(t_s: u32) -> RrRow {
    RrRow {
        t_s,
        rr_1024: vec![411, 400 + t_s as u16],
    }
}

/// A ride is written again. What its recorder left goes only when nothing in it
/// is missing in the other, and nobody writes into it any more.
#[test]
fn what_a_recorder_left_goes_only_when_all_of_it_is_elsewhere() {
    let store = Store::open(data_dir("part")).unwrap();
    let own = session("aaaabbbb-1");
    let mut sink = store.session_sink();
    let (samples, events) = record(&mut sink, &own);
    let rr = [0, 1, 3].map(intervals);
    rr.iter().for_each(|row| sink.rr(row).unwrap());
    let part = sink.dir().unwrap().to_owned();
    let again = |rows, known: &[Event]| store.add_session(&own, rows, known).unwrap();

    // Its recorder hangs and may still write.
    let whole = again(&samples, &events);
    store.remove_part(&part, &whole).unwrap();
    assert!(part.exists());
    drop(sink);
    // A row or an event more.
    let shorter = [again(&samples[1..], &events), again(&samples, &events[1..])];
    for whole in shorter {
        store.remove_part(&part, &whole).unwrap();
        assert!(part.exists());
        assert_eq!(read_rr(&whole).unwrap(), rr);
    }
    store.remove_part(&part, &whole).unwrap();
    assert!(!part.exists());
    assert_eq!(read_rr(&whole).unwrap(), rr);
    // More of them than were left there stay.
    let part = again(&samples, &events);
    write_rr(&part, &rr[..1]).unwrap();
    store.remove_part(&part, &whole).unwrap();
    assert!(!part.exists());
    assert_eq!(read_rr(&whole).unwrap(), rr);
}

#[test]
fn intervals_have_a_file_of_their_own_if_there_are_any() {
    let store = Store::open(data_dir("intervals")).unwrap();
    let mut sink = store.session_sink();
    record(&mut sink, &session("none"));
    let none = sink.dir().unwrap().to_owned();
    assert!(!none.join(RR_FILE).exists());
    assert_eq!(read_rr(&none).unwrap(), []);

    let mut sink = store.session_sink();
    record(&mut sink, &session("some"));
    let dir = sink.dir().unwrap().to_owned();
    let rows = [2, 3, 5].map(intervals);
    rows.iter().for_each(|own| sink.rr(own).unwrap());
    let path = dir.join(RR_FILE);
    let whole = "t_s,rr_1024\n2,411 402\n3,411 403\n5,411 405\n";
    assert_eq!(fs::read_to_string(&path).unwrap(), whole);
    // The app dies in the middle of a row.
    drop(sink);
    let mut file = OpenOptions::new().append(true).open(&path).unwrap();
    file.write_all(b"6,41").unwrap();
    assert_eq!(read_rr(&dir).unwrap(), rows);
    let closed = store.recover().unwrap().closed;
    let closed = closed.iter().find(|own| own.dir == dir).unwrap();
    assert_eq!((closed.lines_dropped, closed.lines_unreadable), (1, 0));
    assert_eq!(fs::read_to_string(&path).unwrap(), whole);

    // The same of a session that is written at once.
    write_rr(&none, &[]).unwrap();
    assert!(!none.join(RR_FILE).exists());
    write_rr(&none, &rows).unwrap();
    assert_eq!(fs::read_to_string(none.join(RR_FILE)).unwrap(), whole);
}

#[test]
fn a_session_that_is_removed_is_gone_and_no_other() {
    let store = Store::open(data_dir("remove")).unwrap();
    let mut dirs = Vec::new();
    for id in ["one", "two"] {
        let mut sink = store.session_sink();
        record(&mut sink, &session(id));
        dirs.push(sink.dir().unwrap().to_owned());
    }
    store.remove_session(&dirs[0]).unwrap();
    assert_eq!(store.session_dirs().unwrap(), dirs[1..]);
    // Only what is a session of the store.
    for other in [store.root(), &store.sessions_dir(), &dirs[1].join("x")] {
        assert!(store.remove_session(other).is_err());
    }
    assert!(dirs[1].join(SESSION_FILE).is_file());
}

#[test]
fn a_session_written_at_once_reads_back_and_takes_no_place_of_another() {
    let store = Store::open(data_dir("at-once")).unwrap();
    let mut sink = store.session_sink();
    let (samples, events) = record(&mut sink, &session("one"));
    let dir = sink.dir().unwrap().to_owned();
    let recorded = takeapull_store::read_session(&dir).unwrap();
    let again = store.add_session(&recorded.session, &samples, &events);
    let again = again.unwrap();
    assert_ne!(again, dir);
    let read = takeapull_store::read_session(&again).unwrap();
    assert_eq!(read.session, recorded.session);
    assert_eq!((read.samples, read.events), (samples, events));
}

#[test]
fn a_session_reads_back_whole() {
    let store = Store::open(data_dir("read-back")).unwrap();
    let mut sink = store.session_sink();
    let mut session = session(&new_session_id());
    let (samples, mut events) = record(&mut sink, &session);
    let dir = sink.dir().unwrap().to_path_buf();

    // While it records, with a row cut short at the end.
    OpenOptions::new()
        .append(true)
        .open(dir.join(STREAM_FILE))
        .unwrap()
        .write_all(b"6,1,10")
        .unwrap();
    let live = takeapull_store::read_session(&dir).unwrap();
    assert_eq!(live.samples, samples);
    assert_eq!(live.events, events);
    assert_eq!(live.session.end_reason, None);

    let stop = Event::stop(5, EndReason::StoppedEarly);
    sink.event(&stop).unwrap();
    events.push(stop);
    session.end_reason = Some(EndReason::StoppedEarly);
    sink.finish(&session).unwrap();
    let files = takeapull_store::read_session(&dir).unwrap();
    assert_eq!(files.dir, dir);
    assert_eq!(files.session, session);
    assert_eq!(files.events, events);
    // 2026-12-10T17:00:00Z.
    assert_eq!(
        files.start_time(),
        Some(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_796_922_000))
    );
    assert_eq!(
        takeapull_store::read_session_json(&dir).unwrap(),
        files.session
    );
}

fn report(what: &str, mut times: Vec<Duration>) {
    times.sort();
    let at = |q: f64| times[((times.len() - 1) as f64 * q) as usize];
    println!(
        "{what}: median {:?}, 99th percentile {:?}, worst {:?}, of {}",
        at(0.5),
        at(0.99),
        at(1.0),
        times.len()
    );
}

/// Not a test: prints what the recorder's syncs cost on this machine and
/// this disk. Run it with
/// `cargo test -p takeapull-store -- --ignored --nocapture what_a_sync_costs`.
#[test]
#[ignore = "a measurement: run it by name with --nocapture"]
fn what_a_sync_costs() {
    let store = Store::open(data_dir("sync-cost")).unwrap();
    let mut sink = store.session_sink();
    let mut session = session("synccost");
    let before = Instant::now();
    sink.start(&session).unwrap();
    println!("start: {:?}", before.elapsed());

    let (mut written, mut synced, mut pauses) = (Vec::new(), Vec::new(), Vec::new());
    for t in 0..500 * SYNC_EVERY_ROWS {
        let before = Instant::now();
        sink.sample(&sample(t, false)).unwrap();
        if (t + 1) % SYNC_EVERY_ROWS == 0 {
            synced.push(before.elapsed());
        } else {
            written.push(before.elapsed());
        }
    }
    for t in 0..200 {
        sink.sample(&sample(t, false)).unwrap();
        let before = Instant::now();
        sink.event(&Event::pause(t, PauseCause::Manual)).unwrap();
        pauses.push(before.elapsed());
    }
    report("a row", written);
    report("a row with a sync of the stream", synced);
    report("a pause, with a sync of the stream and the events", pauses);

    session.end_reason = Some(EndReason::StoppedEarly);
    let before = Instant::now();
    sink.finish(&session).unwrap();
    println!("finish: {:?}", before.elapsed());
}

/// Not a test: prints what looking for unfinished sessions costs with a
/// thousand finished ones, and what parsing each `session.json` costs,
/// which is how they were found before. Run it with
/// `cargo test -p takeapull-store -- --ignored --nocapture what_recovery_costs`.
#[test]
#[ignore = "a measurement: run it by name with --nocapture"]
fn what_recovery_costs() {
    let store = Store::open(data_dir("recovery-cost")).unwrap();
    // A finished session of a workout of 30 steps, a thousand times.
    let mut session = session("finished");
    let workout = session.workout.as_mut().unwrap();
    let step = workout.steps[0].clone();
    workout.steps = (0..30)
        .map(|step_index| StepRecord {
            step_index,
            ..step.clone()
        })
        .collect();
    session.end_reason = Some(EndReason::Completed);
    let json = serde_json::to_vec_pretty(&session).unwrap();
    for n in 0..1000 {
        let dir = store
            .sessions_dir()
            .join(format!("20250101T000000Z-{n:08}"));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join(SESSION_FILE), &json).unwrap();
    }

    let (mut recover, mut parse) = (Vec::new(), Vec::new());
    for _ in 0..20 {
        let before = Instant::now();
        let recovery = store.recover().unwrap();
        recover.push(before.elapsed());
        assert!(recovery.closed.is_empty() && recovery.failed.is_empty());

        let before = Instant::now();
        for dir in store.session_dirs().unwrap() {
            let session = takeapull_store::read_session_json(&dir).unwrap();
            assert!(session.is_finished());
        }
        parse.push(before.elapsed());
    }
    println!("session.json: {} bytes", json.len());
    report("recover, with a thousand finished sessions", recover);
    report("parsing a thousand session.json", parse);
}

/// Puts the session of `fixtures/name` of the command line into `store`.
fn put_fixture(store: &Store, name: &str) -> PathBuf {
    let from = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../cli/tests/fixtures")
        .join(name);
    let dir = store.sessions_dir().join(name);
    fs::create_dir_all(&dir).unwrap();
    for file in fs::read_dir(&from).unwrap() {
        let file = file.unwrap();
        fs::copy(file.path(), dir.join(file.file_name())).unwrap();
    }
    dir
}

fn edit_json(path: &Path, edit: impl FnOnce(&mut serde_json::Value)) {
    let mut json = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    edit(&mut json);
    fs::write(path, json.to_string()).unwrap();
}

#[test]
fn a_session_from_before_the_schema_had_versions_opens_and_closes() {
    let store = Store::open(data_dir("version-0")).unwrap();
    let dir = put_fixture(&store, "wave1-session");
    let mut before = takeapull_store::read_session(&dir).unwrap();
    assert_eq!(before.session.schema_version, 0);
    assert_eq!((before.samples.len(), before.events.len()), (162, 4));
    assert_eq!(store.recover().unwrap().closed, []);

    // The same, cut off by a crash.
    edit_json(&dir.join(SESSION_FILE), |json| {
        json["end_reason"] = serde_json::Value::Null;
    });
    fs::write(dir.join(LOCK_FILE), "").unwrap();
    let recovery = store.recover().unwrap();
    assert!(recovery.failed.is_empty(), "{:?}", recovery.failed);
    let after = takeapull_store::read_session(&dir).unwrap();
    assert_eq!(recovery.closed[0].session, after.session);
    // It is as old as before. A step was skipped, so today it is not completed.
    before.session.completed = Some(false);
    assert_eq!(after.session, before.session);
}

#[test]
fn what_a_later_version_adds_is_passed_over() {
    let store = Store::open(data_dir("later-adds")).unwrap();
    let mut sink = store.session_sink();
    let session = session("later");
    sink.start(&session).unwrap();
    (0..10).for_each(|t_s| sink.sample(&sample(t_s, false)).unwrap());
    sink.event(&Event::pause(3, PauseCause::Manual)).unwrap();
    sink.finish(&session).unwrap();
    let dir = sink.dir().unwrap();
    let before = takeapull_store::read_session(dir).unwrap();

    edit_json(&dir.join(SESSION_FILE), |json| {
        json["schema_version"] = 99.into();
        json["new"] = serde_json::json!({"own": [1, 2]});
        json["setup"]["new"] = "own".into();
        json["workout"]["new"] = 1.5.into();
        json["workout"]["steps"][0]["new"] = true.into();
    });
    let wider = |file: &str, change: fn(usize, &str) -> String| {
        let path = dir.join(file);
        let text = fs::read_to_string(&path).unwrap();
        let lines = text.lines().enumerate();
        let text: String = lines.map(|(i, line)| change(i, line) + "\n").collect();
        fs::write(path, text).unwrap();
    };
    wider(STREAM_FILE, |i, line| match i {
        0 => format!("new,{line}"),
        _ => format!("7,{line}"),
    });
    wider(EVENTS_FILE, |_, line| line.replacen('{', "{\"new\":1,", 1));
    fs::write(dir.join("new.csv"), "new\n").unwrap();

    let mut after = takeapull_store::read_session(dir).unwrap();
    assert_eq!(after.session.schema_version, 99);
    after.session.schema_version = before.session.schema_version;
    assert_eq!(after, before);
}
