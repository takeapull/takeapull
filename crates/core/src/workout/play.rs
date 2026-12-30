//! Playing a workout: where a second falls, its target in watts, and the
//! planned metrics of the whole target trace.

use serde::{Deserialize, Serialize};

use super::{Step, StepKind, TargetKind, Workout};
use crate::metrics;

/// The rider's FTP and the intensity scaling chosen for a ride. Matches
/// `ftp_used_w` and `intensity_scale_pct` in a `session` row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scaling {
    pub ftp_w: u32,
    /// Percent applied to every power target, 100 by default.
    pub intensity_scale_pct: u32,
}

impl Scaling {
    /// The given FTP at 100 % intensity scaling.
    pub const fn new(ftp_w: u32) -> Self {
        Self {
            ftp_w,
            intensity_scale_pct: 100,
        }
    }

    /// The same FTP with another intensity scaling.
    pub const fn with_intensity_scale(self, intensity_scale_pct: u32) -> Self {
        Self {
            intensity_scale_pct,
            ..self
        }
    }

    /// Watts for a target value of the given kind, with intensity scaling
    /// applied. `None` when the kind is not a power target.
    pub fn power_w(self, kind: TargetKind, value: f64) -> Option<f64> {
        let base = match kind {
            TargetKind::PctFtp => value / 100.0 * f64::from(self.ftp_w),
            TargetKind::Watts => value,
            _ => return None,
        };
        Some(base * f64::from(self.intensity_scale_pct) / 100.0)
    }
}

/// Where a second of the workout falls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Position {
    pub step_index: usize,
    /// Workout second at which the step starts.
    pub step_start_s: u32,
    /// Seconds of the step before this one: 0 in its first second.
    pub step_elapsed_s: u32,
    /// Seconds of the step from this one on: 1 in its last second.
    pub step_remaining_s: u32,
}

impl Step {
    /// The target in the step's own unit at second `offset_s` of the step.
    /// `None` for free and rest steps.
    ///
    /// A ramp is played as one value per second, from the start target in
    /// its first second to the end target in its last:
    /// `start + (end - start) * offset_s / (duration_s - 1)`. A one-second
    /// ramp plays its start target. Offsets past the end hold the last
    /// value.
    pub fn target_at(&self, offset_s: u32) -> Option<f64> {
        let start = self.target_start?;
        match self.kind {
            StepKind::Steady => Some(start),
            StepKind::Ramp => {
                let end = self.target_end?;
                if self.duration_s <= 1 {
                    return Some(start);
                }
                let last = self.duration_s - 1;
                let k = f64::from(offset_s.min(last));
                Some(start + (end - start) * k / f64::from(last))
            }
            StepKind::Free | StepKind::Rest | StepKind::Later(_) => None,
        }
    }

    /// The power target in watts at second `offset_s` of the step. `None`
    /// when the step has no power target.
    pub fn target_w_at(&self, offset_s: u32, scaling: Scaling) -> Option<f64> {
        scaling.power_w(self.target_kind, self.target_at(offset_s)?)
    }
}

/// Planned metrics of a workout for one FTP and intensity scaling. They are
/// computed from the 1 Hz target trace with the same code as the metrics of
/// a ride; a second without a power target counts as 0 W.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct PlannedMetrics {
    pub duration_s: u32,
    pub work_j: f64,
    pub average_w: Option<f64>,
    pub weighted_power_w: Option<f64>,
    pub intensity: Option<f64>,
    pub load: Option<f64>,
}

/// Finds where seconds of a workout fall, starting from the step of the
/// last one found instead of from the first step. A player keeps one and
/// moves it with [`StepCursor::seek`] as the workout goes on, so a second
/// costs the same however many steps came before it.
///
/// A cursor belongs to the workout it was last used with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StepCursor {
    step_index: usize,
    /// Workout second at which that step starts.
    step_start_s: u32,
}

impl StepCursor {
    /// A cursor on the first step.
    pub const fn new() -> Self {
        Self {
            step_index: 0,
            step_start_s: 0,
        }
    }

    /// Where second `t_s` of `workout` falls, counted from 0, and moves the
    /// cursor to that step. `None` from the end of the workout on, where
    /// the cursor then rests.
    pub fn seek(&mut self, workout: &Workout, t_s: u32) -> Option<Position> {
        let steps = &workout.steps;
        if self.step_index > steps.len() {
            // Left over from a longer workout.
            *self = Self::new();
        }
        while t_s < self.step_start_s && self.step_index > 0 {
            self.step_index -= 1;
            self.step_start_s = self
                .step_start_s
                .saturating_sub(steps[self.step_index].duration_s);
        }
        while let Some(step) = steps.get(self.step_index) {
            let position = |end: u32| Position {
                step_index: self.step_index,
                step_start_s: self.step_start_s,
                step_elapsed_s: t_s - self.step_start_s,
                step_remaining_s: end - t_s,
            };
            // A step that runs past the last second a `u32` can count holds
            // every second from its start on.
            let Some(end) = self.step_start_s.checked_add(step.duration_s) else {
                return Some(position(u32::MAX));
            };
            if t_s < end {
                return Some(position(end));
            }
            self.step_index += 1;
            self.step_start_s = end;
        }
        None
    }

