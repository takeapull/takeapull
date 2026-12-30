//! The open library in `workouts/library`: the files are what the
//! generator's tables give; each file's key, category, duration, name and
//! steps agree; each planned intensity fits its zone; the grid is filled
//! as the plan says; and no two workouts are the same ride under two names.

// The generator, included module by module as its `main.rs` does.
#[allow(dead_code)]
#[path = "../examples/library/an.rs"]
mod an;
#[allow(dead_code)]
#[path = "../examples/library/en.rs"]
mod en;
#[allow(dead_code)]
#[path = "../examples/library/families.rs"]
mod families;
#[allow(dead_code)]
#[path = "../examples/library/parts.rs"]
mod parts;
#[allow(dead_code)]
#[path = "../examples/library/rc.rs"]
mod rc;
#[allow(dead_code)]
#[path = "../examples/library/sp.rs"]
mod sp;
#[allow(dead_code)]
#[path = "../examples/library/sw.rs"]
mod sw;
#[allow(dead_code)]
#[path = "../examples/library/th.rs"]
mod th;
#[allow(dead_code)]
#[path = "../examples/library/tp.rs"]
mod tp;
#[allow(dead_code)]
#[path = "../examples/library/vo.rs"]
mod vo;
#[allow(dead_code)]
#[path = "../examples/library/zwo.rs"]
mod zwo;

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::PathBuf;

use takeapull_core::workout::{
    Category, Scaling, Shape, Step, StepKind, StepRole, TargetKind, Workout,
};
use takeapull_formats::{WorkoutFormat, parse_workout};

fn library_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../workouts/library")
}

