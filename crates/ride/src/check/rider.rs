//! What the readings of a trainer tell of its rider.

use std::collections::VecDeque;
use std::time::Duration;

use takeapull_core::device::Reading;
use takeapull_engine::READING_HOLD;
use tokio::time::Instant;

use super::{Pace, Rhythm, Ridden, SLOWEST_RPM, STILL_FOR, UNEVEN_RPM, UNEVEN_SPEED};
use crate::steps::AVERAGE_MS;

/// Many trainers send nothing once the wheel stands: after this long without a
/// reading the pedals count as standing still.
const SILENT_FOR: Duration = Duration::from_millis(2500);
/// A trainer whose wheel turns for so long while it says 0 rpm has no cadence.
const NO_CADENCE_FOR: Duration = Duration::from_secs(3);

/// How the rider pedals now.
#[derive(Default)]
pub(super) struct Rider {
    /// Power of the last [`AVERAGE_MS`].
    pub power: VecDeque<(Instant, i32)>,
    /// The last of each. They may come in messages of their own.
    cadence_rpm: Option<(Instant, f64)>,
    speed_kph: Option<(Instant, f64)>,
    pub turns: bool,
    pub still_since: Option<Instant>,
    /// Any reading, and one with power.
    last: Option<Instant>,
    pub last_power: Option<Instant>,
    /// Its cadence works, or it only says 0 rpm. `None` before the wheel turns.
    has_cadence: Option<bool>,
    /// Since when the wheel turns and it says 0 rpm.
    says_none_since: Option<Instant>,
}

impl Rider {
    /// What is left of it once the link or the computer was away.
    pub fn after_a_break(&self) -> Self {
        Self {
            last_power: self.last_power,
            has_cadence: self.has_cadence,
            ..Self::default()
        }
    }

    pub fn read(&mut self, now: Instant, reading: &Reading) {
        self.last = Some(now);
        if let Some(watts) = reading.power_w {
            self.last_power = Some(now);
            self.power.push_back((now, watts));
        }
        self.forget_old(now);
        if let Some(rpm) = reading.cadence_rpm {
            self.cadence_rpm = Some((now, rpm));
        }
        if let Some(kph) = reading.speed_kph {
            self.speed_kph = Some((now, kph));
        }
        self.look_for_cadence(now);
        let last_power = self.power.back().map(|&(_, w)| w);
        let whole = Reading {
            power_w: reading.power_w.or(last_power),
            speed_kph: fresh(self.speed_kph, now),
            ..reading.clone()
        };
        self.turns = whole.pedalling(fresh(self.cadence_rpm, now));
        self.still_since = match (self.turns, self.still_since) {
            (true, _) => None,
            (false, None) => Some(now),
            (false, since) => since,
        };
    }

    fn look_for_cadence(&mut self, now: Instant) {
        let rpm = fresh(self.cadence_rpm, now);
        if rpm.is_some_and(|rpm| rpm > 0.0) {
            self.has_cadence = Some(true);
        }
        let runs = fresh(self.speed_kph, now).is_some_and(|kph| kph > 0.0);
        let since = (rpm == Some(0.0) && runs).then(|| self.says_none_since.unwrap_or(now));
        self.says_none_since = since;
        if since.is_some_and(|at| now.saturating_duration_since(at) >= NO_CADENCE_FOR) {
            self.has_cadence.get_or_insert(false);
        }
    }

    fn forget_old(&mut self, now: Instant) {
        let window = Duration::from_millis(AVERAGE_MS);
        while let Some((at, _)) = self.power.front()
            && now.saturating_duration_since(*at) >= window
        {
            self.power.pop_front();
        }
    }

    pub fn power_3s(&self) -> Option<f64> {
        let sum: i32 = self.power.iter().map(|&(_, w)| w).sum();
        (!self.power.is_empty()).then(|| f64::from(sum) / self.power.len() as f64)
    }

    pub fn rhythm(&self, now: Instant) -> Option<Rhythm> {
        let cadence = fresh(self.cadence_rpm, now);
        if self.has_cadence.unwrap_or(cadence.is_some()) {
            cadence.map(Rhythm::Cadence)
        } else {
            fresh(self.speed_kph, now).map(Rhythm::Speed)
        }
    }

    /// Takes silence for pedals that stand still.
    pub fn listen(&mut self, now: Instant) {
        self.forget_old(now);
        if let Some(last) = self.last.filter(|_| self.turns)
            && now.saturating_duration_since(last) >= SILENT_FOR
        {
            self.turns = false;
            self.still_since = Some(last);
        }
    }

