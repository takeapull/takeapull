//! The recorder's files.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use takeapull_core::device::Details;
use takeapull_core::session::{
    Event, EventType, RrRow, Sample, Sensor, Session, SessionSink, SessionSummary,
};

use crate::read::read_session_json;
use crate::rewrite::rewrite;
use crate::summary::write_summary;
use crate::{EVENTS_FILE, LOCK_FILE, RR_FILE, SESSION_FILE, STREAM_FILE, sync_dir, write_atomic};

/// The stream and the events are synced to the disk whenever this many
/// rows have been written since the last sync. A row is a second, so a
/// power cut loses at most the last 30 seconds of a ride.
pub const SYNC_EVERY_ROWS: u32 = 30;

/// Records a session into its own directory under `parent`.
///
/// The directory is made when the session starts and is named after its
/// UTC start time and the start of its id, so that a listing is in order:
/// `20261210T170000Z-1b4e28ba`. It gets the three files of the session,
/// `rr.csv` with the first beat-to-beat interval that comes, and, when the session ends, `summary.json`, which is derived from the
/// stream and can always be made again from it.
///
/// Every row and event is handed to the operating system before the call
/// returns, so a crash of the app loses at most the second in progress.
/// The disk is another matter: until a file is synced, a power cut or a
/// crash of the system can take what was written to it. The stream and the
/// events are synced every [`SYNC_EVERY_ROWS`] rows, when the ride pauses
/// and when it ends, so that such a failure loses at most the last 30
/// seconds. [`FileSink::synced`] tells how much is safe.
///
/// A write that fails, as on a full disk, costs the row or event it was
/// for. What it left of the line is cut off before the next one, so a disk
/// that has room again goes on with a whole line.
///
/// A sync blocks the caller until the disk has the data, and a file with
/// nothing new is not synced again. Measured on the internal SSD of an M1
/// Pro laptop under macOS, where a sync is a full flush of the drive: a row
/// that syncs the stream takes 4 ms at the median and 20 ms at worst in
/// 1500, against 10 µs for a row that does not; a pause, which syncs both
/// files, 8 ms and 21 ms. A ride pays that once every 30 seconds. The
/// ignored test `what_a_sync_costs` measures it on other hardware.
#[derive(Debug)]
pub struct FileSink {
    parent: PathBuf,
    open: Option<Open>,
}

/// How much of a session's files has been synced to the disk: what a power
/// cut would leave of them at the least.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Synced {
    /// Bytes of `stream.csv`.
    pub stream_len: u64,
    /// Bytes of `events.jsonl`.
    pub events_len: u64,
}

#[derive(Debug)]
struct Open {
    dir: PathBuf,
    stream: Log,
    events: Log,
    /// From the first interval on.
    rr: Option<Log>,
    /// Rows written since the last sync.
    unsynced_rows: u32,
    /// Locked until the session is finished.
    lock: Option<File>,
}

impl Open {
    /// The file of the intervals, made if it is not there.
    fn rr(&mut self) -> io::Result<&mut Log> {
        let log = match self.rr.take() {
            Some(own) => own,
            None => {
                let new = Log::create(&self.dir.join(RR_FILE))?;
                sync_dir(&self.dir);
                new
            }
        };
        let log = self.rr.insert(log);
        if log.len == 0 {
            log.append(format!("{}\n", RrRow::csv_header()).as_bytes())?;
        }
        Ok(log)
    }

    /// Syncs the stream, the events and the intervals.
    fn sync(&mut self) -> io::Result<()> {
        // Counted from here even if the disk refuses: it is then asked
        // again in 30 rows and not on every row.
        self.unsynced_rows = 0;
        let stream = self.stream.sync();
        let events = self.events.sync();
        let rr = self.rr.as_mut().map_or(Ok(()), Log::sync);
        stream.and(events).and(rr)
    }
}

/// A file that lines are appended to, and how much of it has been synced.
#[derive(Debug)]
struct Log {
    file: File,
    /// The length of the lines written whole.
    len: u64,
    synced_len: u64,
    /// A write has failed, and may have left a part of its line after `len`.
    torn: bool,
}

impl Log {
    fn create(path: &Path) -> io::Result<Self> {
        // Not for appending: Windows lets such a file grow and never shrink.
        let file = OpenOptions::new().write(true).create_new(true).open(path)?;
        Ok(Self {
            file,
            len: 0,
            synced_len: 0,
            torn: false,
        })
    }

    /// One write a line, unbuffered: in the operating system on return.
    fn append(&mut self, line: &[u8]) -> io::Result<()> {
        self.mend()?;
        self.torn = true;
        self.file.write_all(line)?;
        self.torn = false;
        self.len += line.len() as u64;
        Ok(())
    }

    /// Cuts off what a failed write has left of its line.
    fn mend(&mut self) -> io::Result<()> {
        if self.torn {
            self.file.set_len(self.len)?;
            self.file.seek(SeekFrom::Start(self.len))?;
            self.torn = false;
        }
        Ok(())
    }

