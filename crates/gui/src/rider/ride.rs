//! A rider on the bike: what goes on from frame to frame, a few numbers and the plan of a change of pose.
//!
//! The motion itself is `takeapull-figure`. Here it is given the cadence and the effort of a ride.
use super::looks::Shares;
use anyhow::Result;
use takeapull_figure::{
    Moves, Rider,
    change::{Position, Positions, Riding},
    data,
    live::{Input, Model, RideClock, Seed},
    solver,
};

/// Who rides.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum Who {
    #[default]
    Her,
    Him,
}

impl Who {
    #[cfg(test)]
    pub const BOTH: [Self; 2] = [Self::Her, Self::Him];

    /// The name in the data of the figure.
    const fn name(self) -> &'static str {
        data::RIDERS[self as usize]
    }

    /// Makes this rider move as nobody else does.
    const fn seed(self) -> Seed {
        match self {
            Self::Her => Seed(1905),
            Self::Him => Seed(1877),
        }
    }
}

/// Everything of a rider that does not change.
pub struct Cyclist {
    who: Who,
    rider: Rider,
    model: Model,
    positions: Positions,
}

impl Cyclist {
    pub fn load(who: Who) -> Result<Self> {
        let (rider, model) = (data::rider(who.name())?, data::model()?);
        let positions = data::positions(who.name(), &rider, &model)?;
        Ok(Self {
            who,
            rider,
            model,
            positions,
        })
    }
}

/// Where everything of the rider is at a moment.
pub struct Pose {
    /// Turns of the crank so far.
    pub turns: f64,
    /// Where every bone is.
    pub moves: Moves,
    pub looks: Shares,
}

/// Seconds in which the crank goes about two thirds of the way to another cadence: a wheel does not jump.
const SPINS: f64 = 1.0;
/// Turns a minute below 0 to which a crank runs down when nobody pedals, so that it comes to a stop and does not creep.
const STOPS: f64 = 10.;

/// A ride of one of the riders.
#[derive(Clone)]
pub struct Ride {
    clock: RideClock,
    riding: Riding,
    /// Cadence of the crank at this moment.
    crank: f64,
}

impl Ride {
    pub fn new(position: Position, cadence: f64, effort: f64) -> Self {
        Self {
            clock: RideClock::new(cadence, effort),
            riding: Riding::new(position),
            crank: cadence,
        }
    }

    /// The pose that the rider has or goes to.
    pub fn position(&self) -> Position {
        self.riding.to()
    }

    /// Whether the crank stands. Time then stands still for the rider too, so that nothing has to be drawn.
    pub fn rests(&self) -> bool {
        self.crank <= 0.
    }

    /// A pose is called for. `cyclist`: None while the rider is still being read; the pose is then there at once.
    pub fn call(&mut self, cyclist: Option<&Cyclist>, to: Position) {
        let now = self.input();
        match cyclist {
            Some(c) => self
                .riding
                .call(&c.positions, &c.model, c.who.seed(), to, &now),
            None => self.riding = Riding::new(to),
        }
    }

    /// The clock, with the cadence of the crank itself.
    fn input(&self) -> Input {
        Input {
            cadence: self.crank,
            ..self.clock.0
        }
    }

    /// Goes on by so many seconds with the cadence that was measured, turns a minute, and the power as a share of the
    /// threshold power.
    pub fn go_on(&mut self, cyclist: &Cyclist, seconds: f64, cadence: f64, effort: f64) {
        let to = if cadence > 0. { cadence } else { -STOPS };
        self.crank = (to + (self.crank - to) * (-seconds / SPINS).exp()).max(0.);
        if self.rests() {
            return;
        }
        self.clock.tick(&cyclist.model, seconds, self.crank, effort);
        let (positions, seed) = (&cyclist.positions, cyclist.who.seed());
        self.riding
            .go_on(positions, &cyclist.model, seed, &self.input());
    }

    /// The rider at this moment.
    pub fn pose(&self, cyclist: &Cyclist) -> Pose {
        let Cyclist {
            who,
            rider,
            model,
            positions,
        } = cyclist;
        let input = self.clock.0;
        let (now, state) = positions.frame(model, self.riding.plan(), who.seed(), &input);
        Pose {
            turns: input.turns,
            looks: Shares::new(&state, &now.hands),
            moves: solver::solve(&rider.body, &now),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use takeapull_figure::Trunk;

    const STEP: f64 = 1. / 60.;

    fn ride(cyclist: &Cyclist, ride: &mut Ride, seconds: f64, cadence: f64) {
        for _ in 0..(seconds / STEP).round() as u32 {
            ride.go_on(cyclist, STEP, cadence, 0.9);
        }
    }

    #[test]
    fn skin_and_shade_never_jump_while_the_pose_changes() {
        for who in Who::BOTH {
            let cyclist = Cyclist::load(who).unwrap();
            let mut own = Ride::new(Position::Hoods, 88., 0.8);
            ride(&cyclist, &mut own, 1., 88.);
            own.call(Some(&cyclist), Position::Drops);
            let mut last = own.pose(&cyclist).looks;
            for step in 0..3000 {
                own.go_on(&cyclist, 0.001, 88., 0.8);
                let looks = own.pose(&cyclist).looks;
                assert!((looks.whole() - 1.).abs() < 1e-5);
                let jump = looks.farthest(&last);
                // a hand that lets go has another skin within 75 ms at the quickest
                assert!(jump < 0.03, "{jump} after {step} ms");
                last = looks;
            }
            assert_eq!(own.position(), Position::Drops);
        }
    }

    #[test]
    fn a_crank_runs_down_and_then_the_rider_stands_still() {
        let cyclist = Cyclist::load(Who::Him).unwrap();
        let mut own = Ride::new(Position::Hoods, 90., 0.8);
        ride(&cyclist, &mut own, 1., 0.);
        assert!(!own.rests(), "a wheel does not stop at once");
        ride(&cyclist, &mut own, 2., 0.);
        assert!(own.rests());
        let head = |own: &Ride| own.pose(&cyclist).moves[Trunk::Head].translation;
        let before = head(&own);
        ride(&cyclist, &mut own, 1., 0.);
        assert_eq!(head(&own), before);
        ride(&cyclist, &mut own, 1., 90.);
        assert!(!own.rests() && head(&own) != before);
    }
}