    /// Where second `t_s` of `workout` falls, without moving the cursor:
    /// the walk starts from the cursor's step.
    pub fn locate(&self, workout: &Workout, t_s: u32) -> Option<Position> {
        let mut cursor = *self;
        cursor.seek(workout, t_s)
    }
}

impl Workout {
    /// Where second `t_s` falls, counted from 0. `None` from the end of the
    /// workout on. This walks the steps from the first; to follow a workout
    /// second by second, keep a [`StepCursor`].
    pub fn locate(&self, t_s: u32) -> Option<Position> {
        StepCursor::new().seek(self, t_s)
    }

    /// The power target in watts at second `t_s`: what the engine plays.
    /// `None` past the end and in steps without a power target, where ERG
    /// is off. Not rounded: the engine rounds to the trainer's resolution.
    pub fn target_w_at(&self, t_s: u32, scaling: Scaling) -> Option<f64> {
        let pos = self.locate(t_s)?;
        self.steps[pos.step_index].target_w_at(pos.step_elapsed_s, scaling)
    }

    /// The power target for every second of the workout.
    pub fn target_trace_w(&self, scaling: Scaling) -> Vec<Option<f64>> {
        let mut trace = Vec::with_capacity(self.duration_s() as usize);
        for step in &self.steps {
            trace.extend((0..step.duration_s).map(|k| step.target_w_at(k, scaling)));
        }
        trace
    }

