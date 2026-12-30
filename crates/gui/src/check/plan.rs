//! The plan of the check as it is drawn: the line of what the brake does in its parts.
use crate::{
    chart::Chart,
    feed::{Plan, PlannedStep},
    graph::Axis,
    path::{self, Path, Piece},
    places::{Box, Places},
    steps::{self, Level},
};
use glam::{Vec2, vec2};
use std::ops::Range;
pub use takeapull_ride::check::plan::{BORDERS, LENGTH};
use takeapull_ride::check::{CheckPlan, PARTS};

/// A tick of the ruler for so many seconds.
const TICK: usize = 5;

/// The loads as a workout, whose threshold power is the highest of them.
pub fn load(own: CheckPlan) -> Plan {
    let mut begins = 0;
    let steps = own.pieces().map(|own| PlannedStep {
        duration_s: own.ends - std::mem::replace(&mut begins, own.ends),
        power: own.load.map(|share| [share as f32; 2]),
    });
    Plan {
        steps: steps.to_vec(),
    }
}

/// The plan as it is drawn, in pixels of the design.
pub struct Planned {
    pub chart: Chart,
    pub line: Path,
    /// The short ones, and the long ones at the borders of the parts.
    pub ticks: [Path; 2],
}

impl Planned {
    /// The highest load is as high as `area`. `keys`: from where to where there are keys on the ruler. The line comes down to
    /// that everywhere but behind them: there it ends over them, as on a pause.
    pub fn new(own: CheckPlan, area: Box, p: &Places, keys: Range<f32>) -> Self {
        let chart = Chart::new(&load(own), area, area.height / 100., p);
        let axis = &chart.axis;
        let ground = |x: f32| {
            Some(match keys.contains(&x) {
                true => p.lowest,
                false => axis.ground,
            })
        };
        let parts = chart.planned.parts.iter();
        let pieces = parts.flat_map(|levels| {
            let ends = [
                levels.first().map(|own| own.from),
                levels.last().map(|own| own.to),
            ];
            let line = steps::line(levels, axis.pen, ends.map(|x| ground(x?)));
            line.pieces().to_vec()
        });
        let line = Path::new(pieces.collect());
        let [short, _, long] = p.ticks;
        let ruler = |at_border: bool| {
            let seconds = (0..=LENGTH).step_by(TICK);
            let own = seconds.filter(move |own| BORDERS.contains(own) == at_border);
            let length = if at_border { long } else { short };
            path::strokes(own.map(move |second| {
                // the round ends are part of the length
                let top = vec2(axis.x(second as f32), axis.ground + p.tick_weight / 2.);
                (top, length - p.tick_weight)
            }))
        };
        let ticks = [false, true].map(ruler);
        Self { line, ticks, chart }
    }
}

/// The line in its parts, with the ground where there is no load: those the trainer did not do, and those it did. A step
/// belongs with both of its corners to the part that begins there, and the end of the line to the last part.
pub fn by_parts(own: CheckPlan, is_done: [bool; PARTS], axis: &Axis) -> [Path; 2] {
    let mut begins = 0;
    let levels = own.pieces().map(|own| {
        let from = axis.x(std::mem::replace(&mut begins, own.ends) as f32);
        let at = axis.y(own.load.map_or(0., |share| share as f32));
        Level::flat(from, axis.x(own.ends as f32), at)
    });
    let line = steps::line(&levels, axis.pen, [None, Some(axis.ground)]);
    let mut ways = BORDERS.map(|second| way_to(axis.x(second as f32), &line));
    ways[PARTS] = line.length();
    [false, true].map(|done| {
        let parts = (0..PARTS).filter(|i| is_done[*i] == done);
        let pieces = parts.flat_map(|i| line.part(ways[i], ways[i + 1]).pieces().to_vec());
        // at a cut there may be a crumb of the piece before it
        let pieces = pieces.filter(|own| own.length() > 1e-3);
        Path::new(pieces.collect())
    })
}

/// How far it is along the line to `x`, or to where the line leaves its level for a step there.
fn way_to(x: f32, line: &Path) -> f32 {
    let (mut gone, mut way) = (0., 0.);
    for piece in line.pieces() {
        if let Piece::Line { from, to } = piece {
            let is_level = (from.y - to.y).abs() < 1e-3;
            if is_level && from.x < x {
                way = gone + to.x.min(x) - from.x;
            }
        }
        gone += piece.length();
    }
    way
}

/// The load of a second as a share of the highest one.
fn share_at(own: CheckPlan, second: u32) -> Option<f32> {
    let all = own.pieces();
    let piece = all.iter().find(|own| second < own.ends);
    let load = piece.or(all.last()).and_then(|own| own.load);
    load.map(|own| own as f32)
}

/// From where the upright through a second comes down: from the highest load, but not where the plan goes up to that itself
/// or comes down from it.
pub fn upright_from(own: CheckPlan, second: u32, axis: &Axis) -> f32 {
    let share = |second| share_at(own, second).unwrap_or(0.);
    let beside = [second.saturating_sub(1), second].map(share);
    let [least, most] = [beside[0].min(beside[1]), beside[0].max(beside[1])];
    axis.y(if most < 1. { 1. } else { least })
}

/// Where a second of the plan is: on its line, or on the ruler as long as nothing is on the brake. The last one belongs to
/// the last load.
pub fn place_of(own: CheckPlan, second: u32, is_free: bool, axis: &Axis) -> Vec2 {
    let share = share_at(own, second).filter(|_| !is_free);
    vec2(axis.x(second as f32), axis.y(share.unwrap_or(0.)))
}
