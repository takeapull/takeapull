//! `schedule.json`: the workouts that the rider has put on days to come.
//!
//! It is local only: it is never donated and no session holds any of it.
//! A day has one planned workout at most. The entry stays when the day is
//! over, so that a calendar can show what was planned and not ridden; that
//! a workout was ridden is not written here, the sessions say it.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::PathBuf;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use takeapull_core::workout::WorkoutId;

use crate::rewrite::{rewrite, unread};
use crate::{Library, LibraryWorkout, Store};

/// The schedule file in the data directory.
pub const SCHEDULE_FILE: &str = "schedule.json";

/// What is planned, day by day, by the rider's own calendar. A missing
/// file is an empty schedule.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Schedule {
    days: BTreeMap<NaiveDate, Scheduled>,
}

/// A workout of the library on a day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scheduled {
    pub workout_id: WorkoutId,
    /// Its key in the library. It finds the workout when a new version of
    /// the app has changed its steps, and with them its id.
    pub key: String,
}

impl Scheduled {
    pub fn new(own: &LibraryWorkout) -> Self {
        Self {
            workout_id: own.workout.id(),
            key: own.key.clone(),
        }
    }

    /// The workout itself. `None` when it is no longer in the library.
    pub fn find<'a>(&self, library: &'a Library) -> Option<&'a LibraryWorkout> {
        let by_key = || library.workouts.iter().find(|own| own.key == self.key);
        library.by_id(&self.workout_id).or_else(by_key)
    }
}

impl Schedule {
    pub fn get(&self, day: NaiveDate) -> Option<&Scheduled> {
        self.days.get(&day)
    }

    /// Puts a workout on a day, or takes away what is there. Returns what
    /// was there.
    pub fn set(&mut self, day: NaiveDate, own: Option<Scheduled>) -> Option<Scheduled> {
        match own {
            Some(own) => self.days.insert(day, own),
            None => self.days.remove(&day),
        }
    }

    /// Every day that has a workout, in order, from `day` on.
    pub fn from(&self, day: NaiveDate) -> impl Iterator<Item = (NaiveDate, &Scheduled)> {
        self.days.range(day..).map(|(day, own)| (*day, own))
    }

    /// The first day that has a workout.
    pub fn first_day(&self) -> Option<NaiveDate> {
        self.days.keys().next().copied()
    }
}

impl Store {
    pub fn schedule_path(&self) -> PathBuf {
        self.root().join(SCHEDULE_FILE)
    }

    /// The schedule, empty when there is no file yet.
    pub fn schedule(&self) -> io::Result<Schedule> {
        let path = self.schedule_path();
        match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| unread(&path, &e)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Schedule::default()),
            Err(e) => Err(e),
        }
    }

    /// Writes the schedule in one step: a reader sees the old file or the
    /// new one. Only the days that have changed are written, so that
    /// nothing a later version of the app has put there is lost. A file
    /// that cannot be read is an error and stays as it is.
    pub fn save_schedule(&self, schedule: &Schedule) -> io::Result<()> {
        rewrite(&self.schedule_path(), schedule, 2)
    }
}
