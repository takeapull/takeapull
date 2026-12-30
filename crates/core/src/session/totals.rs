//! Counts and metrics of a session, from its samples and events.

use super::{CLOCK_GAPS, EndReason, Event, EventType, Sample, Sensor, Session, SessionSummary};
use crate::device::pedalling;
use crate::workout::{Scaling, Workout};

/// Everything a session's summary needs, built one sample and one event at
/// a time. Fed live by the engine and from the files by crash recovery.
///
/// Which seconds count:
/// - paused samples count towards `elapsed_s` and `pause_total_s` only;
/// - power, heart rate and cadence metrics skip a sample whose value is
///   missing instead of counting it as 0.
///
/// The metrics are those of the [`SessionSummary`] it fills on the way,
/// the same one that is stored with the session and merged across
/// sessions, so there is one computation of each.
#[derive(Debug, Clone)]
pub struct SessionTotals {
    rows: u32,
    pedaling_s: u32,
    pause_total_s: u32,
    /// Samples played outside pauses, per step index.
    played: Vec<u32>,
    pause_count: u32,
    intensity_change_count: u32,
    skipped_step_count: u32,
    erg_stall_count: u32,
    sensor_drop_count: u32,
    sensor_drop_total_s: u32,
    /// Devices dropped and not back yet, with the second they dropped.
    open_drops: Vec<(Sensor, u32)>,
    /// The computer slept.
    has_clock_gap: bool,
    summary: SessionSummary,
}

impl Default for SessionTotals {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionTotals {
    /// Totals of a session whose FTP is not known: everything but the
    /// load.
    pub fn new() -> Self {
        Self::with_summary(SessionSummary::new(None))
    }

    /// Totals of a session ridden at `ftp_w`, its `ftp_used_w`.
    pub fn for_ftp(ftp_w: u32) -> Self {
        Self::with_summary(SessionSummary::new(Some(ftp_w)))
    }

    fn with_summary(summary: SessionSummary) -> Self {
        Self {
            rows: 0,
            pedaling_s: 0,
            pause_total_s: 0,
            played: Vec::new(),
            pause_count: 0,
            intensity_change_count: 0,
            skipped_step_count: 0,
            erg_stall_count: 0,
            sensor_drop_count: 0,
            sensor_drop_total_s: 0,
            open_drops: Vec::new(),
            has_clock_gap: false,
            summary,
        }
    }

    /// Adds the next sample.
    pub fn push_sample(&mut self, sample: &Sample) {
        self.summary.push(sample);
        self.rows += 1;
        if sample.paused {
            self.pause_total_s += 1;
            return;
        }
        if pedalling(sample.cadence_rpm, sample.power_w, sample.speed_kph) {
            self.pedaling_s += 1;
        }
        if let Some(index) = sample.step_index {
            let index = index as usize;
            if self.played.len() <= index {
                self.played.resize(index + 1, 0);
            }
            self.played[index] += 1;
        }
    }

    /// Adds an event.
    pub fn push_event(&mut self, event: &Event) {
        match event.kind {
            EventType::Pause => self.pause_count += 1,
            EventType::IntensityChange => self.intensity_change_count += 1,
            EventType::StepSkip => self.skipped_step_count += 1,
            EventType::ErgStall => self.erg_stall_count += 1,
            EventType::SensorDrop => {
                if let Some(sensor) = event.sensor()
                    && !self.open_drops.iter().any(|(s, _)| *s == sensor)
                {
                    self.sensor_drop_count += 1;
                    self.open_drops.push((sensor, event.t_s));
                }
            }
            EventType::SensorReconnect => {
                if let Some(sensor) = event.sensor()
                    && let Some(i) = self.open_drops.iter().position(|(s, _)| *s == sensor)
                {
                    let (_, since) = self.open_drops.remove(i);
                    self.sensor_drop_total_s += event.t_s.saturating_sub(since);
                }
            }
            EventType::ClockGap => self.has_clock_gap = true,
            _ => {}
        }
    }

    /// Samples so far, pauses included.
    pub fn elapsed_s(&self) -> u32 {
        self.rows
    }

    /// The summary of the samples so far: the metrics, the histograms,
    /// the power curve and the per-step results.
    pub fn summary(&self) -> &SessionSummary {
        &self.summary
    }

    pub fn pause_count(&self) -> u32 {
        self.pause_count
    }

    pub fn pause_total_s(&self) -> u32 {
        self.pause_total_s
    }

    pub fn pedaling_s(&self) -> u32 {
        self.pedaling_s
    }

    /// Seconds without a device, the drops still open counted up to now.
    pub fn sensor_drop_total_s(&self) -> u32 {
        let open: u32 = self
            .open_drops
            .iter()
            .map(|(_, since)| self.rows.saturating_sub(*since))
            .sum();
        self.sensor_drop_total_s + open
    }

