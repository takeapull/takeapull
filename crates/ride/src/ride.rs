//! One ride, start to end, as every client runs it.
//!
//! ```text
//! RidePlan::new      is this workout safe to ride at this FTP and cap?
//! Connections::ride  the engine on its task, wired to the devices
//!   commands  ◀──    UserCommand::Start, then whatever the rider does
//!   events    ──▶    what happens, each with its session second
//!   snapshots ──▶    the state, a few times a second
//! Ride::end          the summary, and the devices let go of
//! Recording::wait    the recorder, once the disk has everything
//! ```
//!
//! A client parses what the rider asked for, shows what comes out and
//! passes commands on. Nothing here prints or reads a key.

use takeapull_core::session::{Background, Event, OsFamily, SessionSink, Setup, Source};
use takeapull_core::workout::{Scaling, Workout, WorkoutError};
use takeapull_engine::{
    DeviceLink, Engine, EngineEvent, EngineHandle, MAX_INTENSITY_PCT, MIN_INTENSITY_PCT,
    RideConfig, RideEnd, RideSummary, Sleepless, Snapshot, UserCommand, spawn, system_clock,
};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

use crate::awake::sleepless;
use crate::devices::Closing;
use crate::recording::{Desk, Recording, beside};

/// The safety cap when the rider sets none: targets above it are refused
/// before the ride and held at it during the ride.
pub const DEFAULT_MAX_TARGET_W: u16 = 400;

/// The version of the app, with the commit it was built from where the build
/// knew it: `0.1.0+4781ac4f0`.
pub const VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), env!("TAKEAPULL_COMMIT"));

/// A workout checked against the rider's numbers: it can be played, and
/// none of its targets is above the safety cap.
#[derive(Debug, Clone, PartialEq)]
pub struct RidePlan {
    workout: Workout,
    scaling: Scaling,
    max_target_w: u16,
    background: Background,
}

/// Why a workout is not ridden as asked.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum PlanError {
    #[error("FTP must be above 0")]
    Ftp,
    #[error("intensity must be from {MIN_INTENSITY_PCT} to {MAX_INTENSITY_PCT} %")]
    Intensity,
    #[error("not a workout to ride: {0}")]
    Workout(#[from] WorkoutError),
    #[error("the workout asks for up to {peak_w} W, above the {cap_w} W safety cap")]
    AboveCap { peak_w: u32, cap_w: u16 },
}

impl RidePlan {
    /// Checks `workout` for a ride at `ftp_w` and `intensity_pct` percent
    /// of its targets, with no target above `max_target_w`.
    pub fn new(
        workout: Workout,
        ftp_w: u32,
        intensity_pct: u32,
        max_target_w: u16,
    ) -> Result<Self, PlanError> {
        if ftp_w == 0 {
            return Err(PlanError::Ftp);
        }
        if !(MIN_INTENSITY_PCT..=MAX_INTENSITY_PCT).contains(&intensity_pct) {
            return Err(PlanError::Intensity);
        }
        workout.validate()?;
        let plan = Self {
            scaling: Scaling::new(ftp_w).with_intensity_scale(intensity_pct),
            workout,
            max_target_w,
            background: Background::default(),
        };
        let peak_w = plan.peak_target_w();
        if peak_w > u32::from(max_target_w) {
            return Err(PlanError::AboveCap {
                peak_w,
                cap_w: max_target_w,
            });
        }
        Ok(plan)
    }

    /// The same, with what the session is to say of the rider.
    pub fn knowing(self, background: Background) -> Self {
        Self { background, ..self }
    }

    pub fn workout(&self) -> &Workout {
        &self.workout
    }

    /// The FTP and the intensity scaling the ride starts with.
    pub fn scaling(&self) -> Scaling {
        self.scaling
    }

    pub fn max_target_w(&self) -> u16 {
        self.max_target_w
    }

    /// The highest target of the workout, in whole watts as the trainer
    /// gets it; 0 when no step has a power target.
    pub fn peak_target_w(&self) -> u32 {
        let peak = self
            .workout
            .target_trace_w(self.scaling)
            .into_iter()
            .flatten()
            .fold(0.0, f64::max);
        // Saturating: a target beyond u32 is above any cap.
        peak.round() as u32
    }
}

/// What a session says about the setup it was recorded on, before its devices
/// say what they are.
fn setup() -> Setup {
    Setup {
        indoor: Some(true),
        source_app: Some("takeapull".into()),
        source_app_version: Some(VERSION.into()),
        os_family: OsFamily::current(),
        ..Setup::default()
    }
}

/// Tells the ride that the computer slept. The simulator has a clock of its
/// own, on which nobody sleeps.
fn clock_of(source: Source) -> Option<Sleepless> {
    let is_real = source != Source::Simulator;
    is_real.then(|| Box::new(sleepless) as Sleepless)
}

