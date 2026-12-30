//! Reading a recorded session back from its directory.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use takeapull_core::session::{CsvError, Event, RrRow, Sample, Session};

use crate::{EVENTS_FILE, RR_FILE, SESSION_FILE, STREAM_FILE, UNREADABLE_ROWS};

/// A session and everything it recorded.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionFiles {
    pub dir: PathBuf,
    pub session: Session,
    /// The `stream` rows, one a second.
    pub samples: Vec<Sample>,
    pub events: Vec<Event>,
}

impl SessionFiles {
    /// When the session started, from `started_at`.
    pub fn start_time(&self) -> Option<SystemTime> {
        start_time(&self.session)
    }
}

/// When a session started, from its `started_at`: RFC 3339, in UTC as the
/// app writes it, or with an offset.
pub fn start_time(session: &Session) -> Option<SystemTime> {
    let started = chrono::DateTime::parse_from_rfc3339(session.started_at.as_deref()?).ok()?;
    let seconds = u64::try_from(started.timestamp()).ok()?;
    Some(UNIX_EPOCH + Duration::from_secs(seconds))
}

/// Reads the `session.json` of a session directory.
pub fn read_session_json(dir: &Path) -> io::Result<Session> {
    let path = dir.join(SESSION_FILE);
    let bytes = fs::read(&path)?;
    serde_json::from_slice(&bytes).map_err(|e| invalid(&path, None, e))
}

/// Reads the rows of the `stream.csv` of the session directory `dir`, whose
/// `session.json` is `session`, and counts the lines left out, with the rule
/// of [`read_session`].
pub fn read_stream(dir: &Path, session: &Session) -> io::Result<(Vec<Sample>, usize)> {
    let path = dir.join(STREAM_FILE);
    let stream = stream_lines(&fs::read(&path)?);
    if stream.complete_len == 0 {
        return Err(invalid(&path, None, "no header"));
    }
    match stream.unreadable.first() {
        Some((line, error)) if stream.items.is_empty() && !has_flag(session, UNREADABLE_ROWS) => {
            Err(invalid(&path, Some(*line), error))
        }
        _ => Ok((stream.items, stream.unreadable.len())),
    }
}

/// Reads the three files of a session directory. A line of the stream or
/// the events that cannot be read costs that line and not the ride: it is
/// left out. So is a last line without its line feed, which a session still
/// being recorded can have.
///
/// A stream of which no row can be read is an error that names its first
/// bad line, except in a session flagged [`UNREADABLE_ROWS`]: that one was
/// closed after a crash as what could be read of it.
pub fn read_session(dir: &Path) -> io::Result<SessionFiles> {
    read_session_counted(dir).map(|(files, _)| files)
}

/// [`read_session`], and how many lines of the stream and the events were
/// left out because they cannot be read.
pub fn read_session_counted(dir: &Path) -> io::Result<(SessionFiles, usize)> {
    let session = read_session_json(dir)?;
    let (samples, rows_left_out) = read_stream(dir, &session)?;

    let events_path = dir.join(EVENTS_FILE);
    let events = match fs::read(&events_path) {
        Ok(bytes) => event_lines(&bytes),
        Err(e) if e.kind() == io::ErrorKind::NotFound => event_lines(&[]),
        Err(e) => return Err(e),
    };

    let files = SessionFiles {
        dir: dir.to_path_buf(),
        session,
        samples,
        events: events.items,
    };
    Ok((files, rows_left_out + events.unreadable.len()))
}

