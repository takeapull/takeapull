//! `takeapull workout`: the workout library. Lists the workouts, shows one
//! step by step, and imports the rider's own files.

use std::path::Path;

use anyhow::{Context, anyhow};
use clap::{Args, Subcommand};
use serde_json::{Value, json};
use std::cmp::Ordering;

use takeapull_core::workout::{
    Category, LEVEL_VERSION, Level, PlannedMetrics, Scaling, Step, TargetKind, Workout,
};
use takeapull_store::{Library, LibraryWorkout, LookupError, Shelf, Store};

use crate::config;
use crate::data::DataDirArgs;
use crate::output::{Output, OutputArgs, note, print_line};

#[derive(Args)]
pub struct WorkoutArgs {
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    /// List the open library and the imported workouts: zone, level,
    /// shape, name, duration, planned intensity and load at the rider's
    /// FTP. Sorted by zone, then level, then load.
    List {
        #[command(flatten)]
        data: DataDirArgs,
        #[command(flatten)]
        output: OutputArgs,
    },
    /// Show one workout step by step, with its title, duration, planned
    /// intensity and load, and why its level is what it is.
    Show {
        /// A name from `takeapull workout list`, or a .zwo, .erg or .mrc
        /// file.
        workout: String,
        #[command(flatten)]
        data: DataDirArgs,
        #[command(flatten)]
        output: OutputArgs,
    },
    /// Copy a .zwo, .erg or .mrc file into the library, to ride it by name.
    Import {
        file: std::path::PathBuf,
        #[command(flatten)]
        data: DataDirArgs,
    },
}

pub fn run(args: WorkoutArgs) -> anyhow::Result<()> {
    match args.action {
        Action::List { data, output } => {
            let store = data.open()?;
            let ftp = config::read(&store)?.ftp_w;
            let library = library(&store)?;
            let mut out = Output::new(output.out.as_deref())?;
            list(&mut out, &library, ftp, output.json)?;
            out.finish()
        }
        Action::Show {
            workout,
            data,
            output,
        } => {
            let store = data.open()?;
            let ftp = config::read(&store)?.ftp_w;
            let chosen = resolve(&store, &workout)?;
            let mut out = Output::new(output.out.as_deref())?;
            show(&mut out, &chosen, ftp, output.json)?;
            out.finish()
        }
        Action::Import { file, data } => {
            let store = data.open()?;
            let added = store.import_workout(&file)?;
            print_line(format!(
                "Imported \"{}\" as {}: {}, {} steps. Ride it with `takeapull ride {}`.",
                added.name(),
                added.key,
                clock(added.workout.duration_s()),
                added.workout.steps.len(),
                added.key,
            ));
            Ok(())
        }
    }
}

/// The library, with a warning for every file in it that cannot be read.
fn library(store: &Store) -> anyhow::Result<Library> {
    let library = store.library().context("cannot read the workout library")?;
    for failed in &library.failed {
        note(format!(
            "warning: skipped a workout in the library: {failed}"
        ));
    }
    Ok(library)
}

/// A workout to ride or show.
pub struct Chosen {
    /// The library key, or the file as given.
    pub key: String,
    pub workout: Workout,
    /// The file it was read from, if it was not built in.
    pub file: Option<std::path::PathBuf>,
    /// As the library knows it; `None` for a file read from elsewhere.
    pub entry: Option<LibraryWorkout>,
}

/// The workout the rider means: a file, if `query` names one, else a
/// workout in the library. A file is read as it is, with the origin of its
/// format, unless it holds an open-library workout, which is that workout
/// however it is reached; `workout import` puts a file in the library.
pub fn resolve(store: &Store, query: &str) -> anyhow::Result<Chosen> {
    let path = Path::new(query);
    if path.is_file() {
        let workout = takeapull_store::load_workout(path)?;
        // A copy of an open-library workout is that workout, shape and all.
        let entry = takeapull_store::open_library_workouts()
            .into_iter()
            .find(|w| w.workout == workout);
        return Ok(Chosen {
            key: query.to_owned(),
            workout,
            file: Some(path.to_owned()),
            entry,
        });
    }
    let library = store.library().context("cannot read the workout library")?;
    match library.find(query) {
        Ok(found) => Ok(chosen(found)),
        Err(LookupError::NotFound(_)) if looks_like_a_file(path) => Err(anyhow!(
            "{query}: no such file, and no workout of that name"
        )),
        Err(err) => Err(err.into()),
    }
}

