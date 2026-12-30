//! What the screen is told, once for every picture: one plain [`Tick`], and nothing else.
//!
//! It is shaped after the snapshot of `takeapull-engine`, with the short histories that the lines on the screen need.
//! [`live::Live`] makes it of what the engine says. A [`script::Script`] makes it for pictures and tests of the screens.
mod body;
pub mod came;
pub mod course;
pub mod devices;
pub mod event;
pub mod legs;
pub mod live;
mod names;
pub mod past;
pub mod pauses;
#[cfg(test)]
mod plan_tests;
pub mod posture;
pub mod script;
pub mod show_ride;
pub mod today;

use came::Came;
use live::{Checked, Live, Notes, WayOut, beside::Beside};
use pauses::Pause;
use script::Script;
use std::rc::Rc;
use takeapull_core::workout::{Scaling, Step as WorkoutStep, Workout};
use takeapull_figure::change::Position;
use takeapull_ride::{
    PlanError,
    check::{CheckPlan, View},
};
use takeapull_store::Store;

/// What is true of a ride by where it comes from. The screens claim nothing else.
#[derive(Clone, Copy, Debug)]
pub struct Source {
    /// It knows when the pedals stand still, pauses then, and goes on when they turn again.
    pub feels: bool,
    /// Its rider and his devices are made up.
    pub simulated: bool,
}

/// Where a ride comes from.
pub enum Feed {
    Script(Box<Script>),
    Live(Box<Live>),
}

impl Feed {
    pub fn source(&self) -> Source {
        match self {
            Self::Script(_) => Script::SOURCE,
            Self::Live(own) => own.source(),
        }
    }

    pub fn workout(&self) -> &Workout {
        match self {
            Self::Script(own) => own.workout(),
            Self::Live(own) => own.workout(),
        }
    }

    /// The threshold power that the ride is made of.
    pub fn ftp(&self) -> u32 {
        match self {
            Self::Script(own) => own.ftp(),
            Self::Live(own) => own.ftp(),
        }
    }

    /// The ride from its beginning for somebody with this threshold power.
    pub fn measure_by(&mut self, ftp: u32) {
        match self {
            Self::Script(own) => own.measure_by(ftp),
            Self::Live(own) if own.ftp() != ftp => own.take(own.workout().clone(), ftp),
            Self::Live(_) => {}
        }
    }

    /// Another workout, from its beginning.
    pub fn take(&mut self, workout: &Workout) {
        match self {
            Self::Script(own) => own.take(workout),
            Self::Live(own) => own.take(workout.clone(), own.ftp()),
        }
    }

    /// The ride from its beginning, without any command.
    pub fn again(&mut self) {
        match self {
            Self::Script(own) => own.again(),
            Self::Live(own) => own.take(own.workout().clone(), own.ftp()),
        }
    }

    /// This time there is no such sensor. An engine knows it by itself.
    pub fn without(&mut self, sensor: event::Sensor) {
        if let Self::Script(own) = self {
            own.without(sensor);
        }
    }

    /// Somebody wants to ride. A script needs nobody for it. `store`: where the ride is to be recorded.
    /// `beside`: what goes on beside its pictures. An error if this workout is not one to ride: then there is no ride.
    pub fn begin(&mut self, store: Option<Store>, beside: Beside) -> Result<(), PlanError> {
        match self {
            Self::Script(_) => Ok(()),
            Self::Live(own) => own.begin(store, beside),
        }
    }

    /// Why this workout is not one to ride, if it is not. A script rides everything.
    pub fn refusal(&self) -> Option<PlanError> {
        match self {
            Self::Script(_) => None,
            Self::Live(own) => own.refusal(),
        }
    }

    /// Whether a ride waits for the first pedal stroke or is under way. A script holds nothing up.
    pub fn rides(&self) -> bool {
        matches!(self, Self::Live(own) if own.rides())
    }

