//! `summary.json`: the summary of a session, beside its three files.
//!
//! The summary is derived data. Everything in it comes from the rows of
//! `stream.csv` and the `ftp_used_w` of `session.json`, so it is a cache
//! and never the only copy of anything. It is written when the session
//! ends: by the recorder, [`FileSink`], or by recovery when it closes a
//! session that a crash cut off, from the rows it could read. And it is
//! made again from the stream when it is missing, was written by a build
//! with another [`SUMMARY_VERSION`], or does not match the session it lies
//! beside. A session recorded before the file existed gets one the first
//! time it is asked for.
//!
//! [`FileSink`]: crate::FileSink
//!
//! What reads it, [`summary_of`], therefore never has to read a stream
//! twice: a history of a thousand sessions is a thousand small files.

use std::fs;
use std::io;
use std::path::Path;

use serde::Deserialize;
use takeapull_core::session::{SUMMARY_VERSION, Session, SessionSummary};

use crate::read::read_stream;
use crate::{SUMMARY_FILE, read_session_json, write_atomic};

/// Writes `summary.json` in the session directory `dir`, in one step.
pub fn write_summary(dir: &Path, summary: &SessionSummary) -> io::Result<()> {
    // On one line: the histograms are long rows of numbers.
    let mut json = serde_json::to_vec(summary).map_err(io::Error::other)?;
    json.push(b'\n');
    write_atomic(&dir.join(SUMMARY_FILE), &json)
}

/// The summary of the session in `dir`: see [`summary_of`].
pub fn read_summary(dir: &Path) -> io::Result<SessionSummary> {
    summary_of(dir, &read_session_json(dir)?)
}

/// The summary of the session in `dir`, whose `session.json` is `session`.
///
/// Read from `summary.json` when that file is there and is the summary of
/// this session as this build would make it. Otherwise made from
/// `stream.csv`, [`rebuild_summary`], and written for the next reader when
/// the session is over; a folder that cannot be written to still gets its
/// answer. The stream is read in the second case only. The summary of a
/// later version of the app is left where it is.
pub fn summary_of(dir: &Path, session: &Session) -> io::Result<SessionSummary> {
    summary_counted(dir, session).map(|(summary, _)| summary)
}

/// [`summary_of`], and how many rows are missing from it because their
/// lines in `stream.csv` cannot be read. None are missing from a summary
/// that was read from `summary.json`.
pub fn summary_counted(dir: &Path, session: &Session) -> io::Result<(SessionSummary, usize)> {
    if let Some(stored) = stored_summary(dir, session) {
        return Ok((stored, 0));
    }
    let (rows, left_out) = read_stream(dir, session)?;
    let summary = SessionSummary::from_rows(session.ftp_used_w, &rows);
    if session.is_finished() && !is_later(dir) {
        let _ = write_summary(dir, &summary);
    }
    Ok((summary, left_out))
}

/// The summary of a session from its `stream.csv`, as the engine made it
/// while the session was recorded: the same rows through the same code.
pub fn rebuild_summary(dir: &Path, session: &Session) -> io::Result<SessionSummary> {
    let (rows, _) = read_stream(dir, session)?;
    Ok(SessionSummary::from_rows(session.ftp_used_w, &rows))
}

/// Whether a later version of the app has written `summary.json`.
fn is_later(dir: &Path) -> bool {
    #[derive(Deserialize)]
    struct Version {
        version: u32,
    }
    let bytes = fs::read(dir.join(SUMMARY_FILE)).unwrap_or_default();
    serde_json::from_slice::<Version>(&bytes).is_ok_and(|own| own.version > SUMMARY_VERSION)
}

/// `summary.json`, when it can be trusted: written by this version, for a
/// session that is over, with as many rows and the same FTP as the session
/// says. A session still being recorded has no stored summary. The checks
/// against the session cost nothing and catch a summary that outlived its
/// rows, as when files are copied or restored one by one.
fn stored_summary(dir: &Path, session: &Session) -> Option<SessionSummary> {
    if !session.is_finished() {
        return None;
    }
    let bytes = fs::read(dir.join(SUMMARY_FILE)).ok()?;
    // A file of another shape does not parse: also made again.
    let summary: SessionSummary = serde_json::from_slice(&bytes).ok()?;
    let matches = summary.version == SUMMARY_VERSION
        && summary.sessions == 1
        && Some(summary.elapsed_s) == session.elapsed_s.map(u64::from)
        && summary.ftp_w == session.ftp_used_w.filter(|&ftp| ftp > 0);
    matches.then_some(summary)
}
