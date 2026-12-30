//! The road over today's workout: from the left edge of the window along the line to the right edge.
use crate::{
    graph::Axis,
    path::Path,
    steps::{self, Level},
};
use glam::{Vec2, vec2};

/// Of what the road is made.
pub struct Ground<'a> {
    pub axis: &'a Axis,
    /// The levels of the workout. Between two parts there is no line.
    pub parts: &'a [Vec<Level>],
    pub line: &'a Path,
    /// The edges of the window, and the height of the riders on the bare ruler.
    pub edges: [f32; 2],
    pub bare: f32,
}

/// How a lap has to be ridden: from this X on for so much effort.
#[derive(Clone, Copy)]
pub struct Lap {
    pub from: f32,
    pub effort: f64,
}

#[derive(Clone, Copy)]
struct Sample {
    way: f64,
    effort: f64,
    at: Vec2,
}

pub struct Road {
    samples: Vec<Sample>,
    line: Path,
    ends: [f32; 2],
    /// Its length in pixels, and the effort for all of it.
    pub length: f64,
    pub effort: f64,
    /// How much a pixel costs at 80 per cent of the threshold power. Less than 1 is faster.
    pub price: f64,
}

/// Pixels from one sample to the next.
const STEP: f32 = 2.;
/// A pixel costs 1 at this share of the threshold power, and 1 at the edges of the window: whoever leaves there comes back
/// with the same speed. So many pixels at either end belong to that.
const EVEN: f32 = 0.8;
const COMES: f32 = 260.;
const GOES: f32 = 200.;
/// It is never easier than at this share.
const EASIEST: f32 = 0.4;
/// The least that a pixel may cost where it would cost 1.
const CHEAPEST: f64 = 0.2;
/// The line is as far as the rider when he is over it or beside it by so much.
const NEAR: f32 = 0.5;

impl Road {
    /// `least`: what is narrower than this is passed over. A gap between two efforts is bridged, and a short effort that
    /// stands alone is left standing.
    pub fn new(ground: &Ground<'_>, least: f32, lap: Lap) -> Self {
        let levels = bridged(levels(ground), least);
        let way = steps::line(&levels, ground.axis.pen, [None; 2]);
        let places = sampled(&way);
        let line = ground.line.bounds();
        let ends = [line[0].x, line[1].x];
        // the effort is a part that is given, and a part that has a price
        let parts = places.windows(2).map(|pair| {
            let [a, b] = [pair[0], pair[1]];
            let middle = (a + b) / 2.;
            let within = ease((middle.x - ends[0]) / COMES)
                * (1. - ease((middle.x - ends[1] + GOES) / GOES));
            let hard = (ground.axis.share(middle.y).max(EASIEST) / EVEN).sqrt();
            let length = f64::from(a.distance(b));
            let within = f64::from(within);
            (
                length * (1. - within),
                length * within * f64::from(hard),
                b.x,
            )
        });
        let parts: Vec<_> = parts.collect();
        let ridden = parts.iter().filter(|own| own.2 > lap.from);
        let sums = ridden.fold([0., 0.], |[a, b], own| [a + own.0, b + own.1]);
        let price = ((lap.effort - sums[0]) / sums[1].max(1.)).max(CHEAPEST);
        let mut sample = Sample {
            way: 0.,
            effort: 0.,
            at: places.first().copied().unwrap_or_default(),
        };
        let mut samples = vec![sample];
        for (own, at) in parts.iter().zip(&places[1..]) {
            sample.way += f64::from(sample.at.distance(*at));
            sample.effort += own.0 + price * own.1;
            sample.at = *at;
            samples.push(sample);
        }
        Self {
            line: ground.line.clone(),
            ends,
            length: sample.way,
            effort: sample.effort,
            price,
            samples,
        }
    }

    /// The way that can be ridden for an effort. Before and after the road a pixel costs 1.
    pub fn ride(&self, effort: f64) -> f64 {
        if effort <= 0. {
            effort
        } else if effort >= self.effort {
            self.length + effort - self.effort
        } else {
            let (a, b, share) = self.between(effort, |own| own.effort);
            a.way + (b.way - a.way) * share
        }
    }

    pub fn at(&self, way: f64) -> Vec2 {
        let (a, b, share) = self.between(way, |own| own.way);
        a.at.lerp(b.at, share as f32)
    }

    /// The effort with which this X is reached.
    pub fn effort_to(&self, x: f32) -> f64 {
        self.between(f64::from(x), |own| f64::from(own.at.x))
            .0
            .effort
    }