/// Key and text of every `.zwo` file in the folder.
fn files() -> BTreeMap<String, String> {
    std::fs::read_dir(library_dir())
        .expect("workouts/library exists")
        .map(|e| e.expect("directory entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "zwo"))
        .map(|p| {
            let key = p.file_stem().unwrap().to_string_lossy().into_owned();
            (key, std::fs::read_to_string(&p).unwrap())
        })
        .collect()
}

fn parse(key: &str, text: &str) -> Workout {
    parse_workout(text, WorkoutFormat::Zwo).unwrap_or_else(|e| panic!("{key}: {e}"))
}

#[test]
fn the_files_are_what_the_tables_give() {
    let on_disk = files();
    let generated: BTreeMap<String, String> = families::library()
        .iter()
        .map(|spec| {
            let file = spec.generate();
            (file.key, file.text)
        })
        .collect();
    assert_eq!(
        on_disk.keys().collect::<Vec<_>>(),
        generated.keys().collect::<Vec<_>>(),
        "run `cargo run -p takeapull-formats --example library -- --write`"
    );
    for (key, text) in &generated {
        assert_eq!(&on_disk[key], text, "{key}: run the generator with --write");
    }
}

/// The parts of a key: zone, shape, minutes, structure.
fn key_parts(key: &str) -> (Category, Shape, u32, String) {
    let parts: Vec<&str> = key.splitn(4, '-').collect();
    assert_eq!(
        parts.len(),
        4,
        "{key}: <zone>-<shape>-<minutes>-<structure>"
    );
    assert_eq!(key, key.to_ascii_lowercase(), "{key}: lower case");
    let zone = Category::from_code(parts[0]).unwrap_or_else(|| panic!("{key}: zone"));
    let shape: Shape = parts[1].parse().unwrap_or_else(|_| panic!("{key}: shape"));
    let minutes = parts[2]
        .parse()
        .unwrap_or_else(|_| panic!("{key}: minutes"));
    (zone, shape, minutes, parts[3].to_owned())
}

/// Power of a step in percent of FTP, as a whole number.
fn pct(step: &Step) -> (u32, u32) {
    assert_eq!(step.target_kind, TargetKind::PctFtp);
    let (a, b) = (step.target_start.unwrap(), step.target_end.unwrap());
    assert!(
        a.fract() == 0.0 && b.fract() == 0.0,
        "whole percents: {a} {b}"
    );
    (a as u32, b as u32)
}

/// The main set, between warm-up and cool-down, cut at the rests into
/// blocks of work.
fn blocks(w: &Workout) -> Vec<Vec<&Step>> {
    let mut out: Vec<Vec<&Step>> = vec![Vec::new()];
    for step in &w.steps {
        match step.role {
            StepRole::Warmup | StepRole::Cooldown => {}
            StepRole::Recovery => out.push(Vec::new()),
            _ => out.last_mut().unwrap().push(step),
        }
    }
    out.retain(|b| !b.is_empty());
    out
}

fn seconds(block: &[&Step]) -> u32 {
    block.iter().map(|s| s.duration_s).sum()
}

/// Seconds of each block a structure stands for: `20 + 3 × 5` (minutes),
/// `15-10-6` and `2 × 3-2-1` (ladders, in minutes), `6 × 30s` (seconds)
/// and `3 × 6 × 20/40` (efforts of 20 s with 40 s between them).
fn block_seconds(structure: &str) -> Vec<u32> {
    let mut out = Vec::new();
    for part in structure.split(" + ") {
        let mut tokens: Vec<&str> = part.split(" × ").collect();
        let unit = tokens.pop().unwrap();
        let count: usize = tokens.iter().map(|n| n.parse::<usize>().unwrap()).product();
        let one: Vec<u32> = if let Some(s) = unit.strip_suffix('s') {
            vec![s.parse().unwrap()]
        } else if let Some((on, _)) = unit.split_once('/') {
            vec![on.parse().unwrap()]
        } else {
            unit.split('-')
                .map(|m| m.parse::<u32>().unwrap() * 60)
                .collect()
        };
        for _ in 0..count {
            out.extend(&one);
        }
    }
    out
}

/// The steps between warm-up and cool-down, rests included.
fn main_set(w: &Workout) -> Vec<&Step> {
    w.steps
        .iter()
        .filter(|s| !matches!(s.role, StepRole::Warmup | StepRole::Cooldown))
        .collect()
}

/// Short steps standing at least 15 points above their neighbours in the
/// block: the kicks. A kick may end or start a block.
fn kicks<'a>(block: &[&'a Step]) -> Vec<&'a Step> {
    (0..block.len())
        .filter(|&i| {
            let k = pct(block[i]).0;
            let left = i.checked_sub(1).map(|j| pct(block[j]).1);
            let right = block.get(i + 1).map(|s| pct(s).0);
            block.len() >= 2
                && block[i].duration_s <= 60
                && left.is_none_or(|a| k >= a + 15)
                && right.is_none_or(|b| k >= b + 15)
        })
        .map(|i| block[i])
        .collect()
}

