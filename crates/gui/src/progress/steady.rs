//! What the same power costs the heart: its rate in the steady minutes of every ride, at the power that is ridden most.
use crate::feed::past::Past;

/// Seconds of a mean of the power.
const MEAN: usize = 30;
/// The power is said to so many watts, and what is so many watts from it is the same.
const TO: f64 = 5.;
const BAND: u32 = 15;
/// The heart follows the power after so many seconds, and a ride has a reading if it was steady for so many after that.
const SETTLES: usize = 180;
const LEAST: usize = 240;
/// After so many seconds of a workout the heart goes faster at the same power, and long rides would look worse.
const EARLY: usize = 40 * 60;
/// So many days have one mean, if there are so many readings in them.
pub const DAYS: i64 = 21;
const READINGS: usize = 3;
pub const STEPS: usize = 4;

/// A mean of some readings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mean {
    pub beats: f64,
    /// The square of its standard error.
    error: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Steady {
    pub power_w: u32,
    /// The day of a ride, from the first one on, and its heart rate.
    pub readings: Vec<(i64, f64)>,
    pub means: [Option<Mean>; STEPS],
}

/// What has become of the heart rate between the first mean and the last one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// There is only this one.
    One(usize),
    /// Not twice as large as chance would make it. Since the mean with this number.
    Unclear(usize),
    /// So many beats, since the mean with this number.
    By(i32, usize),
}

impl Steady {
    /// The days of the rides count from the first one of the time that is looked at. None if nothing can be compared yet.
    pub fn new(rides: &[(i64, &Past)]) -> Option<Self> {
        let sums: Vec<_> = rides.iter().map(|own| sums(own.1)).collect();
        let power_w = most_ridden(&sums)?;
        let readings = rides.iter().zip(&sums).filter_map(|((day, past), sums)| {
            let beats = reading(past, sums, power_w)?;
            Some((*day, beats))
        });
        let readings: Vec<_> = readings.collect();
        let means = std::array::from_fn(|i| {
            let is = |own: &&(i64, f64)| own.0.div_euclid(DAYS) == i as i64;
            let beats: Vec<_> = readings.iter().filter(is).map(|own| own.1).collect();
            (beats.len() >= READINGS).then(|| Mean::new(&beats))
        });
        let known = means.iter().any(Option::is_some);
        known.then_some(Self {
            power_w,
            readings,
            means,
        })
    }

    /// The lowest and the highest power that is the same.
    pub fn band(&self) -> [u32; 2] {
        [self.power_w.saturating_sub(BAND), self.power_w + BAND]
    }

    fn known(&self) -> impl DoubleEndedIterator<Item = (usize, Mean)> {
        let means = self.means.iter().enumerate();
        means.filter_map(|(i, own)| Some((i, (*own)?)))
    }

    /// The last mean, and its number.
    pub fn last(&self) -> Option<(usize, f64)> {
        self.known().next_back().map(|own| (own.0, own.1.beats))
    }

    /// Whether the last mean is that of the days that are under way.
    pub fn is_of_now(&self) -> bool {
        self.means[STEPS - 1].is_some()
    }

    pub fn change(&self) -> Option<Change> {
        let ((i, first), (last_i, last)) = (self.known().next()?, self.known().next_back()?);
        let by = last.beats.round() as i32 - first.beats.round() as i32;
        let sure = (last.beats - first.beats).abs() >= 2. * (first.error + last.error).sqrt();
        Some(match by {
            _ if i == last_i => Change::One(i),
            0 => Change::Unclear(i),
            _ if !sure => Change::Unclear(i),
            _ => Change::By(by, i),
        })
    }
}

impl Mean {
    pub fn new(own: &[f64]) -> Self {
        let count = own.len() as f64;
        let beats = own.iter().sum::<f64>() / count;
        let spread = own.iter().map(|own| (own - beats).powi(2)).sum::<f64>();
        Self {
            beats,
            error: spread / (count - 1.) / count,
        }
    }
}

/// For every second the watts of the last [`MEAN`] ones together, if there was a reading in all of them.
fn sums(past: &Past) -> Vec<Option<u32>> {
    let watts = |own: &Option<f32>| own.map(|own| (f64::from(own) * past.ftp_w).round() as u32);
    let watts: Vec<_> = past.ridden.iter().map(watts).collect();
    let (mut sum, mut count) = (0, 0);
    let each = watts.iter().enumerate().map(|(i, own)| {
        let Some(own) = own else {
            (sum, count) = (0, 0);
            return None;
        };
        (sum, count) = (sum + own, count + 1);
        if count > MEAN {
            sum -= watts[i - MEAN].unwrap_or(0);
            count = MEAN;
        }
        (count == MEAN).then_some(sum)
    });
    each.collect()
}

/// The power in the middle of all that were ridden.
fn most_ridden(sums: &[Vec<Option<u32>>]) -> Option<u32> {
    let mut all: Vec<_> = sums.iter().flatten().flatten().copied().collect();
    all.sort_unstable();
    let middle = all.len().checked_sub(1)? as f64 / 2.;
    let [a, b] = [middle.floor(), middle.ceil()].map(|i| f64::from(all[i as usize]));
    let watts = (a + b) / 2. / MEAN as f64;
    Some(((watts / TO).round() * TO) as u32)
}

