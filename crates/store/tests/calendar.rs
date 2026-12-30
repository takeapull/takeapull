//! What a calendar reads and writes: the schedule, the sessions of some
//! days, and what lies beside a session.

use std::fs;
use std::path::{Path, PathBuf};
use std::slice;

use chrono::NaiveDate;
use takeapull_core::session::{
    EndReason, Event, Sample, Session, SessionTotals, Setup, Source, StartTime, StopReason,
};
use takeapull_core::workout::{Scaling, WorkoutId};
use takeapull_store::{
    COPIES_DIR, Copy, KEPT_FROM_S, SURVEY_FILE, Schedule, Scheduled, Store, SurveyPost,
    open_library_workouts, read_session, read_summary, read_survey, rebuild_summary, write_survey,
};

/// A store in a fresh, empty directory for one test.
fn store(name: &str) -> Store {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("calendar-{name}"));
    let _ = fs::remove_dir_all(&dir);
    Store::open(dir).unwrap()
}

fn day(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

/// A minute ridden from this moment on, on this day of the rider.
fn add(store: &Store, id: &str, started_at: &str, date: &str) -> PathBuf {
    add_seconds(store, id, started_at, date, KEPT_FROM_S)
}

fn add_seconds(store: &Store, id: &str, started_at: &str, date: &str, seconds: u32) -> PathBuf {
    let workout = open_library_workouts().swap_remove(0).workout;
    let mut session = Session::starting(
        id,
        &workout,
        Scaling::new(250),
        Source::Simulator,
        Setup::default(),
    );
    session.set_start_time(&StartTime {
        started_at: started_at.into(),
        date: date.into(),
        weekday: 1,
        local_hour: 6,
    });
    let samples: Vec<_> = (0..seconds).map(sample).collect();
    let mut totals = SessionTotals::for_ftp(250);
    samples.iter().for_each(|own| totals.push_sample(own));
    totals.finish(&mut session, EndReason::StoppedEarly, false);
    let events = [Event::stop(seconds, EndReason::StoppedEarly)];
    store.add_session(&session, &samples, &events).unwrap()
}

fn sample(t_s: u32) -> Sample {
    Sample {
        t_s,
        step_index: Some(0),
        power_w: Some(100),
        hr_bpm: Some(120),
        ..Sample::default()
    }
}

#[test]
fn a_workout_stays_on_its_day_until_it_is_taken_away() {
    let store = store("schedule");
    assert_eq!(store.schedule().unwrap(), Schedule::default());
    let library = store.library().unwrap();
    let [first, second] = [0, 1].map(|i| Scheduled::new(&library.workouts[i]));
    let mut schedule = Schedule::default();
    assert_eq!(schedule.set(day("2026-12-26"), Some(first.clone())), None);
    schedule.set(day("2027-01-02"), Some(second.clone()));
    store.save_schedule(&schedule).unwrap();
    assert_eq!(store.schedule().unwrap(), schedule);
    let ahead: Vec<_> = schedule.from(day("2026-12-27")).collect();
    assert_eq!(ahead, [(day("2027-01-02"), &second)]);
    assert_eq!(schedule.first_day(), Some(day("2026-12-26")));
    // another one takes its place, and what was there comes back
    let before = schedule.set(day("2026-12-26"), Some(second.clone()));
    assert_eq!(before, Some(first.clone()));
    assert_eq!(schedule.set(day("2026-12-26"), None), Some(second.clone()));
    assert_eq!(schedule.get(day("2026-12-26")), None);

    // a file that somebody has broken is an error and not an empty one
    fs::write(store.schedule_path(), "{ half").unwrap();
    assert!(store.schedule().is_err() && store.save_schedule(&schedule).is_err());
    let text = || fs::read_to_string(store.schedule_path()).unwrap();
    assert_eq!(text(), "{ half");

    // what only a later version knows stays, with the days that have not changed
    let later = r#"{"goal":"a race","days":{
        "2026-12-26":{"workout_id":"ID","key":"KEY","hour":7},
        "2026-12-27":{"workout_id":"ID","key":"KEY","hour":8}}}"#;
    let id = first.workout_id.to_string();
    let later = later.replace("ID", &id).replace("KEY", &first.key);
    fs::write(store.schedule_path(), &later).unwrap();
    let mut schedule = store.schedule().unwrap();
    store.save_schedule(&schedule).unwrap();
    assert_eq!(text(), later);
    schedule.set(day("2026-12-26"), None);
    schedule.set(day("2026-12-28"), Some(second.clone()));
    store.save_schedule(&schedule).unwrap();
    assert_eq!(store.schedule().unwrap(), schedule);
    let json: serde_json::Value = serde_json::from_str(&text()).unwrap();
    assert_eq!(json["goal"], "a race");
    assert_eq!(json["days"]["2026-12-27"]["hour"], 8);
    assert_eq!(json["days"].as_object().unwrap().len(), 2);

    // changed steps have another id, and the key still finds the workout
    let id: WorkoutId = "0".repeat(64).parse().unwrap();
    let changed = Scheduled {
        workout_id: id,
        ..first
    };
    let found = changed.find(&library).unwrap();
    assert_eq!(found.key, library.workouts[0].key);
    let gone = Scheduled {
        key: "gone".into(),
        ..changed
    };
    assert!(gone.find(&library).is_none());
}