/// Whether the steps of a workout look like its shape, and its structure
/// counts what it says.
fn check_shape(key: &str, w: &Workout, shape: Shape, structure: &str) {
    let blocks = blocks(w);
    let main = main_set(w);
    let lengths: Vec<u32> = blocks.iter().map(|b| seconds(b)).collect();
    match shape {
        Shape::Idle => {
            // `35`: easy minutes, every one of them below 55 %.
            assert!(blocks.is_empty(), "{key}: no work");
            for step in &main {
                assert!(pct(step).0.max(pct(step).1) < 55, "{key}: easy");
            }
            assert_eq!(seconds(&main), structure.parse::<u32>().unwrap() * 60);
        }
        Shape::Hold => {
            assert_eq!(main.len(), 1, "{key}: one steady step");
            assert_eq!(main[0].kind, StepKind::Steady, "{key}");
            assert_eq!(lengths, block_seconds(structure), "{key}");
        }
        Shape::Pull => {
            assert!(blocks.len() >= 2, "{key}: efforts with rests between");
            for block in &blocks {
                // One power, but for a short finish.
                let long: BTreeSet<u32> = block
                    .iter()
                    .filter(|s| s.duration_s * 4 > seconds(block))
                    .map(|s| pct(s).0)
                    .collect();
                assert_eq!(long.len(), 1, "{key}: square efforts");
                assert!(block.iter().all(|s| s.kind == StepKind::Steady));
            }
            assert_eq!(lengths, block_seconds(structure), "{key}");
        }
        Shape::Delta => {
            for block in &blocks {
                let powers: BTreeSet<u32> = block.iter().map(|s| pct(s).0).collect();
                assert_eq!(powers.len(), 2, "{key}: an under and an over");
                let (under, over) = (*powers.first().unwrap(), *powers.last().unwrap());
                assert!((5..=15).contains(&(over - under)), "{key}");
                assert!(block.windows(2).all(|p| pct(p[0]).0 != pct(p[1]).0));
            }
            assert_eq!(lengths, block_seconds(structure), "{key}");
        }
        Shape::Step => {
            let ladder = blocks
                .iter()
                .all(|b| b.len() >= 3 && b.windows(2).all(|p| pct(p[1]).0 > pct(p[0]).0));
            let unequal = lengths.iter().collect::<BTreeSet<_>>().len() > 1;
            assert!(ladder || unequal, "{key}: a ladder or unequal efforts");
            assert_eq!(lengths, block_seconds(structure), "{key}");
        }
        Shape::Rise => {
            for block in &blocks {
                let mut last = 0;
                for step in block {
                    let (a, b) = pct(step);
                    assert!(a >= last && b >= a, "{key}: never down within a rise");
                    last = b;
                }
                assert!(last >= pct(block[0]).0 + 5, "{key}: rises 5 points or more");
            }
            // `3 × 10` may climb in three steps without a rest.
            let planned = block_seconds(structure);
            assert!(
                lengths == planned || lengths.iter().sum::<u32>() == planned.iter().sum(),
                "{key}"
            );
        }
        Shape::Launch => {
            for block in &blocks {
                assert_eq!(block.len(), 2, "{key}: a start and a hold");
                let (start, hold) = (block[0], block[1]);
                assert!((20..=60).contains(&start.duration_s), "{key}");
                assert!(pct(start).0 >= pct(hold).0 + 10, "{key}");
                assert!(pct(start).0 <= 125, "{key}: hard starts at most 125 %");
            }
            assert_eq!(lengths, block_seconds(structure), "{key}");
        }
        Shape::Kick => {
            let kicks: Vec<&Step> = blocks.iter().flat_map(|b| kicks(b)).collect();
            assert!(kicks.len() >= 3, "{key}: bursts on a base");
            if structure.ends_with('s') {
                // `5 × 20s + 6 × 30s`: the kicks, in order.
                let got: Vec<u32> = kicks.iter().map(|k| k.duration_s).collect();
                assert_eq!(got, block_seconds(structure), "{key}: kicks");
            } else {
                assert_eq!(lengths, block_seconds(structure), "{key}");
            }
        }
        Shape::Wave => {
            // `6 × 7` or `5 × 6 + 3 × 12`: that many crests, the waves
            // lasting so many minutes in all.
            let (mut crests_planned, mut minutes) = (0, 0);
            for group in structure.split(" + ") {
                let (n, m) = group.split_once(" × ").unwrap();
                let (n, m): (usize, u32) = (n.parse().unwrap(), m.parse().unwrap());
                crests_planned += n;
                minutes += n as u32 * m;
            }
            // Every step's start and end, from the end of the warm-up to
            // the start of the cool-down.
            let mut points: Vec<u32> = w
                .steps
                .iter()
                .rfind(|s| s.role == StepRole::Warmup)
                .map(|s| pct(s).1)
                .into_iter()
                .chain(main.iter().flat_map(|s| [pct(s).0, pct(s).1]))
                .chain(
                    w.steps
                        .iter()
                        .find(|s| s.role == StepRole::Cooldown)
                        .map(|s| pct(s).0),
                )
                .collect();
            points.dedup();
            let mut crests = 0;
            // A crest stands at least 3 points above both sides.
            for p in points.windows(3) {
                if p[1] >= p[0] + 3 && p[1] >= p[2] + 3 {
                    crests += 1;
                }
            }
            assert_eq!(crests, crests_planned, "{key}: crests");
            assert!(seconds(&main) >= minutes * 60, "{key}");
        }
        Shape::Mix => {
            assert_eq!(lengths, block_seconds(structure), "{key}");
            // Two kinds of block: they differ in length or in steps.
            let kinds: BTreeSet<(u32, usize)> =
                blocks.iter().map(|b| (seconds(b), b.len())).collect();
            assert!(kinds.len() >= 2, "{key}: two shapes");
        }
        Shape::Switch | Shape::Float => {
            // `3 × 6 × 20/40` or `3 × 4 × 2`: sets of single efforts; in
            // a set, a recovery after each effort but the last: short for
            // a switch, a float at 55 % or more for a float.
            let sets: usize = structure.split(" × ").next().unwrap().parse().unwrap();
            assert_eq!(lengths, block_seconds(structure), "{key}");
            assert!(blocks.iter().all(|b| b.len() == 1), "{key}: single efforts");
            let inside: Vec<&&Step> = main
                .iter()
                .filter(|s| s.role == StepRole::Recovery)
                .filter(|s| {
                    if shape == Shape::Float {
                        pct(s).0 >= 55
                    } else {
                        s.duration_s <= 60
                    }
                })
                .collect();
            assert!(
                inside.len() >= blocks.len() - sets,
                "{key}: recoveries in sets"
            );
            let lowest_effort = blocks.iter().map(|b| pct(b[0]).0).min().unwrap();
            assert!(
                inside.iter().all(|s| pct(s).0 + 20 <= lowest_effort),
                "{key}"
            );
        }
    }
}