    /// Share of the planned work played: the planned target of every
    /// workout second played, at 100 % intensity scaling, over the planned
    /// target of the whole workout. Steps are always played from their
    /// first second, and skipping cuts their end. A workout without power
    /// targets counts seconds instead. `None` for an empty workout.
    pub fn completion_fraction(&self, workout: &Workout, ftp_w: u32) -> Option<f64> {
        let scaling = Scaling::new(ftp_w);
        let (mut done, mut total, mut done_s, mut total_s) = (0.0, 0.0, 0u64, 0u64);
        for (i, step) in workout.steps.iter().enumerate() {
            let played = self
                .played
                .get(i)
                .copied()
                .unwrap_or(0)
                .min(step.duration_s);
            for k in 0..step.duration_s {
                let w = step.target_w_at(k, scaling).unwrap_or(0.0);
                total += w;
                if k < played {
                    done += w;
                }
            }
            total_s += u64::from(step.duration_s);
            done_s += u64::from(played);
        }
        if total > 0.0 {
            Some(done / total)
        } else if total_s > 0 {
            Some(done_s as f64 / total_s as f64)
        } else {
            None
        }
    }

    /// Whether the session counts as `completed`: the ride reached the end
    /// of the workout and no step was skipped. Pauses and a changed
    /// intensity do not take it away; the counts and the events describe
    /// those.
    pub fn completed(&self, reached_end: bool) -> bool {
        reached_end && self.skipped_step_count == 0
    }

