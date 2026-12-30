//! The plan of a change: every start and every length, fixed when a pose is called for.

use super::Positions;
use super::route::{Move, Position, route};
use crate::geometry::ease;
use crate::hands::Place;
use crate::live::{Channel, Input, Model, Seed, effort_of};
use crate::{Side, Sides};
use serde::Serialize;

/// Seconds from the call to the first movement.
const REACT: f64 = 0.12;
/// Seconds from the last movement to the end of a change.
const REST: f64 = 0.08;
/// Degrees of its own crank at which a leg begins to lift the rider out of the saddle: 30 past the top.
const GO: f64 = 300.0;
/// Degrees of its own crank from which a hand is free to move out of the saddle: its leg comes up and pulls nothing on
/// the bar.
const FREE: f64 = 100.0;
/// Part of a stroke by which the second hand may be late: its leg still comes up when the hand has arrived. Else it would
/// have to wait for a whole turn if the first takes a little longer than a stroke.
const LATE: f64 = 0.25;
/// Below so many turns a minute nobody waits for a pedal.
const SLOW: f64 = 45.0;
/// Millimetres between two places on the bar below which no arm has to wait for the trunk.
const NEAR: f64 = 60.0;
/// Seconds by which the trunk is ahead of the hands when a rider comes up from the aero position. A hand on the hoods
/// beside a trunk that is still down has its arm folded and its wrist bent far towards the little finger.
const COMES_UP: f64 = 0.28;
/// Seconds that a hand takes to shift in the bend of the drops.
const SHIFT: f64 = 0.30;
/// Seconds after which the second hand follows there.
const FOLLOWS: f64 = 0.15;

/// What of a change comes from the seed. Each has numbers of its own.
enum Chance {
    /// Whether the other hand leads for once.
    Leads = 0,
    /// The pause between the hands.
    Pause = 1,
    /// How far the rider slides when sitting down.
    Slides = 2,
    /// The pace of the first hand; that of the second is the next number.
    Pace = 3,
    /// How far the first hand stands off its usual way; the second has the next number.
    Aside = 5,
}

/// A stretch of ride time, seconds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Stretch {
    /// When it begins.
    pub start: f64,
    /// How long it is, above 0.
    pub length: f64,
}

impl Stretch {
    /// When it ends.
    pub fn end(self) -> f64 {
        self.start + self.length
    }

    /// How much of it has passed, from 0 to 1.
    pub fn passed(self, t: f64) -> f64 {
        ((t - self.start) / self.length).clamp(0.0, 1.0)
    }

    /// How far a movement is that begins and ends at rest, from 0 to 1.
    pub(super) fn eased(self, t: f64) -> f64 {
        ease(self.passed(t))
    }

    fn between(start: f64, end: f64) -> Self {
        Self {
            start,
            length: end - start,
        }
    }
}

/// Part of the way of the trunk in a step.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Part {
    /// When.
    pub time: Stretch,
    /// How much of the way.
    pub share: f64,
}

/// How the seat goes from the one pose to the other in a step.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Seat {
    /// With the trunk.
    Along,
    /// Out of the saddle, over its nose.
    Rises(Stretch),
    /// Down to the saddle, back first.
    Sits(Stretch),
}

/// The way of one hand from the place that it holds in one pose to that of another.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Way {
    /// The pose that it leaves.
    pub from: Position,
    /// The pose that it comes to.
    pub to: Position,
    /// When.
    pub time: Stretch,
    /// From when to when of this time, from 0 to 1, the wrist travels.
    pub goes: [f64; 2],
    /// Whether the hand stays on the bar and only shifts, with the fingers a little open.
    pub shifts: bool,
    /// How much it takes of the room that its path has for variety, from 0 to 1.
    pub aside: f64,
}

impl Way {
    /// How much of its way the wrist has gone, from 0 to 1, when so much of the time has passed.
    pub(super) fn along(&self, passed: f64) -> f64 {
        let [starts, ends] = self.goes;
        ease((passed - starts) / (ends - starts))
    }
}

