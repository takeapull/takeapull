//! Where a ride is in its workout, from the events of the engine.
use crate::feed::past::{Walk, begins};
use takeapull_core::{session::Sample, workout::Workout};

pub struct Way {
    walk: Walk,
    /// The second at which every step begins, and that after the last one.
    begins: Vec<u32>,
    position: u32,
}

impl Way {
    pub fn new(workout: &Workout) -> Self {
        let mut begins = begins(workout);
        begins.push(workout.duration_s());
        Self {
            walk: Walk::new(workout),
            begins,
            position: 0,
        }
    }

    /// The second of the workout that is ridden now, or at which it waits.
    pub fn position(&self) -> u32 {
        self.position
    }

    /// A second is over. Which one of the workout it was.
    pub fn go_on(&mut self, sample: &Sample) -> u32 {
        let second = self.walk.next(sample);
        if !sample.paused {
            // something may have been skipped in it
            self.position = self.position.max(second + 1);
        }
        second
    }

    /// A step was skipped, and this one is next. None: there is no other.
    pub fn skip_to(&mut self, step: Option<usize>) {
        let last = self.begins.len() - 1;
        self.position = self.begins[step.unwrap_or(last).min(last)];
    }
}
