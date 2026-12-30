//! Whether the rider pushes the pedals, from the readings of the trainer.
//!
//! Many trainers smooth their cadence: it stays where it was for seconds after
//! the legs have stopped, and it is still 0 when they push again. The power
//! knows of both at once, but it is no answer alone. Legs that turn give none as
//! long as a heavy wheel runs faster than they do, and a trainer that works it out
//! from its brake reports some under legs that stand. So where the cadence and the
//! power are against each other, the wheel decides: one that nobody pushes only
//! gets slower.

use std::time::Duration;

use takeapull_core::device::PEDALLING_W;

use crate::engine::PEDAL_TIMEOUT;

/// So long there is no power until the legs stand, although the cadence says
/// that they turn, and says the same figure all the time. That alone is no sign: a
/// trainer may repeat the last figure as long as there is no power, also under legs
/// that turn, and after a sprint a heavy wheel takes seconds to come down to them.
/// This is only for a trainer whose cadence never gets to 0. One that is late says
/// 0 within 5 s, and then the time without power counts from its begin. So this is
/// longer than either.
pub const COASTS_FOR: Duration = Duration::from_secs(8);
/// So long a wheel has to keep its speed at a cadence of 0 until that is somebody
/// who pushes. Before that it may only have begun to run down.
const KEEPS_FOR: Duration = Duration::from_secs(PEDAL_TIMEOUT.as_secs() - 1);
/// The share of its speed that a wheel has lost in either time at the least. One
/// without a brake loses more, and one that is pushed steadily does not.
const SLOWS_BY: f64 = 0.05;
/// Only a trainer that holds this target says something with a power near 0. Half
/// of it, as in a pause, is still more than [`PEDALLING_W`].
const FROM_TARGET_W: u16 = 40;

/// What the trainer says at one moment. Each may come in a message of its own.
#[derive(Debug, Clone, Copy, Default)]
pub struct Said {
    /// By [`takeapull_core::device::pedalling`].
    pub pedalling: bool,
    pub cadence_rpm: Option<f64>,
    pub power_w: Option<f64>,
    pub speed_kph: Option<f64>,
    /// The power target that it holds.
    pub held_w: Option<u16>,
}

#[derive(Debug, Clone, Copy)]
struct Coast {
    since: Duration,
    from_kph: f64,
    rpm: f64,
}

/// The cadence is 0.
#[derive(Debug, Clone, Copy)]
struct Still {
    since: Duration,
    from_kph: Option<f64>,
    /// The lowest power since then.
    lowest_w: f64,
    /// The wheel has lost speed since then.
    slows: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Legs {
    /// When they pushed last.
    pushed_at: Option<Duration>,
    /// The cadence says that they turn and does not change, and there is no power.
    coast: Option<Coast>,
    /// They stand, whatever the cadence says.
    stand: bool,
    still: Option<Still>,
}

impl Legs {
    /// Takes in what the trainer says now, and returns whether they push.
    pub fn read(&mut self, now: Duration, said: Said) -> bool {
        let pushes = match said.cadence_rpm {
            Some(rpm) if rpm > 0.0 => {
                self.still = None;
                self.turn(now, said, rpm)
            }
            Some(_) => {
                // Both signs agree: they stand since there was no power.
                if let Some(coast) = self.coast.take() {
                    self.pushed_at = Some(coast.since);
                }
                self.stand = false;
                self.push_at_0(now, said)
            }
            None => {
                (self.coast, self.stand, self.still) = (None, false, None);
                said.pedalling
            }
        };
        if pushes {
            self.pushed_at = Some(now);
        }
        pushes
    }

    /// The cadence says that they turn.
    fn turn(&mut self, now: Duration, said: Said, rpm: f64) -> bool {
        let is_idle = said.power_w.is_some_and(|own| own < f64::from(PEDALLING_W));
        if !is_idle {
            (self.coast, self.stand) = (None, false);
            return true;
        }
        if self.stand {
            return false;
        }
        let is_asked = said.held_w.is_some_and(|own| own >= FROM_TARGET_W);
        let Some(kph) = said.speed_kph.filter(|_| is_asked) else {
            self.coast = None;
            return true;
        };
        let coast = self.coast.filter(|own| own.rpm == rpm).unwrap_or(Coast {
            since: now,
            from_kph: kph,
            rpm,
        });
        self.coast = Some(coast);
        let is_long = now.saturating_sub(coast.since) >= COASTS_FOR;
        if is_long && has_slowed(coast.from_kph, kph) {
            (self.coast, self.stand) = (None, true);
            self.pushed_at = Some(coast.since);
        }
        !self.stand
    }