#[test]
fn sessions_are_found_by_the_day_of_the_rider() {
    let store = store("days");
    assert_eq!(store.first_day().unwrap(), None);
    // late in the evening in the west, and early in the morning in the east
    let west = add(&store, "a", "2026-12-11T03:00:00Z", "2026-12-10");
    let east = add(&store, "b", "2026-12-11T17:30:00Z", "2026-12-12");
    add(&store, "c", "2026-12-20T17:30:00Z", "2026-12-20");
    // a trial is no ride
    add_seconds(&store, "d", "2026-12-09T17:00:00Z", "2026-12-09", 59);
    // no session yet
    fs::create_dir(store.sessions_dir().join("20261210T170000Z-half")).unwrap();
    let on = |from: &str, to: &str| {
        let own = store.sessions_on(day(from)..=day(to)).unwrap();
        own.into_iter()
            .map(|(dir, day, _)| (dir, day.to_string()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        on("2026-12-10", "2026-12-10"),
        [(west.clone(), "2026-12-10".into())]
    );
    assert_eq!(on("2026-12-11", "2026-12-11"), []);
    assert_eq!(
        on("2026-12-12", "2026-12-19"),
        [(east, "2026-12-12".into())]
    );
    assert_eq!(on("2026-12-01", "2026-12-31").len(), 3);
    assert_eq!(store.first_day().unwrap(), Some(day("2026-12-10")));

    // written at once, it is a session like any other
    let files = read_session(&west).unwrap();
    assert_eq!((files.samples.len(), files.events.len()), (60, 1));
    let summary = rebuild_summary(&west, &files.session).unwrap();
    assert_eq!(read_summary(&west).unwrap(), summary);
    assert!(store.recover().unwrap().closed.is_empty());
}

#[test]
fn what_the_rider_says_and_where_the_copy_is_lie_beside_the_session() {
    let store = store("beside");
    let dir = add(&store, "a", "2026-12-10T17:00:00Z", "2026-12-10");
    assert_eq!(read_survey(&dir), SurveyPost::default());
    let mut said = SurveyPost::default();
    said.say_rpe(Some(7), "2026-12-10T18:00:00Z");
    said.say_stop_reason(Some(StopReason::Time), "2026-12-10T18:01:00Z");
    write_survey(&dir, &said).unwrap();
    assert_eq!(read_survey(&dir), said);
    // said once more it is no new answer, and one that is taken back leaves nothing
    said.say_rpe(Some(7), "2026-12-11T06:00:00Z");
    assert_eq!(
        said.rpe_answered_at.as_deref(),
        Some("2026-12-10T18:00:00Z")
    );
    said.say_rpe(None, "2026-12-11T06:00:00Z");
    assert_eq!((said.rpe, &said.rpe_answered_at), (None, &None));

    // a reason that only a later version of the app knows stays until there is another
    let path = dir.join(SURVEY_FILE);
    fs::write(&path, r#"{"rpe": 3, "stop_reason": "bored"}"#).unwrap();
    let mut said = read_survey(&dir);
    assert_eq!((said.rpe, said.stop_reason), (Some(3), None));
    said.say_rpe(Some(4), "2026-12-11T06:00:00Z");
    write_survey(&dir, &said).unwrap();
    assert!(fs::read_to_string(&path).unwrap().contains("\"bored\""));
    said.say_stop_reason(Some(StopReason::Other), "2026-12-11T06:00:00Z");
    write_survey(&dir, &said).unwrap();
    assert!(!fs::read_to_string(&path).unwrap().contains("bored"));

    assert_eq!(store.copy_of(&dir), Copy::Never);
    assert!(store.owed_copies().unwrap().is_empty());
    store.owe_copy(&dir).unwrap();
    assert_eq!(store.copy_of(&dir), Copy::Owed);
    let owed = || -> Vec<_> {
        let all = store.owed_copies().unwrap().into_iter();
        all.map(|own| own.0).collect()
    };
    assert_eq!(owed(), slice::from_ref(&dir));
    let name = "2026-12-10 Over/under 2 \u{d7} 10";
    let path = store.write_copy(&dir, name, b"fit").unwrap();
    assert!(path.ends_with(format!("{COPIES_DIR}/2026-12-10 Over-under 2x10.fit")));
    assert_eq!(store.copy_of(&dir), Copy::There(path.clone()));
    // once more it is the same file, and another ride of that day has its own
    assert_eq!(store.write_copy(&dir, name, b"new").unwrap(), path);
    let other = add(&store, "b", "2026-12-10T19:00:00Z", "2026-12-10");
    let second = store.write_copy(&other, name, b"fit").unwrap();
    assert!(second.ends_with("2026-12-10 Over-under 2x10 2.fit"));
    fs::remove_file(&path).unwrap();
    assert_eq!(store.copy_of(&dir), Copy::Gone(path));
    assert!(
        owed().is_empty(),
        "it was there, and the rider has removed it"
    );
}

#[test]
fn a_copy_is_owed_for_the_last_rides_that_are_over() {
    let store = store("owed");
    let begins = |day: u32| {
        let date = format!("2026-12-{day:02}");
        (format!("{date}T06:00:00Z"), date)
    };
    let mut all: Vec<_> = (1..=12)
        .map(|day| {
            let (at, date) = begins(day);
            let dir = add(&store, &format!("own-{day}"), &at, &date);
            store.owe_copy(&dir).unwrap();
            dir
        })
        .collect();
    let owed = || -> Vec<_> {
        let all = store.owed_copies().unwrap().into_iter();
        all.map(|own| own.0).collect()
    };
    assert_eq!(owed(), all[2..]);
    // one that is still open is not looked at
    let open = all.remove(11);
    let mut session = read_session(&open).unwrap().session;
    (session.end_reason, session.completed) = (None, None);
    let path = open.join("session.json");
    fs::write(path, serde_json::to_vec(&session).unwrap()).unwrap();
    assert_eq!(owed(), all[2..]);
}
