//! What has happened on the ride so far, as the screen needs it: from the events of the engine alone, so that it is what is
//! recorded.
use super::{heard::Heard, way::Way};
use crate::feed::{
    LetGo, REMEMBERS, Reading,
    course::Course,
    event::Sensor,
    pauses::{Pause, lets_go},
};
use std::rc::Rc;
use takeapull_core::session::{PauseCause, Sample, Sensor as Device};
use takeapull_engine::EventKind;

/// The cadence on the screen is the mean of so many seconds, like the power.
const MEAN: usize = 3;
/// A trainer that has not taken a target after so many seconds does not take any.
const REFUSES: u32 = 3;

/// What changes once a second, as a tick has it.
#[derive(Clone)]
pub struct Histories {
    pub ridden: Rc<[Option<f32>]>,
    pub pauses: Rc<[Pause]>,
    pub cadence: Rc<[Option<f32>]>,
    pub heart: Rc<[Option<f32>]>,
}

pub struct Log {
    way: Way,
    /// The rows as they are recorded.
    rows: Vec<Sample>,
    ridden: Vec<Option<f32>>,
    pauses: Vec<Pause>,
    paused: Option<PauseCause>,
    /// The last power with which somebody pedalled, as a share of the threshold power.
    pedalled: Option<f32>,
    /// The second in which the legs let go, as long as they have.
    let_go: Option<u32>,
    /// For so many ridden seconds there was a target that the trainer did not hold.
    unheld: u32,
    heard: [Heard; 3],
    /// Made of them the last time somebody asked.
    histories: Option<Histories>,
}

impl Log {
    /// `before`: what the sensors said when the ride began.
    pub fn new(course: &Course, before: [Option<f64>; 3]) -> Self {
        let mut heard = [Heard::default(); 3];
        for (sensor, value) in Sensor::ALL.into_iter().zip(before) {
            heard[sensor as usize].hear(0., value);
        }
        Self {
            way: Way::new(course.workout()),
            rows: Vec::new(),
            ridden: Vec::new(),
            pauses: Vec::new(),
            paused: None,
            pedalled: None,
            let_go: None,
            unheld: 0,
            heard,
            histories: None,
        }
    }

    /// The rows of the seconds that are over.
    pub fn rows(&self) -> &[Sample] {
        &self.rows
    }

    pub fn into_rows(self) -> Vec<Sample> {
        self.rows
    }

    /// The second of the workout that is ridden now, or at which it waits.
    pub fn position(&self) -> u32 {
        self.way.position()
    }

    pub fn paused(&self) -> Option<PauseCause> {
        self.paused
    }

    /// The trainer is there and has not held the target for some seconds.
    pub fn refuses(&self) -> bool {
        self.unheld >= REFUSES
    }

    /// The legs have let go. It takes the engine a few seconds to call that a pause.
    pub fn let_go(&self) -> Option<LetGo> {
        let (from, share) = self.let_go.zip(self.pedalled)?;
        Some(LetGo { from, share })
    }

    /// Something has happened. A new scale changes the `course` from here on.
    pub fn hear(&mut self, event: &EventKind, course: &mut Course) {
        match event {
            EventKind::Second {
                sample, power_3s_w, ..
            } => self.add(sample, *power_3s_w, course),
            EventKind::StepSkipped { to, .. } => self.way.skip_to(*to),
            EventKind::IntensityChanged { to_pct, .. } => {
                course.scale_to(*to_pct, self.position());
            }
            EventKind::Paused { cause } => {
                self.paused = Some(*cause);
                // nothing was ridden since the last one, which goes on
                let position = self.position();
                let last = self.pauses.pop_if(|own| own.to == position);
                self.let_go = last.map(|own| own.from).or(self.let_go);
            }
            EventKind::Resumed { .. } => {
                self.paused = None;
                let to = self.position();
                let from = self.let_go.take().unwrap_or(to);
                self.pauses.push(Pause { from, to });
            }
            EventKind::SensorDropped { sensor } => self.drop(*sensor, true),
            EventKind::SensorReconnected { sensor, .. } => self.drop(*sensor, false),
            _ => return,
        }
        self.histories = None;
    }

