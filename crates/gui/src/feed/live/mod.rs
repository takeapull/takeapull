//! A ride on the engine: the trainer and the sensors at one end, the store at the other, and all of it away from the
//! window, which only reads. What is on the screen is what the engine has said and what is recorded.
mod beat;
pub mod beside;
#[cfg(test)]
mod beside_tests;
mod check;
mod heard;
mod log;
mod pace;
#[cfg(test)]
mod recorder_tests;
pub mod sensors;
#[cfg(test)]
mod sensors_tests;
mod simulator;
mod task;
#[cfg(test)]
mod tests;
mod way;

pub use check::Checked;
pub use pace::{Crew, Notes, WayOut};
pub use simulator::{Legs, Simulator};
pub use task::Over;

use super::{Brake, Command, GoesOn, Reading, Source, Tick, Totals, course::Course, event::Sensor};
use anyhow::Result;
use beat::Beat;
use beside::Beside;
use check::Checks;
use heard::values;
use log::Log;
use sensors::Sensors;
use takeapull_core::{device::Status, session::Sample, workout::Workout};
use takeapull_engine::{EventKind, ResumeBy, RideState, Snapshot, UserCommand};
use takeapull_ride::{
    Connections, DEFAULT_MAX_TARGET_W, Known, PlanError, RidePlan, TraceFile, TraceSender,
    check::{CheckPlan, Habit, View},
};
use takeapull_store::Store;
use task::{Begins, News, Order};
use tokio::sync::watch;

/// The trainer is never asked for more than this many times the threshold power, or for 400 W where that is more. It is a
/// guard against a wrong number and in the way of no workout of the library.
const MOST: f64 = 2.5;
/// Before the first picture of a simulator that is asked for its seconds, so many are over: its devices are connected.
pub const OPENS: f64 = 3.;

/// Where a ride stands.
enum Stands {
    /// Nobody rides.
    Not,
    /// It has been asked for, and waits for the first pedal stroke. `snapshots`: none until the engine is there.
    Waits {
        snapshots: Option<watch::Receiver<Snapshot>>,
    },
    /// `begins`: when its first second began, by the clock of the task.
    Rides {
        begins: f64,
        snapshots: watch::Receiver<Snapshot>,
        log: Box<Log>,
    },
}

/// How it stands with a check of the trainer.
#[derive(Default)]
enum Checking {
    /// There is none.
    #[default]
    Not,
    /// It has been asked for. The view: none until the thread has begun it.
    Runs(Option<watch::Receiver<View>>),
    /// It is over, and nobody has taken what it has found.
    Over(Checked),
}

/// A ride that is over: everything that was recorded.
#[derive(Debug, Default)]
pub struct Recorded {
    pub rows: Vec<Sample>,
    pub over: Over,
}

pub struct Live {
    course: Course,
    crew: Crew,
    /// Those of the simulated rider.
    legs: Option<Legs>,
    /// Somebody is asked to turn the pedals, although there is no ride yet.
    asked: bool,
    stands: Stands,
    /// The window goes, and until then everything stays as it was on it.
    stays: bool,
    /// What is ridden is written down.
    saves: bool,
    /// The ride that is over, until somebody takes it.
    recorded: Option<Recorded>,
    checking: Checking,
    /// What the trainer of the simulator is like when it is checked. Mostly nothing is wrong with it.
    like: Option<Habit>,
    /// In a test the simulator can pass for a trainer of the rider's own.
    #[cfg(test)]
    real: bool,
    /// And what a check of it finds can be something else.
    #[cfg(test)]
    finds: fn(&mut takeapull_ride::check::Findings),
}

impl Live {
    pub fn new(workout: Workout, ftp_w: u32, crew: Crew, legs: Option<Legs>) -> Self {
        Self {
            course: Course::new(workout, ftp_w),
            crew,
            legs,
            asked: false,
            stands: Stands::Not,
            stays: false,
            saves: true,
            recorded: None,
            checking: Checking::Not,
            like: None,
            #[cfg(test)]
            real: false,
            #[cfg(test)]
            finds: |_| (),
        }
    }