    fn between(&self, value: f64, of: impl Fn(&Sample) -> f64) -> (Sample, Sample, f64) {
        let i = self.samples.partition_point(|own| of(own) < value);
        let i = i.clamp(1, self.samples.len() - 1);
        let (a, b) = (self.samples[i - 1], self.samples[i]);
        let long = (of(&b) - of(&a)).max(1e-9);
        (a, b, ((value - of(&a)) / long).clamp(0., 1.))
    }

    /// The line of the workout as far as somebody has drawn it who has come so far.
    pub fn drawn(&self, way: f64) -> Path {
        let at = self.at(way);
        if way <= 0. || at.x < self.ends[0] - NEAR {
            Path::default()
        } else if way >= self.length || at.x > self.ends[1] + NEAR {
            self.line.clone()
        } else {
            self.line.part(0., self.line.way_beside(at, NEAR))
        }
    }
}

fn ease(share: f32) -> f32 {
    let x = share.clamp(0., 1.);
    x * x * (3. - 2. * x)
}

/// The levels of the workout, and those of the bare ruler before, between and behind them.
fn levels(ground: &Ground<'_>) -> Vec<Level> {
    let mut all: Vec<Level> = Vec::new();
    let mut from = ground.edges[0];
    let bare = |from: f32, to: f32, all: &mut Vec<Level>| {
        all.push(Level::flat(from, to, ground.bare));
    };
    for part in ground.parts {
        if let (Some(first), Some(last)) = (part.first(), part.last()) {
            bare(from, first.from, &mut all);
            all.extend(part);
            from = last.to;
        }
    }
    bare(from, ground.edges[1], &mut all);
    all
}

/// What is narrower than `least` is filled up to the lower one of its neighbours if it is lower than both, and after that cut
/// down to the higher one if it is higher than both.
fn bridged(mut levels: Vec<Level>, least: f32) -> Vec<Level> {
    // Y goes down
    for way in [1., -1.] {
        loop {
            levels = steps::join(&levels, NEAR);
            let inner = 1..levels.len().saturating_sub(1);
            let odd = inner.filter_map(|i| {
                let own = levels[i].ends().map(|y| way * y);
                let beside = [levels[i - 1].ends()[1], levels[i + 1].ends()[0]].map(|y| way * y);
                let next = beside[0].max(beside[1]);
                let is_odd = own[0].min(own[1]) > next && levels[i].width() < least;
                is_odd.then_some((i, way * next))
            });
            let narrowest = odd.min_by(|a, b| levels[a.0].width().total_cmp(&levels[b.0].width()));
            let Some((i, at)) = narrowest else { break };
            levels[i] = Level::flat(levels[i].from, levels[i].to, at);
        }
    }
    levels
}

fn sampled(path: &Path) -> Vec<Vec2> {
    let mut places = Vec::new();
    for piece in path.pieces() {
        let count = (piece.length() / STEP).ceil().max(1.) as u32;
        let from = u32::from(!places.is_empty());
        places.extend((from..=count).map(|i| piece.at(i as f32 / count as f32)));
    }
    if places.is_empty() {
        places = vec![vec2(0., 0.); 2];
    }
    places
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heights(levels: &[(f32, f32)], least: f32) -> Vec<(f32, f32)> {
        let mut from = 0.;
        let levels = levels.iter().map(|&(width, at)| {
            let to = from + width;
            Level::flat(std::mem::replace(&mut from, to), to, at)
        });
        let own = bridged(levels.collect(), least);
        own.iter().map(|own| (own.width(), own.at)).collect()
    }

    #[test]
    fn a_wheel_rolls_over_narrow_gaps_and_leaves_a_lone_crest() {
        let wide = [(100., 300.), (50., 100.), (60., 300.), (100., 100.)];
        assert_eq!(heights(&wide, 30.), wide);
        // crests of 12 with gaps between them are one plateau
        let mut teeth = vec![(100., 300.)];
        teeth.extend([(12., 100.), (12., 300.)].repeat(8));
        teeth.push((100., 290.));
        assert_eq!(
            heights(&teeth, 30.),
            [(100., 300.), (180., 100.), (112., 290.)]
        );
        // one alone is not climbed
        assert_eq!(
            heights(&[(100., 300.), (8., 50.), (100., 250.)], 30.),
            [(100., 300.), (108., 250.)]
        );
        // stairs stay, however narrow
        let stairs = [(100., 300.), (20., 280.), (20., 260.), (100., 240.)];
        assert_eq!(heights(&stairs, 30.), stairs);
        // and so does a slope, up to a step or without one
        for ends in [[300., 240.], [280., 260.], [200., 310.]] {
            let slope = [
                Level::flat(0., 100., 300.),
                Level::leaning(100., 120., ends),
                Level::flat(120., 200., 240.),
            ];
            assert_eq!(bridged(slope.to_vec(), 30.), slope);
        }
    }
}
