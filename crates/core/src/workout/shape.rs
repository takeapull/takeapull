//! The shape of a workout, in one word, and the short code and the word of
//! its zone: what the names composed for a rider are made of, such as
//! `TH 5.0 DELTA`.

use std::fmt;
use std::str::FromStr;

use super::Category;
use crate::UnknownValue;

/// What the work of a workout looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Shape {
    /// One steady effort.
    Hold,
    /// Square intervals.
    Pull,
    /// Over-unders: a few percent above and below the target.
    Delta,
    /// Soft waves.
    Wave,
    /// A stepped ladder, or unequal intervals such as shrinking ones while
    /// the power rises.
    Step,
    /// A slow rise.
    Rise,
    /// Short bursts on a steady base.
    Kick,
    /// Short on and off efforts, such as 30/30 or 40/20.
    Switch,
    /// Recovery.
    Idle,
    /// A hard start, then a hold.
    Launch,
    /// Efforts with rests at about 85 % of FTP.
    Float,
    /// Two shapes in one workout.
    Mix,
}

impl Shape {
    pub const ALL: [Self; 12] = [
        Self::Hold,
        Self::Pull,
        Self::Delta,
        Self::Wave,
        Self::Step,
        Self::Rise,
        Self::Kick,
        Self::Switch,
        Self::Idle,
        Self::Launch,
        Self::Float,
        Self::Mix,
    ];

    /// The word in capitals, as a title shows it: `DELTA`.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Hold => "HOLD",
            Self::Pull => "PULL",
            Self::Delta => "DELTA",
            Self::Wave => "WAVE",
            Self::Step => "STEP",
            Self::Rise => "RISE",
            Self::Kick => "KICK",
            Self::Switch => "SWITCH",
            Self::Idle => "IDLE",
            Self::Launch => "LAUNCH",
            Self::Float => "FLOAT",
            Self::Mix => "MIX",
        }
    }

    /// The word in lower case, as a library key holds it: `delta`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hold => "hold",
            Self::Pull => "pull",
            Self::Delta => "delta",
            Self::Wave => "wave",
            Self::Step => "step",
            Self::Rise => "rise",
            Self::Kick => "kick",
            Self::Switch => "switch",
            Self::Idle => "idle",
            Self::Launch => "launch",
            Self::Float => "float",
            Self::Mix => "mix",
        }
    }
}

impl fmt::Display for Shape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// Reads the word in any case.
impl FromStr for Shape {
    type Err = UnknownValue;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|shape| shape.as_str().eq_ignore_ascii_case(s))
            .ok_or_else(|| UnknownValue {
                kind: "shape",
                value: s.to_owned(),
            })
    }
}

impl Category {
    /// The two-letter code of the zone, for the training categories: RC
    /// EN TP SW TH VO AN SP. `None` for mixed, tests and free rides.
    pub const fn code(self) -> Option<&'static str> {
        Some(match self {
            Self::Recovery => "RC",
            Self::Endurance => "EN",
            Self::Tempo => "TP",
            Self::SweetSpot => "SW",
            Self::Threshold => "TH",
            Self::Vo2max => "VO",
            Self::Anaerobic => "AN",
            Self::Sprint => "SP",
            _ => return None,
        })
    }

    /// The zone as a rider reads it, for the training categories: `Sweet
    /// spot`. `None` for mixed, tests and free rides.
    pub const fn word(self) -> Option<&'static str> {
        Some(match self {
            Self::Recovery => "Recovery",
            Self::Endurance => "Endurance",
            Self::Tempo => "Tempo",
            Self::SweetSpot => "Sweet spot",
            Self::Threshold => "Threshold",
            Self::Vo2max => "VO2 max",
            Self::Anaerobic => "Anaerobic",
            Self::Sprint => "Sprint",
            _ => return None,
        })
    }

    /// The category whose code this is, in any case.
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|c| c.code().is_some_and(|k| k.eq_ignore_ascii_case(code)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_read_their_word() {
        for shape in Shape::ALL {
            assert_eq!(shape.as_str().parse::<Shape>(), Ok(shape));
            assert_eq!(shape.label().parse::<Shape>(), Ok(shape));
            assert_eq!(shape.label(), shape.as_str().to_ascii_uppercase());
        }
        assert!("ladder".parse::<Shape>().is_err());
    }

    #[test]
    fn zone_codes() {
        let codes: Vec<_> = Category::ALL.iter().filter_map(|c| c.code()).collect();
        assert_eq!(codes, ["RC", "EN", "TP", "SW", "TH", "VO", "AN", "SP"]);
        assert_eq!(Category::from_code("th"), Some(Category::Threshold));
        assert_eq!(Category::from_code("XX"), None);
        assert_eq!(Category::Mixed.code(), None);
        for category in Category::ALL {
            assert_eq!(category.word().is_some(), category.code().is_some());
        }
    }
}
