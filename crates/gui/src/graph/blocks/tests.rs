use super::super::tests::{plan, ride};
use super::*;
use crate::{feed::PlannedStep, path::check::is_smooth};
use takeapull_core::workout::Scaling;

const LOOK: BlockLook = BlockLook {
    gap: 4.,
    least: 8.,
    low: 8.,
    corner: 14.,
};

fn blocks(steps: &[(u32, f32, f32)]) -> (Blocks, Axis) {
    let plan = plan(steps);
    let axis = ride(&plan);
    (Blocks::new(&plan, &axis, LOOK), axis)
}

/// The sides of every block.
fn sides(own: &Blocks) -> Vec<[f32; 2]> {
    own.all
        .iter()
        .map(|own| [own.top.from, own.top.to])
        .collect()
}

/// The heights at both sides, in per cent of the threshold power.
fn shares(own: &Blocks, axis: &Axis) -> Vec<[f32; 2]> {
    let share = |y: f32| (1000. * axis.share(y)).round() / 10.;
    own.all
        .iter()
        .map(|own| own.place.ends().map(share))
        .collect()
}

#[test]
fn every_step_is_a_block_and_a_ramp_is_one_that_leans() {
    // the ramp ends at the height of what follows, and that is a block of its own all the same
    let steps = [
        (600, 50., 70.),
        (1200, 70., 70.),
        (1200, 71., 71.),
        (600, 60., 40.),
    ];
    let (own, axis) = blocks(&steps);
    let x = |second| axis.x(second as f32);
    assert_eq!(
        sides(&own),
        [
            [44., x(600) - 2.],
            [x(600) + 2., x(1800) - 2.],
            [x(1800) + 2., x(3000) - 2.],
            [x(3000) + 2., 1556.],
        ]
    );
    assert_eq!(
        shares(&own, &axis),
        [[50., 70.], [70., 70.], [71., 71.], [60., 40.]]
    );
    // the gap takes something of its width and nothing of its lean
    let lean = (axis.y(0.7) - axis.y(0.5)) / (x(600) - x(0));
    assert!((own.all[0].top.lean - lean).abs() < 1e-4);
    // however little it climbs, a ramp is no level
    let (own, axis) = blocks(&[(3600, 50., 51.)]);
    assert_eq!(shares(&own, &axis), [[50., 51.]]);
}

#[test]
fn two_steps_of_one_height_are_two_blocks_and_each_has_its_time() {
    // a slope that ends where the next step stands, and one that begins where the step before it stood
    let steps = [
        (900, 50., 80.),
        (300, 80., 80.),
        (20, 126., 126.),
        (40, 50., 50.),
        (300, 50., 60.),
        (1140, 70., 70.),
    ];
    let (own, axis) = blocks(&steps);
    assert_eq!(own.all.len(), 6);
    let sides = sides(&own);
    assert!((sides[1][0] - sides[0][1] - 4.).abs() < 1e-3);
    assert!((sides[4][0] - sides[3][1] - 4.).abs() < 1e-3);
    // each is as wide as its own time, and each is lit in it
    assert!((sides[4][0] - 2. - axis.x(1260.)).abs() < 1e-3, "{sides:?}");
    let lit = |second| own.at(second, axis.y(0.5));
    assert_eq!([lit(1259), lit(1260)], [Some(3), Some(4)]);
    // on a pause they are lower, at the same sides and in the same time
    let sides = |own: &Blocks| [3, 4].map(|i| own.one(i).bounds().map(|own| own.x));
    let before = sides(&own);
    let own = own.lowered(824., OVER_KEYS);
    assert_eq!(sides(&own), before);
    let y = axis.lowered(OVER_KEYS).y(0.5);
    assert_eq!(
        [1559, 1560].map(|second| own.at(second, y)),
        [Some(4), Some(5)]
    );
}

#[test]
fn a_step_too_narrow_beside_one_of_its_height_is_part_of_it() {
    // a slope of twenty seconds is eight pixels in an hour
    let steps = [
        (1200, 60., 60.),
        (20, 78., 80.),
        (1180, 80., 80.),
        (1200, 60., 60.),
    ];
    let (own, _) = blocks(&steps);
    assert_eq!(own.all.len(), 3);
    assert_eq!(own.all[1].seconds, [1200, 2400]);
}

#[test]
fn a_step_without_a_target_has_none_and_there_is_no_gap_beside_it() {
    let (own, axis) = blocks(&[(1200, 60., 60.), (600, 0., 0.), (1800, 70., 70.)]);
    let x = |second| axis.x(second as f32);
    assert_eq!(sides(&own), [[44., x(1200)], [x(1800), 1556.]]);
    assert_eq!(own.runs.len(), 3);
    assert!(own.runs[1].is_free);
    // over the ground there is no top
    assert_eq!(own.top(x(1500)), None);
    assert!(own.top(x(1900)).is_some());
}

