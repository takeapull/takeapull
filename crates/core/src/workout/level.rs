//! The level of a workout: how demanding it is within its zone, from 1.0
//! to about 10, on one scale per zone across all durations.
//!
//! Load says what a workout costs; the level says how hard it is to finish.
//! Two workouts with the same load can sit levels apart: forty minutes in
//! one piece are harder than four tens with rests between them.
//!
//! The level is computed from the steps every time it is needed. It is
//! never stored in a workout file, a session or the dataset, because the
//! formula will change; [`LEVEL_VERSION`] names the one in use.
//!
//! # The model
//!
//! A reference rider rides the workout second by second, at every target
//! exactly. Power `p` is a share of FTP: 1.0 is FTP. Three kinds of fatigue
//! are followed:
//!
//! - **Reserve used**: a fast reserve of [`RESERVE_FTP_S`] seconds at FTP
//!   drains above FTP, by `(p - 1) / RESERVE_FTP_S` a second, and refills
//!   below it, by `(1 - p) / RESERVE_FTP_S` of what is used a second. 1.0
//!   is an empty reserve.
//! - **Slow fatigue** builds with riding at a rate of `0.9 p^7 + 0.1 p` an
//!   hour, which is 1 an hour at FTP; above FTP it builds as at FTP, the
//!   rest is the reserve's. Riding at or below [`RECOVERY_CEILING`] adds
//!   none. 1.0 is what an hour at FTP leaves. It has two parts:
//!   - **Strain**: [`STRAIN_SHARE`] of what riding above
//!     [`ENDURANCE_CEILING`] costs beyond riding at that ceiling. It
//!     clears below the ceiling, by `(ceiling - p) / STRAIN_CLEAR_S` of
//!     itself a second.
//!   - **Wear**: the rest. It never clears within a workout.
//!
//! The workout's **demand** is the highest sum of the three over the
//! workout: how close the reference rider comes to the limit. Each zone
//! has an entry and a top anchor workout, which are level 1 and level 10;
//! between them the level is logarithmic in demand, so one level is the
//! same relative step in demand anywhere on a zone's scale:
//!
//! ```text
//! level = 1 + 9 * ln(demand / entry) / ln(top / entry)
//! ```
//!
//! A workout below the entry anchor is level 1.0; there is no ceiling.
//!
//! Every parameter is judgement, written down with where its value comes
//! from. None is fitted to data: there is none yet.

use std::sync::OnceLock;

use serde::Serialize;

use super::{Category, StepKind, TargetKind, Workout};

/// The version of the level formula: the model, its parameters, the anchors
/// and the zone floors. A change that moves any level needs a new version.
pub const LEVEL_VERSION: &str = "level/v1";

/// The reference rider's fast reserve, in seconds at FTP: the work above
/// FTP that empties it, W′ in the critical-power model. 75 s at FTP is
/// 18.75 kJ for a rider with an FTP of 250 W, in the middle of the 15 to
/// 25 kJ usually reported for trained riders. At 50 % of FTP it refills
/// with a time constant of 150 s.
pub const RESERVE_FTP_S: f64 = 75.0;

/// Exponent of the intensity-driven part of slow fatigue.
///
/// With [`SLOW_BASE`], the rate `(1 - SLOW_BASE) p^7 + SLOW_BASE p` makes
/// `1 / rate` the hours the reference rider could hold `p`: 1 at FTP, 1.4
/// at 95 %, 1.9 at 90 %, 2.7 at 85 %, 5.1 at 75 %, 9.2 at 65 % and 11.7 at
/// 60 %. Those are judgement for a trained rider.
pub const SLOW_EXPONENT: i32 = 7;

/// Share of the slow-fatigue rate at FTP that grows only in proportion to
/// power: it keeps long easy riding from costing almost nothing.
pub const SLOW_BASE: f64 = 0.1;

/// Riding at or below this share of FTP, the top of power zone 1, adds no
/// slow fatigue: it is recovery. So a longer or easier rest never makes a
/// workout harder.
pub const RECOVERY_CEILING: f64 = 0.55;

/// The top of power zone 2, endurance. Strain is what riding above it
/// costs beyond riding at it, and it clears only below it.
pub const ENDURANCE_CEILING: f64 = 0.75;

