//! Ride metrics over a 1 Hz power series: average, maximum, work, weighted
//! power, intensity and load; and 3-second power.
//!
//! The free functions here take a whole series: [`summarize_power`] and
//! the others. A ride in progress is summed one row at a time by
//! [`SessionSummary`], which must agree with them and is tested against
//! them.
//!
//! 3-second power has one way in, [`Power3s`]: the engine, the summary and
//! the ERG bench all use it, so what clients show cannot disagree.
//!
//! [`SessionSummary`]: crate::session::SessionSummary
//!
//! Definitions, as in `docs/dataset.md` under "derived":
//! - **weighted power**: the fourth root of the mean of the fourth power of
//!   the 30-second rolling average of power. The rolling average exists
//!   from the 30th sample on; a series shorter than 30 samples has none.
//! - **intensity**: weighted power divided by FTP.
//! - **load**: intensity squared, times the duration in hours, times 100.
//!   The duration is the number of samples, in seconds.
//! - **3-second power**: the mean of the power values of the last three
//!   seconds. Over the 1 Hz rows of a session that is the row and the two
//!   before it; a row that is paused or has no power is left out, and when
//!   all three are, there is no 3-second power.
//!
//! A sample is power in watts over one second. A sample that is not a
//! finite number counts as 0 W.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

/// Window of the rolling average behind weighted power, in samples.
pub const WEIGHTED_WINDOW: usize = 30;

/// Window of 3-second power, in milliseconds.
pub const SHORT_WINDOW_MS: u64 = 3_000;

/// Power metrics of a series of 1 Hz samples.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
pub struct PowerSummary {
    /// Number of samples.
    pub duration_s: u32,
    /// Sum of power over one second per sample, in joules.
    pub work_j: f64,
    pub average_w: Option<f64>,
    pub max_w: Option<f64>,
    pub weighted_power_w: Option<f64>,
}

impl PowerSummary {
    /// Weighted power divided by FTP.
    pub fn intensity(&self, ftp_w: u32) -> Option<f64> {
        intensity(self.weighted_power_w?, ftp_w)
    }

    /// Intensity squared, times hours, times 100.
    pub fn load(&self, ftp_w: u32) -> Option<f64> {
        load(self.weighted_power_w?, ftp_w, self.duration_s)
    }
}

/// Weighted power divided by FTP. `None` when FTP is 0.
pub fn intensity(weighted_power_w: f64, ftp_w: u32) -> Option<f64> {
    (ftp_w > 0).then(|| weighted_power_w / f64::from(ftp_w))
}

/// Intensity squared, times the duration in hours, times 100. `None` when
/// FTP is 0.
pub fn load(weighted_power_w: f64, ftp_w: u32, duration_s: u32) -> Option<f64> {
    let i = intensity(weighted_power_w, ftp_w)?;
    Some(i * i * f64::from(duration_s) / 3600.0 * 100.0)
}

fn clean(power_w: f64) -> f64 {
    if power_w.is_finite() { power_w } else { 0.0 }
}

/// Mean of each full window of `window` consecutive samples: one value per
/// sample from the `window`-th on.
pub fn rolling_mean(samples: &[f64], window: usize) -> Vec<f64> {
    if window == 0 {
        return Vec::new();
    }
    samples
        .windows(window)
        .map(|w| w.iter().map(|&p| clean(p)).sum::<f64>() / window as f64)
        .collect()
}

/// Weighted power of a series. `None` below 30 samples.
pub fn weighted_power(samples: &[f64]) -> Option<f64> {
    let rolling = rolling_mean(samples, WEIGHTED_WINDOW);
    if rolling.is_empty() {
        return None;
    }
    let mean4 = rolling.iter().map(|a| a.powi(4)).sum::<f64>() / rolling.len() as f64;
    Some(mean4.powf(0.25))
}

