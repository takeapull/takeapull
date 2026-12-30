//! What becomes of a ride on the engine: everybody who reads it later reads the same.
use super::*;
use crate::feed::{
    Command,
    event::Event,
    live::{Live, Recorded, Simulator, beside::Beside},
    script,
};
use crate::{
    own::Own,
    scratch::{self, store},
};
use fitparser::{Value, profile::MesgNum};
use std::{fs, path::Path};
use takeapull_core::session::{Held, RrRow};
use takeapull_ride::TraceFile;
use takeapull_store::{
    COPY_FILE, Copy, LOCK_FILE, SCHEDULE_FILE, SESSION_FILE, STREAM_FILE, read_rr, read_session,
    read_summary, write_rr,
};

const KEY: &str = "th-delta-60-3x9";
const FTP: u32 = 270;

/// A ride that is recorded in this store, at this second of it.
fn ride(store: &Store, events: &[&str], to: f64) -> Live {
    let events: Vec<Event> = events.iter().map(|own| own.parse().unwrap()).collect();
    let simulator = Simulator::new(FTP, &events).unwrap();
    let known = simulator.known();
    let workout = script::workout(KEY).unwrap();
    let mut live = Live::simulated(workout, FTP, simulator, known, false, None).unwrap();
    live.begin(Some(store.clone()), Beside::default()).unwrap();
    live.go_to(to);
    live
}

fn end(mut live: Live) -> Recorded {
    live.end();
    live.go_on(0.2);
    live.recorded().unwrap()
}

/// What the file for other apps says of the whole ride.
fn told(path: &Path, name: &str) -> f64 {
    let messages = fitparser::from_bytes(&fs::read(path).unwrap()).unwrap();
    let session = messages.iter().find(|own| own.kind() == MesgNum::Session);
    let fields = session.unwrap().fields();
    let field = fields.iter().find(|own| own.name() == name).unwrap();
    match field.value() {
        Value::UInt8(own) => f64::from(*own),
        Value::UInt16(own) => f64::from(*own),
        Value::UInt32(own) => f64::from(*own),
        Value::Float64(own) => *own,
        own => panic!("{name} is {own:?}"),
    }
}

/// Everything that is told of a ride anywhere, but for its folder.
fn all(own: &Ride) -> String {
    format!(
        "{} {:?} {:?} {:?}",
        own.day, own.workout, own.past, own.curve
    )
}

#[test]
fn the_numbers_of_a_ride_are_the_same_everywhere() {
    let store = store("same");
    let mut live = ride(&store, &["pause:700-760", "heart:900-960"], 2000.);
    live.command(Command::Scale(-5));
    live.command(Command::SkipStep);
    live.go_to(2300.);
    // what the pause says at the end of the ride
    live.command(Command::TogglePause);
    live.go_on(2.);
    let pause = live.at();
    assert!(pause.paused);
    let paused = pause.totals;

    let own = end(live);
    assert!(!own.over.failed);
    let mut diary = Diary::new(Some(store.clone()), None);
    let summary = diary.ride_of(&own, FTP).unwrap();
    assert_eq!(diary.settle(&own), Stored::Whole);
    let past = &summary.past;
    assert!(past.load.is_some());
    // that of the pedals, and the one at the end that nobody ended
    assert_eq!(past.pauses.len(), 2, "{:?}", past.pauses);
    assert_eq!(past.weighted_w, paused.weighted_w);
    assert_eq!(past.intensity, paused.intensity);
    assert_eq!((past.work_kj, past.load), (paused.work_kj, paused.load));
    assert_eq!(past.ridden[..], pause.ridden[..]);

    // the calendar and the progress read it from its files, today and in a later run
    for mut later in [diary, Diary::new(Some(store.clone()), None)] {
        let rides = later.rides(summary.day..=summary.day, FTP);
        assert_eq!(rides.len(), 1);
        assert_eq!(all(&rides[0]), all(&summary));
        assert_eq!(rides[0].dir(), summary.dir());
        assert!(later.has_rides());
    }
    let file = read_summary(summary.dir()).unwrap();
    assert_eq!((file.load, file.work_kj()), (past.load, past.work_kj));
    assert_eq!(file.weighted_power_w(), past.weighted_w);

    let path = summary.write_copy(&store).unwrap();
    // it goes to other apps, and nobody rode it
    let name = path.file_name().unwrap().to_str().unwrap();
    let start = format!("{} Simulated ", summary.day);
    assert!(name.starts_with(&start), "{name}");
    assert!((told(&path, "total_work") / 1000. - past.work_kj).abs() < 0.5);
    let riding = f64::from(past.riding_s);
    assert!((told(&path, "total_timer_time") - riding).abs() < 1.);
    let heart = told(&path, "avg_heart_rate") - past.heart_mean.unwrap();
    assert!(heart.abs() <= 0.5, "{heart}");
}

