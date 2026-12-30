//! Values that only a later version of the app knows. They cost neither the
//! file nor themselves.

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use serde_json::{Value, from_slice, to_value, to_vec};
use takeapull_core::device::Details;
use takeapull_core::session::{
    Background, CadenceSource, Choice, ControlProtocol, EndReason, Event, EventType, FrontReason,
    FtpSource, OsFamily, PowerSource, Sample, Sensor, Session, SessionSink, Setup, Source,
};
use takeapull_core::workout::{Category, Origin, Scaling, Step, StepRole, TargetKind, Workout};
use takeapull_store::{
    EVENTS_FILE, Figure, KnownDevice, LOCK_FILE, SESSION_FILE, Settings, Store, WindowFrame,
    read_session, read_session_counted, read_session_json, write_details,
};

const LATER: &str = "of_a_later_version";

fn store(name: &str) -> Store {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("later-{name}"));
    let _ = fs::remove_dir_all(&dir);
    Store::open(dir).unwrap()
}

fn read(path: &Path) -> Value {
    from_slice(&fs::read(path).unwrap()).unwrap()
}

fn write(path: &Path, json: &Value) {
    fs::write(path, to_vec(json).unwrap()).unwrap();
}

/// Where the texts of `json` are. Nothing in it is empty, so that none is
/// overlooked.
fn texts(json: &Value) -> Vec<String> {
    let within = |key: String, own: &Value| {
        let paths = texts(own).into_iter();
        paths.map(move |path| format!("/{key}{path}")).collect()
    };
    let nested: Vec<Vec<String>> = match json {
        Value::Null => panic!("something is not filled in: {json}"),
        Value::String(_) => vec![vec![String::new()]],
        Value::Object(own) => own.iter().map(|(k, v)| within(k.clone(), v)).collect(),
        Value::Array(own) => {
            assert!(!own.is_empty());
            let own = own.iter().enumerate();
            own.map(|(i, v)| within(i.to_string(), v)).collect()
        }
        _ => Vec::new(),
    };
    nested.concat()
}

/// A session of which every field is filled in.
fn session() -> Session {
    let mut workout = Workout::new(Origin::OpenLibrary);
    workout.name = Some("Three".into());
    workout.category = Some(Category::Threshold);
    let step = Step::steady(StepRole::Work, 600, TargetKind::PctFtp, 90.0).with_cadence(80, 90);
    workout.push_repeat(1, &[step]);
    let text = |own: &str| Some(own.to_owned());
    let setup = Setup {
        trainer_make: text("Make"),
        trainer_model: text("Model"),
        trainer_firmware: text("1"),
        trainer_hardware: text("2"),
        hr_make: text("Make"),
        hr_model: text("Model"),
        hr_firmware: text("1"),
        hr_hardware: text("2"),
        control_protocol: Some(ControlProtocol::Ftms),
        power_source: Some(PowerSource::Trainer),
        cadence_source: Some(CadenceSource::TrainerEstimate),
        indoor: Some(true),
        source_app: text("takeapull"),
        source_app_version: text("0.1.0"),
        os_family: Some(OsFamily::Linux),
    };
    let scaling = Scaling::new(250);
    let mut own = Session::starting("later", &workout, scaling, Source::Native, setup);
    own.background = Background {
        ftp_source: Some(FtpSource::Lab),
        max_hr: Some(188),
        scheduled: Some(true),
        recommended_by: text("nobody"),
        candidate_workout_ids: Some(vec![workout.id()]),
        chosen_rank: Some(1),
        choice: Some(Choice::Planned),
        front_reason: Some(FrontReason::PlannedToday),
    };
    own.athlete_id = text("a");
    own.started_at = text("2026-12-10T17:00:00Z");
    own.date = text("2026-12-10");
    (own.weekday, own.local_hour) = (Some(4), Some(18));
    (own.elapsed_s, own.pedaling_s) = (Some(5), Some(5));
    (own.completed, own.completion_fraction) = (Some(true), Some(1.0));
    own.end_reason = Some(EndReason::Completed);
    (own.pause_count, own.pause_total_s) = (Some(0), Some(0));
    (own.intensity_change_count, own.skipped_step_count) = (Some(0), Some(0));
    (own.erg_stall_count, own.sensor_drop_count) = (Some(0), Some(0));
    own.sensor_drop_total_s = Some(0);
    (own.plan_id, own.plan_week, own.plan_day) = (text("p"), Some(1), Some(1));
    own.content_hash = text("h");
    own.quality_flags = Some(vec!["clock_gaps".into()]);
    own.workout.as_mut().unwrap().generator = text("g");
    own
}

/// Records five seconds, with an event of every type. Returns the directory.
fn record(store: &Store, session: &Session) -> PathBuf {
    let mut sink = store.session_sink();
    sink.start(session).unwrap();
    for t_s in 0..5 {
        let sample = Sample {
            t_s,
            power_w: Some(200),
            step_index: Some(0),
            ..Sample::default()
        };
        sink.sample(&sample).unwrap();
    }
    for kind in EventType::ALL {
        let mut event = Event::stop(4, EndReason::Completed);
        event.kind = *kind;
        sink.event(&event).unwrap();
    }
    sink.finish(session).unwrap();
    sink.dir().unwrap().to_owned()
}

