//! Feet from the pedals, knees from the hips, and how the legs hold the hips.

use crate::geometry::{ramp, reach, shortest, spin, turn_and_place};
use crate::{Angles, Body, Limb, Moment, Moves, Side, Sides, Stands, Trunk};
use glam::{DAffine3, DVec3};

/// Length of the crank arm, metres.
const CRANK: f64 = 0.165;
/// Middle of the pedal from the middle of the bike, metres.
const STANCE: f64 = 0.136;
/// Height of the sole over the axle of the pedal, metres.
const STACK: f64 = 0.012;

/// The middle joint of a limb between its two ends.
pub(super) struct Fold {
    /// Place of the joint.
    pub joint: DVec3,
    /// The axis about which it bends.
    pub axis: DVec3,
}

/// Folds a limb of two bones between its ends. The middle joint lies in the plane of the line from start to end and
/// the pole, or turned out of it about that line by `swivel`, radians. A limb that is too short is stretched out.
pub(super) fn fold(ends: [DVec3; 2], lengths: [f64; 2], pole: DVec3, swivel: f64) -> Fold {
    let ([start, end], [upper, lower]) = (ends, lengths);
    let (way, distance) = (end - start).normalize_and_length();
    let distance = distance.min((upper + lower) * 0.99999);
    let along = (distance * distance + upper * upper - lower * lower) / (2.0 * distance);
    let mut out = (pole - pole.dot(way) * way).normalize();
    if swivel != 0.0 {
        out = spin(way, swivel) * out;
    }
    Fold {
        joint: start + along * way + out * (upper * upper - along * along).max(0.0).sqrt(),
        axis: way.cross(out),
    }
}

/// Move of a pedal from its own space, where its axle is 0. `toe`: the toe is down by so many degrees.
fn pedal(crank: f64, side: Side, toe: f64) -> DAffine3 {
    let turn = Angles {
        pitch: toe,
        ..Angles::default()
    };
    let (sin, cos) = side.own_crank(crank).sin_cos();
    DAffine3 {
        matrix3: turn.turn(),
        translation: DVec3::new(CRANK * cos, side.sign() * STANCE, -CRANK * sin),
    }
}

/// Where the ankle is over a pedal.
fn ankle(body: &Body, pedal: &DAffine3) -> DVec3 {
    pedal.transform_point3(body.ankle + STACK * DVec3::Z)
}

/// Where both ankles are when the toes are down by so many degrees.
fn ankles(body: &Body, crank: f64, toes: Sides<f64>) -> Sides<DVec3> {
    Sides::from_fn(|side| ankle(body, &pedal(crank, side, toes[side])))
}

/// Pedal, foot, shin and thigh of one side.
pub(super) fn leg(body: &Body, now: &Moment<'_>, side: Side, moves: &mut Moves) {
    let rest = &body.legs[side];
    let pedal = pedal(now.crank, side, now.foot[side]);
    let ankle = ankle(body, &pedal);
    let hip = moves[Trunk::Pelvis].transform_point3(rest.hip);
    let points = side.outwards(DVec3::new(1.0, now.knee[side], 0.0));
    let knee = fold([hip, ankle], [rest.thigh(), rest.shin()], points, 0.0).joint;

    let thigh = shortest(rest.knee - rest.hip, knee - hip);
    let shin = shortest(rest.ankle - rest.knee, ankle - knee);
    let foot = turn_and_place(pedal.matrix3 * rest.sole.transpose(), rest.ankle, ankle);
    moves[Limb::Thigh.on(side)] = turn_and_place(thigh, rest.hip, hip);
    moves[Limb::Shin.on(side)] = turn_and_place(shin, rest.knee, knee);
    moves[Limb::Foot.on(side)] = foot;
    moves[Limb::Toe.on(side)] = foot;
    moves[Limb::Pedal.on(side)] = pedal;
}

/// How far the pelvis has to come down so that no knee opens further than [`Body::stretch`], metres. It starts 2 mm
/// before the knee is at its limit, with no corner.
pub(super) fn lowest(body: &Body, now: &Moment<'_>, pelvis: &DAffine3) -> f64 {
    let ankles = ankles(body, now.crank, now.foot);
    let missing = |side: Side| {
        let rest = &body.legs[side];
        let longest = reach(rest.thigh(), rest.shin(), body.stretch);
        let hip = pelvis.transform_point3(rest.hip);
        let flat = (hip - ankles[side]).truncate().length();
        let top = ankles[side].z + (longest * longest - flat * flat).max(0.0).sqrt();
        ramp(hip.z - top, 0.002)
    };
    missing(Side::Right).max(missing(Side::Left)).max(0.0)
}

/// Out of the saddle the rider stands on the leg that is down: how far the hips have to come down (up where
/// negative), metres, so that near the bottom of its stroke the hip of that leg is as far from its ankle as the loop
/// has it at this moment. Between two strokes the hips are free. The leg holds the hips from both sides.
pub(super) fn stand(body: &Body, now: &Moment<'_>, stands: &Stands, pelvis: &DAffine3) -> f64 {
    let in_loop = turn_and_place(stands.pelvis.turn(), body.seat, stands.seat / 1000.0);
    let ankles_now = ankles(body, now.crank, now.foot);
    let ankles_loop = ankles(body, now.crank, stands.foot);
    let down = |side: Side| {
        let rest = body.legs[side].hip;
        let leg = pelvis.transform_point3(rest) - ankles_now[side];
        let length = leg.length();
        let more = length - in_loop.transform_point3(rest).distance(ankles_loop[side]);
        let from_lowest = side.own_crank(now.crank) - stands.at.to_radians();
        let carries = (0.5 + 0.5 * from_lowest.cos()).powf(stands.power);
        // a leg that slopes needs the hips further down
        stands.share * carries * more / (leg.z / length).max(0.5)
    };
    down(Side::Right) + down(Side::Left)
}
