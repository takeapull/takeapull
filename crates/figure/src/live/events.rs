//! Small movements: now and then the rider looks about, moves on the saddle, rolls the shoulders, eases an elbow or sits
//! up.
//!
//! Each kind has slots of a fixed length in time. A slot has its movement or not, by a number that the hash gives it;
//! where in the slot it begins, how large it is and how long it lasts come from further numbers of the same slot. All
//! rise and fall with [`ease`], so none has a start or an end that shows as a corner.

use super::model::{Creep, Look, Rest, Shrug, SitUp, Span};
use super::noise::{Channel, Seed};
use crate::geometry::ease;
use crate::{Angles, Collar, Side, Sides};

/// Up from 0 to 1 in `rise` seconds, there for `hold`, back in `fall`; `x` is the time since it began.
fn bump(x: f64, rise: f64, hold: f64, fall: f64) -> f64 {
    if x <= 0.0 || x >= rise + hold + fall {
        0.0
    } else if x < rise {
        ease(x / rise)
    } else if x < rise + hold {
        1.0
    } else {
        1.0 - ease((x - rise - hold) / fall)
    }
}

/// One slot of a kind of movement at a moment.
struct Slot {
    seed: Seed,
    channel: Channel,
    index: i64,
    /// Seconds since the slot began.
    into: f64,
    /// How much of the movement is there, from 0 to 1. A slot has its movement when its number is well below `often`;
    /// so a slowly changing effort lets a movement grow or fade and never switches it.
    weight: f64,
}

impl Slot {
    /// None where the slot has no movement.
    fn at(seed: Seed, channel: Channel, t: f64, every: f64, often: f64) -> Option<Self> {
        let index = (t / every).floor();
        let number = seed.chance(channel, index as i64, 0);
        let weight = if often > 0.0 {
            ease((often - number) / (0.3 * often))
        } else {
            0.0
        };
        (weight != 0.0).then_some(Self {
            seed,
            channel,
            index: index as i64,
            into: t - index * every,
            weight,
        })
    }

    /// One of the numbers of the slot, from 0 to 1.
    fn number(&self, part: u32) -> f64 {
        self.seed.chance(self.channel, self.index, part)
    }

    fn pick(&self, span: Span, part: u32) -> f64 {
        span.at(self.number(part))
    }
}

/// The share of the way from an easy to a hard effort, for an effort `e` from -1 to 1.
pub(super) fn hardness(e: f64) -> f64 {
    (e + 1.0) / 2.0
}

/// A glance down to the bar and back, or a look to one side: how the head is turned for it, degrees. `often`: the share
/// of the pose.
pub(super) fn look(look: &Look, seed: Seed, t: f64, e: f64, often: f64) -> Angles {
    let often = often * look.often.at(hardness(e));
    let Some(slot) = Slot::at(seed, Channel::Look, t, look.every, often) else {
        return Angles::default();
    };
    let kind = slot.number(1);
    let down = kind < look.down_share;
    let size = slot.pick(if down { look.down } else { look.aside }, 2);
    let rise = look.quick[0] + look.quick[1] * size + 0.15 * slot.number(3);
    let hold = slot.pick(look.stays, 4);
    let start = slot.number(5) * (look.every - 2.2 * rise - hold);
    let turned = slot.weight * size * bump(slot.into - start, rise, hold, 1.2 * rise);
    if down {
        return Angles {
            pitch: turned,
            ..Angles::default()
        };
    }
    let way = if kind < (1.0 + look.down_share) / 2.0 {
        1.0
    } else {
        -1.0
    };
    Angles {
        roll: look.aside_tilts * way * turned,
        pitch: look.aside_dips * turned,
        yaw: way * turned,
    }
}

/// The rider creeps ahead on the saddle and then pushes back to where the pose has the seat: mm ahead of it.
pub(super) fn creep(creep: &Creep, seed: Seed, t: f64, e: f64) -> f64 {
    let often = creep.often.at(hardness(e));
    let Some(slot) = Slot::at(seed, Channel::Seat, t, creep.every, often) else {
        return 0.0;
    };
    let takes = slot.pick(creep.creep, 3);
    let x = slot.into - slot.number(2) * (creep.every - takes - creep.push);
    slot.weight * slot.pick(creep.far, 1) * ease(x / takes) * (1.0 - ease((x - takes) / creep.push))
}

/// The shoulders roll up and back and drop, both or one: how much further each goes up and ahead, degrees.
pub(super) fn shrug(shrug: &Shrug, seed: Seed, t: f64, e: f64) -> Sides<Collar> {
    let often = shrug.often.at(hardness(e));
    let Some(slot) = Slot::at(seed, Channel::Shoulders, t, shrug.every, often) else {
        return Sides::default();
    };
    let x = slot.into - slot.number(3) * (shrug.every - 4.0);
    let raised = shrug.up * bump(x, 0.45, 0.15, 0.6) - shrug.drop * bump(x - 0.9, 0.5, 0.8, 1.2);
    let rolled = Collar {
        up: slot.weight * raised,
        ahead: -slot.weight * shrug.back * bump(x - 0.3, 0.5, 0.3, 0.9),
    };
    let both = slot.number(1) < shrug.both;
    let one = if slot.number(2) < 0.5 {
        Side::Right
    } else {
        Side::Left
    };
    Sides::from_fn(|side| {
        if both || side == one {
            rolled
        } else {
            Collar::default()
        }
    })
}

/// One elbow gives for a while: how much more each bends, degrees.
pub(super) fn rest(rest: &Rest, seed: Seed, t: f64, e: f64) -> Sides<f64> {
    let often = rest.often.at(hardness(e));
    let mut more = Sides::default();
    if let Some(slot) = Slot::at(seed, Channel::Elbow, t, rest.every, often) {
        let (rise, hold, fall) = (0.9, slot.pick(rest.hold, 3), 1.2);
        let x = slot.into - slot.number(4) * (rest.every - rise - hold - fall);
        let side = if slot.number(1) < 0.5 {
            Side::Left
        } else {
            Side::Right
        };
        more[side] = slot.weight * slot.pick(rest.more, 2) * bump(x, rise, hold, fall);
    }
    more
}

/// The rider sits up for a moment on straighter arms and settles back, the hands where they are: 0 to 1.
pub(super) fn sit_up(up: &SitUp, seed: Seed, t: f64, e: f64) -> f64 {
    let often = up.often.at(hardness(e));
    let Some(slot) = Slot::at(seed, Channel::SitUp, t, up.every, often) else {
        return 0.0;
    };
    let hold = slot.pick(up.hold, 1);
    let x = slot.into - slot.number(2) * (up.every - up.rise - hold - up.fall);
    slot.weight * bump(x, up.rise, hold, up.fall)
}
