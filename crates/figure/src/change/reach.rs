//! A hand on its way from one place on the bar to another: where the wrist is, how the hand is turned and how far it is
//! open.

use super::paths::Path;
use super::plan::Way;
use super::state::HandAt;
use super::{Position, Positions};
use crate::Side;
use crate::geometry::middle;
use crate::hands::{Hand, Skins};
use glam::{DQuat, DVec3};

/// Metres a second and metres a second squared that a wrist reaches at most. A person at ease moves a hand by 20 cm with
/// about 1 m/s; these are for the hardest effort and the shortest strokes.
const QUICKEST: f64 = 1.5;
const HARDEST: f64 = 2.4 * 9.81;

impl Positions {
    /// A hand of a rider who changes poses.
    pub(super) fn hand(&self, side: Side, at: &HandAt) -> Hand {
        let position = match at {
            HandAt::Goes(way, passed) => return self.on_its_way(side, way, *passed),
            HandAt::Holds(position) => self.of(*position),
        };
        let (grip, mut skins) = (position.grip(side), Skins::default());
        skins.laid[position.place as usize] = 1.0;
        Hand {
            wrist: grip.wrist,
            turn: grip.turn,
            fingers: grip.fingers,
            skins,
        }
    }

    /// The way that the hands take between two poses which hold different places.
    pub(super) fn path(&self, from: Position, to: Position) -> &Path {
        let [from, to] = [from, to].map(|position| self.of(position).place);
        let path = self.paths.between(from, to);
        path.expect("`Positions::new` has seen a way for every step")
    }

    fn on_its_way(&self, side: Side, way: &Way, passed: f64) -> Hand {
        let ends = [way.from, way.to].map(|position| self.of(position));
        let grips = ends.map(|end| end.grip(side));
        let (path, along) = (self.path(way.from, way.to), way.along(passed));

        let (aside, turned) = path.off(side, along, way.aside);
        let wrist = grips[0].wrist.lerp(grips[1].wrist, along) + aside;
        let straight = [(grips[0].turn, 1.0 - along), (grips[1].turn, along)];
        let far = grips.map(|grip| 1000.0 * wrist.distance(grip.wrist));
        let laid = path.laid(along, far);
        let mut skins = Skins::default();
        for (end, laid) in ends.iter().zip(laid) {
            skins.laid[end.place as usize] += laid;
        }
        skins.open = 1.0 - laid[0] - laid[1];

        let bends = path.fingers(passed, along);
        let open = &self.open[side];
        let fingers = std::array::from_fn(|finger| {
            std::array::from_fn(|bone| {
                let turns = [
                    grips[0].fingers[finger][bone],
                    grips[1].fingers[finger][bone],
                    open[finger][bone],
                    DQuat::IDENTITY, // the fingers at rest are flat
                ];
                middle(turns.into_iter().zip(bends[finger][bone]))
            })
        });
        Hand {
            wrist,
            turn: turned * middle(straight.into_iter()).normalize(),
            fingers,
            skins,
        }
    }

    /// The places of the wrist on a way at even parts of its time.
    fn places(&self, way: &Way) -> Vec<DVec3> {
        const PARTS: u32 = 100;
        let passed = (0..=PARTS).map(|part| f64::from(part) / f64::from(PARTS));
        passed
            .map(|passed| self.on_its_way(Side::Right, way, passed).wrist)
            .collect()
    }

    /// Millimetres that a wrist goes on a way.
    pub(super) fn long(&self, way: &Way) -> f64 {
        let places = self.places(way);
        let steps = places.windows(2).map(|p| p[1].distance(p[0]));
        1000.0 * steps.sum::<f64>()
    }

    /// Seconds that a hand needs at least for a way, as long and as winding as it is.
    pub(super) fn least(&self, way: &Way) -> f64 {
        let places = self.places(way);
        let parts = (places.len() - 1) as f64;
        let most =
            |steps: &mut dyn Iterator<Item = DVec3>| steps.map(DVec3::length).fold(0.0, f64::max);
        let speed = most(&mut places.windows(2).map(|p| p[1] - p[0])) * parts;
        let push = most(&mut places.windows(3).map(|p| p[2] - 2.0 * p[1] + p[0])) * parts.powi(2);
        (speed / QUICKEST).max((push / HARDEST).sqrt())
    }

    /// Where a hand is on its way, as if it were the right one: so far both hands can be compared.
    pub(super) fn on_the_right(&self, at: &HandAt) -> DVec3 {
        let wrist = |position: &Position| self.of(*position).grip(Side::Right).wrist;
        match at {
            HandAt::Holds(position) => wrist(position),
            HandAt::Goes(way, passed) => wrist(&way.from).lerp(wrist(&way.to), way.along(*passed)),
        }
    }
}
