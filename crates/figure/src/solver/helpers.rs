//! Helper bones: they follow from the others and belong to every pose.

use super::EASY;
use crate::geometry::{after, after_softly, part, quaternion, rotation_vector, shortest, spin};
use crate::geometry::{turn_about, turn_and_place, twist};
use crate::{Body, Bone, Limb, Moment, Moves, Side, Trunk};
use glam::{DAffine3, DMat3, DVec3};

/// Metres that the top of the shoulder sinks when the arm comes down along the trunk.
const SINK: f64 = 0.032;
/// Metres that the muscle behind the shoulder swells when the arm goes back.
const SWELL: f64 = 0.014;

/// A helper bone of the knee: its share of the bend, and how far it slides along the thigh and ahead, mm, when the
/// knee bends by 30 degrees more than at rest and when it opens by 50.
struct Slides {
    bone: Limb,
    share: f64,
    bent: [f64; 2],
    open: [f64; 2],
}

const KNEE: [Slides; 4] = [
    Slides {
        bone: Limb::KneeTop,
        share: 0.0,
        bent: [4.0, 0.0],
        open: [-30.0, 4.0],
    },
    Slides {
        bone: Limb::KneeCap,
        share: 0.45,
        bent: [0.0, 8.0],
        open: [0.0, -6.0],
    },
    Slides {
        bone: Limb::KneeSide,
        share: 0.5,
        bent: [0.0, 0.0],
        open: [0.0, 0.0],
    },
    Slides {
        bone: Limb::KneeBack,
        share: 0.5,
        bent: [0.0, 2.0],
        open: [0.0, -10.0],
    },
];

/// Kneecap, sides and hollow of the knee, and two bones half way between pelvis and thigh.
pub(super) fn knee(body: &Body, side: Side, moves: &mut Moves) {
    let rest = &body.legs[side];
    let along = (rest.knee - rest.hip).normalize();
    let shin_along = (rest.ankle - rest.knee).normalize();
    let ahead = (along - shin_along).normalize();
    let axis = along.cross(shin_along).normalize();
    let axis = axis * (axis.y * rest.hip.y).signum();

    let thigh = moves[Limb::Thigh.on(side)];
    let bend = thigh.matrix3.transpose() * moves[Limb::Shin.on(side)].matrix3;
    let more = side.sign() * twist(bend, axis).to_degrees(); // than at rest
    let (bent, open) = (more.max(0.0) / 30.0, (-more).max(0.0) / 50.0);
    for helper in &KNEE {
        let slide = along * (helper.bent[0] * bent + helper.open[0] * open)
            + ahead * (helper.bent[1] * bent + helper.open[1] * open);
        let turn = part(bend, helper.share);
        // slides first, then turns
        let place = rest.knee + turn * slide / 1000.0;
        moves[helper.bone.on(side)] = thigh * turn_and_place(turn, rest.knee, place);
    }

    let pelvis = moves[Trunk::Pelvis];
    let raise = pelvis.matrix3.transpose() * thigh.matrix3;
    moves[Limb::Hip.on(side)] = pelvis * turn_about(part(raise, 0.5), rest.hip);
    // the hem of the jersey and the front of the hip: a thigh that goes down lets go of them
    let turn = quaternion(raise);
    let down = (2.0 * turn.y.atan2(turn.w)).to_degrees();
    let share = 0.10 + 0.40 / (1.0 + (down / 5.0).clamp(-40.0, 40.0).exp());
    moves[Limb::Groin.on(side)] = pelvis * turn_about(part(raise, share), rest.hip);
}

/// The bones of the shoulder at one step of the way from the collar bone to the arm.
struct Step {
    percent: f64,
    arm: Limb,
    /// None at the start: it would be the collar bone itself.
    blade: Option<Limb>,
    /// The same bones, but they sink when the arm comes down.
    arm_low: Option<Limb>,
    blade_low: Option<Limb>,
}

