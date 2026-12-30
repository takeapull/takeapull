//! The summary of a session: what a history view, an end-of-ride screen or
//! a model needs from a ride without reading its stream again.
//!
//! A [`SessionSummary`] is built one `stream` row at a time with
//! [`SessionSummary::push`], which does the same small amount of work for
//! every row however long the ride. Summaries of several sessions fold into
//! one with [`SessionSummary::merge`], in any order and any grouping: a
//! week, a block or every ride there is.
//!
//! What it holds:
//!
//! - **Histograms** at the resolution the values are recorded with: seconds
//!   per watt, per beat a minute and per revolution a minute. They are
//!   exact, so time in zone is read from the power histogram for any FTP
//!   and any zone model, and is never stored.
//! - **The power curve**: the best mean power for each duration of
//!   [`CURVE_DURATIONS_S`], from 1 s to 6 h. Merging takes the best of each.
//! - **Sums** that merge by addition: elapsed and riding seconds, work,
//!   load, and the two sums behind weighted power.
//! - **Per-step results**, for one session: the target, how it was held,
//!   heart rate at the end and cadence. They do not survive a merge.
//!
//! Which rows count, as everywhere in the app: a paused row counts towards
//! `elapsed_s` and nothing else, and a row without a value is skipped for
//! that value, not counted as 0. Power metrics run on one series: the
//! `power_w` of the rows outside pauses that have one, in order. So a
//! window of the power curve or of weighted power does not stop at a pause
//! or a gap; it continues with the next value.
//!
//! A summary is derived data. It is rebuilt from the `stream` rows alone,
//! [`SessionSummary::from_rows`], and a stored one whose [`version`] is not
//! [`SUMMARY_VERSION`] is thrown away and rebuilt.
//!
//! [`version`]: SessionSummary::version

use serde::{Deserialize, Serialize};

use super::Sample;
use crate::metrics::{self, Power3s, RunningStat, SETTLE_S, WEIGHTED_WINDOW, target_band_w};
use crate::zones::PowerZone;

/// Version of the summary: of its fields and of the definitions behind
/// them. Raise it when either changes; stored summaries are then rebuilt.
pub const SUMMARY_VERSION: u32 = 3;

/// The top bin of the power histogram, in watts. A value above it counts
/// as this, and one below 0 as 0 W: no rider is near it, and a stray
/// reading must not grow the histogram without bound.
pub const MAX_POWER_W: u32 = 5000;
/// The top bin of the heart-rate histogram, in bpm.
pub const MAX_HR_BPM: u32 = 255;
/// The top bin of the cadence histogram, in rpm.
pub const MAX_CADENCE_RPM: u32 = 255;

/// The durations of the power curve, in seconds: roughly logarithmic from
/// 1 s to 6 h, with the usual test durations among them.
pub const CURVE_DURATIONS_S: [u32; 32] = [
    1, 2, 3, 5, 10, 15, 20, 30, 45, 60, 90, 120, 180, 240, 300, 360, 480, 600, 720, 900, 1200,
    1500, 1800, 2400, 2700, 3600, 5400, 7200, 10800, 14400, 18000, 21600,
];

/// The longest window of the power curve, which is how much of the power
/// series a summary being built keeps.
const LONGEST_S: usize = 21_600;

/// Seconds spent at each whole value of a reading. Exact: one bin a value,
/// nothing approximated.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Histogram {
    /// The value of the first bin.
    first: u32,
    /// Seconds per value from `first` up. The first and the last bin are
    /// not empty.
    counts: Vec<u64>,
}

impl Histogram {
    pub const fn new() -> Self {
        Self {
            first: 0,
            counts: Vec::new(),
        }
    }

    /// Adds `seconds` at `value`.
    pub fn add(&mut self, value: u32, seconds: u64) {
        if seconds == 0 {
            return;
        }
        if self.counts.is_empty() {
            self.first = value;
            self.counts.push(seconds);
            return;
        }
        if value < self.first {
            let grow = (self.first - value) as usize;
            self.counts.splice(0..0, std::iter::repeat_n(0, grow));
            self.first = value;
        }
        let index = (value - self.first) as usize;
        if index >= self.counts.len() {
            self.counts.resize(index + 1, 0);
        }
        self.counts[index] += seconds;
    }

    /// Adds every bin of `other`.
    pub fn merge(&mut self, other: &Self) {
        for (value, seconds) in other.bins() {
            self.add(value, seconds);
        }
    }

    /// The bins that are not empty, as `(value, seconds)`, lowest first.
    pub fn bins(&self) -> impl Iterator<Item = (u32, u64)> + '_ {
        (self.first..)
            .zip(self.counts.iter().copied())
            .filter(|&(_, seconds)| seconds > 0)
    }

    /// Seconds at exactly `value`.
    pub fn seconds_at(&self, value: u32) -> u64 {
        value
            .checked_sub(self.first)
            .and_then(|i| self.counts.get(i as usize).copied())
            .unwrap_or(0)
    }

    /// Seconds in all bins.
    pub fn total_s(&self) -> u64 {
        self.counts.iter().sum()
    }

    /// The lowest value seen.
    pub fn min(&self) -> Option<u32> {
        (!self.counts.is_empty()).then_some(self.first)
    }

    /// The highest value seen.
    pub fn max(&self) -> Option<u32> {
        let above = u32::try_from(self.counts.len()).ok()?.checked_sub(1)?;
        Some(self.first + above)
    }

    /// The mean value over the seconds counted.
    pub fn mean(&self) -> Option<f64> {
        let total = self.total_s();
        let sum: u64 = self.bins().map(|(v, s)| u64::from(v) * s).sum();
        (total > 0).then_some(sum as f64 / total as f64)
    }
}