    /// Syncs what was appended since the last sync, if anything was.
    fn sync(&mut self) -> io::Result<()> {
        self.mend()?;
        if self.synced_len < self.len {
            self.file.sync_data()?;
            self.synced_len = self.len;
        }
        Ok(())
    }
}

impl FileSink {
    /// A recorder that makes its session directory in `parent`.
    pub fn new(parent: impl Into<PathBuf>) -> Self {
        Self {
            parent: parent.into(),
            open: None,
        }
    }

    /// The session directory, once the session has started.
    pub fn dir(&self) -> Option<&Path> {
        self.open.as_ref().map(|o| o.dir.as_path())
    }

    /// How much of the stream and the events has been synced to the disk,
    /// once the session has started.
    pub fn synced(&self) -> Option<Synced> {
        self.open.as_ref().map(|o| Synced {
            stream_len: o.stream.synced_len,
            events_len: o.events.synced_len,
        })
    }

    /// Writes what was recorded before this file was there, in one go and
    /// with one sync: a ride whose first file could not be written goes on
    /// here. The session has to have started.
    pub fn catch_up(
        &mut self,
        samples: &[Sample],
        events: &[Event],
        rr: &[RrRow],
    ) -> io::Result<()> {
        let rows: String = samples.iter().map(|own| own.to_csv() + "\n").collect();
        let mut lines = Vec::new();
        for event in events {
            serde_json::to_writer(&mut lines, event).map_err(io::Error::other)?;
            lines.push(b'\n');
        }
        let open = self.open()?;
        open.stream.append(rows.as_bytes())?;
        open.events.append(&lines)?;
        if !rr.is_empty() {
            open.rr()?.append(rr_rows(rr).as_bytes())?;
        }
        open.sync()
    }

    fn open(&mut self) -> io::Result<&mut Open> {
        self.open
            .as_mut()
            .ok_or_else(|| io::Error::other("the session has not started"))
    }
}

fn rr_rows(rr: &[RrRow]) -> String {
    rr.iter().map(|own| own.to_csv() + "\n").collect()
}

/// Writes the beat-to-beat intervals of a session that was not recorded a
/// second at a time into its directory `dir`. Nothing if there are none.
pub fn write_rr(dir: &Path, rr: &[RrRow]) -> io::Result<()> {
    if rr.is_empty() {
        return Ok(());
    }
    let text = RrRow::csv_header() + "\n" + &rr_rows(rr);
    write_atomic(&dir.join(RR_FILE), text.as_bytes())
}

/// Adds what the devices of a ride have said of their make to its session,
/// which is stored already in `dir`: they are asked once the ride is over.
pub fn write_details(dir: &Path, said: &[(Sensor, Details)]) -> io::Result<()> {
    let mut session = read_session_json(dir)?;
    for (sensor, own) in said {
        session.setup.set_details(*sensor, own.clone());
    }
    rewrite(&dir.join(SESSION_FILE), &session, 2)
}

/// A new directory for `session` in `parent`.
pub(crate) fn make_dir(parent: &Path, session: &Session) -> io::Result<PathBuf> {
    fs::create_dir_all(parent)?;
    let name = dir_name(session);
    for n in 1u32.. {
        let dir = if n == 1 {
            parent.join(&name)
        } else {
            parent.join(format!("{name}-{n}"))
        };
        match fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && n < 100 => {}
            Err(e) => return Err(e),
        }
    }
    unreachable!("the loop returns")
}

/// `20261210T170000Z-1b4e28ba` from the start time and the session id.
pub(crate) fn dir_name(session: &Session) -> String {
    let id: String = session
        .session_id
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(8)
        .collect();
    let id = if id.is_empty() { "session".into() } else { id };
    let time: String = session
        .started_at
        .as_deref()
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    if time.is_empty() {
        id
    } else {
        format!("{time}-{id}")
    }
}

impl SessionSink for FileSink {
    fn start(&mut self, session: &Session) -> io::Result<()> {
        if self.open.is_some() {
            return Err(io::Error::other("the session has already started"));
        }
        let dir = make_dir(&self.parent, session)?;
        // First in and last out: recovery looks for this file to find the
        // sessions that did not end.
        let lock = File::create(dir.join(LOCK_FILE))?;
        // Waits, for a moment at most, if recovery in another copy of the
        // app is looking at the new directory. A file system without locks
        // still records; recovery then cannot tell a live session from a
        // dead one, which only matters with two copies of the app running.
        let lock = lock.lock().ok().map(|()| lock);
        let mut stream = Log::create(&dir.join(STREAM_FILE))?;
        stream.append(format!("{}\n", Sample::csv_header()).as_bytes())?;
        stream.sync()?;
        let events = Log::create(&dir.join(EVENTS_FILE))?;
        // Syncs the directory as well, and so the names of the files above.
        write_atomic(&dir.join(SESSION_FILE), &to_json(session)?)?;
        // And the name of the directory itself.
        sync_dir(&self.parent);
        self.open = Some(Open {
            dir,
            stream,
            events,
            rr: None,
            unsynced_rows: 0,
            lock,
        });
        Ok(())
    }