/// The share of the extra slow fatigue of riding above
/// [`ENDURANCE_CEILING`] that is strain and clears with easy riding. The
/// rest is wear and stays. Judgement: most of what makes the end of a long
/// threshold effort hard is gone after a few minutes of easy spinning, but
/// not all of it.
pub const STRAIN_SHARE: f64 = 0.8;

/// How fast strain clears below [`ENDURANCE_CEILING`]: `(ceiling - p) /
/// STRAIN_CLEAR_S` of it a second. At 50 % of FTP that is a time constant
/// of 300 s, so 5 minutes of easy spinning clear about two thirds; at 65 %
/// it is 750 s. Judgement.
pub const STRAIN_CLEAR_S: f64 = 75.0;

/// The zones the level is modelled for. Recovery has no level on purpose:
/// how hard it is, is not the point of a recovery ride.
pub const LEVEL_ZONES: [Category; 7] = [
    Category::Endurance,
    Category::Tempo,
    Category::SweetSpot,
    Category::Threshold,
    Category::Vo2max,
    Category::Anaerobic,
    Category::Sprint,
];

/// The floor of a zone in percent of FTP: the power its work is done at
/// or above. The zone floors of `zones` where a zone matches a category;
/// 88 % for sweet spot, its commonly given lower edge.
pub fn zone_floor_pct(category: Category) -> Option<u32> {
    Some(match category {
        Category::Endurance => 55,
        Category::Tempo => 75,
        Category::SweetSpot => 88,
        Category::Threshold => 90,
        Category::Vo2max => 105,
        Category::Anaerobic => 120,
        Category::Sprint => 150,
        _ => return None,
    })
}

/// Fatigue of the reference rider: what is used of the reserve, and the
/// two parts of slow fatigue. Each is a share of the limit: 1.0 is an
/// empty reserve, or what an hour at FTP leaves.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
pub struct Fatigue {
    pub reserve: f64,
    pub strain: f64,
    pub wear: f64,
}

impl Fatigue {
    pub fn total(&self) -> f64 {
        self.reserve + self.strain + self.wear
    }

    /// One second at `p`, a share of FTP.
    fn ride(&mut self, p: f64) {
        let p = if p.is_finite() { p.max(0.0) } else { 0.0 };
        if p > 1.0 {
            self.reserve += (p - 1.0) / RESERVE_FTP_S;
        } else {
            self.reserve -= self.reserve * (1.0 - p) / RESERVE_FTP_S;
        }
        let slow = slow_rate(p);
        let extra = slow - slow_rate(p.min(ENDURANCE_CEILING));
        self.wear += slow - STRAIN_SHARE * extra;
        self.strain += STRAIN_SHARE * extra;
        if p < ENDURANCE_CEILING {
            self.strain -= self.strain * (ENDURANCE_CEILING - p) / STRAIN_CLEAR_S;
        }
    }

    fn max(self, other: Self) -> Self {
        Self {
            reserve: self.reserve.max(other.reserve),
            strain: self.strain.max(other.strain),
            wear: self.wear.max(other.wear),
        }
    }
}

/// Slow fatigue a second at `p`: 1/3600 at FTP and above, none at or below
/// [`RECOVERY_CEILING`].
fn slow_rate(p: f64) -> f64 {
    if p <= RECOVERY_CEILING {
        return 0.0;
    }
    let p = p.min(1.0);
    ((1.0 - SLOW_BASE) * p.powi(SLOW_EXPONENT) + SLOW_BASE * p) / 3600.0
}

/// A workout's level and what explains it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Level {
    /// The level, from 1.0; shown with one decimal.
    pub value: f64,
    pub category: Category,
    /// The highest total fatigue: what the level is computed from.
    pub demand: f64,
    /// Where the demand is highest, in seconds from the start.
    pub hardest_s: u32,
    /// The fatigue at that second.
    pub at_hardest: Fatigue,
    /// The highest value of each kind of fatigue over the workout.
    pub peak: Fatigue,
    /// The zone's floor in percent of FTP.
    pub floor_pct: u32,
    /// Seconds at or above the zone's floor.
    pub at_floor_s: u32,
    /// The longest run of seconds at or above the zone's floor.
    pub longest_at_floor_s: u32,
    /// Seconds above FTP.
    pub above_ftp_s: u32,
}

/// What the reference rider goes through in a 1 Hz trace of power as a
/// share of FTP.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Ride {
    demand: f64,
    hardest_s: u32,
    at_hardest: Fatigue,
    peak: Fatigue,
}

