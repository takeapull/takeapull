//! The whole film, for the first time that the app is opened.
//!
//! The row turns, so it is a crank, and its ends throw out a wheel. The wheel opens, and its rim is the ruler of today's
//! workout. The row rides on it, so it is a paceline: the leader swings off, and the next one comes through. What leaves on
//! the right comes round again on the left: the second lap leaves the workout behind, the third the name.
use super::{
    Riders, Stand, Ways,
    motion::{Change, Landing, mix, smooth, smoother, travel},
};
use glam::{DVec2, dvec2};
use std::{
    f64::consts::{PI, TAU},
    ops::Range,
};

/// One stroke of the crank, in shares of its speed.
const TURN: [Change; 2] = [(1., 0.05..0.31), (-1., 0.47..0.93)];
/// From one rider to the next when the crank is fastest.
const SPREAD: f64 = 92.;
/// Radians of the crank in which a tick gets to the rim.
const THROW: f64 = 1.;
/// The wheel becomes the road.
pub const OPENS: Range<f64> = 0.78..1.26;
/// The leader goes out of the row and comes back into it; how far to the side he is in between; and when he goes from the
/// first place to the last.
const SWINGS: Range<f64> = 1.13..1.86;
const LANE: f64 = 58.;
const DRIFTS: Range<f64> = 1.2..1.84;
/// When the rider behind him gets the distance of a leader.
const LEADS: Range<f64> = 1.7..1.96;
/// Everybody rolls. Then a kick into the wind, and the ride.
pub const ROLL: [Change; 1] = [(540., 0.95..1.28)];
pub const PUSH: [Change; 3] = [(400., 1.31..1.39), (-400., 1.41..1.57), (2430., 1.7..1.99)];
pub const LANDING: Landing = Landing {
    speed: 2350.,
    eases: 0.12,
    short: 0.13,
    rolls: 0.38,
};

pub fn beat(t: f64) -> f64 {
    mix(0.065, 0.0245, smooth(t, &(1.72..1.98)))
}

/// Where the next leader is before the row has ridden anywhere.
pub fn begins(stand: &Stand) -> f64 {
    stand.crank.x + stand.close / 2.
}

/// The angle that the crank has turned, clockwise, and how far that has spread the row.
fn crank(t: f64) -> (f64, f64) {
    let late = TURN[1].1.end;
    let angle = TAU * travel(t, &TURN) / travel(late, &TURN);
    (angle, smooth(t, &TURN[0].1) - smooth(t, &TURN[1].1))
}

/// How far behind the leader the second one is at rest.
pub fn lead(stand: &Stand, t: f64) -> f64 {
    mix(stand.close, stand.lead, smooth(t, &LEADS))
}

/// The places of the four, the leader last. `ways`: of the leader, the two behind him, and the last.
pub fn riders(stand: &Stand, t: f64, ways: [f64; 4], places: impl Fn(f64) -> Ways) -> Riders {
    if t < SWINGS.start {
        let (angle, spread) = crank(t);
        let pitch = mix(stand.close, SPREAD, spread);
        let middle = stand.crank + dvec2(travel(t, &ROLL), 0.);
        let on = |k: f64| middle + pitch * k * DVec2::from_angle(angle);
        return [1.5, -1.5, -0.5, 0.5].map(|k| [Some(on(k)), None]);
    }
    let [leader, second, third, last] = ways;
    let share = (t - SWINGS.start) / (SWINGS.end - SWINGS.start);
    let out = smooth(share, &(0. ..0.36)) * (1. - smooth(share, &(0.66..1.)));
    // he keeps rolling while the row rides away beside him
    let first = begins(stand) - stand.edges[1] + travel(t, &ROLL) + stand.close;
    let old = mix(first, last, smooth(t, &DRIFTS));
    let old = places(old).map(|own| own.map(|at| at - dvec2(0., LANE * out)));
    [old, places(third), places(second), places(leader)]
}

/// A tick as it is now: thrown from the row to the rim, on the wheel, or on the road.
pub fn tick(stand: &Stand, t: f64, tick: f64) -> Option<(DVec2, DVec2, f64)> {
    let (turned, spread) = crank(t);
    let open = smoother(t, &OPENS);
    let radius = stand.road() / TAU;
    let bottom = mix(stand.crank.y + radius, stand.ground, open);
    let (at, out) = stand.rim(tick, 1. - open, bottom);
    if turned >= PI + THROW {
        return Some((at, out, 1.));
    }
    let gone = (turned - out.to_angle().rem_euclid(PI)) / THROW;
    let gone = 1. - (1. - gone.clamp(0., 1.)).powi(3);
    let tip = 1.5 * mix(stand.close, SPREAD, spread);
    let at = stand.crank + mix(tip, radius, gone) * out;
    (gone > 0.).then_some((at, out, gone))
}
