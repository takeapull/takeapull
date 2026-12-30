//! How good the changes between poses are: every limit that can be measured on the bones alone, over many rides.
//!
//! A rider is called from one pose to another, at any place of the turn, cadence and effort, and is measured 60 times a
//! second from just before the call until he has settled. Each limit is the worst value of all rides. `docs/figure.md`
//! says where the limits come from. Those that need the skin of the rider or the shape of the bike, such as how deep a
//! hand lies in the bar, are not measured here.
//!
//! By default a small fixed set runs. All of it takes a release build:
//! `cargo test -p takeapull-figure --release -- --ignored --nocapture`

mod common;

use common::{RIDERS, model, paths, rider};
use std::fmt::Write;
use takeapull_figure::change::{HandAt, Plan, Position, Positions, Riding, State, Step};
use takeapull_figure::glam::DVec3;
use takeapull_figure::live::{Input, Model, Seed};
use takeapull_figure::take::{Take, each};
use takeapull_figure::{Limb, Moves, Rider, Side, Trunk, solver};

/// Pictures a second in which steps are counted.
const RATE: f64 = 60.0;
/// Of the turn, the right pedal ahead at 0.
const PLACES: [f64; 4] = [0.05, 0.3, 0.55, 0.8];
/// Easy, steady and hard.
const EFFORTS: [f64; 3] = [0.55, 0.8, 1.05];
/// Millimetres from a grip beyond which a wrist is its own: nearer, the grip and the arm say how it bends.
const OFF: f64 = 10.0;

/// What is measured. A living rider goes beyond some of the limits by himself once in a while, so a change is judged
/// beside the riders who stay in the poses that it comes by, see [`Ride::measure`].
#[derive(Clone, Copy, Debug)]
enum What {
    ElbowHolds,
    ElbowMoves,
    AnyElbow,
    LargestElbow,
    WristToThumb,
    WristToLittleFinger,
    WristBack,
    WristToPalm,
    AnyToLittleFinger,
    Quicker,
    Speed,
    Acceleration,
    Step,
    ChangeOfStep,
    Guard,
    OffTheLiving,
}

/// Name, limit, and whether more is worse.
const LIMITS: [(What, &str, f64, bool); 16] = {
    use What::*;
    [
        (
            ElbowHolds,
            "bend of an elbow, hand holds, degrees",
            11.0,
            false,
        ),
        (ElbowMoves, "bend of an elbow, hand moves", 8.0, false),
        (AnyElbow, "bend of any elbow, against the loops", 78.0, true),
        (LargestElbow, "largest bend of an elbow", 95.0, true),
        (WristToThumb, "wrist to the thumb, hand moves", 25.0, true),
        (
            WristToLittleFinger,
            "wrist to the little finger, hand moves",
            20.0,
            true,
        ),
        (WristBack, "wrist back, hand moves", 60.0, true),
        (WristToPalm, "wrist to the palm, hand moves", 40.0, true),
        (
            AnyToLittleFinger,
            "wrist to the little finger, any time",
            40.0,
            true,
        ),
        (Quicker, "times a hand gets quicker on a way", 1.0, true),
        (Speed, "speed of a wrist, m/s", 1.6, true),
        (Acceleration, "acceleration of a wrist, g", 3.5, true),
        (Step, "step of a joint, mm", 27.0, true),
        (ChangeOfStep, "change of that step, mm", 9.5, true),
        (Guard, "guard of the knees, mm", 0.0, true),
        (
            OffTheLiving,
            "off the living rider before and after, m",
            1e-9,
            true,
        ),
    ]
};

/// The worst of each.
#[derive(Clone, Debug)]
struct Worst([Option<(f64, String)>; LIMITS.len()]);

impl Worst {
    const NONE: Self = Self([const { None }; LIMITS.len()]);

    fn note(&mut self, what: What, value: f64, says: impl FnOnce() -> String) {
        let more = LIMITS[what as usize].3;
        let worst = &mut self.0[what as usize];
        if worst
            .as_ref()
            .is_none_or(|(was, _)| if more { value > *was } else { value < *was })
        {
            *worst = Some((value, says()));
        }
    }