/// A ride in progress.
pub struct Ride<S> {
    /// Commands from the rider. The ride waits for [`UserCommand::Start`],
    /// then for the first pedal stroke. Dropping every sender ends it.
    pub commands: mpsc::UnboundedSender<UserCommand>,
    /// Everything that happens, in order, each with its session second.
    pub events: mpsc::UnboundedReceiver<EngineEvent>,
    /// The latest snapshot, a few times a second.
    pub snapshots: watch::Receiver<Snapshot>,
    task: JoinHandle<RideEnd<Desk<S>>>,
    recording: Recording<S>,
}

/// What is left when a ride is over.
pub struct Ended<S> {
    /// `None` when the ride ended before its first second: nothing was
    /// recorded.
    pub summary: Option<RideSummary>,
    /// Every event of the session, whether it is written or not.
    pub events: Vec<Event>,
    /// The devices, asked to stop and to give control back. Their links stay.
    pub devices: Closing,
    /// The recorder, which may still be writing: nothing has waited for it.
    pub recording: Recording<S>,
}

/// The engine's task died; the session is closed by recovery on the next
/// start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the engine failed")]
pub struct EngineFailed;

impl<S> Ride<S>
where
    S: SessionSink + Send + 'static,
{
    /// Starts the engine on the devices, recording into `sink`, which works
    /// beside it. Call it inside a tokio runtime; on the simulator, the
    /// runtime's clock is the ride's clock.
    pub(crate) fn new(
        plan: RidePlan,
        (trainer, heart_rate): (DeviceLink, DeviceLink),
        source: Source,
        sink: S,
    ) -> Result<Self, WorkoutError> {
        let (desk, recording) = beside(sink);
        let engine = Engine::new(
            RideConfig {
                workout: plan.workout,
                scaling: plan.scaling,
                max_target_w: Some(plan.max_target_w),
                // Random, derived from nothing.
                session_id: uuid::Uuid::new_v4().to_string(),
                source,
                setup: setup(),
                background: plan.background,
                heart_rate: true,
            },
            desk,
            system_clock(),
        )?;
        let EngineHandle {
            commands,
            events,
            snapshots,
            task,
        } = spawn(engine, trainer, Some(heart_rate), clock_of(source));
        Ok(Self {
            commands,
            events,
            snapshots,
            task,
            recording,
        })
    }

    /// Waits for the ride to end, which it does after an
    /// [`EventKind::Finished`], and lets go of the devices. It does not wait
    /// for the disk: that is up to [`Recording::wait`].
    ///
    /// [`EventKind::Finished`]: takeapull_engine::EventKind::Finished
    pub async fn end(self) -> Result<Ended<S>, EngineFailed> {
        let Ok(end) = self.task.await else {
            // The devices went with it. Recovery needs what it has recorded.
            self.recording.wait().await;
            return Err(EngineFailed);
        };
        Ok(Ended {
            summary: end.summary,
            events: end.sink.close(),
            devices: Closing::new(Some(end.trainer), end.heart_rate),
            recording: self.recording,
        })
    }
}

#[cfg(test)]
mod tests {
    use takeapull_core::session::{EndReason, MemorySink};
    use takeapull_core::workout::{Origin, Step, StepRole, TargetKind};
    use takeapull_engine::EventKind;
    use takeapull_sim::SimConfig;

    use super::*;
    use crate::{Connections, Known};

    fn workout(steps: &[(u32, f64)]) -> Workout {
        let mut w = Workout::new(Origin::UserCreated);
        for &(seconds, pct) in steps {
            w.push(Step::steady(
                StepRole::Work,
                seconds,
                TargetKind::PctFtp,
                pct,
            ));
        }
        w
    }

    #[test]
    fn a_plan_is_checked_against_the_cap() {
        let w = workout(&[(60, 50.0), (60, 105.0)]);
        let plan = RidePlan::new(w.clone(), 250, 100, 400).unwrap();
        // 105 % of 250 W is 262.5 W, sent as 263 W.
        assert_eq!(plan.peak_target_w(), 263);
        assert_eq!(plan.scaling(), Scaling::new(250));
        assert_eq!(plan.max_target_w(), 400);
        assert_eq!(plan.workout(), &w);
        assert!(RidePlan::new(w.clone(), 250, 100, 263).is_ok());
        let err = RidePlan::new(w.clone(), 250, 100, 262).unwrap_err();
        assert_eq!(
            err,
            PlanError::AboveCap {
                peak_w: 263,
                cap_w: 262
            }
        );
        assert_eq!(
            err.to_string(),
            "the workout asks for up to 263 W, above the 262 W safety cap"
        );
        // The intensity scaling counts: 150 % of 262.5 W is 394 W.
        assert_eq!(
            RidePlan::new(w.clone(), 250, 150, 300).unwrap_err(),
            PlanError::AboveCap {
                peak_w: 394,
                cap_w: 300
            }
        );
        assert!(RidePlan::new(w, 250, 50, 150).is_ok());
    }

