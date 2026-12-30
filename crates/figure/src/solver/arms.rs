//! Hands first, then the elbows between them and the shoulders.

use super::legs::fold;
use super::{Fingers, fingers};
use crate::geometry::{
    after, beyond, matrix, middle, ramp, reach, shortest, spin, turn_about, turn_and_place,
};
use crate::hands::{self, Grip, Hand, Hands};
use crate::{Body, Limb, Moment, Moves, Side, Trunk, body};
use glam::{DAffine3, DMat3, DQuat, DVec3};

/// Metres that the shoulder goes with the upper arm when its direction changes by 1, as a shoulder blade does.
const GIRDLE: f64 = 0.028;
/// Share of a change of reach that the shoulder takes by sliding on the ribs; the elbow takes the rest.
pub(crate) const GIVE: f64 = 0.85;
/// Metres that the shoulder slides at most for that.
const GIVE_MOST: f64 = 0.035;

/// Hand, fingers, collar bone, upper arm and forearm of one side.
pub(super) fn arm(body: &Body, now: &Moment<'_>, side: Side, moves: &mut Moves) {
    let rest = &body.arms[side];
    let (hand, turns) = hand(body, now, side);
    moves[Limb::Hand.on(side)] = hand;
    let wrist = hand.transform_point3(rest.wrist);

    let chest = moves[Trunk::Chest];
    let to_rest = chest.matrix3.transpose(); // a direction of the ride as the chest at rest sees it
    let out = side.sign();
    let up = spin(body.chest.x_axis, out * now.collar[side].up.to_radians());
    let ahead = spin(
        body.chest.z_axis,
        -out * now.collar[side].ahead.to_radians(),
    );
    let collar = ahead * up;

    let lengths = [
        rest.shoulder.distance(rest.elbow),
        rest.elbow.distance(rest.wrist),
    ];
    let points = side.outwards(now.elbow);
    let swivel = -out * now.swivel[side].to_radians();
    let slide = Slide::new(now, side, lengths, to_rest * (wrist - chest.translation));

    // The shoulder blade goes with the upper arm by a share, and the arm starts from there: each needs the other,
    // and four times round is close enough.
    let across = rest.shoulder - rest.collar;
    let mut blade = DMat3::IDENTITY;
    let mut shoulder = DVec3::ZERO;
    let mut elbow = fold([shoulder, wrist], lengths, points, swivel);
    for _ in 0..4 {
        let mut girdle = blade * collar;
        if let Some(slide) = &slide {
            girdle = slide.turn(rest, girdle) * girdle;
        }
        let collar_bone = chest * turn_about(girdle, rest.collar);
        moves[Limb::Clavicle.on(side)] = collar_bone;
        shoulder = collar_bone.transform_point3(rest.shoulder);
        elbow = fold([shoulder, wrist], lengths, points, swivel);
        let off = to_rest * (elbow.joint - shoulder).normalize() - rest.way;
        let far = off.length();
        blade = shortest(
            across,
            across + GIRDLE * off * after(far, 0.05) / far.max(1e-9),
        );
    }

    // Each bone takes the smallest turn from rest and then turns about itself until its hinge fits the plane of
    // the arm.
    let easy = body.hinge_easy.to_radians();
    let bone = |[from, to]: [DVec3; 2], [start, end]: [DVec3; 2], hinge: DVec3, twist: f64| {
        let turn = shortest(to - from, end - start);
        let (way, hinge) = ((end - start).normalize(), turn * hinge);
        let sin = hinge.cross(elbow.axis).dot(way);
        let cos = hinge.dot(elbow.axis) - hinge.dot(way) * elbow.axis.dot(way);
        let about = beyond(sin.atan2(cos), easy) - out * twist.to_radians();
        turn_and_place(spin(way, about) * turn, from, start)
    };
    let twist = now.twist[side];
    let (upper, lower) = ([shoulder, elbow.joint], [elbow.joint, wrist]);
    moves[Limb::UpperArm.on(side)] = bone(
        [rest.shoulder, rest.elbow],
        upper,
        rest.hinge,
        twist.upper_arm,
    );
    moves[Limb::Forearm.on(side)] = bone(
        [rest.elbow, rest.wrist],
        lower,
        rest.hinge_low,
        twist.forearm,
    );
    fingers(body, &turns, side, moves);
}

