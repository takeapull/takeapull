//! What came of the plan: how many of its sets were held.
//!
//! The answer is counted from the per-step results of a ride whenever it is
//! needed and never stored, so it is the same for a ride of today and for
//! one of last year.
//!
//! - A **hard step** is a step of the work with a target at or above the
//!   floor of the workout's kind, [`zone_floor_pct`]; of a ramp the highest
//!   target counts. An opener in the warm-up is none.
//! - A **set** is hard steps up to a rest of [`REST_S`] or longer at
//!   [`REST_PCT`] or lower: 8 × 30/30 is one set, and a surge belongs to
//!   the set that it is in. Where some of these rests are at least
//!   [`REST_TIMES`] times as long as the others, only the long ones divide,
//!   if what they divide is all alike: 3-2-1 minutes twice are two sets, but
//!   20 minutes and 3 × 5 are four.
//! - A set is **held** when each of its hard steps was: see [`step_held`].
//!
//! Easy rides, workouts of no known kind and those with fewer than two sets
//! have nothing to count, and answer in the minutes that were held, by the
//! same rule: see [`seconds_held`].

use super::{Sample, StepResult};
use crate::metrics::{SETTLE_S, target_band_w};
use crate::workout::{Category, Scaling, Step, StepRole, Workout, zone_floor_pct};

/// The highest target of a rest between two sets, in percent of FTP.
pub const REST_PCT: f64 = 65.0;
/// The shortest rest between two sets, in seconds. Steps that follow each
/// other add up.
pub const REST_S: u32 = 120;
/// So many times as long as a rest within a set is one between two sets,
/// where a workout has both.
pub const REST_TIMES: u32 = 2;

/// What was held of a workout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// Sets held, of the sets of the workout.
    Sets { held: u32, of: u32 },
    /// Seconds in minutes that were held, of those that have a target.
    Seconds { held: u32, of: u32 },
}

/// The hard steps of a workout, by their index, set by set. Empty for a
/// workout whose kind has no sets or is not known.
pub fn sets(workout: &Workout, ftp_w: u32) -> Vec<Vec<usize>> {
    let hard = match workout.category {
        None | Some(Category::Recovery | Category::Endurance) => None,
        Some(kind) => zone_floor_pct(kind).map(f64::from),
    };
    let Some(floor) = hard.filter(|_| ftp_w > 0) else {
        return Vec::new();
    };
    let mut sets: Vec<Vec<usize>> = Vec::new();
    // the rests between them, and the seconds of rest since the last hard step
    let (mut rests, mut rest_s) = (Vec::new(), 0);
    for (index, step) in workout.steps.iter().enumerate() {
        let highest = highest_pct(step, ftp_w).unwrap_or(0.0);
        if highest >= floor - 1e-6 && step.role == StepRole::Work {
            match sets.last_mut() {
                Some(set) if rest_s < REST_S => set.push(index),
                Some(_) => {
                    rests.push(rest_s);
                    sets.push(vec![index]);
                }
                None => sets.push(vec![index]),
            }
            rest_s = 0;
        } else if highest <= REST_PCT + 1e-6 {
            rest_s = rest_s.saturating_add(step.duration_s);
        } else if rest_s < REST_S {
            rest_s = 0;
        }
    }
    joined(workout, &sets, &rests).unwrap_or(sets)
}

/// The sets when only the long ones of the rests between them divide.
/// `None` when the rests are of about one length, or when what the long ones
/// divide is not alike: as many efforts, and each as long as its fellows.
fn joined(workout: &Workout, sets: &[Vec<usize>], rests: &[u32]) -> Option<Vec<Vec<usize>>> {
    let mut lengths = rests.to_vec();
    lengths.sort_unstable();
    let longer = lengths
        .windows(2)
        .filter(|own| own[1] >= REST_TIMES.saturating_mul(own[0]))
        .map(|own| own[1]);
    longer.into_iter().find_map(|long| {
        let mut groups = vec![vec![&sets[0]]];
        for (set, rest_s) in sets[1..].iter().zip(rests) {
            match groups.last_mut() {
                Some(group) if *rest_s < long => group.push(set),
                _ => groups.push(vec![set]),
            }
        }
        let seconds = |set: &&Vec<usize>| -> Vec<u32> {
            let steps = set.iter().map(|index| workout.steps[*index].duration_s);
            steps.collect()
        };
        let lengths = |group: &Vec<&Vec<usize>>| -> Vec<_> { group.iter().map(seconds).collect() };
        let alike = groups
            .windows(2)
            .all(|own| lengths(&own[0]) == lengths(&own[1]));
        let sets = groups.iter().map(|group| group.iter().copied().flatten());
        alike.then(|| sets.map(|own| own.copied().collect()).collect())
    })
}

