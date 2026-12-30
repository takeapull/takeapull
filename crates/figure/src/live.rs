//! The riders alive: the pose of one moment, for the solver.
//!
//! A loop of one turn is a machine: every turn is the one before. [`frame`] gives the pose of one moment instead. It
//! takes the loop at the angle that the crank has now and adds what a living rider adds: no swing is as large or as
//! early as the last one, the level of every swing wanders, the rider breathes, and now and then there is a small
//! movement. In what comes out every number stands still; the solver does the rest as it does for a loop, so every
//! contact stays what it is.
//!
//! All randomness is [`Seed::noise`], a smooth curve through numbers that a hash makes. Nothing is kept between two
//! calls: the same seed and the same [`Input`] give the same pose on every machine.
//!
//! The trunk moves in the eleven signals that were measured on riders ([`Signal`]). Each has a mode: the movement of
//! pelvis, spine and neck that changes this signal by one and leaves alone what a rider keeps still while he does it.
//! On top of the loop a signal gets another size and timing of its swing in every turn, a swing of the rider's own, and
//! a level that wanders quickly and slowly.

mod events;
pub mod model;
mod noise;

pub use model::{Life, Model, Signal};
pub use noise::Seed;

use crate::geometry::{ease, ramp};
use crate::hands::Hands;
use crate::pose::{Firm, Hair, Least, Moment, Posture, Stands, Swell};
use crate::solver::GIVE;
use crate::{Collar, Mode, Phase, Pose, Side, Sides, Trunk};
use events::hardness;
use glam::DVec3;
pub(crate) use noise::Channel;
use std::f64::consts::TAU;

/// What the app gives for a frame: two sums, two smoothed numbers and the time.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Input {
    /// Seconds since the ride began.
    pub seconds: f64,
    /// Turns of the crank since then, with the fraction: the cadence added up. At 0 the right pedal is ahead.
    pub turns: f64,
    /// Breaths since then, with the fraction: [`breaths`] a minute added up.
    pub breaths: f64,
    /// Turns a minute, smoothed over a few seconds.
    pub cadence: f64,
    /// Power over threshold power, smoothed over some ten seconds: 0.55 is easy, 0.8 steady, 1.05 hard.
    pub effort: f64,
}

/// All that has to be kept from one frame to the next: two sums and two smoothed numbers, the input of the last frame.
/// A ride can be paused, wound back or begun in the middle: then the input is set to what it is there.
#[derive(Clone, Copy, Debug)]
pub struct RideClock(pub Input);

impl RideClock {
    /// Seconds in which the smoothed cadence goes about two thirds of the way to a new one.
    const CADENCE: f64 = 3.0;
    /// The same for the effort: a rider needs some time to feel it.
    const EFFORT: f64 = 10.0;

    /// Begins with a rider who already rides with this cadence, turns a minute, and this effort.
    pub fn new(cadence: f64, effort: f64) -> Self {
        Self(Input {
            cadence,
            effort,
            ..Input::default()
        })
    }

    /// The input for a frame so many seconds after the last one. `cadence` and `effort` are what the rider does in this
    /// time, as it was measured.
    pub fn tick(&mut self, model: &Model, seconds: f64, cadence: f64, effort: f64) -> Input {
        let now = &mut self.0;
        let near = |old: f64, new: f64, over: f64| new + (old - new) * (-seconds / over).exp();
        now.cadence = near(now.cadence, cadence, Self::CADENCE);
        now.effort = near(now.effort, effort, Self::EFFORT);
        now.seconds += seconds;
        now.turns += seconds * cadence / 60.0;
        now.breaths += seconds * breaths(model, now.effort) / 60.0;
        *now
    }
}

/// An effort from -1 (easy) over 0 (steady, as the riders were measured) to 1 (hard), smooth at both ends.
pub(crate) fn effort_of(model: &Model, effort: f64) -> f64 {
    let (easy, hard) = (model.effort.easy, model.effort.hard);
    2.0 * ease((effort - easy) / (hard - easy)) - 1.0
}

/// The effort that sets how often the small movements come and how far the head's own wander is held down: easier than
/// the effort itself by `shift`, but never easier than an easy one unless the effort itself is. Breath, swings and how
/// low trunk and head go follow the effort itself.
fn taste(model: &Model, effort: f64) -> f64 {
    let easy = model.effort.easy;
    if effort <= easy {
        effort
    } else {
        (effort - model.effort.shift).max(easy)
    }
}