/// All power metrics of a series at once.
pub fn summarize_power(samples: &[f64]) -> PowerSummary {
    let work_j: f64 = samples.iter().map(|&p| clean(p)).sum();
    let n = samples.len();
    PowerSummary {
        duration_s: u32::try_from(n).unwrap_or(u32::MAX),
        work_j,
        average_w: (n > 0).then_some(work_j / n as f64),
        max_w: samples.iter().map(|&p| clean(p)).reduce(f64::max),
        weighted_power_w: weighted_power(samples),
    }
}

/// 3-second power: the mean of the power values of the last three seconds.
///
/// Values come in with the time they were taken at, in milliseconds on any
/// clock that does not go back. The mean at time `t` is over the values
/// taken after `t - 3 s`, up to and including `t`: at 1 Hz, the value at
/// `t` and the two before it. A gap is not filled: a second without a value
/// is left out, and with no value in the window there is no 3-second power.
///
/// The sum is kept running, in whole watts, so a push is a constant amount
/// of work and nothing drifts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Power3s {
    /// The values in the window, oldest first: time in ms, and watts.
    recent: VecDeque<(u64, i32)>,
    sum: i64,
    /// The latest time seen, in ms.
    now_ms: u64,
}

impl Power3s {
    pub const fn new() -> Self {
        Self {
            recent: VecDeque::new(),
            sum: 0,
            now_ms: 0,
        }
    }

    /// Moves the time on to `t_ms` without a value: the values that are
    /// 3 s old by then leave. A time before the latest one is ignored.
    pub fn advance(&mut self, t_ms: u64) {
        self.now_ms = self.now_ms.max(t_ms);
        while let Some(&(at, power_w)) = self.recent.front() {
            if at.saturating_add(SHORT_WINDOW_MS) > self.now_ms {
                break;
            }
            self.sum -= i64::from(power_w);
            self.recent.pop_front();
        }
    }

    /// Adds a value taken at `t_ms` and returns 3-second power at that
    /// time. A value from before the latest time counts as taken then.
    pub fn push(&mut self, t_ms: u64, power_w: i32) -> f64 {
        self.advance(t_ms);
        self.recent.push_back((self.now_ms, power_w));
        self.sum += i64::from(power_w);
        self.sum as f64 / self.recent.len() as f64
    }

    /// For a 1 Hz series: the row of second `t_s`, with its power if it has
    /// one and is not paused. Returns 3-second power at that row.
    pub fn push_second(&mut self, t_s: u32, power_w: Option<i32>) -> Option<f64> {
        let t_ms = u64::from(t_s) * 1000;
        match power_w {
            Some(power_w) => Some(self.push(t_ms, power_w)),
            None => {
                self.advance(t_ms);
                self.value()
            }
        }
    }

    /// 3-second power at the latest time. `None` without a value in the
    /// window.
    pub fn value(&self) -> Option<f64> {
        (!self.recent.is_empty()).then_some(self.sum as f64 / self.recent.len() as f64)
    }
}

/// The band around a power target inside which the target counts as held,
/// in watts either side: 5 W or 5 % of the target, whichever is larger.
/// 3-second power is what is judged against it.
pub fn target_band_w(target_w: f64) -> f64 {
    (target_w * 0.05).max(5.0)
}

/// The first seconds of a step that say nothing about the rider, because
/// the trainer needs them to reach the new target. In 20 seconds at 150 %
/// after a rest at 50 % they cost more than [`target_band_w`] allows. Seen
/// on the simulated trainer only.
pub const SETTLE_S: u32 = 5;

/// Number, sum and maximum of a series with gaps, such as heart rate or
/// cadence. Missing samples are skipped, not counted as 0. Two of them add
/// up to that of both series.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct RunningStat {
    count: u64,
    sum: f64,
    max: Option<f64>,
}

impl RunningStat {
    pub const fn new() -> Self {
        Self {
            count: 0,
            sum: 0.0,
            max: None,
        }
    }

    /// Adds a sample; `None` and non-finite values are skipped.
    pub fn push(&mut self, value: Option<f64>) {
        let Some(v) = value.filter(|v| v.is_finite()) else {
            return;
        };
        self.count += 1;
        self.sum += v;
        self.max = Some(self.max.map_or(v, |m| m.max(v)));
    }

