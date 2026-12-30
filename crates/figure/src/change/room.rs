//! How much of its way the trunk goes with the first hand, and how much with the second.
//!
//! From the hoods to the drops the trunk has to go first, or the first arm cannot reach. On the way back it has to wait
//! for the hand that is still below. In step with both hands an arm would be straight in between.

use super::plan::{Stretch, Way};
use super::state::{HandAt, between, flies};
use super::{Position, Positions, soften};
use crate::hands::Hands;
use crate::live::Model;
use crate::pose::Least;
use crate::{Body, Moment, Pose, Side, Sides, solver};

/// Degrees: no elbow less bent than the first, where the shoulder begins to run after the hand, none more than the second.
const STRAIGHT: f64 = 16.0;
const FOLDED: f64 = 70.5;

impl Positions {
    /// The share of its way that the trunk goes with the first hand: of some shares the one with which the elbows stay
    /// furthest from straight and from folded.
    pub(super) fn most_room(
        &self,
        body: &Body,
        model: &Model,
        from: Position,
        to: Position,
    ) -> f64 {
        const PARTS: u32 = 16;
        let mut best = ([f64::NEG_INFINITY; 2], 0.0);
        for part in 0..=PARTS {
            let first = f64::from(part) / f64::from(PARTS);
            // of two shares that leave as much room to a tenth of a degree, the one nearer to a half
            let room = (10.0 * self.room(body, model, [from, to], first)).round();
            let rank = [room, -(first - 0.5).abs()];
            if rank > best.0 {
                best = (rank, first);
            }
        }
        best.1
    }

    /// The least room of an elbow, degrees, at six moments: the first hand half way, nearly there and there, the second
    /// a quarter, a half and three quarters of its way. The last number is the crank, degrees. Out of the saddle, where
    /// the trunk sways with it, the hands are there at these angles (`Maker::strokes`); on the saddle any would do.
    fn room(&self, body: &Body, model: &Model, ends: [Position; 2], first: f64) -> f64 {
        let rest = 1.0 - first;
        let moments = [
            (0.7 * first, 0.5, 0.0, 180.0),
            (first, 0.75, 0.0, 225.0),
            (first, 1.0, 0.0, 265.0),
            (first, 1.0, 0.25, 320.0),
            (first + 0.2 * rest, 1.0, 0.5, 0.0),
            (first + 0.75 * rest, 1.0, 0.75, 45.0),
        ];
        let bends =
            moments
                .into_iter()
                .flat_map(|(trunk, right, left, crank): (f64, f64, f64, f64)| {
                    let crank = crank.to_radians();
                    let bend = self.bends(body, model, ends, trunk, Sides { right, left }, crank);
                    [bend.right, bend.left]
                });
        bends
            .map(|bend| (bend - STRAIGHT).min(FOLDED - bend))
            .fold(f64::INFINITY, f64::min)
    }

    /// The bend of both elbows, degrees, at an angle of the crank in the loop, while trunk and hands are somewhere between
    /// two poses.
    fn bends(
        &self,
        body: &Body,
        model: &Model,
        [from, to]: [Position; 2],
        trunk: f64,
        passed: Sides<f64>,
        crank: f64,
    ) -> Sides<f64> {
        let mut shares = [0.0; Position::COUNT];
        shares[from as usize] = 1.0 - trunk;
        shares[to as usize] = trunk;
        let pose = Pose::without_hands(self.sharing(&shares, |known| &known.pose));
        let way = Way {
            from,
            to,
            time: Stretch {
                start: 0.0,
                length: 1.0,
            },
            goes: self.path(from, to).goes,
            shifts: false,
            aside: 0.0,
        };
        let hand = |side: Side| {
            let at = match passed[side] {
                0.0 => HandAt::Holds(from),
                1.0 => HandAt::Holds(to),
                passed => HandAt::Goes(way, passed),
            };
            self.hand(side, &at)
        };
        let mut now = Moment {
            hands: Hands::Each(Sides::from_fn(hand)),
            ..pose.at(crank)
        };
        if let Some(firm) = &mut now.firm {
            firm.least = Some(Sides::from_fn(|_| Least {
                at: model.limbs.arm_least,
                soft: model.limbs.arm_soft,
            }));
        }
        let along = Sides::from_fn(|side| way.along(passed[side]));
        let between = Sides::from_fn(|side| between(trunk, along[side]));
        let flies = Sides::from_fn(|side| flies(along[side]));
        soften(&mut now, 1.0, &between, &flies);
        let moves = solver::solve(body, &now);
        Sides::from_fn(|side| body.elbow_bend(&moves, side))
    }
}