    fn sample(&mut self, sample: &Sample) -> io::Result<()> {
        let line = format!("{}\n", sample.to_csv());
        let open = self.open()?;
        open.stream.append(line.as_bytes())?;
        open.unsynced_rows += 1;
        if open.unsynced_rows >= SYNC_EVERY_ROWS {
            open.sync()?;
        }
        Ok(())
    }

    fn event(&mut self, event: &Event) -> io::Result<()> {
        let mut line = serde_json::to_vec(event).map_err(io::Error::other)?;
        line.push(b'\n');
        let open = self.open()?;
        open.events.append(&line)?;
        // A paused ride can sit for hours, on a laptop that goes to sleep
        // or runs out of battery: everything up to the pause is made safe.
        if event.kind == EventType::Pause {
            open.sync()?;
        }
        Ok(())
    }

    fn rr(&mut self, row: &RrRow) -> io::Result<()> {
        let line = format!("{}\n", row.to_csv());
        self.open()?.rr()?.append(line.as_bytes())
    }

    fn summary(&mut self, summary: &SessionSummary) -> io::Result<()> {
        // In one step, like `session.json`: whole or not there, and when
        // it is not there the stream gives it again.
        write_summary(&self.open()?.dir, summary)
    }

    fn finish(&mut self, session: &Session) -> io::Result<()> {
        let open = self.open()?;
        open.sync()?;
        write_atomic(&open.dir.join(SESSION_FILE), &to_json(session)?)?;
        let _ = fs::remove_file(open.dir.join(LOCK_FILE));
        open.lock = None;
        Ok(())
    }
}

pub(crate) fn to_json(session: &Session) -> io::Result<Vec<u8>> {
    let mut json = serde_json::to_vec_pretty(session).map_err(io::Error::other)?;
    json.push(b'\n');
    Ok(json)
}

#[cfg(test)]
mod tests {
    use std::mem;

    use takeapull_core::session::{EndReason, PauseCause, Setup, Source};
    use takeapull_core::workout::{Origin, Scaling, Workout};

    use super::*;
    use crate::{Store, new_session_id, read_session_counted};

    /// Makes the next write to `log` fail with `half` written, as on a disk
    /// that is full, and gives back the file that can be written to.
    fn fill(log: &mut Log, path: &Path, half: &[u8]) -> File {
        OpenOptions::new()
            .append(true)
            .open(path)
            .unwrap()
            .write_all(half)
            .unwrap();
        mem::replace(&mut log.file, File::open(path).unwrap())
    }

    #[test]
    fn a_disk_that_is_full_for_a_while_costs_the_lines_of_that_time() {
        let parent = std::env::temp_dir().join(format!("takeapull-full-{}", new_session_id()));
        let store = Store::open(&parent).unwrap();
        let mut sink = store.session_sink();
        let mut session = Session::starting(
            new_session_id(),
            &Workout::new(Origin::UserCreated),
            Scaling::new(200),
            Source::Simulator,
            Setup::default(),
        );
        sink.start(&session).unwrap();
        let dir = sink.dir().unwrap().to_path_buf();
        let row = |t_s| Sample {
            t_s,
            power_w: Some(200),
            ..Sample::default()
        };
        let pause = |t_s| Event::pause(t_s, PauseCause::Manual);
        sink.sample(&row(0)).unwrap();
        sink.event(&pause(0)).unwrap();

        let open = sink.open.as_mut().unwrap();
        let stream = fill(&mut open.stream, &dir.join(STREAM_FILE), b"1,0,2");
        let events = fill(&mut open.events, &dir.join(EVENTS_FILE), b"{\"t_s\":1,");
        for t_s in 1..4 {
            assert!(sink.sample(&row(t_s)).is_err());
            assert!(sink.event(&pause(t_s)).is_err());
        }
        // The disk has room again.
        let open = sink.open.as_mut().unwrap();
        open.stream.file = stream;
        open.events.file = events;
        sink.sample(&row(4)).unwrap();
        sink.event(&pause(4)).unwrap();

        let (files, left_out) = read_session_counted(&dir).unwrap();
        assert_eq!(files.samples, [row(0), row(4)]);
        assert_eq!(files.events, [pause(0), pause(4)]);
        assert_eq!(left_out, 0);

        // Full once more, up to the end: the files still end with a line.
        let open = sink.open.as_mut().unwrap();
        let stream = fill(&mut open.stream, &dir.join(STREAM_FILE), b"5,0,20");
        assert!(sink.sample(&row(5)).is_err());
        sink.open.as_mut().unwrap().stream.file = stream;
        session.end_reason = Some(EndReason::StoppedEarly);
        sink.finish(&session).unwrap();
        let text = fs::read_to_string(dir.join(STREAM_FILE)).unwrap();
        assert_eq!(text.lines().count(), 3);
        assert!(text.ends_with('\n'));
        fs::remove_dir_all(&parent).unwrap();
    }
}
