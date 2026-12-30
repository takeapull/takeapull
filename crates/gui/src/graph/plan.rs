//! What is planned, as levels on the screen: those of a line, or, on the ride, the tops of blocks.
#[cfg(test)]
mod tests;

use super::Axis;
use crate::{
    feed::Plan,
    path::Path,
    steps::{self, Level},
};
use std::ops::Range;

/// Pixels that nobody sees.
const TRIFLE: f32 = 1e-3;

/// No step of the workout is lost, however short.
#[derive(Clone, Debug, Default)]
pub struct Planned {
    /// The levels from one step without a target to the next: there the rider is free and nothing is planned.
    pub parts: Vec<Vec<Level>>,
    /// Every level with its seconds, and in their places the steps without a target, on the ground.
    pub runs: Vec<Place>,
}

/// Where a step is drawn, and its seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub seconds: [u32; 2],
    pub level: Level,
    /// It is not where its seconds are: it was too narrow there.
    pub moved: bool,
    /// It has no target.
    pub is_free: bool,
}

/// What the levels of the plan are.
#[derive(Clone, Copy, Debug, PartialEq)]
enum As {
    /// Those of a line. Two nearer to each other than the line is thick are one.
    Line,
    /// The tops of blocks. What is wide enough is a block of its own, also beside one of the same height.
    Blocks,
}

/// Some seconds from one share of the threshold power to another, or at one.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Run {
    seconds: [u32; 2],
    shares: [f32; 2],
}

impl Run {
    fn is_level(&self) -> bool {
        self.shares[0] == self.shares[1]
    }

    /// A level and the next one become one at their mean.
    fn take(&mut self, next: &Self) {
        let [a, b] = [&*self, next].map(|own| (own.seconds[1] - own.seconds[0]) as f32);
        self.shares = [(self.shares[0] * a + next.shares[0] * b) / (a + b); 2];
        self.seconds[1] = next.seconds[1];
    }
}

/// The levels of the line of a workout.
pub fn planned(plan: &Plan, axis: &Axis) -> Planned {
    placed(plan, axis, As::Line)
}

/// The tops of its blocks. `least`: how wide the place of a block is at least.
pub(super) fn tops(plan: &Plan, axis: &Axis, least: f32) -> Planned {
    placed(plan, &Axis { least, ..*axis }, As::Blocks)
}

fn placed(plan: &Plan, axis: &Axis, own: As) -> Planned {
    let mut all = Planned::default();
    let mut begins = 0;
    let mut runs = Vec::new();
    let close = |all: &mut Planned, runs: &mut Vec<Run>| {
        if runs.is_empty() {
            return;
        }
        let near = axis.pen.weight / axis.threshold;
        let joined = match own {
            As::Line => joined(runs, near),
            As::Blocks => counted(runs, near, (axis.least - TRIFLE) / axis.second),
        };
        let places = joined.into_iter().map(|run| Place {
            seconds: run.seconds,
            level: over(axis, run.seconds, run.shares),
            moved: false,
            is_free: false,
        });
        let places = widened(places.collect(), axis, own);
        all.parts.push(places.iter().map(|own| own.level).collect());
        all.runs.extend(places);
        runs.clear();
    };
    for step in &plan.steps {
        let ends = begins + step.duration_s;
        match step.power {
            Some(shares) => runs.push(Run {
                seconds: [begins, ends],
                shares,
            }),
            None => {
                close(&mut all, &mut runs);
                let seconds = [begins, ends];
                all.runs.push(Place {
                    seconds,
                    level: over(axis, seconds, [0.; 2]),
                    moved: false,
                    is_free: true,
                });
            }
        }
        begins = ends;
    }
    close(&mut all, &mut runs);
    all
}

/// Some seconds where they are on the screen, from one share of the threshold power to another.
fn over(axis: &Axis, seconds: [u32; 2], shares: [f32; 2]) -> Level {
    let [from, to] = seconds.map(|second| axis.x(second as f32));
    axis.level(from, to, shares)
}

/// Every step for itself, also beside one of the same height. But where many of less than `short` seconds draw a curve, those
/// nearer to each other than `near` are one at their mean.
fn counted(runs: &[Run], near: f32, short: f32) -> Vec<Run> {
    let mut counted: Vec<Run> = Vec::new();
    // whether the last one is made of short ones only
    let mut is_curve = false;
    for run in runs {
        let is_short = ((run.seconds[1] - run.seconds[0]) as f32) < short;
        let last = counted.last_mut();
        let last = last.filter(|own| own.is_level() && run.is_level());
        let far = last
            .as_ref()
            .map(|own| (own.shares[0] - run.shares[0]).abs());
        match last.filter(|_| is_curve && is_short && far < Some(near)) {
            Some(own) => own.take(run),
            None => {
                counted.push(*run);
                is_curve = is_short;
            }
        }
    }
    counted
}

