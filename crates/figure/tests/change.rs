//! What a change from pose to pose has to be. `limits.rs` measures how good it is.

mod common;

use common::{RIDERS, apart, model, paths, rider};
use takeapull_figure::change::{HandAt, Plan, Position, Positions, Riding, State};
use takeapull_figure::live::{Input, Model, Seed};
use takeapull_figure::take::Take;
use takeapull_figure::{Limb, Moves, Rider, Side, Trunk, solver};

use Position::{Aero, Climb, Drops, Hoods, Recovery, Standing};

/// One of the riders, on a road without hills: cadence and effort stay as they are.
struct Ride {
    who: &'static str,
    rider: Rider,
    model: Model,
    positions: Positions,
    seed: Seed,
    cadence: f64,
    effort: f64,
}

impl Ride {
    fn new(who: &'static str) -> Self {
        let (rider, model) = (rider(who), model());
        Self {
            who,
            positions: Positions::new(&rider, &model, paths(who), who).unwrap(),
            rider,
            model,
            seed: Seed(if who == "her" { 1905 } else { 1877 }),
            cadence: 88.0,
            effort: 0.8,
        }
    }

    fn at(&self, seconds: f64) -> Input {
        Input {
            seconds,
            turns: self.cadence / 60.0 * seconds,
            breaths: 0.55 * seconds,
            cadence: self.cadence,
            effort: self.effort,
        }
    }

    /// The first moment after 20 s at which the right pedal is so many turns past ahead.
    fn when(&self, turns: f64) -> f64 {
        let whole = (self.cadence / 60.0 * 20.0).floor();
        (whole + turns) * 60.0 / self.cadence
    }

    fn call(&self, riding: &mut Riding, to: Position, seconds: f64) {
        let now = self.at(seconds);
        riding.call(&self.positions, &self.model, self.seed, to, &now);
    }

    fn go_on(&self, riding: &mut Riding, seconds: f64) {
        let now = self.at(seconds);
        riding.go_on(&self.positions, &self.model, self.seed, &now);
    }

    /// A rider who has been in a pose for long and is called to another.
    fn change(&self, from: Position, to: Position, seconds: f64) -> Riding {
        let mut riding = Riding::new(from);
        self.call(&mut riding, to, seconds);
        riding
    }

    fn frame(&self, plan: &Plan, seconds: f64) -> (Moves, State) {
        let now = self.at(seconds);
        let (moment, state) = self.positions.frame(&self.model, plan, self.seed, &now);
        (solver::solve(&self.rider.body, &moment), state)
    }

    /// The rider who stays in a pose, as every other part of the crate has him.
    fn living(&self, position: Position, seconds: f64) -> Moves {
        let shares = [(position.name(), 1.0)];
        let take = Take::new(&self.rider, &self.model, self.who, &shares, self.seed);
        take.unwrap().frame(&self.at(seconds))
    }
}

/// Every change from one pose to another.
fn pairs() -> impl Iterator<Item = (Position, Position)> {
    let all = Position::ALL.into_iter();
    all.flat_map(|from| Position::ALL.map(|to| (from, to)))
        .filter(|(from, to)| from != to)
}

#[test]
fn before_and_after_a_change_the_rider_just_lives() {
    for who in RIDERS {
        let mut ride = Ride::new(who);
        for (from, to) in pairs() {
            for (cadence, effort) in [(66.0, 0.0), (110.0, 1.0)] {
                (ride.cadence, ride.effort) = (cadence, effort);
                let riding = ride.change(from, to, ride.when(0.3));
                let plan = riding.plan();
                assert_eq!((plan.from, plan.to()), (from, to));
                let same = |position, t| {
                    let (moves, _) = ride.frame(plan, t);
                    let off = apart(&ride.rider, &moves, &ride.living(position, t));
                    assert!(
                        off < 1e-12,
                        "{who}, {from:?} to {to:?}, {t:.2} s: {off:e} m"
                    );
                };
                same(from, plan.begins - 7.0);
                same(from, plan.begins);
                same(to, plan.ends + 0.5);
                same(to, plan.ends + 9.0);
            }
        }
    }
}

