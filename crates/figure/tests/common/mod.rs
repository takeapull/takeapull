//! What the tests of motion share: the riders and a measure for moves.
#![allow(dead_code)] // no test needs all of it

use takeapull_figure::change::Paths;
use takeapull_figure::live::Model;
use takeapull_figure::{Bone, Moves, Rider, data};

pub use takeapull_figure::data::RIDERS;

pub fn rider(who: &str) -> Rider {
    data::rider(who).unwrap()
}

pub fn paths(who: &str) -> Paths {
    Paths::from_json(who, data::PATHS).unwrap()
}

pub fn model() -> Model {
    data::model().unwrap()
}

/// How far apart two sets of moves are, metres: the largest difference of a number of a move. No point of a rider is
/// further than about one metre from 0, so no point is off by much more.
pub fn apart(rider: &Rider, a: &Moves, b: &Moves) -> f64 {
    let off = |bone: Bone| {
        let (a, b) = (a[bone].to_cols_array(), b[bone].to_cols_array());
        a.iter()
            .zip(b)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max)
    };
    rider.bones().map(off).fold(0.0, f64::max)
}