/// How the rider settles after sitting down: ahead on the saddle, then back to where the pose has the seat.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Settle {
    /// When it comes.
    pub time: Stretch,
    /// How far, mm.
    pub far: f64,
}

impl Settle {
    /// Seconds in which it is given up again: over half a second after the change has ended, also after the quickest sit.
    const BACK: f64 = 0.65;

    fn back(self) -> Stretch {
        Stretch {
            start: self.time.end(),
            length: Self::BACK,
        }
    }

    /// How far the rider has slid, mm.
    pub(super) fn at(self, t: f64) -> f64 {
        self.far * self.time.eased(t) * (1.0 - self.back().eased(t))
    }

    fn is_under_way(self, t: f64) -> bool {
        self.time.start < t && t < self.back().end()
    }
}

/// One step of a change.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Step {
    /// The pose that it leads to.
    pub to: Position,
    /// When the first of it begins to move.
    pub begins: f64,
    /// When all of it has arrived.
    pub ends: f64,
    /// When another step may begin.
    next: f64,
    /// The way of the trunk.
    pub trunk: Vec<Part>,
    /// The way of the seat.
    pub seat: Seat,
    /// The ways of the hands, where they leave their place.
    pub hands: Option<Sides<Way>>,
    /// How the rider settles after sitting down.
    pub settles: Option<Settle>,
}

/// What goes on from one change into the next.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub(super) struct Left {
    /// How much room the small movements have.
    pub calm: f64,
    /// A rider who sat down just now is still settling.
    pub settles: Option<Settle>,
}

/// A change from pose to pose. A plan without steps is a rider who stays in a pose.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Plan {
    /// The pose that the rider has before.
    pub from: Position,
    /// The steps, one after the other.
    pub steps: Vec<Step>,
    /// When the pose was called for, seconds of ride time.
    pub begins: f64,
    /// When the rider has the new pose.
    pub ends: f64,
    pub(super) left: Left,
}

impl Plan {
    /// A rider who has been in this pose for ever.
    pub fn stay(position: Position) -> Self {
        Self {
            from: position,
            steps: Vec::new(),
            begins: f64::NEG_INFINITY,
            ends: f64::NEG_INFINITY,
            left: Left {
                calm: 1.0,
                settles: None,
            },
        }
    }

    /// The pose that it leads to.
    pub fn to(&self) -> Position {
        self.steps.last().map_or(self.from, |step| step.to)
    }

    /// The moment from which nothing of it waits for a stroke of the pedals any more: the last step begins then, or its
    /// second hand sets out if the rider stands and each hand goes with its leg. Until then the cadence should stay as it
    /// was at the call, because the plan counts on it.
    pub fn free_of_the_crank(&self) -> f64 {
        let Some(last) = self.steps.last() else {
            return self.ends;
        };
        let hands = last
            .hands
            .iter()
            .flat_map(|hands| [hands.right, hands.left]);
        let on_strokes = hands.filter(|way| !way.from.is_seated() && !way.to.is_seated());
        on_strokes
            .map(|way| way.time.start)
            .fold(last.begins, f64::max)
    }

    /// Whether anything of it has moved before this moment.
    pub(super) fn has_begun(&self, t: f64) -> bool {
        self.steps.first().is_some_and(|step| step.begins < t)
    }

    /// Leaves out the steps that have not begun at this moment: it ends in the pose to which the step under way leads.
    pub(super) fn cut(&mut self, t: f64) {
        self.steps.retain(|step| step.begins < t);
        self.ends = self
            .steps
            .last()
            .map_or(self.begins, |step| step.ends + REST);
    }

    /// What of it goes on at this moment, if another change begins then.
    pub(super) fn left(&self, t: f64) -> Left {
        Left {
            calm: self.calm(t),
            settles: self.settling().find(|settle| settle.is_under_way(t)),
        }
    }