#[test]
fn a_moment_of_a_change_needs_no_other() {
    let ride = Ride::new("her");
    for (from, to) in [(Climb, Recovery), (Recovery, Climb), (Standing, Climb)] {
        let make = || ride.change(from, to, ride.when(0.3));
        let riding = make();
        let (plan, again) = (riding.plan(), make());
        assert_eq!(plan, again.plan(), "the same call gives the same change");

        let frames = 60;
        let time = |i: i32| plan.begins + f64::from(i) * (plan.ends - plan.begins) / 60.0;
        let forwards: Vec<_> = (0..=frames).map(|i| ride.frame(plan, time(i))).collect();
        for i in (0..=frames).rev().chain([17, 3, 41]) {
            let (moves, state) = ride.frame(again.plan(), time(i));
            let (was, state_was) = &forwards[i as usize];
            assert_eq!(state, *state_was);
            for bone in ride.rider.bones() {
                let bits = |moves: &Moves| moves[bone].to_cols_array().map(f64::to_bits);
                assert_eq!(bits(&moves), bits(was), "{bone} at {i}");
            }
        }
    }
}

#[test]
fn a_call_before_anything_has_moved_makes_up_the_mind_anew() {
    let ride = Ride::new("her");
    let call = ride.when(0.3);
    let mut riding = ride.change(Hoods, Drops, call);
    let first = riding.plan().steps[0].begins;
    let again = call + 0.5 * (first - call);
    ride.call(&mut riding, Aero, again);
    let plan = riding.plan();
    assert_eq!((plan.from, plan.to(), riding.to()), (Hoods, Aero, Aero));
    assert_eq!(plan.begins, again);
    // the small movements had begun to fade, and go on fading from there
    let calm = |riding: &Riding, t| riding.plan().state(t).calm;
    let before = calm(&ride.change(Hoods, Drops, call), again);
    assert!(before < 1.0);
    assert_eq!(calm(&riding, again), before);

    // back to the pose that the rider still has: nothing happens at all
    ride.call(&mut riding, Hoods, again + 0.01);
    assert_eq!((riding.to(), riding.plan().steps.len()), (Hoods, 0));
}

#[test]
fn a_call_on_the_way_waits_for_a_whole_pose() {
    let ride = Ride::new("him");
    let call = ride.when(0.3);

    // a change of one step goes to its end, and the next one begins there
    let mut riding = ride.change(Hoods, Drops, call);
    let whole = riding.plan().clone();
    let half = 0.5 * (whole.begins + whole.ends);
    ride.call(&mut riding, Standing, half);
    assert_eq!((riding.plan(), riding.to()), (&whole, Standing));
    ride.go_on(&mut riding, whole.ends - 1e-6);
    assert_eq!(riding.plan(), &whole);
    ride.go_on(&mut riding, whole.ends + 0.01);
    let next = riding.plan();
    assert_eq!((next.from, next.to()), (Drops, Standing));
    assert_eq!(next.begins, whole.ends);

    // a longer one ends with the step under way, and the steps after it are left out
    let mut riding = ride.change(Climb, Recovery, call);
    let chain = riding.plan().clone();
    assert_eq!(chain.steps.len(), 3);
    let sitting = 0.5 * (chain.steps[0].begins + chain.steps[0].ends);
    ride.call(&mut riding, Aero, sitting);
    let cut = riding.plan();
    assert_eq!((cut.to(), riding.to()), (Drops, Aero));
    assert_eq!(cut.steps[..], chain.steps[..1]);
    assert!(cut.steps[0].ends < cut.ends && cut.ends < chain.steps[1].ends);
    assert_eq!(ride.frame(cut, sitting).1, ride.frame(&chain, sitting).1);
}

#[test]
fn the_last_call_counts() {
    let ride = Ride::new("her");
    let call = ride.when(0.3);
    let mut riding = ride.change(Hoods, Drops, call);
    let whole = riding.plan().clone();
    let on_the_way = 0.5 * (whole.begins + whole.ends);
    for to in [Aero, Recovery, Hoods] {
        ride.call(&mut riding, to, on_the_way);
        assert_eq!(riding.to(), to);
    }
    // the pose that the rider is coming to already: nothing waits any more
    ride.call(&mut riding, Drops, on_the_way);
    assert_eq!(riding.to(), Drops);
    ride.go_on(&mut riding, whole.ends + 1.0);
    assert_eq!(riding.plan(), &whole);
}