/// The best mean power for each duration of [`CURVE_DURATIONS_S`] that the
/// power series is long enough for.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PowerCurve {
    /// `(duration_s, joules)`: the most work done in any window of that
    /// many seconds, in order of duration. Whole joules, so merging is
    /// exact.
    best: Vec<(u32, u64)>,
}

impl PowerCurve {
    pub const fn new() -> Self {
        Self { best: Vec::new() }
    }

    /// Keeps `joules` for `duration_s` if it beats what is there.
    fn record(&mut self, duration_s: u32, joules: u64) {
        match self.best.binary_search_by_key(&duration_s, |b| b.0) {
            Ok(i) => self.best[i].1 = self.best[i].1.max(joules),
            Err(i) => self.best.insert(i, (duration_s, joules)),
        }
    }

    /// For each duration, the better of the two curves.
    pub fn merge(&mut self, other: &Self) {
        for &(duration_s, joules) in &other.best {
            self.record(duration_s, joules);
        }
    }

    /// The curve as `(duration_s, mean watts)`, shortest duration first.
    pub fn points(&self) -> impl Iterator<Item = (u32, f64)> + '_ {
        self.best
            .iter()
            .map(|&(duration_s, joules)| (duration_s, joules as f64 / f64::from(duration_s)))
    }

    /// The best mean power over `duration_s`, which has to be one of
    /// [`CURVE_DURATIONS_S`]. `None` when the series is shorter.
    pub fn mean_w(&self, duration_s: u32) -> Option<f64> {
        self.best
            .binary_search_by_key(&duration_s, |b| b.0)
            .ok()
            .map(|i| self.best[i].1 as f64 / f64::from(duration_s))
    }

    pub fn is_empty(&self) -> bool {
        self.best.is_empty()
    }
}

/// What weighted power needs: the 30-second rolling averages of a power
/// series, as their number and the sum of their fourth powers. Two series
/// pool by adding both.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct WeightedSums {
    /// Number of rolling averages: one per value from the 30th on.
    pub windows: u64,
    /// Sum of their fourth powers, in W⁴.
    pub fourth_power_sum: f64,
}

impl WeightedSums {
    /// Weighted power: the fourth root of the mean fourth power. `None`
    /// without a full window.
    pub fn weighted_power_w(&self) -> Option<f64> {
        (self.windows > 0).then(|| (self.fourth_power_sum / self.windows as f64).powf(0.25))
    }
}

/// How one step went: the rows from the first one of the step to the last
/// before the next step.
///
/// A step begins with the first row that names it. A row that names no
/// step stays in the step before it, and a paused row in the step the
/// workout stopped in; it counts towards `elapsed_s` only. A skipped step
/// has fewer rows, and one skipped before its first second has no result.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct StepResult {
    /// The `step_index` of its rows; `None` when they name no step.
    pub step_index: Option<u32>,
    /// `t_s` of its first row.
    pub start_s: u32,
    /// Its rows, pauses included.
    pub elapsed_s: u32,
    /// Its rows outside pauses.
    pub riding_s: u32,
    /// The targets sent, `target_power_w`: their mean is the target of the
    /// step as the trainer got it, after easing and clamping.
    pub target_w: RunningStat,
    pub power_w: RunningStat,
    /// The targets again, over the rows that a step is judged by: outside
    /// pauses, with both a target and power, and without the first
    /// [`SETTLE_S`] seconds of the step and after a pause, or without the
    /// first half of a part between two pauses that has fewer than twice as
    /// many.
    pub settled_target_w: RunningStat,
    /// Power over those rows.
    pub settled_power_w: RunningStat,
    /// The distance between 3-second power and the target of the same row,
    /// in watts, for every row that has both: its mean is the mean absolute
    /// error.
    pub error_w: RunningStat,
    /// Of those rows, how many had 3-second power inside the band around
    /// the target: see [`target_band_w`].
    pub in_band_s: u32,
    pub hr_bpm: RunningStat,
    /// The last heart rate of the step.
    pub end_hr_bpm: Option<u16>,
    pub cadence_rpm: RunningStat,
    pub speed_kph: RunningStat,
}

impl StepResult {
    /// The share of the judged rows with 3-second power inside the band.
    /// `None` when no row had both a target and 3-second power.
    pub fn in_band_share(&self) -> Option<f64> {
        let judged = self.error_w.count();
        (judged > 0).then(|| f64::from(self.in_band_s) / judged as f64)
    }

    /// Mean absolute error of 3-second power against the target, in watts.
    pub fn mean_abs_error_w(&self) -> Option<f64> {
        self.error_w.average()
    }

    fn push(&mut self, row: &Sample, carry: &mut StepCarry) {
        let power_w = row.power_w.map(clamp_power);
        let power_3s_w = carry.push_3s(row);
        self.elapsed_s += 1;
        if row.paused {
            // What comes after it is a part of its own.
            carry.first.clear();
            carry.settled = [self.settled_target_w, self.settled_power_w];
            return;
        }
        self.riding_s += 1;
        self.target_w.push(row.target_power_w.map(f64::from));
        self.power_w.push(power_w.map(f64::from));
        let judged = row.target_power_w.zip(power_w);
        let judged = judged.map(|(target, power)| [f64::from(target), f64::from(power)]);
        self.push_settled(judged, carry);
        if let (Some(target), Some(power)) = (row.target_power_w, power_3s_w) {
            let target = f64::from(target);
            let error = (power - target).abs();
            self.error_w.push(Some(error));
            if error <= target_band_w(target) {
                self.in_band_s += 1;
            }
        }
        self.hr_bpm.push(row.hr_bpm.map(f64::from));
        self.end_hr_bpm = row.hr_bpm.or(self.end_hr_bpm);
        self.cadence_rpm.push(row.cadence_rpm);
        self.speed_kph.push(row.speed_kph);
    }
}

/// Target and power of a row, in watts; `None` when one of them is missing.
type Judged = Option<[f64; 2]>;

