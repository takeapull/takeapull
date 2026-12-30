use super::super::{
    BlockLook, Blocks,
    tests::{plan, ride},
};
use super::*;
use crate::{
    feed::script::{self, Script},
    path::check::is_smooth,
};
use std::rc::Rc;

const FTP: f32 = 270.;
const LOOK: BlockLook = BlockLook {
    gap: 4.,
    least: 8.,
    low: 8.,
    corner: 14.,
};

/// A workout and its places on the screen.
struct Road {
    axis: Axis,
    targets: Targets,
    steps: Vec<Place>,
}

impl Road {
    fn new(plan: &Plan, ftp: f32) -> Self {
        let axis = ride(plan);
        Self {
            targets: Targets::new(plan, ftp),
            steps: Blocks::new(plan, &axis, LOOK).runs,
            axis,
        }
    }

    fn of(steps: &[(u32, f32, f32)]) -> Self {
        Self::new(&plan(steps), FTP)
    }

    fn levels(&self, power: &[f32], pauses: &[Pause], shown: Option<f32>) -> Vec<Level> {
        let power: Vec<_> = power.iter().copied().map(Some).collect();
        let ride = Ridden {
            power: &power,
            pauses,
            shown,
        };
        ridden(&self.axis, &self.targets, &self.steps, ride)
    }

    fn all(&self, power: &[f32], shown: f32) -> Vec<Level> {
        self.levels(power, &[], Some(shown))
    }

    /// The share of the threshold power at both ends of every level.
    fn shares(&self, levels: &[Level]) -> Vec<[f32; 2]> {
        let share = |y: f32| (1000. * self.axis.share(y)).round() / 1000.;
        levels.iter().map(|own| own.ends().map(share)).collect()
    }

    fn x(&self, second: u32) -> f32 {
        self.axis.x(second as f32)
    }
}

/// Power held level by level.
fn held(steps: &[(usize, f32)]) -> Vec<f32> {
    let steps = steps.iter();
    steps.flat_map(|&(count, own)| vec![own; count]).collect()
}

#[test]
fn a_column_is_the_mean_of_its_seconds() {
    // half a minute each, and one that is under way
    let road = Road::of(&[(3600, 80., 80.)]);
    let mut power = vec![0.8; 100];
    power[40..50].fill(0.5);
    let levels = road.all(&power, 0.82);
    let ends: Vec<_> = levels.iter().map(|own| own.to).collect();
    assert_eq!(ends, [30, 60, 90, 100].map(|second| road.x(second)));
    let shares = [0.8, 0.7, 0.8, 0.82].map(|own| [own; 2]);
    assert_eq!(road.shares(&levels), shares);
    // a trainer that holds its target within some watts draws the target
    let power: Vec<_> = (0..100).map(|i| [0.77, 0.83][i % 2]).collect();
    let levels = road.levels(&power[..90], &[], None);
    let near = |own: &[f32; 2]| (own[0] - 0.8).abs() < 2e-3;
    assert!(levels.len() == 3 && road.shares(&levels).iter().all(near));
}

#[test]
fn the_columns_of_a_step_begin_with_it() {
    let road = Road::of(&[(610, 50., 50.), (2990, 90., 90.)]);
    let levels = road.all(&held(&[(610, 0.5), (45, 0.9)]), 0.9);
    // the ten seconds before the step are too narrow for a column of their own
    let from: Vec<_> = levels.iter().rev().take(3).map(|own| own.from).collect();
    assert_eq!(from, [640, 610, 570].map(|second| road.x(second)));
    assert_eq!(road.shares(&levels)[19..], [[0.5; 2], [0.9; 2], [0.9; 2]]);
}

