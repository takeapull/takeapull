//! A ride that nobody rides: a workout of the open library with believable power, cadence and heart rate.
//!
//! The whole ride is worked out second by second when the script is made, so it can be begun anywhere and is the same
//! every time. What goes wrong on it, a lost sensor, a pause, a rider who does not hold the target, is part of the
//! script. After a command the rest of the ride is worked out anew.
#[cfg(test)]
mod tests;

use super::{
    Brake, Command, GoesOn, REMEMBERS, Reading, Source, Tick, Totals,
    body::{Asked, Row},
    came::Came,
    course::Course,
    event::{Event, Sensor},
    past::Past,
    pauses::Pause,
};
use anyhow::{Context, Result};
use std::{path::Path, rc::Rc};
use takeapull_core::{
    metrics::summarize_power,
    session::{Sample, SessionSummary},
    workout::Workout,
};
use takeapull_figure::change::Position;

/// Threshold power of the rider of the script, watts.
pub const FTP: u32 = 270;
/// A sensor that has sent nothing for so many seconds is lost.
const LOST: f64 = 5.;
/// By how much the workout can be made harder or easier, per cent.
const SCALES: std::ops::RangeInclusive<i32> = 50..=150;

/// Where a ride begins that is not made up from its first second on: power, cadence and heart rate of every second.
pub type Measured = Vec<[f64; 3]>;

pub struct Script {
    course: Course,
    measured: Measured,
    /// The same pose all the time, for pictures.
    pose: Option<Position>,
    events: Vec<Event>,
    /// The events before any command.
    given: Vec<Event>,
    /// The seconds of the ride, and the second of the workout after them.
    rows: Vec<Row>,
    ends: u32,
    /// What changes once a second.
    last: Option<(usize, Histories)>,
}

#[derive(Clone)]
struct Histories {
    ridden: Rc<[Option<f32>]>,
    pauses: Rc<[Pause]>,
    cadence: Rc<[Option<f32>]>,
    heart: Rc<[Option<f32>]>,
    totals: Totals,
}

impl Script {
    /// Nobody rides it, so there is nothing to store, and it does not know when the pedals of somebody stand still.
    pub const SOURCE: Source = Source {
        feels: false,
        simulated: false,
    };

    pub fn new(
        workout: Workout,
        measured: Measured,
        pose: Option<Position>,
        events: Vec<Event>,
    ) -> Self {
        let mut script = Self {
            course: Course::new(workout, FTP),
            measured,
            pose,
            given: events.clone(),
            events,
            rows: Vec::new(),
            ends: 0,
            last: None,
        };
        script.ride(0, 0);
        script
    }

    /// The threshold power that the ride is made of.
    pub fn ftp(&self) -> u32 {
        self.course.ftp()
    }

    /// The same ride from its beginning for somebody with this threshold power.
    pub fn measure_by(&mut self, ftp: u32) {
        if ftp != self.ftp() {
            self.course = Course::new(self.workout().clone(), ftp);
            self.again();
        }
    }

    /// The same ride from its beginning, without any command.
    pub fn again(&mut self) {
        self.course.again();
        self.events.clone_from(&self.given);
        self.ride(0, 0);
    }

    /// The same rider on another workout, from its beginning.
    pub fn take(&mut self, workout: &Workout) {
        let (measured, events) = (self.measured.clone(), self.given.clone());
        let mut own = Self::new(workout.clone(), measured, self.pose, events);
        own.measure_by(self.ftp());
        *self = own;
    }

    /// This time there is no such sensor.
    pub fn without(&mut self, sensor: Sensor) {
        let always = Event::Lost(sensor, f64::NEG_INFINITY..f64::INFINITY);
        self.events.insert(0, always);
        self.last = None;
    }

    /// A command of the rider at a second of the ride.
    pub fn command(&mut self, command: Command, now: f64) {
        let second = now as usize;
        let position = self.position(second);
        match command {
            Command::TogglePause => {
                let running = self.events.iter_mut().find_map(|event| match event {
                    Event::Pause(span) if span.contains(&now) => Some(&mut span.end),
                    _ => None,
                });
                match running {
                    Some(end) => *end = now,
                    None => self.events.push(Event::Pause(now..f64::INFINITY)),
                }
                self.ride(second, position);
            }
            Command::SkipStep => {
                let place = self.course.place(position);
                let after = place.map_or(usize::MAX, |own| own.after);
                self.ride(second, self.course.begins(after));
            }
            Command::Scale(percent) => {
                let now = self.course.scale() as i32 + percent;
                let now = now.clamp(*SCALES.start(), *SCALES.end());
                self.course.scale_to(now as u32, position);
                self.ride(second, position);
            }
        }
    }

