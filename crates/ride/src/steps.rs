//! How well a trainer followed one target: time to settle, and the error
//! once settled, judged on 3-second average power, the value a rider sees.
//! Raw readings from a trainer swing by 10 to 20 W around the target at a
//! steady load, so judged one by one a trainer that holds its target well
//! would often never count as settled.
//!
//! The 3-second average at a reading is 3-second power as the rest of the
//! app computes it, with [`Power3s`], here over the readings of the step:
//! the mean of those in the [`AVERAGE_MS`] up to it. A step has settled once
//! that average stays within the band around the target for
//! [`SETTLE_WINDOW_MS`]: ±5 W or ±5 %, whichever is larger. The response
//! time is from the start of the step to the start of that window. The
//! error after settling is the mean absolute difference between the average
//! and the target from then to the end of the step; the mean power is that
//! of the readings over the same time.
//!
//! Two more numbers are for the report on a trainer, see [`crate::check`]. A
//! target is reached at the first moment the average is in the band, and that
//! average begins with the readings before the step. What it held then is the
//! mean of the readings over the last seconds of the step, and their scatter:
//! one standard deviation.

use takeapull_core::metrics::{Power3s, SHORT_WINDOW_MS, target_band_w};

/// The window of the average power that is judged.
pub const AVERAGE_MS: u64 = SHORT_WINDOW_MS;
/// How long the average must stay in the band to count as settled.
pub const SETTLE_WINDOW_MS: u64 = 3_000;

/// The band around a target, in watts: 5 W or 5 %, whichever is larger.
/// The same band as in the per-step results of a session's summary.
pub fn band_w(target_w: u16) -> f64 {
    target_band_w(f64::from(target_w))
}

/// Fewer readings than this say nothing about the seconds they are from.
pub(crate) const FEWEST_SAMPLES: usize = 5;

/// Power over the last seconds of a step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Held {
    pub mean_w: f64,
    /// One standard deviation of the readings.
    pub scatter_w: f64,
}

/// Power samples during one step.
#[derive(Debug, Clone)]
pub struct StepAnalysis {
    target_w: u16,
    /// Readings before the step: how long before it, in ms, and power in
    /// watts, in order.
    before: Vec<(u64, i32)>,
    /// Time since the step started, in ms, and power in watts, in order.
    samples: Vec<(u64, i32)>,
}

/// The outcome of a step.
#[derive(Debug, Clone, PartialEq)]
pub struct StepResult {
    pub target_w: u16,
    pub band_w: f64,
    /// How long the step ran, in ms.
    pub duration_ms: u64,
    pub samples: usize,
    /// Time from the start of the step until 3-second power settled;
    /// `None` if it did not.
    pub settle_ms: Option<u64>,
    /// Mean absolute error of 3-second power after settling, in watts.
    pub mean_abs_error_w: Option<f64>,
    /// Mean power after settling, in watts.
    pub mean_power_w: Option<f64>,
    /// Mean power over the second half of the step, settled or not: shows
    /// how far off a trainer that never settled was.
    pub late_mean_power_w: Option<f64>,
}

fn mean(values: impl Iterator<Item = f64>) -> Option<f64> {
    let (sum, count) = values.fold((0.0, 0u32), |(s, n), v| (s + v, n + 1));
    (count > 0).then(|| sum / f64::from(count))
}

impl StepAnalysis {
    pub fn new(target_w: u16) -> Self {
        Self {
            target_w,
            before: Vec::new(),
            samples: Vec::new(),
        }
    }

    /// The same after the readings of the last [`AVERAGE_MS`] before the step:
    /// how long before it each was, in ms, and its power, in order.
    pub fn after(self, before: Vec<(u64, i32)>) -> Self {
        Self { before, ..self }
    }

    pub fn target_w(&self) -> u16 {
        self.target_w
    }

    /// Adds a power sample taken `t_ms` after the step started. Samples
    /// must come in time order.
    pub fn add(&mut self, t_ms: u64, power_w: i32) {
        self.samples.push((t_ms, power_w));
    }

    fn in_band(&self, power_w: f64) -> bool {
        (power_w - f64::from(self.target_w)).abs() <= band_w(self.target_w)
    }

    /// The 3-second average at each sample.
    fn averages(&self) -> Vec<(u64, f64)> {
        let mut power_3s = Power3s::new();
        self.samples
            .iter()
            .map(|&(t_ms, power_w)| (t_ms, power_3s.push(t_ms, power_w)))
            .collect()
    }

