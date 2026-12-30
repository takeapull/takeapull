//! The two riders of the app, built in.
//!
//! The files lie in `data/` of this crate, and `data/README.md` describes them. They are part of the program, so
//! nothing is read from a disk. A program with riders of its own gives their texts to [`Rider::from_json`],
//! [`Model::from_json`] and [`Paths::from_json`].

use crate::change::{Paths, Positions};
use crate::live::Model;
use crate::{Error, Rider};

/// The names of the riders in all files: the female one, `rider-female` in the folder of models, and the male one.
pub const RIDERS: [&str; 2] = ["her", "him"];

/// `body.json`: the joints of the riders at rest.
pub const BODY: &str = include_str!("../data/body.json");
/// `poses.json`: the riding poses.
pub const POSES: &str = include_str!("../data/poses.json");
/// `grips.json`: wrists and fingers at each place on the bar.
pub const GRIPS: &str = include_str!("../data/grips.json");
/// `live.json`: what makes a pose alive.
pub const LIVE: &str = include_str!("../data/live.json");
/// `paths.json`: the ways of the hands from place to place on the bar.
pub const PATHS: &str = include_str!("../data/paths.json");

/// One of the [`RIDERS`].
///
/// # Errors
///
/// If there is no rider of this name.
pub fn rider(who: &str) -> Result<Rider, Error> {
    Rider::from_json(who, BODY, GRIPS, POSES)
}

/// The living model, which holds both riders.
///
/// # Errors
///
/// None in practice: a test reads the text.
pub fn model() -> Result<Model, Error> {
    Model::from_json(LIVE)
}

/// All that one of the [`RIDERS`] needs to change poses. It takes some milliseconds: how much of its way the trunk goes
/// with the first hand is found here, for each change.
///
/// # Errors
///
/// If there is no rider of this name.
pub fn positions(who: &str, rider: &Rider, model: &Model) -> Result<Positions, Error> {
    Positions::new(rider, model, Paths::from_json(who, PATHS)?, who)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_riders_are_whole() {
        let model = model().unwrap();
        for who in RIDERS {
            let rider = rider(who).unwrap();
            assert!(positions(who, &rider, &model).is_ok());
        }
        assert!(rider("nobody").is_err());
    }
}