    /// Prints all and fails if one is broken.
    fn judge(self, rides: usize) {
        let mut said = format!("{rides} rides\n");
        let mut broken = false;
        for ((_, name, limit, more), worst) in LIMITS.into_iter().zip(self.0) {
            let (value, says) = worst.unwrap_or_else(|| panic!("nothing measured: {name}"));
            let ok = if more { value <= limit } else { value >= limit };
            broken |= !ok;
            let judged = if ok { "ok  " } else { "FAIL" };
            writeln!(said, "{judged} {name}: {value:.3}, limit {limit}; {says}").unwrap();
        }
        println!("{said}");
        assert!(!broken, "{said}");
    }
}

/// A rider with all that he needs, made once.
struct Known {
    who: &'static str,
    rider: Rider,
    model: Model,
    positions: Positions,
    seed: Seed,
}

impl Known {
    fn new(who: &'static str) -> Self {
        let (rider, model) = (rider(who), model());
        let positions = Positions::new(&rider, &model, paths(who), who).unwrap();
        let seed = Seed(if who == "her" { 1905 } else { 1877 });
        Self {
            who,
            rider,
            model,
            positions,
            seed,
        }
    }
}

/// One ride at one cadence and effort, with calls at some seconds.
struct Ride<'a> {
    of: &'a Known,
    from: Position,
    calls: Vec<(Position, f64)>,
    cadence: f64,
    effort: f64,
}

/// One picture of a ride.
struct Frame {
    now: Input,
    moves: Moves,
    state: State,
    guard: f64,
    joints: Joints,
}

/// Places of the joints of trunk and arms, mm. The wrists come last, the right one first.
type Joints = [DVec3; 14];

fn joints(rider: &Rider, moves: &Moves) -> Joints {
    use Trunk::{Chest, Head, Neck, Pelvis, Spine1, Spine2};
    let body = &rider.body;
    let mut all = [DVec3::ZERO; 14];
    let trunk = [Pelvis, Spine1, Spine2, Chest, Neck, Head];
    let arms = [Limb::Clavicle, Limb::UpperArm, Limb::Forearm, Limb::Hand];
    let trunk = trunk.map(|bone| (bone.into(), body.trunk[bone as usize]));
    let arms = arms.into_iter().flat_map(|limb| {
        Side::BOTH.map(|side| {
            let arm = &body.arms[side];
            let rest = match limb {
                Limb::Clavicle => arm.collar,
                Limb::UpperArm => arm.shoulder,
                Limb::Forearm => arm.elbow,
                _ => arm.wrist,
            };
            (limb.on(side), rest)
        })
    });
    for (place, (bone, rest)) in all.iter_mut().zip(trunk.into_iter().chain(arms)) {
        *place = 1000.0 * moves[bone].transform_point3(rest);
    }
    all
}

/// Bend of an elbow, degrees: 0 is a straight arm.
fn elbow(joints: &Joints, side: Side) -> f64 {
    let [shoulder, elbow, wrist] = [8, 10, 12].map(|i| joints[i + side as usize]);
    (elbow - shoulder).angle_between(wrist - elbow).to_degrees()
}

/// How far a wrist bends to the side of the thumb and back, degrees: the line from elbow to wrist as the hand sees it.
/// The line of the hand goes from the wrist to the middle between the knuckles of middle and ring finger.
fn wrist(rider: &Rider, moves: &Moves, side: Side) -> [f64; 2] {
    let arm = &rider.body.arms[side];
    let hand = moves[Limb::Hand.on(side)];
    let [_, index, middle, ring, little] =
        arm.fingers.map(|finger| hand.transform_point3(finger[0]));
    let joint = hand.transform_point3(arm.wrist);
    let elbow = moves[Limb::Forearm.on(side)].transform_point3(arm.elbow);
    let fore = (joint - elbow).normalize();
    let along = ((middle + ring) / 2.0 - joint).normalize();
    let thumb = (index - little).reject_from_normalized(along).normalize();
    let back = -side.sign() * along.cross(thumb);
    [thumb, back].map(|way| (-fore.dot(way)).atan2(fore.dot(along)).to_degrees())
}

/// How often a speed rises by more than a tenth of its most, after it has fallen by as much or at the beginning.
fn rises(speeds: &[f64]) -> usize {
    let much = 0.1 * speeds.iter().copied().fold(0.0, f64::max);
    let (mut least, mut most, mut count, mut up) = (0.0_f64, 0.0_f64, 0, false);
    for &speed in speeds {
        (least, most) = (least.min(speed), most.max(speed));
        if !up && speed > least + much {
            (up, most, count) = (true, speed, count + 1);
        } else if up && speed < most - much {
            (up, least) = (false, speed);
        }
    }
    count
}

