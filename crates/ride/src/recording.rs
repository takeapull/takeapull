//! A ride is written down beside the engine. A disk that is slow, or a
//! folder that hangs, holds up neither the ride nor the release of the
//! trainer: whoever ends a ride waits for the disk last.

use std::io;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use takeapull_core::session::{Event, RrRow, Sample, Session, SessionSink, SessionSummary};
use tokio::sync::mpsc;
use tokio::task::{JoinHandle, spawn_blocking};
use tokio::time::timeout;

/// How long what is left to write may take once somebody waits for it. A
/// disk that sleeps needs some seconds to wake up.
pub const WRITE_WAIT: Duration = Duration::from_secs(10);

/// Something to write.
type Job<S> = Box<dyn FnOnce(&mut S) -> io::Result<()> + Send>;

/// What went wrong first and has not been told yet.
#[derive(Clone, Default)]
struct Failure(Arc<Mutex<Option<io::Error>>>);

impl Failure {
    fn set(&self, error: io::Error) {
        let mut own = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        own.get_or_insert(error);
    }

    fn take(&self) -> Option<io::Error> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}

/// Puts `sink` on a task of its own: the first is what the engine records
/// into, the second what comes of it. Call it inside a tokio runtime. A
/// paused clock stands still while something is written.
pub(crate) fn beside<S>(sink: S) -> (Desk<S>, Recording<S>)
where
    S: SessionSink + Send + 'static,
{
    let (jobs, for_it) = mpsc::unbounded_channel();
    let failure = Failure::default();
    let task = tokio::spawn(write(sink, for_it, failure.clone()));
    let desk = Desk {
        jobs,
        failure: failure.clone(),
        events: Vec::new(),
    };
    (desk, Recording { task, failure })
}

/// Gives back the sink once nothing more can come; `None` if it panicked.
async fn write<S: Send + 'static>(
    mut sink: S,
    mut jobs: mpsc::UnboundedReceiver<Job<S>>,
    failure: Failure,
) -> Option<S> {
    while let Some(job) = jobs.recv().await {
        let written = spawn_blocking(move || (job(&mut sink), sink)).await;
        let (result, own) = written.map_err(|e| failure.set(e.into())).ok()?;
        sink = own;
        if let Err(error) = result {
            failure.set(error);
        }
    }
    Some(sink)
}

/// The recorder as the engine sees it. It only passes on what is to be
/// written, and tells of a failure with the next thing that comes.
pub(crate) struct Desk<S> {
    jobs: mpsc::UnboundedSender<Job<S>>,
    failure: Failure,
    events: Vec<Event>,
}

impl<S> Desk<S> {
    fn pass(
        &mut self,
        job: impl FnOnce(&mut S) -> io::Result<()> + Send + 'static,
    ) -> io::Result<()> {
        // A recorder that is gone has left its failure.
        let _ = self.jobs.send(Box::new(job));
        self.failure.take().map_or(Ok(()), Err)
    }

    /// Nothing more comes. Returns the events of the session.
    pub(crate) fn close(self) -> Vec<Event> {
        self.events
    }
}

impl<S: SessionSink> SessionSink for Desk<S> {
    fn start(&mut self, session: &Session) -> io::Result<()> {
        let own = session.clone();
        self.pass(move |sink| sink.start(&own))
    }

    fn sample(&mut self, sample: &Sample) -> io::Result<()> {
        let own = sample.clone();
        self.pass(move |sink| sink.sample(&own))
    }

    fn event(&mut self, event: &Event) -> io::Result<()> {
        self.events.push(event.clone());
        let own = event.clone();
        self.pass(move |sink| sink.event(&own))
    }

    fn rr(&mut self, row: &RrRow) -> io::Result<()> {
        let own = row.clone();
        self.pass(move |sink| sink.rr(&own))
    }

    fn summary(&mut self, summary: &SessionSummary) -> io::Result<()> {
        let own = summary.clone();
        self.pass(move |sink| sink.summary(&own))
    }

    fn finish(&mut self, session: &Session) -> io::Result<()> {
        let own = session.clone();
        self.pass(move |sink| sink.finish(&own))
    }
}

/// The recorder of a ride that is over. It may still be writing.
pub struct Recording<S> {
    task: JoinHandle<Option<S>>,
    failure: Failure,
}

/// What has become of a recording.
pub struct Written<S> {
    /// The recorder, closed. `None` if the disk did not answer in time, or
    /// if it panicked; then there is an error as well.
    pub sink: Option<S>,
    /// What went wrong since the engine told of a failure last, or if it
    /// never did.
    pub error: Option<io::Error>,
}

impl<S> Recording<S> {
    /// Waits until everything is written, for at most [`WRITE_WAIT`]. Do it
    /// after the devices have let go. One that is given up may still be
    /// written later, as long as the process lives.
    pub async fn wait(self) -> Written<S> {
        self.within(WRITE_WAIT).await
    }