    /// Whether the trainer may still hold a load that nobody asks for any more.
    pub fn holds(&self) -> bool {
        matches!(self, Self::Live(own) if own.holds())
    }

    /// The trainer in use is to be checked. A script has none.
    pub fn check(&mut self, plan: CheckPlan, beside: Beside) {
        if let Self::Live(own) = self {
            own.check(plan, beside);
        }
    }

    /// Whether the pedals turn freely after a check, as the rider says. If they do, the trainer does not brake any more.
    pub fn feel(&mut self, free: Option<bool>) {
        if let Self::Live(own) = self {
            own.feel(free);
        }
    }

    /// The check ends as soon as the trainer has let go.
    pub fn stop_check(&mut self) {
        if let Self::Live(own) = self {
            own.stop_check();
        }
    }

    /// Whether the trainer is being checked.
    pub fn checks(&self) -> bool {
        matches!(self, Self::Live(own) if own.checks())
    }

    /// How the check stands at this moment, once it has begun.
    pub fn view(&self) -> Option<View> {
        match self {
            Self::Script(_) => None,
            Self::Live(own) => own.view(),
        }
    }

    /// What the check has found, once, as soon as it is over.
    pub fn checked(&mut self) -> Option<Checked> {
        match self {
            Self::Script(_) => None,
            Self::Live(own) => own.checked(),
        }
    }

    /// The way into the trace of the engine.
    pub fn notes(&self) -> Notes {
        match self {
            Self::Script(_) => Notes::default(),
            Self::Live(own) => own.notes(),
        }
    }

    /// The end of the ride, for whoever cannot wait for the pictures.
    pub fn way_out(&self) -> WayOut {
        match self {
            Self::Script(_) => WayOut::default(),
            Self::Live(own) => own.way_out(),
        }
    }

    /// Whether time goes by only where somebody asks for it. Then nothing happens beside the pictures.
    pub fn steps(&self) -> bool {
        match self {
            Self::Script(_) => true,
            Self::Live(own) => own.steps(),
        }
    }

    /// Whether the screen asks somebody to turn the pedals. Only a simulated rider has to be told.
    pub fn ask_to_pedal(&mut self, asked: bool) {
        if let Self::Live(own) = self {
            own.ask_to_pedal(asked);
        }
    }

    /// The window is about to go, and nothing new begins on it.
    pub fn stay(&mut self) {
        if let Self::Live(own) = self {
            own.stay();
        }
    }

    /// The trainer is to let go. Says whether it has, and waits only until that is known.
    pub fn lets_go(&mut self) -> bool {
        match self {
            Self::Script(_) => true,
            Self::Live(own) => own.lets_go(),
        }
    }

    /// The app closes. Says whether the trainer has confirmed that it let go.
    pub fn close(&mut self) -> bool {
        match self {
            Self::Script(_) => true,
            Self::Live(own) => own.close(),
        }
    }

    /// The time goes on by so many seconds.
    pub fn go_on(&mut self, seconds: f64) {
        if let Self::Live(own) = self {
            own.go_on(seconds);
        }
    }

    /// Goes to a second of the ride without a picture.
    pub fn go_to(&mut self, second: f64) {
        if let Self::Live(own) = self {
            own.go_to(second);
        }
    }

    /// A command of the rider at a second of the ride.
    pub fn command(&mut self, command: Command, now: f64) {
        match self {
            Self::Script(own) => own.command(command, now),
            Self::Live(own) => own.command(command),
        }
    }

    /// How the ride stands: that of the script at this second, that of an engine now.
    pub fn at(&mut self, now: f64) -> Tick {
        match self {
            Self::Script(own) => own.at(now),
            Self::Live(own) => own.at(),
        }
    }
}

/// A step of a workout, as it is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlannedStep {
    pub duration_s: u32,
    /// Power at its beginning and at its end, as shares of the threshold power; None where the rider is free.
    pub power: Option<[f32; 2]>,
}

