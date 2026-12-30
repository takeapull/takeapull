//! What a mix of poses has to be, whatever the numbers of the poses are: a rider spends every change of position in one.

mod common;

use common::{RIDERS, apart, model, rider};
use serde_json::Value;
use takeapull_figure::data::LIVE;
use takeapull_figure::live::{Input, Model, Seed};
use takeapull_figure::take::Take;
use takeapull_figure::{Pose, solver};

#[test]
fn the_order_of_the_poses_does_not_matter() {
    let model = model();
    let names: Vec<_> = model.poses.keys().map(String::as_str).collect();
    let input = Input {
        seconds: 41.3,
        turns: 55.1,
        breaths: 19.8,
        cadence: 70.0,
        effort: 1.0,
    };
    for who in RIDERS {
        let rider = rider(who);
        let moves = |shares: &[(&str, f64)]| {
            let take = Take::new(&rider, &model, who, shares, Seed(7)).unwrap();
            take.frame(&input)
        };
        for &a in &names {
            for &b in names.iter().filter(|&&b| b != a) {
                let off = apart(
                    &rider,
                    &moves(&[(a, 0.35), (b, 0.65)]),
                    &moves(&[(b, 0.65), (a, 0.35)]),
                );
                assert!(off < 1e-12, "{who}, {a} and {b}: {off:e} m");
            }
        }
    }
}

#[test]
fn a_pose_mixed_with_itself_is_that_pose() {
    for who in RIDERS {
        let rider = rider(who);
        for (name, pose) in &rider.poses {
            let mixed = Pose::mix(&[(pose, 0.3), (pose, 0.7)]).unwrap();
            for crank in [0.3, 2.1, 4.4] {
                let moves = |pose: &Pose| solver::solve(&rider.body, &pose.at(crank));
                let off = apart(&rider, &moves(pose), &moves(&mixed));
                assert!(off < 1e-12, "{who}, {name}: {off:e} m");
            }
        }
    }
    // the accepted ride of hers is the one that turns the bones of the arms about themselves
    assert!(rider("her").pose("accepted").unwrap().twist.is_some());
}

#[test]
fn what_a_pose_does_not_say_counts_as_what_it_means() {
    let model = model();
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-12, "{a} is not {b}");
    for who in RIDERS {
        let life = |shares: &[(&str, f64)]| model.life(who, shares).unwrap();
        let (hoods, recovery) = (life(&[("hoods", 1.0)]), life(&[("recovery", 1.0)]));
        for (a, b) in [("hoods", "recovery"), ("recovery", "hoods")] {
            let half = life(&[(a, 0.5), (b, 0.5)]);
            near(half.home(&model), 0.675);
            near(half.deep(), 1.125);
            near(half.low_share(), (1.0 + recovery.low_share()) / 2.0);
            assert_eq!(half.cadence(&model), hoods.cadence(&model));
        }
    }
}

#[test]
fn a_rider_stands_by_the_lean_of_the_poses_that_stand() {
    let model = model();
    for who in RIDERS {
        let up = |shares: &[(&str, f64)]| model.life(who, shares).unwrap().stands.mode.up();
        let (standing, climb) = (up(&[("standing", 1.0)]), up(&[("climb", 1.0)]));
        assert_eq!(up(&[("hoods", 0.9), ("standing", 0.1)]), standing);
        let both = up(&[("hoods", 0.5), ("standing", 0.2), ("climb", 0.3)]);
        assert!((both - (0.4 * standing + 0.6 * climb)).abs() < 1e-12);
    }

    let mut without: Value = serde_json::from_str(LIVE).unwrap();
    let mode = &mut without["poses"]["standing"]["her"]["signal"]["lean"]["mode"];
    let pelvis = mode["Pelvis"].as_object_mut().unwrap();
    pelvis.remove("z").unwrap();
    let error = Model::from_json(&without.to_string()).unwrap_err();
    assert!(error.to_string().contains("Pelvis"), "{error}");
}
