//! Turns, places and soft limits: the small tools of the solver and of the live model.

use glam::{DAffine3, DMat3, DQuat, DVec3};
use std::f64::consts::PI;

/// Turn and place: the point `at` goes to `to`.
pub fn turn_and_place(turn: DMat3, at: DVec3, to: DVec3) -> DAffine3 {
    DAffine3 {
        matrix3: turn,
        translation: to - turn * at,
    }
}

/// A turn about a point, which stays where it is.
pub fn turn_about(turn: DMat3, at: DVec3) -> DAffine3 {
    turn_and_place(turn, at, at)
}

/// A turn about an axis of any length, radians.
pub fn spin(axis: DVec3, angle: f64) -> DMat3 {
    DMat3::from_axis_angle(axis.normalize(), angle)
}

/// The smallest turn that takes one direction to another.
pub fn shortest(from: DVec3, to: DVec3) -> DMat3 {
    let (from, to) = (from.normalize(), to.normalize());
    let (axis, cos) = (from.cross(to), from.dot(to));
    if cos < -0.999999 {
        // opposite directions: half a turn about any axis across them
        let other = if from.z.abs() < 0.9 {
            DVec3::Z
        } else {
            DVec3::X
        };
        return spin(from.cross(other), PI);
    }
    let cross = DMat3::from_cols(
        DVec3::new(0.0, axis.z, -axis.y),
        DVec3::new(-axis.z, 0.0, axis.x),
        DVec3::new(axis.y, -axis.x, 0.0),
    );
    DMat3::IDENTITY + cross + cross * cross * (1.0 / (1.0 + cos))
}

/// Twice the sine of the angle of a turn, along its axis.
fn skew(turn: DMat3) -> DVec3 {
    DVec3::new(
        turn.y_axis.z - turn.z_axis.y,
        turn.z_axis.x - turn.x_axis.z,
        turn.x_axis.y - turn.y_axis.x,
    )
}

fn trace(turn: DMat3) -> f64 {
    turn.x_axis.x + turn.y_axis.y + turn.z_axis.z
}

/// A turn as its axis times its angle in radians, half a turn at most.
pub fn rotation_vector(turn: DMat3) -> DVec3 {
    let across = skew(turn) / 2.0;
    let (sin, cos) = (across.length(), (trace(turn) - 1.0) / 2.0);
    if sin >= 1e-9 {
        return across / sin * sin.atan2(cos);
    }
    if cos > 0.0 {
        return across; // no turn worth the name
    }
    // half a turn: the axis is in the diagonal, its signs in the row and the column of the largest part
    let diagonal = DVec3::new(turn.x_axis.x, turn.y_axis.y, turn.z_axis.z);
    let size = ((diagonal + 1.0) / 2.0).max(DVec3::ZERO).map(f64::sqrt);
    let largest = (0..3).fold(0, |a, b| if size[b] > size[a] { b } else { a });
    let signs = turn.row(largest) + turn.col(largest) + 1e-15;
    PI * signs.signum() * size
}

/// A share of a turn, about the same axis.
pub fn part(turn: DMat3, share: f64) -> DMat3 {
    let v = rotation_vector(turn);
    let angle = v.length();
    if angle < 1e-12 {
        DMat3::IDENTITY
    } else {
        spin(v, angle * share)
    }
}

/// The part of a turn that goes about an axis of length 1, radians.
pub fn twist(turn: DMat3, axis: DVec3) -> f64 {
    2.0 * skew(turn).dot(axis).atan2(1.0 + trace(turn))
}

/// A turn as a quaternion on the side of no turn (w is not below 0).
pub fn quaternion(turn: DMat3) -> DQuat {
    let v = rotation_vector(turn);
    let angle = v.length();
    let share = if angle > 1e-12 {
        (angle / 2.0).sin() / angle
    } else {
        0.5
    };
    let v = v * share;
    DQuat::from_xyzw(v.x, v.y, v.z, (angle / 2.0).cos())
}

/// The matrix of a quaternion of about length 1, as the data files have them.
pub fn matrix(turn: DQuat) -> DMat3 {
    DMat3::from_quat(turn.normalize())
}

/// Next to nothing for an angle smaller than `easy`, then all of what lies beyond it, without a kink. With
/// `easy` 0 all of it.
pub fn beyond(x: f64, easy: f64) -> f64 {
    if easy > 0.0 {
        x - easy * (x / easy).tanh()
    } else {
        x
    }
}

