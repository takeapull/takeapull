//! Local storage for Take a Pull: workouts, sessions and settings as plain
//! files in the platform data directory.
//!
//! - `settings.json`: the rider's [`Settings`]: FTP, maximum heart rate
//!   and the remembered devices.
//! - `workouts/`: the rider's imported workout files, which with the
//!   open library built into the app make the [`Library`].
//! - `schedule.json`: the [`Schedule`], the workouts put on days to come.
//! - `sessions/`: one directory a session.
//! - `Rides/`: a FIT file a ride, for the rider: see [`Copy`].
//! - `newer.json`: when the desktop app last looked for a newer version of
//!   itself, and what it found: see [`Newer`].
//! - `doubt.json`: the trainers that have not confirmed that they let go, and
//!   those that have a load now, only as long as there are any: see
//!   [`DoubtFile`].
//! - `doubt.lock`: locked by every program that has a load on a trainer.
//! - `app.lock`: locked by the app that uses the directory: see [`Claim`].
//!
//! Each session directory holds the three files that `docs/dataset.md`
//! describes:
//!
//! - `session.json`: the session, written at the start and again at the end;
//! - `stream.csv`: one row a second, appended as it comes;
//! - `events.jsonl`: one event a line, the same way.
//!
//! and a fourth that is derived from them:
//!
//! - `summary.json`: what the rows add up to, written at the end and made
//!   again from `stream.csv` whenever it is missing or out of date: see
//!   [`summary_of`].
//!
//! Two more are there once there is something to say: `survey_post.json`,
//! what the rider answers after the ride, see [`SurveyPost`], and
//! `copy.json`, the name of the FIT file in `Rides/`, or that it is still
//! to be made.
//!
//! How much a crash can cost is set by [`FileSink`]: a crash of the app at
//! most the second in progress, a power cut at most the last
//! [`SYNC_EVERY_ROWS`] seconds.
//!
//! A session that a crash cut off has no end in `session.json` and still
//! has its `.lock` file. The next start closes it from the other two
//! files: see [`Store::recover`]. [`read_session`] reads a session back, to
//! export it; a list or a history reads `session.json` and the summary,
//! never the stream.
//!
//! Nothing in a session names a device: what is written is what the engine
//! records, and the engine records no device names, ids or serials. The
//! ids of the remembered devices live in the settings only, and that of a trainer
//! in `doubt.json` as long as it has a load.

mod check;
mod claim;
mod copy;
mod doubt;
mod history;
mod imported;
mod library;
mod name;
mod newer;
mod read;
pub mod recorder;
mod recover;
mod rewrite;
mod schedule;
mod settings;
mod sink;
mod summary;
mod survey;
mod twin;

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub use claim::{APP_LOCK_FILE, Claim};
pub use copy::{COPIES_DIR, COPY_FILE, Copy, file_name};
pub use doubt::{DOUBT_FILE, DoubtFile, HELD_LOCK_FILE};
pub use imported::{AddError, load_workout, own_workout};
pub use library::{
    Library, LibraryWorkout, LookupError, Shelf, WORKOUTS_DIR, open_library_workouts, parse_key,
    recognise, structure_slug,
};
pub use name::{ShownName, shown_name};
pub use newer::{NEWER_FILE, Newer};
pub use read::{
    SessionFiles, read_rr, read_session, read_session_counted, read_session_json, read_stream,
    start_time,
};
pub use recover::{Recovered, Recovery};
pub use schedule::{SCHEDULE_FILE, Schedule, Scheduled};
pub use settings::{
    FTP_GUESS_W, FTP_RANGE_W, Figure, KnownDevice, MAX_HR_RANGE_BPM, SETTINGS_FILE, Settings,
    WindowFrame,
};
pub use sink::{FileSink, SYNC_EVERY_ROWS, Synced, write_details, write_rr};
pub use summary::{read_summary, rebuild_summary, summary_counted, summary_of, write_summary};
pub use survey::{SURVEY_FILE, SurveyPost, read_survey, write_survey};