#[test]
fn key_category_duration_name_and_steps_agree() {
    let mut ids = HashSet::new();
    let mut abouts = HashSet::new();
    for (key, text) in files() {
        let w = parse(&key, &text);
        let (zone, shape, minutes, slug) = key_parts(&key);
        assert_eq!(w.category, Some(zone), "{key}: category");
        assert_eq!(w.duration_s(), minutes * 60, "{key}: duration");
        assert!(
            ids.insert(w.id()),
            "{key}: the same steps as another workout"
        );

        // Name: zone, shape and structure; the key spells the structure.
        let name = w.name.clone().unwrap_or_default();
        let prefix = format!("{} {} ", zwo::zone_word(zone), zwo::shape_word(shape));
        let structure = name
            .strip_prefix(&prefix)
            .unwrap_or_else(|| panic!("{key}: name {name:?} starts with {prefix:?}"));
        assert_eq!(zwo::slug(structure), slug, "{key}: structure");

        // One calm sentence on its purpose, and no text events. Without
        // its numbers, no sentence is another's: each says something of
        // its own.
        let about = w.description.clone().unwrap_or_default();
        assert!(
            about.ends_with('.') && !about.contains(". "),
            "{key}: {about}"
        );
        for word in ["!", "hurt", "suffer", "if you", "give up", "stop", "push"] {
            assert!(
                !about.to_lowercase().contains(word),
                "{key}: {word} in {about}"
            );
        }
        let words: String = about.chars().filter(|c| !c.is_ascii_digit()).collect();
        assert!(abouts.insert(words), "{key}: the same sentence as another");
        assert!(!text.to_lowercase().contains("textevent"), "{key}");

        // Whole percents; calm warm-ups, but for short openers; bursts the
        // trainer can follow; the ceilings of each zone.
        for step in &w.steps {
            let (a, b) = pct(step);
            if step.role == StepRole::Warmup && a.max(b) > 75 {
                assert!(
                    step.duration_s <= 30 && a.max(b) <= 110,
                    "{key}: warm-up above 75 % that is no short opener"
                );
            }
            if a > 100 {
                assert!(step.duration_s >= 20, "{key}: a burst under 20 s");
            }
            let ceiling = match zone {
                Category::Sprint => 180,
                Category::Anaerobic => 150,
                _ => 130,
            };
            assert!(a.max(b) <= ceiling, "{key}: above {ceiling} %");
        }
        if zone == Category::Sprint {
            for block in blocks(&w) {
                for kick in kicks(&block) {
                    assert!(pct(kick).0 >= 150, "{key}: a sprint under 150 %");
                }
            }
        }
        check_shape(&key, &w, shape, structure);
    }
}