    /// How the rider settles on the saddle, after the change before this one and after every sit of this one.
    pub(super) fn settling(&self) -> impl Iterator<Item = Settle> {
        let own = self.steps.iter().filter_map(|step| step.settles);
        self.left.settles.into_iter().chain(own)
    }

    /// How much room the small movements have, from 0 to 1. A rider who changes position does not shrug at the same
    /// time. A small movement under way fades with it and makes no jump.
    pub(super) fn calm(&self, t: f64) -> f64 {
        let over = |start, length| Stretch { start, length }.eased(t);
        self.left.calm * (1.0 - over(self.begins, 0.2)) + over(self.ends, 0.4)
    }
}

impl Positions {
    /// The change to another pose for a rider who has the pose `from` at the moment of the call.
    pub(super) fn plan(
        &self,
        model: &Model,
        seed: Seed,
        [from, to]: [Position; 2],
        call: &Input,
        left: Left,
    ) -> Plan {
        let maker = Maker::new(self, model, seed, call);
        let mut steps: Vec<Step> = Vec::new();
        let (mut at, mut here) = (call.seconds + REACT, from);
        for (what, there) in route(from, to) {
            let step = match what {
                Move::Grip => maker.grip(here, there, at),
                Move::Rise => maker.rise(here, there, at),
                Move::Sit => maker.sit(here, there, at),
                Move::Strokes => maker.strokes(here, there, at),
            };
            (at, here) = (step.next, there);
            steps.push(step);
        }
        Plan {
            from,
            begins: call.seconds,
            ends: steps.last().map_or(call.seconds, |step| step.ends + REST),
            steps,
            left,
        }
    }
}

/// Makes the steps of one change.
struct Maker<'a> {
    positions: &'a Positions,
    call: Input,
    seed: Seed,
    /// The slot of the call in the randomness: the same call gives the same change.
    slot: i64,
    /// Every length is multiplied by it: a hard effort makes a change quicker, an easy one slower.
    quick: f64,
    /// Seconds of half a turn of the crank.
    stroke: f64,
    /// The hand that leads, then the other.
    order: [Side; 2],
}

impl<'a> Maker<'a> {
    fn new(positions: &'a Positions, model: &Model, seed: Seed, call: &Input) -> Self {
        let slot = (8.0 * call.seconds).floor() as i64;
        // six riders of ten lead with the right hand, and in 22 % of their changes the other one leads
        let habit = seed.rand(Channel::Style.part(0), Channel::Change.part(0).into()) < 0.2;
        let usual = seed.chance(Channel::Change, slot, Chance::Leads as u32) < 0.78;
        Self {
            positions,
            call: *call,
            seed,
            slot,
            quick: 1.0 - 0.12 * effort_of(model, call.effort),
            stroke: 30.0 / call.cadence.clamp(SLOW, 120.0),
            order: if habit == usual {
                [Side::Right, Side::Left]
            } else {
                [Side::Left, Side::Right]
            },
        }
    }

    /// A number from 0 to 1.
    fn chance(&self, of: Chance) -> f64 {
        self.seed.chance(Channel::Change, self.slot, of as u32)
    }

    /// A number from -1 to 1 for one of the two hands.
    fn of_hand(&self, of: Chance, hand: usize) -> f64 {
        let part = of as u32 + hand as u32;
        self.seed.rand(Channel::Change.part(part), self.slot)
    }

    /// Seconds after a moment until a crank is at this angle of its own, degrees, and the side that is there first.
    fn until(&self, at: f64, angle: f64) -> (f64, Side) {
        let turns = self.call.turns + (at - self.call.seconds) * self.call.cadence / 60.0;
        let waits = Side::BOTH.map(|side| {
            let own = turns - angle / 360.0 - if side == Side::Left { 0.5 } else { 0.0 };
            let seconds = (own.ceil() - own) * 60.0 / self.call.cadence.max(SLOW);
            (seconds, side)
        });
        let [right, left] = waits;
        if left.0 < right.0 { left } else { right }
    }