#[test]
fn the_first_seconds_of_a_step_do_not_count() {
    let road = Road::of(&[(600, 50., 50.), (3000, 90., 90.)]);
    let mut power = held(&[(600, 0.5), (30, 0.9)]);
    // the trainer takes its time and goes too far, and at the beginning the legs do
    power[600..605].copy_from_slice(&[0.6, 0.8, 1.2, 1.3, 1.]);
    power[..5].copy_from_slice(&[0., 0.1, 0.2, 0.3, 0.4]);
    let levels = road.levels(&power, &[], None);
    let shares = road.shares(&levels);
    assert_eq!((shares[0], shares[20]), ([0.5; 2], [0.9; 2]));
    // the sixth one does
    power[605] = 1.4;
    let levels = road.levels(&power, &[], None);
    assert_eq!(road.shares(&levels)[20], [0.92; 2]);
    // a ramp has no steps, and a level that goes on from it is none either
    let own = plan(&[(600, 50., 70.), (600, 70., 70.)]);
    assert!(!Targets::new(&own, FTP).steps.contains(&true));
}

#[test]
fn in_a_ramp_a_column_leans_and_shows_how_far_the_rider_was_from_it() {
    let road = Road::of(&[(600, 50., 80.), (3000, 90., 90.)]);
    let aim = |second: usize| 0.5 + 0.3 * (second as f32 + 0.5) / 600.;
    // held to the watt it is one slope
    let held: Vec<_> = (0..600).map(aim).collect();
    let one = steps::join(&road.levels(&held, &[], None), TRIFLE);
    assert_eq!(road.shares(&one), [[0.5, 0.8]]);
    // a column that is 3 per cent too low is as much lower all the way, and no other one
    let mut power = held.clone();
    power[300..330].iter_mut().for_each(|own| *own -= 0.03);
    let levels = road.levels(&power, &[], None);
    assert_eq!(levels.len(), 20);
    for (i, own) in road.shares(&levels).into_iter().enumerate() {
        let off = if i == 10 { 0.03 } else { 0. };
        let ends = [i, i + 1].map(|i| 0.5 + 0.015 * i as f32 - off);
        let near = own.iter().zip(ends).all(|(a, b)| (a - b).abs() < 2e-3);
        assert!(near, "{i}: {own:?}");
    }
    // the column under way leans too, and ends at the number on the screen
    let levels = road.all(&held[..310], 0.7);
    let last = levels.last().unwrap();
    assert!(last.lean < 0. && last.to == road.x(310));
    assert_eq!(road.shares(&[*last])[0][1], 0.7);
}

#[test]
fn over_and_under_the_target_it_leaves_the_edge_of_the_block() {
    let road = Road::of(&[(1800, 80., 80.)]);
    for share in [0.93, 0.68] {
        let levels = road.all(&held(&[(1000, 0.8), (40, share)]), share);
        // two columns of a quarter of a minute, and the ten seconds before them are in one with others
        let own = road.shares(&levels);
        assert_eq!(own[own.len() - 2..], [[share; 2]; 2], "{own:?}");
    }
    // nobody is over the lid, and the line lies on it
    let levels = road.all(&held(&[(60, 0.8), (60, 9.)]), 9.);
    assert_eq!(levels.last().unwrap().at, 604.);
}

#[test]
fn without_a_target_it_is_the_mean_power() {
    let road = Road::of(&[(600, 50., 50.), (600, 0., 0.), (600, 50., 50.)]);
    let levels = road.levels(&held(&[(600, 0.5), (15, 0.6), (15, 0.8)]), &[], None);
    assert_eq!(road.shares(&levels)[40..], [[0.6; 2], [0.8; 2]]);
}

