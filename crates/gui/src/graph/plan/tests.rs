use super::super::tests::{CARD, axis, plan};
use super::*;
use crate::places::Box;

/// The levels, those that are not where their seconds are, and the axis.
fn levels(steps: &[(u32, f32, f32)]) -> (Vec<Level>, Vec<Place>, Axis) {
    let plan = plan(steps);
    let axis = axis(&plan);
    let planned = planned(&plan, &axis);
    let all: Vec<_> = planned.parts.concat();
    for part in &planned.parts {
        assert!(part.windows(2).all(|own| own[0].to == own[1].from));
        assert!(part.iter().all(|own| own.width() > 7.99), "{part:?}");
    }
    let moved = planned.runs.into_iter().filter(|own| own.moved);
    (all, moved.collect(), axis)
}

fn share(axis: &Axis, level: &Level) -> f32 {
    100. * (axis.ground - level.at) / axis.threshold
}

/// The heights at both ends of every level, in per cent.
fn ends(axis: &Axis, levels: &[Level]) -> Vec<[f32; 2]> {
    let share = |y: f32| (1000. * axis.share(y)).round() / 10.;
    levels.iter().map(|own| own.ends().map(share)).collect()
}

#[test]
fn a_ramp_is_a_slope() {
    let (levels, _, axis) = levels(&[(600, 50., 70.), (360, 70., 70.), (2640, 95., 75.)]);
    assert_eq!(ends(&axis, &levels), [[50., 70.], [70., 70.], [95., 75.]]);
    let borders: Vec<_> = levels.iter().map(|own| own.to).collect();
    for (is, second) in borders.iter().zip([600., 960., 3600.]) {
        assert!((is - axis.x(second)).abs() < 1e-2, "{is} for {second}");
    }
    let of = |steps: &[(u32, f32, f32)]| {
        let (levels, _, axis) = super::tests::levels(steps);
        ends(&axis, &levels)
    };
    // the line is as thick as 1.8 per cent: a ramp that climbs by less is a level
    assert_eq!(of(&[(3600, 50., 51.)]), [[50.5, 50.5]]);
    assert_eq!(of(&[(3600, 50., 53.)]), [[50., 53.]]);
    // and where it comes so near to its neighbours it goes all the way to them
    let near = [
        (900, 50., 50.),
        (900, 51., 74.),
        (900, 75., 75.),
        (900, 76., 90.),
    ];
    assert_eq!(of(&near), [[50., 50.], [50., 75.], [75., 75.], [75., 90.]]);
    // the last level is that of both of its steps
    let near = [
        (900, 50., 74.),
        (900, 74.2, 74.2),
        (900, 75.8, 75.8),
        (900, 90., 90.),
    ];
    assert_eq!(of(&near)[..2], [[50., 75.], [75., 75.]]);
}

#[test]
fn a_ramp_too_short_to_be_seen_is_part_of_its_neighbour() {
    let steps = [(1800, 50., 50.), (15, 50., 100.), (1785, 100., 100.)];
    let (own, ..) = levels(&steps);
    assert_eq!(own.len(), 2, "{own:?}");
    assert!(own.iter().all(|own| own.lean == 0.));
    // what it takes away from a ramp beside it does not turn that aside
    let steps = [(1800, 50., 80.), (10, 150., 150.), (1790, 80., 50.)];
    let (own, _, axis) = levels(&steps);
    let [first, _, last] = own[..] else {
        panic!("{own:?}")
    };
    let share = |y: f32| 100. * axis.share(y);
    let ends = [first.ends()[1], last.ends()[0]].map(share);
    assert!(ends.iter().all(|own| (own - 80.).abs() < 0.1), "{ends:?}");
}

#[test]
fn a_short_effort_is_never_lost() {
    for (at, high) in [(1800, 200.), (1807, 60.), (45, 150.), (3545, 150.)] {
        let steps = [(at, 55., 55.), (10, high, high), (3590 - at, 50., 50.)];
        let (levels, efforts, axis) = levels(&steps);
        assert_eq!(levels.len(), 3, "{at}");
        let own = levels[1];
        assert!((own.width() - 8.).abs() < 1e-2, "{own:?}");
        assert!((share(&axis, &own) - high).abs() < 0.1);
        let middle = (own.from + own.to) / 2.;
        let off = (middle - axis.x(at as f32 + 5.)).abs();
        assert!(off < 0.01, "{off} at {at}");
        assert_eq!((levels[0].from, levels[2].to), (axis.x(0.), axis.x(3600.)));
        assert!(efforts.iter().any(|own| own.seconds == [at, at + 10]));
    }
    // what stands out by less than the line is thick is part of its neighbour, and so is what only stands between two
    // others or at an end
    for steps in [
        [(1800, 55., 55.), (10, 56., 56.), (1790, 55., 55.)],
        [(1800, 55., 55.), (10, 70., 70.), (1790, 90., 90.)],
        [(10, 150., 150.), (1800, 55., 55.), (1790, 90., 90.)],
    ] {
        let levels = levels(&steps).0;
        assert!(levels.len() < 3, "{levels:?}");
        assert!(levels.iter().all(|own| own.width() > 600.), "{levels:?}");
    }
}

#[test]
fn a_short_effort_takes_its_width_from_the_neighbour_that_has_it() {
    // ten seconds, twenty of rest, ten seconds
    let steps = [
        (1800, 50., 50.),
        (10, 150., 150.),
        (20, 50., 50.),
        (10, 150., 150.),
        (1760, 50., 50.),
    ];
    let (levels, _, axis) = levels(&steps);
    assert_eq!(levels.len(), 5);
    assert!((levels[1].from + levels[1].to) / 2. < axis.x(1805.));
    assert!((levels[3].from + levels[3].to) / 2. > axis.x(1825.));
}

