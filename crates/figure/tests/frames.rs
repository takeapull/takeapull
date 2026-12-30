//! The motion stays what it is. `tests/frames` has some frames of all kinds, and where every bone was in them: written
//! by the program in which the motion was designed, before this crate took over.

mod common;

use common::{RIDERS, model, rider};
use serde::Deserialize;
use std::fs;
use std::path::PathBuf;
use takeapull_figure::glam::{DAffine3, DMat3, DVec3};
use takeapull_figure::live::{Input, Seed};
use takeapull_figure::take::Take;
use takeapull_figure::{Pose, solver};

/// How far a point of a rider may be from its place, metres. The moves in the file are 32-bit numbers, which are good
/// for a fifth of it.
const LIMIT: f64 = 1e-6;

#[derive(Debug, Deserialize)]
struct Case {
    who: String,
    #[serde(flatten)]
    kind: Kind,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Kind {
    Loop {
        r#loop: String,
        crank: f64,
    },
    Mix {
        mix: Vec<(String, f64)>,
        crank: f64,
    },
    Live {
        live: Vec<(String, f64)>,
        seed: u32,
        at: Moment,
    },
}

#[derive(Debug, Deserialize)]
struct Moment {
    seconds: f64,
    turns: f64,
    breaths: f64,
    cadence: f64,
    effort: f64,
}

fn file(name: &str) -> PathBuf {
    [env!("CARGO_MANIFEST_DIR"), "tests", "frames", name]
        .iter()
        .collect()
}

/// The largest distance between the places that two moves give to a point of the box around a rider at rest. Moves are
/// straight, so no point in the box is further off than one of its corners.
fn far(a: DAffine3, b: DAffine3) -> f64 {
    let corners = (0..8).map(|i| {
        let pick = |bit: i32, low, high| if i >> bit & 1 == 0 { low } else { high };
        DVec3::new(pick(0, -0.5, 1.0), pick(1, -0.5, 0.5), pick(2, -0.2, 1.4))
    });
    corners
        .map(|p| a.transform_point3(p).distance(b.transform_point3(p)))
        .fold(0.0, f64::max)
}

#[test]
fn moves_are_those_of_the_reference() {
    let [her, him] = RIDERS.map(rider);
    let model = model();
    let cases = fs::read_to_string(file("cases.json")).unwrap();
    let cases: Vec<Case> = serde_json::from_str(&cases).unwrap();
    let numbers = fs::read(file("moves.f32")).unwrap();
    let numbers = numbers.as_chunks().0.iter();
    let mut numbers = numbers.map(|bytes| f64::from(f32::from_le_bytes(*bytes)));

    for case in &cases {
        let rider = if case.who == "her" { &her } else { &him };
        let moves = match &case.kind {
            Kind::Loop { r#loop, crank } => {
                solver::solve(&rider.body, &rider.pose(r#loop).unwrap().at(*crank))
            }
            Kind::Mix { mix, crank } => {
                let parts: Vec<_> = mix
                    .iter()
                    .map(|(name, share)| (rider.pose(name).unwrap(), *share))
                    .collect();
                solver::solve(&rider.body, &Pose::mix(&parts).unwrap().at(*crank))
            }
            Kind::Live { live, seed, at } => {
                let shares: Vec<_> = live
                    .iter()
                    .map(|(name, share)| (name.as_str(), *share))
                    .collect();
                let take = Take::new(rider, &model, &case.who, &shares, Seed(*seed)).unwrap();
                take.frame(&Input {
                    seconds: at.seconds,
                    turns: at.turns,
                    breaths: at.breaths,
                    cadence: at.cadence,
                    effort: at.effort,
                })
            }
        };
        for bone in rider.bones() {
            // the upper three rows of a 4 x 4 matrix, row by row
            let rows: [f64; 12] =
                std::array::from_fn(|_| numbers.next().expect("the file has all moves"));
            let row = |i: usize| DVec3::from_slice(&rows[4 * i..]);
            let turn = DMat3::from_cols(row(0), row(1), row(2)).transpose();
            let was = DAffine3::from_mat3_translation(turn, DVec3::new(rows[3], rows[7], rows[11]));
            let off = far(moves[bone], was);
            assert!(
                off < LIMIT,
                "{bone} is {:.4} mm off in {case:?}",
                1000.0 * off
            );
        }
    }
    assert_eq!(numbers.next(), None, "the file has more moves than cases");
    assert!(cases.len() > 20);
}