fn chosen(found: &LibraryWorkout) -> Chosen {
    Chosen {
        key: found.key.clone(),
        workout: found.workout.clone(),
        file: match &found.shelf {
            Shelf::Generated => None,
            Shelf::Imported(path) => Some(path.clone()),
        },
        entry: Some(found.clone()),
    }
}

fn looks_like_a_file(path: &Path) -> bool {
    takeapull_formats::WorkoutFormat::from_path(path).is_some() || path.components().count() > 1
}

/// Planned metrics at the rider's FTP. Without one, only a workout whose
/// targets are all a share of FTP has an intensity and a load, and they
/// do not depend on the FTP.
pub fn planned(workout: &Workout, ftp: Option<u32>) -> PlannedMetrics {
    match ftp {
        Some(ftp) => workout.planned(Scaling::new(ftp)),
        None if !in_watts(workout) => workout.planned(Scaling::new(100)),
        None => PlannedMetrics {
            intensity: None,
            load: None,
            ..workout.planned(Scaling::new(100))
        },
    }
}

fn in_watts(workout: &Workout) -> bool {
    workout
        .steps
        .iter()
        .any(|s| s.target_kind == TargetKind::Watts)
}

fn round(value: Option<f64>, places: i32) -> Option<f64> {
    let f = 10f64.powi(places);
    value.map(|v| (v * f).round() / f)
}

/// Where a zone sorts: by its code in the order of the categories, and
/// workouts without a code last.
fn zone_rank(category: Option<Category>) -> usize {
    category
        .filter(|c| c.code().is_some())
        .and_then(|c| Category::ALL.iter().position(|&k| k == c))
        .unwrap_or(Category::ALL.len())
}

/// Smaller first, and `None` after any value.
fn by_value(a: Option<f64>, b: Option<f64>) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => a.total_cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn list(out: &mut Output, library: &Library, ftp: Option<u32>, json: bool) -> anyhow::Result<()> {
    let mut rows: Vec<(&LibraryWorkout, PlannedMetrics, Option<Level>)> = library
        .workouts
        .iter()
        .map(|entry| (entry, planned(&entry.workout, ftp), entry.level(ftp)))
        .collect();
    // Stable: equal workouts keep the library's order.
    rows.sort_by(|(a, a_planned, a_level), (b, b_planned, b_level)| {
        zone_rank(a.workout.category)
            .cmp(&zone_rank(b.workout.category))
            .then(by_value(
                a_level.map(|l| round1(l.value)),
                b_level.map(|l| round1(l.value)),
            ))
            .then(by_value(a_planned.load, b_planned.load))
    });
    let key_width = rows
        .iter()
        .map(|(e, ..)| e.key.chars().count())
        .max()
        .unwrap_or(0)
        .max(3);
    let name_width = rows
        .iter()
        .map(|(e, ..)| e.name().chars().count())
        .max()
        .unwrap_or(0)
        .clamp(4, 28);
    if !json {
        out.line(format!(
            "{:<key_width$}  {:<4}  {:>5}  {:<6}  {:<name_width$}  {:>8}  {:>9}  {:>4}  origin",
            "key", "zone", "level", "shape", "name", "duration", "intensity", "load"
        ))?;
    }
    for (entry, planned, level) in rows {
        let w = &entry.workout;
        let zone = w.category.and_then(Category::code);
        if json {
            out.json(&json!({
                "type": "workout",
                "key": entry.key,
                "zone": zone,
                "level": level.map(|l| round1(l.value)),
                "level_version": level.map(|_| LEVEL_VERSION),
                "shape": entry.shape.map(|s| s.as_str()),
                "structure": entry.structure,
                "benchmark": entry.benchmark,
                "title": entry.title(ftp),
                "name": w.name,
                "category": w.category.map(|c| c.as_str()),
                "origin": w.origin.as_str(),
                "duration_s": planned.duration_s,
                "planned_intensity": round(planned.intensity, 3),
                "planned_load": round(planned.load, 1),
                "workout_id": w.id().to_string(),
                "file": file_of(entry),
            }))?;
        } else {
            out.line(format!(
                "{:<key_width$}  {:<4}  {:>5}  {:<6}  {:<name_width$}  {:>8}  {:>9}  {:>4}  {}{}",
                entry.key,
                zone.unwrap_or("-"),
                level.map_or("-".into(), |l| format!("{:.1}", l.value)),
                entry.shape.map_or("-", |s| s.label()),
                entry.name(),
                clock(planned.duration_s),
                planned.intensity.map_or("-".into(), |i| format!("{i:.2}")),
                planned.load.map_or("-".into(), |l| format!("{l:.0}")),
                w.origin.as_str(),
                if entry.benchmark { "  benchmark" } else { "" },
            ))?;
        }
    }
    if !json && ftp.is_none() && library.workouts.iter().any(|e| in_watts(&e.workout)) {
        out.line("No FTP set: intensity, load and level of workouts in watts unknown. `takeapull config set ftp <watts>` sets it.")?;
    }
    Ok(())
}

