//! The short film, for every later time: only the second and the third lap.
use super::{
    Stand,
    motion::{Change, Landing, mix, smooth},
};
use glam::DVec2;

/// Where the leader is at the beginning, and how much of the workout is uncovered then.
pub const BEGINS: f32 = 224.;
pub const SHOWN: f64 = 0.0687;
pub const ROLL: [Change; 1] = [(640., 0. ..0.2)];
pub const PUSH: [Change; 1] = [(3560., 0. ..0.22)];
pub const LANDING: Landing = Landing {
    speed: 2900.,
    eases: 0.1,
    short: 0.11,
    rolls: 0.28,
};
/// The ticks grow behind the leader, over so many pixels.
const GROWS: f64 = 72.;

pub fn beat(t: f64) -> f64 {
    mix(0.034, 0.019, smooth(t, &(0.06..0.26)))
}

/// The road too is left behind by the row. `x`: where the leader is on it.
pub fn tick(stand: &Stand, x: f64, tick: f64) -> Option<(DVec2, DVec2, f64)> {
    let (at, out) = stand.rim(tick, 0., stand.ground);
    let grown = ((x - at.x) / GROWS).clamp(0., 1.);
    (grown > 0.).then_some((at, out, grown))
}
