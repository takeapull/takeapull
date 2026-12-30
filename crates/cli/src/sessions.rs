//! `takeapull sessions`: the recorded sessions, oldest first, and how a
//! command picks one.
//!
//! The list is made from each session's `session.json` and its summary,
//! never from its stream: a session without a summary, recorded by an
//! earlier build, gets one the first time it is listed.

use std::path::{Path, PathBuf};

use anyhow::{Context, anyhow, bail};
use clap::Args;
use serde_json::json;
use takeapull_core::session::{Session, SessionSummary};
use takeapull_store::{
    Library, SESSION_FILE, Store, UNREADABLE_ROWS, read_session_json, summary_counted,
};

use crate::data::{self, DataDirArgs};
use crate::output::{Output, OutputArgs, note};
use crate::workout::clock;

#[derive(Args)]
pub struct SessionsArgs {
    #[command(flatten)]
    data: DataDirArgs,
    #[command(flatten)]
    output: OutputArgs,
}

pub fn run(args: SessionsArgs) -> anyhow::Result<()> {
    let store = args.data.open()?;
    data::recover(&store)?;
    // Only for the names of imported workouts, which sessions do not keep.
    let library = store.library().ok();
    let mut out = Output::new(args.output.out.as_deref())?;
    let json = args.output.json;
    let dirs = store.session_dirs().context("cannot list the sessions")?;
    if !json {
        if dirs.is_empty() {
            out.line("No sessions yet.")?;
            return out.finish();
        }
        out.line(format!(
            "{:<26}  {:<16}  {:<20}  {:>8}  {:>9}  {:>7}  {:>8}  {:>4}  {:<14}  source",
            "session",
            "start",
            "workout",
            "duration",
            "completed",
            "average",
            "weighted",
            "load",
            "end"
        ))?;
    }
    let round = |v: Option<f64>, places: i32| {
        let f = 10f64.powi(places);
        v.map(|v| (v * f).round() / f)
    };
    let watts = |w: Option<f64>| w.map_or("-".into(), |w| format!("{w:.0} W"));
    // Every session listed, folded into one.
    let mut total = SessionSummary::empty();
    for dir in &dirs {
        let session = match read_session_json(dir) {
            Ok(session) => session,
            Err(err) => {
                note(format!("warning: cannot read {}: {err}", dir.display()));
                continue;
            }
        };
        // The session is listed without its figures when they cannot be
        // had: the stream is only read to make a summary that is missing.
        let summary = summary_counted(dir, &session)
            .inspect_err(|err| note(format!("warning: no summary of {}: {err}", dir.display())))
            .ok()
            .map(|(summary, left_out)| {
                warn_left_out(dir, left_out);
                summary
            });
        if let Some(summary) = &summary {
            total.merge(summary);
        }
        let of = |get: fn(&SessionSummary) -> Option<f64>| summary.as_ref().and_then(get);
        let name = dir_name(dir);
        let workout = workout_name(&session, library.as_ref());
        let end = session.end_reason.map_or("-", |r| r.as_str());
        // Closed after a crash that damaged it: its figures are of the
        // rows that could be read.
        let unreadable = session
            .quality_flags
            .iter()
            .flatten()
            .any(|flag| flag == UNREADABLE_ROWS);
        if json {
            out.json(&json!({
                "type": "session",
                "session": name,
                "dir": dir,
                "session_id": session.session_id,
                "started_at": session.started_at,
                "workout": workout,
                "workout_id": session.workout_id.map(|id| id.to_string()),
                "elapsed_s": session.elapsed_s,
                "completion_fraction": session.completion_fraction,
                "completed": session.completed,
                "end_reason": session.end_reason.map(|r| r.as_str()),
                "source": session.source.as_str(),
                "quality_flags": session.quality_flags,
                "riding_s": summary.as_ref().map(|s| s.riding_s),
                "work_kj": round(summary.as_ref().map(SessionSummary::work_kj), 1),
                "average_power_w": round(of(SessionSummary::average_power_w), 1),
                "max_power_w": of(|s| s.max_power_w().map(f64::from)),
                "weighted_power_w": round(of(SessionSummary::weighted_power_w), 1),
                "intensity": round(of(SessionSummary::intensity), 3),
                "load": round(of(|s| s.load), 1),
                "average_hr_bpm": round(of(SessionSummary::average_hr_bpm), 1),
            }))?;
        } else {
            out.line(format!(
                "{:<26}  {:<16}  {:<20}  {:>8}  {:>9}  {:>7}  {:>8}  {:>4}  {:<14}  {}{}",
                name,
                local_start(&session),
                workout,
                clock(session.elapsed_s.unwrap_or(0)),
                session
                    .completion_fraction
                    .map_or("-".into(), |f| format!("{:.0} %", f * 100.0)),
                watts(of(SessionSummary::average_power_w)),
                watts(of(SessionSummary::weighted_power_w)),
                of(|s| s.load).map_or("-".into(), |l| format!("{l:.0}")),
                end,
                session.source.as_str(),
                if unreadable {
                    "  (unreadable rows left out)"
                } else {
                    ""
                },
            ))?;
        }
    }
    if !json && total.sessions > 0 {
        out.line(total_line(&total))?;
    }
    out.finish()
}

