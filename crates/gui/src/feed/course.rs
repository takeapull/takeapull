//! The workout of a ride as the screen shows it: its steps by their names, what every second asks, and how the rider sits
//! for it. Where the ride is in it, the feed says.
use super::{Plan, Step, names::names, past::begins, posture};
use std::{ops::Range, rc::Rc};
use takeapull_core::workout::{Scaling, Step as WorkoutStep, Workout};
use takeapull_figure::change::Position;

pub struct Course {
    workout: Workout,
    name: Rc<str>,
    scaling: Scaling,
    plan: Rc<Plan>,
    /// Which steps of the file are one for the rider.
    parts: Vec<Range<usize>>,
    /// The second at which every step begins, and what it is called.
    begins: Vec<u32>,
    labels: Vec<Rc<str>>,
    /// The target of every second as a share of the threshold power.
    targets: Vec<Option<f64>>,
}

/// Where the ride is in the workout.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub step: Step,
    /// None in the last one.
    pub next: Option<Step>,
    /// The number of the step after this one, in the steps of the file.
    pub after: usize,
}

impl Place {
    /// The step at its end.
    pub fn at_its_end(mut self) -> Self {
        self.step.remaining_s = 0;
        self
    }

    /// Mean watts of the step so far. `ridden`: power of every second of the workout, as a share of the threshold power.
    pub fn mean(&self, ridden: &[Option<f32>], ftp_w: f64) -> Option<f64> {
        let own = ridden.get(self.step.begins_s as usize..)?;
        let sum = own.iter().copied().sum::<Option<f32>>()?;
        (!own.is_empty()).then(|| ftp_w * f64::from(sum) / own.len() as f64)
    }
}

impl Course {
    pub fn new(workout: Workout, ftp_w: u32) -> Self {
        let scaling = Scaling::new(ftp_w);
        Self {
            begins: begins(&workout),
            name: takeapull_store::shown_name(&workout).to_string().into(),
            labels: names(&workout, scaling).into_iter().map(Rc::from).collect(),
            plan: Rc::new(Plan::new(&workout, scaling)),
            parts: parts(&workout, scaling),
            targets: targets(&workout, scaling),
            workout,
            scaling,
        }
    }

    pub fn workout(&self) -> &Workout {
        &self.workout
    }

    pub fn name(&self) -> Rc<str> {
        self.name.clone()
    }

    pub fn ftp(&self) -> u32 {
        self.scaling.ftp_w
    }

    /// How hard the workout is made, per cent.
    pub fn scale(&self) -> u32 {
        self.scaling.intensity_scale_pct
    }

    /// What is asked, with everything that has been changed on the way.
    pub fn plan(&self) -> &Rc<Plan> {
        &self.plan
    }

    pub fn duration_s(&self) -> u32 {
        self.plan.duration_s()
    }

    /// The same workout as it was, for the same rider.
    pub fn again(&mut self) {
        *self = Self::new(self.workout.clone(), self.ftp());
    }

    /// So many per cent of the workout from this second on. What has been ridden was asked for as it was.
    pub fn scale_to(&mut self, percent: u32, position: u32) {
        self.scaling = self.scaling.with_intensity_scale(percent);
        let plan = Plan::new(&self.workout, self.scaling);
        self.plan = Rc::new(self.plan.with(&plan, position));
        self.parts = parts(&self.workout, self.scaling);
        let rest = targets(&self.workout, self.scaling);
        let from = (position as usize).min(rest.len());
        self.targets[from..].copy_from_slice(&rest[from..]);
    }

    /// The target of this second as a share of the threshold power. After the last one there is none.
    pub fn share_at(&self, position: u32) -> Option<f64> {
        self.targets.get(position as usize).copied().flatten()
    }

    /// The step at a second of the workout, by its number, and the second at which it begins.
    pub fn step_at(&self, position: u32) -> Option<(usize, u32)> {
        let i = self.begins.partition_point(|begins| *begins <= position);
        let i = i.checked_sub(1).filter(|_| position < self.duration_s())?;
        Some((i, self.begins[i]))
    }

    /// The second at which a step begins. That after the last one is the end.
    pub fn begins(&self, step: usize) -> u32 {
        self.begins.get(step).copied().unwrap_or(self.duration_s())
    }

    pub fn label(&self, position: u32) -> Rc<str> {
        let label = self.step_at(position).map(|(i, _)| self.labels[i].clone());
        label.unwrap_or_default()
    }

    /// What the rider sees of the workout at this second. A step that is part of the one before counts from where that
    /// began.
    pub fn place(&self, position: u32) -> Option<Place> {
        let (i, _) = self.step_at(position)?;
        let own = self.parts.partition_point(|own| own.end <= i);
        let Range { start, end } = self.parts.get(own)?.clone();
        Some(Place {
            step: self.step(own, position - self.begins[start])?,
            next: self.step(own + 1, 0),
            after: end,
        })
    }

    /// All steps as the rider sees them, each at its beginning.
    pub fn steps(&self) -> Vec<Step> {
        let steps = (0..self.parts.len()).filter_map(|i| self.step(i, 0));
        steps.collect()
    }

    /// How the rider sits.
    pub fn pose_at(&self, position: u32) -> Position {
        let by_step = || {
            let (i, begins) = self.step_at(position)?;
            let effort = self.targets[position as usize]?;
            let duration = self.workout.steps[i].duration_s;
            Some(posture::of(effort, duration, position - begins, i))
        };
        let left = self.duration_s().saturating_sub(position);
        let at_the_end = (left <= posture::LAST).then_some(Position::Recovery);
        at_the_end.or_else(by_step).unwrap_or(Position::Hoods)
    }

    /// The step with this number in [`Self::parts`], after so many seconds of it.
    fn step(&self, i: usize, elapsed: u32) -> Option<Step> {
        let own = self.parts.get(i)?;
        let [begins_s, ends] = [own.start, own.end].map(|i| self.begins(i));
        let target = |step: &WorkoutStep, at| step.target_w_at(at, self.scaling);
        let [first, last] = [own.start, own.end - 1].map(|i| &self.workout.steps[i]);
        Some(Step {
            begins_s,
            duration_s: ends - begins_s,
            remaining_s: ends - begins_s - elapsed,
            start_w: target(first, 0),
            end_w: target(last, last.duration_s - 1),
        })
    }
}

/// Which steps of the file are one for the rider: those that follow each other at one level target. Nothing on the screen says
/// where one of them ends, be it a step that only asks for another cadence or the last rest of a set before a recovery. The
/// clock, the names, the blocks and "Skip step" all count these.
pub fn parts(workout: &Workout, scaling: Scaling) -> Vec<Range<usize>> {
    let steps = &workout.steps;
    let target = |step: &WorkoutStep, at| step.target_w_at(at, scaling);
    let is_level = |step: &WorkoutStep| step.target_start == step.target_end;
    let goes_on = |i: usize| {
        let [own, next] = [&steps[i - 1], &steps[i]];
        let ends = target(own, own.duration_s - 1);
        is_level(own) && is_level(next) && ends == target(next, 0)
    };
    let begins = (0..steps.len()).filter(|&i| i == 0 || !goes_on(i));
    let begins: Vec<_> = begins.chain([steps.len()]).collect();
    begins.windows(2).map(|own| own[0]..own[1]).collect()
}

/// The target of every second as a share of the threshold power.
fn targets(workout: &Workout, scaling: Scaling) -> Vec<Option<f64>> {
    let watts = workout.target_trace_w(scaling).into_iter();
    watts.map(|w| Some(w? / f64::from(scaling.ftp_w))).collect()
}