/// The steps that came about. Another call leaves out those that have not begun: the plan is there once more without
/// them, or another takes its place.
fn steps(plans: &[Plan]) -> Vec<&Step> {
    let after = plans.iter().skip(1).map(Some).chain([None]);
    plans
        .iter()
        .zip(after)
        .filter(|(plan, after)| after.is_none_or(|after| after.begins != plan.begins))
        .flat_map(|(plan, after)| {
            let begun = move |step: &&Step| after.is_none_or(|after| step.begins < after.begins);
            plan.steps.iter().filter(begun)
        })
        .collect()
}

impl Ride<'_> {
    fn at(&self, seconds: f64) -> Input {
        Input {
            seconds,
            turns: self.cadence / 60.0 * seconds,
            breaths: 0.55 * seconds,
            cadence: self.cadence,
            effort: self.effort,
        }
    }

    /// The pictures from 0.3 s before the first call until 0.7 s after the end, and the plans that came by.
    fn frames(&self) -> (Vec<Frame>, Vec<Plan>) {
        let Known {
            rider,
            model,
            positions,
            seed,
            ..
        } = self.of;
        let mut riding = Riding::new(self.from);
        let mut plans: Vec<Plan> = Vec::new();
        let mut calls = self.calls.iter().peekable();
        let mut frames = Vec::new();
        for i in 0.. {
            let now = self.at(self.calls[0].1 - 0.3 + f64::from(i) / RATE);
            while let Some((to, seconds)) = calls.next_if(|call| call.1 <= now.seconds) {
                riding.call(positions, model, *seed, *to, &self.at(*seconds));
                if plans.last() != Some(riding.plan()) {
                    plans.push(riding.plan().clone());
                }
            }
            riding.go_on(positions, model, *seed, &now);
            if !plans.is_empty() && plans.last() != Some(riding.plan()) {
                plans.push(riding.plan().clone());
            }
            let there = riding.plan().ends + 0.7 < now.seconds && !plans.is_empty();
            if there && calls.peek().is_none() && riding.to() == riding.plan().to() {
                return (frames, plans);
            }
            let (moment, state) = positions.frame(model, riding.plan(), *seed, &now);
            let moves = solver::solve(&rider.body, &moment);
            let guard = solver::guard(&rider.body, &moment);
            let joints = joints(rider, &moves);
            frames.push(Frame {
                now,
                moves,
                state,
                guard,
                joints,
            });
        }
        unreachable!("every change ends")
    }

    fn says(&self, seconds: f64) -> String {
        let call = self.calls[0].1;
        let mut said = format!("{} {}", self.of.who, self.from.name());
        for (to, at) in &self.calls {
            write!(said, " to {} at {:.2}", to.name(), at - call).unwrap();
        }
        let place = (self.cadence / 60.0 * call).fract();
        let (cadence, effort, after) = (self.cadence, self.effort, seconds - call);
        write!(
            said,
            ", {place:.2} of the turn, {cadence} rpm, effort {effort}, {after:.2} s after the call"
        )
        .unwrap();
        said
    }

    fn measure(&self) -> Worst {
        let rider = &self.of.rider;
        let (frames, plans) = self.frames();
        let mut worst = Worst::NONE;
        let mut note =
            |what, value, frame: &Frame| worst.note(what, value, || self.says(frame.now.seconds));

        for pair in frames.windows(2) {
            let steps =
                std::array::from_fn::<_, 14, _>(|i| pair[1].joints[i].distance(pair[0].joints[i]));
            note(What::Step, steps.into_iter().fold(0.0, f64::max), &pair[0]);
            note(
                What::Speed,
                steps[12].max(steps[13]) * RATE / 1000.0,
                &pair[0],
            );
        }
        for three in frames.windows(3) {
            let turn = |i: usize| {
                (three[2].joints[i] - 2.0 * three[1].joints[i] + three[0].joints[i]).length()
            };
            note(
                What::ChangeOfStep,
                (0..14).map(turn).fold(0.0, f64::max),
                &three[1],
            );
            note(
                What::Acceleration,
                turn(12).max(turn(13)) * RATE * RATE / 9810.0,
                &three[1],
            );
        }

        // beside the riders who stay in any of the poses that this one comes by
        let mut by: Vec<Position> = Vec::new();
        for plan in &plans {
            for position in plan.steps.iter().map(|step| step.to).chain([plan.from]) {
                if !by.contains(&position) {
                    by.push(position);
                }
            }
        }
        let stays: Vec<Vec<Moves>> = by
            .iter()
            .map(|position| {
                let shares = [(position.name(), 1.0)];
                let take =
                    Take::new(rider, &self.of.model, self.of.who, &shares, self.of.seed).unwrap();
                frames.iter().map(|frame| take.frame(&frame.now)).collect()
            })
            .collect();
        for (i, frame) in frames.iter().enumerate() {
            note(What::Guard, 1000.0 * frame.guard, frame);
            for side in Side::BOTH {
                let bend = elbow(&frame.joints, side);
                let own = stays
                    .iter()
                    .map(|moves| elbow(&joints(rider, &moves[i]), side));
                let (least, most) = own.fold((f64::MAX, 0.0_f64), |(a, b), v| (a.min(v), b.max(v)));
                // over minutes a loop goes beyond these limits by itself: a change may not go further than the loops then
                // do, by more than a tenth of a degree
                let [low, _, high, ..] = LIMITS.map(|limit| limit.2);
                if matches!(frame.state.hands[side], HandAt::Goes(..)) {
                    note(What::ElbowMoves, bend, frame);
                } else {
                    let judged = if bend < least - 0.1 {
                        bend
                    } else {
                        bend.max(low)
                    };
                    note(What::ElbowHolds, judged, frame);
                }
                note(
                    What::AnyElbow,
                    if bend > most + 0.1 {
                        bend
                    } else {
                        bend.min(high)
                    },
                    frame,
                );
                note(What::LargestElbow, bend, frame);
                note(
                    What::AnyToLittleFinger,
                    -wrist(rider, &frame.moves, side)[0],
                    frame,
                );
            }
        }

        for hands in steps(&plans).iter().filter_map(|step| step.hands) {
            for side in Side::BOTH {
                let way = hands[side];
                let flies = |frame: &Frame| {
                    way.time.start < frame.now.seconds && frame.now.seconds < way.time.end()
                };
                let first = frames
                    .iter()
                    .position(flies)
                    .expect("a way takes some frames");
                let last = frames
                    .iter()
                    .rposition(flies)
                    .expect("a way takes some frames");
                let joint = 12 + side as usize;
                let speeds: Vec<f64> = frames[first..=last]
                    .windows(2)
                    .map(|pair| pair[1].joints[joint].distance(pair[0].joints[joint]))
                    .collect();
                note(What::Quicker, rises(&speeds) as f64, &frames[first]);
                let ends = [way.from, way.to].map(|position| {
                    let hold = &rider.pose(position.name()).unwrap().hands[0].0;
                    let stay = by.iter().position(|known| *known == position).unwrap();
                    (1000.0 * hold.hands[side].wrist, &stays[stay])
                });
                for (i, frame) in frames.iter().enumerate().take(last + 1).skip(first) {
                    if ends
                        .iter()
                        .any(|(grip, _)| frame.joints[joint].distance(*grip) <= OFF)
                    {
                        continue;
                    }
                    // it may bend as far as it would in the one or the other grip with the arm of the same moment, and 1.5
                    // degrees more: beside a trunk that is still down a hand on the hoods bends far, whatever its way
                    let four = |moves: &Moves| {
                        let [thumb, back] = wrist(rider, moves, side);
                        [thumb, -thumb, back, -back]
                    };
                    let grips = ends.map(|(_, stays)| {
                        let mut moves = frame.moves.clone();
                        moves[Limb::Hand.on(side)] = stays[i][Limb::Hand.on(side)];
                        four(&moves)
                    });
                    let now = four(&frame.moves);
                    let ways = [
                        What::WristToThumb,
                        What::WristToLittleFinger,
                        What::WristBack,
                        What::WristToPalm,
                    ];
                    for (k, what) in ways.into_iter().enumerate() {
                        let own = grips[0][k].max(grips[1][k]);
                        let limit = LIMITS[what as usize].2;
                        note(
                            what,
                            if now[k] > own + 1.5 {
                                now[k]
                            } else {
                                now[k].min(limit)
                            },
                            frame,
                        );
                    }
                }
            }
        }

        let last = plans.last().expect("a call makes a plan");
        let position = |of: Position| by.iter().position(|known| *known == of).unwrap();
        let (from, to) = (position(self.from), position(last.to()));
        for (i, frame) in frames.iter().enumerate() {
            for (stay, when) in [
                (from, frame.now.seconds <= self.calls[0].1),
                (to, frame.now.seconds >= last.ends + 0.5),
            ] {
                if when {
                    note(
                        What::OffTheLiving,
                        common::apart(rider, &frame.moves, &stays[stay][i]),
                        frame,
                    );
                }
            }
        }
        worst
    }
}