    /// The next checks are those of a trainer with something wrong. Only on the simulator.
    pub fn like(&mut self, habit: Option<Habit>) {
        self.like = habit;
    }

    /// Nobody is told any more that the rider and his devices are made up.
    #[cfg(test)]
    pub fn pass_for_real(&mut self) {
        self.real = true;
    }

    /// The link of the simulator's trainer goes for so many seconds.
    #[cfg(test)]
    pub fn unlink(&mut self, seconds: f64) {
        self.legs.iter_mut().for_each(|own| own.unlink(seconds));
    }

    /// It keeps its link and sends nothing for so many seconds, as many a trainer does whose pedals stand still.
    #[cfg(test)]
    pub fn mute(&mut self, seconds: f64) {
        self.legs.iter_mut().for_each(|own| own.mute(seconds));
    }

    /// The trainer of the simulator does nothing any more that it is asked for, and confirms nothing.
    #[cfg(test)]
    pub fn deafen(&mut self) {
        self.legs.iter_mut().for_each(Legs::deafen);
    }

    /// Nobody is there any more who could do anything.
    #[cfg(test)]
    pub fn breaks_off(&self) {
        self.crew.breaks_off();
    }

    /// For what no emulated trainer leads to.
    #[cfg(test)]
    pub fn find(&mut self, finds: fn(&mut takeapull_ride::check::Findings)) {
        self.finds = finds;
    }

    /// A ride on the simulator. `paced`: by the clock of the computer, and not only as far as somebody asks for. `trace`:
    /// where it is written down how regular all of it was.
    pub fn simulated(
        workout: Workout,
        ftp_w: u32,
        simulator: Simulator,
        known: Known,
        paced: bool,
        trace: Option<TraceFile>,
    ) -> Result<Self> {
        let mut legs = None;
        // its links are made up, and nobody wants to know of them
        let open = |_| {
            let (connections, own) = simulator.open(known);
            legs = Some(own);
            connections
        };
        let mut crew = Crew::new(open, paced, trace)?;
        crew.go_on(OPENS);
        Ok(Self::new(workout, ftp_w, crew, legs))
    }

    /// A ride on the devices that `open` connects, by the clock of the computer.
    pub fn real(
        workout: Workout,
        ftp_w: u32,
        open: impl FnOnce(Option<TraceSender>) -> Connections,
        trace: Option<TraceFile>,
    ) -> Result<Self> {
        Ok(Self::new(
            workout,
            ftp_w,
            Crew::new(open, true, trace)?,
            None,
        ))
    }

    /// The sensors, as the rest of the app sees them. `kept`: those in use belong into the settings.
    pub fn sensors(&self, kept: bool) -> Sensors {
        Sensors::new(&self.crew, kept)
    }

    /// The way into its trace.
    pub fn notes(&self) -> Notes {
        self.crew.notes()
    }

    /// The end of its ride, for whoever cannot wait for the pictures.
    pub fn way_out(&self) -> WayOut {
        self.crew.way_out()
    }

    /// The pedals of a simulated rider do not stand still because somebody in front of the screen wants that.
    pub fn source(&self) -> Source {
        let simulated = self.legs.is_some();
        #[cfg(test)]
        let simulated = simulated && !self.real;
        Source {
            feels: !simulated,
            simulated,
        }
    }

    pub fn workout(&self) -> &Workout {
        self.course.workout()
    }

    pub fn ftp(&self) -> u32 {
        self.course.ftp()
    }

    /// Another workout, or another rider.
    pub fn take(&mut self, workout: Workout, ftp_w: u32) {
        self.course = Course::new(workout, ftp_w);
    }

    /// The workout as an engine rides it.
    fn plan(&self) -> Result<RidePlan, PlanError> {
        let (workout, ftp) = (self.workout().clone(), self.ftp());
        RidePlan::new(workout, ftp, self.course.scale(), most_w(ftp))
    }

    /// Why this workout is not one to ride, if it is not.
    pub fn refusal(&self) -> Option<PlanError> {
        self.plan().err()
    }

