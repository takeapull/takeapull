//! `takeapull config`, and what `ride` takes from the settings.

mod common;

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use common::{
    check, data_dir, json_lines, run_err, run_ok, session_dirs, session_json, takeapull, workout,
};
use serde_json::{Value, json};

fn config_json(data: &Path) -> Value {
    let stdout = run_ok(&mut takeapull(data, &["config", "show", "--json"]));
    json_lines(stdout.as_bytes()).remove(0)
}

/// A ride on the simulator with no --ftp.
fn ride(data: &Path) -> Command {
    let mut command = takeapull(data, &["ride"]);
    command
        .arg(workout())
        .args(["--sim", "--speed", "120", "--json"])
        .stdin(Stdio::null());
    command
}

#[test]
fn config_set_show_and_unset() {
    let data = data_dir("config");
    let shown = config_json(&data);
    assert_eq!(shown["ftp_w"], Value::Null);
    assert_eq!(shown["trainer"], Value::Null);
    assert!(!data.join("settings.json").exists());

    run_ok(&mut takeapull(&data, &["config", "set", "ftp", "255"]));
    run_ok(&mut takeapull(&data, &["config", "set", "max-hr", "187"]));
    run_ok(&mut takeapull(&data, &["config", "set", "trainer", "T-ID"]));
    run_ok(&mut takeapull(&data, &["config", "set", "hr", "HR-ID"]));
    let shown = config_json(&data);
    assert_eq!(shown["ftp_w"], 255);
    assert_eq!(shown["max_hr_bpm"], 187);
    assert_eq!(shown["trainer"], json!({"id": "T-ID", "name": null}));
    assert_eq!(shown["heart_rate"], json!({"id": "HR-ID", "name": null}));
    assert_eq!(shown["file"], data.join("settings.json").to_str().unwrap());

    let text = run_ok(&mut takeapull(&data, &["config", "show"]));
    assert!(text.contains("ftp      255 W"), "{text}");
    assert!(text.contains("max-hr   187 bpm"), "{text}");

    let stderr = run_err(&mut takeapull(&data, &["config", "set", "ftp", "fast"]));
    assert!(stderr.contains("whole number"), "{stderr}");
    assert!(run_err(&mut takeapull(&data, &["config", "set", "colour", "red"])).contains("colour"));
    assert_eq!(config_json(&data)["ftp_w"], 255);

    run_ok(&mut takeapull(&data, &["config", "unset", "hr"]));
    let shown = config_json(&data);
    assert_eq!(shown["heart_rate"], Value::Null);
    assert_eq!(shown["trainer"]["id"], "T-ID");
}

#[test]
fn ride_refuses_without_an_ftp() {
    let data = data_dir("no-ftp");
    let stderr = run_err(&mut ride(&data));
    assert!(stderr.contains("config set ftp"), "{stderr}");
    assert!(stderr.contains("--ftp"), "{stderr}");
}

#[test]
fn ride_takes_the_ftp_from_the_settings() {
    let data = data_dir("ftp-from-settings");
    run_ok(&mut takeapull(&data, &["config", "set", "ftp", "200"]));
    let output = ride(&data).output().unwrap();
    check(&output);
    let lines = json_lines(&output.stdout);
    let first = lines.iter().find(|l| l["type"] == "second").unwrap();
    // The warm-up starts at 50 % of 200 W, and the ride at 60 % of that.
    assert_eq!(first["target_w"], 60);
    let session = session_json(&session_dirs(&data)[0]);
    assert_eq!(session["ftp_used_w"], 200);

    // --ftp wins over the settings, and is not saved.
    let output = ride(&data).args(["--ftp", "300"]).output().unwrap();
    check(&output);
    let session = session_json(&session_dirs(&data)[1]);
    assert_eq!(session["ftp_used_w"], 300);
    assert_eq!(config_json(&data)["ftp_w"], 200);
}

#[test]
fn device_ids_never_reach_a_session_file() {
    let data = data_dir("no-device-ids");
    let trainer_id = "0F1E2D3C-TRAINER-ID-4B5A6978";
    let hr_id = "8796A5B4-HR-ID-C3D2E1F0";
    fs::create_dir_all(&data).unwrap();
    fs::write(
        data.join("settings.json"),
        json!({
            "ftp_w": 250,
            "trainer": {"id": trainer_id, "name": "Trainer Name 1234"},
            "heart_rate": {"id": hr_id, "name": "Sensor Name 5678"},
        })
        .to_string(),
    )
    .unwrap();
    let settings_before = fs::read(data.join("settings.json")).unwrap();
    let output = ride(&data).output().unwrap();
    check(&output);

    let dirs = session_dirs(&data);
    assert_eq!(dirs.len(), 1);
    let mut files = 0;
    for entry in fs::read_dir(&dirs[0]).unwrap() {
        let path = entry.unwrap().path();
        let text = fs::read_to_string(&path).unwrap();
        for secret in [trainer_id, hr_id, "Trainer Name", "Sensor Name"] {
            assert!(
                !text.contains(secret),
                "{} holds {secret:?}",
                path.display()
            );
        }
        files += 1;
    }
    // The three files of the session, the beat-to-beat intervals and the
    // summary.
    assert_eq!(files, 5);
    // The simulator is never remembered as a device.
    assert_eq!(
        fs::read(data.join("settings.json")).unwrap(),
        settings_before
    );
}