    /// Adds what `other` counted.
    pub fn merge(&mut self, other: &Self) {
        self.count += other.count;
        self.sum += other.sum;
        self.max = match (self.max, other.max) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
    }

    /// Number of samples that were present.
    pub fn count(&self) -> u64 {
        self.count
    }

    /// Sum of the samples that were present.
    pub fn sum(&self) -> f64 {
        self.sum
    }

    pub fn average(&self) -> Option<f64> {
        (self.count > 0).then_some(self.sum / self.count as f64)
    }

    pub fn max(&self) -> Option<f64> {
        self.max
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
    }

    /// A ride-like series: intervals, noise from a fixed-seed generator,
    /// a few zeros and a dropped sample.
    fn ride(n: usize) -> Vec<f64> {
        let mut state: u64 = 0x5eed;
        (0..n)
            .map(|t| {
                state = state
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let noise = (state >> 33) as f64 / (1u64 << 31) as f64 * 40.0 - 20.0;
                let base = if (t / 300) % 2 == 0 { 150.0 } else { 280.0 };
                match t % 997 {
                    0 => 0.0,
                    500 => f64::NAN,
                    _ => base + noise,
                }
            })
            .collect()
    }

    #[test]
    fn constant_hour_at_ftp() {
        let samples = vec![250.0; 3600];
        let s = summarize_power(&samples);
        assert_eq!(s.duration_s, 3600);
        assert!(close(s.work_j, 900_000.0));
        assert_eq!(s.average_w, Some(250.0));
        assert_eq!(s.max_w, Some(250.0));
        assert!(close(s.weighted_power_w.unwrap(), 250.0));
        assert!(close(s.intensity(250).unwrap(), 1.0));
        assert!(close(s.load(250).unwrap(), 100.0));
        assert_eq!(s.intensity(0), None);
    }

    #[test]
    fn weighted_power_by_hand() {
        // 30 samples at 100 W, then one at 400 W: two full windows, of
        // 100 W and (29 * 100 + 400) / 30 = 110 W.
        let mut samples = vec![100.0; 30];
        samples.push(400.0);
        let expected = ((100f64.powi(4) + 110f64.powi(4)) / 2.0).powf(0.25);
        assert!(close(weighted_power(&samples).unwrap(), expected));
        assert_eq!(rolling_mean(&samples, 30), vec![100.0, 110.0]);
        // Under 30 samples there is no weighted power.
        assert_eq!(weighted_power(&samples[..29]), None);
        assert!(close(weighted_power(&samples[..30]).unwrap(), 100.0));

        // Intensity and load of a 20-minute block at 300 W, FTP 240.
        let s = summarize_power(&[300.0; 1200]);
        assert!(close(s.intensity(240).unwrap(), 1.25));
        assert!(close(s.load(240).unwrap(), 1.5625 / 3.0 * 100.0));
        // Weighted power is above the average when power varies.
        let alt: Vec<f64> = (0..600)
            .map(|t| if (t / 60) % 2 == 0 { 100.0 } else { 300.0 })
            .collect();
        let s = summarize_power(&alt);
        assert_eq!(s.average_w, Some(200.0));
        assert!(s.weighted_power_w.unwrap() > 200.0);
    }

    #[test]
    fn work_average_and_maximum_by_hand() {
        let samples = [100.0, 200.0, 300.0, 600.0, f64::INFINITY];
        let s = summarize_power(&samples);
        assert_eq!(s.work_j, 1200.0);
        assert_eq!(s.average_w, Some(240.0));
        assert_eq!(s.max_w, Some(600.0));
        assert_eq!(summarize_power(&[]), PowerSummary::default());
    }

