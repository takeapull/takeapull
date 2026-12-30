//! Closing sessions that a crash left open.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use takeapull_core::session::{EndReason, Event, EventType, Sample, Session, SessionTotals};

use crate::read::{Lines, event_lines, has_flag, read_session_json, rr_lines, stream_lines};
use crate::rewrite::rewrite;
use crate::summary::write_summary;
use crate::{EVENTS_FILE, LOCK_FILE, RR_FILE, SESSION_FILE, STREAM_FILE, Store, UNREADABLE_ROWS};

/// A session closed by [`Store::recover`].
#[derive(Debug, Clone, PartialEq)]
pub struct Recovered {
    pub dir: PathBuf,
    /// The session as now written, with its end.
    pub session: Session,
    /// Last lines that the crash cut short, without their line feed, and
    /// that were removed: at most one from the stream, one from the events
    /// and one from the beat-to-beat intervals.
    pub lines_dropped: usize,
    /// Whole lines of the stream and the events that could not be read.
    /// They are still in the files; they are left out of the totals, and
    /// the session is flagged [`UNREADABLE_ROWS`].
    pub lines_unreadable: usize,
}

/// What [`Store::recover`] did.
#[derive(Debug, Default)]
pub struct Recovery {
    pub closed: Vec<Recovered>,
    /// Session directories that could not be closed, and why. They are
    /// left as they are.
    pub failed: Vec<(PathBuf, io::Error)>,
}

impl Store {
    /// Closes every session that a crash left open, from its stream and
    /// its events. Such a session still has its lock file, has no end in
    /// its `session.json` and is not being recorded right now.
    ///
    /// Nothing that was written whole is removed. A last line that the
    /// crash cut short is cut off. A line that cannot be read and has lines
    /// after it stays where it is and is left out of the totals, and the
    /// session is flagged [`UNREADABLE_ROWS`]. The session ends with
    /// `app_closed` unless a `stop` event was already written.
    ///
    /// A session closed here gets its `summary.json` as well, from the
    /// rows that could be read: the same summary the recorder would have
    /// written at the end of those rows.
    ///
    /// One broken directory does not stop the others from being closed.
    ///
    /// A finished session costs one look for its lock file: none of its
    /// files is opened, however many there are. The newest session is the
    /// exception. It is the one a crash cuts off, so its `session.json` is
    /// read even when its lock file is gone.
    pub fn recover(&self) -> io::Result<Recovery> {
        self.recover_from(0)
    }

    /// The same for the sessions with at least `least_s` seconds of riding.
    /// Nothing at all is written into a shorter one or removed from it.
    pub fn recover_from(&self, least_s: u32) -> io::Result<Recovery> {
        let mut recovery = Recovery::default();
        let dirs = self.session_dirs()?;
        let newest = dirs.last().cloned();
        for dir in dirs {
            let lost = newest.as_ref() == Some(&dir);
            match recover_dir(&dir, lost, least_s) {
                Ok(Some(closed)) => recovery.closed.push(closed),
                Ok(None) => {}
                Err(error) => recovery.failed.push((dir, error)),
            }
        }
        Ok(recovery)
    }

    /// Closes the session in `dir`, and no other. `None` when there is
    /// nothing to close.
    pub fn recover_session(&self, dir: &Path) -> io::Result<Option<Recovered>> {
        recover_dir(dir, false, 0)
    }
}

/// Gives a session that has no end and no lock file its lock file back, so
/// that it is closed like any other. The recorder never leaves a session
/// that way; a copy or a backup that skips hidden files does. Whether it is
/// there now.
fn restore_lock(dir: &Path, least_s: u32) -> bool {
    let open = |own: &Session| !own.is_finished();
    let Some(session) = read_session_json(dir).ok().filter(open) else {
        return false;
    };
    let long = Left::read(dir, &session).is_ok_and(|own| own.riding_s() >= least_s);
    long && File::create(dir.join(LOCK_FILE)).is_ok()
}