    /// The ride is to begin as soon as somebody pedals.
    pub fn begin(&mut self, store: Option<Store>, beside: Beside) -> Result<(), PlanError> {
        self.course.again();
        let plan = self.plan()?.knowing(beside.background.clone());
        self.crew.ask(Order::Begin(Box::new(Begins {
            plan,
            store,
            beat: Beat::new(&self.course),
            beside,
        })));
        self.stands = Stands::Waits { snapshots: None };
        self.saves = true;
        let now = self.crew.clock.now();
        let state = self.crew.state.borrow();
        self.legs.iter_mut().for_each(|own| own.begin(now, &state));
        drop(state);
        self.recorded = None;
        Ok(())
    }

    /// Whether the screen asks somebody to turn the pedals. A simulated rider does it.
    pub fn ask_to_pedal(&mut self, asked: bool) {
        self.asked = asked;
    }

    pub fn command(&mut self, command: Command) {
        let ask = |command| self.crew.ask(Order::Ride(command));
        match command {
            Command::TogglePause => ask(UserCommand::TogglePause),
            Command::SkipStep => {
                // on the screen steps that ask for the same power are one
                let Stands::Rides { log, .. } = &self.stands else {
                    return;
                };
                let own = self.course.step_at(log.position()).map(|own| own.0);
                let after = self.course.place(log.position()).map(|own| own.after);
                for _ in own.unwrap_or(0)..after.unwrap_or(0) {
                    ask(UserCommand::SkipStep);
                }
            }
            Command::Scale(percent) => {
                let way = match percent > 0 {
                    true => UserCommand::IntensityUp,
                    false => UserCommand::IntensityDown,
                };
                (0..percent.abs()).for_each(|_| ask(way));
            }
        }
    }

    /// Ends the ride. It is over once the engine says so.
    pub fn end(&mut self) {
        self.crew.ask(Order::Ride(UserCommand::End));
    }

    /// The trainer in use is to be checked. Not while somebody rides.
    pub fn check(&mut self, plan: CheckPlan, beside: Beside) {
        let like = self.like;
        self.crew
            .ask(Order::Check(Box::new(Checks { plan, like, beside })));
        self.checking = Checking::Runs(None);
    }

    /// What the rider says after a check: whether the pedals turn freely.
    pub fn feel(&mut self, free: Option<bool>) {
        self.crew.ask(Order::Feel(free));
    }

    /// The check ends as soon as the trainer has let go.
    pub fn stop_check(&mut self) {
        self.crew.ask(Order::StopCheck);
    }

    /// Whether the trainer is being checked.
    pub fn checks(&self) -> bool {
        matches!(self.checking, Checking::Runs(_))
    }

    /// How the check stands at this moment, once it has begun.
    pub fn view(&self) -> Option<View> {
        let Checking::Runs(Some(own)) = &self.checking else {
            return None;
        };
        let own = *own.borrow();
        #[cfg(test)]
        let own = View {
            simulated: own.simulated && !self.real,
            ..own
        };
        Some(own)
    }

    /// What the check has found, once, as soon as it is over.
    pub fn checked(&mut self) -> Option<Checked> {
        match std::mem::take(&mut self.checking) {
            Checking::Over(own) => {
                #[cfg(test)]
                let own = own.map(|mut own| {
                    own.simulated &= !self.real;
                    (self.finds)(&mut own);
                    own
                });
                Some(own)
            }
            own => {
                self.checking = own;
                None
            }
        }
    }

    /// The ride that is over, once.
    pub fn recorded(&mut self) -> Option<Recorded> {
        self.recorded.take()
    }

    /// The time goes on by so many seconds, and what has happened in them is known.
    pub fn go_on(&mut self, seconds: f64) {
        self.crew.go_on(seconds);
        if !self.stays {
            self.hear_all();
        }
        let second = matches!(self.stands, Stands::Rides { .. }).then(|| self.seconds());
        let (now, state) = (self.crew.clock.now(), self.crew.state.borrow());
        let legs = self.legs.iter_mut();
        legs.for_each(|own| own.go_on(now, second, self.asked, &state));
    }

    /// The window goes: a ride that is under way ends, and the trainer lets go. The ride is stored before this is over, if
    /// its folder answers. Says whether the trainer has confirmed it.
    pub fn close(&mut self) -> bool {
        self.end();
        let has_let_go = self.crew.close();
        self.hear_all();
        has_let_go
    }