fn ride(trace: &[f64]) -> Ride {
    let mut now = Fatigue::default();
    let mut out = Ride::default();
    for (t, &p) in trace.iter().enumerate() {
        now.ride(p);
        out.peak = out.peak.max(now);
        if now.total() > out.demand {
            out.demand = now.total();
            out.hardest_s = u32::try_from(t).unwrap_or(u32::MAX);
            out.at_hardest = now;
        }
    }
    out
}

/// A piece of an anchor workout: seconds, then power at the start and the
/// end in percent of FTP.
type Piece = (u32, f64, f64);

/// The 1 Hz trace of anchor pieces, as a share of FTP, played as steps
/// are: a ramp goes from its start in its first second to its end in its
/// last.
fn anchor_trace(pieces: &[Piece]) -> Vec<f64> {
    let mut trace = Vec::new();
    for &(d, a, b) in pieces {
        for k in 0..d {
            let pct = if d <= 1 {
                a
            } else {
                a + (b - a) * f64::from(k) / f64::from(d - 1)
            };
            trace.push(pct / 100.0);
        }
    }
    trace
}

/// `n` efforts of `on_s` seconds at `pct`, `off_s` seconds at 50 % between
/// them, after a 10-minute warm-up from 50 to 75 % and before a 5-minute
/// cool-down from 60 to 45 %.
fn intervals(n: u32, on_s: u32, pct: f64, off_s: u32) -> Vec<Piece> {
    let mut pieces = vec![(600, 50.0, 75.0)];
    for i in 0..n {
        if i > 0 {
            pieces.push((off_s, 50.0, 50.0));
        }
        pieces.push((on_s, pct, pct));
    }
    pieces.push((300, 60.0, 45.0));
    pieces
}

/// The entry and the top anchor of a zone: level 1 and level 10.
/// Judgement: the entry is a first workout of the zone for a rider new to
/// it, the top the hardest a well-trained rider would do.
fn anchors(category: Category) -> Option<(Vec<Piece>, Vec<Piece>)> {
    Some(match category {
        // 30 minutes at 60 %; 5 hours at 72 %.
        Category::Endurance => (vec![(1800, 60.0, 60.0)], vec![(18_000, 72.0, 72.0)]),
        // 2 × 10 min at 78 %; 3 × 50 min at 86 %.
        Category::Tempo => (intervals(2, 600, 78.0, 300), intervals(3, 3000, 86.0, 300)),
        // 3 × 6 min at 88 % with 4 min rests; 3 × 35 min at 92 %.
        Category::SweetSpot => (intervals(3, 360, 88.0, 240), intervals(3, 2100, 92.0, 300)),
        // 3 × 5 min at 95 %; 2 × 30 min at 100 %.
        Category::Threshold => (intervals(3, 300, 95.0, 300), intervals(2, 1800, 100.0, 300)),
        // 4 × 2 min at 110 % with 3 min rests; 6 × 5 min at 118 %.
        Category::Vo2max => (intervals(4, 120, 110.0, 180), intervals(6, 300, 118.0, 180)),
        // The roughest anchors of all, starting values to be checked on
        // real rides: the reserve does most of the work here, and the
        // model knows nothing of how fast a rider recovers from a sprint.
        // 4 × 30 s at 140 % with 4 min rests; 10 × 1 min at 150 % with
        // 2:30 rests.
        Category::Anaerobic => (intervals(4, 30, 140.0, 240), intervals(10, 60, 150.0, 150)),
        // 4 × 10 s at 180 % with 4 min rests; 16 × 15 s at 220 % with 2 min
        // rests. Shorter and harder than a trainer in ERG can follow:
        // they set the scale, they are not workouts.
        Category::Sprint => (intervals(4, 10, 180.0, 240), intervals(16, 15, 220.0, 120)),
        _ => return None,
    })
}

/// Demand of the entry and the top anchor of each modelled zone, in the
/// order of [`LEVEL_ZONES`].
fn anchor_demands() -> &'static [(f64, f64); 7] {
    static DEMANDS: OnceLock<[(f64, f64); 7]> = OnceLock::new();
    DEMANDS.get_or_init(|| {
        LEVEL_ZONES.map(|zone| {
            let (entry, top) = anchors(zone).unwrap_or_default();
            (
                ride(&anchor_trace(&entry)).demand,
                ride(&anchor_trace(&top)).demand,
            )
        })
    })
}

