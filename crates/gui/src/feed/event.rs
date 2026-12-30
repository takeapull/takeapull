//! What goes wrong on a ride of the script.
use anyhow::{Context, Result, ensure};
use std::{ops::Range, str::FromStr};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sensor {
    Power,
    Cadence,
    Heart,
}

impl Sensor {
    pub const ALL: [Self; 3] = [Self::Power, Self::Cadence, Self::Heart];
}

/// Something that goes wrong, from one second of the ride to another.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Lost(Sensor, Range<f64>),
    Pause(Range<f64>),
    /// The trainer does not hold the target, the rider does.
    ErgOff(Range<f64>),
    /// The rider gives so much of the target.
    Off(f64, Range<f64>),
    /// From this second on the trainer answers nothing that it is asked. That of the simulator does not let go either when
    /// the app closes.
    Deaf(f64),
}

/// `heart:1920-1980`, `pause:1950-1970` or `off:1900-1950:0.9`. Without its end an event lasts.
impl FromStr for Event {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Self> {
        let what =
            || format!("{text}? such as heart:1920-1980, pause:1950-1970 or off:1900-1950:0.9");
        let mut words = text.split(':');
        let (name, span) = (words.next().with_context(what)?, words.next());
        let (from, to) = span
            .with_context(what)?
            .split_once('-')
            .with_context(what)?;
        let from: f64 = from.parse().with_context(what)?;
        let to = if to.is_empty() {
            Ok(f64::INFINITY)
        } else {
            to.parse()
        };
        let span = from..to.with_context(what)?;
        ensure!(span.start < span.end, what());
        let event = match name {
            "power" => Self::Lost(Sensor::Power, span),
            "cadence" => Self::Lost(Sensor::Cadence, span),
            "heart" => Self::Lost(Sensor::Heart, span),
            "pause" => Self::Pause(span),
            "erg-off" => Self::ErgOff(span),
            "deaf" => {
                ensure!(
                    span.end.is_infinite(),
                    "a trainer that is deaf stays so, as in deaf:30-"
                );
                Self::Deaf(span.start)
            }
            "off" => {
                let share = words.next().with_context(what)?;
                Self::Off(share.parse().with_context(what)?, span)
            }
            _ => anyhow::bail!(what()),
        };
        ensure!(words.next().is_none(), what());
        Ok(event)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_read_from_words() {
        let event = |text: &str| text.parse::<Event>().unwrap();
        assert_eq!(
            event("heart:20-"),
            Event::Lost(Sensor::Heart, 20. ..f64::INFINITY)
        );
        assert_eq!(event("off:1-2.5:0.9"), Event::Off(0.9, 1. ..2.5));
        assert_eq!(event("deaf:30-"), Event::Deaf(30.));
        for wrong in [
            "",
            "heart",
            "legs:1-2",
            "off:1-2",
            "pause:5-3",
            "heart:1-2:3",
            "deaf:1-2",
        ] {
            assert!(wrong.parse::<Event>().is_err(), "{wrong}");
        }
    }
}
