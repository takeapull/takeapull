//! Runs an [`Engine`] as a tokio task between the devices and a client.

use std::time::Duration;

use takeapull_core::device::{Command, DeviceEvent, Status};
use takeapull_core::session::SessionSink;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, MissedTickBehavior, interval, sleep_until};

use crate::engine::{Engine, Input, Output};
use crate::event::{EngineEvent, EventKind, RideSummary, UserCommand};
use crate::view::Snapshot;

/// How often a fresh snapshot is published, on the engine's clock. Another
/// one comes just before every event, so that a client told of something
/// finds it in the snapshot already.
pub const SNAPSHOT_EVERY: Duration = Duration::from_millis(250);

/// The ride looks at the clock at least every [`SNAPSHOT_EVERY`]. If it has
/// not done so for this long, the computer slept. One that is only busy
/// comes back sooner.
pub const CLOCK_GAP: Duration = Duration::from_secs(10);

/// A clock from any beginning that goes on while the computer sleeps, and
/// that nobody can set. The one of the engine stands still meanwhile on some
/// systems and not on others.
pub type Sleepless = Box<dyn Fn() -> Duration + Send>;

/// The channels of one device: a Bluetooth one or a simulated one. Whoever
/// opens the device builds the link from its channels; `takeapull-ride`
/// does it for both kinds.
pub struct DeviceLink {
    /// Commands to the device. Dropping it shuts the device down.
    pub commands: mpsc::UnboundedSender<Command>,
    /// Events from the device. Closed once the device has shut down.
    pub events: mpsc::UnboundedReceiver<DeviceEvent>,
}

/// A running engine.
pub struct EngineHandle<S> {
    /// Commands from the rider. Dropping every sender ends the ride.
    pub commands: mpsc::UnboundedSender<UserCommand>,
    /// Everything that happens, in order.
    pub events: mpsc::UnboundedReceiver<EngineEvent>,
    /// The latest snapshot, a few times a second and with every event.
    pub snapshots: watch::Receiver<Snapshot>,
    /// Ends with the ride.
    pub task: JoinHandle<RideEnd<S>>,
}

/// What is left when a ride is over. The devices are handed back still
/// running, for the caller to shut down.
pub struct RideEnd<S> {
    /// `None` when the ride ended before its first second.
    pub summary: Option<RideSummary>,
    pub sink: S,
    pub trainer: DeviceLink,
    pub heart_rate: Option<DeviceLink>,
}

/// The engine's clock: tokio time since the start. Beside it goes one that
/// tells whether the computer slept.
struct Clock {
    origin: Instant,
    sleepless: Option<Sleepless>,
    /// When both were looked at last, this one first.
    last: (Duration, Duration),
}

impl Clock {
    fn new(sleepless: Option<Sleepless>) -> Self {
        Self {
            origin: Instant::now(),
            last: (
                Duration::ZERO,
                sleepless.as_ref().map(|own| own()).unwrap_or_default(),
            ),
            sleepless,
        }
    }

    /// Whether the computer slept since this was asked last. To be asked
    /// before everything that is done with the ride.
    fn gap(&mut self) -> Option<Input> {
        let seen = (self.now(), self.sleepless.as_ref()?());
        let last = std::mem::replace(&mut self.last, seen);
        let length = seen.1.saturating_sub(last.1);
        (length >= CLOCK_GAP).then(|| Input::ClockGap {
            length,
            counted: seen.0.saturating_sub(last.0),
        })
    }

    fn now(&self) -> Duration {
        Instant::now().saturating_duration_since(self.origin)
    }

    fn instant(&self, at: Duration) -> Instant {
        self.origin + at
    }
}