/// The folder of sessions under the data directory.
pub const SESSIONS_DIR: &str = "sessions";
pub const SESSION_FILE: &str = "session.json";
pub const STREAM_FILE: &str = "stream.csv";
pub const EVENTS_FILE: &str = "events.jsonl";
/// The beat-to-beat intervals. Only there if a heart-rate sensor sent some.
pub const RR_FILE: &str = "rr.csv";
/// The summary of the session: derived from the stream, and made again
/// from it when missing or out of date.
pub const SUMMARY_FILE: &str = "summary.json";
/// Made when a session starts and removed when it ends, so a session
/// directory that has one is unfinished. The recorder holds it locked while
/// it writes, so that recovery leaves a live session alone.
pub const LOCK_FILE: &str = ".lock";
/// The `quality_flags` value of a session closed after a crash with lines
/// in its stream or its events that could not be read. Those lines are
/// still in the files and are left out of everything made from them.
pub const UNREADABLE_ROWS: &str = "unreadable_rows";
/// The session as a FIT activity file, once exported: a copy for other
/// apps, made from the three files and never read back.
pub const FIT_FILE: &str = "activity.fit";
/// The same of a ride on the simulator.
pub const SIMULATED_FIT_FILE: &str = "activity-simulated.fit";

/// A session with fewer seconds of riding than this is no ride: somebody
/// has tried something. The app does not show it, see
/// [`Store::sessions_on`], and removes it only when its own window has just
/// recorded it, see [`Store::remove_session`]. The command line, a test
/// bench, keeps and lists every session.
pub const KEPT_FROM_S: u32 = 60;

/// The platform's data directory for the app: on macOS
/// `~/Library/Application Support/Take-a-Pull`, on Linux
/// `$XDG_DATA_HOME/takeapull`, on Windows `%APPDATA%\Take a Pull\data`.
/// `None` when the platform has no home directory.
pub fn default_data_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "Take a Pull").map(|d| d.data_dir().to_path_buf())
}

/// The same for rides on the simulator, beside the real one: nothing there
/// is mixed up with what somebody has ridden.
pub fn simulator_data_dir() -> Option<PathBuf> {
    let own = directories::ProjectDirs::from("", "", "Take a Pull Simulator");
    own.map(|d| d.data_dir().to_path_buf())
}

/// A new session id: random, derived from nothing.
pub fn new_session_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// The app's files under one data directory.
#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
}

impl Store {
    /// Opens the store at `root`, creating its folders if needed.
    pub fn open(root: impl Into<PathBuf>) -> io::Result<Self> {
        let store = Self::at(root);
        fs::create_dir_all(store.sessions_dir())?;
        Ok(store)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn sessions_dir(&self) -> PathBuf {
        self.root.join(SESSIONS_DIR)
    }

    /// A recorder for a new session in this store. Its directory is made
    /// when the session starts.
    pub fn session_sink(&self) -> FileSink {
        FileSink::new(self.sessions_dir())
    }

    /// The session directories, oldest first: their names start with the
    /// UTC start time. Of two with the same session, which a crash can
    /// leave, only the one with more rows: the other stays as it is.
    pub fn session_dirs(&self) -> io::Result<Vec<PathBuf>> {
        let mut dirs = Vec::new();
        for entry in fs::read_dir(self.sessions_dir())? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                dirs.push(entry.path());
            }
        }
        dirs.sort();
        Ok(twin::without_twins(dirs))
    }

    /// Removes the session in `dir`, a directory of this store.
    /// `session.json` goes first: from then on there is no session, even if
    /// the rest cannot be removed. Its copy in `Rides/` stays.
    pub fn remove_session(&self, dir: &Path) -> io::Result<()> {
        if dir.parent() != Some(&self.sessions_dir()) || dir.file_name().is_none() {
            return Err(io::Error::other("this is no session of the store"));
        }
        match fs::remove_file(dir.join(SESSION_FILE)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => fs::remove_dir_all(dir)?,
        }
        sync_dir(&self.sessions_dir());
        Ok(())
    }
}

/// Replaces `path` with `bytes` in one step: a reader sees the old file or
/// the new one, never half of one.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    {
        let mut file = File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    fs::rename(&tmp, path)?;
    // The rename itself is durable once the directory is.
    if let Some(dir) = path.parent() {
        sync_dir(dir);
    }
    Ok(())
}

/// Syncs a directory, and with it the names of the files made, renamed and
/// removed in it. Best effort: not every platform can sync a directory.
pub(crate) fn sync_dir(dir: &Path) {
    if let Ok(dir) = File::open(dir) {
        let _ = dir.sync_all();
    }
}