impl StepResult {
    /// Adds the next row outside pauses to what the step is judged by. How
    /// long it will be until a pause or the end of the step is not known, so
    /// as long as this part is short its second half is counted anew with
    /// every row.
    fn push_settled(&mut self, row: Judged, carry: &mut StepCarry) {
        if carry.first.len() >= 2 * SETTLE_S as usize {
            return self.add_settled(row);
        }
        carry.first.push(row);
        [self.settled_target_w, self.settled_power_w] = carry.settled;
        for row in &carry.first[carry.first.len() / 2..] {
            self.add_settled(*row);
        }
    }

    fn add_settled(&mut self, row: Judged) {
        self.settled_target_w.push(row.map(|own| own[0]));
        self.settled_power_w.push(row.map(|own| own[1]));
    }
}

/// What the per-step results carry from one row to the next.
#[derive(Debug, Clone, Default)]
struct StepCarry {
    power_3s: Power3s,
    /// The first rows of the step in progress, or since its last pause.
    first: Vec<Judged>,
    /// Target and power that the step was judged by before these rows.
    settled: [RunningStat; 2],
}

impl StepCarry {
    /// 3-second power at a row, as the engine shows it: a paused row or one
    /// without power is left out.
    fn push_3s(&mut self, row: &Sample) -> Option<f64> {
        let power_w = row.power_w.filter(|_| !row.paused);
        self.power_3s.push_second(row.t_s, power_w)
    }
}

/// Adds `row` to the step it belongs to, opening a new one when the row
/// names another step than the one in progress.
fn push_step(steps: &mut Vec<StepResult>, row: &Sample, carry: &mut StepCarry) {
    let begins = match (steps.last(), row.step_index) {
        (None, _) => true,
        (Some(current), Some(index)) => current.step_index.is_some_and(|c| c != index),
        (Some(_), None) => false,
    };
    if begins {
        steps.push(StepResult {
            step_index: row.step_index,
            start_s: row.t_s,
            ..StepResult::default()
        });
        carry.first.clear();
        carry.settled = Default::default();
    }
    if let Some(current) = steps.last_mut() {
        // Rows before the first step are in the first step's result.
        current.step_index = current.step_index.or(row.step_index);
        current.push(row, carry);
    }
}

/// A power reading as the summary counts it: whole watts from 0 to
/// [`MAX_POWER_W`].
fn clamp_power(power_w: i32) -> u32 {
    u32::try_from(power_w).unwrap_or(0).min(MAX_POWER_W)
}

/// The per-step results of a series of rows, without the rest of the
/// summary: what [`SessionSummary::steps`] holds for the same rows.
pub fn step_results<'a>(rows: impl IntoIterator<Item = &'a Sample>) -> Vec<StepResult> {
    let mut steps = Vec::new();
    let mut carry = StepCarry::default();
    for row in rows {
        push_step(&mut steps, row, &mut carry);
    }
    steps
}

/// What is carried from one row to the next while a summary is built. Not
/// part of what the summary says: it is not stored, and two summaries that
/// say the same are equal whatever they carry.
#[derive(Debug, Clone, Default)]
struct Rolling {
    /// The last [`LONGEST_S`] values of the power series, as a ring.
    ring: Vec<u16>,
    /// The sum of the last `d` values, for each duration of the curve.
    sums: [u64; CURVE_DURATIONS_S.len()],
    /// The sum of the last [`WEIGHTED_WINDOW`] values.
    weighted_sum: u64,
    steps: StepCarry,
}

impl PartialEq for Rolling {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// The summary of a session, or of several merged into one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionSummary {
    /// [`SUMMARY_VERSION`] of the build that made it.
    pub version: u32,
    /// How many sessions are in it: 1 for a session, 0 for nothing yet.
    pub sessions: u32,
    /// The FTP that `load` was computed for. `None` when it was not known,
    /// or once sessions ridden at different FTPs are merged.
    pub ftp_w: Option<u32>,
    /// Rows, pauses included.
    pub elapsed_s: u64,
    /// Rows outside pauses.
    pub riding_s: u64,
    /// Rows outside pauses that have a power value: the length of the
    /// power series.
    pub power_s: u64,
    /// Work, in joules: the sum of the power series.
    pub work_j: u64,
    /// Load, for `ftp_w`. Of merged sessions, the sum of the loads of
    /// those that have one. `None` without an FTP, or under 30 values.
    pub load: Option<f64>,
    pub weighted: WeightedSums,
    /// Seconds per watt.
    pub power: Histogram,
    /// Seconds per beat a minute.
    pub heart_rate: Histogram,
    /// Seconds per revolution a minute; a half goes to the even neighbour.
    pub cadence: Histogram,
    pub power_curve: PowerCurve,
    /// One result per step played, in order. Of one session: empty once
    /// two sessions are merged.
    pub steps: Vec<StepResult>,
    #[serde(skip)]
    rolling: Rolling,
}

impl Default for SessionSummary {
    fn default() -> Self {
        Self::empty()
    }
}

impl SessionSummary {
    /// The summary of nothing: what to merge sessions into.
    pub fn empty() -> Self {
        Self {
            version: SUMMARY_VERSION,
            sessions: 0,
            ftp_w: None,
            elapsed_s: 0,
            riding_s: 0,
            power_s: 0,
            work_j: 0,
            load: None,
            weighted: WeightedSums::default(),
            power: Histogram::new(),
            heart_rate: Histogram::new(),
            cadence: Histogram::new(),
            power_curve: PowerCurve::new(),
            steps: Vec::new(),
            rolling: Rolling::default(),
        }
    }

    /// The summary of one session, before its first row. `ftp_w` is the
    /// FTP it is ridden at, `ftp_used_w`, for the load; without it there
    /// is no load.
    pub fn new(ftp_w: Option<u32>) -> Self {
        Self {
            sessions: 1,
            ftp_w: ftp_w.filter(|&ftp| ftp > 0),
            ..Self::empty()
        }
    }

