//! Where a recorder writes a session.

use std::io;
use std::sync::{Arc, Mutex, MutexGuard};

use super::{Event, RrRow, Sample, Session, SessionSummary};

/// Where a recorder writes. The calls come in this order: [`start`] once,
/// then [`sample`] once a second and [`event`] and [`rr`] as things happen, then
/// [`summary`] and [`finish`] once each.
///
/// How safe what was written is when a call returns, for the sink that
/// writes the session's files (`FileSink` in `store`), and at the least
/// for any other that keeps sessions:
///
/// - Against a crash of the app: every row and event is with the operating
///   system when its call returns, so at most the second in progress is
///   lost.
/// - Against a power cut or a crash of the whole system: less. A call
///   does not wait for the disk. The rows and the events are synced to it
///   every 30 rows, which is every 30 seconds of riding, when the ride
///   pauses and when it ends, so at most the last 30 seconds are lost.
///   Waiting for the disk on every row would hold the ride up for
///   milliseconds every second.
/// - The session itself, in [`start`] and in [`finish`], is written whole
///   and synced before the call returns.
///
/// [`start`]: SessionSink::start
/// [`sample`]: SessionSink::sample
/// [`event`]: SessionSink::event
/// [`rr`]: SessionSink::rr
/// [`summary`]: SessionSink::summary
/// [`finish`]: SessionSink::finish
pub trait SessionSink {
    /// The session starts. `session` has no end fields yet.
    fn start(&mut self, session: &Session) -> io::Result<()>;
    fn sample(&mut self, sample: &Sample) -> io::Result<()>;
    fn event(&mut self, event: &Event) -> io::Result<()>;
    /// Beat-to-beat intervals, whenever a heart-rate sensor sends some. Most
    /// do not. A sink that has no use for them drops them, as by default.
    fn rr(&mut self, _row: &RrRow) -> io::Result<()> {
        Ok(())
    }
    /// The summary of every sample of the session, after the last one and
    /// before [`finish`]. It is derived data, which the samples give
    /// again, so a sink may drop it; by default it does. One that keeps it
    /// and loses it to a failure loses nothing: it is made again.
    ///
    /// [`finish`]: SessionSink::finish
    fn summary(&mut self, _summary: &SessionSummary) -> io::Result<()> {
        Ok(())
    }
    /// The session ended; `session` is complete.
    fn finish(&mut self, session: &Session) -> io::Result<()>;
}

impl<S: SessionSink + ?Sized> SessionSink for Box<S> {
    fn start(&mut self, session: &Session) -> io::Result<()> {
        (**self).start(session)
    }

    fn sample(&mut self, sample: &Sample) -> io::Result<()> {
        (**self).sample(sample)
    }

    fn event(&mut self, event: &Event) -> io::Result<()> {
        (**self).event(event)
    }

    fn rr(&mut self, row: &RrRow) -> io::Result<()> {
        (**self).rr(row)
    }

    fn summary(&mut self, summary: &SessionSummary) -> io::Result<()> {
        (**self).summary(summary)
    }

    fn finish(&mut self, session: &Session) -> io::Result<()> {
        (**self).finish(session)
    }
}

/// What a [`MemorySink`] holds.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Recorded {
    /// The session as last written: as started, then as finished.
    pub session: Option<Session>,
    pub samples: Vec<Sample>,
    pub events: Vec<Event>,
    pub rr: Vec<RrRow>,
    /// The summary, once the session has ended.
    pub summary: Option<SessionSummary>,
    pub finished: bool,
}

/// A sink in memory, for tests. Clones share what is recorded, so a test
/// can keep one and hand the other to the recorder.
#[derive(Debug, Clone, Default)]
pub struct MemorySink(Arc<Mutex<Recorded>>);

impl MemorySink {
    pub fn new() -> Self {
        Self::default()
    }

    /// What has been recorded so far.
    pub fn recorded(&self) -> MutexGuard<'_, Recorded> {
        // A test that panicked while holding the lock still left usable
        // data behind.
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl SessionSink for MemorySink {
    fn start(&mut self, session: &Session) -> io::Result<()> {
        self.recorded().session = Some(session.clone());
        Ok(())
    }

    fn sample(&mut self, sample: &Sample) -> io::Result<()> {
        self.recorded().samples.push(sample.clone());
        Ok(())
    }

    fn event(&mut self, event: &Event) -> io::Result<()> {
        self.recorded().events.push(event.clone());
        Ok(())
    }

    fn rr(&mut self, row: &RrRow) -> io::Result<()> {
        self.recorded().rr.push(row.clone());
        Ok(())
    }

    fn summary(&mut self, summary: &SessionSummary) -> io::Result<()> {
        self.recorded().summary = Some(summary.clone());
        Ok(())
    }

    fn finish(&mut self, session: &Session) -> io::Result<()> {
        let mut recorded = self.recorded();
        recorded.session = Some(session.clone());
        recorded.finished = true;
        Ok(())
    }
}