/// Breaths a minute at this effort. The app adds them up into [`Input::breaths`].
pub fn breaths(model: &Model, effort: f64) -> f64 {
    model.breath.pace.at(hardness(effort_of(model, effort)))
}

/// Turns to add to an even turning of the cranks, so that the cadence wanders as it was measured. For films and tests;
/// the app has the real cadence of the rider.
pub fn wander(model: &Model, seed: Seed, seconds: f64) -> f64 {
    let wander = model.cadence_wander;
    wander.turns * seed.noise(Channel::Cadence.part(0), seconds / wander.over)
}

/// A frame of the living rider: the input, and the two efforts from -1 to 1 that follow from it.
#[derive(Clone, Copy)]
struct Now<'a> {
    model: &'a Model,
    life: &'a Life,
    pose: &'a Pose,
    seed: Seed,
    input: Input,
    /// The effort itself.
    e: f64,
    /// The effort of the small movements, see [`taste`].
    taste: f64,
}

/// The pose of this moment: every number stands still, and each side has its own.
///
/// `life` and `pose` are the numbers of the pose that the rider has now, or of a mix of poses ([`Model::life`],
/// [`Pose::mix`]); they change only when the shares of the poses do.
pub fn frame<'a>(
    model: &Model,
    life: &Life,
    pose: &'a Pose,
    seed: Seed,
    input: &Input,
) -> Moment<'a> {
    with_hands(model, life, pose, seed, input, Hands::Alike(&pose.hands))
}

/// The same with the hands where they are said to be, whatever the pose holds.
pub(crate) fn with_hands<'a>(
    model: &Model,
    life: &Life,
    pose: &Pose,
    seed: Seed,
    input: &Input,
    hands: Hands<'a>,
) -> Moment<'a> {
    let now = Now {
        model,
        life,
        pose,
        seed,
        input: *input,
        e: effort_of(model, input.effort),
        taste: effort_of(model, taste(model, input.effort)),
    };
    let upper = now.trunk();
    let crank = TAU * input.turns;
    let phase = Phase::new(crank);
    let limbs = Sides::from_fn(|side| now.limbs(side, crank, &upper));

    let in_loop = pose.posture(phase);
    let least = Least {
        at: model.limbs.arm_least,
        soft: model.limbs.arm_soft,
    };
    let stands = (life.stands.share > 0.0).then(|| Stands {
        share: life.stands.share,
        at: life.stands.at,
        power: life.stands.power,
        seat: in_loop.seat,
        pelvis: in_loop[Trunk::Pelvis],
        foot: Sides::from_fn(|side| pose.foot[side].at(phase.sides()[side])),
        mode: life.stands.mode,
    });
    let (ribs, belly) = (model.breath.ribs, model.breath.belly);
    Moment {
        crank,
        posture: upper.posture,
        foot: Sides::from_fn(|side| limbs[side].foot),
        knee: Sides::from_fn(|side| limbs[side].knee),
        elbow: pose.elbow,
        collar: Sides::from_fn(|side| limbs[side].collar),
        swivel: Sides::from_fn(|side| limbs[side].swivel),
        twist: pose.twist_at(phase.sides()),
        firm: pose.bend.map(|_| Firm {
            bend: Sides::from_fn(|side| limbs[side].bend),
            // sitting up, the shoulder blades slide on the ribs all the way that the chest asks
            give: pose.give.unwrap_or(1.0) * (1.0 + upper.up * (1.0 / GIVE - 1.0)),
            holds: Sides::from_fn(|_| 1.0),
            least: Some(Sides::from_fn(|_| least)),
        }),
        hands,
        stands,
        // where it lies on the back in the loop it stays
        hair: Hair::Lies(std::array::from_fn(|i| {
            in_loop.turns[Trunk::Neck as usize + i]
        })),
        // ribs and belly grow about the spine, ahead and to the side
        swell: Some(Swell {
            ribs: DVec3::new(ribs[0], ribs[1], 0.0) * upper.chest,
            belly: DVec3::new(belly[0], belly[1], 0.0) * upper.belly,
        }),
    }
}