#[test]
fn a_burst_is_ridden_over_its_own_block() {
    let road = Road::of(&[(1805, 55., 55.), (10, 200., 200.), (1785, 55., 55.)]);
    let place = road.steps[1].level;
    assert!((place.width() - 12.).abs() < 1e-2);
    let mut power = held(&[(1805, 0.55), (10, 0.), (100, 0.55)]);
    power[1805..1815].copy_from_slice(&[1.2, 1.7, 2., 2.05, 2., 1.96, 1.96, 1.96, 1.9, 1.88]);
    let levels = road.all(&power, 0.55);
    let high = |own: &&Level| road.axis.share(own.at) > 0.6;
    let high: Vec<_> = levels.iter().filter(high).collect();
    let [own] = high[..] else { panic!("{high:?}") };
    assert_eq!((own.from, own.to), (place.from, place.to));
    // the mean of its second half
    assert!((road.axis.share(own.at) - 1.932).abs() < 1e-3);
    assert!(levels.windows(2).all(|own| own[0].to == own[1].from));
    // in the middle of it the line ends at the number on the screen
    let levels = road.all(&power[..1811], 1.96);
    let last = levels.last().unwrap();
    assert_eq!(last.to, road.x(1811));
    assert!((road.axis.share(last.at) - 1.96).abs() < 1e-3);
}

#[test]
fn a_step_that_was_skipped_has_no_line() {
    let road = Road::of(&[(600, 50., 50.), (600, 90., 90.), (600, 50., 50.)]);
    let mut power = vec![Some(0.5); 640];
    power.extend([None; 560]);
    power.extend([Some(0.5); 47]);
    let ride = Ridden {
        power: &power,
        pauses: &[],
        shown: Some(0.52),
    };
    let levels = ridden(&road.axis, &road.targets, &road.steps, ride);
    let gap = levels.windows(2).filter(|own| own[0].to != own[1].from);
    let gaps: Vec<_> = gap.map(|own| (own[0].to, own[1].from)).collect();
    assert_eq!(gaps, [(road.x(640), road.x(1200))]);
    assert_eq!(levels.last().map(|own| own.to), Some(road.x(1247)));
    let line = ridden_line(&levels, &road.axis, [false; 2]);
    assert!((line.end().unwrap().x - road.x(1247)).abs() < 1e-3);
}

#[test]
fn it_stands_on_the_ground_only_where_it_should() {
    let road = Road::of(&[(1800, 60., 60.)]);
    let levels = road.levels(&[0.6; 1800], &[], None);
    let ends = |stands| {
        let line = ridden_line(&levels, &road.axis, stands);
        [line.at(0.), line.end().unwrap()].map(|own| own.y == road.axis.ground)
    };
    for stands in [[false; 2], [true; 2], [true, false]] {
        assert_eq!(ends(stands), stands);
    }
    // before the first second is over there is no line yet
    let levels = road.all(&[], 0.5);
    let line = ridden_line(&levels, &road.axis, [false; 2]);
    assert!(line.pieces().is_empty());
}

#[test]
fn a_pause_does_not_count() {
    let road = Road::of(&[(3600, 90., 90.)]);
    // the legs let go at 97 and the pause begins at 100; after it the trainer needs its time again
    let mut power = vec![0.9; 200];
    power[97..100].fill(0.1);
    power[100..105].copy_from_slice(&[0.2, 0.4, 0.6, 0.75, 0.85]);
    let pause = [Pause { from: 97, to: 100 }];
    let is_held = |own: &[Level]| {
        own.iter()
            .all(|own| (road.axis.share(own.at) - 0.9).abs() < 1e-3)
    };
    for count in 101..200 {
        assert!(
            is_held(&road.levels(&power[..count], &pause, Some(0.9))),
            "{count}"
        );
    }
    // nobody knows of the pause: then it is power like any other
    assert!(!is_held(&road.levels(&power, &[], None)));
    // and neither in a burst
    let road = Road::of(&[(1800, 50., 50.), (20, 90., 90.), (1780, 50., 50.)]);
    let mut power = held(&[(1800, 0.5), (20, 0.9), (30, 0.5)]);
    power[1806..1812].fill(0.2);
    let pause = [Pause {
        from: 1806,
        to: 1808,
    }];
    let levels = road.levels(&power, &pause, None);
    let place = road.steps[1].level;
    let own = levels.iter().find(|own| own.from == place.from).unwrap();
    assert!((road.axis.share(own.at) - 0.9).abs() < 1e-3);
}