#[test]
fn a_session_with_an_unknown_value_is_read_and_keeps_it() {
    let store = store("session");
    let dir = record(&store, &session());
    let path = dir.join(SESSION_FILE);
    let before = read(&path);
    let mut all = before.clone();
    // An id is no name of something.
    let texts = texts(&before).into_iter();
    let texts: Vec<_> = texts.filter(|at| !at.contains("workout_id")).collect();
    for at in &texts {
        let mut json = before.clone();
        *json.pointer_mut(at).unwrap() = LATER.into();
        *all.pointer_mut(at).unwrap() = LATER.into();
        write(&path, &json);
        let own = read_session_json(&dir).unwrap_or_else(|e| panic!("{at}: {e}"));
        assert_eq!(to_value(&own).unwrap(), json, "{at}");
    }
    // Every enumeration was among them.
    for at in ["/choice", "/setup/os_family", "/workout/steps/0/kind"] {
        assert!(texts.iter().any(|own| own == at), "{at}");
    }

    // Closed after a crash, which writes the file again.
    all["end_reason"] = Value::Null;
    all["elapsed_s"] = Value::Null;
    write(&path, &all);
    File::create(dir.join(LOCK_FILE)).unwrap();
    assert_eq!(store.recover().unwrap().closed.len(), 1);
    let closed = read(&path);
    for at in texts.iter().filter(|at| *at != "/end_reason") {
        assert_eq!(closed.pointer(at).unwrap(), LATER, "{at}");
    }
    assert_eq!(
        (&closed["end_reason"], &closed["elapsed_s"]),
        (&"completed".into(), &5.into())
    );
}

#[test]
fn the_make_of_the_devices_is_added_and_nothing_else_changes() {
    let store = store("make");
    let dir = record(&store, &session());
    let path = dir.join(SESSION_FILE);
    let mut before = read(&path);
    before["setup"]["of_a_later_version"] = 7.into();
    write(&path, &before);
    let said = |model: &str| Details {
        model: Some(model.into()),
        ..Details::default()
    };
    write_details(&dir, &[(Sensor::HeartRate, said("H10"))]).unwrap();
    let mut after = read(&path);
    assert_eq!(after["setup"]["hr_model"], "H10");
    for own in ["hr_make", "hr_model", "hr_firmware", "hr_hardware"] {
        after["setup"][own] = before["setup"][own].clone();
    }
    assert_eq!(after, before);
}

#[test]
fn an_event_with_an_unknown_value_is_read_and_keeps_it() {
    let store = store("events");
    let dir = record(&store, &session());
    let path = dir.join(EVENTS_FILE);
    let before = fs::read_to_string(&path).unwrap();
    assert_eq!(before.lines().count(), EventType::ALL.len());
    for field in ["type", "ref"] {
        let mut lines = String::new();
        for line in before.lines() {
            let mut json: Value = from_slice(line.as_bytes()).unwrap();
            json[field] = LATER.into();
            lines += &format!("{json}\n");
        }
        fs::write(&path, &lines).unwrap();
        let (files, left_out) = read_session_counted(&dir).unwrap();
        assert_eq!((files.events.len(), left_out), (EventType::ALL.len(), 0));
        for event in files.events {
            assert_eq!(to_value(event).unwrap()[field], LATER);
        }
    }

    // It has ended, for a reason that this version does not know.
    let mut open = read(&dir.join(SESSION_FILE));
    open["end_reason"] = Value::Null;
    write(&dir.join(SESSION_FILE), &open);
    File::create(dir.join(LOCK_FILE)).unwrap();
    assert_eq!(store.recover().unwrap().closed.len(), 1);
    let files = read_session(&dir).unwrap();
    assert_eq!(files.session.end_reason.unwrap().to_string(), LATER);
    assert_eq!(files.events.len(), EventType::ALL.len());
}

#[test]
fn settings_with_an_unknown_value_are_read_and_keep_it() {
    let store = store("settings");
    let device = KnownDevice::new("id".into(), Some("name".into()));
    let settings = Settings {
        ftp_w: Some(250),
        ftp_source: Some(FtpSource::Lab),
        max_hr_bpm: Some(188),
        trainer: Some(device.clone()),
        heart_rate: Some(device),
        rider: Figure::Him,
        step_tones: Some(false),
        less_motion: true,
        title_seen: true,
        look_for_newer: Some(true),
        full_screen: Some(true),
        window: Some(WindowFrame {
            size: [1600, 1000],
            place: Some([-1600, 25]),
        }),
    };
    store.save_settings(&settings).unwrap();
    let path = store.settings_path();
    let before = read(&path);
    let texts = texts(&before);
    assert!(texts.contains(&"/rider".to_owned()) && texts.contains(&"/ftp_source".to_owned()));
    for at in texts {
        let mut json = before.clone();
        *json.pointer_mut(&at).unwrap() = LATER.into();
        write(&path, &json);
        let read_back = store.settings();
        assert!(read_back.is_ok(), "{at}: {read_back:?}");
        store
            .update_settings(|own| own.less_motion = false)
            .unwrap();
        json["less_motion"] = false.into();
        assert_eq!(read(&path), json, "{at}");
    }
}
