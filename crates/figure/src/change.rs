//! From one riding pose to another.
//!
//! A change is a [`Plan`] and a pure function of time. The plan is made once, when a pose is called for. It fixes every
//! start and every length from what is known then: the time, the turns of the crank, cadence, effort and the seed. After
//! that [`Plan::state`] says for any moment how far trunk, seat and hands are, and [`Positions::frame`] makes the pose of
//! that moment with the living rider on top. No frame needs the one before, so a change can be paused, run at any frame
//! rate and drawn out of order. The legs follow the real crank all the way.
//!
//! Every change is made of a few steps. On the saddle the hands go to the new place one after the other, and the trunk
//! goes with them. Between a pose out of the saddle and its twin, the seated pose with the hands at the same place, the
//! hips go over the nose of the saddle on a stroke of the pedals. All other changes are chains of these.
//!
//! [`Riding`] is what the app keeps of a rider who changes poses. It knows what another call during a change means.
//!
//! What was seen on riders and what is assumed is said in `docs/figure.md`.

mod paths;
mod plan;
mod reach;
mod riding;
mod room;
mod route;
mod state;

pub use paths::Paths;
pub use plan::{Part, Plan, Seat, Settle, Step, Stretch, Way};
pub use riding::Riding;
pub use route::Position;
pub use state::{HandAt, Shares, State};

use crate::hands::{Fingers, Grip, Hands, Place};
use crate::live::{self, Input, Life, Model, Seed, Signal};
use crate::{Error, Moment, Pose, Rider, Side, Sides};
use glam::DVec3;

/// How much less of its bend the arm of a hand in the air keeps. An arm that holds the bar keeps the bend of its pose, and
/// the shoulder blade takes nearly all that the trunk asks. A shoulder that ran after that bend while the hand flies would
/// slide 6 cm in a tenth of a second. So then blade and elbow share the way.
const FREE: f64 = 0.4;
/// Degrees by which the least bend of an elbow is more than that of the living rider: during the whole change, and once
/// more in between two poses, where the shoulders can be further from the hands than in either. The sliding that keeps an
/// arm bent is good to about 3 mm, which is all there is between 12 degrees and a straight arm.
const SOFT: [f64; 2] = [3.5, 4.5];
/// Millimetres of reach by which that sets in sooner in between, so that an arm that opens quickly does not stop at once.
const SOONER: f64 = 24.0;
/// Degrees by which the chest rolls for each mm that one hand is lower than the other: of a rider who sits, and how many
/// more of one who stands, whose hips go along.
const ROLLS: [f64; 2] = [0.035, 0.055];
/// Degrees by which it yaws for each mm that one hand is further ahead.
const YAWS: f64 = 0.020;

/// The riding poses of one rider, and what it takes to get from one to another. Made once, when the rider is loaded.
#[derive(Clone, Debug)]
pub struct Positions {
    /// By [`Position`].
    each: [Known; Position::COUNT],
    /// The fingers of a hand in the air.
    open: Sides<Fingers>,
    /// The ways of the hands between the places.
    paths: Paths,
    /// Share of its way that the trunk goes with the first hand, from pose to pose; see [`room`].
    first: [[f64; Position::COUNT]; Position::COUNT],
}

/// What is known of one pose.
#[derive(Clone, Debug)]
struct Known {
    pose: Pose,
    life: Life,
    /// What the hands hold.
    place: Place,
}

impl Known {
    fn grip(&self, side: Side) -> &Grip {
        &self.pose.hands[0].0.hands[side]
    }
}

impl Positions {
    /// `who`: the rider's name in the live model.
    ///
    /// # Errors
    ///
    /// If the rider or the model does not have one of the poses, if a pose holds anything but one place on the bar, or
    /// if there are no fingers for a hand in the air or no way for it between two places.
    pub fn new(rider: &Rider, model: &Model, paths: Paths, who: &str) -> Result<Self, Error> {
        let known = |position: &Position| {
            let name = position.name();
            let pose = rider.pose(name)?.clone();
            let place = match &pose.hands[..] {
                [(hold, _)] => hold.place(),
                _ => None,
            };
            let needs = || Error::new(format!("{name:?} needs its hands at one place on the bar"));
            Ok(Known {
                place: place.ok_or_else(needs)?,
                life: model.life(who, &[(name, 1.0)])?,
                pose,
            })
        };
        let each: Result<Vec<_>, Error> = Position::ALL.iter().map(known).collect();
        let open = rider.open;
        let mut positions = Self {
            each: each?.try_into().expect("one for each position"),
            open: open.ok_or_else(|| Error::new("a change needs the grip \"open\""))?,
            paths,
            first: [[1.0; Position::COUNT]; Position::COUNT],
        };
        for from in Position::ALL {
            for to in Position::ALL {
                positions.has_ways(from, to)?;
            }
        }
        for from in Position::ALL {
            for to in Position::ALL {
                if route::hands_take_turns(from, to) {
                    let first = positions.most_room(&rider.body, model, from, to);
                    positions.first[from as usize][to as usize] = first;
                }
            }
        }
        Ok(positions)
    }