const STEPS: [Step; 5] = [
    Step {
        percent: 0.0,
        arm: Limb::Arm0,
        blade: None,
        arm_low: None,
        blade_low: Some(Limb::BladeLow0),
    },
    Step {
        percent: 25.0,
        arm: Limb::Arm25,
        blade: Some(Limb::Blade25),
        arm_low: Some(Limb::ArmLow25),
        blade_low: Some(Limb::BladeLow25),
    },
    Step {
        percent: 50.0,
        arm: Limb::Arm50,
        blade: Some(Limb::Blade50),
        arm_low: Some(Limb::ArmLow50),
        blade_low: Some(Limb::BladeLow50),
    },
    Step {
        percent: 75.0,
        arm: Limb::Arm75,
        blade: Some(Limb::Blade75),
        arm_low: Some(Limb::ArmLow75),
        blade_low: Some(Limb::BladeLow75),
    },
    Step {
        percent: 100.0,
        arm: Limb::Arm100,
        blade: Some(Limb::Blade100),
        arm_low: Some(Limb::ArmLow100),
        blade_low: None,
    },
];

/// The way from the collar bone to the upper arm in even steps, all about the joint of the arm. `Arm25` is the arm
/// with a quarter of its new swing, against the accepted ride, and so on; `Blade25` is the collar bone with a quarter
/// of that swing. None has the new turn of the arm about itself.
///
/// With one step only, the round top of the shoulder would be a roof, because the skin between two bones lies on the
/// straight line between them. With the arm ahead the muscle stands high over the joint. When the arm comes down, the
/// top sinks, and the line from the neck slopes again: for that each step has a twin, `ArmLow25` and so on. When the
/// arm goes back, the muscle behind it swells: `Swell`. In the accepted ride all of them are the upper arm or the
/// collar bone.
pub(super) fn shoulder(body: &Body, side: Side, moves: &mut Moves) {
    let rest = &body.arms[side];
    let chest = moves[Trunk::Chest].matrix3;
    let arm = moves[Limb::UpperArm.on(side)];
    let blade = moves[Limb::Clavicle.on(side)];
    let joint = arm.transform_point3(rest.shoulder);

    // all in the axes of the chest: where the arm points, its swing from the accepted ride, its turn about itself
    let own = chest.transpose() * arm.matrix3;
    let way = own * (rest.elbow - rest.shoulder).normalize();
    let swing = shortest(rest.way, way);
    let roll = twist(own * (swing * rest.turn).transpose(), way);
    let own = spin(way, -roll.signum() * after(roll.abs(), 2_f64.to_radians())) * own;

    let swing = rotation_vector(swing);
    let angle = swing.length();
    let axis = if angle < 1e-9 {
        DVec3::Y
    } else {
        swing / angle
    };
    let far = after(angle, EASY.to_radians());

    let (ahead, left, up) = (body.chest.x_axis, body.chest.y_axis, body.chest.z_axis);
    let less = rest.way - way;
    let sink = chest * up * -SINK * after(less.dot(up), 0.05);
    let behind = chest * (side.sign() * left - ahead) / 2_f64.sqrt();
    let swell = behind * SWELL * after(less.dot(ahead), 0.05);

    for step in &STEPS {
        let share = step.percent / 100.0;
        let back = chest * spin(axis, (share - 1.0) * far) * own;
        let on = chest * spin(axis, share * far) * chest.transpose();
        let mut set = |bone: Option<Limb>, to| {
            if let Some(bone) = bone {
                moves[bone.on(side)] = to;
            }
        };
        set(Some(step.arm), turn_and_place(back, rest.shoulder, joint));
        set(
            step.arm_low,
            turn_and_place(back, rest.shoulder, joint + sink),
        );
        set(step.blade, turn_about(on, joint) * blade);
        set(
            step.blade_low,
            turn_and_place(on, joint, joint + sink) * blade,
        );
        if step.arm == Limb::Arm75 {
            set(
                Some(Limb::Swell),
                turn_and_place(back, rest.shoulder, joint + swell),
            );
        }
    }
}

/// Two bones along the forearm that take half and all of the roll of the hand, as the radius turns over the ulna.
///
/// The skin of the hands on the hoods has their roll in it already, so there it counts from that; the skin of the open
/// hand has none.
pub(super) fn forearm(body: &Body, now: &Moment<'_>, side: Side, moves: &mut Moves) {
    let rest = &body.arms[side];
    let hoods = now.hands.on_hoods(side);
    let arm = moves[Limb::Forearm.on(side)];
    let way = (rest.wrist - rest.elbow).normalize();
    let hand = arm.matrix3.transpose() * moves[Limb::Hand.on(side)].matrix3;
    let roll = twist(hand * part(rest.roll, hoods).transpose(), way);
    let roll = roll.signum() * after(roll.abs(), hoods.to_radians().max(1e-6));
    for (bone, share) in [(Limb::Roll1, 0.5), (Limb::Roll2, 1.0)] {
        moves[bone.on(side)] = arm * turn_about(spin(way, share * roll), rest.elbow);
    }
}

