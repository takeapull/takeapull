//! What a client shows: the snapshot of a ride and its metrics.

use takeapull_core::device::Status;
use takeapull_core::session::SessionSummary;
use takeapull_core::workout::{Scaling, StepKind, StepRole, Workout};

use crate::event::RideState;

/// Session metrics so far, over the seconds outside pauses; a second
/// without a value is skipped for that value. Read from the session's
/// [`SessionSummary`], which holds what they are computed from.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Metrics {
    /// Seconds outside pauses.
    pub riding_s: u32,
    pub work_kj: f64,
    pub average_power_w: Option<f64>,
    pub max_power_w: Option<f64>,
    pub weighted_power_w: Option<f64>,
    pub intensity: Option<f64>,
    pub load: Option<f64>,
    pub average_hr_bpm: Option<f64>,
    pub max_hr_bpm: Option<f64>,
    /// From cadence in whole rpm, as the summary counts it.
    pub average_cadence_rpm: Option<f64>,
}

impl Metrics {
    /// The metrics of a summary, for the FTP it was made for.
    pub fn of(summary: &SessionSummary) -> Self {
        Self {
            riding_s: u32::try_from(summary.riding_s).unwrap_or(u32::MAX),
            work_kj: summary.work_kj(),
            average_power_w: summary.average_power_w(),
            max_power_w: summary.max_power_w().map(f64::from),
            weighted_power_w: summary.weighted_power_w(),
            intensity: summary.intensity(),
            load: summary.load,
            average_hr_bpm: summary.average_hr_bpm(),
            max_hr_bpm: summary.max_hr_bpm().map(f64::from),
            average_cadence_rpm: summary.average_cadence_rpm(),
        }
    }
}

/// A step of the workout as the rider sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StepView {
    pub index: usize,
    pub kind: StepKind,
    pub role: StepRole,
    pub duration_s: u32,
    /// Seconds of the step played; 0 for a step not started.
    pub elapsed_s: u32,
    pub remaining_s: u32,
    /// Power targets at the start and the end of the step, in watts, at the
    /// intensity scaling now. `None` without a power target.
    pub start_w: Option<f64>,
    pub end_w: Option<f64>,
}

impl StepView {
    pub(crate) fn of(workout: &Workout, index: usize, elapsed_s: u32, scaling: Scaling) -> Self {
        let step = &workout.steps[index];
        Self {
            index,
            kind: step.kind,
            role: step.role,
            duration_s: step.duration_s,
            elapsed_s,
            remaining_s: step.duration_s.saturating_sub(elapsed_s),
            start_w: step.target_w_at(0, scaling),
            end_w: step.target_w_at(step.duration_s.saturating_sub(1), scaling),
        }
    }
}

/// A device as the rider sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceView {
    /// `None` until the device reports.
    pub status: Option<Status>,
    /// Its readings stopped: the link dropped or nothing came for 5 s.
    pub dropped: bool,
}

/// What ends a pause, as things stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResumeBy {
    /// Only the rider's command: the pause was made by hand, and the pedals
    /// have not stood still for 3 s in it.
    Command,
    /// The next pedal stroke. The command works as well.
    Pedalling,
}

/// What the trainer is asked to do, and whether it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ErgView {
    /// The trainer has confirmed a power target of the app and holds it.
    /// False with a `target_w` means that it does not do what it is asked:
    /// it refused, does not answer, was taken over by another app, or is lost.
    pub on: bool,
    /// It leaves what it is asked without an answer, although its link is up:
    /// it may hold the target, the one before or none. False for one that
    /// refused.
    pub silent: bool,
    /// The trainer may hold a target of the app, and nobody knows: its link went,
    /// or it does not answer. True until it confirms one again or lets go. False
    /// for the moment in which the first target after none is on its way.
    pub unsure: bool,
    /// The target asked for, in watts.
    pub target_w: Option<u16>,
    /// Easing to the target at the start or after a pause, or held low in a
    /// pause.
    pub easing: bool,
    /// The target is limited by the trainer's range or the safety cap.
    pub clamped: bool,
}

/// The state of a ride at one moment. Clients render it; it holds no
/// workout logic.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub state: RideState,
    /// What ends the pause, when paused. `None` while the trainer is lost:
    /// nothing does until it is back. One that is linked and says nothing is
    /// not: many a trainer says nothing while the pedals stand still.
    pub resume_by: Option<ResumeBy>,
    /// Session seconds started, pauses included.
    pub elapsed_s: u32,
    /// Workout seconds played.
    pub position_s: u32,
    pub workout_duration_s: u32,
    pub step: Option<StepView>,
    pub next_step: Option<StepView>,
    pub step_count: usize,
    /// The power target now, in watts, as asked of the trainer; whether it
    /// holds it says [`ErgView::on`]. Before the first pedal stroke that is
    /// the lowest one it takes, and not yet a target of the workout.
    pub target_w: Option<u16>,
    /// The last power reading, if under 2 s old.
    pub power_w: Option<i32>,
    /// 3-second power at the last row recorded: the value the last
    /// [`EventKind::Second`] carried. `None` while no session is recorded.
    ///
    /// [`EventKind::Second`]: crate::EventKind::Second
    pub power_3s_w: Option<f64>,
    pub cadence_rpm: Option<f64>,
    pub hr_bpm: Option<u16>,
    pub speed_kph: Option<f64>,
    pub trainer: DeviceView,
    /// `None` when the ride has no heart-rate sensor.
    pub heart_rate: Option<DeviceView>,
    pub metrics: Metrics,
    pub erg: ErgView,
    /// Intensity scaling now, in percent.
    pub intensity_pct: u32,
}