    /// Seconds that a hand takes from the place of one pose to that of another.
    fn reach(&self, from: Position, to: Position) -> f64 {
        let far = self
            .positions
            .long(&self.way([from, to], 0, 0.0, 1.0, false));
        (0.40 + 0.0013 * far) * self.quick
    }

    /// The hands go to the new place one after the other, from `at` on. None where they stay.
    fn hands(&self, from: Position, to: Position, at: f64) -> Option<[Way; 2]> {
        let places = [from, to].map(|position| self.positions.of(position).place);
        if places[0] == places[1] {
            return None;
        }
        let shifts = matches!(
            places,
            [Place::Drops, Place::Hooks] | [Place::Hooks, Place::Drops]
        );
        let usual = if shifts {
            SHIFT * self.quick
        } else {
            self.reach(from, to)
        };
        let way = |hand, start| self.way([from, to], hand, start, usual, shifts);
        let first = way(0, at);
        let second = if shifts {
            at + FOLLOWS * self.quick
        } else {
            // weight goes on a hand only after it has arrived
            first.time.end() + 0.05 + 0.10 * self.chance(Chance::Pause)
        };
        Some([first, way(1, second)])
    }

    /// The way of the first hand or of the second in about so many seconds.
    fn way(&self, ends: [Position; 2], hand: usize, start: f64, usual: f64, shifts: bool) -> Way {
        let [from, to] = ends;
        let mut way = Way {
            from,
            to,
            time: Stretch {
                start,
                length: usual * (1.0 + 0.08 * self.of_hand(Chance::Pace, hand)),
            },
            goes: self.positions.path(from, to).goes,
            shifts,
            aside: 0.5 + 0.5 * self.of_hand(Chance::Aside, hand),
        };
        way.time.length = way.time.length.max(self.positions.least(&way));
        way
    }

    /// The hands change over on the saddle, and the trunk goes with them.
    fn grip(&self, from: Position, to: Position, at: f64) -> Step {
        let quick = self.quick;
        let whole = |end| {
            let time = Stretch::between(at, end);
            vec![Part { time, share: 1.0 }]
        };
        let near = self.positions.apart(from, to) < NEAR;
        let comes_up = near && self.positions.of(from).place == Place::Aero;
        // the trunk begins, and the hand follows if it has to wait for it
        let first = self.positions.first[from as usize][to as usize];
        let start = match (near, comes_up) {
            (true, true) => at + COMES_UP * quick,
            (true, false) => at,
            _ => at + 0.06 * quick * first,
        };
        let (hands, trunk) = match self.hands(from, to, start) {
            None => (None, whole(at + 0.7 * quick)),
            Some(hands) if comes_up => {
                let second = hands[1].time;
                (Some(hands), whole(second.start + 0.7 * second.length))
            }
            Some(hands) if near => (Some(hands), whole(hands[1].time.end() + 0.10 * quick)),
            Some(hands) => {
                let end = hands[1].time.end() + 0.12 * quick;
                (
                    Some(hands),
                    in_turns(at, hands.map(|hand| hand.time), end, first),
                )
            }
        };
        let ends = trunk.last().expect("the trunk moves").time.end();
        self.step(to, trunk, Seat::Along, hands, ends - 0.10)
    }

    /// The rider gets up on the leg that goes down.
    fn rise(&self, from: Position, to: Position, at: f64) -> Step {
        let time = Stretch {
            start: self.stroke_after(at),
            length: (1.35 * self.stroke).clamp(0.5, 0.9) * self.quick,
        };
        let trunk = vec![Part { time, share: 1.0 }];
        let hands = self.hands(from, to, time.start + 0.05);
        self.step(to, trunk, Seat::Rises(time), hands, time.end())
    }

