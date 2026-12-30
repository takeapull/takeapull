//! The data directory: where settings, workouts and sessions are kept.

use std::path::PathBuf;

use anyhow::{Context, anyhow};
use clap::Args;
use takeapull_ride::Kept;
use takeapull_store::Store;

use crate::output::note;
use crate::workout::clock;

#[derive(Args)]
pub struct DataDirArgs {
    /// Where settings, workouts and sessions are kept. Default: the
    /// platform's data directory. A ride on the simulator goes into one of
    /// its own.
    #[arg(long, value_name = "DIR")]
    pub data_dir: Option<PathBuf>,
}

impl DataDirArgs {
    /// Opens the store, creating the directory if needed.
    pub fn open(&self) -> anyhow::Result<Store> {
        open(self.or(takeapull_store::default_data_dir)?)
    }

    /// For a ride on the simulator: the rider's settings and workouts, which
    /// are only read, and where the ride goes. Without a directory on the
    /// command line that is not among what somebody has really ridden.
    pub fn open_simulator(&self) -> anyhow::Result<(Store, Store)> {
        let own = Store::at(self.or(takeapull_store::default_data_dir)?);
        Ok((own, open(self.or(takeapull_store::simulator_data_dir)?)?))
    }

    /// Where it is written down which trainer may still brake, for a command that
    /// needs nothing else of the directory. It makes none before it has to.
    pub fn doubts(&self) -> Kept {
        let dir = self.or(takeapull_store::default_data_dir).ok()?;
        Some(Box::new(Store::at(dir).doubts(false)))
    }

    fn or(&self, usual: fn() -> Option<PathBuf>) -> anyhow::Result<PathBuf> {
        let dir = self.data_dir.clone().or_else(usual);
        dir.ok_or_else(|| anyhow!("no data directory on this system; pass --data-dir"))
    }
}

fn open(dir: PathBuf) -> anyhow::Result<Store> {
    Store::open(&dir).with_context(|| format!("cannot open the store in {}", dir.display()))
}

/// Closes the sessions a crash left open, and says so.
pub fn recover(store: &Store) -> anyhow::Result<()> {
    let recovery = store
        .recover()
        .context("cannot look for unfinished sessions")?;
    for closed in &recovery.closed {
        note(format!(
            "Closed a session cut off by a crash ({} recorded): {}",
            clock(closed.session.elapsed_s.unwrap_or(0)),
            closed.dir.display()
        ));
        if closed.lines_unreadable > 0 {
            note(format!(
                "  lines of it that could not be read and are left out of its figures: {}",
                closed.lines_unreadable
            ));
        }
    }
    for (dir, error) in &recovery.failed {
        note(format!(
            "warning: cannot close the unfinished session {}: {error}",
            dir.display()
        ));
    }
    Ok(())
}