/// The level of `demand` on the scale of `category`. `None` for a zone that
/// is not modelled.
pub fn level_of_demand(category: Category, demand: f64) -> Option<f64> {
    let zone = LEVEL_ZONES.iter().position(|&z| z == category)?;
    let (entry, top) = anchor_demands()[zone];
    if demand <= entry {
        return Some(1.0);
    }
    Some(1.0 + 9.0 * (demand / entry).ln() / (top / entry).ln())
}

/// How many times the demand grows from one level to the next in a zone.
pub fn level_step(category: Category) -> Option<f64> {
    let zone = LEVEL_ZONES.iter().position(|&z| z == category)?;
    let (entry, top) = anchor_demands()[zone];
    Some((top / entry).powf(1.0 / 9.0))
}

impl Workout {
    /// The level of the workout in its category, at an intensity scaling
    /// of 100 %. `None` when the category is not one of [`LEVEL_ZONES`],
    /// the workout is empty, or a target is in watts and there is no FTP.
    /// Targets in percent of FTP do not need one. A second without a power
    /// target counts as 0 W, as in the planned load.
    pub fn level(&self, ftp_w: Option<u32>) -> Option<Level> {
        let category = self.category?;
        let floor_pct = zone_floor_pct(category)?;
        let trace = self.share_trace(ftp_w)?;
        if trace.is_empty() {
            return None;
        }
        let ride = ride(&trace);
        let value = level_of_demand(category, ride.demand)?;

        let floor = f64::from(floor_pct) / 100.0;
        let (mut at_floor_s, mut longest_at_floor_s, mut run, mut above_ftp_s) = (0, 0, 0, 0);
        for &p in &trace {
            if p >= floor - 1e-9 {
                at_floor_s += 1;
                run += 1;
                longest_at_floor_s = longest_at_floor_s.max(run);
            } else {
                run = 0;
            }
            if p > 1.0 + 1e-9 {
                above_ftp_s += 1;
            }
        }
        Some(Level {
            value,
            category,
            demand: ride.demand,
            hardest_s: ride.hardest_s,
            at_hardest: ride.at_hardest,
            peak: ride.peak,
            floor_pct,
            at_floor_s,
            longest_at_floor_s,
            above_ftp_s,
        })
    }

