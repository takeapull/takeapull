//! The settings file: defaults, a round trip and files from other builds.

use std::fs;
use std::path::{Path, PathBuf};

use takeapull_core::session::FtpSource::{AppDefault, Manual};
use takeapull_core::session::{Background, Sensor};
use takeapull_store::{Figure, KnownDevice, SETTINGS_FILE, Settings, Store, WindowFrame};

fn data_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("settings-{name}"));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn known(id: &str) -> KnownDevice {
    KnownDevice::new(id.into(), Some(format!("name of {id}")))
}

#[test]
fn no_file_means_nothing_set() {
    let store = Store::open(data_dir("none")).unwrap();
    assert_eq!(store.settings().unwrap(), Settings::default());
    assert!(!store.settings_path().exists());
}

#[test]
fn settings_round_trip() {
    let store = Store::open(data_dir("round-trip")).unwrap();
    let settings = Settings {
        ftp_w: Some(250),
        ftp_source: Some(Manual),
        max_hr_bpm: Some(188),
        trainer: Some(KnownDevice {
            id: "8D3C1A52-0000-4000-8000-000000000001".into(),
            name: Some("T2 01234".into()),
            passed_check: true,
        }),
        heart_rate: Some(KnownDevice::new("hr-id".into(), None)),
        rider: Figure::Him,
        step_tones: Some(false),
        less_motion: true,
        title_seen: true,
        look_for_newer: Some(false),
        full_screen: Some(false),
        window: Some(WindowFrame {
            size: [1334, 834],
            place: Some([-1200, 38]),
        }),
    };
    store.save_settings(&settings).unwrap();
    assert_eq!(store.settings_path(), store.root().join(SETTINGS_FILE));
    assert_eq!(store.settings().unwrap(), settings);
    // A second store on the same directory reads the same.
    assert_eq!(
        Store::open(store.root()).unwrap().settings().unwrap(),
        settings
    );

    let json: serde_json::Value =
        serde_json::from_slice(&fs::read(store.settings_path()).unwrap()).unwrap();
    assert_eq!(json["ftp_w"], 250);
    assert_eq!(json["max_hr_bpm"], 188);
    assert_eq!(json["trainer"]["name"], "T2 01234");
    assert_eq!(json["heart_rate"]["id"], "hr-id");
    assert_eq!(json["window"]["place"][0], -1200);
}

#[test]
fn a_window_without_a_place_is_read() {
    let store = Store::open(data_dir("window")).unwrap();
    fs::create_dir_all(store.root()).unwrap();
    fs::write(
        store.settings_path(),
        r#"{ "window": { "size": [1200, 750] } }"#,
    )
    .unwrap();
    let read = store.settings().unwrap();
    let window = WindowFrame {
        size: [1200, 750],
        place: None,
    };
    assert_eq!((read.window, read.full_screen), (Some(window), None));
}

#[test]
fn update_changes_one_value_and_keeps_the_rest() {
    let store = Store::open(data_dir("update")).unwrap();
    store.update_settings(|s| s.ftp_w = Some(240)).unwrap();
    let updated = store.update_settings(|s| s.max_hr_bpm = Some(180)).unwrap();
    assert_eq!(updated.ftp_w, Some(240));
    assert_eq!(store.settings().unwrap(), updated);
    store.update_settings(|s| s.ftp_w = None).unwrap();
    assert_eq!(store.settings().unwrap().ftp_w, None);
    assert_eq!(store.settings().unwrap().max_hr_bpm, Some(180));
}

#[test]
fn a_session_knows_whether_the_ftp_is_a_guess() {
    let source = |own: &Settings| own.background().ftp_source;
    let mut own = Settings::default();
    assert_eq!(own.background(), Background::default());
    own.accept_ftp();
    assert_eq!((own.ftp_w, source(&own)), (Some(200), Some(AppDefault)));
    // The same number, said by the rider.
    own.set_ftp(200);
    assert_eq!(source(&own), Some(Manual));
    own.accept_ftp();
    assert_eq!(source(&own), Some(Manual));
    // An earlier version does not say it, and it leaves in the file what it
    // does not know.
    for (ftp_w, there, said) in [
        (200, None, None),
        (250, None, Some(Manual)),
        (250, Some(AppDefault), Some(Manual)),
        (200, Some(AppDefault), Some(AppDefault)),
    ] {
        (own.ftp_w, own.ftp_source) = (Some(ftp_w), there);
        assert_eq!(source(&own), said, "{ftp_w} W, {there:?}");
    }
}

