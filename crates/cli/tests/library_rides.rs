//! Workouts of the generated open library ride to the end on the simulator,
//! by their key, and are recorded as open-library workouts.
//!
//! Riding all of them takes minutes, so the usual test run rides a sample:
//! the shortest workout of every shape in every zone, and the longest of
//! all. The test of the whole library is ignored by default; CI runs it.

mod common;

use std::collections::HashSet;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::{check, data_dir, json_lines, session_dirs, session_json, takeapull};
use serde_json::Value;

/// Keys of the `.zwo` files of `workouts/library`.
fn keys() -> Vec<String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../workouts/library");
    let mut keys: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "zwo"))
        .map(|p| p.file_stem().unwrap().to_string_lossy().into_owned())
        .collect();
    keys.sort();
    keys
}

/// Rides `key` on the simulator as fast as it goes; returns the summary
/// line and the recorded session. At an FTP of 200 W the highest target of
/// the library, 180 % in sprint, is 360 W: under the default watt cap of
/// 400 W, so no ride is refused.
fn ride(key: &str) -> (Value, Value) {
    let data = data_dir(&format!("library-ride-{key}"));
    let output = takeapull(
        &data,
        &[
            "ride", key, "--sim", "--speed", "100000", "--ftp", "200", "--json",
        ],
    )
    .stdin(Stdio::null())
    .output()
    .unwrap();
    check(&output);
    let summary = json_lines(&output.stdout).pop().unwrap();
    (summary, session_json(&session_dirs(&data)[0]))
}

/// The length in minutes, from the key: `<zone>-<shape>-<minutes>-...`.
fn minutes(key: &str) -> u32 {
    key.split('-').nth(2).unwrap().parse().unwrap()
}

#[test]
fn a_workout_of_every_zone_and_shape_rides_to_the_end_on_the_simulator() {
    let mut keys = keys();
    keys.sort_by_key(|k| minutes(k));
    let longest = keys.last().unwrap().clone();
    let mut seen = HashSet::new();
    keys.retain(|k| {
        let kind: Vec<&str> = k.split('-').take(2).collect();
        seen.insert(kind.join("-"))
    });
    keys.push(longest);
    ride_to_the_end(keys);
}

#[test]
#[ignore = "takes minutes: rides the whole library; CI runs it"]
fn every_generated_workout_rides_to_the_end_on_the_simulator() {
    ride_to_the_end(keys());
}

fn ride_to_the_end(mut keys: Vec<String>) {
    assert!(!keys.is_empty());
    // Longest rides first, each thread taking the next key as it is free,
    // so that no thread is left with all the three-hour rides.
    keys.sort_by_key(|k| std::cmp::Reverse(minutes(k)));
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let results: Vec<(String, Value, Value)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    while let Some(key) = keys.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let (summary, session) = ride(key);
                        done.push((key.clone(), summary, session));
                    }
                    done
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect()
    });
    assert_eq!(results.len(), keys.len());
    for (key, summary, session) in results {
        assert_eq!(summary["type"], "summary", "{key}");
        assert_eq!(summary["end_reason"], "completed", "{key}");
        assert_eq!(summary["completion_fraction"], 1.0, "{key}");
        assert_eq!(summary["pause_count"], 0, "{key}");
        assert_eq!(session["completed"], true, "{key}");
        assert_eq!(session["erg_stall_count"], 0, "{key}");
        assert_eq!(session["planned_duration_s"], session["elapsed_s"], "{key}");
        let workout = &session["workout"];
        assert_eq!(workout["origin"], "open_library", "{key}");
        assert!(workout["name"].is_string(), "{key}");
    }
}