    /// Power each second as a share of FTP. `None` when a target is in
    /// watts and there is no FTP.
    fn share_trace(&self, ftp_w: Option<u32>) -> Option<Vec<f64>> {
        let ftp = ftp_w.filter(|&f| f > 0).map(f64::from);
        let mut trace = Vec::with_capacity(self.duration_s() as usize);
        for step in &self.steps {
            let per_unit = match (step.kind, step.target_kind) {
                (StepKind::Steady | StepKind::Ramp, TargetKind::PctFtp) => Some(0.01),
                (StepKind::Steady | StepKind::Ramp, TargetKind::Watts) => Some(1.0 / ftp?),
                _ => None,
            };
            for k in 0..step.duration_s {
                let p = per_unit
                    .and_then(|unit| step.target_at(k).map(|v| v * unit))
                    .unwrap_or(0.0);
                trace.push(p);
            }
        }
        Some(trace)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workout::{Origin, Step, StepRole};

    const PCT: TargetKind = TargetKind::PctFtp;

    /// A workout of `category` from pieces in percent of FTP: steady when
    /// start and end are equal, else a ramp.
    fn workout(category: Category, pieces: &[Piece]) -> Workout {
        let mut w = Workout::new(Origin::UserCreated);
        w.category = Some(category);
        for &(d, a, b) in pieces {
            w.push(if a == b {
                Step::steady(StepRole::Work, d, PCT, a)
            } else {
                Step::ramp(StepRole::Work, d, PCT, a, b)
            });
        }
        w
    }

    /// `n` efforts of `on_min` minutes at `pct` with `rest_min` minutes at
    /// `rest_pct` between them, with the anchors' warm-up and cool-down.
    fn pulls(n: u32, on_min: u32, pct: f64, rest_min: u32, rest_pct: f64) -> Vec<Piece> {
        let mut pieces = vec![(600, 50.0, 75.0)];
        for i in 0..n {
            if i > 0 {
                pieces.push((rest_min * 60, rest_pct, rest_pct));
            }
            pieces.push((on_min * 60, pct, pct));
        }
        pieces.push((300, 60.0, 45.0));
        pieces
    }

    fn level(category: Category, pieces: &[Piece]) -> f64 {
        workout(category, pieces).level(None).unwrap().value
    }

    fn threshold(n: u32, on_min: u32, pct: f64) -> f64 {
        level(Category::Threshold, &pulls(n, on_min, pct, 5, 50.0))
    }

    /// An hour of endurance riding at `pct`: 5-minute ramps up and down
    /// around `minutes - 10` minutes steady.
    fn endurance(minutes: u32, pct: f64) -> f64 {
        level(
            Category::Endurance,
            &[
                (300, 45.0, pct),
                ((minutes - 10) * 60, pct, pct),
                (300, pct, 45.0),
            ],
        )
    }

    #[test]
    fn anchors_are_level_1_and_10() {
        for zone in LEVEL_ZONES {
            let (entry, top) = anchors(zone).unwrap();
            let entry = workout(zone, &entry).level(None).unwrap().value;
            let top = workout(zone, &top).level(None).unwrap().value;
            assert!((entry - 1.0).abs() < 1e-9, "{zone}: {entry}");
            assert!((top - 10.0).abs() < 1e-9, "{zone}: {top}");
        }
    }

    #[test]
    fn threshold_comparisons() {
        let two_by_20 = threshold(2, 20, 95.0);
        let three_by_12 = threshold(3, 12, 95.0);
        let three_by_20 = threshold(3, 20, 95.0);
        let four_by_8 = level(Category::Threshold, &pulls(4, 8, 102.0, 5, 50.0));
        assert!(two_by_20 > three_by_12, "{two_by_20} {three_by_12}");
        assert!(three_by_20 > two_by_20, "{three_by_20} {two_by_20}");
        assert!(
            (four_by_8 - two_by_20).abs() <= 1.0,
            "4 x 8 at 102 %: {four_by_8}, 2 x 20 at 95 %: {two_by_20}"
        );
    }

    #[test]
    fn endurance_comparisons() {
        assert!(endurance(90, 65.0) > endurance(60, 65.0));
        assert!(endurance(60, 73.0) > endurance(60, 65.0));
    }

    #[test]
    fn fewer_longer_intervals_are_not_easier() {
        // Equal work at equal power, equal rests.
        for (zone, pct) in [
            (Category::Tempo, 82.0),
            (Category::SweetSpot, 90.0),
            (Category::Threshold, 97.0),
            (Category::Vo2max, 115.0),
        ] {
            for rest_pct in [40.0, 50.0, 55.0] {
                let level = |n, on| level(zone, &pulls(n, on, pct, 4, rest_pct));
                assert!(level(1, 24) >= level(2, 12), "{zone} {rest_pct}");
                assert!(level(2, 12) >= level(3, 8), "{zone} {rest_pct}");
                assert!(level(3, 8) >= level(4, 6), "{zone} {rest_pct}");
                assert!(level(4, 6) >= level(6, 4), "{zone} {rest_pct}");
            }
        }
    }

    /// Every (zone, power) pair the monotonic tests run through.
    const CASES: [(Category, f64); 6] = [
        (Category::Endurance, 68.0),
        (Category::Tempo, 84.0),
        (Category::SweetSpot, 91.0),
        (Category::Threshold, 96.0),
        (Category::Threshold, 104.0),
        (Category::Vo2max, 118.0),
    ];

    #[test]
    fn more_power_never_lowers_the_level() {
        for (zone, pct) in CASES {
            let mut last = 0.0;
            for extra in 0..8 {
                let pct = pct + f64::from(extra);
                let now = level(zone, &pulls(3, 6, pct, 4, 50.0));
                assert!(now >= last, "{zone} at {pct} %: {now} < {last}");
                last = now;
            }
        }
        // Raising any one second never lowers the demand.
        let base = workout(Category::Threshold, &pulls(3, 6, 98.0, 3, 50.0));
        let demand = |w: &Workout| w.level(None).unwrap().demand;
        let before = demand(&base);
        for index in 0..base.steps.len() {
            let mut w = base.clone();
            let step = &mut w.steps[index];
            step.target_start = step.target_start.map(|v| v + 3.0);
            step.target_end = step.target_end.map(|v| v + 3.0);
            assert!(demand(&w) >= before, "step {index}");
        }
    }

    #[test]
    fn more_or_longer_intervals_never_lower_the_level() {
        for (zone, pct) in CASES {
            for rest_pct in [45.0, 60.0] {
                let mut last = 0.0;
                for n in 1..8 {
                    let now = level(zone, &pulls(n, 5, pct, 3, rest_pct));
                    assert!(now >= last, "{zone} {n} x 5 at {pct} %: {now} < {last}");
                    last = now;
                }
                let mut last = 0.0;
                for on in 1..15 {
                    let now = level(zone, &pulls(3, on, pct, 3, rest_pct));
                    assert!(now >= last, "{zone} 3 x {on} at {pct} %: {now} < {last}");
                    last = now;
                }
            }
        }
    }

    #[test]
    fn longer_or_easier_rests_never_raise_the_level() {
        // A rest is riding at or below the recovery ceiling.
        for (zone, pct) in CASES {
            let mut last = f64::INFINITY;
            for rest_min in 1..12 {
                let now = level(zone, &pulls(4, 6, pct, rest_min, 50.0));
                assert!(now <= last, "{zone} rest {rest_min} min: {now} > {last}");
                last = now;
            }
            let mut last = f64::INFINITY;
            for rest_pct in (30..=55).rev().step_by(5) {
                let now = level(zone, &pulls(4, 6, pct, 4, f64::from(rest_pct)));
                assert!(now <= last, "{zone} rest at {rest_pct} %: {now} > {last}");
                last = now;
            }
        }
    }

    #[test]
    fn parts_explain_the_level() {
        let w = workout(Category::Threshold, &pulls(2, 20, 95.0, 5, 50.0));
        let level = w.level(None).unwrap();
        assert_eq!(level.floor_pct, 90);
        assert_eq!(level.at_floor_s, 2400);
        assert_eq!(level.longest_at_floor_s, 1200);
        assert_eq!(level.above_ftp_s, 0);
        assert_eq!(level.peak.reserve, 0.0);
        // Hardest at the end of the second effort.
        assert_eq!(level.hardest_s, 600 + 1200 + 300 + 1200 - 1);
        assert!((level.at_hardest.total() - level.demand).abs() < 1e-12);
        assert!(level.peak.strain >= level.at_hardest.strain);
        assert!(level.peak.wear >= level.at_hardest.wear);

        let w = workout(Category::Threshold, &pulls(4, 8, 102.0, 5, 50.0));
        let level = w.level(None).unwrap();
        assert_eq!(level.above_ftp_s, 4 * 480);
        assert!(level.peak.reserve > 0.1);
    }

    #[test]
    fn watts_need_an_ftp_and_unmodelled_zones_have_no_level() {
        let mut w = Workout::new(Origin::ImportedErg);
        w.category = Some(Category::Threshold);
        w.push(Step::steady(StepRole::Work, 1200, TargetKind::Watts, 237.5));
        assert_eq!(w.level(None), None);
        let in_watts = w.level(Some(250)).unwrap();
        let in_pct = workout(Category::Threshold, &[(1200, 95.0, 95.0)])
            .level(None)
            .unwrap();
        assert!((in_watts.value - in_pct.value).abs() < 1e-12);

        let mut recovery = workout(Category::Threshold, &[(1200, 50.0, 50.0)]);
        recovery.category = Some(Category::Recovery);
        assert_eq!(recovery.level(None), None);
        recovery.category = None;
        assert_eq!(recovery.level(None), None);
        let mut empty = Workout::new(Origin::UserCreated);
        empty.category = Some(Category::Tempo);
        assert_eq!(empty.level(None), None);
    }

    #[test]
    fn easy_riding_is_level_1_and_free_seconds_count_as_rest() {
        assert_eq!(endurance(30, 50.0), 1.0);
        let mut w = workout(Category::Threshold, &pulls(3, 10, 96.0, 5, 50.0));
        let with_targets = w.level(None).unwrap().value;
        // Rests without a target are easier than rests at 50 %.
        for step in &mut w.steps {
            if step.target_start == Some(50.0) {
                *step = Step::rest(step.duration_s);
            }
        }
        assert!(w.level(None).unwrap().value <= with_targets);
    }
}
