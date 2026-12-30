//! `takeapull export`: a recorded session as a FIT activity file.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, anyhow, bail};
use clap::Args;
use takeapull_formats::fit::{self, Ride};
use takeapull_store::{FIT_FILE, SIMULATED_FIT_FILE};

use crate::data::{self, DataDirArgs};
use crate::output::print_line;
use crate::sessions;

#[derive(Args)]
pub struct ExportArgs {
    /// The session: `last`, its name as `takeapull sessions` shows it, a
    /// part of the name that only it has, or the path of its directory.
    session: String,
    /// Where to write the FIT file. Default: `activity.fit` in the
    /// session's directory. Given a directory, the file is named after the
    /// session. A ride on the simulator gets `-simulated` before `.fit`.
    #[arg(long, value_name = "FILE")]
    out: Option<PathBuf>,
    #[command(flatten)]
    data: DataDirArgs,
}

pub fn run(args: ExportArgs) -> anyhow::Result<()> {
    let store = args.data.open()?;
    data::recover(&store)?;
    let dir = sessions::find(&store, &args.session)?;
    let written = write_fit(&dir, args.out.as_deref())?;
    print_line(written.describe());
    Ok(())
}

/// A FIT file written.
pub struct Written {
    pub path: PathBuf,
    pub laps: usize,
    pub pauses: usize,
}

impl Written {
    pub fn describe(&self) -> String {
        format!(
            "FIT file written to {} ({} laps, {} pauses)",
            self.path.display(),
            self.laps,
            self.pauses
        )
    }
}

/// Writes the session in `dir` as a FIT file: to `out`, or to
/// `activity.fit` in `dir`, `activity-simulated.fit` for a ride on the
/// simulator. Records come from the stream, one lap per
/// workout step from the step index, and pauses from the events. Says how
/// many lines could not be read and are missing from it.
pub fn write_fit(dir: &Path, out: Option<&Path>) -> anyhow::Result<Written> {
    let (files, left_out) = takeapull_store::read_session_counted(dir)
        .with_context(|| format!("cannot read the session in {}", dir.display()))?;
    if !files.session.is_finished() {
        bail!(
            "the session in {} has not ended: it is still being recorded",
            dir.display()
        );
    }
    let start = files
        .start_time()
        .ok_or_else(|| anyhow!("the session in {} has no start time", dir.display()))?;
    let mut ride =
        Ride::from_recording(&files.session.source, start, &files.samples, &files.events)
            .ok_or_else(|| anyhow!("the session in {} recorded no second", dir.display()))?;
    ride.rr = takeapull_store::read_rr(dir)
        .with_context(|| format!("cannot read the session in {}", dir.display()))?;
    let bytes = fit::encode(&ride)
        .with_context(|| format!("cannot write the session in {} as FIT", dir.display()))?;
    let path = match out {
        None if ride.simulated => dir.join(SIMULATED_FIT_FILE),
        None => dir.join(FIT_FILE),
        Some(out) if out.is_dir() => {
            let name = dir
                .file_name()
                .map_or_else(|| "session".into(), |n| n.to_string_lossy().into_owned());
            let mark = if ride.simulated { "-simulated" } else { "" };
            out.join(format!("{name}{mark}.fit"))
        }
        Some(out) => out.to_path_buf(),
    };
    fs::write(&path, bytes).with_context(|| format!("cannot write {}", path.display()))?;
    sessions::warn_left_out(dir, left_out);
    Ok(Written {
        path,
        laps: ride.laps.iter().filter(|l| l.duration_s > 0).count(),
        pauses: ride.pauses.len(),
    })
}