impl PlannedStep {
    /// This part of a step and the next one as one, if nobody could see on their targets where one ends.
    fn on_with(&self, next: &Self) -> Option<Self> {
        let [whole, own] = [self.duration_s + next.duration_s, self.duration_s].map(|s| s as f32);
        let power = match (self.power, next.power) {
            (None, None) => None,
            (Some([a, b]), Some([c, d])) => {
                let goes_on = a + (b - a) * whole / own;
                let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
                if !near(b, c) || !near(goes_on, d) {
                    return None;
                }
                Some([a, d])
            }
            _ => return None,
        };
        Some(Self {
            duration_s: self.duration_s + next.duration_s,
            power,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub steps: Vec<PlannedStep>,
}

impl Plan {
    /// The steps of the workout as the clock counts them.
    pub fn new(workout: &Workout, scaling: Scaling) -> Self {
        let share = |w: f64| (w / f64::from(scaling.ftp_w)) as f32;
        let steps = course::parts(workout, scaling).into_iter().map(|own| {
            let own = &workout.steps[own];
            let at = |step: &WorkoutStep, second| step.target_w_at(second, scaling).map(share);
            let ends = own.first().zip(own.last());
            PlannedStep {
                duration_s: own.iter().map(|step| step.duration_s).sum(),
                power: ends
                    .and_then(|(first, last)| Some([at(first, 0)?, at(last, last.duration_s)?])),
            }
        });
        Self {
            steps: steps.collect(),
        }
    }

    /// This plan up to a second, and the other one from there on. A step in which that second lies is whole if both ask the
    /// same of it.
    pub fn with(&self, other: &Self, from: u32) -> Self {
        let part = |plan: &Self, part: std::ops::Range<u32>| {
            let mut begins = 0;
            let steps = plan.steps.iter().filter_map(|step| {
                let own = begins..begins + step.duration_s;
                begins = own.end;
                let cut = own.start.max(part.start)..own.end.min(part.end);
                let at = |second: u32, [a, b]: [f32; 2]| {
                    a + (b - a) * (second - own.start) as f32 / step.duration_s as f32
                };
                (cut.start < cut.end).then(|| PlannedStep {
                    duration_s: cut.end - cut.start,
                    power: step
                        .power
                        .map(|ramp| [at(cut.start, ramp), at(cut.end, ramp)]),
                })
            });
            steps.collect::<Vec<_>>()
        };
        let mut steps = part(self, 0..from);
        let mut rest = part(other, from..u32::MAX).into_iter();
        let ends = other.steps.iter().scan(0, |ends, step| {
            *ends += step.duration_s;
            Some(*ends)
        });
        if from > 0 && !ends.into_iter().any(|end| end == from) {
            let both = steps.last().zip(rest.as_slice().first());
            if let Some(both) = both.and_then(|(last, first)| last.on_with(first)) {
                steps.pop();
                rest.next();
                steps.push(both);
            }
        }
        steps.extend(rest);
        Self { steps }
    }

    pub fn duration_s(&self) -> u32 {
        self.steps.iter().map(|step| step.duration_s).sum()
    }
}

/// A step of the workout as the rider sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    /// The second of the workout at which it begins.
    pub begins_s: u32,
    pub duration_s: u32,
    pub remaining_s: u32,
    /// Watts at its beginning; None without a target.
    pub start_w: Option<f64>,
    /// Watts in its last second.
    pub end_w: Option<f64>,
}

impl Step {
    /// Where its target goes: up is 1 and down -1.
    pub fn way(&self) -> i8 {
        way(self.start_w, self.end_w)
    }
}

/// Whether it is up from one target to another, 1, or down, -1. Less than a watt is neither, and neither is no target.
pub fn way(from: Option<f64>, to: Option<f64>) -> i8 {
    let jump = from.zip(to).map_or(0., |(from, to)| to - from);
    i8::from(jump >= 1.) - i8::from(jump <= -1.)
}

/// What a sensor says.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reading {
    pub value: Option<f64>,
    /// The sensor is lost: for how many seconds nothing has come from it. Without an end if there is none.
    pub lost: Option<f64>,
}

impl Reading {
    /// That of a sensor that is not there.
    pub const NEVER: Self = Self {
        value: None,
        lost: Some(f64::INFINITY),
    };
}

/// What the trainer does with the target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Brake {
    #[default]
    Holds,
    /// It gives no control, or does not take a target.
    Refuses,
    /// It does not answer, and may hold any target or none.
    Silent,
}