/// The highest target of a step, in percent of FTP. `None` without one.
fn highest_pct(step: &Step, ftp_w: u32) -> Option<f64> {
    let scaling = Scaling::new(ftp_w);
    let [start, end] = [0, step.duration_s].map(|at| step.target_w_at(at, scaling));
    Some(100.0 * start?.max(end?) / f64::from(ftp_w))
}

/// Whether a step was ridden to its end with a mean power that is not lower
/// than the mean target by more than [`target_band_w`]. More power than
/// was asked for is no failure. The target is the one that was sent, so a
/// workout made easier on the way is judged as it was ridden. Both means
/// begin once the trainer has had the time to reach the target:
/// [`StepResult::settled_power_w`].
pub fn step_held(step: &Step, result: &StepResult) -> bool {
    margin_w(result).is_some_and(|margin| margin >= 0.0) && result.riding_s >= step.duration_s
}

/// By how many watts the mean power of a step was above the lowest one that
/// still holds it; below 0 it is not held. `None` without a target or
/// without power.
pub fn margin_w(result: &StepResult) -> Option<f64> {
    let target = result.settled_target_w.average()?;
    let power = result.settled_power_w.average()?;
    Some(margin(power, target))
}

fn margin(power_w: f64, target_w: f64) -> f64 {
    power_w - (target_w - target_band_w(target_w))
}

/// The seconds in all minutes of riding that were held: the mean power of a
/// minute is not lower than its mean target by more than [`target_band_w`],
/// and more is no failure. The first [`SETTLE_S`] seconds of a step and
/// after a pause are not judged, or the first half of a part shorter than
/// twice that. Seconds without a target or without power count for nothing.
pub fn seconds_held(rows: &[Sample]) -> u32 {
    // seconds that follow each other in one step, without a pause
    let mut parts: Vec<Vec<Option<[f64; 2]>>> = Vec::new();
    let (mut step, mut paused) = (None, true);
    for row in rows {
        let another = row.step_index.is_some() && row.step_index != step;
        if !row.paused {
            if paused || another {
                parts.push(Vec::new());
            }
            let known = row.power_w.zip(row.target_power_w);
            let known = known.map(|(power, target)| [f64::from(power), f64::from(target)]);
            if let Some(part) = parts.last_mut() {
                part.push(known);
            }
        }
        step = row.step_index.or(step);
        paused = row.paused;
    }
    let seconds: Vec<_> = parts
        .iter()
        .flat_map(|part| {
            let settles = (SETTLE_S as usize).min(part.len() / 2);
            let own = part.iter().enumerate();
            own.map(move |(second, own)| (second >= settles, *own))
        })
        .collect();
    let held = seconds.chunks(60).filter(|minute| {
        let judged = minute.iter().filter(|own| own.0).filter_map(|own| own.1);
        let count = judged.clone().count() as f64;
        let [power, target] = [0, 1].map(|i| judged.clone().map(|own| own[i]).sum::<f64>());
        count > 0.0 && margin(power / count, target / count) >= 0.0
    });
    let known = held.map(|minute| minute.iter().filter(|own| own.1.is_some()).count());
    known.sum::<usize>() as u32
}

