//! Whether the rider is off the target. Power is never even, so he is only when he misses it by much and for a while.

use crate::feed::Tick;

/// What counts, and for how many seconds. A miss is measured in per cent of the target and in watts, and counts from the
/// greater of the two on: at 5 that is 5 %, and below 100 W it is 5 W.
#[derive(Clone, Copy, Debug)]
pub struct Rule {
    /// He is off the target from this on, if it lasts for so long.
    pub off: f32,
    pub off_after: f64,
    /// And on it again below this.
    pub on: f32,
    pub on_after: f64,
    /// Neither a new step is judged at once nor the ride after a pause: the trainer has to reach its target first.
    pub settles: f64,
}

/// How much more he gives than is asked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Off {
    pub percent: f32,
    pub watts: f32,
}

impl Off {
    /// So much it is of both.
    fn least(self) -> f32 {
        self.percent.abs().min(self.watts.abs())
    }
}

/// How far this power is off the target, if that can be judged: not on a pause, not where there is no target, and not at
/// the beginning of a step or after a pause.
pub fn off(power: Option<f64>, tick: &Tick, rule: Rule) -> Option<Off> {
    let (power, target, step) = (power?, tick.target_w?, tick.step?);
    let ridden = step.duration_s - step.remaining_s;
    let ridden = tick.since_pause().map_or(ridden, |own| own.min(ridden));
    let judged = !tick.paused && f64::from(ridden) >= rule.settles;
    judged.then_some(Off {
        percent: (100. * (power / target - 1.)) as f32,
        watts: (power - target) as f32,
    })
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Miss {
    off: bool,
    /// Since when it looks as if that were to change.
    since: Option<f64>,
}

impl Miss {
    /// `own`: how far he is off it, None if that cannot be judged now. Gives it back, in per cent, as long as that counts.
    pub fn go_on(&mut self, own: Option<Off>, now: f64, rule: Rule) -> Option<f32> {
        let Some(own) = own else {
            *self = Self::default();
            return None;
        };
        let (changes, after) = if self.off {
            (own.least() < rule.on, rule.on_after)
        } else {
            (own.least() >= rule.off, rule.off_after)
        };
        if !changes {
            self.since = None;
        } else if now - *self.since.get_or_insert(now) >= after {
            (self.off, self.since) = (!self.off, None);
        }
        self.off.then_some(own.percent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feed::script::{self, Script};
    use takeapull_core::metrics::SETTLE_S;

    const RULE: Rule = Rule {
        off: 5.,
        off_after: 3.,
        on: 3.,
        on_after: 1.,
        settles: SETTLE_S as f64,
    };

    #[test]
    fn it_takes_a_while_to_be_off_and_to_be_back() {
        let mut miss = Miss::default();
        // at 200 W
        let mut at = |percent: Option<f32>, now| {
            let off = percent.map(|percent| Off {
                percent,
                watts: 2. * percent,
            });
            miss.go_on(off, now, RULE)
        };
        assert_eq!(at(Some(-6.), 0.), None);
        assert_eq!(at(Some(-6.), 2.9), None);
        // a moment within the bounds, and it begins anew
        assert_eq!(at(Some(-4.), 3.), None);
        assert_eq!(at(Some(-6.), 3.5), None);
        assert_eq!(at(Some(-7.), 6.5), Some(-7.));
        // less, but not yet back
        assert_eq!(at(Some(-4.), 20.), Some(-4.));
        assert_eq!(at(Some(-2.), 21.), Some(-2.));
        assert_eq!(at(Some(1.), 22.), None);
        // a new step ends it at once
        assert_eq!(at(Some(8.), 30.), None);
        assert_eq!(at(Some(8.), 33.), Some(8.));
        assert_eq!(at(None, 34.), None);
        assert_eq!(at(Some(8.), 35.), None);
    }

    #[test]
    fn a_low_target_leaves_five_watts() {
        let is_off = |target: f64, power: f64| {
            let mut miss = Miss::default();
            let own = Off {
                percent: (100. * (power / target - 1.)) as f32,
                watts: (power - target) as f32,
            };
            miss.go_on(Some(own), 0., RULE);
            miss.go_on(Some(own), 3., RULE).is_some()
        };
        // 8 % of 50 W are 4 W, which nobody can hold any better
        assert!(!is_off(50., 46.) && !is_off(50., 54.) && is_off(50., 44.9));
        assert!(!is_off(100., 95.1) && is_off(100., 94.9));
        assert!(!is_off(300., 286.) && is_off(300., 284.9) && is_off(300., 315.1));
    }

    #[test]
    fn nobody_is_off_a_target_that_is_new_or_missing_or_waits() {
        // a tenth too little for more than two steps, and a pause
        let events = ["off:1900-2200:0.9", "pause:2100-2110"];
        let events = events.map(|text| text.parse().unwrap());
        let workout = script::workout("th-delta-60-3x9").unwrap();
        let mut script = Script::new(workout, Vec::new(), None, events.into());
        let mut miss = Miss::default();
        let mut off = 0;
        for tenth in 19050..21900 {
            let now = f64::from(tenth) / 10.;
            let mut tick = script.at(now);
            let shown = tick.power.value;
            let own = miss.go_on(super::off(shown, &tick, RULE), now, RULE);
            off += usize::from(own.is_some());
            let step = tick.step.unwrap();
            let fresh = step.duration_s - step.remaining_s < 5
                || tick.since_pause().is_some_and(|own| own < 5);
            assert!(own.is_none() || !fresh && !tick.paused, "{now}");
            tick.target_w = None;
            assert_eq!(super::off(shown, &tick, RULE), None);
        }
        assert!(off > 1500, "{off}");
    }
}