#[test]
fn what_waits_begins_at_the_same_moment_at_any_frame_rate() {
    let ride = Ride::new("her");
    let call = ride.when(0.3);
    let drawn = |rate: f64| {
        let mut riding = ride.change(Hoods, Drops, call);
        ride.call(&mut riding, Recovery, call + 0.7);
        for i in 0..(3.0 * rate) as i32 {
            ride.go_on(&mut riding, call + 0.7 + f64::from(i) / rate);
        }
        riding.plan().clone()
    };
    let (slow, fast) = (drawn(7.0), drawn(144.0));
    assert_eq!((slow.from, slow.to()), (Drops, Recovery));
    assert_eq!(slow.begins, fast.begins);
    for (a, b) in slow.steps.iter().zip(&fast.steps) {
        assert!((a.begins - b.begins).abs() < 1e-9 && (a.ends - b.ends).abs() < 1e-9);
    }
}

/// Somebody who cannot make up his mind: calls at all moments, for poses at random. No joint may jump.
#[test]
fn calls_at_any_moment_never_make_a_jump() {
    const RATE: f64 = 60.0;
    for who in RIDERS {
        let mut ride = Ride::new(who);
        ride.cadence = 80.0;
        let mut riding = Riding::new(Hoods);
        let (mut next, mut calls, mut last) = (1.0, 0, None::<([_; 5], State)>);
        for i in 0..(150.0 * RATE) as i32 {
            let t = f64::from(i) / RATE;
            ride.go_on(&mut riding, t);
            if t >= next {
                let any = |part, ways: f64| (Seed(5).rand(part, calls) + 1.0) / 2.0 * ways;
                ride.call(&mut riding, Position::ALL[any(1, 6.0) as usize], t);
                next = t + 0.05 + any(2, 1.9);
                calls += 1;
            }
            let (moves, state) = ride.frame(riding.plan(), t);
            let at = |bone, rest| 1000.0 * moves[bone].transform_point3(rest);
            let body = &ride.rider.body;
            let trunk = |bone: Trunk| at(bone.into(), body.trunk[bone as usize]);
            let hand = |side: Side| at(Limb::Hand.on(side), body.arms[side].wrist);
            let now = [
                trunk(Trunk::Pelvis),
                trunk(Trunk::Chest),
                trunk(Trunk::Head),
                hand(Side::Right),
                hand(Side::Left),
            ];
            if let Some((was, before)) = last {
                let steps = std::array::from_fn::<_, 5, _>(|i| now[i].distance(was[i]));
                for step in steps {
                    assert!(step < 27.0, "{who}, {t:.2} s: a step of {step:.1} mm");
                }
                assert!((state.calm - before.calm).abs() < 0.2);
                assert!((state.settle - before.settle).abs() < 1.0);
            }
            for (_, share) in Position::ALL.iter().zip(state.trunk) {
                assert!((0.0..=1.0).contains(&share));
            }
            last = Some((now, state));
        }
        assert!(calls > 100);
    }
}

/// The hands go one after the other. Only in the bend of the drops both shift at once, and stay on the bar.
#[test]
fn one_hand_always_holds_the_bar() {
    for who in RIDERS {
        let ride = Ride::new(who);
        for (from, to) in pairs() {
            let riding = ride.change(from, to, ride.when(0.8));
            let plan = riding.plan();
            for i in 0..400 {
                let t = plan.begins + f64::from(i) / 60.0;
                let hands = plan.state(t).hands;
                let gone = |side| matches!(&hands[side], HandAt::Goes(way, _) if !way.shifts);
                assert!(
                    !(gone(Side::Right) && gone(Side::Left)),
                    "{who}, {from:?} to {to:?}: no hand on the bar"
                );
            }
        }
    }
}

/// In the drops the bar is a hand's length lower than on the hoods, and an arm that reaches down from a trunk that is up
/// would be straight. How much the trunk goes with each hand is found for each rider when he is loaded, so what is asked
/// here is only that most of it is down as long as a hand is.
#[test]
fn the_trunk_is_down_as_long_as_a_hand_is() {
    for who in RIDERS {
        let ride = Ride::new(who);
        let with_the_first_hand = |from, to| {
            let riding = ride.change(from, to, ride.when(0.3));
            riding.plan().steps[0].trunk[0].share
        };
        for (up, down) in [(Hoods, Drops), (Recovery, Hoods), (Standing, Climb)] {
            assert!(with_the_first_hand(up, down) > 0.6, "{who}, {up:?}");
            assert!(with_the_first_hand(down, up) < 0.4, "{who}, {down:?}");
        }
    }
}

