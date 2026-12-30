//! Workouts: a flat list of steps in the shape of `workout` and
//! `workout_step` in `docs/dataset.md`.
//!
//! Repeats are expanded when a workout is built: every pass of a repeated
//! block is its own step, tagged with the block's [`Step::block_id`] and the
//! pass in [`Step::repeat_index`]. What the engine plays is therefore a
//! plain walk over [`Workout::steps`].
//!
//! - [`Workout::target_w_at`]: the target in watts at any second.
//! - [`StepCursor`]: where each second falls, for a player that follows the
//!   workout second by second.
//! - [`Workout::id`]: the content hash that joins the same workout across
//!   files.
//! - [`Workout::planned`]: planned duration, intensity and load.
//! - [`Workout::level`]: how demanding the workout is within its zone.
//! - [`Shape`] and [`Category::code`]: the words of a composed title.

mod id;
mod level;
mod play;
mod shape;

use serde::{Deserialize, Serialize};

use crate::value::value_enum;

pub use id::{ID_VERSION, WorkoutId};
pub use level::{
    ENDURANCE_CEILING, Fatigue, LEVEL_VERSION, LEVEL_ZONES, Level, RECOVERY_CEILING, RESERVE_FTP_S,
    SLOW_BASE, SLOW_EXPONENT, STRAIN_CLEAR_S, STRAIN_SHARE, level_of_demand, level_step,
    zone_floor_pct,
};
pub use play::{PlannedMetrics, Position, Scaling, StepCursor};
pub use shape::Shape;

value_enum! {
    /// What a step asks of the trainer.
    pub enum StepKind ("step kind", Later) {
        /// One target for the whole step.
        Steady = "steady",
        /// A target that moves linearly from `target_start` to `target_end`.
        Ramp = "ramp",
        /// No target: the rider chooses the effort and ERG is off.
        Free = "free",
        /// No target: the rider rests or soft-pedals.
        Rest = "rest",
    }
}

value_enum! {
    /// What a step is for.
    pub enum StepRole ("step role", Later) {
        Warmup = "warmup",
        Work = "work",
        Recovery = "recovery",
        Cooldown = "cooldown",
        Test = "test",
    }
}

value_enum! {
    /// The unit of a step's target.
    pub enum TargetKind ("target kind", Later) {
        /// Percent of FTP: 95 means 95 %.
        PctFtp = "pct_ftp",
        /// Absolute watts.
        Watts = "watts",
        /// Percent of maximum heart rate.
        PctMaxHr = "pct_max_hr",
        /// Rating of perceived exertion, 0 to 10.
        Rpe = "rpe",
        /// Simulated grade in percent.
        Slope = "slope",
        /// Resistance level in percent.
        Resistance = "resistance",
        /// No target; used by free and rest steps.
        None = "none",
    }
}

value_enum! {
    /// The training category of a workout.
    pub enum Category ("workout category", Later) {
        Recovery = "recovery",
        Endurance = "endurance",
        Tempo = "tempo",
        SweetSpot = "sweet_spot",
        Threshold = "threshold",
        Vo2max = "vo2max",
        Anaerobic = "anaerobic",
        Sprint = "sprint",
        Mixed = "mixed",
        TestRamp = "test_ramp",
        Test20min = "test_20min",
        FreeRide = "free_ride",
    }
}

value_enum! {
    /// Where a workout came from.
    pub enum Origin ("workout origin", Later) {
        OpenLibrary = "open_library",
        UserCreated = "user_created",
        ImportedZwo = "imported_zwo",
        ImportedErg = "imported_erg",
        ImportedMrc = "imported_mrc",
        ImportedFit = "imported_fit",
        Generated = "generated",
        Unknown = "unknown",
    }
}

impl TargetKind {
    /// Whether the engine can turn this target into watts.
    pub const fn is_power(self) -> bool {
        matches!(self, Self::PctFtp | Self::Watts)
    }
}

/// One step of a workout: a row of `workout_step` without the workout ID
/// and the step index, which are the step's position.
///
/// Targets are in the unit of [`Self::target_kind`]; a share of FTP is in
/// percent (95, not 0.95). Free and rest steps have no target. Build steps
/// with [`Step::steady`], [`Step::ramp`], [`Step::free`] and [`Step::rest`];
/// [`Workout::validate`] checks a step built by hand.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub kind: StepKind,
    pub role: StepRole,
    pub duration_s: u32,
    pub target_kind: TargetKind,
    pub target_start: Option<f64>,
    /// Equal to `target_start` for a steady step.
    pub target_end: Option<f64>,
    /// Cadence range in rpm; a single cadence has `low == high`.
    pub cadence_low: Option<u32>,
    pub cadence_high: Option<u32>,
    /// The repeat block this step belongs to, numbered from 0 in order of
    /// appearance. `None` outside a repeat.
    pub block_id: Option<u32>,
    /// The pass through the block, from 0. `None` outside a repeat.
    pub repeat_index: Option<u32>,
}

