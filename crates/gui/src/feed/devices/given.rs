//! What there is of the trainer and the strap when a picture, a test or a ride on the simulator begins.
use crate::feed::event::Sensor;
use anyhow::{Context, Result, bail, ensure};
use std::{ops::Range, str::FromStr};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    /// The rider's own one is known and answers, and a stranger's is nearby too.
    Here,
    /// The rider's own one is known and not on the air: a trainer that sleeps.
    Silent,
    /// The rider's own one is known and on the air, and does not let itself be connected.
    Held,
    /// None is known yet, and there are some nearby.
    New,
    /// None is known, and only one is nearby.
    Alone,
    /// None is known, and nothing answers.
    Nobody,
    /// None is known, and the pedals of two trainers turn.
    Two,
}

/// `heart:silent`: what there is of one of them. `trainer:new@4-20`: and between which seconds the rider's own one is awake.
#[derive(Clone, Debug, PartialEq)]
pub struct Given {
    pub sensor: Sensor,
    pub case: Case,
    pub awake: Range<f64>,
}

impl Given {
    pub const fn new(sensor: Sensor, case: Case) -> Self {
        Self {
            sensor,
            case,
            awake: 0. ..f64::INFINITY,
        }
    }

    /// The same, and it wakes up after so many seconds.
    pub const fn after(self, seconds: f64) -> Self {
        Self {
            awake: seconds..f64::INFINITY,
            ..self
        }
    }

    /// What is said of this sensor. The last word counts.
    pub fn of(given: &[Self], sensor: Sensor) -> Option<&Self> {
        given.iter().rev().find(|own| own.sensor == sensor)
    }
}

impl Case {
    /// Whether the rider has used his own one before.
    pub const fn is_known(self) -> bool {
        matches!(self, Self::Here | Self::Silent | Self::Held)
    }

    /// Whether there is a stranger's too.
    pub const fn has_stranger(self) -> bool {
        !matches!(self, Self::Alone | Self::Nobody)
    }

    /// Whether the rider's own one can be connected.
    pub const fn answers(self) -> bool {
        !matches!(self, Self::Silent | Self::Held | Self::Nobody)
    }
}

impl FromStr for Given {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Self> {
        let what = || format!("{text}? such as trainer:new@4, trainer:two or heart:silent");
        let (sensor, case) = text.split_once(':').with_context(what)?;
        let sensor = match sensor {
            "trainer" => Sensor::Power,
            "heart" => Sensor::Heart,
            _ => bail!(what()),
        };
        let (case, awake) = case.split_once('@').unwrap_or((case, "0"));
        let (from, to) = awake.split_once('-').unwrap_or((awake, "inf"));
        let [from, to] = [from, to].map(|own| own.parse::<f64>().with_context(what));
        let case = match case {
            "here" => Case::Here,
            "silent" => Case::Silent,
            "held" => Case::Held,
            "new" => Case::New,
            "alone" => Case::Alone,
            "nobody" => Case::Nobody,
            "two" if sensor == Sensor::Power => Case::Two,
            _ => bail!(what()),
        };
        let awake = from?..to?;
        ensure!(awake.start >= 0. && awake.start < awake.end, what());
        Ok(Self {
            sensor,
            case,
            awake,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_said_in_a_few_letters() {
        let own: Given = "trainer:new@4-20".parse().unwrap();
        assert_eq!((own.sensor, own.case), (Sensor::Power, Case::New));
        assert_eq!(own.awake, 4. ..20.);
        assert!("trainer:two".parse::<Given>().is_ok());
        for wrong in [
            "heart",
            "legs:new",
            "cadence:new",
            "heart:new@x",
            "heart:new@9-4",
            "heart:late",
            "heart:two",
        ] {
            assert!(wrong.parse::<Given>().is_err(), "{wrong}");
        }
    }
}