    /// When 3-second power entered the band for good: the start of the
    /// first window of [`SETTLE_WINDOW_MS`] in which every average is in
    /// the band.
    fn settle_ms(&self, averages: &[(u64, f64)]) -> Option<u64> {
        let mut since = None;
        for &(t_ms, power_w) in averages {
            if self.in_band(power_w) {
                let start = *since.get_or_insert(t_ms);
                if t_ms - start >= SETTLE_WINDOW_MS {
                    return Some(start);
                }
            } else {
                since = None;
            }
        }
        None
    }

    /// Time from the start of the step until 3-second power was first in the
    /// band, the readings before the step included; `None` if it never was.
    pub fn reached_ms(&self) -> Option<u64> {
        let mut power_3s = Power3s::new();
        for &(ago_ms, power_w) in &self.before {
            power_3s.push(AVERAGE_MS.saturating_sub(ago_ms), power_w);
        }
        let mut samples = self.samples.iter();
        let first = samples.find(|&&(t_ms, power_w)| {
            let average = power_3s.push(AVERAGE_MS + t_ms, power_w);
            self.in_band(average)
        });
        first.map(|&(t_ms, _)| t_ms)
    }

    /// The power from `from_ms` after the start of the step to its end;
    /// `None` with too few readings.
    pub fn held(&self, from_ms: u64) -> Option<Held> {
        let late = self.samples.iter().filter(|(t_ms, _)| *t_ms >= from_ms);
        let late: Vec<f64> = late.map(|&(_, p)| f64::from(p)).collect();
        if late.len() < FEWEST_SAMPLES {
            return None;
        }
        let mean_w = mean(late.iter().copied())?;
        let variance = mean(late.iter().map(|p| (p - mean_w).powi(2)))?;
        Some(Held {
            mean_w,
            scatter_w: variance.sqrt(),
        })
    }