#[test]
fn a_ride_under_a_minute_is_not_kept() {
    let store = store("short");
    let mut diary = Diary::new(Some(store.clone()), None);
    // a pause is no riding
    let own = end(ride(&store, &["pause:30-90"], 100.));
    assert!(own.rows.len() > 60 && own.over.dir.is_some());
    assert_eq!(diary.settle(&own), Stored::Short);
    assert!(store.session_dirs().unwrap().is_empty() && !diary.has_rides());
    let own = end(ride(&store, &[], 60.5));
    assert_eq!(diary.settle(&own), Stored::Whole);
    assert!(store.session_dirs().unwrap().len() == 1 && diary.has_rides());
}

type Files = BTreeMap<PathBuf, Vec<u8>>;

/// Everything in a folder, from there on.
fn files(dir: &Path) -> Files {
    let read = |own: &Path| match own.ends_with(LOCK_FILE) {
        // Windows lets nobody read one that is locked, and there is nothing in it
        true => vec![0; fs::metadata(own).unwrap().len() as usize],
        false => fs::read(own).unwrap(),
    };
    let own = fs::read_dir(dir).unwrap().map(|own| own.unwrap().path());
    let all = own.flat_map(|own| match own.is_dir() {
        true => files(&own),
        false => Files::from([(own.clone(), read(&own))]),
    });
    all.collect()
}

/// A ride whose app was gone at this second.
fn crash(store: &Store, seconds: f64) -> PathBuf {
    let elsewhere = scratch::store("elsewhere");
    let own = ride(&elsewhere, &[], seconds);
    // its files as they are at this moment
    let dir = elsewhere.session_dirs().unwrap().pop().unwrap();
    let there = store.sessions_dir().join(dir.file_name().unwrap());
    fs::create_dir(&there).unwrap();
    for (path, bytes) in files(&dir) {
        fs::write(there.join(path.file_name().unwrap()), bytes).unwrap();
    }
    drop(own);
    there
}

#[test]
fn a_ride_that_a_crash_cut_off_is_kept_like_any_other() {
    let store = store("crashed");
    let (short, long) = (crash(&store, 40.), crash(&store, 200.));
    let before = files(&short);
    let mut diary = Diary::new(Some(store.clone()), None);
    assert!(!diary.has_rides());
    diary.recover(FTP);
    diary.finish_copies();
    // the one under a minute stays as it was, and nobody sees it
    assert_eq!(files(&short), before);
    assert!(read_session(&short).is_ok_and(|own| !own.session.is_finished()));
    let day = read_session(&long).unwrap().session.date.unwrap();
    let day: NaiveDate = day.parse().unwrap();
    let rides = diary.rides(day - Days::new(1)..=day, FTP);
    assert_eq!(rides.len(), 1);
    assert!(rides[0].dir() == long && (199..=201).contains(&rides[0].past.riding_s));
    assert!(matches!(store.copy_of(&long), Copy::There(_)) && diary.has_rides());
    // and once more nothing is to be done
    diary.recover(FTP);
    assert!(diary.copies.is_empty());
}

/// The end of a session may leave the app a moment for the ride, and none for its file.
#[test]
fn a_ride_whose_file_was_not_written_any_more_gets_it_at_the_next_start() {
    let store = store("owed");
    let [short, long] =
        [40., 200.].map(|seconds| end(ride(&store, &[], seconds)).over.dir.unwrap());
    assert_eq!(
        [&short, &long].map(|own| store.copy_of(own)),
        [Copy::Owed, Copy::Owed]
    );
    let mut diary = Diary::new(Some(store.clone()), None);
    diary.recover(FTP);
    diary.finish_copies();
    assert!(matches!(store.copy_of(&long), Copy::There(_)));
    assert_eq!(store.copy_of(&short), Copy::Owed);
    // one that somebody has removed does not come back
    let Copy::There(path) = store.copy_of(&long) else {
        panic!()
    };
    fs::remove_file(&path).unwrap();
    diary.recover(FTP);
    assert!(diary.copies.is_empty() && !path.exists());
}

