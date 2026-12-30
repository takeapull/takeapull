//! One solver for every riding pose: the moves of all bones from the numbers of a pose at one moment.
//!
//! Nothing is kept between two calls, nothing is searched, and nothing is repeated until it fits. The limbs are
//! solved after the trunk and after every blend of poses, so the contacts are always exact: shoe on pedal, hand on
//! bar, seat on saddle.
//!
//! [`solve`] goes through these steps:
//!
//! 1. The trunk. The pelvis turns about the seat and goes to its place; every bone above turns about its own joint
//!    and carries the rest. Out of the saddle the leg that is down carries the hips, and a guard keeps every knee
//!    a little bent.
//! 2. The legs, from the pedals up. The knee lies on the circle that both lengths allow, on the side to which it
//!    points.
//! 3. The helper bones of knee and hip.
//! 4. The hands go where their grip has them, then the arms between hands and shoulders. The shoulder blade slides
//!    on the ribs for most of what the trunk asks, and the elbow takes the rest.
//! 5. The helper bones of shoulder, forearm, elbow and collar.
//! 6. Long hair, which lies on the back, and the part of it that goes with the back.
//! 7. The breath: ribs and belly grow, and nothing hangs on them.
//!
//! # Helper bones
//!
//! The weights of the skin were made for the accepted ride. In other poses the shoulder got a crease, the forearm
//! twisted like a towel, a bent elbow had no point, an upright chest had a ledge under the collar and the end of
//! the hair stretched. The helper bones repair that. A helper does nothing until a joint leaves the range of the accepted ride
//! (`after`), so that this ride stays as it was.

mod arms;
mod hair;
mod helpers;
mod legs;

use crate::geometry::turn_and_place;
use crate::{Body, FINGERS, Limb, Moment, Moves, Posture, Side, Trunk};
use crate::{Hair, Swell};
use glam::{DAffine3, DMat3, DVec3};

pub(crate) use arms::GIVE;

/// Degrees that a helper bone lets pass before it acts: the accepted ride stays what it is.
const EASY: f64 = 3.0;

/// The moves of all bones, rest to pose, at one moment.
pub fn solve(body: &Body, now: &Moment<'_>) -> Moves {
    let mut moves = Moves::REST;
    let (now, _) = place(body, now, &mut moves);
    for side in Side::BOTH {
        legs::leg(body, &now, side, &mut moves);
        helpers::knee(body, side, &mut moves);
        arms::arm(body, &now, side, &mut moves);
        helpers::shoulder(body, side, &mut moves);
        helpers::forearm(body, &now, side, &mut moves);
        helpers::elbow(body, side, &mut moves);
    }
    helpers::collar(body, &mut moves);
    if let Hair::Lies(in_loop) = &now.hair {
        hair::lie(body, in_loop, &mut moves);
    }
    hair::end(body, &mut moves);
    if let Some(swell) = &now.swell {
        breathe(body, swell, &mut moves);
    }
    moves
}

/// How far the pelvis comes down at this moment so that no knee opens too far, metres.
///
/// This is a guard. No loop comes within 8 mm of it, and a live rider should not reach it either.
pub fn guard(body: &Body, now: &Moment<'_>) -> f64 {
    place(body, now, &mut Moves::REST.clone()).1
}

/// The trunk where it goes: out of the saddle on the leg that is down, then held so that no knee opens too far.
/// Gives the moment, tipped where the leg carries, and how far the guard took the pelvis down, metres.
fn place<'a>(body: &Body, now: &Moment<'a>, moves: &mut Moves) -> (Moment<'a>, f64) {
    let mut now = now.clone();
    trunk(body, &now.posture, 0.0, moves);
    if let Some(stands) = now.stands {
        // The hips come down or up under a chest that keeps its place, by the mode of the lean. The way of the hips
        // is not quite straight, so once more from there.
        for _ in 0..2 {
            let down = legs::stand(body, &now, &stands, &moves[Trunk::Pelvis]);
            let by = 1000.0 * down / -stands.mode.up();
            now.tip(&stands.mode, by);
            trunk(body, &now.posture, 0.0, moves);
        }
    }
    let low = legs::lowest(body, &now, &moves[Trunk::Pelvis]);
    if low > 0.0 {
        trunk(body, &now.posture, low, moves);
    }
    (now, low)
}

/// Pelvis, spine, neck, head and hair. Every joint turns about its own place, in the axes of the ride, and carries
/// what is above it. `drop`: how far the pelvis comes down, metres.
fn trunk(body: &Body, posture: &Posture, drop: f64, moves: &mut Moves) {
    let seat = posture.seat / 1000.0 - DVec3::Z * drop;
    let mut below = turn_and_place(posture[Trunk::Pelvis].turn(), body.seat, seat);
    moves[Trunk::Pelvis] = below;
    for &bone in &Trunk::ALL[1..] {
        below = turned_on(&below, posture[bone].turn(), body.trunk[bone as usize]);
        moves[bone] = below;
    }
}

/// The move of a bone on top of another: it goes along and turns about its joint, in the axes of the ride.
fn turned_on(below: &DAffine3, turn: DMat3, joint: DVec3) -> DAffine3 {
    turn_and_place(turn * below.matrix3, joint, below.transform_point3(joint))
}

/// Ribs and belly grow about their own joints, along the axes of the chest. The hair that lies on them grows with
/// them; the bones above were placed before, so nothing else moves.
fn breathe(body: &Body, swell: &Swell, moves: &mut Moves) {
    use crate::Bone::{Tail1, Tail2};
    for (bone, grown, on_it) in [
        (Trunk::Chest, swell.ribs, Some(Tail1)),
        (Trunk::Spine2, swell.ribs, Some(Tail2)),
        (Trunk::Spine1, swell.belly, None),
    ] {
        let joint = body.trunk[bone as usize];
        let size = body.chest * DMat3::from_diagonal(1.0 + grown) * body.chest.transpose();
        let more = turn_and_place(size, joint, joint);
        moves[bone] *= more;
        if let Some(on_it) = on_it.filter(|_| body.tail.is_some()) {
            moves[on_it] *= more;
        }
    }
}

/// The turns of the fingers of a hand, each bone against the one before.
type Fingers = [[DMat3; 3]; 5];

/// The bones of the fingers, each on the one before and the first on the hand.
fn fingers(body: &Body, turns: &Fingers, side: Side, moves: &mut Moves) {
    let hand = moves[Limb::Hand.on(side)];
    for (finger, bones) in FINGERS.iter().enumerate() {
        let mut last = hand;
        for (i, bone) in bones.iter().enumerate() {
            let joint = body.arms[side].fingers[finger][i];
            last *= turn_and_place(turns[finger][i], joint, joint);
            moves[bone.on(side)] = last;
        }
    }
}
