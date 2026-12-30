//! A ride from the store.
use crate::feed::{
    Plan,
    past::{Past, positions},
    show_ride,
};
use anyhow::{Context, Result};
use chrono::NaiveDate;
use std::{
    io,
    path::{Path, PathBuf},
    rc::Rc,
};
use takeapull_core::{
    session::{Event, EventType, Mode, PowerCurve, Sample, SessionSummary, Source},
    workout::{Origin, Scaling, Step, StepRole, Workout, WorkoutId},
};
use takeapull_formats::fit;
use takeapull_store::{
    Copy, Library, SessionFiles, Store, SurveyPost, read_rr, read_session, read_survey, shown_name,
    write_survey,
};

const FREE: &str = "Free ride";

#[derive(Debug)]
pub struct Ride {
    pub day: NaiveDate,
    pub workout: Option<WorkoutId>,
    pub past: Rc<Past>,
    /// The best power for every time.
    pub curve: PowerCurve,
    /// So many of its seconds are in the files and cannot be read.
    pub unread_s: usize,
    /// Nobody has ridden it but the simulator.
    pub simulated: bool,
    dir: PathBuf,
}

impl Ride {
    /// `ftp`: the threshold power of the rider, for a ride that does not say its own.
    pub fn new(
        files: SessionFiles,
        summary: SessionSummary,
        day: NaiveDate,
        library: &Library,
        ftp: u32,
    ) -> Self {
        let session = &files.session;
        let ftp = session.ftp_used_w.unwrap_or(ftp).max(1);
        let known = session.workout_id.and_then(|id| library.by_id(&id));
        let record = session.workout.as_ref().map(|own| own.to_workout());
        let workout = record.filter(|own| session.mode != Mode::Free && !own.steps.is_empty());
        let name = match (known, &workout) {
            (Some(known), _) => known.shown_name().to_string(),
            (None, Some(own)) => show_ride::name_of(session.workout_id)
                .map_or_else(|| shown_name(own).to_string(), Into::into),
            (None, None) => FREE.into(),
        };
        let past = match &workout {
            Some(own) => {
                let start = session.intensity_scale_pct.unwrap_or(100);
                let scaling = Scaling::new(ftp).with_intensity_scale(start);
                let plan = asked(own, scaling, &files.events, &files.samples);
                let ended = positions(own, &files.samples).last().copied();
                let whole = ended.is_some_and(|ended| ended >= own.duration_s());
                let scales = files.events.iter().rev();
                let mut scales = scales.filter(|own| own.kind == EventType::IntensityChange);
                let scale = scales.find_map(|own| own.value_to);
                Past {
                    turned_down: scale.is_some_and(|own| own < f64::from(start)),
                    ..Past::new(own, name, plan, ftp, &files.samples, &summary, whole)
                }
            }
            None => {
                let mut own = Workout::new(Origin::UserCreated);
                own.push(Step::free(StepRole::Work, summary.riding_s.max(1) as u32));
                let plan = Rc::new(Plan::new(&own, Scaling::new(ftp)));
                Past::new(&own, name, plan, ftp, &files.samples, &summary, true)
            }
        };
        Self {
            day,
            workout: session.workout_id,
            past: Rc::new(past),
            curve: summary.power_curve,
            unread_s: 0,
            simulated: session.source == Source::Simulator,
            dir: files.dir,
        }
    }

    /// What the rider has said of it.
    pub fn survey(&self) -> SurveyPost {
        read_survey(&self.dir)
    }

    pub fn keep_survey(&self, survey: &SurveyPost) -> io::Result<()> {
        // a ride of which nothing was said has no such file
        if *survey == self.survey() {
            return Ok(());
        }
        write_survey(&self.dir, survey)
    }

    /// The file of this ride that the rider can find.
    pub fn copy(&self, store: &Store) -> Copy {
        store.copy_of(&self.dir)
    }

    pub fn write_copy(&self, store: &Store) -> Result<PathBuf> {
        self.to_copy(store).write()
    }

    /// What there is to write for it.
    pub fn to_copy(&self, store: &Store) -> ToCopy {
        ToCopy {
            store: store.clone(),
            dir: self.dir.clone(),
            day: self.day.to_string(),
            name: self.past.name.to_string(),
        }
    }

    /// Where its files are.
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

/// The copy of a ride that is still to be written. Any thread can do that.
pub struct ToCopy {
    store: Store,
    dir: PathBuf,
    day: String,
    name: String,
}

impl ToCopy {
    pub fn write(&self) -> Result<PathBuf> {
        let files = read_session(&self.dir)?;
        let start = files.start_time().context("it does not say when it was")?;
        let ride =
            fit::Ride::from_recording(&files.session.source, start, &files.samples, &files.events);
        let mut ride = ride.context("nothing was recorded")?;
        ride.rr = read_rr(&self.dir)?;
        let bytes = fit::encode(&ride)?;
        // early in the name, where no list of files cuts it off
        let mark = if ride.simulated { "Simulated " } else { "" };
        let name = format!("{} {mark}{}", self.day, self.name);
        Ok(self.store.write_copy(&self.dir, &name, &bytes)?)
    }
}

/// What the workout asked, with everything that the rider changed on the way.
fn asked(workout: &Workout, scaling: Scaling, events: &[Event], rows: &[Sample]) -> Rc<Plan> {
    let at = positions(workout, rows);
    let changes = events.iter().filter_map(|event| {
        let to = event
            .value_to
            .filter(|_| event.kind == EventType::IntensityChange)?;
        // rows can be missing, so it is not the one with this number
        let row = rows.partition_point(|own| own.t_s < event.t_s);
        Some((at[row], to.round() as u32))
    });
    let plan = changes.fold(Plan::new(workout, scaling), |plan, (from, to)| {
        plan.with(&Plan::new(workout, scaling.with_intensity_scale(to)), from)
    });
    Rc::new(plan)
}
