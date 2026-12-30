//! What clients send to the engine and what it tells them.

use takeapull_core::device::{Notice, Refusal, Request, Status};
use takeapull_core::session::{EndReason, PauseCause, Sample, Sensor, Session, SessionSummary};

use crate::view::Metrics;

/// A command from the rider, through a client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UserCommand {
    /// Start the ride. The first second is recorded once the rider pedals.
    Start,
    /// Pause until [`UserCommand::Resume`], or until the rider pedals again
    /// after the pedals have stood still for 3 s in this pause.
    Pause,
    Resume,
    /// Pause when riding, resume when paused.
    TogglePause,
    /// Go to the start of the next step; after the last step, the end.
    SkipStep,
    /// Raise every power target by 1 % of the workout's.
    IntensityUp,
    /// Lower every power target by 1 % of the workout's.
    IntensityDown,
    /// End the ride.
    End,
}

/// Why a [`UserCommand`] was not carried out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CommandRefusal {
    /// A ride does not resume while the trainer is lost: it stays paused
    /// until the trainer is back. Ending the ride and skipping a step still
    /// work.
    TrainerLost,
}

/// Where a ride stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RideState {
    /// Not started.
    Ready,
    /// Started; waiting for the rider to pedal. Nothing is recorded yet.
    Starting,
    Riding,
    Paused(PauseCause),
    Finished(EndReason),
}

impl RideState {
    /// Whether a session is being recorded.
    pub fn is_active(self) -> bool {
        matches!(self, Self::Riding | Self::Paused(_))
    }

    /// Lower-case name, for logs and JSON: `ready`, `starting`, `riding`,
    /// `paused`, `finished`.
    pub fn key(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Starting => "starting",
            Self::Riding => "riding",
            Self::Paused(_) => "paused",
            Self::Finished(_) => "finished",
        }
    }
}

/// A finished session and its metrics.
#[derive(Debug, Clone, PartialEq)]
pub struct RideSummary {
    /// As written at the end.
    pub session: Session,
    pub metrics: Metrics,
    /// What the rows add up to, as handed to the recorder: the histograms
    /// behind time in zone, the power curve and the result of every step.
    pub session_summary: SessionSummary,
}

/// Something that happened, and when.
#[derive(Debug, Clone, PartialEq)]
pub struct EngineEvent {
    /// The session second it happened in: the `t_s` of the stream row being
    /// recorded at that moment, and of the entry in the session's event log
    /// when the event has one. Once the session is over, its last second.
    /// `None` before the first second starts.
    pub t_s: Option<u32>,
    pub kind: EventKind,
}

/// What happened. Events that `docs/dataset.md` lists are also written to
/// the session's event log, with the same meaning.
#[derive(Debug, Clone, PartialEq)]
pub enum EventKind {
    /// The rider pedalled after the start: the first second is under way.
    Started,
    StepStarted {
        index: usize,
    },
    Paused {
        cause: PauseCause,
    },
    Resumed {
        cause: PauseCause,
        paused_s: u32,
    },
    /// A command was not carried out. Not recorded: nothing changed.
    CommandRefused {
        command: UserCommand,
        reason: CommandRefusal,
    },
    StepSkipped {
        from: usize,
        /// `None` when the last step was skipped.
        to: Option<usize>,
    },
    IntensityChanged {
        from_pct: u32,
        to_pct: u32,
    },
    /// A target was limited to what the trainer accepts or to the safety
    /// cap. Once per run of clamped seconds.
    TargetClamped {
        requested_w: u16,
        applied_w: u16,
    },
    /// A step without a power target begins: the workout asks for none any
    /// more. Whether the trainer holds what is asked is in
    /// [`Snapshot::erg`](crate::Snapshot::erg).
    ErgOff,
    ErgOn {
        target_w: u16,
    },
    /// Cadence collapsed under a power target.
    ErgStall {
        target_w: u16,
        cadence_rpm: f64,
    },
    SensorDropped {
        sensor: Sensor,
    },
    SensorReconnected {
        sensor: Sensor,
        dropped_s: u32,
    },
    DeviceStatus {
        sensor: Sensor,
        status: Status,
    },
    /// Told once for every kind of request, until the trainer holds a target
    /// again: it is asked for the next one all the same.
    DeviceRefused {
        sensor: Sensor,
        request: Request,
        reason: Refusal,
    },
    DeviceNotice {
        notice: Notice,
    },
    /// A second was recorded.
    Second {
        sample: Sample,
        /// 3-second power at this row: the mean power of this row and the
        /// two before it, rows that are paused or without power left out.
        /// See [`takeapull_core::metrics::Power3s`]. `None` while the
        /// trainer is lost, whatever the rows before.
        power_3s_w: Option<f64>,
        state: RideState,
    },
    /// The recorder could not write. The ride goes on; what could not be
    /// written is lost.
    RecorderFailed {
        error: String,
    },
    /// The ride is over. `None` when it ended before the first second.
    Finished {
        summary: Option<Box<RideSummary>>,
    },
}