/// In a short workout a column may have no other second than those around a pause. It was no lapse, so it is none in the line.
#[test]
fn a_column_that_is_all_pause_lies_on_the_plan() {
    let pause = [Pause { from: 95, to: 100 }];
    let mut power = vec![0.9; 200];
    power[95..100].fill(0.);
    power[100..105].copy_from_slice(&[0.2, 0.4, 0.6, 0.75, 0.85]);
    for [from, to] in [[90., 90.], [60., 120.]] {
        let road = Road::of(&[(600, from, to)]);
        assert_eq!(road.axis.column, 5);
        let plan = |second: usize| road.targets.at(second).unwrap();
        let held: Vec<_> = (0..200).map(plan).collect();
        let mut ridden = held.clone();
        ridden[95..105].copy_from_slice(&power[95..105]);
        let own = road.shares(&road.levels(&ridden, &pause, None));
        assert_eq!(own, road.shares(&road.levels(&held, &[], None)));
        // nobody knows of the pause: then it is power like any other
        assert_ne!(own, road.shares(&road.levels(&ridden, &[], None)));
    }
    // the first seconds of a step do not count either, but they were ridden
    let road = Road::of(&[(600, 90., 90.)]);
    let own = road.shares(&road.levels(&held(&[(5, 0.5), (195, 0.9)]), &[], None));
    assert_eq!(own.first(), Some(&[0.5; 2]));
}

/// The graph of a ride that is over, or that has gone on for so many seconds.
struct Graph {
    road: Road,
    power: Rc<[Option<f32>]>,
    ridden: Vec<Level>,
}

fn graph(script: &mut Script, seconds: Option<u32>) -> Graph {
    let tick = script.at(seconds.map_or(1e9, f64::from));
    let road = Road::new(&tick.plan, tick.ftp_w as f32);
    let shown = tick.power.value.map(|w| (w / tick.ftp_w) as f32);
    let ride = Ridden {
        power: &tick.ridden,
        pauses: &tick.pauses,
        shown: shown.filter(|_| seconds.is_some()),
    };
    Graph {
        ridden: ridden(&road.axis, &road.targets, &road.steps, ride),
        road,
        power: tick.ridden,
    }
}

impl Graph {
    /// How high the line is over a step that is over, on average over its width.
    fn height(&self, step: &Place) -> f32 {
        let (from, to) = (step.level.from, step.level.to);
        let own = self
            .ridden
            .iter()
            .filter(|own| own.from < to && own.to > from);
        let areas = own.map(|own| {
            let part = own.part(own.from.max(from), own.to.min(to));
            part.at * part.width()
        });
        areas.sum::<f32>() / (to - from)
    }

    /// The mean power of a step, without its first seconds.
    fn mean(&self, step: &Place) -> f32 {
        let [from, to] = step.seconds.map(|second| second as usize);
        let own = self.power[from + 5.min((to - from) / 2)..to]
            .iter()
            .flatten();
        own.clone().sum::<f32>() / own.count() as f32
    }
}