#[test]
fn a_burst_too_short_for_its_place_is_as_wide_as_the_least_block() {
    // ten seconds in an hour are four pixels
    let (own, axis) = blocks(&[(1800, 55., 55.), (10, 200., 200.), (1790, 55., 55.)]);
    let [_, [from, to], _] = sides(&own)[..] else {
        panic!("{:?}", own.all)
    };
    assert!((to - from - 8.).abs() < 1e-2);
    assert!(((from + to) / 2. - axis.x(1805.)).abs() < 1e-2);
    // what stands out by less has no block, and the neighbour keeps its own top
    let (own, axis) = blocks(&[(1800, 55., 55.), (10, 56., 56.), (1790, 65., 65.)]);
    assert_eq!(shares(&own, &axis), [[55., 55.], [65., 65.]]);
    assert_eq!(own.all[0].seconds, [0, 1810]);
    let (own, axis) = blocks(&[(1800, 50., 80.), (10, 78., 78.), (1790, 60., 60.)]);
    assert_eq!(shares(&own, &axis), [[50., 80.], [60., 60.]]);
}

#[test]
fn bursts_of_20_s_with_40_s_between_them_fit_into_an_hour() {
    for (minutes, fits) in [(45, true), (63, true), (75, false)] {
        let mut steps = vec![(600, 60., 60.)];
        steps.extend([(20, 130., 130.), (40, 50., 50.)].repeat(10));
        steps.push((60 * minutes - 1200, 60., 60.));
        let (own, axis) = blocks(&steps);
        assert_eq!(own.all.len() == 22, fits, "{minutes}");
        let sides = sides(&own);
        assert!(sides.iter().all(|[from, to]| to - from > 7.99), "{minutes}");
        assert!(
            sides
                .windows(2)
                .all(|own| (own[1][0] - own[0][1] - 4.).abs() < 1e-2)
        );
        // the group begins and ends where it does
        let begins = own.all[1].place.from;
        assert!((begins - axis.x(600.)).abs() < 6., "{begins}");
    }
}

#[test]
fn a_group_without_room_shows_equal_pairs_and_lights_one_of_the_same_kind() {
    let mut steps = vec![(1200, 60., 60.)];
    steps.extend([(15, 130., 130.), (15, 40., 40.)].repeat(20));
    steps.push((1800, 60., 60.));
    let (own, axis) = blocks(&steps);
    // 252 pixels have room for ten and a half pairs, and the last rest stands alone
    let group = &own.all[1..own.all.len() - 2];
    assert_eq!(group.len(), 19);
    let widths: Vec<_> = group.iter().map(|own| own.top.width()).collect();
    let near = |own: &f32| (own - widths[0]).abs() < 1e-2;
    assert!(widths[0] > 8. && widths.iter().all(near), "{widths:?}");
    let (high, low) = (axis.y(1.3), axis.y(0.4));
    for (i, own) in group.iter().enumerate() {
        let y = if i % 2 == 0 { high } else { low };
        assert!((own.top.at - y).abs() < 1e-3);
    }
    let mut last = 0;
    for second in 1200..1800 {
        let y = if second % 30 < 15 { high } else { low };
        let lit = own.at(second, y).unwrap();
        assert!((own.all[lit].top.at - y).abs() < 1e-3, "{second}");
        // and near to where "now" is
        let near = own.all[lit].place.from - 30. ..own.all[lit].place.to + 30.;
        assert!(near.contains(&axis.x(second as f32)), "{second}");
        // rests and efforts take turns, and each goes on
        assert!(lit + 1 >= last, "{second}: {lit} after {last}");
        last = lit;
    }
}

#[test]
fn the_present_block_is_that_of_the_step() {
    let (own, axis) = blocks(&[(600, 50., 70.), (600, 90., 90.), (600, 50., 50.)]);
    let at = |second, share| own.at(second, axis.y(share));
    assert_eq!(
        [
            (0, 0.5),
            (599, 0.7),
            (600, 0.9),
            (1199, 0.9),
            (1200, 0.5),
            (1799, 0.5)
        ]
        .map(|(second, share)| at(second, share)),
        [0, 0, 1, 1, 2, 2].map(Some)
    );
}

#[test]
fn a_curve_in_small_steps_begins_a_block_where_it_has_climbed_enough() {
    // a per cent every ten seconds: 2.8 pixels high, and 4.2 wide
    let steps: Vec<_> = (0..90)
        .map(|i| (10, 40. + i as f32 / 2., 40. + i as f32 / 2.))
        .chain([(2700, 60., 60.)])
        .collect();
    let (own, _) = blocks(&steps);
    assert!((8..50).contains(&own.all.len()), "{}", own.all.len());
    for pair in own.all.windows(2) {
        let [a, b] = [&pair[0].top, &pair[1].top];
        assert!((a.at - b.at).abs() > 3., "{a:?}, {b:?}");
    }
    assert!(sides(&own).iter().all(|[from, to]| to - from > 7.99));
}