/// The sliding shoulder. A hand on the bar cannot follow the trunk, and a rider does not pump with the elbows for
/// every sway of the chest: the shoulder blade slides on the ribs instead. Without this rule the trunk of a measured
/// turn makes the elbows on the hoods bend and stretch over 10 degrees, and over 27 when standing; measured are 2
/// and 8.
struct Slide {
    /// The wrist as the chest at rest sees it.
    wrist: DVec3,
    /// Reach of the arm at the bend that it keeps.
    reach: f64,
    /// How much of the rule is on, while a pose that has it changes into one that has not.
    share: f64,
    /// How much of its bend the arm keeps.
    holds: f64,
    /// The most that the arm may reach. Where the shoulder would end further from the hand, it slides on as far as
    /// it must: a live trunk that asks more than the arm gives would otherwise pull the hand off the bar.
    longest: f64,
    /// Half the width of a soft start of that.
    soft: f64,
}

impl Slide {
    /// None where the arms keep no bend.
    fn new(now: &Moment<'_>, side: Side, [upper, lower]: [f64; 2], wrist: DVec3) -> Option<Self> {
        let firm = now.firm.as_ref()?;
        let (longest, soft) = match firm.least {
            Some(least) => (
                reach(upper, lower, least[side].at),
                least[side].soft / 1000.0,
            ),
            None => (upper + lower - 0.002, 0.001),
        };
        Some(Self {
            wrist,
            reach: reach(upper, lower, firm.bend[side]),
            share: firm.give,
            holds: firm.holds[side],
            longest,
            soft,
        })
    }

    /// The turn that lets the shoulder slide towards the hand or away from it, until the arm has its reach again for
    /// a share of the way; in the space of the chest at rest. `girdle`: the turn of the collar bone so far.
    fn turn(&self, rest: &body::Arm, girdle: DMat3) -> DMat3 {
        let bone = girdle * (rest.shoulder - rest.collar);
        let (way, far) = (self.wrist - (rest.collar + bone)).normalize_and_length();
        let out = bone.normalize();
        // the collar bone can only turn: the part of the way across it
        let across = way - way.dot(out) * out;
        let kept = GIVE_MOST * (GIVE * (far - self.reach) / GIVE_MOST).tanh();
        let mut slide = self.share * self.holds * kept;
        slide += self.share * ramp(far - slide - self.longest, self.soft);
        shortest(
            bone,
            bone + across * slide / across.length_squared().max(0.25),
        )
    }
}

/// Move of the hand and the turns of its fingers. In a mix of poses that hold different places it is between them, by
/// their shares.
fn hand(body: &Body, now: &Moment<'_>, side: Side) -> (DAffine3, Fingers) {
    let at_rest = body.arms[side].wrist;
    let placed = |wrist: DVec3, turn: DQuat, fingers: hands::Fingers| {
        let hand = turn_and_place(matrix(turn), at_rest, wrist);
        (hand, fingers.map(|finger| finger.map(matrix)))
    };
    let holds = match &now.hands {
        Hands::Each(hands) => {
            let Hand {
                wrist,
                turn,
                fingers,
                ..
            } = hands[side];
            return placed(wrist, turn, fingers);
        }
        Hands::Alike(holds) => *holds,
    };
    let grips = holds
        .iter()
        .map(|(hold, share)| (&hold.hands[side], *share));
    if let [(hold, _)] = holds {
        let grip = &hold.hands[side];
        return placed(grip.wrist, grip.turn, grip.fingers);
    }
    let between = |turn: &dyn Fn(&Grip) -> DQuat| {
        middle(grips.clone().map(|(grip, share)| (turn(grip), share)))
    };
    placed(
        grips.clone().map(|(grip, share)| grip.wrist * share).sum(),
        between(&|grip| grip.turn),
        std::array::from_fn(|finger| {
            std::array::from_fn(|bone| between(&|grip| grip.fingers[finger][bone]))
        }),
    )
}