    /// A second is over.
    fn add(&mut self, sample: &Sample, power_3s_w: Option<f64>, course: &Course) {
        let (second, ftp_w) = (self.way.go_on(sample), course.ftp());
        self.rows.push(sample.clone());
        if !sample.paused {
            let share = |watts| (f64::from(watts) / f64::from(ftp_w)) as f32;
            let unheld = !sample.erg_on && sample.power_w.is_some();
            let asked = course.share_at(second).is_some();
            self.unheld = if unheld && asked { self.unheld + 1 } else { 0 };
            let own = second as usize;
            self.ridden.resize(self.ridden.len().max(own + 1), None);
            self.ridden[own] = sample.power_w.map(share);
            if !lets_go(&self.rows) {
                self.let_go = None;
                self.pedalled = power_3s_w.map(|own| (own / f64::from(ftp_w)) as f32);
            } else if self.let_go.is_none() {
                self.let_go = Some(second);
            }
        }
        let watts = |own: &Sample| own.power_w.map(f64::from);
        // that of the engine leaves out a pause, and on a pause one sees the wheel run down
        let power = if sample.paused {
            self.mean(watts)
        } else {
            sample.power_w.and(power_3s_w)
        };
        let cadence = self.mean(|own| own.cadence_rpm);
        let heart = sample.hr_bpm.map(f64::from);
        let until = self.rows.len() as f64;
        for (sensor, value) in [
            (Sensor::Power, power),
            (Sensor::Cadence, cadence),
            (Sensor::Heart, heart),
        ] {
            self.heard[sensor as usize].hear(until, value);
        }
    }

    /// The mean of the last seconds. Without a value in the last one there is nothing new.
    fn mean(&self, value: impl Fn(&Sample) -> Option<f64>) -> Option<f64> {
        value(self.rows.last()?)?;
        let last = &self.rows[self.rows.len().saturating_sub(MEAN)..];
        let last: Vec<_> = last.iter().filter_map(value).collect();
        Some(last.iter().sum::<f64>() / last.len() as f64)
    }

    fn drop(&mut self, device: Device, dropped: bool) {
        let own = match device {
            // the cadence comes from the trainer
            Device::Trainer => &[Sensor::Power, Sensor::Cadence][..],
            Device::HeartRate => &[Sensor::Heart],
        };
        for sensor in own {
            self.heard[*sensor as usize].drop(dropped);
        }
    }

    /// What has come from a sensor, and since when nothing has.
    pub fn reading(&self, sensor: Sensor, now: f64) -> Reading {
        self.heard[sensor as usize].reading(now)
    }

    pub fn histories(&mut self) -> Histories {
        if let Some(own) = &self.histories {
            return own.clone();
        }
        let mut ridden = self.ridden.clone();
        ridden.resize(self.position() as usize, None);
        let last = &self.rows[self.rows.len().saturating_sub(REMEMBERS)..];
        let cadence = last.iter().map(|own| Some(own.cadence_rpm? as f32));
        let own = Histories {
            ridden: ridden.into(),
            pauses: self.pauses.as_slice().into(),
            cadence: cadence.collect(),
            heart: last.iter().map(|own| own.hr_bpm.map(f32::from)).collect(),
        };
        self.histories.insert(own).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feed::script;
    use takeapull_engine::RideState;

    /// After a hard step a heavy wheel runs faster than the legs: there is no power, and that is no stop.
    #[test]
    fn legs_that_turn_a_heavy_wheel_have_not_let_go_on_the_screen() {
        let workout = script::workout("th-delta-60-3x9").unwrap();
        let mut course = Course::new(workout, 200);
        let mut log = Log::new(&course, [None; 3]);
        let mut second = |cadence: f64, [watts, mean]: [i32; 2]| {
            let sample = Sample {
                cadence_rpm: Some(cadence),
                power_w: Some(watts),
                target_power_w: Some(100),
                ..Sample::default()
            };
            let second = EventKind::Second {
                sample,
                power_3s_w: Some(mean.into()),
                state: RideState::Riding,
            };
            log.hear(&second, &mut course);
            log.let_go().map(|own| (own.from, own.share))
        };
        assert_eq!([(); 3].map(|()| second(80., [260, 260])), [None; 3]);
        // the first second without power could be the end, and from the next one on the line goes with the number
        assert_eq!(second(80., [0, 172]), Some((3, 1.3)));
        assert_eq!(second(78., [0, 86]), None);
        assert_eq!([76., 75., 73.].map(|own| second(own, [0, 0])), [None; 3]);
        assert_eq!(second(73., [40, 14]), None);
        // legs that stop leave the cadence as it was
        let stops = [[0, 60], [0, 20], [0, 0], [0, 0]].map(|own| second(73., own));
        assert_eq!(stops, [Some((9, 0.07)); 4]);
    }
}
