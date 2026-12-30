//! Workout import from the files in `tests/fixtures`, all written for these
//! tests.

use std::path::{Path, PathBuf};

use takeapull_core::workout::{
    Category, Origin, Scaling, Step, StepKind, StepRole, TargetKind, Workout,
};
use takeapull_formats::{ImportError, LARGEST_FILE, Location, WorkoutFormat, read_workout};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn read(name: &str) -> Workout {
    read_workout(&fixture(name)).unwrap_or_else(|e| panic!("{e}"))
}

/// What the trainer plays: everything but role and repeat structure.
type Played = (
    StepKind,
    u32,
    TargetKind,
    Option<f64>,
    Option<f64>,
    Option<u32>,
    Option<u32>,
);

fn played(w: &Workout) -> Vec<Played> {
    w.steps
        .iter()
        .map(|s| {
            (
                s.kind,
                s.duration_s,
                s.target_kind,
                s.target_start,
                s.target_end,
                s.cadence_low,
                s.cadence_high,
            )
        })
        .collect()
}

/// The 3×12 workout as `core` builds it.
fn three_by_twelve() -> Workout {
    let pct = TargetKind::PctFtp;
    let mut w = Workout::new(Origin::UserCreated);
    w.push(Step::ramp(StepRole::Warmup, 600, pct, 50.0, 75.0))
        .push_repeat(
            3,
            &[
                Step::steady(StepRole::Work, 720, pct, 95.0),
                Step::steady(StepRole::Recovery, 300, pct, 50.0),
            ],
        )
        .push(Step::ramp(StepRole::Cooldown, 600, pct, 75.0, 50.0));
    w
}

#[test]
fn same_workout_from_every_format() {
    let zwo = read("three_by_twelve.zwo");
    let erg = read("three_by_twelve.erg");
    let mrc = read("three_by_twelve.mrc");
    let built = three_by_twelve();

    // The .zwo carries roles and the repeat block, so it matches in full.
    assert_eq!(zwo.steps, built.steps);
    // .erg and .mrc have no roles or blocks; what they play is the same.
    assert_eq!(played(&erg), played(&built));
    assert_eq!(played(&mrc), played(&built));

    let id = built.id();
    assert_eq!(
        id.to_string(),
        "426d5eb7803b949707a8f9e1ab613ed2193fc9096d709d5e558e3b91105ce839"
    );
    assert_eq!(zwo.id(), id);
    assert_eq!(erg.id(), id);
    assert_eq!(mrc.id(), id);

    let scaling = Scaling::new(250);
    assert_eq!(zwo.planned(scaling), built.planned(scaling));
    assert_eq!(mrc.planned(scaling), built.planned(scaling));
    assert_eq!(erg.planned(scaling), built.planned(scaling));
}

#[test]
fn labels_from_each_format() {
    let zwo = read("three_by_twelve.zwo");
    assert_eq!(zwo.name.as_deref(), Some("Three by twelve"));
    assert_eq!(zwo.category, Some(Category::Threshold));
    assert_eq!(zwo.origin, Origin::ImportedZwo);
    assert!(
        zwo.description
            .unwrap()
            .starts_with("Three 12-minute efforts")
    );

    let erg = read("three_by_twelve.erg");
    assert_eq!(erg.name.as_deref(), Some("Three by twelve"));
    assert_eq!(erg.origin, Origin::ImportedErg);
    assert_eq!(erg.category, None);

    // No name in the file: named after the file.
    let mrc = read("three_by_twelve.mrc");
    assert_eq!(mrc.name.as_deref(), Some("three_by_twelve"));
    assert_eq!(mrc.origin, Origin::ImportedMrc);

    // Roles without a structure in the file come from intensity.
    let roles: Vec<_> = mrc.steps.iter().map(|s| s.role).collect();
    use StepRole::*;
    assert_eq!(
        roles,
        [Work, Work, Recovery, Work, Recovery, Work, Recovery, Work]
    );
    assert!(mrc.steps.iter().all(|s| s.block_id.is_none()));
}