/// The cadence at which a rider is at home in a pose, and the ends of the range for a change.
fn cadences(from: Position, to: Position) -> [f64; 3] {
    let own = match from {
        Position::Hoods => 88.0,
        Position::Drops => 96.0,
        Position::Aero => 92.0,
        Position::Standing => 66.0,
        Position::Climb => 64.0,
        Position::Recovery => 80.0,
    };
    let stands = [from, to]
        .iter()
        .any(|p| matches!(p, Position::Standing | Position::Climb));
    if stands {
        [own, 60.0, 90.0]
    } else {
        [own, 70.0, 110.0]
    }
}

/// Rides of both riders: `each` of the 36 cases of place, cadence and effort for every pair of poses, others for every
/// pair, and `more` for each rider in which another pose is called for on the way, once or twice.
fn rides(known: &[Known], some: usize, more: usize) -> Vec<Ride<'_>> {
    let mut rides = Vec::new();
    let mut drawn = 0;
    // from 0 to 1, always the same row
    let mut any = || {
        drawn += 1;
        (Seed(5).rand(3, drawn) + 1.0) / 2.0
    };
    let pairs = Position::ALL
        .into_iter()
        .flat_map(|from| Position::ALL.map(|to| (from, to)));
    let pairs: Vec<_> = pairs.filter(|(from, to)| from != to).collect();
    for of in known {
        for (k, &(from, to)) in pairs.iter().enumerate() {
            for j in 0..some {
                let case = (13 * j + 7 * k) % 36;
                let (place, cadence) = (PLACES[case / 9], cadences(from, to)[case / 3 % 3]);
                // in any turn of the first minutes: what a rider does besides is another thing every time
                let turn = (5.0 + 245.0 * any()).floor() + place;
                let calls = vec![(to, turn * 60.0 / cadence)];
                rides.push(Ride {
                    of,
                    from,
                    calls,
                    cadence,
                    effort: EFFORTS[case % 3],
                });
            }
        }
        for _ in 0..more {
            let (from, to) = pairs[(any() * 30.0) as usize % 30];
            let mut calls = vec![(to, 5.0 + 195.0 * any())];
            for _ in 0..1 + (2.0 * any()) as usize {
                let last = calls[calls.len() - 1].1;
                calls.push((
                    Position::ALL[(any() * 6.0) as usize % 6],
                    last + 0.05 + 2.5 * any(),
                ));
            }
            let (cadence, effort) = (
                (62.0 + 34.0 * any()).floor(),
                EFFORTS[(any() * 3.0) as usize % 3],
            );
            rides.push(Ride {
                of,
                from,
                calls,
                cadence,
                effort,
            });
        }
    }
    rides
}

fn judge(some: usize, more: usize) {
    for (i, (what, ..)) in LIMITS.into_iter().enumerate() {
        assert_eq!(what as usize, i, "the limits are in the order of `What`");
    }
    let known = RIDERS.map(Known::new);
    let rides = rides(&known, some, more);
    let mut all = vec![Worst::NONE; rides.len()];
    // two thirds of the machine: somebody may be working on it
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get() * 2 / 3)
        .max(1);
    each(&rides, threads, &mut all, |ride, out| {
        out[0] = ride.measure()
    });
    let mut worst = Worst::NONE;
    for one in all {
        for ((what, ..), value) in LIMITS.into_iter().zip(one.0) {
            if let Some((value, says)) = value {
                worst.note(what, value, || says);
            }
        }
    }
    worst.judge(rides.len());
}

#[test]
fn a_change_keeps_the_limits() {
    judge(1, 10);
}

#[test]
#[ignore = "takes a release build: 3,360 rides"]
fn every_change_keeps_the_limits() {
    judge(36, 600);
}