    /// The rows that are recorded of the ride, if it ends after so many seconds.
    pub fn recorded(&self, now: f64) -> Vec<Sample> {
        let ftp = f64::from(self.ftp());
        let rows = self.rows[..self.over(now)].iter();
        let rows = rows.enumerate().map(|(second, row)| {
            let of = |sensor, value: f64| {
                let silent = self.silent(sensor, second as f64).is_some();
                (!silent).then(|| value.max(0.))
            };
            let target = self.course.share_at(row.position);
            Sample {
                t_s: second as u32,
                step_index: self.course.step_at(row.position).map(|(i, _)| i as u32),
                target_power_w: target.map(|share| (share * ftp).round() as u16),
                power_w: of(Sensor::Power, row.power).map(|w| w.round() as i32),
                hr_bpm: of(Sensor::Heart, row.heart).map(|bpm| bpm.round() as u16),
                cadence_rpm: of(Sensor::Cadence, row.cadence),
                paused: row.paused,
                erg_on: true,
                power_readings: None,
                ..Sample::default()
            }
        });
        rows.collect()
    }

    /// The ride, if it ends after so many seconds.
    pub fn past(&self, now: f64) -> Past {
        let rows = self.recorded(now);
        let (name, plan) = (self.course.name().to_string(), self.course.plan().clone());
        let ftp_w = self.ftp();
        let summary = SessionSummary::from_rows(Some(ftp_w), &rows);
        let whole = self.position(self.over(now)) >= plan.duration_s();
        Past {
            turned_down: self.course.scale() < 100,
            ..Past::new(self.workout(), name, plan, ftp_w, &rows, &summary, whole)
        }
    }

    pub fn workout(&self) -> &Workout {
        self.course.workout()
    }

    /// How many seconds are over after so many of them. The time comes in thirtieths, which never add up to the last second
    /// exactly.
    fn over(&self, now: f64) -> usize {
        ((now + 1e-6) as usize).min(self.rows.len())
    }

    /// The second of the workout at a second of the ride.
    fn position(&self, second: usize) -> u32 {
        self.rows.get(second).map_or(self.ends, |row| row.position)
    }

    /// Works out the ride from this second on, which is this one of the workout.
    fn ride(&mut self, from: usize, mut position: u32) {
        self.rows.truncate(from);
        self.last = None;
        let ftp = f64::from(self.ftp());
        let duration = self.course.duration_s();
        // an endless pause is as long as the workout: nobody waits longer for a script
        let most = self.rows.len() + 2 * duration as usize;
        while position < duration && self.rows.len() < most {
            let second = self.rows.len();
            let seconds = second as f64;
            let last = self.rows.last().copied().unwrap_or(Row::before(ftp));
            let given = self.events.iter().find_map(|event| match event {
                Event::Off(share, span) if span.contains(&seconds) => Some(*share),
                _ => None,
            });
            let half = seconds + 0.5;
            let pauses =
                |event: &Event| matches!(event, Event::Pause(span) if span.contains(&half));
            let mut row = if self.events.iter().any(pauses) {
                last.rest(second, position)
            } else {
                let asked = Asked {
                    position,
                    target: self.course.share_at(position).unwrap_or(0.5),
                    given: given.unwrap_or(1.),
                    pose: self.pose_at(position),
                    ftp,
                };
                last.ride(second, asked)
            };
            if let Some([power, cadence, heart]) = self.measured.get(second) {
                (row.power, row.cadence, row.heart) = (*power, *cadence, *heart);
            }
            position += u32::from(!row.paused);
            self.rows.push(row);
        }
        // everything was skipped before anything was ridden
        if self.rows.is_empty() {
            self.rows.push(Row::before(ftp).rest(0, 0));
        }
        self.ends = position;
    }

    fn pose_at(&self, position: u32) -> Position {
        self.pose.unwrap_or_else(|| self.course.pose_at(position))
    }

    fn histories(&mut self, second: usize) -> Histories {
        if let Some((own, histories)) = &self.last
            && *own == second
        {
            return histories.clone();
        }
        let ftp = f64::from(self.ftp());
        // only seconds that are over
        let rows = &self.rows[..second];
        let mut ridden = vec![None; self.position(second) as usize];
        for row in rows.iter().filter(|row| !row.paused) {
            ridden[row.position as usize] = Some((row.power / ftp) as f32);
        }
        // that of this moment too: the second with which the ride goes on is not over
        let pairs = self.rows[..(second + 1).min(self.rows.len())].windows(2);
        let pauses = pairs.filter(|own| own[0].paused && !own[1].paused);
        let pauses = pauses.map(|own| Pause {
            from: own[1].position,
            to: own[1].position,
        });
        let of = |sensor, value: fn(&Row) -> f64| {
            let recent = rows.iter().enumerate();
            let recent = recent.skip(second.saturating_sub(REMEMBERS));
            let known = recent.map(|(second, row)| {
                let silent = self.silent(sensor, second as f64).is_some();
                (!silent).then(|| value(row) as f32)
            });
            known.collect()
        };
        let power = rows.iter().filter(|row| !row.paused).map(|row| row.power);
        let summary = summarize_power(&power.collect::<Vec<_>>());
        let totals = Totals {
            weighted_w: summary.weighted_power_w,
            intensity: summary.intensity(self.ftp()),
            work_kj: summary.work_j / 1000.,
            load: summary.load(self.ftp()),
        };
        let histories = Histories {
            ridden: ridden.into(),
            pauses: pauses.collect(),
            cadence: of(Sensor::Cadence, |row| row.cadence),
            heart: of(Sensor::Heart, |row| row.heart),
            totals,
        };
        self.last = Some((second, histories.clone()));
        histories
    }

