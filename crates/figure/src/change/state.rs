//! How far a change is at a moment.

use super::plan::{Plan, Seat, Step, Way};
use super::route::Position;
use crate::geometry::ease;
use crate::{Side, Sides};
use std::f64::consts::PI;

/// Degrees by which the elbow of a hand on its way swings out.
const SWING: f64 = 5.0;
/// Degrees by which an elbow goes out while the trunk has gone its whole way and the hand none of its own, or the other
/// way round.
const ASIDE: f64 = 5.0;
/// The same on a way to the tops or from them. They lie right over the knees: with the trunk down and a hand there, the
/// forearm would come down on the knee that comes up.
const OVER_THE_KNEE: f64 = 40.0;

/// Shares of the poses by [`Position`], which add up to 1.
pub type Shares = [f64; Position::COUNT];

/// A change at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    /// Shares of the poses for the trunk and the limbs.
    pub trunk: Shares,
    /// For the place of the seat ahead.
    pub ahead: Shares,
    /// For its height.
    pub up: Shares,
    /// Where each hand is.
    pub hands: Sides<HandAt>,
    /// How far each elbow goes out, degrees.
    pub out: Sides<f64>,
    /// How far each arm is from both poses, 0 in a pose and 1 where trunk and hand are most apart.
    pub between: Sides<f64>,
    /// How far each hand is up in the air, 0 on the bar and 1 half way.
    pub flies: Sides<f64>,
    /// How far the rider has slid ahead on the saddle after sitting down, mm.
    pub settle: f64,
    /// How much room the small movements have, from 0 to 1.
    pub calm: f64,
}

/// Where a hand is during a change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HandAt {
    /// It holds the bar as in this pose.
    Holds(Position),
    /// It is on its way, of whose time so much has passed, more than 0 and less than 1.
    Goes(Way, f64),
}

impl Plan {
    /// Where everything is at a moment of the ride, seconds.
    pub fn state(&self, t: f64) -> State {
        let mut whole = [0.0; Position::COUNT];
        whole[self.from as usize] = 1.0;
        let (mut trunk, mut ahead, mut up) = (whole, whole, whole);
        for step in &self.steps {
            let done = step.done(t);
            let (far, high) = match step.seat {
                Seat::Along => (done, done),
                // up and ahead at once, the height a little sooner: the hips clear the nose of the saddle
                Seat::Rises(time) => {
                    let u = (t - time.start) / time.length;
                    (ease((u - 0.08) / 0.92), ease(u / 0.80))
                }
                // back first, then down, and the last of the way slowly
                Seat::Sits(time) => {
                    let u = (t - time.start) / time.length;
                    let down = 1.0 - ((u - 0.12) / 0.88).clamp(0.0, 1.0);
                    (ease(u / 0.80), ease(1.0 - down.powf(1.8)))
                }
            };
            go_on(&mut trunk, step.to, done);
            go_on(&mut ahead, step.to, far);
            go_on(&mut up, step.to, high);
        }
        State {
            trunk,
            ahead,
            up,
            hands: Sides::from_fn(|side| self.hand(side, t)),
            out: Sides::from_fn(|side| self.out(side, t)),
            between: Sides::from_fn(|side| self.between(side, t)),
            flies: Sides::from_fn(|side| self.flies(side, t)),
            settle: self.settling().map(|settle| settle.at(t)).sum(),
            calm: self.calm(t),
        }
    }

    /// The ways of one hand, each with its step.
    fn ways(&self, side: Side) -> impl DoubleEndedIterator<Item = (&Step, Way)> {
        let ways = self.steps.iter();
        ways.filter_map(move |step| Some((step, step.hands?[side])))
    }

    fn hand(&self, side: Side, t: f64) -> HandAt {
        let last = self.ways(side).rfind(|(_, way)| way.time.start < t);
        match last {
            None => HandAt::Holds(self.from),
            Some((_, way)) if way.time.end() <= t => HandAt::Holds(way.to),
            Some((_, way)) => HandAt::Goes(way, way.time.passed(t)),
        }
    }

    fn between(&self, side: Side, t: f64) -> f64 {
        let in_a_pose = self.ways(side).map(|(step, way)| {
            let along = way.along(way.time.passed(t));
            1.0 - between(step.done(t), along)
        });
        1.0 - in_a_pose.product::<f64>()
    }

    fn flies(&self, side: Side, t: f64) -> f64 {
        let reaches = self.ways(side).filter(|(_, way)| !way.shifts);
        let flies = reaches.map(|(_, way)| flies(way.along(way.time.passed(t))));
        flies.sum()
    }

    /// How far an elbow goes out: with the hand in the air, and while trunk and hand are apart on their ways. Over all the
    /// ways of the hand, so that a chain makes no jump.
    fn out(&self, side: Side, t: f64) -> f64 {
        let reaches = self.ways(side).filter(|(_, way)| !way.shifts);
        let out = reaches.map(|(step, way)| {
            let along = way.along(way.time.passed(t));
            let over_the_knee = [way.from, way.to].contains(&Position::Recovery);
            let aside = if over_the_knee { OVER_THE_KNEE } else { ASIDE };
            SWING * flies(along) + aside * (step.done(t) - along).abs()
        });
        out.sum()
    }
}

/// How far a hand is up in the air, from 0 to 1, when it has gone so much of its way.
pub(super) fn flies(hand: f64) -> f64 {
    (PI * hand).sin().powi(2)
}

/// How far an arm is from both poses, from 0 to 1, when the trunk has gone so much of its way and the hand so much of its
/// own.
pub(super) fn between(trunk: f64, hand: f64) -> f64 {
    let together = (1.0 - (trunk - hand).powi(2)).powi(5); // half of it is gone when they are a third apart
    1.0 - together * (1.0 - flies(hand))
}

impl Step {
    /// How far the trunk is on its way in this step.
    fn done(&self, t: f64) -> f64 {
        let parts = self.trunk.iter();
        parts.map(|part| part.share * part.time.eased(t)).sum()
    }
}

/// Takes a share of what all poses have together to another pose.
fn go_on(shares: &mut Shares, to: Position, done: f64) {
    for share in shares.iter_mut() {
        *share *= 1.0 - done;
    }
    shares[to as usize] += done;
}