    /// The summary of the rows of one session, in order.
    pub fn from_rows<'a>(ftp_w: Option<u32>, rows: impl IntoIterator<Item = &'a Sample>) -> Self {
        let mut summary = Self::new(ftp_w);
        for row in rows {
            summary.push(row);
        }
        summary
    }

    /// Adds the next row of the session. The work is the same for every
    /// row: a few sums, one bin in each histogram and one pass over the
    /// durations of the power curve.
    ///
    /// Only a summary being built takes rows: one read back from storage
    /// or merged no longer has the last values its windows need, so the
    /// rows of a session go into one summary from the first to the last.
    pub fn push(&mut self, row: &Sample) {
        self.sessions = self.sessions.max(1);
        self.elapsed_s += 1;
        let power_w = row.power_w.map(clamp_power);
        push_step(&mut self.steps, row, &mut self.rolling.steps);
        if row.paused {
            return;
        }
        self.riding_s += 1;
        if let Some(bpm) = row.hr_bpm {
            self.heart_rate.add(u32::from(bpm).min(MAX_HR_BPM), 1);
        }
        if let Some(rpm) = row.cadence_rpm.filter(|c| c.is_finite() && *c >= 0.0) {
            // Saturating: beyond the top bin is the top bin.
            let rpm = rpm.round_ties_even() as u32;
            self.cadence.add(rpm.min(MAX_CADENCE_RPM), 1);
        }
        if let Some(power_w) = power_w {
            self.push_power(power_w);
        }
    }

    /// Adds the next value of the power series.
    fn push_power(&mut self, power_w: u32) {
        let p = u64::from(power_w);
        // Position of this value in the series, from 0.
        let k = self.power_s as usize;
        self.power.add(power_w, 1);
        self.work_j += p;
        self.power_s += 1;

        let rolling = &mut self.rolling;
        // The value that leaves a window of `d` values is the one `d`
        // back. Read them before this value takes its place in the ring,
        // which for the longest window is the same slot.
        let back = |d: usize| (k >= d).then(|| u64::from(rolling.ring[(k - d) % LONGEST_S]));
        let leaving_weighted = back(WEIGHTED_WINDOW).unwrap_or(0);
        let mut leaving = [0u64; CURVE_DURATIONS_S.len()];
        for (slot, &d) in leaving.iter_mut().zip(&CURVE_DURATIONS_S) {
            *slot = back(d as usize).unwrap_or(0);
        }
        if rolling.ring.len() < LONGEST_S {
            rolling.ring.push(power_w as u16);
        } else {
            rolling.ring[k % LONGEST_S] = power_w as u16;
        }

        for (i, &d) in CURVE_DURATIONS_S.iter().enumerate() {
            rolling.sums[i] = rolling.sums[i] + p - leaving[i];
            if k + 1 >= d as usize {
                self.power_curve.record(d, rolling.sums[i]);
            }
        }
        rolling.weighted_sum = rolling.weighted_sum + p - leaving_weighted;
        if k + 1 >= WEIGHTED_WINDOW {
            let mean = rolling.weighted_sum as f64 / WEIGHTED_WINDOW as f64;
            self.weighted.windows += 1;
            self.weighted.fourth_power_sum += mean.powi(4);
        }
        self.load = self.load_at(self.ftp_w);
    }

    /// Folds `other` into this summary. The order and the grouping of
    /// merges do not matter: histograms and sums add, the power curve
    /// keeps the best of each duration. Merging with a summary of nothing
    /// changes nothing; merging two sessions drops the per-step results,
    /// which are of one session, and `ftp_w` unless both have the same.
    pub fn merge(&mut self, other: &Self) {
        if other.sessions == 0 {
            return;
        }
        if self.sessions == 0 {
            *self = Self {
                rolling: Rolling::default(),
                ..other.clone()
            };
            return;
        }
        self.sessions += other.sessions;
        if self.ftp_w != other.ftp_w {
            self.ftp_w = None;
        }
        self.elapsed_s += other.elapsed_s;
        self.riding_s += other.riding_s;
        self.power_s += other.power_s;
        self.work_j += other.work_j;
        self.load = match (self.load, other.load) {
            (Some(a), Some(b)) => Some(a + b),
            (a, b) => a.or(b),
        };
        self.weighted.windows += other.weighted.windows;
        self.weighted.fourth_power_sum += other.weighted.fourth_power_sum;
        self.power.merge(&other.power);
        self.heart_rate.merge(&other.heart_rate);
        self.cadence.merge(&other.cadence);
        self.power_curve.merge(&other.power_curve);
        self.steps.clear();
        // Nothing carries over: a merged summary is read, not added to.
        self.rolling = Rolling::default();
    }

    /// Seconds in pauses.
    pub fn paused_s(&self) -> u64 {
        self.elapsed_s - self.riding_s
    }

    pub fn work_kj(&self) -> f64 {
        self.work_j as f64 / 1000.0
    }

    /// Mean of the power series.
    pub fn average_power_w(&self) -> Option<f64> {
        (self.power_s > 0).then_some(self.work_j as f64 / self.power_s as f64)
    }

    pub fn max_power_w(&self) -> Option<u32> {
        self.power.max()
    }

    /// Weighted power of the power series; of merged sessions, of their
    /// rolling averages pooled.
    pub fn weighted_power_w(&self) -> Option<f64> {
        self.weighted.weighted_power_w()
    }

    /// Weighted power divided by `ftp_w`.
    pub fn intensity_at(&self, ftp_w: u32) -> Option<f64> {
        metrics::intensity(self.weighted_power_w()?, ftp_w)
    }

    /// Intensity for the FTP the summary was made for.
    pub fn intensity(&self) -> Option<f64> {
        self.intensity_at(self.ftp_w?)
    }

    /// The load these rows are for `ftp_w`, as one session.
    fn load_at(&self, ftp_w: Option<u32>) -> Option<f64> {
        let seconds = u32::try_from(self.power_s).unwrap_or(u32::MAX);
        metrics::load(self.weighted_power_w()?, ftp_w?, seconds)
    }

    pub fn average_hr_bpm(&self) -> Option<f64> {
        self.heart_rate.mean()
    }

    pub fn max_hr_bpm(&self) -> Option<u32> {
        self.heart_rate.max()
    }

    /// Mean cadence, from values rounded to whole rpm.
    pub fn average_cadence_rpm(&self) -> Option<f64> {
        self.cadence.mean()
    }

    /// Seconds in each power zone for `ftp_w`: index 0 is zone 1. Read
    /// from the histogram, so it answers for any FTP, not only the one the
    /// session was ridden at. All 0 when `ftp_w` is 0.
    pub fn time_in_zones(&self, ftp_w: u32) -> [u64; PowerZone::COUNT as usize] {
        let mut zones = [0; PowerZone::COUNT as usize];
        for (watts, seconds) in self.power.bins() {
            if let Some(zone) = PowerZone::of(f64::from(watts), ftp_w) {
                zones[usize::from(zone.number()) - 1] += seconds;
            }
        }
        zones
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fixed-seed generator: tests repeat exactly.
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            self.0 >> 33
        }

        /// A whole number from `low` to `high`.
        fn between(&mut self, low: i64, high: i64) -> i64 {
            low + (self.next() % (high - low + 1) as u64) as i64
        }
    }

    /// A ride-like stream: steps of 5 minutes with targets from 120 to
    /// 300 W and noisy power around them, heart rate that follows, a pause
    /// now and then, and readings missing here and there.
    fn ride(seed: u64, rows: u32) -> Vec<Sample> {
        let mut rng = Lcg(seed);
        (0..rows)
            .map(|t| {
                let step = t / 300;
                let target = 120 + 45 * (step * 7 % 5) as i64;
                let paused = t % 1900 >= 1880;
                let power = match t % 211 {
                    17..=20 => None,
                    21 => Some(0),
                    _ if paused => Some(rng.between(0, 30) as i32),
                    _ => Some((target + rng.between(-25, 25)) as i32),
                };
                Sample {
                    t_s: t,
                    step_index: Some(step),
                    target_power_w: (step % 6 != 5).then_some(target as u16),
                    power_w: power,
                    hr_bpm: (t % 97 != 3).then(|| (100 + target / 4 + rng.between(-3, 3)) as u16),
                    cadence_rpm: (t % 131 != 9).then(|| rng.between(700, 1000) as f64 / 10.0),
                    speed_kph: Some(rng.between(2500, 3500) as f64 / 100.0),
                    paused,
                    erg_on: step % 6 != 5,
                    power_readings: None,
                }
            })
            .collect()
    }

    /// The power series of some rows, as the summary defines it.
    fn series(rows: &[Sample]) -> Vec<f64> {
        rows.iter()
            .filter(|r| !r.paused)
            .filter_map(|r| r.power_w)
            .map(|w| f64::from(clamp_power(w)))
            .collect()
    }

    /// Seconds per value, counted directly.
    fn count(values: impl Iterator<Item = u32>) -> Histogram {
        let mut histogram = Histogram::new();
        let mut values: Vec<u32> = values.collect();
        values.sort_unstable();
        for v in values {
            histogram.add(v, 1);
        }
        histogram
    }

    /// The most work in any window of `d` values, by trying every window.
    fn best_window(series: &[f64], d: usize) -> Option<u64> {
        series
            .windows(d)
            .map(|w| w.iter().sum::<f64>() as u64)
            .max()
    }

    fn close(a: Option<f64>, b: Option<f64>) -> bool {
        match (a, b) {
            (Some(a), Some(b)) => (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0),
            (None, None) => true,
            _ => false,
        }
    }

    /// Everything a summary says, against the same thing computed over the
    /// whole of `rows` at once by other code.
    fn check_against_batch(summary: &SessionSummary, rows: &[Sample], ftp_w: u32) {
        let riding: Vec<&Sample> = rows.iter().filter(|r| !r.paused).collect();
        let power = series(rows);
        let batch = metrics::summarize_power(&power);

        assert_eq!(summary.version, SUMMARY_VERSION);
        assert_eq!(summary.elapsed_s, rows.len() as u64);
        assert_eq!(summary.riding_s, riding.len() as u64);
        assert_eq!(summary.paused_s(), (rows.len() - riding.len()) as u64);
        assert_eq!(summary.power_s, power.len() as u64);
        assert_eq!(summary.work_j as f64, batch.work_j);
        assert!(close(summary.average_power_w(), batch.average_w));
        assert_eq!(summary.max_power_w().map(f64::from), batch.max_w);
        assert!(close(summary.weighted_power_w(), batch.weighted_power_w));
        assert!(close(summary.intensity(), batch.intensity(ftp_w)));
        assert!(close(summary.load, batch.load(ftp_w)));

        assert_eq!(summary.power, count(power.iter().map(|&w| w as u32)));
        assert_eq!(
            summary.heart_rate,
            count(riding.iter().filter_map(|r| r.hr_bpm).map(u32::from))
        );
        assert_eq!(
            summary.cadence,
            count(
                riding
                    .iter()
                    .filter_map(|r| r.cadence_rpm)
                    .map(|c| c.round_ties_even() as u32)
            )
        );
        assert_eq!(summary.power.total_s(), summary.power_s);

        let curve: Vec<(u32, u64)> = CURVE_DURATIONS_S
            .iter()
            .filter_map(|&d| Some((d, best_window(&power, d as usize)?)))
            .collect();
        assert_eq!(summary.power_curve.best, curve);
    }

    #[test]
    fn incremental_equals_batch_at_every_length() {
        let ftp = 240;
        let rows = ride(1, 2 * 3600 + 451);
        let mut summary = SessionSummary::new(Some(ftp));
        check_against_batch(&summary, &[], ftp);
        for (i, row) in rows.iter().enumerate() {
            summary.push(row);
            // The batch side is linear in the rows, so checking every row
            // would be quadratic: check the start, the window edges and
            // then every few hundred rows.
            if i < 70 || i % 617 == 0 || i + 1 == rows.len() {
                check_against_batch(&summary, &rows[..=i], ftp);
            }
        }
        // The curve reached 2 h and stopped there; the pauses and the gaps
        // took a few values out of the series.
        assert_eq!(summary.power_curve.best.last().map(|b| b.0), Some(7200));
        assert!(summary.power_s < summary.riding_s && summary.riding_s < summary.elapsed_s);
        assert!(summary.weighted_power_w() > summary.average_power_w());
        assert_eq!(summary, SessionSummary::from_rows(Some(ftp), &rows));
    }

    #[test]
    fn a_ride_longer_than_the_longest_window() {
        // Past 6 h the ring wraps: the windows still see the right values.
        let rows = ride(7, 6 * 3600 + 1200);
        let summary = SessionSummary::from_rows(Some(250), &rows);
        check_against_batch(&summary, &rows, 250);
        assert_eq!(summary.power_curve.best.len(), CURVE_DURATIONS_S.len());
        assert!(summary.rolling.ring.len() == LONGEST_S);
    }

    #[test]
    fn two_halves_merge_into_the_whole() {
        let ftp = 250;
        let rows = ride(3, 5400);
        let (first, second) = rows.split_at(2000);
        let a = SessionSummary::from_rows(Some(ftp), first);
        let b = SessionSummary::from_rows(Some(ftp), second);
        let whole = SessionSummary::from_rows(Some(ftp), &rows);
        let mut merged = a.clone();
        merged.merge(&b);

        // Histograms and the sums that count rows are those of the whole.
        assert_eq!(merged.sessions, 2);
        assert_eq!(merged.ftp_w, Some(ftp));
        assert_eq!(merged.elapsed_s, whole.elapsed_s);
        assert_eq!(merged.riding_s, whole.riding_s);
        assert_eq!(merged.power_s, whole.power_s);
        assert_eq!(merged.work_j, whole.work_j);
        assert_eq!(merged.power, whole.power);
        assert_eq!(merged.heart_rate, whole.heart_rate);
        assert_eq!(merged.cadence, whole.cadence);
        assert_eq!(merged.average_power_w(), whole.average_power_w());
        assert_eq!(merged.time_in_zones(ftp), whole.time_in_zones(ftp));

        // The power curve is the better of the two at each duration: a
        // window is inside one session, never across two.
        let (pa, pb) = (series(first), series(second));
        for &d in &CURVE_DURATIONS_S {
            let best = best_window(&pa, d as usize).max(best_window(&pb, d as usize));
            assert_eq!(
                merged.power_curve.mean_w(d),
                best.map(|j| j as f64 / f64::from(d)),
                "{d} s"
            );
            assert!(merged.power_curve.mean_w(d) <= whole.power_curve.mean_w(d));
        }
        // Weighted power pools the rolling averages of both, and load adds.
        let pooled = a.weighted.fourth_power_sum + b.weighted.fourth_power_sum;
        let windows = a.weighted.windows + b.weighted.windows;
        assert_eq!(windows, whole.weighted.windows - 29);
        assert_eq!(
            merged.weighted_power_w(),
            Some((pooled / windows as f64).powf(0.25))
        );
        assert_eq!(merged.load, Some(a.load.unwrap() + b.load.unwrap()));
        // Step results are of one session.
        assert!(!a.steps.is_empty() && merged.steps.is_empty());
    }

    #[test]
    fn merging_does_not_depend_on_order_or_grouping() {
        let parts: Vec<SessionSummary> = [(11, 1500, 250), (12, 4000, 250), (13, 900, 260)]
            .iter()
            .map(|&(seed, rows, ftp)| SessionSummary::from_rows(Some(ftp), &ride(seed, rows)))
            .collect();
        let fold = |order: &[usize]| {
            let mut all = SessionSummary::empty();
            for &i in order {
                all.merge(&parts[i]);
            }
            all
        };
        let abc = fold(&[0, 1, 2]);
        assert_eq!(abc.sessions, 3);
        assert_eq!(abc.ftp_w, None, "ridden at two FTPs");
        assert_eq!(abc.elapsed_s, 6400);
        // Whole numbers merge exactly, in any order.
        for order in [[2, 1, 0], [1, 0, 2], [1, 2, 0]] {
            let other = fold(&order);
            assert_eq!(other.power, abc.power);
            assert_eq!(other.heart_rate, abc.heart_rate);
            assert_eq!(other.cadence, abc.cadence);
            assert_eq!(other.power_curve, abc.power_curve);
            assert_eq!(
                (
                    other.sessions,
                    other.elapsed_s,
                    other.riding_s,
                    other.work_j
                ),
                (abc.sessions, abc.elapsed_s, abc.riding_s, abc.work_j)
            );
            assert_eq!(other.weighted.windows, abc.weighted.windows);
            assert_eq!(other.ftp_w, None);
            // The two sums of fractions agree to the last digits.
            assert!(close(other.weighted_power_w(), abc.weighted_power_w()));
            assert!(close(other.load, abc.load));
        }
        // Grouping: (a + b) + c against a + (b + c).
        let mut bc = parts[1].clone();
        bc.merge(&parts[2]);
        let mut a_bc = parts[0].clone();
        a_bc.merge(&bc);
        assert_eq!(a_bc.power, abc.power);
        assert_eq!(a_bc.power_curve, abc.power_curve);
        assert_eq!(a_bc.work_j, abc.work_j);
        assert!(close(a_bc.load, abc.load));
        assert_eq!(a_bc.ftp_w, None);

        // Nothing merged into a session, or a session into nothing, is
        // that session, step results and all.
        let mut same = parts[0].clone();
        same.merge(&SessionSummary::empty());
        assert_eq!(same, parts[0]);
        let mut from_nothing = SessionSummary::empty();
        from_nothing.merge(&parts[0]);
        assert_eq!(from_nothing, parts[0]);
        assert!(!from_nothing.steps.is_empty());
    }

    #[test]
    fn time_in_zone_from_the_histogram_is_a_direct_count() {
        let rows = ride(5, 4000);
        let summary = SessionSummary::from_rows(Some(250), &rows);
        // For the FTP of the ride and for others: the answer is in the
        // histogram, not stored for one FTP.
        for ftp in [250, 200, 317, 1] {
            let mut direct = [0u64; 7];
            for watts in series(&rows) {
                let zone = PowerZone::of(watts, ftp).unwrap();
                direct[usize::from(zone.number()) - 1] += 1;
            }
            assert_eq!(summary.time_in_zones(ftp), direct, "FTP {ftp}");
            assert_eq!(direct.iter().sum::<u64>(), summary.power_s);
        }
        assert_eq!(summary.time_in_zones(0), [0; 7]);
        // On a boundary: 110 W at FTP 200 is 55 %, the first watt of zone 2.
        let mut edge = SessionSummary::new(Some(200));
        for (t, watts) in [109, 110, 110, 150, 300].into_iter().enumerate() {
            edge.push(&Sample {
                t_s: t as u32,
                power_w: Some(watts),
                ..Sample::default()
            });
        }
        assert_eq!(edge.time_in_zones(200), [1, 2, 1, 0, 0, 0, 1]);
    }

    fn row(t_s: u32, step: u32, target: Option<u16>, power: Option<i32>) -> Sample {
        Sample {
            t_s,
            step_index: Some(step),
            target_power_w: target,
            power_w: power,
            hr_bpm: Some(120 + t_s as u16),
            cadence_rpm: Some(80.0 + f64::from(t_s)),
            speed_kph: Some(30.0),
            paused: false,
            erg_on: target.is_some(),
            power_readings: None,
        }
    }

    #[test]
    fn step_results_by_hand() {
        let mut rows = vec![
            // Step 0, target 200 W: 3-second power 190, 200, 210, 220.
            row(0, 0, Some(200), Some(190)),
            row(1, 0, Some(200), Some(210)),
            row(2, 0, Some(200), Some(230)),
            row(3, 0, Some(200), Some(220)),
            // Paused in step 0: counts as elapsed only.
            Sample {
                paused: true,
                ..row(4, 0, Some(100), Some(20))
            },
            // Step 1, free: no target, so nothing to judge.
            row(5, 1, None, Some(150)),
            row(6, 1, None, None),
            // Step 2 skipped. Step 3, target 100 W.
            row(7, 3, Some(100), Some(100)),
        ];
        rows[3].hr_bpm = None;
        let summary = SessionSummary::from_rows(Some(200), &rows);
        assert_eq!(summary.steps, step_results(&rows));
        let steps = &summary.steps;
        assert_eq!(
            steps
                .iter()
                .map(|s| (s.step_index, s.start_s, s.elapsed_s, s.riding_s))
                .collect::<Vec<_>>(),
            [(Some(0), 0, 5, 4), (Some(1), 5, 2, 2), (Some(3), 7, 1, 1)]
        );
        let first = &steps[0];
        assert_eq!(first.target_w.average(), Some(200.0));
        assert_eq!(first.power_w.average(), Some(212.5));
        assert_eq!(first.power_w.max(), Some(230.0));
        // Errors of 10, 0, 10 and 20 W; the band at 200 W is 10 W.
        assert_eq!(first.mean_abs_error_w(), Some(10.0));
        assert_eq!(first.in_band_share(), Some(0.75));
        // The last heart rate there was, and cadence over the riding rows.
        assert_eq!(first.end_hr_bpm, Some(122));
        assert_eq!(first.hr_bpm.count(), 3);
        assert_eq!(first.cadence_rpm.average(), Some(81.5));

        let free = &steps[1];
        assert_eq!(free.target_w.average(), None);
        assert_eq!(free.mean_abs_error_w(), None);
        assert_eq!(free.in_band_share(), None);
        assert_eq!(free.power_w.average(), Some(150.0));
        assert_eq!(free.end_hr_bpm, Some(126));

        // 3-second power at the first row of step 3 still holds the row
        // before it: (150 + 100) / 2 against 100 W, outside the 5 W band.
        let last = &steps[2];
        assert_eq!(last.mean_abs_error_w(), Some(25.0));
        assert_eq!(last.in_band_share(), Some(0.0));
    }

    #[test]
    fn a_step_is_judged_once_the_trainer_has_reached_its_target() {
        // Power says which second it is; the target is a ramp.
        let judged = |riding: &[bool], power: &dyn Fn(usize) -> Option<i32>| {
            let rows = riding.iter().enumerate().map(|(t, riding)| Sample {
                paused: !riding,
                ..row(t as u32, 0, Some(200 + 2 * t as u16), power(t))
            });
            let rows: Vec<Sample> = rows.collect();
            let mut own = step_results(&rows);
            let live = SessionSummary::from_rows(None, &rows);
            assert_eq!(live.steps, own);
            let own = own.remove(0);
            let [target, power] = [own.settled_target_w, own.settled_power_w];
            assert_eq!(target.count(), power.count());
            (power.count(), power.sum(), target.sum())
        };
        let all = |t: usize| Some(t as i32);
        // From 10 s on without the first five, and a shorter one without
        // its first half: of 7 s the last four.
        assert_eq!(judged(&[true; 30], &all), (25, 425.0, 5850.0));
        assert_eq!(judged(&[true; 11], &all), (6, 45.0, 1290.0));
        assert_eq!(judged(&[true; 10], &all), (5, 35.0, 1070.0));
        assert_eq!(judged(&[true; 7], &all), (4, 18.0, 836.0));
        assert_eq!(judged(&[true; 1], &all), (1, 0.0, 200.0));
        // The trainer needs its time after a pause as well: of two seconds
        // the last one, and of the seven after it the last four.
        let mut pause = [true; 12];
        pause[2..5].fill(false);
        assert_eq!(judged(&pause, &all), (5, 39.0, 1078.0));
        let mut pause = [true; 30];
        pause[10..13].fill(false);
        assert_eq!(judged(&pause, &all), (17, 317.0, 4034.0));
        // Where power is missing the target is left out too.
        let gap = |t: usize| (t != 8).then_some(t as i32);
        assert_eq!(judged(&[true; 11], &gap), (5, 37.0, 1074.0));
    }

    #[test]
    fn rows_without_a_step_stay_where_they_fall() {
        let unnamed = |t_s| Sample {
            step_index: None,
            ..row(t_s, 0, None, Some(100))
        };
        let rows = [
            unnamed(0),
            row(1, 0, None, Some(100)),
            unnamed(2),
            row(3, 1, None, Some(100)),
            unnamed(4),
        ];
        let spans: Vec<(Option<u32>, u32, u32)> = step_results(&rows)
            .iter()
            .map(|s| (s.step_index, s.start_s, s.elapsed_s))
            .collect();
        assert_eq!(spans, [(Some(0), 0, 3), (Some(1), 3, 2)]);
        // No step at all is one result without an index.
        let spans = step_results(&[unnamed(0), unnamed(1)]);
        assert_eq!(spans.len(), 1);
        assert_eq!((spans[0].step_index, spans[0].elapsed_s), (None, 2));
        assert!(step_results(&[]).is_empty());
    }

    #[test]
    fn stray_readings_are_held_to_the_range() {
        let mut summary = SessionSummary::new(None);
        for (t, power) in [-40, 0, 5001, i32::MAX].into_iter().enumerate() {
            summary.push(&Sample {
                t_s: t as u32,
                power_w: Some(power),
                hr_bpm: Some(300),
                cadence_rpm: Some(if t == 0 { f64::NAN } else { 400.0 }),
                ..Sample::default()
            });
        }
        assert_eq!(summary.power.min(), Some(0));
        assert_eq!(summary.power.max(), Some(MAX_POWER_W));
        assert_eq!(summary.power.seconds_at(0), 2);
        assert_eq!(summary.power.seconds_at(MAX_POWER_W), 2);
        assert_eq!(summary.work_j, 2 * u64::from(MAX_POWER_W));
        assert_eq!(summary.heart_rate.seconds_at(MAX_HR_BPM), 4);
        assert_eq!(summary.cadence.seconds_at(MAX_CADENCE_RPM), 3);
        // No FTP: no load, and no intensity of its own.
        assert_eq!((summary.load, summary.intensity()), (None, None));
    }

    #[test]
    fn a_histogram_keeps_no_empty_ends() {
        let mut h = Histogram::new();
        assert_eq!(
            (h.min(), h.max(), h.mean(), h.total_s()),
            (None, None, None, 0)
        );
        h.add(150, 2);
        h.add(148, 1);
        h.add(153, 1);
        h.add(151, 0);
        assert_eq!(h.bins().collect::<Vec<_>>(), [(148, 1), (150, 2), (153, 1)]);
        assert_eq!((h.min(), h.max(), h.total_s()), (Some(148), Some(153), 4));
        assert_eq!(h.mean(), Some(150.25));
        assert_eq!(
            (h.seconds_at(149), h.seconds_at(150), h.seconds_at(9)),
            (0, 2, 0)
        );
        // The same bins added in another order are the same histogram.
        let mut other = Histogram::new();
        other.add(153, 1);
        other.add(150, 2);
        other.add(148, 1);
        assert_eq!(h, other);
        let mut twice = h.clone();
        twice.merge(&other);
        assert_eq!(
            twice.bins().collect::<Vec<_>>(),
            [(148, 2), (150, 4), (153, 2)]
        );
    }

    #[test]
    fn a_summary_survives_json_and_says_its_version() {
        let rows = ride(9, 3600);
        let summary = SessionSummary::from_rows(Some(250), &rows);
        let json = serde_json::to_string(&summary).unwrap();
        let back: SessionSummary = serde_json::from_str(&json).unwrap();
        assert_eq!(back, summary);
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["version"], SUMMARY_VERSION);
        assert_eq!(value["power_curve"][0][0], 1);
        // What is carried between rows is not written.
        assert!(value.get("rolling").is_none());
        // The size on disk of an hour: a few kilobytes.
        assert!(json.len() < 9_000, "{} bytes", json.len());
    }

    /// Not a check: prints what a row costs. Run with
    /// `cargo test -p takeapull-core --release -- --ignored --nocapture cost`.
    #[test]
    #[ignore = "a measurement, not a check"]
    fn cost_of_a_row() {
        let rows = ride(21, 8 * 3600);
        let start = std::time::Instant::now();
        let rounds = 20;
        let mut work = 0;
        for _ in 0..rounds {
            let summary = SessionSummary::from_rows(Some(250), &rows);
            work += summary.work_j;
        }
        let per_row = start.elapsed().as_nanos() as f64 / (rounds * rows.len()) as f64;
        println!("{per_row:.0} ns a row over {} rows ({work})", rows.len());
        let hour = SessionSummary::from_rows(Some(250), &ride(9, 3600));
        println!(
            "one hour: {} bytes of JSON",
            serde_json::to_string(&hour).unwrap().len()
        );
    }
}