/// What was held of `workout`, from the results of the steps that were
/// ridden and from all rows of the ride. `None` when nothing in it has a
/// target.
pub fn held(
    workout: &Workout,
    ftp_w: u32,
    results: &[StepResult],
    rows: &[Sample],
) -> Option<Held> {
    let sets = sets(workout, ftp_w);
    if sets.len() > 1 {
        let step = |index: &usize| {
            let mut own = results
                .iter()
                .filter(|own| own.step_index.map(|own| own as usize) == Some(*index));
            own.any(|own| step_held(&workout.steps[*index], own))
        };
        let held = sets.iter().filter(|set| set.iter().all(step)).count();
        return Some(Held::Sets {
            held: held as u32,
            of: sets.len() as u32,
        });
    }
    let asked = workout
        .steps
        .iter()
        .filter(|step| step.target_kind.is_power() && step.target_start.is_some());
    let of = asked.map(|step| step.duration_s).sum();
    (of > 0).then(|| Held::Seconds {
        held: seconds_held(rows).min(of),
        of,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{Sample, step_results};
    use crate::workout::{Origin, TargetKind};

    const FTP: u32 = 250;

    fn steady(seconds: u32, pct: f64) -> Step {
        Step::steady(StepRole::Work, seconds, TargetKind::PctFtp, pct)
    }

    /// A threshold workout: two sets of a step with a surge at its end.
    fn workout() -> Workout {
        let mut workout = Workout::new(Origin::UserCreated);
        workout.category = Some(Category::Threshold);
        let ramp = Step::ramp(StepRole::Warmup, 100, TargetKind::PctFtp, 50.0, 80.0);
        workout.push(ramp);
        let set = [steady(60, 95.0), steady(20, 105.0), steady(120, 55.0)];
        workout.push_repeat(2, &set);
        workout
    }

    /// The rows of a ride in which a step is given so many watts more than
    /// its target, and is left after so many seconds.
    fn ride(workout: &Workout, ridden: impl Fn(usize) -> (i32, u32)) -> Vec<Sample> {
        let mut rows = Vec::new();
        for (index, step) in workout.steps.iter().enumerate() {
            let (more, seconds) = ridden(index);
            for at in 0..step.duration_s.min(seconds) {
                let target = step.target_w_at(at, Scaling::new(FTP));
                let target = target.map(|w| w.round() as u16);
                rows.push(Sample {
                    t_s: rows.len() as u32,
                    step_index: Some(index as u32),
                    target_power_w: target,
                    power_w: Some(i32::from(target.unwrap_or(100)) + more),
                    hr_bpm: None,
                    cadence_rpm: Some(90.0),
                    speed_kph: None,
                    paused: false,
                    erg_on: true,
                    power_readings: None,
                });
            }
        }
        rows
    }

    fn held_of(workout: &Workout, rows: &[Sample]) -> Option<Held> {
        held(workout, FTP, &step_results(rows), rows)
    }

    #[test]
    fn a_set_goes_on_until_a_real_rest() {
        let mut own = workout();
        assert_eq!(sets(&own, FTP), [[1, 2], [4, 5]]);
        // half a minute easy belongs to the set, and so does a long float
        let mut parts = Workout::new(Origin::UserCreated);
        parts.category = Some(Category::Vo2max);
        parts.push_repeat(3, &[steady(30, 120.0), steady(30, 50.0)]);
        parts.push(steady(600, 80.0));
        parts.push(steady(30, 120.0));
        // two rests that follow each other are one
        parts.push(steady(60, 65.0)).push(Step::rest(60));
        parts.push(steady(30, 105.0));
        assert_eq!(sets(&parts, FTP), [vec![0, 2, 4, 7], vec![10]]);
        // watts are a share of the threshold power too, of a ramp the highest counts
        let ramp = Step::ramp(StepRole::Work, 60, TargetKind::Watts, 200.0, 225.0);
        own.push(ramp);
        assert_eq!(sets(&own, FTP).len(), 3);
        assert_eq!(sets(&own, 300).len(), 2);
        for easy in [None, Some(Category::Recovery), Some(Category::Endurance)] {
            own.category = easy;
            assert!(sets(&own, FTP).is_empty());
        }
    }

    #[test]
    fn where_rests_are_of_two_lengths_the_long_ones_divide() {
        let of = |parts: &[(u32, u32)]| {
            let mut own = Workout::new(Origin::UserCreated);
            own.category = Some(Category::Vo2max);
            for (minutes, rest_s) in parts {
                own.push(steady(60 * minutes, 110.0));
                own.push(steady(*rest_s, 50.0));
            }
            sets(&own, FTP)
        };
        // 3-2-1 minutes twice
        let ladders = |long| [(3, 120), (2, 120), (1, long), (3, 120), (2, 120), (1, 300)];
        assert_eq!(of(&ladders(240)), [[0, 2, 4], [6, 8, 10]]);
        // the longer rest is not long enough
        assert_eq!(of(&ladders(239)).len(), 6);
        // 20 minutes and 3 × 5, and one effort more in the second half: that is not twice the same
        assert_eq!(of(&[(20, 300), (5, 120), (5, 120), (5, 0)]).len(), 4);
        assert_eq!(
            of(&[(3, 120), (3, 240), (3, 120), (3, 120), (3, 0)]).len(),
            5
        );
        // the last rest is before the cool-down and divides nothing
        assert_eq!(of(&[(4, 120), (4, 120), (4, 600)]).len(), 3);
        // the longest divides if the longer one leaves what is not alike
        let own = [(3, 120), (3, 240), (3, 600), (3, 120), (3, 240), (3, 0)];
        assert_eq!(of(&own), [[0, 2, 4], [6, 8, 10]]);
        assert!(of(&[]).is_empty());
    }

    #[test]
    fn an_opener_in_the_warm_up_is_in_no_set() {
        let mut own = Workout::new(Origin::UserCreated);
        own.category = Some(Category::Threshold);
        let opener = Step::steady(StepRole::Warmup, 20, TargetKind::PctFtp, 105.0);
        own.push(opener).push(Step::rest(60));
        own.steps.extend(workout().steps.split_off(1));
        assert_eq!(sets(&own, FTP), [[2, 3], [5, 6]]);
        let held = held_of(&own, &ride(&own, |i| (if i == 0 { -99 } else { 0 }, 999)));
        assert_eq!(held, Some(Held::Sets { held: 2, of: 2 }));
    }

    #[test]
    fn a_set_is_held_when_all_of_its_hard_steps_are() {
        let own = workout();
        let held = |ridden: &dyn Fn(usize) -> (i32, u32)| held_of(&own, &ride(&own, ridden));
        let of_two = |held| Some(Held::Sets { held, of: 2 });
        assert_eq!(held(&|_| (0, 999)), of_two(2));
        // 95 % of 250 W are 238, and 5 % of that are 11.9
        assert_eq!(held(&|_| (-11, 999)), of_two(2));
        assert_eq!(held(&|i| (if i == 4 { -12 } else { 0 }, 999)), of_two(1));
        // more is no failure, and a rest does not count
        assert_eq!(held(&|_| (60, 999)), of_two(2));
        assert_eq!(held(&|i| (if i == 3 { -90 } else { 0 }, 999)), of_two(2));
        // the surge was left a second early, or skipped, or never reached
        assert_eq!(held(&|i| (0, if i == 2 { 19 } else { 999 })), of_two(1));
        assert_eq!(held(&|i| (0, if i == 2 { 0 } else { 999 })), of_two(1));
        assert_eq!(held(&|i| (0, if i > 2 { 0 } else { 999 })), of_two(1));
        assert_eq!(held(&|_| (0, 0)), of_two(0));
    }

    #[test]
    fn a_target_under_a_hundred_watts_has_five_watts_of_room() {
        let mut own = workout();
        own.steps[1] = steady(60, 95.0);
        let results = step_results(&ride(&own, |_| (0, 999)));
        assert!((margin_w(&results[1]).unwrap() - 11.9).abs() < 1e-9);
        let mut low = results[1].clone();
        low.settled_target_w = crate::metrics::RunningStat::new();
        assert_eq!(margin_w(&low), None);
        assert!(!step_held(&own.steps[1], &low));
        low.settled_target_w.push(Some(80.0));
        low.settled_power_w = low.settled_target_w;
        assert_eq!(margin_w(&low), Some(5.0));
    }

    /// The trainer has five seconds to reach a target, and of a ramp only
    /// that part is asked for which is judged.
    #[test]
    fn the_first_seconds_of_a_step_do_not_count() {
        let late = |step: Step, seconds: u32| {
            let target = |at| step.target_w_at(at, Scaling::new(FTP)).unwrap().round() as u16;
            let rows = (0..step.duration_s).map(|t_s| Sample {
                t_s,
                step_index: Some(0),
                target_power_w: Some(target(t_s)),
                power_w: Some(if t_s < seconds {
                    0
                } else {
                    i32::from(target(t_s))
                }),
                ..Sample::default()
            });
            let rows: Vec<Sample> = rows.collect();
            margin_w(&step_results(&rows)[0]).unwrap()
        };
        let ramp = |from, to| Step::ramp(StepRole::Work, 20, TargetKind::PctFtp, from, to);
        for step in [steady(20, 150.0), ramp(80.0, 160.0), ramp(160.0, 80.0)] {
            // exactly on target: all of the room is left, 5 % of what was asked
            let (on_time, five_late) = (late(step.clone(), 0), late(step.clone(), 5));
            assert_eq!(on_time, five_late);
            assert!((13.0..=19.0).contains(&on_time), "{on_time}");
            assert!(late(step, 6) < 0.0);
        }
        // half of a step of eight seconds
        assert!(late(steady(8, 150.0), 4) > 0.0);
        assert!(late(steady(8, 150.0), 5) < 0.0);
    }

    #[test]
    fn the_seconds_after_a_pause_do_not_cost_a_set() {
        let own = workout();
        let mut rows = ride(&own, |_| (0, u32::MAX));
        // Half a minute into the first hard step the rider stops, and the
        // trainer takes five seconds to be back.
        let at = 130;
        for row in &mut rows[at..at + 5] {
            row.power_w = Some(0);
        }
        let paused = Sample {
            paused: true,
            ..rows[at].clone()
        };
        let all = |held| Some(Held::Sets { held, of: 2 });
        assert_eq!(held_of(&own, &rows), all(1));
        rows.splice(at..at, [paused.clone(), paused]);
        assert_eq!(held_of(&own, &rows), all(2));
        // Longer than that, it is the rider.
        for row in &mut rows[at + 7..at + 12] {
            row.power_w = Some(0);
        }
        assert_eq!(held_of(&own, &rows), all(1));
    }

    #[test]
    fn a_ride_without_sets_answers_in_minutes_that_were_held() {
        let mut own = workout();
        own.category = Some(Category::Endurance);
        own.push(Step::free(StepRole::Work, 300));
        let of = 100 + 2 * 200;
        let ridden = |own: &Workout, more: &dyn Fn(usize) -> (i32, u32)| match held_of(
            own,
            &ride(own, more),
        ) {
            Some(Held::Seconds { held, of }) => (held, of),
            other => panic!("{other:?}"),
        };
        assert_eq!(ridden(&own, &|_| (0, 999)), (of, of));
        // more is no failure, and neither is a little less
        assert_eq!(ridden(&own, &|_| (90, 999)), (of, of));
        assert_eq!(ridden(&own, &|_| (-5, 999)), (of, of));
        assert_eq!(ridden(&own, &|_| (-40, 999)), (0, of));
        // far too little in the last step, and three minutes have to do with it
        let less = ridden(&own, &|i| (if i == 6 { -40 } else { 0 }, 999));
        assert_eq!(less, (360, of));
        // ended early, and what was not ridden was not held
        assert_eq!(
            ridden(&own, &|i| (0, if i > 1 { 0 } else { 999 })),
            (160, of)
        );
        // one set alone is not counted either
        own.category = Some(Category::Threshold);
        own.steps.truncate(4);
        assert_eq!(ridden(&own, &|_| (0, 999)), (300, 300));
        let mut free = Workout::new(Origin::UserCreated);
        free.push(Step::free(StepRole::Work, 300));
        assert_eq!(held_of(&free, &ride(&free, |_| (0, 999))), None);
    }

    /// Whatever the trainer needs to come up to a target is not the rider's.
    #[test]
    fn a_minute_does_not_count_the_way_up_to_its_target() {
        let mut own = Workout::new(Origin::UserCreated);
        own.push(steady(60, 100.0)).push(steady(60, 50.0));
        let mut rows = ride(&own, |_| (0, 999));
        assert_eq!(seconds_held(&rows), 120);
        for row in &mut rows[..5] {
            row.power_w = Some(0);
        }
        assert_eq!(seconds_held(&rows), 120);
        // and after a pause it is the same
        let pause = Sample {
            paused: true,
            power_w: Some(0),
            ..rows[30].clone()
        };
        rows.splice(30..30, vec![pause; 20]);
        for row in &mut rows[50..55] {
            row.power_w = Some(0);
        }
        assert_eq!(seconds_held(&rows), 120);
        rows[56].power_w = Some(0);
        rows[57].power_w = Some(0);
        rows[58].power_w = Some(0);
        assert_eq!(seconds_held(&rows), 60);
        // a second without power is not held
        rows[80].power_w = None;
        assert_eq!(seconds_held(&rows), 59);
        assert_eq!(seconds_held(&[]), 0);
    }
}