/// Five bones that make an elbow of the bend: beyond the accepted ride the skin round the joint is two shells that keep
/// the shape they have at rest, where plain weights would fold a hose, with no point behind and a slit in front.
///
/// Behind, the shells have a hinge at the point of the elbow. The point belongs to the forearm, so `Tendon`, the back
/// of the upper arm, stays on it. `Tip` is the share of the upper arm in the skin below the hinge: it goes with
/// the forearm. In front the shells would cross, so each gives way from the crease, `Crook1` up the upper arm and
/// `Crook2` down the forearm. `Stay` is the share of the forearm in the skin above the crease, and stays with the upper
/// arm. In the accepted ride each of them is the upper arm or the forearm.
pub(super) fn elbow(body: &Body, side: Side, moves: &mut Moves) {
    let rest = &body.arms[side];
    let size = &rest.bend;
    let arm = moves[Limb::UpperArm.on(side)];
    let forearm = moves[Limb::Forearm.on(side)];
    let joint = forearm.transform_point3(rest.elbow);
    let up = (arm.transform_point3(rest.shoulder) - joint).normalize();
    let down = (forearm.transform_point3(rest.wrist) - joint).normalize();

    let bend = (-up.dot(down)).clamp(-1.0, 1.0).acos();
    let more = after_softly(bend, size.free.to_radians(), size.soft.to_radians());
    let shells = (more / size.full.to_radians()).tanh(); // 0: one hose, 1: two shells
    let fold = forearm.matrix3 * arm.matrix3.transpose();
    let on = part(fold, shells);

    // the point goes up the forearm as the arm folds, or it would come to lie under the joint
    let grow = down * -size.rise * more;
    let (from, to) = (
        arm.transform_point3(size.pivot),
        forearm.transform_point3(size.pivot),
    );
    let drawn = from + (to - from) * shells + grow; // the hinge: both shells hold on to it
    moves[Limb::Tip.on(side)] = turn_and_place(on * arm.matrix3, rest.elbow, joint + grow);
    moves[Limb::Tendon.on(side)] = turn_and_place(arm.matrix3, size.pivot, drawn);

    // in front the skin at the crease goes to the plane half way between the shells, as far as it has room to slide
    let half = part(fold, shells / 2.0);
    let far = (rotation_vector(fold).length() * shells / 2.0).cos();
    let far = far.powf(-size.open);
    let slide = |crease: DVec3, to: DVec3, along: DVec3, room: f64| {
        let most = (room + crease.dot(along)) / to.dot(along).max(1e-9);
        to * (far / (1.0 + (far / most).powi(8)).powf(0.125)) - crease
    };
    let (high, low) = (arm.matrix3 * size.crease, forearm.matrix3 * size.crease);
    let high = slide(high, half * high, up, size.room);
    let low = slide(low, half.transpose() * low, down, size.reach) * 2.0 * size.far;
    let (high, low) = (
        DAffine3::from_translation(high),
        DAffine3::from_translation(low),
    );
    let stay = turn_and_place(on.transpose() * forearm.matrix3, rest.elbow, joint);
    moves[Limb::Crook1.on(side)] = high * arm;
    moves[Limb::Crook2.on(side)] = low * forearm;
    moves[Limb::Stay.on(side)] = high * stay;
}

/// The chest with what the neck turns against it beyond the accepted ride. The cloth below the collar takes this by
/// shares, or it folds to a ledge under the chin when the trunk comes up and the eyes stay level.
pub(super) fn collar(body: &Body, moves: &mut Moves) {
    let chest = moves[Trunk::Chest];
    let neck = chest.matrix3.transpose() * moves[Trunk::Neck].matrix3;
    let more = rotation_vector(neck * body.neck.transpose());
    let angle = more.length();
    let turn = if angle < 1e-9 {
        DMat3::IDENTITY
    } else {
        spin(more, after(angle, EASY.to_radians()))
    };
    moves[Bone::Nod] = chest * turn_about(turn, body.trunk[Trunk::Neck as usize]);
}
