//! The rhythm of the legs while the trainer is checked, as the ride screen shows it: now, over the last seconds, and for how
//! long nothing has come.
use crate::feed::{GoesOn, REMEMBERS, Reading, Tick, came::Came, event::Sensor};
use std::collections::VecDeque;
use takeapull_figure::change::Position;

/// For so many seconds a reading counts as that of now.
const HOLDS: f64 = 2.;
/// A trainer that has sent nothing for so many seconds is lost, also with its link up. The ride has the same.
const LOST: f64 = 5.;

#[derive(Default)]
pub struct Rhythms {
    /// Seconds since the check came onto the screen.
    gone: f64,
    /// Those of the seconds that are over, the newest last.
    before: VecDeque<Option<f32>>,
    now: Option<f64>,
    /// When there was one last.
    until: Option<f64>,
    /// The link is gone.
    cut: bool,
}

impl Rhythms {
    /// `now`: what the trainer says. `cut`: it has no link.
    pub fn go_on(&mut self, seconds: f64, now: Option<f64>, cut: bool) {
        let second = self.gone as usize;
        self.gone += seconds;
        for _ in second..self.gone as usize {
            self.before.push_back(now.map(|own| own as f32));
        }
        while self.before.len() > REMEMBERS {
            self.before.pop_front();
        }
        if now.is_some() {
            self.until = Some(self.gone);
        }
        (self.now, self.cut) = (now, cut);
    }

    /// Whether the pedals turn. Without a reading nobody knows, and they stand.
    pub fn turns(&self) -> bool {
        self.now.is_some_and(|own| own > 0.)
    }

    fn reading(&self) -> Reading {
        let Some(until) = self.until else {
            return Reading::NEVER;
        };
        let silent = match self.now {
            Some(_) => 0.,
            None => self.gone - until + HOLDS,
        };
        let is_lost = self.now.is_none() && (self.cut || silent >= LOST);
        Reading {
            value: self.now,
            lost: is_lost.then_some(silent),
        }
    }

    /// What the ride screen has in common with the check. `base`: what is the same on any ride.
    pub fn tick(&self, base: Tick) -> Tick {
        let count = self.gone as usize;
        let sends = |sensor, at: f64| {
            let ago = count.saturating_sub(at as usize + 1);
            let second = self.before.iter().rev().nth(ago).copied().flatten();
            let own = if at as usize >= count {
                self.now.is_some()
            } else {
                second.is_some()
            };
            sensor == Sensor::Cadence && own
        };
        Tick {
            seconds: self.gone,
            waits: false,
            paused: false,
            goes_on: GoesOn::ByKey,
            may_brake: false,
            let_go: None,
            unsaved: false,
            over: false,
            target_w: None,
            average_w: None,
            power: Reading::NEVER,
            cadence: self.reading(),
            heart: Reading::NEVER,
            came: Came::made_up(self.gone, sends),
            cadence_before: self.before.iter().copied().collect(),
            pose: Position::Hoods,
            ..base
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The silence on the screen after so many seconds of a rhythm and so many without a reading.
    fn silent(ridden: usize, without: usize, cut: bool) -> Option<f64> {
        let mut own = Rhythms::default();
        (0..ridden).for_each(|_| own.go_on(1., Some(85.), false));
        (0..without).for_each(|_| own.go_on(1., None, cut));
        assert!(without == 0 || !own.turns());
        own.reading().lost
    }

    #[test]
    fn a_link_that_is_gone_is_lost_at_once_and_a_silent_trainer_after_some_seconds() {
        assert_eq!(silent(9, 0, false), None);
        assert_eq!(silent(9, 1, true), Some(3.));
        assert_eq!([2, 3].map(|own| silent(9, own, false)), [None, Some(5.)]);
        assert_eq!(silent(9, 10, true), Some(12.));
        // nobody misses what was never there
        assert_eq!(silent(0, 9, true), Some(f64::INFINITY));
    }

    #[test]
    fn it_remembers_the_seconds_that_are_over() {
        let mut own = Rhythms::default();
        for i in 0..3000 {
            own.go_on(0.25, (i < 2990).then_some(f64::from(i)), false);
        }
        assert_eq!(own.before.len(), REMEMBERS);
        let last = own.before.range(REMEMBERS - 4..).copied();
        assert_eq!(last.collect::<Vec<_>>(), [Some(2987.), None, None, None]);
    }
}