    async fn within(self, limit: Duration) -> Written<S> {
        let Ok(written) = timeout(limit, self.task).await else {
            let text = format!("the disk did not answer within {} s", limit.as_secs());
            return Written {
                sink: None,
                error: Some(io::Error::new(io::ErrorKind::TimedOut, text)),
            };
        };
        Written {
            sink: written.ok().flatten(),
            error: self.failure.take(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, channel};

    use takeapull_core::session::{MemorySink, Setup, Source};
    use takeapull_core::workout::{Origin, Scaling, Workout};
    use tokio::time::Instant;

    use super::*;

    /// Waits for its disk with every event, and cannot write the second.
    struct Slow {
        disk: Receiver<()>,
        events: usize,
    }

    impl SessionSink for Slow {
        fn start(&mut self, _: &Session) -> io::Result<()> {
            Ok(())
        }

        fn sample(&mut self, _: &Sample) -> io::Result<()> {
            panic!("a recorder that dies")
        }

        fn event(&mut self, _: &Event) -> io::Result<()> {
            // A test that fails does not hang.
            let _ = self.disk.recv_timeout(Duration::from_secs(60));
            self.events += 1;
            match self.events {
                2 => Err(io::Error::other("full")),
                _ => Ok(()),
            }
        }

        fn finish(&mut self, _: &Session) -> io::Result<()> {
            Ok(())
        }
    }

    fn slow() -> (std::sync::mpsc::Sender<()>, Desk<Slow>, Recording<Slow>) {
        let (answers, disk) = channel();
        let (desk, recording) = beside(Slow { disk, events: 0 });
        (answers, desk, recording)
    }

    #[tokio::test]
    async fn nothing_waits_for_the_disk_and_a_failure_comes_with_what_follows() {
        let (disk, mut desk, recording) = slow();
        let begin = Instant::now();
        for second in 0..3 {
            desk.event(&Event::erg_on(second, 200)).unwrap();
        }
        assert!(begin.elapsed() < Duration::from_secs(5));
        (0..2).for_each(|_| disk.send(()).unwrap());
        while desk.failure.0.lock().unwrap().is_none() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        let told = desk.event(&Event::erg_on(3, 200)).unwrap_err();
        assert_eq!(told.to_string(), "full");
        (0..2).for_each(|_| disk.send(()).unwrap());
        // All of it is there, also what the disk has not seen.
        assert_eq!(desk.close().len(), 4);
        let written = recording.wait().await;
        assert!(written.error.is_none() && written.sink.unwrap().events == 4);
    }

    #[tokio::test]
    async fn a_session_is_there_from_its_start_and_has_its_summary() {
        let sink = MemorySink::new();
        let (mut desk, recording) = beside(sink.clone());
        let workout = Workout::new(Origin::UserCreated);
        let (scaling, setup) = (Scaling::new(250), Setup::default());
        let session = Session::starting("id", &workout, scaling, Source::Simulator, setup);
        let summary = SessionSummary::default();
        desk.start(&session).unwrap();
        desk.summary(&summary).unwrap();
        desk.close();
        recording.wait().await;
        let recorded = sink.recorded();
        assert!(!recorded.finished);
        assert_eq!(recorded.session, Some(session));
        assert_eq!(recorded.summary, Some(summary));
    }

    #[tokio::test]
    async fn a_failure_at_the_end_is_told_by_the_recording() {
        let (disk, mut desk, recording) = slow();
        (0..2).for_each(|t_s| desk.event(&Event::erg_on(t_s, 200)).unwrap());
        desk.close();
        (0..2).for_each(|_| disk.send(()).unwrap());
        let written = recording.wait().await;
        assert_eq!(written.error.unwrap().to_string(), "full");
        assert!(written.sink.is_some());
    }

    #[tokio::test]
    async fn a_disk_that_never_answers_is_given_up() {
        let (disk, mut desk, recording) = slow();
        desk.event(&Event::erg_on(0, 200)).unwrap();
        desk.close();
        let written = recording.within(Duration::from_millis(50)).await;
        assert!(written.sink.is_none());
        assert_eq!(written.error.unwrap().kind(), io::ErrorKind::TimedOut);
        drop(disk);
    }

    #[tokio::test(start_paused = true)]
    async fn a_recorder_that_dies_takes_nobody_with_it() {
        let (_disk, mut desk, recording) = slow();
        desk.sample(&Sample::default()).unwrap();
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(desk.sample(&Sample::default()).is_err());
        desk.close();
        assert!(recording.wait().await.sink.is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_paused_clock_stands_still_while_something_is_written() {
        let sink = MemorySink::new();
        let (mut desk, recording) = beside(sink.clone());
        for second in 0..100 {
            desk.event(&Event::erg_on(second, 200)).unwrap();
            let begin = Instant::now();
            tokio::time::sleep(Duration::from_secs(1)).await;
            assert_eq!(begin.elapsed(), Duration::from_secs(1));
            assert_eq!(sink.recorded().events.len(), second as usize + 1);
        }
        drop(desk);
        assert!(recording.wait().await.sink.is_some());
    }
}
