//! What is heard on a ride: a quiet tick in each of the last three seconds of a step, and a tone when the next one begins.
//!
//! [`Cues`] says when, from the state of the ride alone. [`sound`] makes the tones out of numbers, and [`speaker`] is the
//! only place that knows of a loudspeaker.
pub mod sound;
pub mod speaker;
#[cfg(test)]
mod tests;

use crate::feed::Step;
use sound::Tone;

/// Seconds before the end of a step from which on every one of them has a tick.
const TICKS: u32 = 3;
/// A step shorter than this has none: they would be most of it.
const LEAST: u32 = 10;
/// Seconds before the end of a step at which the loudspeaker is told that it is needed soon.
const SOON: u32 = 4;

/// Something to be heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    /// Nothing yet, but in a second there will be.
    Soon,
    Tick,
    /// Another step begins, or the ride is over.
    Change,
}

impl Cue {
    pub fn tone(self) -> Option<Tone> {
        match self {
            Self::Soon => None,
            Self::Tick => Some(Tone::Tick),
            Self::Change => Some(Tone::Change),
        }
    }
}

/// Listens to a ride from its beginning, or from anywhere in it.
#[derive(Default)]
pub struct Cues {
    /// The second of the workout at which the step began, None at the end of the ride, and how many seconds were left. It
    /// is of the last moment that was no pause.
    before: Option<(Option<u32>, u32)>,
}

impl Cues {
    /// What is to be heard at this moment of the ride, if that is not what the last one had already.
    /// `step`: the one that is ridden, None at the end.
    pub fn hear(&mut self, step: Option<Step>, paused: bool) -> Option<Cue> {
        // a pause is silent, and a step that began in it, because one was skipped, is heard when the ride goes on
        if paused {
            return None;
        }
        let begins = step.map(|step| step.begins_s);
        let left = step.map_or(0, |step| step.remaining_s);
        let before = self.before.replace((begins, left))?;
        if before.0 != begins {
            return Some(Cue::Change);
        }
        let step = step.filter(|_| before.1 != left)?;
        match left {
            SOON => Some(Cue::Soon),
            1..=TICKS if step.duration_s >= LEAST => Some(Cue::Tick),
            _ => None,
        }
    }
}