#[test]
fn a_crowd_of_efforts_shows_as_many_as_fit() {
    for (count, on, off, seen) in [
        // 15 s and 15 s for ten minutes: 245 px
        (20, 15, 15, 29),
        // 20 s and 10 s eight times: 96 px
        (8, 20, 10, 11),
        // three times ten seconds has room for three levels and takes a little more
        (3, 10, 10, 3),
    ] {
        let mut steps = vec![(1200, 60., 60.)];
        for i in 0..count {
            steps.push((on, 130., 130.));
            if i + 1 < count {
                steps.push((off, 40., 40.));
            }
        }
        let ridden: u32 = steps.iter().map(|step| step.0).sum();
        steps.push((3600 - ridden, 60., 60.));
        let (levels, efforts, axis) = levels(&steps);
        assert_eq!(levels.len() - 2, seen, "{count} times {on} s");
        let own = &levels[1..=seen];
        let width = own[0].width();
        assert!(own.iter().all(|own| (own.width() - width).abs() < 1e-2));
        // it ends where it does, at the levels that it has
        if count > 3 {
            assert!((own[0].from - axis.x(1200.)).abs() < 1e-2);
            assert!((own[seen - 1].to - axis.x(ridden as f32)).abs() < 1e-2);
        }
        for (i, level) in own.iter().enumerate() {
            let high = if i % 2 == 0 { 130. } else { 40. };
            assert!((share(&axis, level) - high).abs() < 0.1, "{i}");
        }
        // from the first effort to the last, in their order
        let seconds: Vec<_> = efforts.iter().map(|own| own.seconds[0]).collect();
        assert!(seconds.is_sorted() && seconds[0] == 1200);
        assert_eq!(efforts.last().map(|own| own.seconds[1]), Some(ridden));
    }
}

#[test]
fn a_workout_of_nothing_but_sprints_still_has_a_line() {
    let steps: Vec<_> = (0..720)
        .map(|i| (5, [40., 200.][i % 2], [40., 200.][i % 2]))
        .collect();
    assert_eq!(levels(&steps).0.len(), 188);
    assert_eq!(
        planned(&Plan::default(), &axis(&Plan::default()))
            .parts
            .len(),
        0
    );
}

#[test]
fn a_step_without_a_target_leaves_a_gap() {
    let plan = plan(&[(1200, 60., 60.), (600, 0., 0.), (900, 70., 70.)]);
    let axis = axis(&plan);
    let planned = planned(&plan, &axis);
    assert_eq!(planned.parts.len(), 2);
    assert!((planned.parts[0][0].to - axis.x(1200.)).abs() < 1e-3);
    assert!((planned.parts[1][0].from - axis.x(1800.)).abs() < 1e-3);
    let line = planned.line(&axis);
    assert_eq!(line.bounds()[1].y, axis.ground);
}

#[test]
fn a_card_follows_the_same_rules() {
    let plan = plan(&[
        (600, 50., 70.),
        (1790, 60., 60.),
        (10, 150., 150.),
        (1200, 60., 60.),
    ]);
    let area = Box {
        x: 44.,
        y: 600.,
        width: 252.,
        height: 148.,
    };
    let axis = Axis::new(area, 0.6, &plan, CARD);
    let levels = planned(&plan, &axis).parts.concat();
    // the ramp, and the sprint between two levels
    assert_eq!(levels.len(), 4, "{levels:?}");
    assert!(levels[0].lean < 0. && levels[1..].iter().all(|own| own.lean == 0.));
    assert!((levels[2].width() - 4.8).abs() < 1e-3);
    assert!((axis.x(0.), axis.x(3600.)) == (45.5, 294.5));
}

#[test]
fn in_a_cell_a_set_is_one_block_whatever_surges_are_in_it() {
    let mut steps = vec![(960, 60., 60.)];
    for _ in 0..3 {
        steps.extend([(120, 86., 86.), (60, 95., 95.)].repeat(3));
        steps.push((300, 50., 50.));
    }
    let plan = plan(&steps);
    let area = Box {
        x: 0.,
        y: 0.,
        width: 100.,
        height: 75.,
    };
    let look = super::super::Look { stand: 3., ..CARD };
    let axis = Axis::new(area, 0.6, &plan, look);
    let levels = planned(&plan, &axis).parts.concat();
    let shares: Vec<_> = levels.iter().map(|own| share(&axis, own).round()).collect();
    assert_eq!(shares, [60., 89., 50., 89., 50., 89., 50.]);
}

#[test]
fn a_rest_at_the_edge_of_a_group_stands_alone() {
    let mut steps = vec![(1200, 60., 60.)];
    steps.extend([(15, 130., 130.), (15, 40., 40.)].repeat(20));
    steps.push((1800, 60., 60.));
    let (levels, efforts, axis) = levels(&steps);
    // 15 teeth and 14 gaps, and the last rest as narrow as a level can be
    assert_eq!(levels.len(), 1 + 29 + 1 + 1);
    assert!((levels[30].width() - 8.).abs() < 1e-2);
    assert!((share(&axis, &levels[30]) - 40.).abs() < 0.1);
    assert_eq!(efforts.last().map(|own| own.seconds), Some([1785, 1800]));
}
