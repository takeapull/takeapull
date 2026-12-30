//! What has been ridden, as levels on the screen: from the power of every second and nothing else.
//!
//! The steps have the places that they have in the plan, and the columns of a step begin with it. A column is as far from
//! the plan as its seconds were on average, so a target that is held is a line along the edge of its block, and a ramp that
//! is held is a slope. The first seconds of a step do not count, because then it is the trainer that says what is ridden.
//!
//! The readings of a sensor are drawn in the same way, as what is ridden without a target.
#[cfg(test)]
mod tests;

use super::{Axis, plan::Place};
use crate::{
    feed::{Plan, pauses::Pause},
    path::Path,
    steps::{self, Level},
};
use std::ops::Range;
use takeapull_core::metrics::SETTLE_S;

/// Watts from one second to the next that are a step of the plan and not a ramp.
const STEP_W: f32 = 5.;
/// A step lower than this is not drawn, in weights of the line.
const TRIFLE: f32 = 0.3;
/// Pixels that nobody sees.
const NEAR: f32 = 1e-3;
/// The seconds after a step or a pause that say nothing about the rider.
const SETTLES: usize = SETTLE_S as usize;

/// What has been ridden, by the second of the workout.
#[derive(Clone, Copy, Debug)]
pub struct Ridden<'a> {
    /// Of every second that is over, as a share of the threshold power. None where a step was skipped: there is no line.
    pub power: &'a [Option<f32>],
    pub pauses: &'a [Pause],
    /// The power on the screen, at which the line ends. None when the ride is over.
    pub shown: Option<f32>,
}

/// The target of every second.
#[derive(Clone, Debug, Default)]
pub struct Targets {
    /// As shares of the threshold power; None where the rider is free.
    shares: Vec<Option<f32>>,
    /// How much the target of a second grows from its middle to its end.
    grows: Vec<f32>,
    /// Whether the plan steps up or down to a second from the one before.
    steps: Vec<bool>,
    /// Whether a second is one of the first after such a step, or after the beginning. A step hardly longer than those has
    /// its first half of them.
    settles: Vec<bool>,
}

impl Targets {
    pub fn new(plan: &Plan, ftp_w: f32) -> Self {
        let shares: Vec<_> = plan
            .steps
            .iter()
            .flat_map(|step| {
                (0..step.duration_s).map(|second| {
                    let [a, b] = step.power?;
                    Some(a + (b - a) * (second as f32 + 0.5) / step.duration_s as f32)
                })
            })
            .collect();
        let grows = plan.steps.iter().flat_map(|step| {
            let [a, b] = step.power.unwrap_or_default();
            let half = (b - a) / 2. / step.duration_s.max(1) as f32;
            std::iter::repeat_n(half, step.duration_s as usize)
        });
        let steps = shares.windows(2).map(|own| match (own[0], own[1]) {
            (Some(a), Some(b)) => (b - a).abs() * ftp_w > STEP_W,
            (a, b) => a.is_some() != b.is_some(),
        });
        let steps: Vec<_> = std::iter::once(false).chain(steps).collect();
        let mut settles = vec![false; shares.len()];
        let begins = (0..shares.len()).filter(|&i| i == 0 || steps[i]);
        let begins: Vec<_> = begins.chain([shares.len()]).collect();
        for own in begins.windows(2) {
            let count = SETTLES.min((own[1] - own[0]) / 2);
            settles[own[0]..own[0] + count].fill(true);
        }
        Self {
            grows: grows.collect(),
            settles,
            steps,
            shares,
        }
    }

    /// The target of a second. None without one.
    pub fn at(&self, second: usize) -> Option<f32> {
        *self.shares.get(second)?
    }

    /// The target at the beginning and at the end of these seconds, if they are part of a ramp: it changes, and not by a step.
    fn ramp(&self, seconds: &Range<usize>) -> Option<[f32; 2]> {
        let [first, last] = [seconds.start, seconds.end.checked_sub(1)?];
        if self.steps.get(first + 1..=last)?.contains(&true) {
            return None;
        }
        let begins = (*self.shares.get(first)?)? - self.grows[first];
        let ends = (*self.shares.get(last)?)? + self.grows[last];
        ((ends - begins).abs() > 1e-5).then_some([begins, ends])
    }
}

/// What a level shows: a power, and the mean of the target in the seconds in which it was ridden.
type Shows = (f32, Option<f32>);

/// Some seconds of the ride without a gap.
struct Part<'a> {
    axis: &'a Axis,
    targets: &'a Targets,
    /// Of every second of the ride.
    power: &'a [f32],
    pauses: &'a [Pause],
    seconds: Range<usize>,
    /// The power on the screen, if this part is under way.
    shown: Option<f32>,
}

/// A column: its place, and the seconds that it shows.
type Column = (Range<f32>, Range<usize>);

