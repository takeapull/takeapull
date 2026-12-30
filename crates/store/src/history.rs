//! The sessions that are over, by the day they were ridden on.
//!
//! The name of a session directory begins with its start in UTC, so a
//! calendar opens the files of the days it shows and no others, however
//! many there are.

use std::fs;
use std::io;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use chrono::{Days, NaiveDate};
use takeapull_core::session::{Event, Sample, Session, SessionSummary};

use crate::sink::{make_dir, to_json};
use crate::summary::write_summary;
use crate::{
    EVENTS_FILE, KEPT_FROM_S, SESSION_FILE, STREAM_FILE, Store, read_session_json, write_atomic,
};

impl Store {
    /// The rides of these days, by the rider's own calendar, oldest first:
    /// the sessions that are over and have [`KEPT_FROM_S`] seconds of
    /// riding. One that cannot be read or does not say its day is passed
    /// over.
    pub fn sessions_on(
        &self,
        days: RangeInclusive<NaiveDate>,
    ) -> io::Result<Vec<(PathBuf, NaiveDate, Session)>> {
        // The rider's day begins up to 14 hours before or 12 after that of
        // the name.
        let from = days.start().checked_sub_days(Days::new(1));
        let to = days.end().checked_add_days(Days::new(1));
        let near = |dir: &PathBuf| {
            let day = day_of_name(dir);
            day.is_some_and(|day| from.is_none_or(|d| d <= day) && to.is_none_or(|d| day <= d))
        };
        let dirs = self.session_dirs()?.into_iter().filter(near);
        let sessions = dirs.filter_map(|dir| {
            let session = read_session_json(&dir).ok()?;
            let day = session.date.as_deref()?.parse().ok()?;
            (is_ride(&session) && days.contains(&day)).then_some((dir, day, session))
        });
        Ok(sessions.collect())
    }

    /// The day of the first ride.
    pub fn first_day(&self) -> io::Result<Option<NaiveDate>> {
        let first = self.session_dirs()?.into_iter().find_map(|dir| {
            let session = read_session_json(&dir).ok()?;
            let ride = is_ride(&session);
            session.date?.parse().ok().filter(|_| ride)
        });
        Ok(first)
    }

    /// Writes a whole session at once, one that was not recorded a second
    /// at a time. Returns its directory, a new one in any case.
    /// `session.json` comes last: until then there is no session, and what
    /// is there of one that cannot be written is removed.
    pub fn add_session(
        &self,
        session: &Session,
        samples: &[Sample],
        events: &[Event],
    ) -> io::Result<PathBuf> {
        let dir = make_dir(&self.sessions_dir(), session)?;
        let written = write_session(&dir, session, samples, events);
        if written.is_err() {
            let _ = fs::remove_dir_all(&dir);
        }
        written.map(|()| dir)
    }
}

/// Whether a session is over and more than a trial.
pub(crate) fn is_ride(session: &Session) -> bool {
    session.is_finished() && session.riding_s() >= Some(KEPT_FROM_S)
}

fn write_session(
    dir: &Path,
    session: &Session,
    samples: &[Sample],
    events: &[Event],
) -> io::Result<()> {
    let rows = samples.iter().map(Sample::to_csv);
    let rows: Vec<_> = std::iter::once(Sample::csv_header()).chain(rows).collect();
    fs::write(dir.join(STREAM_FILE), rows.join("\n") + "\n")?;
    let mut lines = Vec::new();
    for event in events {
        serde_json::to_writer(&mut lines, event).map_err(io::Error::other)?;
        lines.push(b'\n');
    }
    fs::write(dir.join(EVENTS_FILE), lines)?;
    write_summary(dir, &SessionSummary::from_rows(session.ftp_used_w, samples))?;
    write_atomic(&dir.join(SESSION_FILE), &to_json(session)?)
}

/// The day in the name of a session directory, in UTC:
/// `20261210T170000Z-1b4e28ba`. `None` for a session without a start time.
fn day_of_name(dir: &Path) -> Option<NaiveDate> {
    let name = dir.file_name()?.to_str()?;
    let (day, _) = name.split_once('T')?;
    NaiveDate::parse_from_str(day, "%Y%m%d").ok()
}