    /// Whether there is a way for the hands in every step between two poses.
    fn has_ways(&self, from: Position, to: Position) -> Result<(), Error> {
        let mut place = self.of(from).place;
        for (_, step) in route::route(from, to) {
            let next = self.of(step).place;
            if next != place && self.paths.between(place, next).is_none() {
                let ends = [place, next].map(Place::name);
                return Err(Error::new(format!("no way of a hand from {ends:?}")));
            }
            place = next;
        }
        Ok(())
    }

    fn of(&self, position: Position) -> &Known {
        &self.each[position as usize]
    }

    /// Millimetres between the wrists of two poses.
    fn apart(&self, from: Position, to: Position) -> f64 {
        let [from, to] = [from, to].map(|position| self.of(position).grip(Side::Right).wrist);
        1000.0 * from.distance(to)
    }

    /// Those with a share of a thing that every pose has.
    fn sharing<'a, T: 'a>(
        &'a self,
        shares: &'a Shares,
        thing: impl Fn(&'a Known) -> &'a T + Copy,
    ) -> impl Iterator<Item = (&'a T, f64)> + Clone {
        let all = self.each.iter().zip(shares);
        all.filter(|(_, share)| **share > 0.0)
            .map(move |(known, share)| (thing(known), *share))
    }

    /// The numbers of the trunk and the limbs at a moment of a change. The hands are somewhere else.
    fn pose(&self, state: &State) -> Pose {
        let seat = |axis: usize, shares| {
            let poses = self.sharing(shares, |known| &known.pose);
            poses.map(|(pose, share)| pose.seat[axis] * share).sum()
        };
        let mut pose = Pose::without_hands(self.sharing(&state.trunk, |known| &known.pose));
        pose.seat[0] = seat(0, &state.ahead);
        pose.seat[2] = seat(2, &state.up);
        pose
    }

    /// The numbers of life at a moment of a change.
    fn life(&self, model: &Model, state: &State) -> Life {
        let mut life = Life::mix(self.sharing(&state.trunk, |known| &known.life), model);
        life.small = state.calm;
        life
    }

    /// The pose of this moment, alive, before, during and after a change, and how far the change is.
    pub fn frame(
        &self,
        model: &Model,
        plan: &Plan,
        seed: Seed,
        input: &Input,
    ) -> (Moment<'static>, State) {
        let state = plan.state(input.seconds);
        let (pose, life) = (self.pose(&state), self.life(model, &state));
        let hands = Sides::from_fn(|side| self.hand(side, &state.hands[side]));
        let mut now = live::with_hands(model, &life, &pose, seed, input, Hands::Each(hands));

        now.tip(&life.seat, state.settle);
        // the shoulders follow the hand that is lower or further ahead; neck and head take it back, so the eyes stay
        let reach: Sides<DVec3> = Sides::from_fn(|side| self.on_the_right(&state.hands[side]));
        let further = 1000.0 * (reach.right - reach.left);
        let mode = |signal| &life.signal(signal).mode;
        let rolls = ROLLS[0] + ROLLS[1] * life.stands.share;
        now.tip(mode(Signal::ChestRoll), -rolls * further.z);
        now.tip(mode(Signal::ChestYaw), YAWS * further.x);
        soften(&mut now, 1.0 - state.calm, &state.between, &state.flies);
        for side in Side::BOTH {
            now.swivel[side] -= state.out[side]; // less is out
        }
        (now, state)
    }
}

/// Softer elbows for a change, each from 0 to 1: `by` for the change as a whole, `between` for an arm in between two poses
/// and `flies` for one whose hand is in the air.
fn soften(now: &mut Moment<'_>, by: f64, between: &Sides<f64>, flies: &Sides<f64>) {
    let Some(firm) = &mut now.firm else { return };
    for side in Side::BOTH {
        firm.holds[side] -= FREE * flies[side];
        if let Some(least) = &mut firm.least {
            least[side].at += SOFT[0] * by + SOFT[1] * between[side];
            least[side].soft += SOONER * between[side];
        }
    }
}