/// Plausible planned intensity per zone: weighted power over FTP of the
/// whole ride, warm-up and cool-down included, so a short workout with
/// long rests sits low in its range. Recovery stays under its ceiling of
/// 55 % of FTP.
fn intensity_range(zone: Category) -> (f64, f64) {
    match zone {
        Category::Recovery => (0.40, 0.55),
        Category::Endurance => (0.55, 0.78),
        Category::Tempo => (0.65, 0.85),
        Category::SweetSpot => (0.70, 0.90),
        Category::Threshold => (0.75, 0.95),
        Category::Vo2max => (0.70, 0.95),
        Category::Anaerobic => (0.60, 0.95),
        Category::Sprint => (0.55, 0.85),
        other => panic!("the library has no zone {other:?}"),
    }
}

#[test]
fn planned_intensity_fits_the_zone() {
    for (key, text) in files() {
        let w = parse(&key, &text);
        let zone = w.category.unwrap_or_else(|| panic!("{key}: no category"));
        let intensity = w
            .planned(Scaling::new(250))
            .intensity
            .unwrap_or_else(|| panic!("{key}: no planned intensity"));
        let (low, high) = intensity_range(zone);
        assert!(
            (low..=high).contains(&intensity),
            "{key}: intensity {intensity:.3} outside {low} to {high} for {zone:?}"
        );
    }
}

/// Durations of each zone, in minutes.
const GRID: &[(Category, &[u32])] = &[
    (Category::Recovery, &[30, 45, 60]),
    (Category::Endurance, &[45, 60, 75, 90, 120, 150, 180]),
    (Category::Tempo, &[30, 45, 60, 75, 90, 120]),
    (Category::SweetSpot, &[45, 60, 75, 90]),
    (Category::Threshold, &[45, 60, 75, 90]),
    (Category::Vo2max, &[45, 60, 75]),
    (Category::Anaerobic, &[45, 60]),
    (Category::Sprint, &[45, 60]),
];

/// One workout of the library, as the tests compare them.
struct Entry {
    key: String,
    zone: Category,
    shape: Shape,
    minutes: u32,
    structure: String,
    /// The level in tenths, as `workout list` shows it.
    tenths: Option<i64>,
    workout: Workout,
}

fn entries() -> Vec<Entry> {
    files()
        .into_iter()
        .map(|(key, text)| {
            let workout = parse(&key, &text);
            let (zone, shape, minutes, structure) = key_parts(&key);
            let tenths = workout.level(None).map(|l| (l.value * 10.0).round() as i64);
            Entry {
                key,
                zone,
                shape,
                minutes,
                structure,
                tenths,
                workout,
            }
        })
        .collect()
}

#[test]
fn the_grid_is_filled_as_planned() {
    let all = entries();
    let mut cells: BTreeMap<(&str, u32), Vec<&Entry>> = BTreeMap::new();
    for e in &all {
        let code = e.zone.code().unwrap();
        cells.entry((code, e.minutes)).or_default().push(e);
        // A level for every zone but recovery, which has none on purpose.
        match e.zone {
            Category::Recovery => assert_eq!(e.tenths, None, "{}", e.key),
            _ => assert!(
                e.tenths.is_some_and(|t| (10..=100).contains(&t)),
                "{}",
                e.key
            ),
        }
    }
    let planned: BTreeSet<(&str, u32)> = GRID
        .iter()
        .flat_map(|(zone, minutes)| minutes.iter().map(|m| (zone.code().unwrap(), *m)))
        .collect();
    assert_eq!(cells.keys().copied().collect::<BTreeSet<_>>(), planned);

    // In a cell, at most two workouts at the same whole level. The pilot's
    // two cells came before the rule.
    for ((zone, minutes), set) in &cells {
        let pilot = *minutes == 60 && matches!(*zone, "EN" | "TH");
        if *zone == "RC" || pilot {
            continue;
        }
        let mut per_level: BTreeMap<i64, Vec<&str>> = BTreeMap::new();
        for e in set {
            per_level
                .entry((e.tenths.unwrap() + 5) / 10)
                .or_default()
                .push(&e.key);
        }
        for (level, keys) in per_level {
            assert!(
                keys.len() <= 2,
                "{zone} {minutes} min, level {level}: {keys:?}"
            );
        }
    }

    // PULL, the plainest shape, is at most a fifth of the library.
    let pulls = all.iter().filter(|e| e.shape == Shape::Pull).count();
    assert!(pulls * 5 <= all.len(), "{pulls} PULL of {}", all.len());
}