/// The mean heart rate of a ride while its power has been the same for long enough.
fn reading(past: &Past, sums: &[Option<u32>], power_w: u32) -> Option<f64> {
    let mean = MEAN as u32;
    let same = power_w.saturating_sub(BAND) * mean..=(power_w + BAND) * mean;
    let mut run = 0;
    let steady = sums.iter().zip(&past.heart).take(EARLY).filter(|own| {
        let is = own.0.is_some_and(|sum| same.contains(&sum));
        run = if is { run + 1 } else { 0 };
        run >= SETTLES
    });
    let beats: Vec<_> = steady.filter_map(|own| *own.1).map(f64::from).collect();
    (beats.len() >= LEAST).then(|| beats.iter().sum::<f64>() / beats.len() as f64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feed::{Plan, PlannedStep};
    use std::rc::Rc;

    /// Seconds, watts and the heart rate in them.
    fn past(parts: &[(u32, u32, Option<f32>)]) -> Past {
        let each = |own: &(u32, u32, Option<f32>)| (0..own.0).map(|_| (own.1, own.2)).collect();
        let seconds: Vec<Vec<_>> = parts.iter().map(each).collect();
        let seconds = seconds.concat();
        let step = PlannedStep {
            duration_s: seconds.len() as u32,
            power: None,
        };
        Past {
            name: String::new(),
            plan: Rc::new(Plan { steps: vec![step] }),
            ftp_w: 250.,
            ridden: seconds
                .iter()
                .map(|own| Some(own.0 as f32 / 250.))
                .collect(),
            pauses: Vec::new(),
            heart: seconds.iter().map(|own| own.1).collect(),
            heart_mean: None,
            weighted_w: None,
            intensity: None,
            work_kj: 0.,
            load: None,
            held: None,
            sets_held: None,
            turned_down: false,
            riding_s: 0,
            ended_s: None,
            barely: false,
        }
    }

    fn steady(minutes: u32, watts: u32, beats: f32) -> Past {
        past(&[(60 * minutes, watts, Some(beats))])
    }

    fn of(rides: &[(i64, Past)]) -> Option<Steady> {
        let rides: Vec<_> = rides.iter().map(|own| (own.0, &own.1)).collect();
        Steady::new(&rides)
    }

    #[test]
    fn a_ride_counts_once_its_power_was_the_same_for_long_enough() {
        // 30 s until there is a mean, three minutes until the heart has followed, and four that count
        let least = (29 + 179 + 240) as u32;
        let ride = |seconds| (0, past(&[(seconds, 176, Some(140.))]));
        let read = |seconds| of(&[ride(seconds), ride(seconds), ride(seconds)]);
        assert!(read(least - 1).is_none());
        let own = read(least).unwrap();
        assert_eq!((own.power_w, own.band()), (175, [160, 190]));
        assert_eq!((own.readings.len(), own.last()), (3, Some((0, 140.))));
        // two rides are not enough to say anything
        assert!(of(&[ride(3600), ride(3600)]).is_none());
        assert!(of(&[]).is_none());
    }

    #[test]
    fn only_the_same_power_counts_and_only_early_in_a_ride() {
        let ride = past(&[
            (1200, 175, Some(130.)),
            // harder, and then the same again
            (600, 250, Some(170.)),
            (600, 175, Some(140.)),
            // after forty minutes
            (3600, 175, Some(160.)),
        ]);
        let own = of(&[(0, ride.clone()), (1, ride.clone()), (2, ride)]).unwrap();
        // from the 209th second on. The mean leaves the band six seconds after the power does, and is back 23 seconds late
        let (first, still, second) = (1200. - 208., 6., 600. - 23. - 179.);
        let mean = (130. * first + 170. * still + 140. * second) / (first + still + second);
        assert!((own.readings[0].1 - mean).abs() < 1e-6, "{own:?}");
    }

    #[test]
    fn without_a_strap_there_is_no_reading() {
        let mut rides = vec![(0, steady(30, 175, 140.)), (1, steady(30, 175, 142.))];
        rides.push((2, past(&[(1800, 175, None)])));
        assert!(of(&rides).is_none());
        rides.push((3, steady(30, 175, 141.)));
        assert_eq!(of(&rides).unwrap().readings.len(), 3);
    }

    #[test]
    fn a_change_is_said_only_if_it_is_larger_than_chance() {
        let rides = |first: [f32; 3], last: [f32; 3]| {
            let first = (0..).zip(first);
            let all = first.chain((70..).zip(last));
            let rides: Vec<_> = all.map(|(day, own)| (day, steady(30, 175, own))).collect();
            of(&rides).unwrap()
        };
        let fewer = rides([146., 147., 148.], [140., 141., 142.]);
        assert_eq!(fewer.change(), Some(Change::By(-6, 0)));
        assert_eq!(fewer.last(), Some((3, 141.)));
        assert!(fewer.is_of_now());
        assert!(fewer.means[1].is_none() && fewer.means[2].is_none());
        let wide = rides([140., 147., 154.], [135., 141., 150.]);
        assert_eq!(wide.change(), Some(Change::Unclear(0)));
        let same = rides([140., 140., 140.], [140.2, 140.2, 140.2]);
        assert_eq!(same.change(), Some(Change::Unclear(0)));
        let one = [25, 30, 35].map(|day| (day, steady(30, 175, 140.)));
        let one = of(&one).unwrap();
        assert!(one.change() == Some(Change::One(1)) && !one.is_of_now());
    }
}