/// One decimal, as a level is shown.
fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn file_of(entry: &LibraryWorkout) -> Value {
    match &entry.shelf {
        Shelf::Generated => Value::Null,
        Shelf::Imported(path) => json!(path),
    }
}

fn show(out: &mut Output, chosen: &Chosen, ftp: Option<u32>, json: bool) -> anyhow::Result<()> {
    let w = &chosen.workout;
    let planned = planned(w, ftp);
    let level = w.level(ftp);
    let shape = chosen.entry.as_ref().and_then(|e| e.shape);
    let structure = chosen.entry.as_ref().and_then(|e| e.structure.clone());
    let benchmark = chosen.entry.as_ref().is_some_and(|e| e.benchmark);
    let title = match &chosen.entry {
        Some(entry) => entry.title(ftp),
        None => LibraryWorkout {
            key: chosen.key.clone(),
            workout: w.clone(),
            shelf: Shelf::Generated,
            shape: None,
            structure: None,
            benchmark: false,
            aside: Default::default(),
        }
        .title(ftp),
    };
    let scaling = ftp.map(Scaling::new);
    let mut start_s = 0u32;
    let mut steps = Vec::new();
    for (index, step) in w.steps.iter().enumerate() {
        steps.push((index, start_s, step));
        start_s = start_s.saturating_add(step.duration_s);
    }
    if json {
        let steps: Vec<Value> = steps
            .iter()
            .map(|&(index, start_s, step)| {
                let in_watts = |v: Option<f64>| {
                    let (scaling, v) = scaling.zip(v)?;
                    scaling.power_w(step.target_kind, v).map(f64::round)
                };
                json!({
                    "step_index": index,
                    "start_s": start_s,
                    "duration_s": step.duration_s,
                    "kind": step.kind.as_str(),
                    "role": step.role.as_str(),
                    "target_kind": step.target_kind.as_str(),
                    "target_start": step.target_start,
                    "target_end": step.target_end,
                    "target_start_w": in_watts(step.target_start),
                    "target_end_w": in_watts(step.target_end),
                    "cadence_low": step.cadence_low,
                    "cadence_high": step.cadence_high,
                })
            })
            .collect();
        return out.json(&json!({
            "type": "workout",
            "key": chosen.key,
            "title": title,
            "zone": w.category.and_then(Category::code),
            "shape": shape.map(|s| s.as_str()),
            "structure": structure,
            "benchmark": benchmark,
            "level": level.map(|l| json!({
                "value": round1(l.value),
                "version": LEVEL_VERSION,
                "demand": l.demand,
                "hardest_s": l.hardest_s,
                "at_hardest": l.at_hardest,
                "peak": l.peak,
                "floor_pct": l.floor_pct,
                "at_floor_s": l.at_floor_s,
                "longest_at_floor_s": l.longest_at_floor_s,
                "above_ftp_s": l.above_ftp_s,
            })),
            "name": w.name,
            "description": w.description,
            "category": w.category.map(|c| c.as_str()),
            "origin": w.origin.as_str(),
            "workout_id": w.id().to_string(),
            "ftp_w": ftp,
            "duration_s": planned.duration_s,
            "planned_intensity": round(planned.intensity, 3),
            "planned_load": round(planned.load, 1),
            "steps": steps,
        }));
    }

    let name = w.name.as_deref().unwrap_or(&chosen.key);
    if title != name || structure.is_some() {
        let mut line = format!("{title}  {}", clock(planned.duration_s));
        if let Some(structure) = &structure {
            line.push_str(&format!("  {structure}"));
        }
        out.line(line)?;
    }
    out.line(format!("{name} ({})", chosen.key))?;
    if let Some(description) = &w.description {
        out.line(format!("  {description}"))?;
    }
    out.line(format!(
        "  category {}, origin {}",
        w.category.map_or("-", |c| c.as_str()),
        w.origin.as_str()
    ))?;
    if benchmark {
        out.line("  a benchmark: plain and steady, meant to be repeated at the same power")?;
    }
    if let Some(file) = &chosen.file {
        out.line(format!("  file {}", file.display()))?;
    }
    let at = ftp.map_or_else(
        || "with no FTP set".to_owned(),
        |ftp| format!("at FTP {ftp} W"),
    );
    out.line(format!(
        "  {} in {} steps, planned intensity {}, load {}, {at}",
        clock(planned.duration_s),
        w.steps.len(),
        planned.intensity.map_or("-".into(), |i| format!("{i:.2}")),
        planned.load.map_or("-".into(), |l| format!("{l:.0}")),
    ))?;
    for line in why(w, level, ftp) {
        out.line(format!("  {line}"))?;
    }
    out.line("")?;
    out.line(format!(
        "{:>4}  {:>7}  {:>8}  {:<8}  {:<6}  target",
        "step", "start", "duration", "role", "kind"
    ))?;
    for (index, start_s, step) in steps {
        out.line(format!(
            "{:>4}  {:>7}  {:>8}  {:<8}  {:<6}  {}",
            index + 1,
            clock(start_s),
            clock(step.duration_s),
            step.role.as_str(),
            step.kind.as_str(),
            target_text(step, scaling),
        ))?;
    }
    Ok(())
}