impl Part<'_> {
    /// Whether a second says something about the rider: not right after a step or a pause, and not while the pedals stand
    /// still already before one.
    fn counts(&self, second: usize) -> bool {
        !self.rests(second) && self.targets.settles.get(second) != Some(&true)
    }

    /// Whether a pause is the reason that it says nothing.
    fn rests(&self, second: usize) -> bool {
        self.pauses.iter().any(|own| {
            let [from, to] = [own.from, own.to].map(|second| second as usize);
            (from..to + SETTLES).contains(&second)
        })
    }

    /// What a column shows: the mean of the seconds in it that count, or of all where none does. If that is so because of a
    /// pause it lies on the plan, as "now" does after one.
    fn mean(&self, column: &Range<usize>) -> Shows {
        let own = column.clone().filter(|&second| self.counts(second));
        let mut own: Vec<_> = own.collect();
        if own.is_empty() {
            own = column.clone().collect();
            let aims = own.iter().map(|&second| self.targets.at(second));
            let aim = aims.sum::<Option<f32>>().map(|sum| sum / own.len() as f32);
            if let Some(aim) = aim.filter(|_| own.iter().any(|&second| self.rests(second))) {
                return (aim, Some(aim));
            }
        }
        let mean = |sum: f32| sum / own.len() as f32;
        let aims = own.iter().map(|&second| self.targets.at(second));
        (
            mean(own.iter().map(|&second| self.power[second]).sum()),
            aims.sum::<Option<f32>>().map(mean),
        )
    }

    /// The level over these seconds at a power. In a ramp it leans with the plan, and is as far from it all the way as the
    /// power was in its seconds.
    fn level(&self, place: Range<f32>, seconds: &Range<usize>, (share, aim): Shows) -> Level {
        let ramp = self.targets.ramp(seconds).zip(aim);
        let shares = ramp.map_or([share; 2], |(ramp, aim)| ramp.map(|own| own + share - aim));
        self.axis.level(place.start, place.end, shares)
    }

    /// The level that is under way. It ends at the power on the screen.
    fn under_way(&self, place: Range<f32>, seconds: &Range<usize>, shown: f32) -> Level {
        let ramp = self.targets.ramp(seconds);
        let shares = ramp.map_or([shown; 2], |[a, b]| [shown + a - b, shown]);
        self.axis.level(place.start, place.end, shares)
    }

    /// Every step in its place, in columns.
    fn levels(&self, steps: &[Place]) -> Vec<Level> {
        let (axis, seconds) = (self.axis, &self.seconds);
        let [mut x, now] = [seconds.start, seconds.end].map(|second| axis.x(second as f32));
        let mut second = seconds.start;
        let mut levels = Vec::new();
        for step in steps {
            let place = step.level.from.max(x)..step.level.to.min(now);
            if place.end - place.start < NEAR {
                continue;
            }
            let [from, to] = step.seconds.map(|second| second as usize);
            let own = from.clamp(second, seconds.end)..to.clamp(second, seconds.end);
            // its place is not quite over its seconds, so either may begin and end before the other
            let under_way = to > seconds.end && (step.level.to >= now || own.is_empty());
            let under_way = self.shown.filter(|_| under_way);
            if own.is_empty() && under_way.is_none() {
                continue;
            }
            // without a second before it, after a step that was skipped, it begins where the line does
            let begins = if own.start > second { place.start } else { x };
            (x, second) = (place.end, own.end);
            self.columns(&mut levels, step, (begins..place.end, own), under_way);
        }
        if let Some(last) = levels.last_mut() {
            *last = last.between(last.from, now);
        }
        // whatever was ridden last, the line ends where the rider is now: up or down on the spot, if need be
        let ends = self.shown.map(|shown| axis.y(shown));
        if let Some(at) = ends.filter(|ends| {
            levels
                .last()
                .is_some_and(|last| (last.ends()[1] - *ends).abs() > NEAR)
        }) {
            levels.push(axis.upright(seconds.end as f32, at));
        }
        levels
    }

    /// The columns of a step. `under_way`: the number on the screen, at which the last one ends as long as it is not full.
    fn columns(
        &self,
        levels: &mut Vec<Level>,
        step: &Place,
        ridden: Column,
        under_way: Option<f32>,
    ) {
        let (begins, every) = (step.seconds[0] as usize, self.axis.column as usize);
        let is_open =
            step.moved || ridden.1.is_empty() || !(ridden.1.end - begins).is_multiple_of(every);
        // one that is not where its seconds are is as wide as a column is at least
        let mut own = match step.moved {
            true => vec![ridden],
            false => self.divided(begins, ridden),
        };
        let under_way = under_way.filter(|_| is_open);
        let under_way = under_way.and_then(|shown| Some((own.pop()?, shown)));
        // one that is too narrow to be seen is part of the one beside it, and never of another step
        let mut i = 0;
        while own.len() > 1 && i < own.len() {
            let (place, seconds) = &own[i];
            if place.end - place.start >= self.axis.least - NEAR && !seconds.is_empty() {
                i += 1;
                continue;
            }
            let after = i.max(1);
            let (place, seconds) = own.remove(after);
            let before = &mut own[after - 1];
            (before.0.end, before.1.end) = (place.end, seconds.end);
            i = after - 1;
        }
        let ridden = own.into_iter().filter(|own| !own.1.is_empty());
        levels.extend(
            ridden.map(|(place, seconds)| self.level(place, &seconds, self.mean(&seconds))),
        );
        let under_way = under_way.map(|((place, own), shown)| self.under_way(place, &own, shown));
        levels.extend(under_way);
    }

    /// The part of a step that has been ridden, in columns that are counted from where it `begins`. No second is left out.
    fn divided(&self, begins: usize, (place, seconds): Column) -> Vec<Column> {
        let every = self.axis.column as usize;
        let mut columns: Vec<Column> = Vec::new();
        let (mut from, mut first) = (place.start, seconds.start);
        for k in seconds.start.saturating_sub(begins) / every + 1.. {
            let ends = begins + k * every;
            let to = self.axis.x(ends as f32);
            if to >= place.end - NEAR {
                break;
            }
            if to > from + NEAR {
                let last = ends.clamp(first, seconds.end);
                columns.push((from..to, first..last));
                (from, first) = (to, last);
            }
        }
        columns.push((from..place.end, first..seconds.end));
        columns
    }
}