/// The numbers of a structure: `2 × 15 + 4 × 4` gives 2, 15, 4, 4.
fn numbers(structure: &str) -> Vec<u32> {
    structure
        .split(|c: char| !c.is_ascii_digit())
        .filter(|n| !n.is_empty())
        .map(|n| n.parse().unwrap())
        .collect()
}

/// Whether two structures differ at a glance: another count of numbers,
/// or a number at least a fifth away from its counterpart.
fn plainly_different(a: &str, b: &str) -> bool {
    let (a, b) = (numbers(a), numbers(b));
    a.len() != b.len()
        || a.iter()
            .zip(&b)
            .any(|(x, y)| x.abs_diff(*y) * 5 >= *x.max(y))
}

/// The target of each second, in percent of FTP; a ramp at the middle of
/// each of its seconds.
fn trace(w: &Workout) -> Vec<f64> {
    let mut out = Vec::new();
    for step in &w.steps {
        let (a, b) = (step.target_start.unwrap(), step.target_end.unwrap());
        let d = f64::from(step.duration_s);
        out.extend((0..step.duration_s).map(|i| a + (b - a) * (f64::from(i) + 0.5) / d));
    }
    out
}

/// The least mean difference between the traces of two workouts of the
/// same zone and length, in percent of FTP. Trainers and power meters
/// claim an accuracy of about ±2 %, and ERG mode holds a target within a
/// few watts: two plans closer than this on average are one ride to the
/// rider, whatever their names say.
const LEAST_TRACE_GAP_PCT: f64 = 2.0;

#[test]
fn no_two_workouts_are_the_same_ride() {
    let all = entries();
    let traces: Vec<Vec<f64>> = all.iter().map(|e| trace(&e.workout)).collect();
    for (i, a) in all.iter().enumerate() {
        for (j, b) in all.iter().enumerate().skip(i + 1) {
            if a.zone != b.zone || a.zone == Category::Recovery {
                continue;
            }
            // Same shape and length: a level apart, or another structure.
            if a.shape == b.shape && a.minutes == b.minutes {
                let apart = (a.tenths.unwrap() - b.tenths.unwrap()).abs() >= 7;
                assert!(
                    apart || plainly_different(&a.structure, &b.structure),
                    "{} and {}: too alike",
                    a.key,
                    b.key
                );
            }
            // Same length: traces apart.
            if a.minutes == b.minutes {
                let gap = traces[i]
                    .iter()
                    .zip(&traces[j])
                    .map(|(x, y)| (x - y).abs())
                    .sum::<f64>()
                    / traces[i].len() as f64;
                assert!(
                    gap >= LEAST_TRACE_GAP_PCT,
                    "{} and {}: traces {gap:.2} % apart",
                    a.key,
                    b.key
                );
            }
            // Other length, same shape: the longer is not the shorter with
            // a longer warm-up or cool-down.
            if a.shape == b.shape && a.minutes != b.minutes {
                let plan = |w: &Workout| -> Vec<(u32, u64, u64, Option<u32>, StepRole)> {
                    main_set(w)
                        .iter()
                        .map(|s| {
                            (
                                s.duration_s,
                                s.target_start.unwrap().to_bits(),
                                s.target_end.unwrap().to_bits(),
                                s.cadence_low,
                                s.role,
                            )
                        })
                        .collect()
                };
                assert_ne!(
                    plan(&a.workout),
                    plan(&b.workout),
                    "{} and {}: the same main set",
                    a.key,
                    b.key
                );
            }
        }
    }
}