/// A leg that goes down pulls on the bar with the hand of its side. So out of the saddle a hand leaves just after its own
/// pedal has come through the bottom, at any cadence.
#[test]
fn out_of_the_saddle_a_hand_leaves_while_its_leg_comes_up() {
    let mut ride = Ride::new("him");
    for cadence in [60.0, 66.0, 72.0, 78.0, 84.0, 90.0] {
        ride.cadence = cadence;
        for (from, to) in [(Standing, Climb), (Climb, Standing)] {
            for call in [0.05, 0.3, 0.55, 0.8] {
                let riding = ride.change(from, to, ride.when(call));
                let hands = riding.plan().steps[0].hands.unwrap();
                for side in Side::BOTH {
                    let half = if side == Side::Left { 0.5 } else { 0.0 };
                    let turns = ride.at(hands[side].time.start).turns + half;
                    let own = 360.0 * turns.fract();
                    assert!(
                        (99.9..145.1).contains(&own),
                        "{from:?} to {to:?}, {cadence} a minute: {side:?} leaves at {own:.0}"
                    );
                }
            }
        }
    }
}

/// A glance or a shrug that is under way when a pose is called for fades with the call. It once was switched off within a
/// frame, in two calls of a hundred: the head jumped by 13 mm.
#[test]
fn a_small_movement_under_way_fades() {
    for who in RIDERS {
        let ride = Ride::new(who);
        let head = |plan: &Plan, t: f64| {
            let rest = ride.rider.body.trunk[Trunk::Head as usize];
            1000.0 * ride.frame(plan, t).0[Trunk::Head].transform_point3(rest)
        };
        for i in 0..300 {
            let call = 5.0 + 0.71 * f64::from(i);
            let riding = ride.change(Hoods, Aero, call);
            let places: Vec<_> = (0..16)
                .map(|k| head(riding.plan(), call + f64::from(k) / 60.0))
                .collect();
            for p in places.windows(3) {
                let jerk = (p[2] - 2.0 * p[1] + p[0]).length();
                assert!(jerk < 3.0, "{who}, call at {call:.2} s: {jerk:.1} mm");
            }
        }
    }
}

/// Seconds that her changes take, each at the cadence of the pose she leaves: the middle of many calls at one place of
/// the turn, since a hand that is a little slower can miss the stroke and wait for the next. A tenth either way is left
/// for grips that still move.
#[test]
fn a_change_takes_as_long_as_it_should() {
    let to = [Hoods, Drops, Aero, Standing, Climb, Recovery];
    let long = [
        (Hoods, 88.0, [0.0, 1.89, 1.46, 0.94, 2.31, 1.70]),
        (Drops, 96.0, [1.81, 0.0, 1.89, 2.48, 0.91, 3.20]),
        (Aero, 92.0, [1.65, 1.92, 0.0, 2.23, 2.56, 3.13]),
        (Standing, 66.0, [1.29, 2.85, 2.41, 0.0, 1.67, 2.66]),
        (Climb, 64.0, [2.92, 1.33, 3.01, 1.71, 0.0, 4.32]),
        (Recovery, 80.0, [1.68, 3.24, 2.80, 2.11, 3.99, 0.0]),
    ];
    let mut ride = Ride::new("her");
    for (from, cadence, seconds) in long {
        ride.cadence = cadence;
        for (to, long) in to.into_iter().zip(seconds) {
            if from == to {
                continue;
            }
            let mut takes: Vec<f64> = (20..=60)
                .map(|turn| (f64::from(turn) + 0.3) * 60.0 / cadence)
                .map(|call| ride.change(from, to, call).plan().ends - call)
                .collect();
            takes.sort_by(f64::total_cmp);
            let middle = takes[takes.len() / 2];
            assert!(
                (middle - long).abs() < 0.1 * long,
                "{from:?} to {to:?}: {middle:.2} s, not {long}"
            );
        }
    }
}
