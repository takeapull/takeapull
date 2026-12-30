//! The plan of a ride as a row of blocks: one for every step that has a target, with its top at that.
#[cfg(test)]
mod tests;

use super::{
    Axis,
    plan::{Place, tops},
};
use crate::{feed::Plan, path::Path, steps::Level};
use glam::vec2;

/// How blocks are drawn, in pixels of the design.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BlockLook {
    /// What is free between two of them, how wide and how high each is at least, and the greatest radius of its corners.
    pub gap: f32,
    pub least: f32,
    pub low: f32,
    pub corner: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    seconds: [u32; 2],
    /// Its place, with half of the gaps beside it.
    place: Level,
    /// From one side of it to the other.
    top: Level,
}

pub struct Blocks {
    look: BlockLook,
    /// Where they stand, and which share of its height each has.
    foot: f32,
    share: f32,
    all: Vec<Block>,
    /// Where every step is, with those that have no block. What is ridden has the same places.
    pub runs: Vec<Place>,
}

impl Blocks {
    pub fn new(plan: &Plan, axis: &Axis, look: BlockLook) -> Self {
        let runs = tops(plan, axis, look.least + look.gap).runs;
        let steps = runs.iter().enumerate().filter(|(_, own)| !own.is_free);
        let all = steps.map(|(i, own)| {
            // there is none at the ends of the workout, nor beside a step without a target
            let gap = |beside: Option<&Place>| match beside {
                Some(own) if !own.is_free => look.gap / 2.,
                _ => 0.,
            };
            let before = gap(i.checked_sub(1).and_then(|k| runs.get(k)));
            let (place, after) = (own.level, gap(runs.get(i + 1)));
            Block {
                seconds: own.seconds,
                place,
                top: place.part(place.from + before, place.to - after),
            }
        });
        Self {
            look,
            foot: axis.ground,
            share: 1.,
            all: all.collect(),
            runs,
        }
    }

    /// The same blocks on another ground, with this share of their heights.
    pub fn lowered(self, ground: f32, share: f32) -> Self {
        let level = |own: &Level| own.lowered([self.foot, ground], share);
        let all = self.all.iter().map(|own| Block {
            place: level(&own.place),
            top: level(&own.top),
            ..*own
        });
        let runs = self.runs.iter().map(|own| Place {
            level: level(&own.level),
            ..*own
        });
        Self {
            look: self.look,
            foot: ground,
            share: self.share * share,
            all: all.collect(),
            runs: runs.collect(),
        }
    }

    /// Which block is that of the step at a second, whose target is at this height. Where there was no room for every step of a
    /// group it is the nearest one of its kind.
    pub fn at(&self, second: u32, height: f32) -> Option<usize> {
        let far = |own: &Block| {
            let [from, to] = own.seconds;
            let before = from.saturating_sub(second);
            before.max((second + 1).saturating_sub(to))
        };
        // efforts and rests stand apart by more than this
        let kind =
            |own: &Block| ((own.top.at - height).abs() / (2. * self.look.gap * self.share)) as u32;
        let key = |own: &Block| match far(own) {
            0 => (0, 0),
            far => (1 + kind(own), far),
        };
        let all = self.all.iter().enumerate();
        all.min_by_key(|(_, own)| key(own)).map(|own| own.0)
    }

    /// The height of the block over which a place is, if there is one.
    pub fn top(&self, x: f32) -> Option<f32> {
        let mut all = self.all.iter();
        let own = all.find(|own| (own.place.from..=own.place.to).contains(&x))?;
        Some(own.top.height(x).min(self.foot - self.look.low))
    }

    /// One of them.
    pub fn one(&self, block: usize) -> Path {
        self.all
            .get(block)
            .map_or_else(Path::default, |own| self.outline(&own.top))
    }

    /// All of them but one.
    pub fn others(&self, block: Option<usize>) -> Path {
        let all = self.all.iter().enumerate();
        let others = all.filter(|(i, _)| Some(*i) != block);
        let pieces = others.flat_map(|(_, own)| self.outline(&own.top).pieces().to_vec());
        Path::new(pieces.collect())
    }

    fn outline(&self, top: &Level) -> Path {
        let foot = self.foot;
        let (from, to) = (top.from, top.to);
        let [a, b] = top.ends().map(|y| y.min(foot - self.look.low));
        let sides = [to - from, foot - a, foot - b];
        let least = sides.into_iter().fold(f32::INFINITY, f32::min);
        let corners = [vec2(from, foot), vec2(from, a), vec2(to, b), vec2(to, foot)];
        Path::closed(&corners, self.look.corner.min(least / 2.))
    }
}