/// Why the level is what it is, in two or three plain lines; or why there
/// is none.
fn why(w: &Workout, level: Option<Level>, ftp: Option<u32>) -> Vec<String> {
    let Some(level) = level else {
        return match w.category {
            Some(c) if takeapull_core::workout::LEVEL_ZONES.contains(&c) && ftp.is_none() => {
                vec!["No level: targets in watts need an FTP.".to_owned()]
            }
            _ => Vec::new(),
        };
    };
    let pct = |v: f64| format!("{:.0} %", v * 100.0);
    let above = if level.above_ftp_s == 0 {
        "none above FTP".to_owned()
    } else {
        format!("{} above FTP", clock(level.above_ftp_s))
    };
    vec![
        format!(
            "Level {:.1}: {} at or above {} % of FTP, the longest block {}; {above}.",
            level.value,
            clock(level.at_floor_s),
            level.floor_pct,
            clock(level.longest_at_floor_s),
        ),
        format!(
            "Hardest at {}, at {} of a reference rider's limit: lasting fatigue {}, strain {}, reserve used {}.",
            clock(level.hardest_s + 1),
            pct(level.demand),
            pct(level.at_hardest.wear),
            pct(level.at_hardest.strain),
            pct(level.at_hardest.reserve),
        ),
        format!(
            "Peaks: strain {}, reserve used {}. Easy riding clears strain and refills the reserve; lasting fatigue stays. Formula {LEVEL_VERSION}.",
            pct(level.peak.strain),
            pct(level.peak.reserve),
        ),
    ]
}