/// The heights from 648 to 824 as shares of those down to 928.
const OVER_KEYS: f32 = 176. / 280.;

#[test]
fn a_block_is_round_at_its_corners_and_stands_over_the_keys_on_a_pause() {
    let steps = [
        (1200, 50., 70.),
        (10, 150., 150.),
        (1190, 60., 60.),
        (1200, 10., 10.),
    ];
    let (own, axis) = blocks(&steps);
    let over_keys = blocks(&steps).0.lowered(824., OVER_KEYS);
    for (own, foot) in [(&own, axis.ground), (&over_keys, 824.)] {
        for i in 0..own.all.len() {
            let path = own.one(i);
            is_smooth(&path);
            let pieces = path.pieces();
            let gap = pieces[0].at(0.).distance(path.end().unwrap());
            assert!(gap < 1e-2, "it is open by {gap}");
            let [low, high] = path.bounds();
            assert!((high.y - foot).abs() < 1e-2 && low.y < foot - 7.9);
            let sides = [low.x, high.x];
            let top = &own.all[i].top;
            assert!((sides[0] - top.from).abs() < 1e-2 && (sides[1] - top.to).abs() < 1e-2);
        }
    }
    // the least block has a round top, and a wide one corners of 14
    let radii = |block| crate::path::check::radii(&own.one(block)).collect::<Vec<_>>();
    assert!(radii(1).iter().all(|own| (own - 4.).abs() < 1e-2));
    assert!(radii(2).iter().all(|own| (own - 14.).abs() < 1e-2));
    // the highest is where it was over the keys, and the last one, 19 high, is 12 high there
    let tops = |x: f32| [&own, &over_keys].map(|own| own.top(x).unwrap().round());
    assert_eq!(tops(axis.x(1205.)), [648.; 2]);
    assert_eq!(tops(1500.), [909., 812.]);
    // the others are all but one
    let count = |path: Path| path.pieces().len();
    let all = count(own.others(None));
    let but_one = count(own.others(Some(2)));
    assert_eq!(all, but_one + count(own.one(2)));
}

#[test]
fn every_workout_of_the_library_has_blocks_from_side_to_side() {
    for own in takeapull_store::open_library_workouts() {
        for ftp in [150, 270, 400] {
            let plan = Plan::new(&own.workout, Scaling::new(ftp));
            let axis = ride(&plan);
            let blocks = Blocks::new(&plan, &axis, LOOK);
            let ends = [
                blocks.runs[0].level.from,
                blocks.runs.last().unwrap().level.to,
            ];
            assert_eq!(ends, [44., 1556.], "{}", own.key);
            let runs = blocks.runs.windows(2);
            assert!(runs.clone().all(|own| own[0].level.to == own[1].level.from));
            assert!(
                blocks.all.iter().all(|own| own.top.width() > 7.98),
                "{}",
                own.key
            );
            // a step with a place wide enough is a block of its own, also beside one of the same height
            let wide = |step: &&PlannedStep| {
                step.power.is_some() && axis.x(step.duration_s as f32) - 44. >= 12.01
            };
            let count = plan.steps.iter().filter(wide).count();
            assert!(blocks.all.len() >= count, "{} has {count}", own.key);
        }
    }
}

#[test]
fn over_the_keys_every_height_is_lower_and_every_second_has_the_same_block() {
    // a slope, and a group without room for all its steps, whose efforts are hardly higher than its rests
    let mut steps = vec![(1200, 40., 70.)];
    for _ in 0..20 {
        steps.extend([(15, 100., 100.), (15, 96., 96.)]);
    }
    steps.push((1800, 60., 60.));
    let (own, axis) = blocks(&steps);
    assert!(own.all.len() < steps.len());
    let (low, ground) = (blocks(&steps).0.lowered(824., OVER_KEYS), axis.ground);
    for (own, low) in own.all.iter().zip(&low.all) {
        for (own, low) in [(own.top, low.top), (own.place, low.place)] {
            assert_eq!([own.from, own.to], [low.from, low.to]);
            for (own, low) in own.ends().into_iter().zip(low.ends()) {
                assert!(((ground - own) * OVER_KEYS - (824. - low)).abs() < 1e-2);
            }
        }
    }
    let over_keys = axis.lowered(OVER_KEYS);
    let (mut from, mut others) = (0, 0);
    for (seconds, share, to) in steps {
        let share = (share + to) / 200.;
        for second in from..from + seconds {
            let at = own.at(second, axis.y(share)).unwrap();
            assert_eq!(low.at(second, over_keys.y(share)), Some(at), "{second}");
            others +=
                u32::from(!(own.all[at].seconds[0]..own.all[at].seconds[1]).contains(&second));
        }
        from += seconds;
    }
    // some steps have no block of their own, and are shown by the nearest of their kind
    assert!(others > 0);
}
