//! A disk that is slow, or a folder that hangs, on the clock of the computer:
//! the trainer does not wait for it.

use std::io;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use takeapull_core::session::{Event, MemorySink, Sample, Session, SessionSink};
use takeapull_core::workout::{Origin, Step, StepRole, TargetKind, Workout};
use takeapull_engine::{EventKind, UserCommand};
use takeapull_ride::{Connections, DEFAULT_MAX_TARGET_W, Known, LinkState, Ride, RidePlan};
use takeapull_sim::SimConfig;
use tokio::time::{Instant, sleep, timeout};

/// What it takes at most until the trainer has let go: the disk of these
/// tests answers later than that.
const SOON: Duration = Duration::from_secs(3);

/// A disk that does not answer until somebody lets it.
struct Hangs {
    disk: Receiver<()>,
    /// With this second, or only with the end of the ride.
    from: Option<u32>,
    sink: MemorySink,
}

impl Hangs {
    fn hang(&self) {
        // A test that fails does not hang.
        let _ = self.disk.recv_timeout(Duration::from_secs(60));
    }
}

impl SessionSink for Hangs {
    fn start(&mut self, session: &Session) -> io::Result<()> {
        self.sink.start(session)
    }

    fn sample(&mut self, sample: &Sample) -> io::Result<()> {
        if self.from == Some(sample.t_s) {
            self.hang();
        }
        self.sink.sample(sample)
    }

    fn event(&mut self, event: &Event) -> io::Result<()> {
        self.sink.event(event)
    }

    fn finish(&mut self, session: &Session) -> io::Result<()> {
        if self.from.is_none() {
            self.hang();
        }
        self.sink.finish(session)
    }
}

/// Under way for some seconds with 200 W, on a disk that hangs.
async fn riding(from: Option<u32>) -> (Connections, Ride<Hangs>, Sender<()>, MemorySink) {
    let config = SimConfig::default();
    let known = Known {
        trainer: Some(config.trainer_identity.clone()),
        heart_rate: Some(config.heart_rate_identity.clone()),
    };
    let (connections, _) = Connections::simulator(vec![config], known);
    let mut workout = Workout::new(Origin::UserCreated);
    let step = Step::steady(StepRole::Work, 600, TargetKind::Watts, 200.);
    workout.push(step);
    let plan = RidePlan::new(workout, 250, 100, DEFAULT_MAX_TARGET_W).unwrap();
    let (answers, disk) = channel();
    let sink = MemorySink::new();
    let hangs = Hangs {
        disk,
        from,
        sink: sink.clone(),
    };
    let mut ride = connections.ride(plan, hangs).unwrap();
    ride.commands.send(UserCommand::Start).unwrap();
    // The seconds go by, whatever the disk does.
    let rides = async {
        while let Some(event) = ride.events.recv().await {
            if matches!(&event.kind, EventKind::Second { sample, .. } if sample.t_s == 3) {
                return;
            }
        }
        panic!("the ride is over");
    };
    timeout(Duration::from_secs(20), rides).await.unwrap();
    (connections, ride, answers, sink)
}

#[tokio::test]
async fn the_trainer_lets_go_before_the_ride_is_written() {
    let ends = async |from| {
        let (connections, ride, disk, sink) = riding(from).await;
        let end = Instant::now();
        ride.commands.send(UserCommand::End).unwrap();
        let ended = ride.end().await.unwrap();
        ended.devices.wait().await.unwrap();
        assert!(end.elapsed() < SOON, "{from:?}: {:?}", end.elapsed());
        let is_finished = || {
            let recorded = sink.recorded();
            recorded.session.as_ref().is_some_and(Session::is_finished)
        };
        assert!(!is_finished());
        connections.close().await.unwrap();
        assert!(end.elapsed() < SOON, "{from:?}: {:?}", end.elapsed());
        // Nothing is lost once the disk is back.
        disk.send(()).unwrap();
        let written = ended.recording.wait().await;
        assert!(written.error.is_none() && written.sink.is_some());
        assert!(is_finished());
        let recorded = sink.recorded();
        assert_eq!(recorded.session, ended.summary.map(|own| own.session));
        assert!(recorded.samples.len() >= 4);
        assert_eq!(recorded.events, ended.events);
    };
    // A slow end, and a folder that has hung since the second second.
    tokio::join!(ends(None), ends(Some(1)));
}

#[tokio::test]
async fn an_app_that_closes_in_a_ride_does_not_wait_for_the_disk_either() {
    let (connections, ride, disk, sink) = riding(Some(1)).await;
    let mut state = connections.state();
    let end = Instant::now();
    // The window has gone, and with it everybody who could ask for more.
    drop(ride.commands);
    let closed = tokio::spawn(connections.close());
    let gone = state.wait_for(|own| own.trainer.link != LinkState::Connected);
    let _ = timeout(SOON, gone).await.unwrap();
    closed.await.unwrap().unwrap();
    assert!(end.elapsed() < SOON, "{:?}", end.elapsed());
    sleep(Duration::from_millis(10)).await;
    assert_eq!(sink.recorded().samples.len(), 1);
    drop(disk);
}
