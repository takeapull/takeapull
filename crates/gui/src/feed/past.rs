//! A ride that is over: everything that is told of it, from its rows as they are recorded.
use super::{
    Plan,
    pauses::{Pause, pauses},
};
use std::rc::Rc;
use takeapull_core::{
    session::{Held, Sample, SessionSummary, StepResult, held, sets, step_held},
    workout::Workout,
};

#[derive(Clone, Debug)]
pub struct Past {
    /// The name of the workout.
    pub name: String,
    pub plan: Rc<Plan>,
    pub ftp_w: f64,
    /// Power of every second of the workout, as a share of the threshold power, and heart rate. None where it was skipped
    /// or nothing came from the sensor.
    pub ridden: Vec<Option<f32>>,
    pub pauses: Vec<Pause>,
    pub heart: Vec<Option<f32>>,
    /// The mean heart rate.
    pub heart_mean: Option<f64>,
    pub weighted_w: Option<f64>,
    pub intensity: Option<f64>,
    pub work_kj: f64,
    pub load: Option<f64>,
    /// None where nothing was asked.
    pub held: Option<Held>,
    /// Whether all hard steps were held, also in a workout with a single set. None in one without any.
    pub sets_held: Option<bool>,
    /// The workout was easier at its end than at its beginning.
    pub turned_down: bool,
    pub riding_s: u32,
    /// The second of the workout at which it was ended. None if it was ridden to its end.
    pub ended_s: Option<u32>,
    /// It was ended before there was anything to count.
    pub barely: bool,
}

impl Past {
    /// `plan`: what was asked, with everything that the rider changed on the way. `whole`: the workout went to its end.
    /// `summary`: what the rows add up to.
    pub fn new(
        workout: &Workout,
        name: String,
        plan: Rc<Plan>,
        ftp_w: u32,
        rows: &[Sample],
        summary: &SessionSummary,
        whole: bool,
    ) -> Self {
        let begins = begins(workout);
        let duration = plan.duration_s();
        let (mut ridden, mut heart) = (Vec::new(), Vec::new());
        let positions = positions(workout, rows);
        for (row, position) in rows.iter().zip(&positions).filter(|own| !own.0.paused) {
            for values in [&mut ridden, &mut heart] {
                // what was skipped
                values.resize(*position as usize, None);
            }
            let share = |watts| (f64::from(watts) / f64::from(ftp_w)) as f32;
            ridden.push(row.power_w.map(share));
            heart.push(row.hr_bpm.map(f32::from));
        }
        let ended = positions.last().filter(|_| !whole).copied();
        let ended = ended.unwrap_or(duration);
        for values in [&mut ridden, &mut heart] {
            values.resize(ended as usize, None);
        }
        // before the first hard step is over no set can be held, and before the first minute no minute
        let sets = sets(workout, ftp_w);
        let counts_from = match sets.first().and_then(|set| set.first()) {
            Some(&first) if sets.len() > 1 => begins[first] + workout.steps[first].duration_s,
            _ => 60,
        };
        let steps = with_missing(&summary.steps, rows);
        let is_held = |&step: &usize| {
            let mut own = steps
                .iter()
                .filter(|own| own.step_index == Some(step as u32));
            own.any(|own| step_held(&workout.steps[step], own))
        };
        let sets_held = (!sets.is_empty()).then(|| sets.iter().flatten().all(is_held));
        Self {
            name,
            plan,
            ftp_w: f64::from(ftp_w),
            ridden,
            pauses: pauses(rows, &positions),
            heart,
            heart_mean: summary.average_hr_bpm(),
            weighted_w: summary.weighted_power_w(),
            intensity: summary.intensity_at(ftp_w),
            work_kj: summary.work_kj(),
            load: summary.load,
            held: held(workout, ftp_w, &steps, rows),
            sets_held,
            turned_down: false,
            riding_s: summary.riding_s as u32,
            ended_s: (ended < duration).then_some(ended),
            barely: ended < counts_from.min(duration),
        }
    }
}

/// The results of the steps, in which a second counts as ridden too if its row is missing between two ridden ones. Otherwise
/// a line that cannot be read would say that a set was not ridden to its end. How strong he was says what is left.
fn with_missing(steps: &[StepResult], rows: &[Sample]) -> Vec<StepResult> {
    let mut steps = steps.to_vec();
    for pair in rows.windows(2) {
        let missing = pair[1].t_s.saturating_sub(pair[0].t_s + 1);
        if missing == 0 || pair.iter().any(|own| own.paused) {
            continue;
        }
        // between two steps nobody knows whose it was
        let of = |row: &Sample| steps.iter().rposition(|own| own.start_s <= row.t_s);
        let [before, after] = [&pair[0], &pair[1]].map(of);
        for own in [before, after.filter(|_| after != before)] {
            own.into_iter()
                .for_each(|own| steps[own].riding_s += missing);
        }
    }
    steps
}

/// Goes through a workout with the rows of a ride.
pub struct Walk {
    begins: Vec<u32>,
    step: Option<u32>,
    /// The second of the workout that comes next.
    position: u32,
    /// The second of the ride in the last row, if it was ridden.
    ridden: Option<u32>,
}

impl Walk {
    pub fn new(workout: &Workout) -> Self {
        Self {
            begins: begins(workout),
            step: None,
            position: 0,
            ridden: None,
        }
    }

    /// The second of the workout that is ridden in this row, or at which the workout waits. A row that is missing between
    /// two ridden ones was ridden too.
    pub fn next(&mut self, row: &Sample) -> u32 {
        if row.step_index.is_some() && row.step_index != self.step {
            self.step = row.step_index;
            let own = self.step.and_then(|own| self.begins.get(own as usize));
            self.position = own.copied().unwrap_or(self.position);
        } else if let Some(last) = self.ridden.filter(|_| !row.paused) {
            self.position += row.t_s.saturating_sub(last + 1);
        }
        self.ridden = (!row.paused).then_some(row.t_s);
        let own = self.position;
        self.position += u32::from(!row.paused);
        own
    }
}

/// The second of the workout at every row: the one that is ridden in it, or the one at which the workout waits. The last one
/// is that after all of them.
pub fn positions(workout: &Workout, rows: &[Sample]) -> Vec<u32> {
    let mut walk = Walk::new(workout);
    let mut positions: Vec<_> = rows.iter().map(|row| walk.next(row)).collect();
    positions.push(walk.position);
    positions
}

/// The second at which every step begins.
pub fn begins(workout: &Workout) -> Vec<u32> {
    let begins = workout.steps.iter().scan(0, |second, step| {
        let own = *second;
        *second += step.duration_s;
        Some(own)
    });
    begins.collect()
}