/// Starts `engine` on its own task, on tokio's clock. A ride on the
/// simulator that runs faster than real time shares one clock with the
/// simulator: a paused tokio clock, as `takeapull_sim::run_scaled` paces
/// it, or as tests advance it.
///
/// `sleepless`: with it the session says where the computer slept. `None`
/// for a ride on a clock of its own, which knows no sleep.
pub fn spawn<S>(
    engine: Engine<S>,
    trainer: DeviceLink,
    heart_rate: Option<DeviceLink>,
    sleepless: Option<Sleepless>,
) -> EngineHandle<S>
where
    S: SessionSink + Send + 'static,
{
    let (commands, command_rx) = mpsc::unbounded_channel();
    let (event_tx, events) = mpsc::unbounded_channel();
    let clock = Clock::new(sleepless);
    let (snapshot_tx, snapshots) = watch::channel(engine.snapshot(clock.now()));
    let task = tokio::spawn(run(
        engine,
        trainer,
        heart_rate,
        command_rx,
        event_tx,
        snapshot_tx,
        clock,
    ));
    EngineHandle {
        commands,
        events,
        snapshots,
        task,
    }
}

async fn next_event(link: Option<&mut DeviceLink>) -> Option<DeviceEvent> {
    match link {
        Some(link) => link.events.recv().await,
        None => std::future::pending().await,
    }
}

async fn run<S: SessionSink>(
    mut engine: Engine<S>,
    mut trainer: DeviceLink,
    mut heart_rate: Option<DeviceLink>,
    mut commands: mpsc::UnboundedReceiver<UserCommand>,
    events: mpsc::UnboundedSender<EngineEvent>,
    snapshots: watch::Sender<Snapshot>,
    mut clock: Clock,
) -> RideEnd<S> {
    let mut trainer_open = true;
    let mut hr_open = heart_rate.is_some();
    let mut commands_open = true;
    let mut summary = None;
    let mut snapshot_tick = interval(SNAPSHOT_EVERY);
    snapshot_tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        let deadline = engine.next_deadline();
        let wake = deadline.map(|d| clock.instant(d));
        // Biased, so inputs at the same instant are always taken in the
        // same order and a simulated ride repeats exactly.
        let input = tokio::select! {
            biased;
            command = commands.recv(), if commands_open => {
                let command = command.unwrap_or_else(|| {
                    commands_open = false;
                    UserCommand::End
                });
                Some(Input::User(command))
            }
            event = trainer.events.recv(), if trainer_open => {
                let event = event.unwrap_or_else(|| {
                    // The device task is gone: as good as lost for good.
                    trainer_open = false;
                    DeviceEvent::Status(Status::Lost)
                });
                Some(Input::Trainer(event))
            }
            event = next_event(heart_rate.as_mut()), if hr_open => {
                let event = event.unwrap_or_else(|| {
                    hr_open = false;
                    DeviceEvent::Status(Status::Lost)
                });
                Some(Input::HeartRate(event))
            }
            _ = sleep_until(wake.unwrap_or_else(far_future)), if wake.is_some() => Some(Input::Tick),
            _ = snapshot_tick.tick() => None,
        };
        let gap = clock.gap();
        let now = match input {
            Some(Input::Tick) => clock.now().max(deadline.unwrap_or_default()),
            _ => clock.now(),
        };
        let shows = input.is_none();
        let inputs = [gap, input].into_iter().flatten();
        let outputs: Vec<_> = inputs.flat_map(|own| engine.handle(now, own)).collect();
        if shows {
            snapshots.send_replace(engine.snapshot(now));
        }
        if outputs.iter().any(|o| matches!(o, Output::Event(_))) {
            snapshots.send_replace(engine.snapshot(clock.now()));
        }
        for output in outputs {
            match output {
                Output::Trainer(command) => {
                    let _ = trainer.commands.send(command);
                }
                Output::Event(event) => {
                    if let EventKind::Finished { summary: s } = &event.kind {
                        summary = s.as_deref().cloned();
                    }
                    // Nobody listening is not an error: the ride is still
                    // recorded.
                    let _ = events.send(event);
                }
            }
        }
        if engine.is_finished() {
            break;
        }
    }
    RideEnd {
        summary,
        sink: engine.into_sink(),
        trainer,
        heart_rate,
    }
}

fn far_future() -> Instant {
    Instant::now() + Duration::from_secs(86_400)
}