    /// The rider sits down while a leg goes down, and settles.
    fn sit(&self, from: Position, to: Position, at: f64) -> Step {
        let time = Stretch {
            start: self.stroke_after(at),
            length: (1.6 * self.stroke).clamp(0.65, 1.0) * self.quick,
        };
        let trunk = vec![Part { time, share: 1.0 }];
        let hands = self.hands(from, to, time.start + 0.35 * time.length);
        let settles = Settle {
            time: Stretch {
                start: time.start,
                length: 0.8 * time.length,
            },
            far: 5.0 + 5.0 * self.chance(Chance::Slides),
        };
        Step {
            settles: Some(settles),
            ..self.step(
                to,
                trunk,
                Seat::Sits(time),
                hands,
                time.start + 0.85 * time.length,
            )
        }
    }

    /// When a leg begins to lift the rider.
    fn stroke_after(&self, at: f64) -> f64 {
        if self.call.cadence < SLOW {
            at
        } else {
            at + self.until(at, GO).0
        }
    }

    /// Out of the saddle each hand goes while its own leg comes up and pulls nothing on the bar.
    fn strokes(&self, from: Position, to: Position, at: f64) -> Step {
        let lead = 0.12 * self.quick; // the trunk is this much ahead of the first hand, and arrives as much after the second
        let (wait, side) = self.until(at + lead, FREE);
        let way = |hand, start, usual| self.way([from, to], hand, start, usual, false);
        // the other leg comes up half a turn later, and again after every whole turn
        let turns = |way: &Way| {
            let strokes = way.time.length / self.stroke;
            ((strokes - 1.0 - LATE) / 2.0).ceil().max(0.0)
        };
        let usual = self.reach(from, to);
        let quick = usual.min(0.92 * self.stroke);
        // a hand makes haste only if that lets the other one go in the next stroke
        let usual = if turns(&way(0, at, quick)) > 0.0 {
            usual
        } else {
            quick
        };
        let first = way(0, at + lead + wait, usual);
        let comes_up = first.time.start + (1.0 + 2.0 * turns(&first)) * self.stroke;
        let start = comes_up.max(first.time.end());
        let hands = [first, way(1, start, usual)];
        let end = hands[1].time.end() + lead;
        let share = self.positions.first[from as usize][to as usize];
        let times = hands.map(|way| way.time);
        let trunk = in_turns(first.time.start - lead, times, end, share);
        let maker = Maker {
            order: if side == Side::Right {
                [Side::Right, Side::Left]
            } else {
                [Side::Left, Side::Right]
            },
            ..*self
        };
        maker.step(to, trunk, Seat::Along, Some(hands), end)
    }

    /// A step with all that follows from its movements. `next`: when another may begin, if the hands have arrived.
    fn step(
        &self,
        to: Position,
        trunk: Vec<Part>,
        seat: Seat,
        hands: Option<[Way; 2]>,
        next: f64,
    ) -> Step {
        let hands_go = hands.iter().flatten().map(|way| way.time);
        let landed = hands_go.clone().map(Stretch::end).fold(next, f64::max);
        let moves = trunk.iter().filter(|part| part.share > 0.0);
        let starts = moves.map(|part| part.time).chain(hands_go);
        let settled = trunk.iter().map(|part| part.time.end());
        Step {
            to,
            begins: starts.map(|time| time.start).fold(f64::INFINITY, f64::min),
            ends: settled.fold(landed, f64::max),
            next: landed,
            trunk,
            seat,
            hands: hands.map(|[first, second]| match self.order[0] {
                Side::Right => Sides {
                    right: first,
                    left: second,
                },
                Side::Left => Sides {
                    right: second,
                    left: first,
                },
            }),
            settles: None,
        }
    }
}

/// The way of the trunk in two parts, one with each hand: a share of it from `at` until the first hand has gone 80 % of
/// its way, the rest from 22 % of the way of the second hand until `end`.
fn in_turns(at: f64, hands: [Stretch; 2], end: f64, share: f64) -> Vec<Part> {
    let [first, second] = hands;
    vec![
        Part {
            time: Stretch::between(at, first.start + 0.80 * first.length),
            share,
        },
        Part {
            time: Stretch::between(second.start + 0.22 * second.length, end),
            share: 1.0 - share,
        },
    ]
}
