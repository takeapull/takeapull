//! Long hair: a tail of four bones, the last of which lies on the back.

use super::turned_on;
use crate::geometry::{after, part, ramp, rotation_vector, shortest, turn_about, turn_and_place};
use crate::{Angles, Body, Bone, Moves, Trunk};
use glam::{DAffine3, DMat3, DVec3};

/// The bones from the neck up, which the live model tells as the loop has them.
const FROM_NECK: [Trunk; 6] = [
    Trunk::Neck,
    Trunk::Head,
    Trunk::Hair1,
    Trunk::Hair2,
    Trunk::Hair3,
    Trunk::Hair4,
];

/// The tail lies on the back and stays there while the head moves. `in_loop` says how neck, head and hair are turned
/// in the loop at this moment; with these turns on the chest as it is now the tail is where it lies.
///
/// Its first joint is on the head, wherever the head is now. Its last joint slides on the back: it stays in the plane
/// in which the end of the tail lies ([`Tail::flat`](crate::body::Tail::flat), turned with the chest), as far from the
/// first joint as the tail is long, and as near to its place as that allows. The first bone turns about its joint by
/// the smallest turn that brings the last joint there, and the two bones between go along, but the second joint dips no
/// lower than it lies. The last bone keeps the turn it has where it lies, so what lies on the back stays flat on it.
pub(super) fn lie(body: &Body, in_loop: &[Angles; 6], moves: &mut Moves) {
    let Some(tail) = &body.tail else { return };
    let joint = |bone: Trunk| body.trunk[bone as usize];

    let chest = moves[Trunk::Chest];
    let mut below = chest;
    let still: [DAffine3; 6] = std::array::from_fn(|i| {
        below = turned_on(&below, in_loop[i].turn(), joint(FROM_NECK[i]));
        below
    });
    let [_, head, hair1, hair2, hair3, hair4] = still;

    let root = moves[Trunk::Head].transform_point3(joint(Trunk::Hair1));
    let root_still = head.transform_point3(joint(Trunk::Hair1));
    let end_still = hair3.transform_point3(joint(Trunk::Hair4));
    let away = chest.matrix3 * tail.flat;
    let mut end = slide(end_still, away, root, end_still - root_still);

    let turn = shortest(end_still - root_still, end - root);
    let along = turn_and_place(turn, root_still, root);
    moves[Trunk::Hair1] = along * hair1;
    moves[Trunk::Hair2] = along * hair2;
    moves[Trunk::Hair3] = along * hair3;

    // A head that tilts back lowers the root, and the middle of the tail with it. The second joint must not dip below
    // where it lies in the loop: the bone above it turns up, and the two below it bring the end back to the plane.
    let second_still = hair2.transform_point3(joint(Trunk::Hair2));
    let second = moves[Trunk::Hair2].transform_point3(joint(Trunk::Hair2));
    let dip = ramp((second_still - second).dot(away), 0.001);
    if dip > 0.0 {
        let bone = second - root;
        let level = bone.dot(away);
        let (out, height) = ((bone - level * away).normalize(), level + dip);
        let reach = (bone.length_squared() - height * height).max(0.0).sqrt();
        let raised = root + height * away + reach * out;
        let end_now = slide(end, away, raised, end_still - second_still);

        let up = turn_about(shortest(bone, raised - root), root);
        let down = shortest(end - second, end_now - raised);
        let down = turn_and_place(down, second, raised);
        moves[Trunk::Hair1] = up * moves[Trunk::Hair1];
        moves[Trunk::Hair2] = down * moves[Trunk::Hair2];
        moves[Trunk::Hair3] = down * moves[Trunk::Hair3];
        end = end_now;
    }
    moves[Trunk::Hair4] = turn_and_place(DMat3::IDENTITY, end_still, end) * hair4;
}

/// Where the end of a piece of hair comes to lie on the back when its beginning is at `from`: in the plane through `end`
/// on which `away` stands, as far from `from` as `hair` is long, and as near to `end` as that allows.
fn slide(end: DVec3, away: DVec3, from: DVec3, hair: DVec3) -> DVec3 {
    let height = (from - end).dot(away);
    let foot = from - height * away; // the point of the plane under `from`
    let reach = (hair.length_squared() - height * height).max(0.0).sqrt();
    foot + reach * (end - foot).normalize()
}

/// The end of the tail lies on the back in the accepted ride and goes with it. Where head and back part further, by
/// more than 7 degrees and 16 mm, it stays with the hair.
pub(super) fn end(body: &Body, moves: &mut Moves) {
    let Some(tail) = &body.tail else { return };
    let joint = body.trunk[Trunk::Hair4 as usize];
    let hair = moves[Trunk::Hair4];
    for (end, back, rest) in [
        (Bone::Tail1, Trunk::Chest, &tail.chest),
        (Bone::Tail2, Trunk::Spine2, &tail.spine2),
    ] {
        // the part of the back as the last bone of the hair sees it now, against how it saw it in the accepted ride
        let now = hair.inverse() * moves[back] * rest.inverse();
        let (angle, way) = (
            rotation_vector(now.matrix3).length(),
            now.transform_point3(joint) - joint,
        );
        let far = way.length();
        let turn = part(
            now.matrix3,
            1.0 - after(angle, 7_f64.to_radians()) / angle.max(1e-9),
        );
        let place = joint + way * (1.0 - after(far, 0.016) / far.max(1e-9));
        moves[end] = hair * turn_and_place(turn, joint, place) * *rest;
    }
}