/// Reads the beat-to-beat intervals of the session directory `dir`. Empty for
/// one without them. A line that cannot be read is left out.
pub fn read_rr(dir: &Path) -> io::Result<Vec<RrRow>> {
    match fs::read(dir.join(RR_FILE)) {
        Ok(bytes) => Ok(rr_lines(&bytes).items),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// Whether `session` carries the quality flag `flag`.
pub(crate) fn has_flag(session: &Session, flag: &str) -> bool {
    session
        .quality_flags
        .as_ref()
        .is_some_and(|flags| flags.iter().any(|f| f == flag))
}

/// The lines of a stream or an events file, as far as they can be read.
#[derive(Debug)]
pub(crate) struct Lines<T> {
    /// What the readable lines hold, in the order of the file.
    pub items: Vec<T>,
    /// The lines that end with a line feed and still cannot be read: the
    /// line number, from 1, and why.
    pub unreadable: Vec<(usize, String)>,
    /// The length in bytes of the lines that end with a line feed. What
    /// follows is a last line cut short.
    pub complete_len: usize,
}

/// The rows of a `stream.csv`. The first line is the header, which names
/// the columns of the rows under it.
pub(crate) fn stream_lines(bytes: &[u8]) -> Lines<Sample> {
    rows(bytes, Sample::from_csv)
}

/// The rows of an `rr.csv`, which has a header too.
pub(crate) fn rr_lines(bytes: &[u8]) -> Lines<RrRow> {
    rows(bytes, RrRow::from_csv)
}

fn rows<T>(bytes: &[u8], parse: fn(&str, &str) -> Result<T, CsvError>) -> Lines<T> {
    let mut header = None;
    lines(bytes, |line| match header {
        None => {
            header = Some(line);
            Ok(None)
        }
        Some(header) => parse(header, line).map(Some).map_err(|e| e.to_string()),
    })
}

/// The events of an `events.jsonl`. Blank lines are passed over.
pub(crate) fn event_lines(bytes: &[u8]) -> Lines<Event> {
    lines(bytes, |line| {
        if line.trim().is_empty() {
            return Ok(None);
        }
        serde_json::from_str(line)
            .map(Some)
            .map_err(|e| e.to_string())
    })
}

/// Reads `bytes` a line at a time. A line that `parse` refuses, or that is
/// not text, is noted and the lines after it are still read: one bad line
/// costs one line.
fn lines<'a, T>(
    bytes: &'a [u8],
    mut parse: impl FnMut(&'a str) -> Result<Option<T>, String>,
) -> Lines<T> {
    let complete_len = bytes
        .iter()
        .rposition(|&b| b == b'\n')
        .map_or(0, |end| end + 1);
    let mut lines = Lines {
        items: Vec::new(),
        unreadable: Vec::new(),
        complete_len,
    };
    let complete = bytes[..complete_len].split_inclusive(|&b| b == b'\n');
    for (number, line) in (1..).zip(complete) {
        let item = match std::str::from_utf8(&line[..line.len() - 1]) {
            Ok(line) => parse(line),
            Err(_) => Err("not UTF-8".to_owned()),
        };
        match item {
            Ok(Some(item)) => lines.items.push(item),
            Ok(None) => {}
            Err(error) => lines.unreadable.push((number, error)),
        }
    }
    lines
}

fn invalid(path: &Path, line: Option<usize>, error: impl std::fmt::Display) -> io::Error {
    let at = line.map_or(String::new(), |l| format!(", line {l}"));
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("{}{at}: {error}", path.display()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_last_line_without_its_line_feed_is_not_read() {
        let text = |bytes: &'static [u8]| {
            let lines = lines(bytes, |line| Ok(Some(line)));
            assert!(lines.unreadable.is_empty());
            (lines.items, lines.complete_len)
        };
        assert_eq!(text(b"a\nb\nc"), (vec!["a", "b"], 4));
        assert_eq!(text(b"a\n"), (vec!["a"], 2));
        assert_eq!(text(b"a\n\n"), (vec!["a", ""], 3));
        assert_eq!(text(b"a"), (vec![], 0));
        assert_eq!(text(b""), (vec![], 0));
    }

    #[test]
    fn a_bad_line_costs_one_line() {
        let mut stream = Sample::csv_header().into_bytes();
        stream.extend_from_slice(b"\n0,,,,,,,0,0,\n1,,,\n\xff\xfe\n3,,,,,,,0,0,\n4,,");
        let stream = stream_lines(&stream);
        let seconds: Vec<u32> = stream.items.iter().map(|s| s.t_s).collect();
        assert_eq!(seconds, [0, 3]);
        let numbers: Vec<usize> = stream.unreadable.iter().map(|(n, _)| *n).collect();
        assert_eq!(numbers, [3, 4]);

        let events = b"{\"t_s\":1,\"type\":\"pause\"}\n\n{\"t_s\":2,\"type\":\"pa\n\xff\n";
        let events = event_lines(events);
        assert_eq!(events.items.len(), 1);
        let numbers: Vec<usize> = events.unreadable.iter().map(|(n, _)| *n).collect();
        assert_eq!(numbers, [3, 4]);
    }
}