    /// The cadence is 0, and there may be power all the same.
    fn push_at_0(&mut self, now: Duration, said: Said) -> bool {
        let begins = Still {
            since: now,
            from_kph: said.speed_kph,
            lowest_w: f64::INFINITY,
            slows: false,
        };
        let still = self.still.get_or_insert(begins);
        let Some(watts) = said.power_w else {
            return false;
        };
        still.lowest_w = still.lowest_w.min(watts);
        let enough = f64::from(PEDALLING_W);
        if still.lowest_w < enough {
            // It was gone, and comes back: the cadence is late.
            return watts >= still.lowest_w + enough;
        }
        let Some(kph) = said.speed_kph else {
            return false;
        };
        if has_slowed(*still.from_kph.get_or_insert(kph), kph) {
            if !std::mem::replace(&mut still.slows, true) {
                self.pushed_at = Some(still.since);
            }
            return false;
        }
        if still.slows {
            // It has got faster since: that is somebody who pushes.
            *still = begins;
            return true;
        }
        now.saturating_sub(still.since) >= KEEPS_FOR
    }

    /// The rider has said that the ride goes on: that counts like a push.
    pub fn count_from(&mut self, now: Duration) {
        self.pushed_at = Some(now);
    }

    /// They have not pushed for [`PEDAL_TIMEOUT`].
    pub fn rest(&self, now: Duration) -> bool {
        let is_long = |at: Duration| now.saturating_sub(at) >= PEDAL_TIMEOUT;
        self.pushed_at.is_none_or(is_long)
    }
}

/// A wheel that stands has done so too.
fn has_slowed(from_kph: f64, kph: f64) -> bool {
    kph <= from_kph * (1.0 - SLOWS_BY)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Twice a second: power, cadence, speed. Whether they push at each of them, under a target of so many watts.
    fn pushes(held_w: u16, readings: &[(f64, f64, f64)]) -> Vec<bool> {
        let mut legs = Legs::default();
        let mut now = Duration::ZERO;
        let read = |&(power, cadence, speed): &(f64, f64, f64)| {
            now += Duration::from_millis(500);
            let said = Said {
                pedalling: cadence > 0.0,
                cadence_rpm: Some(cadence),
                power_w: Some(power),
                speed_kph: Some(speed),
                held_w: Some(held_w),
            };
            legs.read(now, said)
        };
        readings.iter().map(read).collect()
    }

    /// So many readings without power at a cadence of 90, each slower by `slower`.
    fn coasts(count: usize, slower: f64) -> Vec<(f64, f64, f64)> {
        let speed = |i: usize| 30.0 - slower * i as f64;
        (0..count).map(|i| (2.0, 90.0, speed(i))).collect()
    }

    #[test]
    fn no_power_and_a_wheel_that_slows_down_are_legs_that_stand() {
        // the seventeenth is the first after eight seconds
        let mut expected = vec![true; 16];
        expected.extend([false; 4]);
        assert_eq!(pushes(150, &coasts(20, 0.5)), expected);
    }

    #[test]
    fn no_power_alone_is_not_enough() {
        let all = vec![true; 20];
        // the wheel does not slow down, so the power is missing
        assert_eq!(pushes(150, &coasts(20, 0.0)), all);
        assert_eq!(pushes(150, &coasts(20, -0.2)), all);
        // nobody asked for more
        assert_eq!(pushes(0, &coasts(20, 0.5)), all);
        assert_eq!(pushes(39, &coasts(20, 0.5)), all);
        // a short one, and once more
        let mut twice = coasts(16, 0.5);
        twice.push((60.0, 90.0, 26.0));
        twice.extend(coasts(16, 0.5));
        assert_eq!(pushes(150, &twice), vec![true; 33]);
    }

    #[test]
    fn legs_that_stand_push_again_with_the_power_and_not_with_the_old_cadence() {
        let mut readings = coasts(17, 0.5);
        readings.extend([(3.0, 90.0, 20.0), (60.0, 90.0, 21.0), (2.0, 90.0, 21.0)]);
        let own = pushes(150, &readings);
        assert_eq!(own[16..], [false, false, true, true]);
    }

    #[test]
    fn power_that_rises_is_a_push_before_the_cadence_says_so() {
        let rises = [(0.0, 0.0, 0.0), (1.0, 0.0, 3.0), (30.0, 0.0, 9.0)];
        assert_eq!(pushes(75, &rises), [false, false, true]);
    }

    /// The target falls after a sprint, and the legs turn slower than the wheel.
    #[test]
    fn legs_that_a_heavy_wheel_runs_ahead_of_do_turn() {
        let readings: Vec<_> = (0..=18)
            .map(|i| (0.0, f64::from(105 - i), 40.0 - 0.4 * f64::from(i)))
            .collect();
        assert_eq!(pushes(90, &readings), [true; 19]);
        // Once they have stopped, the time before does not count.
        let mut stops = readings;
        stops.extend((1..=17).map(|i| (0.0, 87.0, 32.8 - 0.4 * f64::from(i))));
        let mut expected = vec![true; 36];
        expected[34..].fill(false);
        assert_eq!(pushes(90, &stops), expected);
    }

    /// Such a trainer repeats the last cadence as long as there is no power, whether
    /// the legs turn or not. Only a 0 tells that they stand.
    #[test]
    fn a_cadence_that_stays_the_same_after_a_sprint_is_no_stop_until_it_is_0() {
        let rests = |without_power_ms: u64, then: (f64, f64)| {
            let mut legs = Legs::default();
            let mut read = |ms: u64, (power_w, cadence_rpm): (f64, f64)| {
                let said = Said {
                    pedalling: cadence_rpm > 0.0,
                    cadence_rpm: Some(cadence_rpm),
                    power_w: Some(power_w),
                    speed_kph: Some(48.0 - 0.004 * ms as f64),
                    held_w: Some(120),
                };
                let now = Duration::from_millis(ms);
                legs.read(now, said);
                legs.rest(now)
            };
            assert!(!read(0, (420.0, 102.5)));
            for ms in (500..=without_power_ms).step_by(500) {
                assert!(!read(ms, (0.0, 102.5)), "{ms}");
            }
            read(without_power_ms + 500, then)
        };
        assert!(!rests(5500, (95.0, 101.0)));
        assert!(rests(4000, (0.0, 0.0)));
    }

    /// Some trainers work out their power from the brake, and that is where it was
    /// when nobody pushes. Its noise is no push.
    #[test]
    fn power_at_a_cadence_of_0_is_a_push_only_as_long_as_the_wheel_keeps_its_speed() {
        let watts = [148.0, 152.0, 139.0, 151.0, 147.0, 153.0, 138.0];
        let ride = |slower: f64, speed: Option<f64>| {
            let mut legs = Legs::default();
            let mut at = 0.0;
            let mut read = |cadence_rpm: f64, power_w: f64, speed_kph: Option<f64>| {
                at += 0.5;
                let now = Duration::from_secs_f64(at);
                let said = Said {
                    pedalling: cadence_rpm > 0.0,
                    cadence_rpm: Some(cadence_rpm),
                    power_w: Some(power_w),
                    speed_kph,
                    held_w: Some(150),
                };
                (legs.read(now, said), legs.rest(now))
            };
            read(90.0, 150.0, speed);
            let mut own = Vec::new();
            for (i, power_w) in watts.into_iter().enumerate() {
                own.push(read(0.0, power_w, speed.map(|kph| kph - slower * i as f64)));
            }
            let again = [1.0, 2.0].map(|less| read(0.0, 150.0, speed.map(|kph| kph - less)));
            (own, again)
        };
        // Three seconds after the cadence, and not after the wheel was slow enough.
        let (stands, again) = ride(0.6, Some(30.0));
        assert_eq!(stands, [0, 1, 2, 3, 4, 5, 6].map(|i| (false, i == 6)));
        // The wheel gets faster, and what counts from then on is that speed.
        assert_eq!(again, [(true, false), (false, false)]);
        // A sensor that has died.
        let (keeps, _) = ride(0.0, Some(30.0));
        assert_eq!(keeps, [0, 1, 2, 3, 4, 5, 6].map(|i| (i >= 4, false)));
        // Nobody knows what the wheel does.
        let (unknown, _) = ride(0.0, None);
        assert!(unknown.iter().all(|(pushes, _)| !pushes) && unknown[6].1);
    }

    #[test]
    fn each_cadence_of_0_is_looked_at_anew() {
        let mut readings = vec![(150.0, 0.0, 30.0); 5];
        readings.extend([(150.0, 90.0, 30.0), (150.0, 0.0, 30.0)]);
        let own = pushes(150, &readings);
        assert_eq!(own[3..], [false, true, true, false]);
    }

    #[test]
    fn a_cadence_of_0_after_a_coast_counts_from_its_begin() {
        let mut legs = Legs::default();
        let mut read = |ms: u64, power_w: f64, cadence_rpm: f64, speed_kph: f64| {
            let said = Said {
                pedalling: cadence_rpm > 0.0,
                cadence_rpm: Some(cadence_rpm),
                power_w: Some(power_w),
                speed_kph: Some(speed_kph),
                held_w: Some(150),
            };
            legs.read(Duration::from_millis(ms), said);
            legs.rest(Duration::from_millis(ms))
        };
        assert!(!read(1000, 150.0, 90.0, 30.0));
        assert!(!read(2000, 0.0, 90.0, 28.0));
        assert!(!read(4000, 0.0, 90.0, 24.0));
        assert!(read(5000, 0.0, 0.0, 22.0));
    }
}