/// `50 → 75 % FTP (125 → 188 W)`, `95 % FTP (238 W)`, `200 W`, `free`.
fn target_text(step: &Step, scaling: Option<Scaling>) -> String {
    let (Some(start), Some(end)) = (step.target_start, step.target_end) else {
        return step.kind.as_str().to_owned();
    };
    let span = |a: f64, b: f64, unit: &str| {
        if a == b {
            format!("{} {unit}", trim(a))
        } else {
            format!("{} → {} {unit}", trim(a), trim(b))
        }
    };
    let unit = match step.target_kind {
        TargetKind::PctFtp => "% FTP",
        TargetKind::Watts => "W",
        TargetKind::PctMaxHr => "% max HR",
        TargetKind::Rpe => "RPE",
        TargetKind::Slope => "% slope",
        TargetKind::Resistance => "% resistance",
        TargetKind::None => "",
        TargetKind::Later(own) => own,
    };
    let mut text = span(start, end, unit);
    if step.target_kind == TargetKind::PctFtp
        && let Some(scaling) = scaling
        && let (Some(a), Some(b)) = (
            scaling.power_w(step.target_kind, start),
            scaling.power_w(step.target_kind, end),
        )
    {
        text.push_str(&format!(" ({})", span(a.round(), b.round(), "W")));
    }
    if let (Some(low), Some(high)) = (step.cadence_low, step.cadence_high) {
        if low == high {
            text.push_str(&format!(", {low} rpm"));
        } else {
            text.push_str(&format!(", {low}–{high} rpm"));
        }
    }
    text
}

/// A number without a needless fraction.
fn trim(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{value:.0}")
    } else {
        format!("{value}")
    }
}

/// `m:ss`, or `h:mm:ss` from an hour.
pub fn clock(seconds: u32) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use takeapull_core::workout::{Origin, StepRole};

    use super::*;

    #[test]
    fn targets_read_as_text() {
        let ramp = Step::ramp(StepRole::Warmup, 600, TargetKind::PctFtp, 50.0, 75.0);
        assert_eq!(target_text(&ramp, None), "50 → 75 % FTP");
        assert_eq!(
            target_text(&ramp, Some(Scaling::new(250))),
            "50 → 75 % FTP (125 → 188 W)"
        );
        let steady =
            Step::steady(StepRole::Work, 60, TargetKind::Watts, 200.0).with_cadence(90, 90);
        assert_eq!(
            target_text(&steady, Some(Scaling::new(250))),
            "200 W, 90 rpm"
        );
        assert_eq!(target_text(&Step::free(StepRole::Work, 60), None), "free");
        let half = Step::steady(StepRole::Work, 60, TargetKind::PctFtp, 88.5);
        assert_eq!(
            target_text(&half, Some(Scaling::new(200))),
            "88.5 % FTP (177 W)"
        );
    }

    #[test]
    fn planned_metrics_without_an_ftp() {
        let mut pct = Workout::new(Origin::UserCreated);
        pct.push(Step::steady(StepRole::Work, 600, TargetKind::PctFtp, 80.0));
        let intensity = planned(&pct, None).intensity.unwrap();
        assert!((intensity - 0.8).abs() < 1e-9, "{intensity}");
        assert_eq!(
            planned(&pct, Some(300)).intensity,
            planned(&pct, None).intensity
        );

        let mut watts = Workout::new(Origin::ImportedErg);
        watts.push(Step::steady(StepRole::Work, 600, TargetKind::Watts, 200.0));
        assert_eq!(planned(&watts, None).intensity, None);
        assert_eq!(planned(&watts, None).duration_s, 600);
        let intensity = planned(&watts, Some(250)).intensity.unwrap();
        assert!((intensity - 0.8).abs() < 1e-9, "{intensity}");
    }

    #[test]
    fn clock_shows_hours_when_there_are_some() {
        assert_eq!(clock(0), "0:00");
        assert_eq!(clock(754), "12:34");
        assert_eq!(clock(4260), "1:11:00");
    }
}