impl Step {
    /// One target for the whole step.
    pub fn steady(role: StepRole, duration_s: u32, target_kind: TargetKind, target: f64) -> Self {
        Self::new(
            StepKind::Steady,
            role,
            duration_s,
            target_kind,
            Some(target),
            Some(target),
        )
    }

    /// A target that moves linearly from `start` to `end`.
    pub fn ramp(
        role: StepRole,
        duration_s: u32,
        target_kind: TargetKind,
        start: f64,
        end: f64,
    ) -> Self {
        Self::new(
            StepKind::Ramp,
            role,
            duration_s,
            target_kind,
            Some(start),
            Some(end),
        )
    }

    /// No target: the rider chooses the effort.
    pub fn free(role: StepRole, duration_s: u32) -> Self {
        Self::new(
            StepKind::Free,
            role,
            duration_s,
            TargetKind::None,
            None,
            None,
        )
    }

    /// No target: the rider rests.
    pub fn rest(duration_s: u32) -> Self {
        Self::new(
            StepKind::Rest,
            StepRole::Recovery,
            duration_s,
            TargetKind::None,
            None,
            None,
        )
    }

    /// The same step with a cadence range in rpm.
    pub fn with_cadence(mut self, low: u32, high: u32) -> Self {
        self.cadence_low = Some(low);
        self.cadence_high = Some(high);
        self
    }

    fn new(
        kind: StepKind,
        role: StepRole,
        duration_s: u32,
        target_kind: TargetKind,
        target_start: Option<f64>,
        target_end: Option<f64>,
    ) -> Self {
        Self {
            kind,
            role,
            duration_s,
            target_kind,
            target_start,
            target_end,
            cadence_low: None,
            cadence_high: None,
            block_id: None,
            repeat_index: None,
        }
    }

    /// What is wrong with this step, if anything.
    fn problem(&self) -> Option<&'static str> {
        if self.duration_s == 0 {
            return Some("duration is zero");
        }
        match self.kind {
            StepKind::Steady | StepKind::Ramp => {
                let (Some(start), Some(end)) = (self.target_start, self.target_end) else {
                    return Some("steady and ramp steps need a start and an end target");
                };
                if self.target_kind == TargetKind::None {
                    return Some("steady and ramp steps need a target kind");
                }
                if !start.is_finite() || !end.is_finite() {
                    return Some("target is not a finite number");
                }
                if self.target_kind != TargetKind::Slope && (start < 0.0 || end < 0.0) {
                    return Some("target is negative");
                }
                if self.kind == StepKind::Steady && start != end {
                    return Some("steady step has different start and end targets");
                }
            }
            StepKind::Free | StepKind::Rest => {
                if self.target_kind != TargetKind::None
                    || self.target_start.is_some()
                    || self.target_end.is_some()
                {
                    return Some("free and rest steps have no target");
                }
            }
            StepKind::Later(_) => return Some("this version does not know this kind of step"),
        }
        match (self.cadence_low, self.cadence_high) {
            (None, None) => {}
            (Some(low), Some(high)) if low <= high => {}
            (Some(_), Some(_)) => return Some("cadence low is above cadence high"),
            _ => return Some("cadence needs both low and high"),
        }
        if self.block_id.is_some() != self.repeat_index.is_some() {
            return Some("block ID and repeat index go together");
        }
        None
    }
}

/// A workout: a prescription the engine can play.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Workout {
    pub name: Option<String>,
    pub description: Option<String>,
    pub category: Option<Category>,
    pub origin: Origin,
    /// Repeats expanded, in playing order.
    pub steps: Vec<Step>,
}

/// A workout that cannot be played.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorkoutError {
    #[error("workout has no steps")]
    Empty,
    #[error("step {index}: {problem}")]
    InvalidStep { index: usize, problem: &'static str },
}

impl Workout {
    /// An empty workout without name, description or category.
    pub fn new(origin: Origin) -> Self {
        Self {
            name: None,
            description: None,
            category: None,
            origin,
            steps: Vec::new(),
        }
    }

    /// Appends one step outside any repeat.
    pub fn push(&mut self, step: Step) -> &mut Self {
        self.steps.push(step);
        self
    }

    /// Appends `count` passes over `pattern` as a new repeat block. Each
    /// appended step carries the new block ID and its pass, from 0.
    pub fn push_repeat(&mut self, count: u32, pattern: &[Step]) -> &mut Self {
        if count == 0 || pattern.is_empty() {
            return self;
        }
        let block_id = self.next_block_id();
        for pass in 0..count {
            for step in pattern {
                self.steps.push(Step {
                    block_id: Some(block_id),
                    repeat_index: Some(pass),
                    ..step.clone()
                });
            }
        }
        self
    }