    #[test]
    fn a_plan_needs_sane_numbers_and_a_playable_workout() {
        let w = workout(&[(60, 50.0)]);
        assert_eq!(
            RidePlan::new(w.clone(), 0, 100, 400).unwrap_err(),
            PlanError::Ftp
        );
        for pct in [0, 49, 151] {
            assert_eq!(
                RidePlan::new(w.clone(), 250, pct, 400).unwrap_err(),
                PlanError::Intensity
            );
        }
        assert!(matches!(
            RidePlan::new(Workout::new(Origin::UserCreated), 250, 100, 400).unwrap_err(),
            PlanError::Workout(_)
        ));
        // A workout without power targets has nothing to cap.
        let mut free = Workout::new(Origin::UserCreated);
        free.push(Step::free(StepRole::Work, 60));
        assert_eq!(RidePlan::new(free, 250, 100, 0).unwrap().peak_target_w(), 0);
    }

    #[test]
    fn a_real_ride_has_a_clock_that_goes_on_and_a_simulated_one_has_none() {
        assert!(clock_of(Source::Simulator).is_none());
        let clock = clock_of(Source::Native).unwrap();
        let (own, other) = (clock(), std::time::Instant::now());
        std::thread::sleep(std::time::Duration::from_millis(50));
        // As fast as any other while nobody sleeps.
        let (own, other) = (clock() - own, other.elapsed());
        assert!(own.abs_diff(other).as_millis() < 20, "{own:?}, {other:?}");
    }

    #[test]
    fn the_setup_names_no_device() {
        let setup = setup();
        assert_eq!(setup.trainer_make, None);
        assert_eq!(setup.trainer_model, None);
        assert_eq!(setup.trainer_firmware, None);
        assert_eq!(setup.control_protocol, None);
        assert_eq!(setup.source_app.as_deref(), Some("takeapull"));
        let version = setup.source_app_version.unwrap();
        assert!(version.starts_with(env!("CARGO_PKG_VERSION")), "{version}");
        assert_eq!(setup.indoor, Some(true));
        assert!(setup.os_family.is_some());
    }

    /// A whole ride through the runner, on the simulator and tokio's
    /// paused clock.
    #[tokio::test(start_paused = true)]
    async fn a_ride_on_the_simulator_from_plan_to_shutdown() {
        let plan = RidePlan::new(workout(&[(30, 60.0), (30, 80.0)]), 250, 100, 400).unwrap();
        let background = Background {
            max_hr: Some(190),
            ..Background::default()
        };
        let plan = plan.knowing(background.clone());
        let config = SimConfig::default();
        let known = Known {
            trainer: Some(config.trainer_identity.clone()),
            heart_rate: Some(config.heart_rate_identity.clone()),
        };
        let (connections, _) = Connections::simulator(vec![config], known);
        let sink = MemorySink::new();
        let mut ride = connections.ride(plan, sink.clone()).unwrap();
        ride.commands.send(UserCommand::Start).unwrap();
        let mut events = Vec::new();
        while let Some(event) = ride.events.recv().await {
            let done = matches!(event.kind, EventKind::Finished { .. });
            events.push(event);
            if done {
                break;
            }
        }
        let ended = ride.end().await.unwrap();
        assert_eq!(ended.devices.wait().await, Ok(()));
        assert_eq!(connections.close().await, Ok(()));

        let summary = ended.summary.unwrap();
        assert_eq!(summary.session.end_reason, Some(EndReason::Completed));
        assert_eq!(summary.session.completed, Some(true));
        assert_eq!(summary.session.elapsed_s, Some(60));
        assert_eq!(summary.session.background, background);
        assert_eq!(summary.session.source, Source::Simulator);
        assert_eq!(summary.session.setup.control_protocol, None);
        assert_eq!(
            summary.session.setup.source_app.as_deref(),
            Some("takeapull")
        );
        // A random id, not a fixed one.
        assert_eq!(summary.session.session_id.len(), 36);

        // Every event carries its second: none before the first pedal
        // stroke, the row's own for a second, and never one going back.
        let started = events
            .iter()
            .position(|e| e.kind == EventKind::Started)
            .unwrap();
        assert!(events[..started].iter().all(|e| e.t_s.is_none()));
        assert_eq!(events[started].t_s, Some(0));
        let stamps: Vec<u32> = events[started..].iter().filter_map(|e| e.t_s).collect();
        assert_eq!(stamps.len(), events.len() - started);
        assert!(stamps.windows(2).all(|w| w[0] <= w[1]), "{stamps:?}");
        for event in &events {
            if let EventKind::Second { sample, .. } = &event.kind {
                assert_eq!(event.t_s, Some(sample.t_s));
            }
        }
        let step_two = events
            .iter()
            .find(|e| e.kind == EventKind::StepStarted { index: 1 })
            .unwrap();
        assert_eq!(step_two.t_s, Some(30));
        assert_eq!(events.last().unwrap().t_s, Some(59));
        // The recorder got the same seconds.
        let recorded = sink.recorded().clone();
        assert_eq!(recorded.samples.len(), 60);
        assert_eq!(recorded.events.last().map(|e| e.t_s), Some(59));
    }
}