    pub fn stands_still(&self, now: Instant) -> bool {
        self.still_since
            .is_some_and(|at| now.saturating_duration_since(at) >= STILL_FOR)
    }
}

/// A value, unless it is too old to count.
fn fresh(value: Option<(Instant, f64)>, now: Instant) -> Option<f64> {
    let is_fresh = |at: Instant| now.saturating_duration_since(at) <= READING_HOLD;
    value.filter(|&(at, _)| is_fresh(at)).map(|(_, own)| own)
}

/// The readings of some seconds.
#[derive(Default)]
pub(super) struct Stretch {
    power_w: Vec<f64>,
    cadence_rpm: Vec<f64>,
    speed_kph: Vec<f64>,
}

impl Stretch {
    pub fn add(&mut self, reading: &Reading) {
        self.power_w.extend(reading.power_w.map(f64::from));
        self.cadence_rpm.extend(reading.cadence_rpm);
        self.speed_kph.extend(reading.speed_kph);
    }

    /// `None` without power.
    pub fn pace(&self) -> Option<Pace> {
        let mean = |own: &[f64]| mean_and_scatter(own).map(|(mean, _)| mean);
        Some(Pace {
            power_w: mean(&self.power_w)?,
            cadence_rpm: mean(&self.cadence_rpm),
            speed_kph: mean(&self.speed_kph),
        })
    }

    /// Whether a trainer can be blamed for what it did meanwhile.
    pub fn ridden(&self) -> Ridden {
        let cadence = mean_and_scatter(&self.cadence_rpm);
        let speed = mean_and_scatter(&self.speed_kph);
        match (cadence, speed) {
            (Some((rpm, _)), _) if rpm < SLOWEST_RPM => Ridden::TooSlow,
            (Some((_, scatter)), _) if scatter > UNEVEN_RPM => Ridden::Unevenly,
            (Some(_), _) => Ridden::Well,
            (None, Some((kph, scatter))) if scatter > UNEVEN_SPEED * kph => Ridden::Unevenly,
            (None, _) => Ridden::NoCadence,
        }
    }
}

fn mean_and_scatter(values: &[f64]) -> Option<(f64, f64)> {
    if values.is_empty() {
        return None;
    }
    let count = values.len() as f64;
    let mean = values.iter().sum::<f64>() / count;
    let variance = values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / count;
    Some((mean, variance.sqrt()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the rider sees after every reading, two of them a second.
    fn shown(rider: &mut Rider, start: Instant, readings: &[(Option<f64>, f64)]) -> Vec<Rhythm> {
        let each = readings.iter().zip(0..).map(|(&(cadence_rpm, kph), i)| {
            let now = start + Duration::from_millis(500) * i;
            let reading = Reading {
                power_w: Some(0),
                cadence_rpm,
                speed_kph: Some(kph),
                ..Reading::default()
            };
            rider.read(now, &reading);
            rider.rhythm(now).unwrap()
        });
        each.collect()
    }

    #[test]
    fn a_trainer_with_a_cadence_never_shows_its_speed() {
        let still = [(Some(0.0), 0.0); 20];
        // the wheel says it first, and the cadence a moment later
        let begins = [(Some(0.0), 4.0), (Some(0.0), 9.0), (Some(70.0), 20.0)];
        // the wheel runs on
        let coasts = [(Some(0.0), 15.0); 10];
        let all = [&still[..], &begins, &coasts].concat();
        let own = shown(&mut Rider::default(), Instant::now(), &all);
        assert!(
            own.iter().all(|own| matches!(own, Rhythm::Cadence(_))),
            "{own:?}"
        );
    }

    #[test]
    fn a_trainer_without_one_shows_its_speed() {
        let start = Instant::now();
        let own = shown(&mut Rider::default(), start, &[(None, 0.0), (None, 20.0)]);
        assert_eq!(own, [Rhythm::Speed(0.0), Rhythm::Speed(20.0)]);

        // it says 0 rpm all the while
        let mut rider = Rider::default();
        let own = shown(&mut rider, start, &[(Some(0.0), 20.0); 8]);
        assert_eq!(own[5], Rhythm::Cadence(0.0));
        assert_eq!(own[6..], [Rhythm::Speed(20.0); 2]);
        // and that is still known when its link comes back
        let own = shown(&mut rider.after_a_break(), start, &[(Some(0.0), 20.0)]);
        assert_eq!(own, [Rhythm::Speed(20.0)]);
    }
}