    /// The result of a step that ran for `duration_ms`.
    pub fn result(&self, duration_ms: u64) -> StepResult {
        let averages = self.averages();
        let settle_ms = self.settle_ms(&averages);
        let target = f64::from(self.target_w);
        let settled = |t_ms: u64| settle_ms.is_some_and(|settle| t_ms >= settle);
        let half = duration_ms / 2;
        StepResult {
            target_w: self.target_w,
            band_w: band_w(self.target_w),
            duration_ms,
            samples: self.samples.len(),
            settle_ms,
            mean_abs_error_w: mean(
                averages
                    .iter()
                    .filter(|(t_ms, _)| settled(*t_ms))
                    .map(|&(_, p)| (p - target).abs()),
            ),
            mean_power_w: mean(
                self.samples
                    .iter()
                    .filter(|(t_ms, _)| settled(*t_ms))
                    .map(|&(_, p)| f64::from(p)),
            ),
            late_mean_power_w: mean(
                self.samples
                    .iter()
                    .filter(|(t_ms, _)| *t_ms >= half)
                    .map(|&(_, p)| f64::from(p)),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Samples at 2 Hz from `from_ms`, one per value.
    fn feed(analysis: &mut StepAnalysis, from_ms: u64, powers: &[i32]) {
        for (i, &power) in powers.iter().enumerate() {
            analysis.add(from_ms + 500 * i as u64, power);
        }
    }

    #[test]
    fn band_is_five_watts_or_five_percent() {
        assert_eq!(band_w(60), 5.0);
        assert_eq!(band_w(100), 5.0);
        assert_eq!(band_w(200), 10.0);
        assert_eq!(band_w(300), 15.0);
    }

    #[test]
    fn averages_the_last_three_seconds() {
        let mut a = StepAnalysis::new(100);
        feed(&mut a, 0, &[60, 120, 90, 100, 110, 80, 140, 70]);
        let averages: Vec<f64> = a.averages().iter().map(|&(_, p)| p).collect();
        // From 3 s on, six readings: the one 3 s before has left.
        assert_eq!(
            averages,
            [
                60.0,
                90.0,
                90.0,
                92.5,
                96.0,
                560.0 / 6.0,
                640.0 / 6.0,
                590.0 / 6.0
            ]
        );
    }

    #[test]
    fn noise_around_the_target_settles() {
        let mut a = StepAnalysis::new(200);
        // ±15 W on every reading: none of them is inside ±10 W.
        let powers: Vec<i32> = (0..40)
            .map(|i| if i % 2 == 0 { 185 } else { 215 })
            .collect();
        feed(&mut a, 0, &powers);
        let r = a.result(20_000);
        // The first reading alone is out of the band; from the second on
        // the average is.
        assert_eq!(r.settle_ms, Some(500));
        let error = r.mean_abs_error_w.unwrap();
        assert!(error < 1.0, "{error}");
        // From 0.5 s: 20 readings of 215 W and 19 of 185 W.
        let mean = r.mean_power_w.unwrap();
        assert!((mean - 7815.0 / 39.0).abs() < 1e-9, "{mean}");
        assert_eq!(r.late_mean_power_w, Some(200.0));
    }

    #[test]
    fn settles_once_the_ramp_has_left_the_average() {
        let mut a = StepAnalysis::new(200);
        feed(&mut a, 0, &[100, 125, 150, 175]);
        feed(&mut a, 2000, &[200; 16]);
        let r = a.result(10_000);
        // At 3.5 s the average still holds 150 and 175: 187.5 W. At 4 s
        // only 175 is left: 195.8 W, inside ±10 W.
        assert_eq!(r.settle_ms, Some(4000));
        assert_eq!(r.samples, 20);
        // 25 / 6 W at 4 s, then 0 for 11 readings.
        let error = r.mean_abs_error_w.unwrap();
        assert!((error - 25.0 / 6.0 / 12.0).abs() < 1e-9, "{error}");
        assert_eq!(r.mean_power_w, Some(200.0));
    }

    #[test]
    fn a_spike_restarts_the_window() {
        let mut a = StepAnalysis::new(100);
        let mut powers = vec![100; 20];
        powers[4] = 140;
        feed(&mut a, 0, &powers);
        let r = a.result(10_000);
        // The spike at 2 s is in every average up to 4.5 s.
        assert_eq!(r.settle_ms, Some(5000));
    }

    #[test]
    fn needs_three_seconds_in_band() {
        let mut a = StepAnalysis::new(150);
        // In band for 2.5 s only.
        feed(&mut a, 0, &[150, 151, 149, 150, 152, 150]);
        let r = a.result(3000);
        assert_eq!(r.settle_ms, None);
        assert_eq!(r.mean_abs_error_w, None);
        assert_eq!(r.mean_power_w, None);
        assert_eq!(r.samples, 6);
    }

    #[test]
    fn late_in_the_step_a_short_time_in_band_does_not_settle_it_either() {
        let mut a = StepAnalysis::new(150);
        feed(&mut a, 0, &[300; 20]);
        feed(&mut a, 10_000, &[150; 10]);
        let r = a.result(15_000);
        assert_eq!(r.settle_ms, None);
        // From 7.5 s on: 5 readings of 300 W and 10 of 150 W.
        assert_eq!(r.late_mean_power_w, Some(200.0));
    }

    #[test]
    fn an_offset_never_settles_but_shows_late() {
        let mut a = StepAnalysis::new(200);
        feed(&mut a, 0, &[212; 60]);
        let r = a.result(30_000);
        assert_eq!(r.settle_ms, None);
        assert_eq!(r.late_mean_power_w, Some(212.0));
    }

    #[test]
    fn a_target_is_reached_with_the_readings_before_it() {
        // Every 500 ms, the last one right before the step.
        let before: Vec<(u64, i32)> = (0..6).rev().map(|i| (i * 500, 100)).collect();
        let mut a = StepAnalysis::new(150).after(before);
        feed(&mut a, 500, &[150; 20]);
        // At 3 s all six readings of the average are of the step. At 2.5 s
        // one is still from before it: 141.7 W, and the band ends at 142.5.
        assert_eq!(a.reached_ms(), Some(3000));
        // Alone, the first reading would have been enough.
        let mut alone = StepAnalysis::new(150);
        feed(&mut alone, 500, &[150; 20]);
        assert_eq!(alone.reached_ms(), Some(500));
        let mut never = StepAnalysis::new(150);
        feed(&mut never, 0, &[100; 20]);
        assert_eq!(never.reached_ms(), None);
    }

    #[test]
    fn held_is_mean_and_scatter_of_the_last_seconds() {
        let mut a = StepAnalysis::new(100);
        feed(&mut a, 0, &[20; 10]);
        feed(&mut a, 5_000, &[94, 104, 94, 104, 94, 104]);
        let held = a.held(5_000).unwrap();
        assert_eq!((held.mean_w, held.scatter_w), (99.0, 5.0));
        assert_eq!(a.held(6_000), None, "four readings");
    }

    #[test]
    fn no_samples() {
        let r = StepAnalysis::new(100).result(30_000);
        assert_eq!(r.samples, 0);
        assert_eq!(StepAnalysis::new(100).held(0), None);
        assert_eq!(r.settle_ms, None);
        assert_eq!(r.late_mean_power_w, None);
        assert_eq!(r.band_w, 5.0);
    }
}