/// The trunk at a moment, and what goes with it.
struct Upper {
    posture: Posture,
    /// How much more than in the loop the trunk bends the elbows, degrees.
    bend: Sides<f64>,
    /// How far the chest is filled.
    chest: f64,
    /// How far the belly is filled.
    belly: f64,
    /// How far the rider sits up, from 0 to 1.
    up: f64,
}

/// The numbers of one arm and one leg.
struct Limbs {
    foot: f64,
    knee: f64,
    collar: Collar,
    swivel: f64,
    bend: f64,
}

impl Now<'_> {
    /// How far chest and belly are filled, about 0 to 1 at a steady effort, more when it is hard.
    ///
    /// The pace wanders by a fraction of a breath from one breath to the next and by more over many breaths, so that it
    /// never stays in step with the cranks. No breath is as deep as the last, breathing in is quicker than breathing
    /// out, and the belly leads the chest.
    fn breathing(&self) -> (f64, f64) {
        let breath = &self.model.breath;
        let noise = |part, x| self.seed.noise(Channel::Breath.part(part), x);
        let count = self.input.breaths;
        let x = count
            + breath.wander * noise(0, count / breath.wander_over)
            + breath.drifts * noise(2, count / breath.drifts_over);
        let deep = breath.depth.at(hardness(self.e)) * (1.0 + breath.uneven * noise(1, x));
        let filled = |x: f64| {
            let p = TAU * (x - x.floor());
            0.5 - 0.5 * (p + breath.skew * (1.0 - p.cos())).cos()
        };
        let deep = deep * self.life.deep();
        (deep * filled(x), deep * filled(x + breath.belly_leads))
    }

    /// The wandering level of a signal: a quick part and a slow one. They stand for how far the level of one turn is
    /// from that of the next, and for how far it drifts over ten seconds.
    fn level(&self, signal: Signal) -> f64 {
        let [quick, slow] = self.life.signal(signal).level;
        let clock = &self.model.clock;
        let t = self.input.seconds;
        quick * self.seed.noise(channel(signal).part(0), t / clock.fast)
            + slow * self.seed.noise(channel(signal).part(1), t / clock.slow)
    }

    /// What each measured signal has more than the loop at this moment, in its own unit, degrees or mm.
    fn signals(&self) -> [f64; 11] {
        let Self {
            model,
            life,
            seed,
            input,
            ..
        } = self;
        let crank = TAU * input.turns;
        let x = input.turns / model.clock.swing;
        let [least, most] = life.cadence(model);
        let c = within(input.cadence, least, most, 3.0) - model.cadence[2];
        let common = [0, 1].map(|i| seed.noise(Channel::Shared.part(i), x));
        let (own, shared) = ((1.0 - model.shared).sqrt(), model.shared.sqrt());

        Signal::ALL.map(|signal| {
            let lively = life.signal(signal);
            let noise = |part| seed.noise(channel(signal).part(part), x);
            let [k1, k2] = lively.cadence;
            let style = seed.rand(Channel::Style.part(0), channel(signal).part(0).into());
            let size = (1.0 + k1 * c + k2 * c * c)
                * (1.0 + model.effort.sway * self.e)
                * (1.0 + model.style * style)
                * (1.0 + lively.spread[0] * (own * noise(2) + shared * common[0]));
            let late = lively.spread[1].to_radians() * (own * noise(3) + shared * common[1]);
            let calm = if signal.is_of_head() {
                1.0 - model.effort.head_still * self.taste
            } else {
                1.0
            };
            let then = Phase::new(crank - late);
            size * (lively.wave.at(then) + lively.own.at(then)) - lively.wave.at(Phase::new(crank))
                + calm * self.level(signal)
        })
    }

    /// The trunk at this moment: pelvis, spine, neck, head and hair, and what it asks of the elbows.
    fn trunk(&self) -> Upper {
        let Self {
            model,
            life,
            pose,
            seed,
            input,
            e,
            taste,
        } = *self;
        let (effort, sitting) = (&model.effort, &model.events.sit_up);
        let phase = Phase::new(TAU * input.turns);
        let (chest, belly) = self.breathing();
        let mut posture = pose.posture(phase);
        let mut bend = Sides::default();

        // What the signals have more, each through its mode. A pose is built for its home effort: there trunk and head
        // are where the pose has them, and the effort moves them from there. The head goes down with the trunk, by the
        // same share.
        // The elbows bend for a share of where the lean has wandered to, not for its swing within a turn: a rider does
        // not pump with the arms twice a turn, the seat rocks for that.
        let mut value = self.signals();
        let harder = (e - effort_of(model, life.home(model))).clamp(-1.0, 1.0) * life.low_share();
        let settled = life.elbows_take * self.level(Signal::Lean);
        value[Signal::Lean as usize] -= settled;
        value[Signal::HeadPitch as usize] += effort.head_low * harder;
        let mut tip = |posture: &mut Posture, mode: &Mode, by| {
            mode.tip(posture, by);
            mode.bend(&mut bend, by);
        };
        for (lively, by) in life.signals.iter().zip(value) {
            tip(&mut posture, &lively.mode, by);
        }
        let crept = events::creep(&model.events.seat, seed, input.seconds, taste);
        tip(&mut posture, &life.low, effort.lean_low * harder - settled);
        let small = life.small;
        tip(&mut posture, &life.seat, small * life.kinds.seat * crept);

        // Sitting up, the chest lifts, and the neck keeps the head where it was: it comes up below.
        let up = if life.kinds.sit_up == 0.0 {
            0.0
        } else {
            small * life.kinds.sit_up * events::sit_up(sitting, seed, input.seconds, e)
        };
        posture[Trunk::Chest].pitch -= sitting.up * up;
        posture[Trunk::Neck].pitch += 0.5 * sitting.up * up;
        posture[Trunk::Head].pitch += 0.5 * sitting.up * up;

        // Where the hands hold the bar: sitting up, the elbows open to nearly straight and the trunk comes up as far as
        // that lets it. And the elbows never open beyond the floor of the arm for the trunk, which stays as low as that
        // holds it: near straight an arm gains less reach for a degree than `low` says.
        if let (Some(loop_bend), Some(per)) = (pose.bend, life.bend_per_lean()) {
            let phases = phase.sides();
            let both = |side| loop_bend[side].at(phases[side]) + bend[side];
            let elbows = (both(Side::Right) + both(Side::Left)) / 2.0;
            let lower = ramp(model.limbs.arm_least - elbows, 3.0) / per
                - up * (elbows - sitting.straight).max(0.0) / per;
            life.low.tip(&mut posture, lower);
            life.low.bend(&mut bend, lower);
        }

        // The head looks about; breathing in lifts the chest, and the neck keeps the eyes where they were.
        let look = events::look(
            &model.events.look,
            seed,
            input.seconds,
            taste,
            life.kinds.look,
        );
        let pitch = small * look.pitch - sitting.up * up; // sitting up, the head comes up
        for (bone, share) in [
            (Trunk::Neck, model.neck.neck),
            (Trunk::Head, model.neck.head),
        ] {
            posture[bone].roll += share * (small * look.roll);
            posture[bone].pitch += share * pitch;
            posture[bone].yaw += share * (small * look.yaw);
        }
        for (bone, lifts) in model.breath.lifts.each() {
            posture[bone].pitch -= lifts * chest;
        }
        Upper {
            posture,
            bend,
            chest,
            belly,
            up,
        }
    }

    /// Foot, knee, collar bone and elbow of one side. Each side has its own numbers, so left and right are no mirror
    /// images in time.
    fn limbs(&self, side: Side, crank: f64, upper: &Upper) -> Limbs {
        let Self {
            model,
            life,
            pose,
            seed,
            input,
            taste,
            ..
        } = self;
        let (lively, t) = (&model.limbs, input.seconds);
        let (kinds, small, more) = (&life.kinds, life.small, &life.limbs);
        let crank = side.own_crank(crank);
        let phase = Phase::new(crank);
        // what this side of this rider always has, and what wanders slowly
        let own = |of: Channel, part| seed.rand(Channel::Style.part(0), of.part(part).into());
        let slow = |of: Channel| seed.noise(of.part(0), t / model.clock.slow);

        let (foot, channel) = (pose.foot[side], Channel::foot(side));
        let turn = |part| seed.noise(channel.part(part), input.turns / model.clock.swing);
        let size = 1.0 + more.foot * lively.foot_size * turn(1);
        let late = more.foot * lively.foot_late * turn(2) + lively.foot_side * own(channel, 1);
        let foot = foot.mean()
            + size * foot.swing(Phase::new(crank - late.to_radians()))
            + more.foot * lively.foot_level * slow(channel)
            + lively.foot_own * own(channel, 0);

        let channel = Channel::knee(side);
        let knee = pose.knee[side].at(phase)
            + more.knee * lively.knee_level * slow(channel)
            + lively.knee_own * own(channel, 0);

        let shrug = events::shrug(&model.events.shoulders, *seed, t, *taste)[side];
        let collar = Collar {
            up: pose.collar[side].up.at(phase)
                + model.breath.shoulders_lift * upper.chest
                + small * kinds.shoulders * shrug.up,
            // sitting up, the shoulders roll back
            ahead: pose.collar[side].ahead.at(phase) - model.events.sit_up.back * upper.up
                + small * kinds.shoulders * shrug.ahead,
        };

        let rest = small * kinds.elbow * events::rest(&model.events.elbow, *seed, t, *taste)[side];
        let channel = Channel::swivel(side);
        let swivel = pose.swivel.map_or(0.0, |swivel| swivel[side].at(phase))
            + lively.swivel_level * slow(channel)
            + lively.swivel_own * own(channel, 0)
            + lively.swivel_per_bend * rest;

        let channel = Channel::bend(side);
        let bend = pose.bend.map_or(0.0, |bend| {
            let asked = bend[side].at(phase)
                + upper.bend[side]
                + lively.bend_level * slow(channel)
                + lively.bend_own * own(channel, 0)
                + rest;
            lively.bend_least + within(asked - lively.bend_least, 0.0, 150.0, 1.5)
        });
        Limbs {
            foot,
            knee,
            collar,
            swivel,
            bend,
        }
    }
}