#[test]
fn every_step_of_every_workout_is_ridden_over_its_block() {
    let mut count = 0;
    for own in takeapull_store::open_library_workouts() {
        let mut script = Script::new(own.workout, Vec::new(), None, Vec::new());
        for ftp in [150, 270, 400, 600] {
            script.measure_by(ftp);
            let graph = graph(&mut script, None);
            let (axis, ridden) = (&graph.road.axis, &graph.ridden);
            for step in graph.road.steps.iter() {
                // no column is over two steps
                let borders = |x: f32| ridden.iter().any(|own| (own.from - x).abs() < 1e-3);
                assert!(borders(step.level.from), "{} at {ftp} W: {step:?}", own.key);
                let (is, was) = (graph.height(step), axis.y(graph.mean(step)));
                // the first seconds of a ramp count in no column, and the last column may be short
                assert!(
                    (is - was).abs() < 6.,
                    "{} at {ftp} W: {is}, {was}, {step:?}",
                    own.key
                );
                count += 1;
            }
            let line = ridden_line(ridden, axis, [false; 2]);
            is_smooth(&line);
            assert!(ridden.windows(2).all(|own| own[0].to == own[1].from));
            assert_eq!(ridden.last().map(|own| own.to), Some(axis.right));
        }
    }
    assert!(count > 4000, "{count}");
}

#[test]
fn a_burst_that_was_left_out_is_not_there() {
    let key = "en-kick-60-6x20s";
    let whole = graph(&mut ride_of(key, &[]), None);
    let axis = &whole.road.axis;
    let stands = |own: &&Place| own.seconds[1] - own.seconds[0] == 20;
    let bursts: Vec<_> = whole.road.steps.iter().filter(stands).copied().collect();
    assert_eq!(bursts.len(), 6);
    // in the fourth he goes on as before
    let [from, to] = bursts[3].seconds;
    let left_out = format!("off:{from}-{to}:0.72");
    let graph = graph(&mut ride_of(key, &[&left_out]), None);
    for (i, burst) in bursts.iter().enumerate() {
        let [own, asked] = [graph.height(burst), burst.level.at].map(|y| axis.share(y));
        let share = own / asked;
        assert!(
            if i == 3 { share < 0.8 } else { share > 0.93 },
            "{i}: {share}"
        );
    }
}

#[test]
fn a_step_that_was_drawn_stays_as_it_is_and_the_line_ends_at_the_number_on_the_screen() {
    for key in [
        "en-kick-60-6x20s",
        "sp-kick-60-12x20s",
        "vo-switch-45-3x8x30-30",
    ] {
        let mut script = ride_of(key, &[]);
        let whole = graph(&mut script, None);
        let mut second = 600;
        while second < script.workout().duration_s() {
            let graph = graph(&mut script, Some(second));
            let now = graph.road.x(second);
            let over = |own: &&Place| own.seconds[1] <= second && own.level.to < now;
            for step in whole.road.steps.iter().filter(over) {
                let (is, was) = (graph.height(step), whole.height(step));
                assert!((is - was).abs() < 1e-2, "{key} at {second}: {step:?}");
            }
            let last = graph.ridden.last().unwrap();
            let shown = script.at(second.into()).power.value.unwrap() / f64::from(script.ftp());
            assert!(
                last.to == now && (last.ends()[1] - graph.road.axis.y(shown as f32)).abs() < 2e-3,
                "{key} at {second}"
            );
            assert!(graph.ridden.windows(2).all(|own| own[0].to == own[1].from));
            second += 1;
        }
    }
}

#[test]
fn the_line_goes_down_at_once_after_a_burst() {
    let mut script = ride_of("en-kick-60-6x20s", &[]);
    let steps = graph(&mut script, None).road.steps;
    let burst = steps
        .iter()
        .find(|own| own.seconds[1] - own.seconds[0] == 20);
    let graph = graph(&mut script, Some(burst.unwrap().seconds[1] + 3));
    let last = &graph.ridden[graph.ridden.len() - 2..];
    let line = ridden_line(&graph.ridden, &graph.road.axis, [false; 2]);
    let end = line.end().unwrap();
    assert!((end.y - last[1].at).abs() < 1e-3 && last[1].at > last[0].at + 40.);
    is_smooth(&line);
}

fn ride_of(key: &str, events: &[&str]) -> Script {
    let events = events.iter().map(|text| text.parse().unwrap());
    let workout = script::workout(key).unwrap();
    Script::new(workout, Vec::new(), None, events.collect())
}