/// The levels of what has been ridden up to now. `steps`: where the plan has them.
pub fn ridden(axis: &Axis, targets: &Targets, steps: &[Place], ride: Ridden<'_>) -> Vec<Level> {
    // before the first second is over there is only a height
    if let Some(shown) = ride.shown.filter(|_| ride.power.is_empty()) {
        return vec![axis.upright(0., axis.y(shown))];
    }
    let power: Vec<_> = ride.power.iter().map(|own| own.unwrap_or(0.)).collect();
    let mut ends = 0;
    let parts = ride.power.chunk_by(|a, b| a.is_some() == b.is_some());
    let parts = parts.filter_map(|part| {
        let begins = ends;
        ends += part.len();
        part[0].is_some().then_some(begins..ends)
    });
    let levels = parts.flat_map(|seconds| {
        let part = Part {
            axis,
            targets,
            power: &power,
            pauses: ride.pauses,
            shown: ride.shown.filter(|_| seconds.end == power.len()),
            seconds,
        };
        part.levels(steps)
    });
    levels.collect()
}

/// The levels of what a sensor has said in every second. A second in which it said nothing counts for nothing, and where a
/// whole column has none there is no line. `shown`: its number on the screen, if it is there.
pub fn read(axis: &Axis, values: &[Option<f32>], shown: Option<f32>) -> Vec<Level> {
    let filled = values.chunks(axis.column as usize).flat_map(|column| {
        let known = || column.iter().flatten();
        let mean = known().sum::<f32>() / known().count().max(1) as f32;
        let mean = known().next().map(|_| mean);
        column.iter().map(move |own| own.or(mean))
    });
    let all = Place {
        seconds: [0, u32::MAX],
        level: Level::flat(axis.x(0.), f32::MAX, axis.ground),
        moved: false,
        is_free: true,
    };
    let ride = Ridden {
        power: &filled.collect::<Vec<_>>(),
        pauses: &[],
        shown,
    };
    let mut levels = ridden(axis, &Targets::default(), &[all], ride);
    // it says something again: the line begins here
    if let (Some(shown), Some(None)) = (shown, values.last()) {
        levels.push(axis.upright(values.len() as f32, axis.y(shown)));
    }
    levels
}

/// The line of these levels. `stands`: whether it stands on the ground where the workout begins, and where it ends. Steps too
/// low to be seen are none. A last level without a width is only a height to which it goes up or down at its end.
pub fn ridden_line(levels: &[Level], axis: &Axis, stands: [bool; 2]) -> Path {
    let trifle = TRIFLE * axis.pen.weight;
    let parts = levels.chunk_by(|a, b| (a.to - b.from).abs() < 1e-2);
    let pieces = parts.flat_map(|part| {
        let (part, upright) = match part {
            [part @ .., own] if own.width() < NEAR => (part, Some(own.at)),
            _ => (part, None),
        };
        let Some((first, last)) = part.first().zip(part.last()) else {
            return Vec::new();
        };
        let begins = stands[0] && (first.from - axis.x(0.)).abs() < 1e-2;
        let ends = stands[1] && (last.to - axis.right).abs() < 1e-2;
        let upright = upright.filter(|at| (at - last.ends()[1]).abs() >= trifle);
        let ground = [
            begins.then_some(axis.ground),
            ends.then_some(axis.ground).or(upright),
        ];
        let line = steps::line(&steps::join(part, trifle), axis.pen, ground);
        line.pieces().to_vec()
    });
    Path::new(pieces.collect())
}