/// The channel of a signal: the first eleven belong to the signals in their order.
const fn channel(signal: Signal) -> Channel {
    match signal {
        Signal::PelvisRoll => Channel::PelvisRoll,
        Signal::PelvisPitch => Channel::PelvisPitch,
        Signal::PelvisYaw => Channel::PelvisYaw,
        Signal::PelvisSide => Channel::PelvisSide,
        Signal::ChestRoll => Channel::ChestRoll,
        Signal::ChestYaw => Channel::ChestYaw,
        Signal::Lean => Channel::Lean,
        Signal::HeadPitch => Channel::HeadPitch,
        Signal::HeadYaw => Channel::HeadYaw,
        Signal::HeadSide => Channel::HeadSide,
        Signal::HeadUp => Channel::HeadUp,
    }
}

/// `x` kept between two limits, with round corners of about the width `soft`.
fn within(x: f64, least: f64, most: f64, soft: f64) -> f64 {
    let rounded = |v: f64| {
        let v = v / soft;
        soft * (v.max(0.0) + (-v.abs()).exp().ln_1p())
    };
    least + rounded(x - least) - rounded(x - most)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model() -> Model {
        crate::data::model().unwrap()
    }

    #[test]
    fn a_ride_clock_does_not_depend_on_the_frame_rate() {
        let model = model();
        let ride = |frames: u32| {
            let mut clock = RideClock::new(80.0, 0.6);
            for _ in 0..12 * frames {
                clock.tick(&model, 1.0 / f64::from(frames), 100.0, 1.0);
            }
            clock.0
        };
        let (coarse, fine) = (ride(10), ride(120));
        assert!((coarse.turns - 20.0).abs() < 1e-9 && (fine.turns - 20.0).abs() < 1e-9);
        assert!((coarse.cadence - fine.cadence).abs() < 1e-9);
        assert!((coarse.effort - fine.effort).abs() < 1e-9);
        assert!((coarse.breaths - fine.breaths).abs() < 0.02);
        // twelve seconds on, the rider turns as fast as is asked and feels most of the effort
        assert!(coarse.cadence > 99.0 && (0.85..0.9).contains(&coarse.effort));
    }

    #[test]
    fn an_easy_effort_stays_easy() {
        let model = model();
        assert!(
            (effort_of(&model, 0.8)).abs() < 1e-12,
            "steady is in the middle"
        );
        assert_eq!(effort_of(&model, 0.3), -1.0);
        assert_eq!(effort_of(&model, 2.0), 1.0);
        assert_eq!(taste(&model, 0.4), 0.4);
        assert!(taste(&model, 0.8) <= 0.8);
        assert!(breaths(&model, 1.05) > breaths(&model, 0.55));
    }
}