    /// The window is about to go, and the ride ends behind it: here it stands still at the second that it had.
    /// [`Live::close`] hears the rest.
    pub fn stay(&mut self) {
        self.stays = true;
    }

    /// The trainer is to let go. Says whether it has, and waits only until that is known.
    pub fn lets_go(&mut self) -> bool {
        self.crew.lets_go()
    }

    /// How it is with the devices, for somebody on another thread.
    #[cfg(all(test, unix))]
    pub fn state(&self) -> watch::Receiver<takeapull_ride::State> {
        self.crew.state.clone()
    }

    /// Whether a ride waits for the first pedal stroke or is under way.
    pub fn rides(&self) -> bool {
        !matches!(self.stands, Stands::Not)
    }

    /// Whether the trainer may still hold a load that nobody asks for any more.
    pub fn holds(&self) -> bool {
        !self.rides() && !self.checks() && self.crew.state.borrow().trainer.unsure
    }

    /// Whether the seconds have to be asked for.
    pub fn steps(&self) -> bool {
        self.crew.steps()
    }

    /// Goes on without a picture up to a second of the ride. Only where time does not go by itself.
    pub fn go_to(&mut self, second: f64) {
        const STEP: f64 = 0.25;
        while self.crew.steps() && !matches!(self.stands, Stands::Not) {
            let left = second - self.seconds();
            if left <= 0. {
                break;
            }
            self.go_on(left.min(STEP));
        }
    }

    fn hear_all(&mut self) {
        // before the last news are heard: nothing comes after them
        let is_over = self.crew.is_over();
        while let Some(news) = self.crew.news() {
            self.hear(news);
        }
        // nobody is left who could say what the check has found
        if is_over && self.checks() {
            self.checking = Checking::Over(None);
        }
    }

    fn hear(&mut self, news: News) {
        match (news, &mut self.stands) {
            (News::Checks(view), _) => self.checking = Checking::Runs(Some(view)),
            (News::Checked(found), _) => self.checking = Checking::Over(found),
            (News::Waits(own), Stands::Waits { snapshots }) => *snapshots = Some(own),
            (
                News::Event(event, at),
                Stands::Waits {
                    snapshots: Some(own),
                },
            ) if event.kind == EventKind::Started => {
                let snapshots = own.clone();
                let before = values(&self.crew.state.borrow(), &self.crew.clock);
                let log = Log::new(&self.course, before);
                self.stands = Stands::Rides {
                    begins: at,
                    snapshots,
                    log: Box::new(log),
                };
            }
            (News::Event(event, _), Stands::Rides { log, .. }) => {
                log.hear(&event.kind, &mut self.course);
            }
            (News::Saves(own), _) => self.saves = own,
            (News::Over(over), _) => {
                let rows = match std::mem::replace(&mut self.stands, Stands::Not) {
                    Stands::Rides { log, .. } => log.into_rows(),
                    Stands::Not | Stands::Waits { .. } => Vec::new(),
                };
                self.legs.iter_mut().for_each(Legs::rest);
                self.recorded = Some(Recorded { rows, over: *over });
            }
            _ => {}
        }
    }

    /// Seconds since the ride began. They never run ahead of what the engine has said: between two of its seconds this is
    /// the one that is not over yet.
    fn seconds(&self) -> f64 {
        const LAST: f64 = 1. - 1e-6;
        match &self.stands {
            Stands::Rides { begins, log, .. } => {
                let over = log.rows().len() as f64;
                (self.crew.clock.now() - begins).clamp(over, over + LAST)
            }
            Stands::Not | Stands::Waits { .. } => 0.,
        }
    }

