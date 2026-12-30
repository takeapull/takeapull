//! The poses that a rider changes between, and the steps from one to another.

use crate::Error;
use serde::Serialize;
use std::str::FromStr;

/// A riding pose that the app can call for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)] // the names say it
pub enum Position {
    Hoods,
    Drops,
    Aero,
    /// Out of the saddle, the hands on the hoods.
    Standing,
    /// Out of the saddle, the hands in the drops.
    Climb,
    /// Sitting up, the hands on the tops.
    Recovery,
}

impl Position {
    /// How many there are.
    pub const COUNT: usize = 6;
    /// All of them.
    pub const ALL: [Self; Self::COUNT] = [
        Self::Hoods,
        Self::Drops,
        Self::Aero,
        Self::Standing,
        Self::Climb,
        Self::Recovery,
    ];

    /// The name in the data files.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Hoods => "hoods",
            Self::Drops => "drops",
            Self::Aero => "aero",
            Self::Standing => "standing",
            Self::Climb => "climb",
            Self::Recovery => "recovery",
        }
    }

    /// The same on the saddle: for a pose out of it the one with the hands at the same place.
    const fn seated(self) -> Self {
        match self {
            Self::Standing => Self::Hoods,
            Self::Climb => Self::Drops,
            _ => self,
        }
    }

    pub(super) fn is_seated(self) -> bool {
        self.seated() == self
    }
}

impl FromStr for Position {
    type Err = Error;

    fn from_str(name: &str) -> Result<Self, Error> {
        let known = Self::ALL.into_iter().find(|known| known.name() == name);
        known.ok_or_else(|| Error::new(format!("no change knows a pose {name:?}")))
    }
}

/// What a rider does in a step of a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Move {
    /// The hands go to another place, the rider sits.
    Grip,
    /// The rider gets out of the saddle.
    Rise,
    /// The rider sits down.
    Sit,
    /// The hands go to another place, each while its own leg comes up, and the rider stays out of the saddle.
    Strokes,
}

/// The steps from one pose to another, each with the pose that it leads to.
///
/// A grip changes on the saddle, and out of the saddle a rider gets from the twin and back to it. To the tops and from
/// them the hands go by the hoods: between tops and drops no share of the trunk leaves both arms room, and between tops
/// and aero the forearm comes down on the knee.
pub(super) fn route(from: Position, to: Position) -> Vec<(Move, Position)> {
    use Position::{Hoods, Recovery};
    if from == to {
        return Vec::new();
    }
    if !from.is_seated() && !to.is_seated() {
        return vec![(Move::Strokes, to)];
    }
    let (start, end) = (from.seated(), to.seated());
    let mut steps = Vec::new();
    if start != from {
        steps.push((Move::Sit, start));
    }
    if start != end {
        let ends = [start, end];
        if ends.contains(&Recovery) && !ends.contains(&Hoods) {
            steps.push((Move::Grip, Hoods));
        }
        steps.push((Move::Grip, end));
    }
    if end != to {
        steps.push((Move::Rise, to));
    }
    steps
}

/// Whether one step leads from the one pose to the other in which the hands go one after the other.
pub(super) fn hands_take_turns(from: Position, to: Position) -> bool {
    matches!(route(from, to)[..], [(Move::Grip | Move::Strokes, _)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use Move::{Grip, Rise, Sit, Strokes};
    use Position::{Aero, Climb, Drops, Hoods, Recovery, Standing};

    #[test]
    fn every_change_has_its_steps() {
        type Steps = &'static [(Move, Position)];
        let steps: [(Position, Position, Steps); 15] = [
            (Hoods, Drops, &[(Grip, Drops)]),
            (Aero, Hoods, &[(Grip, Hoods)]),
            (Drops, Aero, &[(Grip, Aero)]),
            (Hoods, Recovery, &[(Grip, Recovery)]),
            (Drops, Recovery, &[(Grip, Hoods), (Grip, Recovery)]),
            (Recovery, Aero, &[(Grip, Hoods), (Grip, Aero)]),
            (Hoods, Standing, &[(Rise, Standing)]),
            (Climb, Drops, &[(Sit, Drops)]),
            (Standing, Climb, &[(Strokes, Climb)]),
            (Climb, Standing, &[(Strokes, Standing)]),
            (Aero, Standing, &[(Grip, Hoods), (Rise, Standing)]),
            (Climb, Hoods, &[(Sit, Drops), (Grip, Hoods)]),
            (Standing, Recovery, &[(Sit, Hoods), (Grip, Recovery)]),
            (
                Recovery,
                Climb,
                &[(Grip, Hoods), (Grip, Drops), (Rise, Climb)],
            ),
            (
                Climb,
                Recovery,
                &[(Sit, Drops), (Grip, Hoods), (Grip, Recovery)],
            ),
        ];
        for (from, to, expected) in steps {
            assert_eq!(route(from, to), expected, "{from:?} to {to:?}");
        }
        for from in Position::ALL {
            for to in Position::ALL {
                let last = route(from, to).last().map_or(from, |step| step.1);
                assert_eq!(last, to);
                assert_eq!(from == to, route(from, to).is_empty());
            }
        }
    }
}
