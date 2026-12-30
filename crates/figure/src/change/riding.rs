//! What a call means for a rider who may be on the way to another pose already.

use super::plan::Plan;
use super::{Position, Positions};
use crate::live::{Input, Model, Seed};

/// What has to be kept of a rider who changes poses: the change under way, or the last one, and the pose that was called
/// for meanwhile. A later call replaces that.
#[derive(Clone, Debug)]
pub struct Riding {
    plan: Plan,
    waits: Option<Position>,
}

impl Riding {
    /// A rider in this pose.
    pub fn new(position: Position) -> Self {
        Self {
            plan: Plan::stay(position),
            waits: None,
        }
    }

    /// The change to draw.
    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    /// The pose that the rider will have in the end.
    pub fn to(&self) -> Position {
        self.waits.unwrap_or(self.plan.to())
    }

    /// Another pose is called for.
    ///
    /// A rider who has not moved yet makes up his mind anew. One who is on his way finishes the step under way, which
    /// brings him to a whole pose, and goes on from there: no pose is left half way, and the longest wait is one step.
    ///
    /// `now.cadence` has to be that of the crank itself at this moment, not the smoothed one that the living rider goes
    /// by: it says when the pedals will be where a movement waits for them.
    pub fn call(
        &mut self,
        positions: &Positions,
        model: &Model,
        seed: Seed,
        to: Position,
        now: &Input,
    ) {
        self.go_on(positions, model, seed, now);
        let t = now.seconds;
        let here = if t >= self.plan.ends {
            self.plan.to()
        } else if !self.plan.has_begun(t) {
            self.plan.from
        } else {
            if to != self.plan.to() {
                self.plan.cut(t);
            }
            self.waits = Some(to).filter(|&to| to != self.plan.to());
            return;
        };
        self.waits = None;
        self.plan = positions.plan(model, seed, [here, to], now, self.plan.left(t));
    }

    /// Begins the change that waits if its time has come: at the very end of the one before, whatever the frame rate.
    /// To be called with the input of every frame before it is drawn, and with the cadence as for [`Self::call`].
    pub fn go_on(&mut self, positions: &Positions, model: &Model, seed: Seed, now: &Input) {
        let begins = self.plan.ends;
        if now.seconds < begins {
            return;
        }
        if let Some(to) = self.waits.take() {
            let then = Input {
                seconds: begins,
                turns: now.turns - (now.seconds - begins) * now.cadence / 60.0,
                ..*now
            };
            let ends = [self.plan.to(), to];
            self.plan = positions.plan(model, seed, ends, &then, self.plan.left(begins));
        }
    }
}