    /// How the ride stands at this moment.
    pub fn at(&mut self) -> Tick {
        let seconds = self.seconds();
        let (readings, log) = match &mut self.stands {
            Stands::Rides { log, .. } => {
                let readings = Sensor::ALL.map(|sensor| log.reading(sensor, seconds));
                (readings, Some(log))
            }
            Stands::Not | Stands::Waits { .. } => ([Reading::NEVER; 3], None),
        };
        let position = log.as_ref().map_or(0, |log| log.position());
        let paused = log.as_ref().and_then(|log| log.paused());
        let let_go = log.as_ref().and_then(|log| log.let_go());
        let refuses = log.as_ref().is_some_and(|log| log.refuses());
        let histories = log.map(|log| log.histories());
        let snapshots = match &self.stands {
            Stands::Waits { snapshots } => snapshots.as_ref(),
            Stands::Rides { snapshots, .. } => Some(snapshots),
            Stands::Not => None,
        };
        let snapshot = snapshots.map(|own| own.borrow());
        let goes_on = snapshot.as_ref().map(|own| goes_on(own));
        let is_unsure = snapshot.as_ref().is_some_and(|own| own.erg.unsure);
        let waits = matches!(self.stands, Stands::Waits { .. });
        let snapshot = snapshot.filter(|_| !waits);
        // it may have taken the target since the last second was over
        let erg = snapshot.as_ref().map(|own| own.erg);
        let brake = match erg.filter(|own| refuses && !own.on) {
            None => Brake::Holds,
            Some(own) if own.silent => Brake::Silent,
            Some(_) => Brake::Refuses,
        };
        let course = &self.course;
        let ftp_w = f64::from(course.ftp());
        let place = course.place(position);
        let ridden = histories.as_ref().map(|own| own.ridden.clone());
        let ridden = ridden.unwrap_or_default();
        // the trainer may not give what the workout asks
        let limit = snapshot.as_ref().filter(|own| own.erg.clamped);
        let limit = limit.filter(|own| paused.is_none() && !own.erg.easing);
        let limit = limit.and_then(|own| own.target_w).map(f64::from);
        let target_w = course.share_at(position).map(|share| share * ftp_w);
        let metrics = snapshot.as_ref().map(|own| own.metrics).unwrap_or_default();
        let [power, cadence, heart] = readings;
        Tick {
            seconds,
            waits,
            paused: paused.is_some(),
            unsaved: !self.saves,
            goes_on: goes_on.unwrap_or_default(),
            may_brake: (paused.is_some() || waits) && is_unsure,
            let_go,
            over: self.recorded.is_some(),
            name: course.name(),
            label: course.label(position),
            step: place.map(|own| own.step),
            next: place.and_then(|own| own.next),
            brake,
            target_w: target_w.map(|own| own.min(limit.unwrap_or(own))),
            average_w: place.and_then(|own| own.mean(&ridden, ftp_w)),
            ftp_w,
            scale: course.scale(),
            power,
            cadence,
            heart,
            came: self.crew.came.borrow().clone(),
            ridden,
            pauses: histories
                .as_ref()
                .map(|own| own.pauses.clone())
                .unwrap_or_default(),
            cadence_before: histories
                .as_ref()
                .map(|own| own.cadence.clone())
                .unwrap_or_default(),
            heart_before: histories.map(|own| own.heart.clone()).unwrap_or_default(),
            totals: Totals {
                weighted_w: metrics.weighted_power_w,
                intensity: metrics.intensity,
                work_kj: metrics.work_kj,
                load: metrics.load,
            },
            pose: course.pose_at(position),
            plan: course.plan().clone(),
        }
    }
}

/// What the engine waits for while the ride stands.
fn goes_on(own: &Snapshot) -> GoesOn {
    let is_lost = matches!(
        own.trainer.status,
        Some(Status::Lost | Status::Reconnecting)
    );
    match (own.state, own.resume_by) {
        (RideState::Paused(_), Some(ResumeBy::Command)) => GoesOn::ByKey,
        (RideState::Paused(_), None) => GoesOn::WithTrainer,
        (RideState::Starting, _) if is_lost => GoesOn::WithTrainer,
        // that, or it goes on already and nobody has heard of it here
        _ => GoesOn::ByPedals,
    }
}

/// The most that the trainer is asked for.
fn most_w(ftp_w: u32) -> u16 {
    let most = (MOST * f64::from(ftp_w)).round() as u16;
    most.max(DEFAULT_MAX_TARGET_W)
}