    /// The ID a new repeat block gets: one past the highest in use.
    pub fn next_block_id(&self) -> u32 {
        self.steps
            .iter()
            .filter_map(|s| s.block_id)
            .max()
            .map_or(0, |id| id + 1)
    }

    /// Total duration in seconds.
    pub fn duration_s(&self) -> u32 {
        self.steps
            .iter()
            .fold(0u32, |sum, s| sum.saturating_add(s.duration_s))
    }

    /// Checks that the workout has steps and that each step is consistent:
    /// a positive duration, targets that match the step kind, a cadence
    /// range with low at most high, block ID and repeat index together.
    pub fn validate(&self) -> Result<(), WorkoutError> {
        if self.steps.is_empty() {
            return Err(WorkoutError::Empty);
        }
        for (index, step) in self.steps.iter().enumerate() {
            if let Some(problem) = step.problem() {
                return Err(WorkoutError::InvalidStep { index, problem });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn three_by_twelve() -> Workout {
        let mut w = Workout::new(Origin::UserCreated);
        w.push(Step::ramp(
            StepRole::Warmup,
            600,
            TargetKind::PctFtp,
            50.0,
            75.0,
        ))
        .push_repeat(
            3,
            &[
                Step::steady(StepRole::Work, 720, TargetKind::PctFtp, 95.0),
                Step::steady(StepRole::Recovery, 300, TargetKind::PctFtp, 50.0),
            ],
        )
        .push(Step::ramp(
            StepRole::Cooldown,
            600,
            TargetKind::PctFtp,
            75.0,
            50.0,
        ));
        w
    }

    #[test]
    fn repeats_expand_into_tagged_steps() {
        let w = three_by_twelve();
        assert_eq!(w.steps.len(), 8);
        assert_eq!(w.duration_s(), 600 + 3 * (720 + 300) + 600);
        let tags: Vec<_> = w
            .steps
            .iter()
            .map(|s| (s.block_id, s.repeat_index))
            .collect();
        assert_eq!(
            tags,
            [
                (None, None),
                (Some(0), Some(0)),
                (Some(0), Some(0)),
                (Some(0), Some(1)),
                (Some(0), Some(1)),
                (Some(0), Some(2)),
                (Some(0), Some(2)),
                (None, None),
            ]
        );
        assert_eq!(w.next_block_id(), 1);
        assert_eq!(w.validate(), Ok(()));
    }

    #[test]
    fn second_repeat_gets_next_block_id() {
        let mut w = three_by_twelve();
        w.push_repeat(
            2,
            &[Step::steady(StepRole::Work, 30, TargetKind::PctFtp, 150.0)],
        );
        assert_eq!(w.steps.last().unwrap().block_id, Some(1));
        assert_eq!(w.steps.last().unwrap().repeat_index, Some(1));
    }

    #[test]
    fn validation_names_the_step() {
        let mut w = three_by_twelve();
        w.steps[3].target_end = Some(96.0);
        assert_eq!(
            w.validate(),
            Err(WorkoutError::InvalidStep {
                index: 3,
                problem: "steady step has different start and end targets"
            })
        );
        assert_eq!(
            Workout::new(Origin::Unknown).validate(),
            Err(WorkoutError::Empty)
        );

        let mut bad = Step::free(StepRole::Work, 60);
        bad.target_start = Some(1.0);
        assert!(bad.problem().is_some());
        assert!(Step::rest(0).problem().is_some());
        assert!(
            Step::free(StepRole::Work, 1)
                .with_cadence(100, 90)
                .problem()
                .is_some()
        );
    }

    #[test]
    fn enums_use_dataset_values() {
        assert_eq!(Category::Test20min.as_str(), "test_20min");
        assert_eq!(Category::SweetSpot.to_string(), "sweet_spot");
        assert_eq!("pct_max_hr".parse::<TargetKind>(), Ok(TargetKind::PctMaxHr));
        assert!("PctFtp".parse::<TargetKind>().is_err());
        for kind in TargetKind::ALL {
            let json = serde_json::to_string(kind).unwrap();
            assert_eq!(json, format!("\"{}\"", kind.as_str()));
            assert_eq!(serde_json::from_str::<TargetKind>(&json).unwrap(), *kind);
        }
        assert_eq!(Origin::ALL.len(), 8);
        assert_eq!(Category::ALL.len(), 12);
    }

    #[test]
    fn step_serialises_with_dataset_field_names() {
        let step = Step::steady(StepRole::Work, 720, TargetKind::PctFtp, 95.0).with_cadence(85, 95);
        let json = serde_json::to_value(&step).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "kind": "steady",
                "role": "work",
                "duration_s": 720,
                "target_kind": "pct_ftp",
                "target_start": 95.0,
                "target_end": 95.0,
                "cadence_low": 85,
                "cadence_high": 95,
                "block_id": null,
                "repeat_index": null,
            })
        );
    }
}