#[test]
fn a_start_removes_and_changes_nothing_that_it_has_not_made() {
    let store = store("found");
    // trials of the command line, which ends them properly, one that was cut off, and a ride
    for seconds in [20., 55., 200.] {
        let dir = end(ride(&store, &[], seconds)).over.dir.unwrap();
        // the command line promises no file
        fs::remove_file(dir.join(COPY_FILE)).unwrap();
    }
    crash(&store, 40.);
    // what cannot be read, and what a later version has written
    let later = r#"{"session_id":"x","mode":"race","date":"2026-12-23","laps":[]}"#;
    for (name, text) in [
        ("20261223T170000Z-half", "{"),
        ("20271223T170000Z-later", later),
    ] {
        let dir = store.sessions_dir().join(name);
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join(LOCK_FILE), "").unwrap();
        fs::write(dir.join(SESSION_FILE), text).unwrap();
        fs::write(dir.join("laps.bin"), "laps").unwrap();
    }
    let day = r#""2026-12-26":{"workout_id":"rest","hours":[7,8]}"#;
    fs::write(store.schedule_path(), format!(r#"{{"days":{{{day}}}}}"#)).unwrap();
    fs::write(
        store.settings_path(),
        r#"{"ftp_w":{"road":270,"trainer":255}}"#,
    )
    .unwrap();
    let before = files(store.root());
    // all that a start and the first look at the calendar do
    let mut own = Own::new(Ok(store.clone()));
    own.title();
    let mut diary = Diary::new(Some(store.clone()), None);
    diary.recover(own.ftp());
    diary.finish_copies();
    assert!(own.last_workout().is_some() && !own.is_new());
    let today = diary.today();
    let rides = diary.rides(today - Days::new(9)..=today, own.ftp());
    assert_eq!(rides.len(), 1);
    // and somebody who changes something
    own.change(|own| own.ftp_w = Some(300));
    own.write();
    let workout = Scheduled::new(&diary.library()[0]);
    diary.put(today, Some(workout));
    assert_eq!(files(store.root()), before);
}

/// Nobody can say how long it was, and that is no reason to think that it was short.
#[test]
fn a_ride_that_was_cut_off_and_cannot_be_read_stays_as_it_is() {
    let store = store("unreadable");
    let (renamed, missing) = (crash(&store, 2010.), crash(&store, 300.));
    let stream = |dir: &Path| dir.join(STREAM_FILE);
    let rows = fs::read_to_string(stream(&renamed)).unwrap();
    assert!(rows.lines().count() > 2000);
    let (first, rest) = rows.split_once('\n').unwrap();
    let first = first.replacen("power_w", "watts", 1);
    assert!(!rows.starts_with(&first));
    fs::write(stream(&renamed), format!("{first}\n{rest}")).unwrap();
    fs::remove_file(stream(&missing)).unwrap();
    let before = files(store.root());
    let mut diary = Diary::new(Some(store.clone()), None);
    diary.recover(FTP);
    diary.finish_copies();
    assert_eq!(files(store.root()), before);
    assert!(renamed.exists() && missing.exists());
    // what was missing is back, and so is the ride
    fs::write(stream(&renamed), rows).unwrap();
    diary.recover(FTP);
    diary.finish_copies();
    assert!(read_session(&renamed).is_ok_and(|own| own.session.is_finished()));
}

#[test]
fn a_ride_that_cannot_be_written_is_not_said_to_be_there_until_it_is() {
    let store = store("full");
    let live = ride(&store, &[], 100.);
    // nothing can be written there any more
    fs::remove_dir_all(store.sessions_dir()).unwrap();
    fs::write(store.sessions_dir(), "").unwrap();
    let mut own = end(live);
    assert!(own.over.failed);
    let mut diary = Diary::new(Some(store.clone()), None);
    assert_eq!(diary.settle(&own), Stored::Not);
    assert!(diary.save(&mut own).is_err() && own.over.failed);
    fs::remove_file(store.sessions_dir()).unwrap();
    diary.save(&mut own).unwrap();
    assert_eq!(diary.settle(&own), Stored::Whole);
    let ride = diary.ride_of(&own, FTP).unwrap();
    assert!(ride.dir().join(SESSION_FILE).is_file());
    let read = diary.rides(ride.day..=ride.day, FTP);
    assert_eq!(all(&read[0]), all(&ride));
    // the copy is written beside the pictures
    diary.copy(&ride);
    let copy = diary.copied(&ride, true).unwrap().unwrap();
    assert!(copy.is_file() && diary.copied(&ride, true).is_none());
}

/// A recorder whose disk did not answer in time takes with it what only it was told.
#[test]
fn a_ride_that_is_written_again_loses_nothing_that_was_there() {
    let store = store("again");
    let mut own = end(ride(&store, &[], 100.));
    let part = own.over.dir.clone().unwrap();
    let beats: Vec<_> = (0..90)
        .map(|t_s| RrRow {
            t_s,
            rr_1024: vec![820],
        })
        .collect();
    write_rr(&part, &beats).unwrap();
    (own.over.failed, own.over.rr) = (true, Vec::new());
    let mut diary = Diary::new(Some(store.clone()), None);
    diary.save(&mut own).unwrap();
    let dir = own.over.dir.unwrap();
    assert!(dir != part && !part.exists());
    assert_eq!(read_rr(&dir).unwrap(), beats);
}

#[test]
fn a_window_that_closes_in_a_ride_leaves_a_whole_one() {
    let store = store("close");
    let mut live = ride(&store, &[], 90.);
    live.close();
    let own = live.recorded().unwrap();
    let mut diary = Diary::new(Some(store.clone()), None);
    assert_eq!(diary.settle(&own), Stored::Whole);
    assert!(own.over.session.unwrap().0.is_finished());
    // nothing is left for the next start
    assert!(store.recover().unwrap().closed.is_empty());
}

#[test]
fn a_day_that_cannot_be_saved_is_a_line_in_the_trace_and_names_no_file() {
    let store = store("trace");
    let file = store.root().join("trace.txt");
    let trace = TraceFile::create(&file).unwrap();
    let simulator = Simulator::new(FTP, &[]).unwrap();
    let known = simulator.known();
    let workout = script::workout(KEY).unwrap();
    let mut live = Live::simulated(workout, FTP, simulator, known, false, Some(trace)).unwrap();
    let mut diary = Diary::new(Some(store.clone()), None);
    diary.tell(live.notes());
    let (today, workout) = (diary.today(), Scheduled::new(&diary.library()[0]));
    diary.put(today, Some(workout.clone()));
    // a folder is where the file should be
    fs::remove_file(store.root().join(SCHEDULE_FILE)).unwrap();
    fs::create_dir(store.root().join(SCHEDULE_FILE)).unwrap();
    diary.put(today, None);
    // and one that could not be read is not written over
    let mut diary = Diary::new(Some(store.clone()), None);
    diary.tell(live.notes());
    diary.put(today, Some(workout));
    live.close();
    // after that nobody listens, and nothing breaks
    live.notes().say("calendar", "too late".into());
    let own = fs::read_to_string(&file).unwrap();
    let told: Vec<_> = own.lines().filter(|own| own.contains("calendar")).collect();
    assert_eq!(told.len(), 2, "{own}");
    assert!(told.iter().all(|own| own.contains("a day is not saved: ")));
    assert!(!own.contains(SCHEDULE_FILE) && !own.contains(&*store.root().to_string_lossy()));
}

#[test]
fn seconds_that_cannot_be_read_are_told_and_move_nothing_else() {
    let store = store("damaged");
    let mut live = ride(&store, &["pause:600-640"], 3000.);
    live.command(Command::Scale(-5));
    live.go_to(3700.);
    let own = live.recorded().unwrap();
    let mut diary = Diary::new(Some(store.clone()), None);
    let whole = diary.ride_of(&own, FTP).unwrap();
    assert!(whole.past.ended_s.is_none() && whole.unread_s == 0);
    let file = whole.dir().join(STREAM_FILE);
    let stream = fs::read_to_string(&file).unwrap();
    let mut lines: Vec<_> = stream.lines().map(str::to_owned).collect();
    // three in one step, two of them side by side, and one of the events
    let (last, broken) = (lines.len() - 20, [2000, 2001, 2004]);
    broken.iter().for_each(|own| lines[*own].insert(0, 'x'));
    lines[last].insert(0, 'x');
    fs::write(&file, lines.join("\n") + "\n").unwrap();
    let events = whole.dir().join(takeapull_store::EVENTS_FILE);
    let told = fs::read_to_string(&events).unwrap();
    fs::write(&events, format!("{{\n{told}")).unwrap();
    // so all of it comes from the rows that are left
    fs::remove_file(whole.dir().join(takeapull_store::SUMMARY_FILE)).unwrap();
    let read = diary.rides(whole.day..=whole.day, FTP).pop().unwrap();
    assert_eq!(read.unread_s, 4);
    assert_eq!(read.past.riding_s + 4, whole.past.riding_s);
    // what is not there is a gap, and everything after it stands where it was
    assert!(read.past.ended_s.is_none());
    // and no set is lost by it
    assert_eq!(whole.past.held, Some(Held::Sets { held: 3, of: 3 }));
    assert_eq!(read.past.held, whole.past.held);
    assert_eq!(read.past.pauses, whole.past.pauses);
    assert_eq!(read.past.ridden.len(), whole.past.ridden.len());
    let pairs = read.past.ridden.iter().zip(&whole.past.ridden);
    assert_eq!(pairs.filter(|own| own.0 != own.1).count(), 4);
    assert_eq!(
        format!("{:?}", read.past.plan),
        format!("{:?}", whole.past.plan)
    );
}