    #[test]
    fn three_second_power_by_hand() {
        // One value a second: the value and the two before it.
        let mut p = Power3s::new();
        assert_eq!(p.value(), None);
        let rows = [100, 200, 300, 600, 0];
        let means: Vec<f64> = rows
            .iter()
            .enumerate()
            .map(|(t, &w)| p.push_second(t as u32, Some(w)).unwrap())
            .collect();
        assert_eq!(means, [100.0, 150.0, 200.0, 1100.0 / 3.0, 300.0]);

        // A row without power, or paused, is left out and not filled in.
        assert_eq!(p.push_second(5, None), Some(300.0));
        assert_eq!(p.push_second(6, None), Some(0.0));
        assert_eq!(p.push_second(7, None), None);
        assert_eq!(p.push_second(8, Some(250)), Some(250.0));
        // After a gap, only what is inside the three seconds counts.
        assert_eq!(p.push_second(20, Some(150)), Some(150.0));
        assert_eq!(p.push_second(21, None), Some(150.0));
        assert_eq!(p.push_second(22, Some(250)), Some(200.0));
        assert_eq!(p.push_second(23, None), Some(250.0));
    }

    #[test]
    fn three_second_power_of_readings_at_any_rate() {
        // Readings at 2 Hz: six in a window; the one 3 s before has left.
        let mut p = Power3s::new();
        let readings = [60, 120, 90, 100, 110, 80, 140, 70];
        let means: Vec<f64> = readings
            .iter()
            .enumerate()
            .map(|(i, &w)| p.push(500 * i as u64, w))
            .collect();
        assert_eq!(
            means,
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
        // Time moves on without a reading: 2999 ms after the last one it
        // still counts, at 3000 ms it has left.
        p.advance(3500 + 2999);
        assert_eq!(p.value(), Some(70.0));
        p.advance(3500 + 3000);
        assert_eq!(p.value(), None);
        // A time that goes back is taken as the latest one.
        assert_eq!(p.push(1000, 200), 200.0);
        p.advance(3500 + 3000 + 2999);
        assert_eq!(p.value(), Some(200.0));
    }

    #[test]
    fn three_second_power_agrees_with_a_direct_mean() {
        // The running sum against a sum over the window, with gaps and
        // negative values, at every second of a long series.
        let rows: Vec<Option<i32>> = ride(2 * 3600)
            .iter()
            .enumerate()
            .map(|(t, &w)| match t % 53 {
                7..=10 => None,
                11 => Some(-3),
                _ if w.is_finite() => Some(w.round() as i32),
                _ => None,
            })
            .collect();
        let mut p = Power3s::new();
        for (t, &row) in rows.iter().enumerate() {
            let window: Vec<f64> = rows[t.saturating_sub(2)..=t]
                .iter()
                .flatten()
                .map(|&w| f64::from(w))
                .collect();
            let direct =
                (!window.is_empty()).then(|| window.iter().sum::<f64>() / window.len() as f64);
            assert_eq!(p.push_second(t as u32, row), direct, "second {t}");
        }
    }

    #[test]
    fn running_stat_skips_gaps() {
        let mut hr = RunningStat::new();
        assert_eq!(hr.average(), None);
        for v in [Some(120.0), None, Some(140.0), Some(f64::NAN), Some(160.0)] {
            hr.push(v);
        }
        assert_eq!(hr.count(), 3);
        assert_eq!(hr.sum(), 420.0);
        assert_eq!(hr.average(), Some(140.0));
        assert_eq!(hr.max(), Some(160.0));
        // Two halves add up; an empty one changes nothing.
        let mut other = RunningStat::new();
        other.push(Some(180.0));
        other.merge(&RunningStat::new());
        hr.merge(&other);
        assert_eq!((hr.count(), hr.sum(), hr.max()), (4, 600.0, Some(180.0)));
        let mut empty = RunningStat::new();
        empty.merge(&RunningStat::new());
        assert_eq!(empty.max(), None);
    }

    #[test]
    fn the_band_is_five_watts_or_five_percent() {
        assert_eq!(target_band_w(60.0), 5.0);
        assert_eq!(target_band_w(100.0), 5.0);
        assert_eq!(target_band_w(200.0), 10.0);
        assert_eq!(target_band_w(0.0), 5.0);
    }
}