#[test]
fn long_rides_have_an_arc_and_little_repetition() {
    for e in entries() {
        if e.minutes < 90 {
            continue;
        }
        let main = main_set(&e.workout);
        // Work targets of the first and the second half of the main set; a
        // step across the middle is in both.
        let total: u32 = seconds(&main);
        let (mut first, mut second, mut t) = (BTreeSet::new(), BTreeSet::new(), 0);
        for s in &main {
            if s.role != StepRole::Recovery {
                let target = (pct(s), s.cadence_low);
                if 2 * t < total {
                    first.insert(target);
                }
                if 2 * (t + s.duration_s) > total {
                    second.insert(target);
                }
            }
            t += s.duration_s;
        }
        if e.shape != Shape::Hold {
            assert_ne!(
                first, second,
                "{}: the second half repeats the first",
                e.key
            );
        }
        // No run of the same steps more than six times in a row.
        let seq: Vec<_> = main
            .iter()
            .map(|s| (s.duration_s, pct(s), s.cadence_low, s.role))
            .collect();
        let mut most = 1;
        for len in 1..=6 {
            for i in 0..seq.len() {
                let mut k = 1;
                while seq.len() >= i + (k + 1) * len
                    && seq[i + k * len..i + (k + 1) * len] == seq[i..i + len]
                {
                    k += 1;
                }
                most = most.max(k);
            }
        }
        assert!(most <= 6, "{}: the same steps {most} times in a row", e.key);
    }
}

#[test]
fn six_benchmarks_one_per_zone() {
    let mut zones = Vec::new();
    for (key, text) in files() {
        let tags = takeapull_formats::zwo::tags(&text).unwrap();
        if !tags.iter().any(|t| t == zwo::BENCHMARK_TAG) {
            continue;
        }
        let (zone, shape, minutes, _) = key_parts(&key);
        // Plain, steady to pace, an hour.
        assert_eq!(minutes, 60, "{key}");
        assert!(matches!(shape, Shape::Pull | Shape::Hold), "{key}");
        let level = parse(&key, &text).level(None).unwrap().value;
        assert!((4.5..=6.0).contains(&level), "{key}: level {level:.1}");
        zones.push(zone.code().unwrap());
    }
    zones.sort_unstable();
    assert_eq!(zones, ["AN", "EN", "SW", "TH", "TP", "VO"]);
}

#[test]
fn hard_zones_vary_warm_ups_and_finishes() {
    let all = entries();
    for zone in [Category::Vo2max, Category::Anaerobic] {
        // Short openers in some warm-ups.
        let set: Vec<&Entry> = all.iter().filter(|e| e.zone == zone).collect();
        let openers = set
            .iter()
            .filter(|e| {
                e.workout
                    .steps
                    .iter()
                    .any(|s| s.role == StepRole::Warmup && pct(s).0 > 75)
            })
            .count();
        assert!(openers * 4 >= set.len(), "{zone}: {openers} with openers");
    }
    for zone in [
        Category::Tempo,
        Category::SweetSpot,
        Category::Threshold,
        Category::Vo2max,
    ] {
        // A share end on their strongest effort.
        let set: Vec<&Entry> = all.iter().filter(|e| e.zone == zone).collect();
        let stronger = set
            .iter()
            .filter(|e| {
                let tops: Vec<u32> = blocks(&e.workout)
                    .iter()
                    .map(|b| b.iter().map(|s| pct(s).0.max(pct(s).1)).max().unwrap())
                    .collect();
                tops.len() >= 2
                    && tops[..tops.len() - 1]
                        .iter()
                        .all(|t| *t < tops[tops.len() - 1])
            })
            .count();
        assert!(stronger * 5 >= set.len(), "{zone}: {stronger} end stronger");
    }
}