    /// Planned duration, work, weighted power, intensity and load. Seconds
    /// without a power target count as 0 W. Intensity and load are `None`
    /// when the workout is shorter than the 30-second weighted-power window
    /// or the FTP is 0.
    pub fn planned(&self, scaling: Scaling) -> PlannedMetrics {
        let trace: Vec<f64> = self
            .target_trace_w(scaling)
            .into_iter()
            .map(|w| w.unwrap_or(0.0))
            .collect();
        let power = metrics::summarize_power(&trace);
        PlannedMetrics {
            duration_s: power.duration_s,
            work_j: power.work_j,
            average_w: power.average_w,
            weighted_power_w: power.weighted_power_w,
            intensity: power.intensity(scaling.ftp_w),
            load: power.load(scaling.ftp_w),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workout::{Origin, StepRole};

    const PCT: TargetKind = TargetKind::PctFtp;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
    }

    fn three_by_twelve() -> Workout {
        let mut w = Workout::new(Origin::UserCreated);
        w.push(Step::ramp(StepRole::Warmup, 600, PCT, 50.0, 75.0))
            .push_repeat(
                3,
                &[
                    Step::steady(StepRole::Work, 720, PCT, 95.0),
                    Step::steady(StepRole::Recovery, 300, PCT, 50.0),
                ],
            )
            .push(Step::ramp(StepRole::Cooldown, 600, PCT, 75.0, 50.0));
        w
    }

    #[test]
    fn locate_walks_steps() {
        let w = three_by_twelve();
        assert_eq!(
            w.locate(0),
            Some(Position {
                step_index: 0,
                step_start_s: 0,
                step_elapsed_s: 0,
                step_remaining_s: 600
            })
        );
        assert_eq!(w.locate(599).unwrap().step_remaining_s, 1);
        let p = w.locate(600).unwrap();
        assert_eq!((p.step_index, p.step_elapsed_s), (1, 0));
        let p = w.locate(600 + 720 + 300 + 5).unwrap();
        assert_eq!((p.step_index, p.step_elapsed_s), (3, 5));
        assert_eq!(w.locate(w.duration_s() - 1).unwrap().step_index, 7);
        assert_eq!(w.locate(w.duration_s()), None);
    }

    #[test]
    fn a_cursor_finds_every_second_like_a_walk_from_the_start() {
        let w = three_by_twelve();
        let mut start = 0u32;
        let mut expected = Vec::new();
        for (step_index, step) in w.steps.iter().enumerate() {
            for k in 0..step.duration_s {
                expected.push(Position {
                    step_index,
                    step_start_s: start,
                    step_elapsed_s: k,
                    step_remaining_s: step.duration_s - k,
                });
            }
            start += step.duration_s;
        }
        // Forward, one second at a time, as a player does.
        let mut cursor = StepCursor::new();
        for (t, position) in expected.iter().enumerate() {
            assert_eq!(cursor.seek(&w, t as u32), Some(*position), "second {t}");
            assert_eq!(w.locate(t as u32), Some(*position), "second {t}");
        }
        assert_eq!(cursor.seek(&w, w.duration_s()), None);
        assert_eq!(cursor.seek(&w, u32::MAX), None);
        // Back from the end, and in jumps both ways.
        assert_eq!(
            cursor.seek(&w, w.duration_s() - 1),
            expected.last().copied()
        );
        for t in [2000u32, 599, 600, 4259, 0, 1320, 1319, 3660] {
            assert_eq!(cursor.seek(&w, t), Some(expected[t as usize]), "second {t}");
        }
        // Looking elsewhere leaves the cursor where it is.
        let before = cursor;
        assert_eq!(cursor.locate(&w, 10), Some(expected[10]));
        assert_eq!(cursor.locate(&w, 4000), Some(expected[4000]));
        assert_eq!(cursor, before);
    }

    #[test]
    fn a_cursor_survives_odd_workouts() {
        let empty = Workout::new(Origin::UserCreated);
        assert_eq!(StepCursor::new().seek(&empty, 0), None);
        // A cursor left at the end of a longer workout starts again.
        let long = three_by_twelve();
        let mut cursor = StepCursor::new();
        assert_eq!(cursor.seek(&long, long.duration_s()), None);
        let mut short = Workout::new(Origin::UserCreated);
        short.push(Step::steady(StepRole::Work, 60, PCT, 80.0));
        assert_eq!(cursor.seek(&short, 30).map(|p| p.step_index), Some(0));
        // Durations that add up past what a `u32` holds do not wrap.
        let mut huge = Workout::new(Origin::UserCreated);
        huge.push(Step::steady(StepRole::Work, u32::MAX - 10, PCT, 80.0))
            .push(Step::steady(StepRole::Work, 100, PCT, 90.0))
            .push(Step::steady(StepRole::Work, 100, PCT, 95.0));
        let mut cursor = StepCursor::new();
        let p = cursor.seek(&huge, u32::MAX).unwrap();
        assert_eq!((p.step_index, p.step_elapsed_s), (1, 10));
        let p = cursor.seek(&huge, 5).unwrap();
        assert_eq!((p.step_index, p.step_start_s), (0, 0));
    }

    #[test]
    fn ramps_interpolate_per_second_between_endpoints() {
        let w = three_by_twelve();
        let s = Scaling::new(200);
        // Warm-up 50 % to 75 % of 200 W over 600 s.
        assert_eq!(w.target_w_at(0, s), Some(100.0));
        assert_eq!(w.target_w_at(599, s), Some(150.0));
        assert!(close(
            w.target_w_at(300, s).unwrap(),
            100.0 + 50.0 * 300.0 / 599.0
        ));
        // Cool-down ramps down and ends on its end target.
        let start = w.duration_s() - 600;
        assert_eq!(w.target_w_at(start, s), Some(150.0));
        assert_eq!(w.target_w_at(start + 599, s), Some(100.0));
        // A ramp's targets average to the mean of its endpoints.
        let ramp = &w.steps[0];
        let sum: f64 = (0..600).map(|k| ramp.target_w_at(k, s).unwrap()).sum();
        assert!(close(sum / 600.0, 125.0));
        // One-second ramp plays its start.
        let short = Step::ramp(StepRole::Work, 1, PCT, 60.0, 80.0);
        assert_eq!(short.target_at(0), Some(60.0));
    }

    #[test]
    fn steady_and_free_targets() {
        let mut w = three_by_twelve();
        w.push(Step::free(StepRole::Work, 20))
            .push(Step::steady(StepRole::Work, 10, TargetKind::Watts, 300.0))
            .push(Step::steady(StepRole::Work, 10, TargetKind::PctMaxHr, 80.0));
        let s = Scaling::new(250);
        assert_eq!(w.target_w_at(600, s), Some(237.5));
        assert_eq!(w.target_w_at(600 + 720, s), Some(125.0));
        let end = 600 + 3 * 1020 + 600;
        assert_eq!(w.target_w_at(end, s), None);
        assert_eq!(w.target_w_at(end + 20, s), Some(300.0));
        assert_eq!(w.target_w_at(end + 30, s), None);
        assert_eq!(w.target_w_at(end + 40, s), None);
    }

    #[test]
    fn intensity_scaling_applies_to_every_power_target() {
        let mut w = three_by_twelve();
        w.push(Step::steady(StepRole::Work, 60, TargetKind::Watts, 300.0));
        let s = Scaling::new(250).with_intensity_scale(110);
        assert!(close(w.target_w_at(600, s).unwrap(), 261.25));
        assert!(close(w.target_w_at(0, s).unwrap(), 137.5));
        assert!(close(w.target_w_at(w.duration_s() - 1, s).unwrap(), 330.0));
        let down = Scaling::new(250).with_intensity_scale(90);
        assert!(close(w.target_w_at(600, down).unwrap(), 213.75));
    }

    #[test]
    fn trace_matches_pointwise_targets() {
        let w = three_by_twelve();
        let s = Scaling::new(231).with_intensity_scale(97);
        let trace = w.target_trace_w(s);
        assert_eq!(trace.len(), w.duration_s() as usize);
        for (t, target) in trace.iter().enumerate() {
            assert_eq!(*target, w.target_w_at(t as u32, s));
        }
    }

    #[test]
    fn planned_metrics_of_steady_hour_at_ftp() {
        let mut w = Workout::new(Origin::UserCreated);
        w.push(Step::steady(StepRole::Work, 3600, PCT, 100.0));
        let p = w.planned(Scaling::new(250));
        assert_eq!(p.duration_s, 3600);
        assert!(close(p.work_j, 900_000.0));
        assert!(close(p.weighted_power_w.unwrap(), 250.0));
        assert!(close(p.intensity.unwrap(), 1.0));
        assert!(close(p.load.unwrap(), 100.0));

        // Two hours at 75 %: intensity 0.75, load 0.5625 * 2 * 100.
        let mut w = Workout::new(Origin::UserCreated);
        w.push(Step::steady(StepRole::Work, 7200, PCT, 75.0));
        let p = w.planned(Scaling::new(300));
        assert!(close(p.intensity.unwrap(), 0.75));
        assert!(close(p.load.unwrap(), 112.5));
    }

    #[test]
    fn planned_metrics_of_two_level_hour() {
        // 30 min at 100 % then 30 min at 50 % of 250 W. Of the 3571 full
        // 30-second windows, 1771 average 250 W, 1771 average 125 W, and
        // the 29 across the change average 250 - 125 k / 30, k = 1..=29.
        let mut w = Workout::new(Origin::UserCreated);
        w.push(Step::steady(StepRole::Work, 1800, PCT, 100.0))
            .push(Step::steady(StepRole::Recovery, 1800, PCT, 50.0));
        let mut sum4 = 1771.0 * 250f64.powi(4) + 1771.0 * 125f64.powi(4);
        for k in 1..=29 {
            sum4 += (250.0 - 125.0 * f64::from(k) / 30.0).powi(4);
        }
        let wp = (sum4 / 3571.0).powf(0.25);
        let p = w.planned(Scaling::new(250));
        assert!(close(p.work_j, 1800.0 * 250.0 + 1800.0 * 125.0));
        assert!(close(p.average_w.unwrap(), 187.5));
        assert!(close(p.weighted_power_w.unwrap(), wp));
        assert!(close(p.intensity.unwrap(), wp / 250.0));
        assert!(close(p.load.unwrap(), (wp / 250.0).powi(2) * 100.0));
    }

    #[test]
    fn planned_metrics_of_three_by_twelve() {
        let w = three_by_twelve();
        let p = w.planned(Scaling::new(250));
        // Ramps average their endpoints: 62.5 % for warm-up and cool-down.
        let work = 2.0 * 600.0 * 156.25 + 3.0 * 720.0 * 237.5 + 3.0 * 300.0 * 125.0;
        assert_eq!(p.duration_s, 4260);
        assert!(close(p.work_j, work));
        assert!(close(p.average_w.unwrap(), work / 4260.0));
        // Intensity does not depend on FTP when every target is a share of it.
        let other = w.planned(Scaling::new(180));
        assert!(close(p.intensity.unwrap(), other.intensity.unwrap()));
        // Scaling raises weighted power in proportion and load by its square.
        let up = w.planned(Scaling::new(250).with_intensity_scale(110));
        assert!(close(
            up.weighted_power_w.unwrap(),
            1.1 * p.weighted_power_w.unwrap()
        ));
        assert!(close(up.load.unwrap(), 1.21 * p.load.unwrap()));
    }

    #[test]
    fn free_seconds_count_as_zero_watts_and_short_workouts_have_no_intensity() {
        let mut w = Workout::new(Origin::UserCreated);
        w.push(Step::steady(StepRole::Work, 10, TargetKind::Watts, 200.0))
            .push(Step::free(StepRole::Work, 10));
        let p = w.planned(Scaling::new(250));
        assert_eq!(p.duration_s, 20);
        assert!(close(p.work_j, 2000.0));
        assert!(close(p.average_w.unwrap(), 100.0));
        assert_eq!(p.weighted_power_w, None);
        assert_eq!(p.intensity, None);
        assert_eq!(p.load, None);
    }
}