#[test]
fn missing_and_unknown_fields_are_fine() {
    let store = Store::open(data_dir("fields")).unwrap();
    fs::write(
        store.settings_path(),
        r#"{"ftp_w": 230, "from_a_newer_build": [1, 2]}"#,
    )
    .unwrap();
    assert_eq!(
        store.settings().unwrap(),
        Settings {
            ftp_w: Some(230),
            ..Settings::default()
        }
    );
}

#[test]
fn a_change_keeps_what_only_a_later_version_knows() {
    let store = Store::open(data_dir("later")).unwrap();
    let later = r#"{"wheel":"big","ftp_w":230,"trainer":{"id":"t","name":null,"zero":3}}"#;
    let text = || fs::read_to_string(store.settings_path()).unwrap();
    fs::write(store.settings_path(), later).unwrap();
    // Nothing has changed, nothing is written.
    store.update_settings(|own| own.ftp_w = Some(230)).unwrap();
    assert_eq!(text(), later);
    store.update_settings(|own| own.ftp_w = Some(240)).unwrap();
    let json = || -> serde_json::Value { serde_json::from_str(&text()).unwrap() };
    assert_eq!(
        (&json()["wheel"], &json()["ftp_w"]),
        (&"big".into(), &240.into())
    );
    assert_eq!(json()["trainer"]["zero"], 3);
    // What was known of a trainer goes with it.
    store
        .update_settings(|own| own.trainer = Some(known("other")))
        .unwrap();
    assert_eq!(json()["trainer"]["zero"], serde_json::Value::Null);
    assert_eq!(json()["wheel"], "big");
}

#[test]
fn a_broken_file_is_an_error_that_names_it_and_is_not_written() {
    let store = Store::open(data_dir("broken")).unwrap();
    fs::write(store.settings_path(), "{ftp").unwrap();
    let err = store.settings().unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    assert!(err.to_string().contains(SETTINGS_FILE), "{err}");
    assert!(store.save_settings(&Settings::default()).is_err());
    assert_eq!(fs::read_to_string(store.settings_path()).unwrap(), "{ftp");
}

#[test]
fn a_device_shows_its_name_and_id() {
    let device = |name: Option<&str>| KnownDevice::new("abc".into(), name.map(Into::into));
    assert_eq!(device(Some("T2")).label(), "T2 (abc)");
    assert_eq!(device(None).label(), "abc");
}

#[test]
fn a_trainer_that_has_passed_the_check_is_known_as_such_until_it_is_another_one() {
    let store = Store::open(data_dir("passed")).unwrap();
    let passed = KnownDevice {
        passed_check: true,
        ..known("t-id")
    };
    let remember = |device| store.remember_device(Sensor::Trainer, device).unwrap();
    assert!(remember(passed.clone()));
    // a ride says only what the trainer is called
    assert!(!remember(known("t-id")));
    assert_eq!(store.settings().unwrap().trainer, Some(passed.clone()));
    // the same one under another id
    let again = KnownDevice {
        id: "other".into(),
        ..known("t-id")
    };
    assert!(remember(again.clone()));
    let kept = store.settings().unwrap().trainer.unwrap();
    assert!(kept.passed_check && kept.id == "other");
    // nobody knows whether two without a name are the same
    assert!(
        !KnownDevice::new("a".into(), None)
            .known_as(Some(&kept))
            .passed_check
    );
    assert!(remember(known("new")));
    assert_eq!(store.settings().unwrap().trainer, Some(known("new")));
    let file = fs::read_to_string(store.settings_path()).unwrap();
    assert!(!file.contains("passed"), "{file}");
}

#[test]
fn a_connected_device_is_remembered_once() {
    let store = Store::open(data_dir("remember")).unwrap();
    store.update_settings(|s| s.ftp_w = Some(250)).unwrap();
    assert!(
        store
            .remember_device(Sensor::Trainer, known("t-id"))
            .unwrap()
    );
    assert_eq!(store.settings().unwrap().trainer, Some(known("t-id")));
    // The same device again changes nothing, and writes nothing.
    let written = fs::metadata(store.settings_path())
        .unwrap()
        .modified()
        .unwrap();
    assert!(
        !store
            .remember_device(Sensor::Trainer, known("t-id"))
            .unwrap()
    );
    assert_eq!(
        fs::metadata(store.settings_path())
            .unwrap()
            .modified()
            .unwrap(),
        written
    );
    assert!(
        store
            .remember_device(Sensor::HeartRate, known("hr-id"))
            .unwrap()
    );
    // A different trainer replaces the old one; the rest stays.
    assert!(
        store
            .remember_device(Sensor::Trainer, known("other"))
            .unwrap()
    );
    assert_eq!(
        store.settings().unwrap(),
        Settings {
            ftp_w: Some(250),
            max_hr_bpm: None,
            trainer: Some(known("other")),
            heart_rate: Some(known("hr-id")),
            ..Settings::default()
        }
    );
}
