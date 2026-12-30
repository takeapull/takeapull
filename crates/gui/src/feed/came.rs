//! When readings came from the sensors. Each of them sends a dot along its wire.
use super::event::Sensor;

/// After so many seconds a dot is at the end of the longest wire.
const KEEPS: f64 = 8.;
/// So many seconds are between two readings of a sensor that is made up, in the order of [`Sensor::ALL`]: a trainer like
/// the Cycplus T2 and a strap send like this.
const EVERY: [f64; 3] = [0.5, 0.5, 1.];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Came {
    /// The time now, by the clock that says when they came. It is not that of the ride and goes on when a ride begins.
    pub now: f64,
    at: [Vec<f64>; 3],
}

impl Came {
    /// The last ones of a sensor, the oldest first.
    pub fn of(&self, sensor: Sensor) -> &[f64] {
        &self.at[sensor as usize]
    }

    /// `last`: when the last one of each sensor came. Where there is none the link is new, and what came before is forgotten.
    pub fn hear(&mut self, now: f64, last: [Option<f64>; 3]) {
        self.now = now;
        for (own, last) in self.at.iter_mut().zip(last) {
            own.retain(|at| last.is_some() && now - at < KEEPS);
            own.extend(last.filter(|last| own.last().is_none_or(|own| own < last)));
        }
    }

    /// Those of sensors that are made up. `sends`: whether this one does so at this second.
    pub fn made_up(now: f64, sends: impl Fn(Sensor, f64) -> bool) -> Self {
        let at = Sensor::ALL.map(|sensor| {
            let every = EVERY[sensor as usize];
            let first = ((now - KEEPS).max(0.) / every).ceil() as u32;
            let last = (now / every).floor() as u32;
            let at = (first..=last).map(|i| f64::from(i) * every);
            at.filter(|at| sends(sensor, *at)).collect()
        });
        Self { now, at }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_reading_counts_once_and_a_new_link_begins_with_none() {
        let mut came = Came::default();
        let mut hear = |now, last| {
            came.hear(now, [Some(last), None, None]);
            came.of(Sensor::Power).to_vec()
        };
        assert_eq!(hear(1.0, 0.9), [0.9]);
        assert_eq!(hear(1.1, 0.9), [0.9]);
        assert_eq!(hear(1.5, 1.4), [0.9, 1.4]);
        // the oldest one has long been at the end of its wire
        assert_eq!(hear(9.2, 9.1), [1.4, 9.1]);
        came.hear(9.3, [None; 3]);
        assert!(came.of(Sensor::Power).is_empty());
    }

    #[test]
    fn made_up_ones_leave_a_gap_where_nothing_was_sent() {
        let sends = |sensor, at| sensor != Sensor::Heart || !(10. ..12.).contains(&at);
        let came = Came::made_up(13.7, sends);
        assert_eq!(came.of(Sensor::Heart), [6., 7., 8., 9., 12., 13.]);
        assert_eq!(came.of(Sensor::Power).last(), Some(&13.5));
        assert_eq!(came.of(Sensor::Power), came.of(Sensor::Cadence));
        assert_eq!(Came::made_up(0.2, sends).of(Sensor::Power), [0.]);
    }
}