#[test]
fn every_zwo_step_element() {
    let w = read("every_step.zwo");
    assert_eq!(w.category, Some(Category::Mixed));
    use StepKind::*;
    use StepRole::*;
    let summary: Vec<_> = w
        .steps
        .iter()
        .map(|s| {
            (
                s.kind,
                s.role,
                s.duration_s,
                s.target_start,
                s.target_end,
                s.cadence_low,
                s.cadence_high,
            )
        })
        .collect();
    let on = (
        Steady,
        Work,
        40,
        Some(130.0),
        Some(130.0),
        Some(105),
        Some(105),
    );
    let off = (
        Steady,
        Recovery,
        20,
        Some(45.0),
        Some(45.0),
        Some(85),
        Some(85),
    );
    assert_eq!(
        summary,
        [
            (Free, Work, 300, None, None, None, None),
            (
                Ramp,
                Warmup,
                300,
                Some(40.0),
                Some(70.0),
                Some(85),
                Some(85)
            ),
            (
                Steady,
                Work,
                120,
                Some(88.0),
                Some(88.0),
                Some(85),
                Some(95)
            ),
            on,
            off,
            on,
            off,
            on,
            off,
            on,
            off,
            (Ramp, Work, 180, Some(60.0), Some(110.0), None, None),
            (Free, Work, 15, None, None, None, None),
            (Steady, Recovery, 240, Some(50.0), Some(50.0), None, None),
            (Ramp, Cooldown, 300, Some(65.0), Some(40.0), None, None),
        ]
    );
    let blocks: Vec<_> = w.steps[3..11]
        .iter()
        .map(|s| (s.block_id, s.repeat_index))
        .collect();
    assert_eq!(
        blocks,
        (0..4)
            .flat_map(|pass| [(Some(0), Some(pass)); 2])
            .collect::<Vec<_>>()
    );
    assert_eq!(
        w.duration_s(),
        300 + 300 + 120 + 4 * 60 + 180 + 15 + 240 + 300
    );

    // The engine plays the free ride without a target, then the warm-up.
    let s = Scaling::new(200);
    assert_eq!(w.target_w_at(0, s), None);
    assert_eq!(w.target_w_at(300, s), Some(80.0));
    assert_eq!(w.target_w_at(599, s), Some(140.0));
}

#[test]
fn a_file_larger_than_any_workout_is_not_read() {
    let dir = std::env::temp_dir().join(format!("takeapull-large-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let large = dir.join("large.zwo");
    let mut bytes = std::fs::read(fixture("three_by_twelve.zwo")).unwrap();
    bytes.resize(LARGEST_FILE as usize, b' ');
    std::fs::write(&large, &bytes).unwrap();
    let most = read_workout(&large);
    bytes.push(b' ');
    std::fs::write(&large, &bytes).unwrap();
    let more = read_workout(&large);
    std::fs::remove_dir_all(&dir).unwrap();

    assert_eq!(most.unwrap().steps.len(), 8);
    let e = more.unwrap_err();
    assert!(matches!(e, ImportError::TooLarge(_)));
    assert!(
        e.to_string()
            .ends_with("large.zwo: larger than 1024 KiB, so it is no workout")
    );
}

#[test]
fn import_errors_name_the_file() {
    let e = read_workout(Path::new("workout.txt")).unwrap_err();
    assert!(matches!(e, ImportError::UnknownFormat(_)));
    assert_eq!(
        e.to_string(),
        "workout.txt: not a workout file; expected .zwo, .erg or .mrc"
    );

    let missing = fixture("missing.zwo");
    let e = read_workout(&missing).unwrap_err();
    assert!(matches!(e, ImportError::Io { .. }));
    assert!(e.to_string().starts_with(&missing.display().to_string()));

    // A .zwo fixture read as .erg has no course data.
    let dir = std::env::temp_dir().join(format!("takeapull-formats-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wrong = dir.join("three_by_twelve.erg");
    std::fs::copy(fixture("three_by_twelve.zwo"), &wrong).unwrap();
    let e = read_workout(&wrong).unwrap_err();
    std::fs::remove_dir_all(&dir).unwrap();
    let ImportError::Parse { source, .. } = &e else {
        panic!("expected a parse error, got {e}");
    };
    assert_eq!(source.location, Location::File);
    assert!(
        e.to_string()
            .ends_with("three_by_twelve.erg: file: no [COURSE DATA] section")
    );

    assert_eq!(WorkoutFormat::Mrc.origin(), Origin::ImportedMrc);
}