/// Exactly nothing up to `free`; beyond it soon all that is more.
pub fn after(x: f64, free: f64) -> f64 {
    after_softly(x, free, free)
}

/// The same with a start that is as soft as `soft` says, however much is free.
pub fn after_softly(x: f64, free: f64, soft: f64) -> f64 {
    let more = (x - free).max(0.0);
    more * more / (more + soft)
}

/// 0 up to `-width`, `x` from `width` on, and between the two a curve with continuous first and second change.
pub fn ramp(x: f64, width: f64) -> f64 {
    if x <= -width {
        0.0
    } else if x >= width {
        x
    } else {
        let u = (x + width) / (2.0 * width);
        2.0 * width * u.powi(4) * (u * (u - 3.0) + 2.5)
    }
}

/// From 0 to 1 with no first and no second change at both ends.
pub fn ease(u: f64) -> f64 {
    let u = u.clamp(0.0, 1.0);
    u * u * u * (u * (6.0 * u - 15.0) + 10.0)
}

/// The middle of several turns by their shares; of two it is a place on the way from one to the other. Its length is
/// not 1, [`matrix`] sees to that.
pub fn middle(turns: impl Iterator<Item = (DQuat, f64)> + Clone) -> DQuat {
    // a quaternion and its opposite are the same turn: all on the side of the one with the largest share
    let largest = turns.clone().reduce(|a, b| if b.1 > a.1 { b } else { a });
    let lead = largest.map_or(DQuat::IDENTITY, |(turn, _)| turn);
    let none = DQuat::from_xyzw(0.0, 0.0, 0.0, 0.0);
    turns.fold(none, |sum, (turn, share)| {
        sum + turn * if turn.dot(lead) >= 0.0 { share } else { -share }
    })
}

/// How far the ends of a limb of two bones are apart when its middle joint is bent by so many degrees.
pub fn reach(upper: f64, lower: f64, bend: f64) -> f64 {
    let cos = bend.to_radians().cos();
    (upper * upper + lower * lower + 2.0 * upper * lower * cos).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(a: DMat3, b: DMat3) -> bool {
        a.abs_diff_eq(b, 1e-12)
    }

    #[test]
    fn a_turn_and_its_vector_say_the_same() {
        for v in [
            DVec3::new(0.3, -0.2, 0.9),
            DVec3::new(-1.0, 2.0, 0.5),
            DVec3::new(1e-6, 0.0, 0.0),
        ] {
            let turn = spin(v, v.length());
            assert!(rotation_vector(turn).abs_diff_eq(v, 1e-12));
            assert!(same(matrix(quaternion(turn)), turn));
            assert!(same(part(turn, 0.5) * part(turn, 0.5), turn));
            assert!((twist(turn, v.normalize()) - v.length()).abs() < 1e-12);
        }
        assert_eq!(rotation_vector(DMat3::IDENTITY), DVec3::ZERO);
        // half a turn, where the skew part of the matrix is nothing
        let axis = DVec3::new(0.6, 0.0, -0.8);
        assert!(same(
            spin(rotation_vector(spin(axis, PI)), PI),
            spin(axis, PI)
        ));
    }

    #[test]
    fn the_shortest_turn_arrives_and_does_not_twist() {
        let (from, to) = (DVec3::new(1.0, 0.2, 0.0), DVec3::new(-0.4, 0.1, 2.0));
        let turn = shortest(from, to);
        assert!((turn * from.normalize()).abs_diff_eq(to.normalize(), 1e-12));
        let across = from.cross(to).normalize();
        assert!((turn * across).abs_diff_eq(across, 1e-12));
        for from in [DVec3::X, DVec3::Z] {
            assert!((shortest(from, -from) * from).abs_diff_eq(-from, 1e-12));
        }
    }

    #[test]
    fn soft_limits_have_no_step() {
        assert_eq!(after(0.05, 0.05), 0.0);
        assert!(after(10.0, 0.05) > 9.8);
        assert_eq!((ramp(-0.1, 0.1), ramp(0.1, 0.1)), (0.0, 0.1));
        assert!((ramp(0.1 - 1e-9, 0.1) - 0.1).abs() < 1e-8);
        assert_eq!(beyond(0.2, 0.0), 0.2);
        assert_eq!((ease(-1.0), ease(0.5), ease(2.0)), (0.0, 0.5, 1.0));
        assert!(beyond(0.01, 0.05).abs() < 2e-4);
    }
}
