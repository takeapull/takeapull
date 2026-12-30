//! A hand that is given a place of its own goes there, whatever the pose holds.

mod common;

use common::{RIDERS, apart, rider};
use takeapull_figure::hands::{Hand, Hands, Hold, Skins};
use takeapull_figure::{Moment, Rider, Sides, solver};

/// Each hand as this hold has it.
fn each(hold: &Hold) -> Sides<Hand> {
    let mut skins = Skins::default();
    match hold.place() {
        Some(place) => skins.laid[place as usize] = 1.0,
        None => skins.open = 1.0,
    }
    Sides::from_fn(|side| {
        let grip = &hold.hands[side];
        Hand {
            wrist: grip.wrist,
            turn: grip.turn,
            fingers: grip.fingers,
            skins,
        }
    })
}

/// Every loop at a few angles of the crank, with what its hands hold.
fn loops(rider: &Rider, test: impl Fn(&str, &Moment<'_>, &Hold)) {
    for (name, pose) in &rider.poses {
        let [(hold, _)] = &pose.hands[..] else {
            panic!("{name} holds more than one place")
        };
        for crank in [0.4, 2.3, 5.1] {
            test(name, &pose.at(crank), hold);
        }
    }
}

#[test]
fn a_hand_given_as_the_pose_has_it_changes_nothing() {
    for who in RIDERS {
        let rider = rider(who);
        loops(&rider, |name, now, hold| {
            let given = Moment {
                hands: Hands::Each(each(hold)),
                ..now.clone()
            };
            let moves = |now| solver::solve(&rider.body, now);
            let off = apart(&rider, &moves(now), &moves(&given));
            assert!(off < 1e-12, "{who}, {name}: {off:e} m");
        });
    }
}
