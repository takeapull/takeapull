//! What a sensor has said last.
use super::pace::Clock;
use crate::feed::{Reading, event::Sensor};
use takeapull_ride::{Live, State};

/// A sensor that has sent nothing for so many seconds is lost, also where the engine has not said so.
const LOST: f64 = 5.;
/// For so many seconds a value is that of now. The engine has the same.
const HOLDS: f64 = 2.;

/// The last value of a sensor.
#[derive(Clone, Copy, Debug, Default)]
pub struct Heard {
    last: Option<f64>,
    /// Until when there was something.
    until: Option<f64>,
    /// The engine has said that it is lost.
    dropped: bool,
}

impl Heard {
    /// The value of the second that is over at `until`.
    pub fn hear(&mut self, until: f64, value: Option<f64>) {
        if value.is_some() {
            (self.last, self.until) = (value, Some(until));
        }
    }

    pub fn drop(&mut self, dropped: bool) {
        self.dropped = dropped;
        // when it is back, what it said before is over
        self.last = None;
    }

    pub fn reading(&self, now: f64) -> Reading {
        let Some(until) = self.until else {
            return Reading::NEVER;
        };
        let silent = (now - until).max(0.);
        let lost = (self.dropped || silent >= LOST).then_some(silent);
        Reading {
            value: self.last.filter(|_| lost.is_none()),
            lost,
        }
    }
}

/// What the sensors say while nobody rides. Like on the ride they are heard once a second, but nobody waits for the first
/// word of one.
#[derive(Default)]
pub struct Air {
    seconds: u32,
    heard: [Heard; 3],
}

impl Air {
    pub fn listen(&mut self, clock: &Clock, state: &State) {
        let now = clock.now();
        let second = now as u32;
        let is_over = second > self.seconds;
        self.seconds = second;
        for (sensor, value) in Sensor::ALL.into_iter().zip(values(state, clock)) {
            let own = &mut self.heard[sensor as usize];
            if is_over {
                own.hear(second.into(), value);
            } else if own.until.is_none() {
                own.hear(now, value);
            }
        }
    }

    pub fn reading(&self, sensor: Sensor, now: f64) -> Reading {
        self.heard[sensor as usize].reading(now)
    }
}

/// What the sensors in use say now, in the order of [`Sensor::ALL`].
pub fn values(state: &State, clock: &Clock) -> [Option<f64>; 3] {
    let [trainer, heart] = [&state.trainer, &state.heart_rate];
    let of = |sensor| match sensor {
        Sensor::Power | Sensor::Cadence => &trainer.live,
        Sensor::Heart => &heart.live,
    };
    Sensor::ALL.map(|sensor| value(sensor, of(sensor), clock))
}

/// When the last reading of each of them came. None of one that is not linked.
pub fn came(state: &State, clock: &Clock) -> [Option<f64>; 3] {
    let [trainer, heart] = [&state.trainer.live, &state.heart_rate.live];
    let own = [
        trainer.power_w.map(|own| own.0),
        trainer.cadence_rpm.map(|own| own.0),
        heart.heart_rate_bpm.map(|own| own.0),
    ];
    own.map(|at| at.map(|at| clock.of(at)))
}

/// What one of them says now.
pub fn value(sensor: Sensor, live: &Live, clock: &Clock) -> Option<f64> {
    let own = match sensor {
        Sensor::Power => live.power_w.map(|own| (own.0, f64::from(own.1))),
        Sensor::Cadence => live.cadence_rpm,
        Sensor::Heart => live.heart_rate_bpm.map(|own| (own.0, f64::from(own.1))),
    };
    let own = own.filter(|own| clock.now() - clock.of(own.0) < HOLDS);
    own.map(|own| own.1)
}
