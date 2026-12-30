//! Wires: from a sensor on the rider or the machine to its value, with dots that run along.
use crate::path::{Path, Piece};
use glam::{Vec2, vec2};
use std::f32::consts::FRAC_PI_2;

/// Where the wires run, from `ui/layout.slint`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ways {
    pub left: f32,
    pub right: f32,
    /// The heights of the line under the power, of the wire from the arm band and of the floor.
    pub power_level: f32,
    pub band_level: f32,
    pub floor: f32,
    /// Where they go up and down.
    pub power_shaft: f32,
    pub heart_shaft: f32,
    /// How far from the arm band its wire is on its level, however the arm moves.
    pub band_play: f32,
    /// Where a wire beside the line over the target leaves that.
    pub joint: f32,
    /// The radius of the bends, and that of the ring at a sensor.
    pub bend: f32,
    pub ring: f32,
}

impl Ways {
    /// The same for a machine that stands so much lower.
    pub fn lower(self, by: f32) -> Self {
        Self {
            power_level: self.power_level + by,
            band_level: self.band_level + by,
            floor: self.floor + by,
            ..self
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wire {
    path: Path,
    /// Where another line goes on with it straight to the number, that line ends here.
    ends: Option<Vec2>,
}

impl Wire {
    pub fn power(sensor: Vec2, ways: &Ways) -> Self {
        Self::round(
            &[
                sensor,
                vec2(ways.power_shaft, sensor.y),
                vec2(ways.power_shaft, ways.power_level),
                vec2(ways.left, ways.power_level),
            ],
            ways,
        )
    }

    /// The same `step` lower than its level. It comes onto that at the joint and ends there.
    pub fn off_target(sensor: Vec2, ways: &Ways, step: f32) -> Self {
        let lower = ways.power_level + step;
        let wire = Self::round(
            &[
                sensor,
                vec2(ways.power_shaft, sensor.y),
                vec2(ways.power_shaft, lower),
                vec2(ways.joint, lower),
                vec2(ways.joint, ways.power_level),
                // its corners have half of the way to the next one
                vec2(ways.joint - 2. * ways.bend, ways.power_level),
            ],
            ways,
        );
        Self {
            path: wire.path.part(0., wire.path.length() - ways.bend),
            ends: Some(vec2(ways.left, ways.power_level)),
        }
    }

    pub fn cadence(sensor: Vec2, ways: &Ways) -> Self {
        let corners = [
            sensor,
            vec2(sensor.x, ways.floor),
            vec2(ways.left, ways.floor),
        ];
        Self::round(&corners, ways)
    }

    pub fn heart(sensor: Vec2, ways: &Ways) -> Self {
        let level = ways.band_level;
        let begins = vec2(sensor.x + ways.band_play, level);
        let rest = Self::round(
            &[
                begins,
                vec2(ways.heart_shaft, level),
                vec2(ways.heart_shaft, ways.floor),
                vec2(ways.right, ways.floor),
            ],
            ways,
        );
        let ring = sensor + vec2(ways.ring, 0.);
        let mut pieces = vec![Piece::Line {
            from: sensor,
            to: ring,
        }];
        pieces.extend(sway(ring, begins, ways.bend));
        pieces.extend_from_slice(rest.path.pieces());
        Self {
            path: Path::new(pieces),
            ends: None,
        }
    }

    /// The part of the wire of the heart rate that stays where it is however the arm moves: from this upright on. None if
    /// the arm is too close to it.
    pub fn still(sensor: Vec2, from: f32, ways: &Ways) -> Option<Self> {
        let corners = [
            vec2(from, ways.band_level),
            vec2(ways.heart_shaft, ways.band_level),
            vec2(ways.heart_shaft, ways.floor),
            vec2(ways.right, ways.floor),
        ];
        (sensor.x + ways.band_play <= from).then(|| Self::round(&corners, ways))
    }

    /// This wire without its end, which is another one.
    pub fn without(&self, end: &Self) -> Self {
        let length = self.path.length() - end.path.length();
        Self {
            path: self.path.part(0., length),
            ends: None,
        }
    }

    fn round(corners: &[Vec2], ways: &Ways) -> Self {
        Self {
            path: Path::round(corners, ways.bend),
            ends: None,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The line that goes on from here to the number: where it begins and where it ends.
    fn rest(&self) -> Option<[Vec2; 2]> {
        Some([self.path.end()?, self.ends?])
    }

    /// From the sensor to the number.
    pub fn length(&self) -> f32 {
        let rest = self.rest().map_or(0., |[from, to]| from.distance(to));
        self.path.length() + rest
    }

    /// The place from which it is so far to the number. Nothing is before the sensor.
    pub fn before_end(&self, way: f32) -> Vec2 {
        let rest = self.rest().map(|own| (own, own[0].distance(own[1])));
        match rest {
            Some(([from, to], length)) if way < length => to.lerp(from, way / length),
            _ => self.path.at((self.length() - way).max(0.)),
        }
    }
}

/// From one height to another as softly as there is room: two equal arcs, level at both ends. If it is steeper than that,
/// down or up an upright with bends.
fn sway(from: Vec2, to: Vec2, bend: f32) -> Vec<Piece> {
    let half = (to - from) / 2.;
    let down = half.y.signum();
    let turn = 2. * (half.y.abs() / half.x).atan();
    if half.y.abs() < 0.02 {
        return vec![Piece::Line { from, to }];
    }
    if turn >= FRAC_PI_2 {
        let middle = from.x + half.x;
        let corners = [from, vec2(middle, from.y), vec2(middle, to.y), to];
        return Path::round(&corners, bend).pieces().to_vec();
    }
    let radius = half.x / turn.sin();
    vec![
        Piece::Arc {
            centre: from + vec2(0., down * radius),
            radius,
            start: -down * FRAC_PI_2,
            sweep: down * turn,
        },
        Piece::Arc {
            centre: to - vec2(0., down * radius),
            radius,
            start: down * (FRAC_PI_2 + turn),
            sweep: -down * turn,
        },
    ]
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::path::check;

    pub const WAYS: Ways = Ways {
        left: 44.,
        right: 1556.,
        power_level: 228.,
        band_level: 228.,
        floor: 544.,
        power_shaft: 548.,
        heart_shaft: 1052.,
        band_play: 36.,
        joint: 400.,
        bend: 8.,
        ring: 10.,
    };
    const FLYWHEEL: Vec2 = vec2(676.1, 443.4);

    #[test]
    fn a_wire_goes_from_the_sensor_to_its_value() {
        let crank = vec2(780.9, 464.4);
        for (wire, sensor, end) in [
            (Wire::power(FLYWHEEL, &WAYS), FLYWHEEL, vec2(44., 228.)),
            (Wire::cadence(crank, &WAYS), crank, vec2(44., 544.)),
        ] {
            check::is_smooth(&wire.path);
            assert_eq!(wire.path.at(0.), sensor);
            assert!(wire.path.end().unwrap().distance(end) < 1e-2);
            assert!(check::radii(&wire.path).all(|radius| (radius - 8.).abs() < 1e-3));
        }
    }

    #[test]
    fn off_target_it_comes_onto_its_level_at_the_joint() {
        for step in [24., 15., 6., -1., -11., -24.] {
            let wire = Wire::off_target(FLYWHEEL, &WAYS, step);
            check::is_smooth(&wire.path);
            assert!(wire.path.end().unwrap().distance(vec2(392., 228.)) < 0.1);
        }
    }

    #[test]
    fn the_wire_from_the_arm_keeps_its_level_while_the_arm_moves() {
        for off in [-40., -18., -3., -0.01, 0., 0.5, 4., 13., 26., 60.] {
            let sensor = vec2(836.4 - off, 228. + off);
            let wire = Wire::heart(sensor, &WAYS);
            check::is_smooth(&wire.path);
            assert_eq!(wire.path.at(0.), sensor);
            assert!(wire.path.end().unwrap().distance(vec2(1556., 544.)) < 1e-2);
            // from a short way beside the ring on
            let length = wire.length();
            let far = (0..1000).map(|i| wire.path.at(length * i as f32 / 1000.));
            let mut level = far.filter(|at| at.x > sensor.x + 36.1 && at.x < 1043.9);
            assert!(level.all(|at| (at.y - 228.).abs() < 1e-2));
        }
    }

    #[test]
    fn the_end_of_the_wire_from_the_arm_does_not_move_with_it() {
        let still = |x| Wire::still(vec2(x, 230.), 1036., &WAYS);
        let ends = [830., 850., 990.].map(|x| still(x).unwrap());
        assert_eq!(ends[0], ends[2]);
        // the arm is too close
        assert!(still(1010.).is_none());
        for x in [830., 990.] {
            let whole = Wire::heart(vec2(x, 230.), &WAYS);
            let moves = whole.without(&ends[0]);
            let joint = moves.path().end().unwrap();
            assert!(
                joint.distance(vec2(1036., WAYS.band_level)) < 0.01,
                "{joint}"
            );
        }
    }
}