/// Neighbours nearer to each other than `least` are one at their mean, and a ramp that goes up or down by less is one of them.
/// Where a ramp comes so near to its neighbour it goes all the way: nobody could see that step.
fn joined(runs: &[Run], least: f32) -> Vec<Run> {
    let mut joined: Vec<Run> = Vec::new();
    for run in runs {
        let [a, b] = run.shares;
        let mut run = *run;
        if (b - a).abs() < least {
            run.shares = [(a + b) / 2.; 2];
        }
        let near = |own: &&mut Run| {
            own.is_level() && run.is_level() && (own.shares[0] - run.shares[0]).abs() < least
        };
        match joined.last_mut().filter(near) {
            Some(own) => own.take(&run),
            None => joined.push(run),
        }
    }
    // a level keeps its height, and of two ramps the second begins where the first ends
    for i in 1..joined.len() {
        let [a, b] = [joined[i - 1], joined[i]];
        let near = (a.shares[1] - b.shares[0]).abs() < least;
        match (a.is_level(), b.is_level()) {
            (_, false) if near => joined[i].shares[0] = a.shares[1],
            (false, true) if near => joined[i - 1].shares[1] = b.shares[0],
            _ => {}
        }
    }
    joined
}

/// Every level gets the least width. What is narrower and stands out from both neighbours by `stand` is never lost: it
/// grows around its middle. What stands out by less says nothing, and joins the neighbour that is nearer in height. A block
/// keeps its own top then, and a line has the mean of both.
fn widened(mut places: Vec<Place>, axis: &Axis, own: As) -> Vec<Place> {
    let (least, stand, weight) = (axis.least, axis.stand, axis.pen.weight);
    let narrow = |own: &Place| own.level.width() < least - TRIFLE;
    while places.len() > 1 {
        let weak =
            (0..places.len()).filter(|&i| narrow(&places[i]) && !stands_out(&places, i, stand));
        let widths = weak.map(|i| (i, places[i].level.width()));
        let Some((i, _)) = widths.min_by(|a, b| a.1.total_cmp(&b.1)) else {
            break;
        };
        let [before, after] = steps_beside(&places, i).map(|own| own.map(f32::abs));
        let after = match (before, after) {
            (Some(before), Some(after)) => after < before,
            (before, _) => before.is_none(),
        };
        let k = if after { i } else { i - 1 };
        let keeps = [&places[k], &places[k + 1]].map(|own| !narrow(own));
        join(
            &mut places,
            k,
            keeps.map(|keeps| keeps && own == As::Blocks),
        );
    }
    // what they have become may again be nearer to each other than the line is thick
    let near = |own: &[Place]| {
        let are_level = own.iter().all(|own| own.level.lean == 0.);
        are_level && (own[0].level.at - own[1].level.at).abs() < weight - TRIFLE
    };
    while let Some(first) = places
        .windows(2)
        .position(|pair| own == As::Line && near(pair))
    {
        join(&mut places, first, [false; 2]);
    }
    let mut k = 0;
    while k < places.len() {
        let last = group(&places, k, least, stand);
        if last > k || narrow(&places[k]) && stands_out(&places, k, stand) {
            let teeth = teeth(&mut places, k..last + 1, least);
            let count = teeth.len();
            places.splice(k..=last, teeth);
            k += count;
        } else {
            k += 1;
        }
    }
    shared_out(places, least)
}

/// A place and the next one as one, with the height of the one that `keeps` it or at their mean.
fn join(places: &mut Vec<Place>, first: usize, keeps: [bool; 2]) {
    let next = places.remove(first + 1);
    let own = &mut places[first];
    let (from, to) = (own.level.from, next.level.to);
    own.level = match keeps {
        [true, _] => own.level.between(from, to),
        [_, true] => next.level.between(from, to),
        _ => steps::mean(&own.level, &next.level),
    };
    own.seconds[1] = next.seconds[1];
}

/// How far a place is below the one before it and the one after it, where they meet.
fn steps_beside(places: &[Place], i: usize) -> [Option<f32>; 2] {
    let own = places[i].level.ends();
    let before = i.checked_sub(1).and_then(|k| places.get(k));
    let after = places.get(i + 1);
    [
        before.map(|before| own[0] - before.level.ends()[1]),
        after.map(|after| own[1] - after.level.ends()[0]),
    ]
}