/// `lost`: also when its lock file is not there.
fn recover_dir(dir: &Path, lost: bool, least_s: u32) -> io::Result<Option<Recovered>> {
    // The lock file is made before anything else and removed last, so a
    // directory without one holds nothing to close.
    let lock_path = dir.join(LOCK_FILE);
    if !lock_path.exists() && !(lost && restore_lock(dir, least_s)) {
        return Ok(None);
    }
    let _lock = match File::options().write(true).open(&lock_path) {
        Ok(lock) => match lock.try_lock() {
            Ok(()) => Some(lock),
            // Another copy of the app is recording it, or closing it.
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(_)) => None,
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => None,
    };
    let session_path = dir.join(SESSION_FILE);
    let mut session: Session = match fs::read(&session_path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?,
        // Cut off before its first write: nothing to close.
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if session.riding_s().is_some_and(|own| own < least_s) {
        return Ok(None);
    }
    if session.is_finished() {
        // The end was written and the lock outlived it, as it can when the
        // power goes right after. It has nothing left to guard.
        let _ = fs::remove_file(&lock_path);
        return Ok(None);
    }

    let left = Left::read(dir, &session)?;
    if left.riding_s() < least_s {
        return Ok(None);
    }
    let stream_path = dir.join(STREAM_FILE);
    let events_path = dir.join(EVENTS_FILE);
    let stream_cut = left.stream.cut(&stream_path)?;
    let events_cut = left.events.cut(&events_path)?;
    // Beside the ride itself: what is wrong with it does not keep the ride open.
    let rr_path = dir.join(RR_FILE);
    let rr = LeftLines::read(&rr_path, rr_lines);
    let rr_cut = rr.and_then(|own| own.cut(&rr_path)).unwrap_or(false);
    let (stream, events, totals) = (left.stream.lines, left.events.lines, left.totals);
    if stream.complete_len == 0 {
        // Not even the header was written whole.
        let header = format!("{}\n", Sample::csv_header());
        append(&stream_path, header.as_bytes())?;
    }

    let stopped = events
        .items
        .iter()
        .find(|e| e.kind == EventType::Stop)
        .and_then(|e| e.reference.as_deref().map(EndReason::read));
    let reason = match stopped {
        Some(reason) => reason,
        None => {
            let last = stream.items.last().map_or(0, |s| s.t_s);
            let stop = Event::stop(last, EndReason::AppClosed);
            let mut line = serde_json::to_vec(&stop).map_err(io::Error::other)?;
            line.push(b'\n');
            append(&events_path, &line)?;
            EndReason::AppClosed
        }
    };
    totals.finish(&mut session, reason, reason == EndReason::Completed);
    let lines_unreadable = stream.unreadable.len() + events.unreadable.len();
    if lines_unreadable > 0 && !has_flag(&session, UNREADABLE_ROWS) {
        session
            .quality_flags
            .get_or_insert_default()
            .push(UNREADABLE_ROWS.to_owned());
    }
    // Before the end is written, as the recorder does. The summary is
    // derived from the rows just read: when it cannot be written, the
    // session still closes, and the summary is made the first time it is
    // asked for.
    let _ = write_summary(dir, totals.summary());
    rewrite(&session_path, &session, 1)?;
    let _ = fs::remove_file(&lock_path);
    Ok(Some(Recovered {
        dir: dir.to_path_buf(),
        session,
        lines_dropped: [stream_cut, events_cut, rr_cut]
            .map(usize::from)
            .iter()
            .sum(),
        lines_unreadable,
    }))
}

/// What a crash has left of a session, read and not changed.
struct Left {
    stream: LeftLines<Sample>,
    events: LeftLines<Event>,
    totals: SessionTotals,
}

/// The lines of one of its files.
struct LeftLines<T> {
    lines: Lines<T>,
    /// The last one has no line feed: the crash interrupted its write.
    half: bool,
}

impl Left {
    fn read(dir: &Path, session: &Session) -> io::Result<Self> {
        let stream = LeftLines::read(&dir.join(STREAM_FILE), stream_lines)?;
        let events = LeftLines::read(&dir.join(EVENTS_FILE), event_lines)?;
        // With the FTP of the ride, so that the summary has its load.
        let mut totals = session
            .ftp_used_w
            .map_or_else(SessionTotals::new, SessionTotals::for_ftp);
        for sample in &stream.lines.items {
            totals.push_sample(sample);
        }
        for event in &events.lines.items {
            totals.push_event(event);
        }
        Ok(Self {
            stream,
            events,
            totals,
        })
    }

    fn riding_s(&self) -> u32 {
        self.totals.elapsed_s() - self.totals.pause_total_s()
    }
}

impl<T> LeftLines<T> {
    fn read(path: &Path, parse: fn(&[u8]) -> Lines<T>) -> io::Result<Self> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e),
        };
        let lines = parse(&bytes);
        let half = lines.complete_len < bytes.len();
        Ok(Self { lines, half })
    }

    /// Cuts off the half line, if there is one. Nothing else in the file is
    /// touched. Whether it was there.
    fn cut(&self, path: &Path) -> io::Result<bool> {
        if self.half {
            let file = OpenOptions::new().write(true).open(path)?;
            file.set_len(self.lines.complete_len as u64)?;
            file.sync_all()?;
        }
        Ok(self.half)
    }
}

fn append(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}
