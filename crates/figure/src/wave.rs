//! Numbers that swing with the cranks.

use crate::{Error, Side, Sides};
use glam::DVec2;
use serde::Deserialize;
use std::iter::Sum;
use std::ops::{Add, Mul};

/// A number over one turn of the crank: a mean, a swing that comes once a turn and one that comes twice.
///
/// The data files say it as `[mean, size, peak, size, peak]` with the peaks in degrees of the crank. One number
/// alone stands still, three swing once a turn, five also twice.
///
/// Here each swing is an arrow, as long as its size and pointing where its peak is. Several waves are then mixed
/// by adding their arrows, so a peak never jumps on the way from one to another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(try_from = "Vec<f64>")]
pub struct Wave {
    mean: f64,
    once: DVec2,
    twice: DVec2,
}

impl Wave {
    /// The mean over the turn.
    pub fn mean(self) -> f64 {
        self.mean
    }

    /// How far the number is from its mean.
    pub fn swing(self, at: Phase) -> f64 {
        self.once.dot(at.once) + self.twice.dot(at.twice)
    }

    /// The number at a place of the turn.
    pub fn at(self, at: Phase) -> f64 {
        self.mean + self.swing(at)
    }
}

impl TryFrom<Vec<f64>> for Wave {
    type Error = Error;

    fn try_from(numbers: Vec<f64>) -> Result<Self, Error> {
        let (mean, once, twice) = match numbers[..] {
            [mean] => (mean, [0.0; 2], [0.0; 2]),
            [mean, size, peak] => (mean, [size, peak], [0.0; 2]),
            [mean, size, peak, size2, peak2] => (mean, [size, peak], [size2, peak2]),
            _ => {
                let n = numbers.len();
                return Err(Error::new(format!("a wave has 1, 3 or 5 numbers, not {n}")));
            }
        };
        let arrow =
            |[size, peak]: [f64; 2], times| size * DVec2::from_angle(times * peak.to_radians());
        Ok(Self {
            mean,
            once: arrow(once, 1.0),
            twice: arrow(twice, 2.0),
        })
    }
}

impl Add for Wave {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self {
            mean: self.mean + other.mean,
            once: self.once + other.once,
            twice: self.twice + other.twice,
        }
    }
}

impl Mul<f64> for Wave {
    type Output = Self;

    fn mul(self, share: f64) -> Self {
        Self {
            mean: self.mean * share,
            once: self.once * share,
            twice: self.twice * share,
        }
    }
}

impl Sum for Wave {
    fn sum<I: Iterator<Item = Self>>(waves: I) -> Self {
        waves.fold(Self::default(), Add::add)
    }
}

/// A place in the turn of a crank, as a [`Wave`] reads it.
#[derive(Clone, Copy, Debug)]
pub struct Phase {
    once: DVec2,
    twice: DVec2,
}

impl Phase {
    /// From the angle of the crank, radians; any number of turns.
    pub fn new(angle: f64) -> Self {
        let once = DVec2::from_angle(angle);
        Self {
            once,
            twice: once.rotate(once),
        }
    }

    /// Where the crank of each side is when the right one is here: a limb reads its waves at its own crank.
    pub fn sides(self) -> Sides<Self> {
        Sides::from_fn(|side| match side {
            Side::Right => self,
            Side::Left => Self {
                once: -self.once, // half a turn on
                twice: self.twice,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wave_is_what_the_data_files_say() {
        let numbers = [3.0, 2.0, 40.0, 0.5, 100.0];
        let wave: Wave = serde_json::from_str("[3, 2, 40, 0.5, 100]").unwrap();
        for i in 0..50 {
            let a = 0.7 * f64::from(i);
            let cos = |times: f64, peak: f64| (times * (a - peak.to_radians())).cos();
            let want =
                numbers[0] + numbers[1] * cos(1.0, numbers[2]) + numbers[3] * cos(2.0, numbers[4]);
            assert!((wave.at(Phase::new(a)) - want).abs() < 1e-12);
            let left = wave.at(Phase::new(a).sides().left);
            assert!((left - wave.at(Phase::new(a + std::f64::consts::PI))).abs() < 1e-12);
        }
        assert!(serde_json::from_str::<Wave>("[1, 2]").is_err());
    }
}