    /// Fills the end fields of `session`: elapsed and pedalling time, the
    /// counts, the share completed and how it ended. `reached_end` says
    /// whether the workout clock ran to the end of the workout, which a
    /// ride does with `end_reason` `completed`; `session.completed` also
    /// needs every step played, see [`Self::completed`].
    pub fn finish(&self, session: &mut Session, end_reason: EndReason, reached_end: bool) {
        session.elapsed_s = Some(self.rows);
        session.pedaling_s = Some(self.pedaling_s);
        session.completed = Some(self.completed(reached_end));
        session.completion_fraction = match (&session.workout, session.ftp_used_w) {
            (Some(record), Some(ftp)) => self.completion_fraction(&record.to_workout(), ftp),
            _ => None,
        };
        session.end_reason = Some(end_reason);
        session.pause_count = Some(self.pause_count);
        session.pause_total_s = Some(self.pause_total_s);
        session.intensity_change_count = Some(self.intensity_change_count);
        session.skipped_step_count = Some(self.skipped_step_count);
        session.erg_stall_count = Some(self.erg_stall_count);
        session.sensor_drop_count = Some(self.sensor_drop_count);
        session.sensor_drop_total_s = Some(self.sensor_drop_total_s());
        if self.has_clock_gap {
            let flags = session.quality_flags.get_or_insert_default();
            if !flags.iter().any(|own| own == CLOCK_GAPS) {
                flags.push(CLOCK_GAPS.to_owned());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{PauseCause, Setup, Source};
    use crate::workout::{Origin, Step, StepRole, TargetKind};

    fn sample(t_s: u32, step: u32, power: Option<i32>, cadence: Option<f64>) -> Sample {
        Sample {
            t_s,
            step_index: Some(step),
            target_power_w: Some(200),
            power_w: power,
            hr_bpm: power.map(|_| 140),
            cadence_rpm: cadence,
            speed_kph: None,
            paused: false,
            erg_on: true,
            power_readings: None,
        }
    }

    #[test]
    fn a_session_with_a_gap_is_flagged_and_keeps_its_other_flags() {
        let end = |event: Option<Event>| {
            let scaling = Scaling::new(200);
            let setup = Setup::default();
            let mut own = Session::starting("x", &workout(), scaling, Source::Native, setup);
            own.quality_flags = Some(vec!["other".into()]);
            let mut totals = SessionTotals::new();
            // Two gaps are one flag.
            (0..2).for_each(|_| event.iter().for_each(|own| totals.push_event(own)));
            totals.finish(&mut own, EndReason::Completed, true);
            own.quality_flags.unwrap()
        };
        assert_eq!(end(None), ["other"]);
        let gap = Event::clock_gap(5, 600, 0);
        assert_eq!(end(Some(gap)), ["other", "clock_gaps"]);
    }

    fn workout() -> Workout {
        let mut w = Workout::new(Origin::UserCreated);
        w.push(Step::steady(StepRole::Work, 10, TargetKind::Watts, 300.0))
            .push(Step::steady(
                StepRole::Recovery,
                10,
                TargetKind::Watts,
                100.0,
            ));
        w
    }

    #[test]
    fn pauses_and_gaps_stay_out_of_the_metrics() {
        let mut t = SessionTotals::new();
        t.push_sample(&sample(0, 0, Some(200), Some(90.0)));
        t.push_sample(&sample(1, 0, None, None));
        t.push_event(&Event::pause(2, PauseCause::Manual));
        t.push_sample(&Sample {
            paused: true,
            ..sample(2, 0, Some(0), Some(0.0))
        });
        t.push_event(&Event::resume(3, PauseCause::Manual, 1));
        t.push_sample(&sample(3, 0, Some(100), Some(0.0)));
        assert_eq!(t.elapsed_s(), 4);
        assert_eq!(t.pause_total_s(), 1);
        assert_eq!(t.pause_count(), 1);
        // Pedalled in the first second only: the second has no reading,
        // the last had power but cadence 0.
        assert_eq!(t.pedaling_s(), 1);
        let summary = t.summary();
        assert_eq!((summary.elapsed_s, summary.riding_s), (4, 3));
        assert_eq!(summary.power_s, 2);
        assert_eq!(summary.average_power_w(), Some(150.0));
        assert_eq!(summary.heart_rate.total_s(), 2);
        // Without an FTP there is no load; with one, the same rows.
        assert_eq!(summary.ftp_w, None);
        assert_eq!(SessionTotals::for_ftp(250).summary().ftp_w, Some(250));
        // Power without cadence counts as pedalling.
        t.push_sample(&sample(4, 0, Some(100), None));
        assert_eq!(t.pedaling_s(), 2);
    }

    #[test]
    fn sensor_drops_add_up() {
        let mut t = SessionTotals::new();
        for s in 0..30 {
            t.push_sample(&sample(s, 0, Some(200), Some(90.0)));
        }
        t.push_event(&Event::sensor_drop(5, Sensor::HeartRate));
        // A second drop of the same device before it is back is the same
        // drop.
        t.push_event(&Event::sensor_drop(6, Sensor::HeartRate));
        t.push_event(&Event::sensor_drop(8, Sensor::Trainer));
        t.push_event(&Event::sensor_reconnect(15, Sensor::HeartRate, 10));
        assert_eq!(t.sensor_drop_count, 2);
        // 10 s for the heart rate, the trainer still out: 30 - 8.
        assert_eq!(t.sensor_drop_total_s(), 10 + 22);
    }

    #[test]
    fn completed_needs_the_end_and_every_step() {
        let w = workout();
        let finish = |t: &SessionTotals, reason: EndReason| {
            let mut session =
                Session::starting("s", &w, Scaling::new(250), Source::Native, Setup::default());
            t.finish(&mut session, reason, reason == EndReason::Completed);
            session.completed
        };
        // To the end, with a pause and a lower intensity on the way.
        let mut t = SessionTotals::new();
        for s in 0..10 {
            t.push_sample(&sample(s, 0, Some(300), Some(90.0)));
        }
        t.push_event(&Event::pause(10, PauseCause::Manual));
        t.push_sample(&Sample {
            paused: true,
            ..sample(10, 1, Some(0), Some(0.0))
        });
        t.push_event(&Event::resume(11, PauseCause::Manual, 1));
        t.push_event(&Event::intensity_change(11, 100, 90));
        for s in 11..21 {
            t.push_sample(&sample(s, 1, Some(90), Some(90.0)));
        }
        assert_eq!(finish(&t, EndReason::Completed), Some(true));
        // The same rows, ended by the rider or cut off: not completed.
        assert_eq!(finish(&t, EndReason::StoppedEarly), Some(false));
        assert_eq!(finish(&t, EndReason::DeviceLost), Some(false));
        assert_eq!(finish(&t, EndReason::AppClosed), Some(false));
        // One skip, however much of the step was played before it.
        t.push_event(&Event::step_skip(20, 1, None));
        assert_eq!(finish(&t, EndReason::Completed), Some(false));
        assert!(!t.completed(true) && !t.completed(false));
    }

    #[test]
    fn completion_counts_planned_work_played() {
        let w = workout();
        let mut t = SessionTotals::new();
        // All of step 0, then 5 s of step 1 and a skip.
        for s in 0..10 {
            t.push_sample(&sample(s, 0, Some(300), Some(90.0)));
        }
        for s in 10..15 {
            t.push_sample(&sample(s, 1, Some(100), Some(90.0)));
        }
        t.push_event(&Event::step_skip(15, 1, None));
        let fraction = t.completion_fraction(&w, 250).unwrap();
        assert!((fraction - 3500.0 / 4000.0).abs() < 1e-12, "{fraction}");

        let mut session =
            Session::starting("s", &w, Scaling::new(250), Source::Native, Setup::default());
        t.finish(&mut session, EndReason::Completed, true);
        assert_eq!(session.elapsed_s, Some(15));
        assert_eq!(session.skipped_step_count, Some(1));
        assert_eq!(session.completion_fraction, Some(fraction));
        assert_eq!(session.end_reason, Some(EndReason::Completed));
        assert!(session.is_finished());
        // The end of the workout was reached, by a skip: not completed.
        assert_eq!(session.completed, Some(false));

        // Without power targets, seconds count.
        let mut free = Workout::new(Origin::UserCreated);
        free.push(Step::free(StepRole::Work, 20));
        assert_eq!(t.completion_fraction(&free, 250), Some(0.5));
        assert_eq!(
            t.completion_fraction(&Workout::new(Origin::UserCreated), 250),
            None
        );
    }
}