/// All the sessions listed as one line: their summaries merged.
fn total_line(total: &SessionSummary) -> String {
    format!(
        "{} sessions: {} riding, {:.0} kJ, load {}",
        total.sessions,
        clock(u32::try_from(total.riding_s).unwrap_or(u32::MAX)),
        total.work_kj(),
        total.load.map_or("-".into(), |l| format!("{l:.0}")),
    )
}

/// The session a rider means: `last`, the path of a session directory,
/// its name as `takeapull sessions` shows it, or a part of that name that
/// only one session has.
pub fn find(store: &Store, query: &str) -> anyhow::Result<PathBuf> {
    let path = Path::new(query);
    if path.join(SESSION_FILE).is_file() {
        return Ok(path.to_path_buf());
    }
    let dirs = store.session_dirs().context("cannot list the sessions")?;
    if query == "last" {
        return dirs
            .last()
            .cloned()
            .ok_or_else(|| anyhow!("no sessions yet"));
    }
    if let Some(dir) = dirs.iter().find(|d| dir_name(d) == query) {
        return Ok(dir.clone());
    }
    let needle = query.to_lowercase();
    let found: Vec<&PathBuf> = dirs
        .iter()
        .filter(|d| !needle.is_empty() && dir_name(d).to_lowercase().contains(&needle))
        .collect();
    match found.as_slice() {
        [one] => Ok((*one).clone()),
        [] => bail!("no session matches {query:?}; `takeapull sessions` lists them"),
        many => bail!(
            "{query:?} could be any of: {}",
            many.iter()
                .map(|d| dir_name(d))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// Says how many lines of the session in `dir` are missing from what was
/// made of it, if any are.
pub fn warn_left_out(dir: &Path, lines: usize) {
    if lines > 0 {
        note(format!(
            "warning: {lines} {} of {} could not be read and {} left out",
            if lines == 1 { "line" } else { "lines" },
            dir.display(),
            if lines == 1 { "is" } else { "are" },
        ));
    }
}

fn dir_name(dir: &Path) -> String {
    dir.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The name of the workout ridden: the one recorded for an open-library
/// workout, else the name in this library, else its category, else the
/// start of its id.
fn workout_name(session: &Session, library: Option<&Library>) -> String {
    let record = session.workout.as_ref();
    record
        .and_then(|w| w.name.clone())
        .or_else(|| {
            let id = session.workout_id.as_ref()?;
            Some(library?.by_id(id)?.name().to_owned())
        })
        .or_else(|| record?.category.map(|c| c.as_str().to_owned()))
        .or_else(|| {
            let id = session.workout_id?.to_string();
            Some(format!("workout {}", id.get(..8).unwrap_or(&id)))
        })
        .unwrap_or_else(|| "-".into())
}

/// The start in local time, to the minute.
fn local_start(session: &Session) -> String {
    session
        .started_at
        .as_deref()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map_or("-".into(), |t| {
            t.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
}