    /// Since when a sensor sends nothing.
    fn silent(&self, sensor: Sensor, now: f64) -> Option<f64> {
        self.events.iter().find_map(|event| match event {
            Event::Lost(own, span) if *own == sensor && span.contains(&now) => Some(span.start),
            _ => None,
        })
    }

    /// The last thing that a sensor sent: the mean of so many of the last seconds.
    fn reading(&self, sensor: Sensor, now: f64, over: usize, value: fn(&Row) -> f64) -> Reading {
        let silent = self.silent(sensor, now);
        // the last one was sent before the silence
        let second = silent
            .map_or(now.floor(), |since| since.ceil() - 1.)
            .max(0.);
        let ends = (second as usize).clamp(1, self.rows.len());
        let rows = &self.rows[ends.saturating_sub(over)..ends];
        let mean = rows.iter().map(value).sum::<f64>() / rows.len() as f64;
        let lost = silent.map(|since| now - since).filter(|gone| *gone >= LOST);
        Reading {
            value: lost.is_none().then_some(mean),
            lost,
        }
    }

    /// The ride after so many seconds, or at its end.
    pub fn at(&mut self, seconds: f64) -> Tick {
        let seconds = seconds.clamp(0., self.rows.len() as f64);
        let second = self.over(seconds);
        let over = second == self.rows.len();
        let row = self.rows[second.min(self.rows.len() - 1)];
        let place = self.course.place(row.position).map(|own| match over {
            true => own.at_its_end(),
            false => own,
        });
        let histories = self.histories(second);
        let ftp_w = f64::from(self.ftp());
        let average_w = place.and_then(|own| own.mean(&histories.ridden, ftp_w));
        let brake = |event: &Event| match event {
            Event::ErgOff(span) if span.contains(&seconds) => Some(Brake::Refuses),
            Event::Deaf(from) if *from <= seconds => Some(Brake::Silent),
            _ => None,
        };
        // its trainer had a target as long as the workout asks for one
        let share = self.course.share_at(row.position);
        let is_gone = row.paused && self.silent(Sensor::Power, seconds).is_some();
        Tick {
            seconds,
            waits: false,
            paused: row.paused && !over,
            goes_on: match is_gone {
                true => GoesOn::WithTrainer,
                false => GoesOn::ByKey,
            },
            may_brake: is_gone && share.is_some(),
            let_go: None,
            unsaved: false,
            over,
            name: self.course.name(),
            label: self.course.label(row.position),
            step: place.map(|own| own.step),
            next: place.and_then(|own| own.next),
            brake: self.events.iter().find_map(brake).unwrap_or_default(),
            target_w: share.map(|share| share * ftp_w),
            average_w,
            ftp_w,
            scale: self.course.scale(),
            power: self.reading(Sensor::Power, seconds, 3, |row| row.power),
            cadence: self.reading(Sensor::Cadence, seconds, 3, |row| row.cadence),
            heart: self.reading(Sensor::Heart, seconds, 1, |row| row.heart),
            came: Came::made_up(seconds, |sensor, at| self.silent(sensor, at).is_none()),
            ridden: histories.ridden,
            pauses: histories.pauses,
            cadence_before: histories.cadence,
            heart_before: histories.heart,
            totals: histories.totals,
            pose: self.pose_at(row.position),
            plan: self.course.plan().clone(),
        }
    }
}

/// `text`: the name of a file in `workouts/library` without its end, or the path of any workout file.
pub fn workout(text: &str) -> Result<Workout> {
    if text.contains('.') {
        return Ok(takeapull_store::load_workout(text.as_ref())?);
    }
    let library = takeapull_store::open_library_workouts();
    let known = library.into_iter().find(|own| own.key == text);
    let known = known.with_context(|| format!("no workout {text} in the open library"))?;
    Ok(known.workout)
}

/// Reads power, cadence and heart rate, a line for each second and commas between them.
pub fn measured(file: &Path) -> Result<Measured> {
    let text =
        std::fs::read_to_string(file).with_context(|| format!("cannot read {}", file.display()))?;
    let lines = text.lines().enumerate().map(|(i, line)| {
        let values: Vec<f64> = line
            .split(',')
            .map(|own| own.trim().parse())
            .collect::<Result<_, _>>()?;
        let values = <[f64; 3]>::try_from(values).ok();
        values.with_context(|| format!("line {}: three numbers are needed", i + 1))
    });
    lines.collect()
}