/// What ends a pause, or begins the ride, as things stand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GoesOn {
    /// Only the key.
    #[default]
    ByKey,
    /// The pedals, as soon as they turn. The key does it too.
    ByPedals,
    /// Nothing, before the trainer is back.
    WithTrainer,
}

/// What the rider can ask for on a ride.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    TogglePause,
    /// To the beginning of the next step, or of the last one to the end.
    SkipStep,
    /// The rest of the workout harder, or easier, by so many per cent.
    Scale(i32),
}

/// The ride so far, without its pauses. None where there is not enough of it yet.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Totals {
    pub weighted_w: Option<f64>,
    pub intensity: Option<f64>,
    pub work_kj: f64,
    pub load: Option<f64>,
}

/// Everything that the screen shows, at one moment.
#[derive(Clone, Debug)]
pub struct Tick {
    /// Seconds since the ride began, pauses included.
    pub seconds: f64,
    /// Nobody has pedalled yet, and nothing has begun.
    pub waits: bool,
    pub paused: bool,
    /// What ends the pause, on one, and what begins the ride before that.
    pub goes_on: GoesOn,
    /// While the ride stands: the trainer may hold a target of the app, and nobody knows.
    pub may_brake: bool,
    /// The legs have let go, and if they do not go on at once a pause follows.
    pub let_go: Option<LetGo>,
    /// Nothing writes this ride down at the moment.
    pub unsaved: bool,
    /// The workout is at its end.
    pub over: bool,
    /// The name of the workout.
    pub name: Rc<str>,
    pub plan: Rc<Plan>,
    pub step: Option<Step>,
    pub next: Option<Step>,
    /// What the step is called.
    pub label: Rc<str>,
    /// Watts asked of the rider now. None where he rides as he likes.
    pub target_w: Option<f64>,
    /// What the trainer does with the target.
    pub brake: Brake,
    /// Mean watts of the step so far.
    pub average_w: Option<f64>,
    pub ftp_w: f64,
    /// How hard the workout is made, per cent.
    pub scale: u32,
    /// Watts, the mean of the last three seconds. That of the cadence is too, the heart rate is as it was sent.
    pub power: Reading,
    pub cadence: Reading,
    pub heart: Reading,
    /// When the last readings came. There may be more of them than one a second.
    pub came: Came,
    /// Power of every second of the workout that is over, as a share of the threshold power. None where it was skipped.
    pub ridden: Rc<[Option<f32>]>,
    /// The pauses that are over.
    pub pauses: Rc<[Pause]>,
    /// Cadence and heart rate of the last seconds, pauses included, the newest last. None while there was none.
    pub cadence_before: Rc<[Option<f32>]>,
    pub heart_before: Rc<[Option<f32>]>,
    pub totals: Totals,
    /// How the rider sits.
    pub pose: Position,
}

impl Tick {
    /// Seconds of riding since the last pause was over, if there was one.
    pub fn since_pause(&self) -> Option<u32> {
        let last = self.pauses.last()?;
        Some((self.ridden.len() as u32).saturating_sub(last.to))
    }
}

/// The legs have let go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LetGo {
    /// The first second of the workout in which they stood still.
    pub from: u32,
    /// The last power before that, as a share of the threshold power.
    pub share: f32,
}

/// Seconds of cadence and heart rate that a tick remembers.
pub const REMEMBERS: usize = 240;