fn stands_out(places: &[Place], i: usize, stand: f32) -> bool {
    let [Some(before), Some(after)] = steps_beside(places, i) else {
        return false;
    };
    before * after > 0. && before.abs().min(after.abs()) >= stand - TRIFLE
}

/// The last of the efforts that follow each other from `first` on with too little room for every two of them. A group
/// begins and ends with an effort: a rest at its edge stands alone.
fn group(places: &[Place], first: usize, least: f32, stand: f32) -> usize {
    let close = |i: usize| {
        let room = places[i].level.width() + places[i + 1].level.width();
        stands_out(places, i, stand)
            && stands_out(places, i + 1, stand)
            && room < 2. * least - TRIFLE
    };
    let mut last = first;
    while last + 1 < places.len() && close(last) {
        last += 1;
    }
    if (last - first).is_multiple_of(2) {
        last
    } else if places[first].level.at > places[first + 1].level.at {
        first
    } else {
        last - 1
    }
}

/// A group as an odd number of levels of one width, as many as fit: teeth, and one gap fewer. Never fewer than two teeth and
/// the gap between them; what is missing for that comes from both neighbours alike, or from the one that has it.
fn teeth(places: &mut [Place], group: Range<usize>, least: f32) -> Vec<Place> {
    let crowd = places[group.clone()].to_vec();
    let [mut from, mut to] = [crowd[0].level.from, crowd[crowd.len() - 1].level.to];
    let fit = ((to - from) / least + TRIFLE) as usize;
    let count = fit.min(crowd.len());
    let count = (count + count % 2)
        .saturating_sub(1)
        .max(crowd.len().min(3));
    let lack = count as f32 * least - (to - from);
    if lack > 0. {
        // those of another group stay alike
        let spare = |own: &Place| {
            if own.moved {
                0.
            } else {
                own.level.width() - least
            }
        };
        let [before, after] = [group.start - 1, group.end].map(|k| spare(&places[k]).max(0.));
        let left = (lack / 2.).max(lack - after).min(before);
        from -= left;
        to += lack - left;
        let own = &mut places[group.start - 1].level;
        *own = own.between(own.from, from);
        let own = &mut places[group.end].level;
        *own = own.between(to, own.to);
    }
    let border = |i: usize| from + (to - from) * i as f32 / count as f32;
    let own = |i: usize| {
        // a tooth stands for a tooth, evenly among them all, and a gap for a gap
        let pairs = (crowd.len() - 1) as f32 / 2. / (count - 1).max(1) as f32;
        let own = crowd[2 * (pairs * (i - i % 2) as f32).round_ties_even() as usize + i % 2];
        let [from, to] = [i, i + 1].map(border);
        Place {
            level: own.level.between(from, to),
            moved: true,
            ..own
        }
    };
    (0..count).map(own).collect()
}

/// What is still too narrow takes from the longer one of its neighbours first. Where they have too little to give, the next
/// ones give.
fn shared_out(mut places: Vec<Place>, least: f32) -> Vec<Place> {
    let mut widths: Vec<_> = places.iter().map(|own| own.level.width()).collect();
    for i in 0..widths.len() {
        let near: Vec<_> = (1..widths.len())
            .flat_map(|far| {
                let width = |k: Option<usize>| k.and_then(|k| widths.get(k));
                let [before, after] = [i.checked_sub(far), Some(i + far)];
                if width(after) > width(before) {
                    [after, before]
                } else {
                    [before, after]
                }
            })
            .flatten()
            .collect();
        for k in near {
            let need = least - widths[i];
            if need <= 0. {
                break;
            }
            if let Some(own) = widths.get_mut(k).filter(|own| **own > least) {
                let given = need.min(*own - least);
                *own -= given;
                widths[i] += given;
                places[i].moved = true;
            }
        }
    }
    let mut from = places.first().map_or(0., |own| own.level.from);
    for (own, width) in places.iter_mut().zip(widths) {
        own.level = own.level.between(from, from + width);
        from += width;
    }
    places
}

impl Planned {
    /// The line. It comes down to the ground wherever it ends.
    pub fn line(&self, axis: &Axis) -> Path {
        let parts = self.parts.iter();
        let pieces = parts.flat_map(|levels| {
            let line = steps::line(levels, axis.pen, [Some(axis.ground); 2]);
            line.pieces().to_vec()
        });
        Path::new(pieces.collect())
    }
}
