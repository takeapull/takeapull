//! A recorded session as a [`Ride`]: its `stream` rows and its events, in
//! the shape of `docs/dataset.md`.

use std::time::SystemTime;

use takeapull_core::session::{Event, EventType, Sample, Source, step_results};

use super::{Lap, Pause, Record, Ride};

impl Ride {
    /// The ride a session recorded, from its source, its start, its
    /// `stream` rows and its events.
    ///
    /// - One record per row. A row out of order, at or before the row
    ///   before it, is left out.
    /// - One lap per workout step, where the per-step results of the
    ///   session's summary put them, [`step_results`]: a lap begins with
    ///   each row whose step differs from the row before it, so a skipped
    ///   step has a shorter lap and a step skipped before its first second
    ///   has none. A row without a step stays in the lap it falls in. The
    ///   first lap starts at 0 and the last ends after the last row.
    /// - One pause per `pause` event, over the rows the stream marks as
    ///   paused from the event on, up to its `resume` or the end. A pause
    ///   that the rider asks for in the middle of a second begins with the
    ///   next row, as the stream records it, so the rows decide where the
    ///   timer stops.
    ///
    /// Readings out of FIT's range (a negative power, a heart rate above
    /// 254 bpm, a cadence above 254 rpm) are left out of the record.
    /// It has no beat-to-beat intervals: a session that has some gives them
    /// to [`Ride::rr`].
    ///
    /// `None` without rows.
    pub fn from_recording(
        source: &Source,
        start: SystemTime,
        samples: &[Sample],
        events: &[Event],
    ) -> Option<Self> {
        let mut rows: Vec<&Sample> = Vec::with_capacity(samples.len());
        for sample in samples {
            if rows.last().is_none_or(|last| sample.t_s > last.t_s) {
                rows.push(sample);
            }
        }
        let end_s = rows.last()?.t_s.checked_add(1)?;

        let records = rows.iter().map(|s| record(s)).collect();

        // A lap is a step as the summary of the session sees it: one rule
        // for where a step begins, in one place.
        let mut laps: Vec<Lap> = step_results(rows.iter().copied())
            .iter()
            .map(|step| Lap {
                start_s: step.start_s,
                duration_s: 0,
            })
            .collect();
        if let Some(first) = laps.first_mut() {
            first.start_s = 0;
        }
        for i in 0..laps.len() {
            let next = laps.get(i + 1).map_or(end_s, |l| l.start_s);
            laps[i].duration_s = next - laps[i].start_s;
        }

        let mut pauses: Vec<Pause> = Vec::new();
        for event in events.iter().filter(|e| e.kind == EventType::Pause) {
            let covered = pauses.last().map_or(0, |p| p.start_s + p.duration_s);
            let from = event.t_s.max(covered);
            let Some(first) = rows.iter().position(|r| r.t_s >= from && r.paused) else {
                continue;
            };
            let start_s = rows[first].t_s;
            let pause_end = rows[first..]
                .iter()
                .find(|r| !r.paused)
                .map_or(end_s, |r| r.t_s);
            pauses.push(Pause {
                start_s,
                duration_s: pause_end - start_s,
            });
        }

        Some(Self {
            simulated: *source == Source::Simulator,
            start,
            records,
            laps,
            pauses,
            rr: Vec::new(),
        })
    }
}

fn record(sample: &Sample) -> Record {
    Record {
        t_s: sample.t_s,
        power_w: sample
            .power_w
            .and_then(|w| u16::try_from(w).ok())
            .filter(|&w| w != u16::MAX),
        hr_bpm: sample
            .hr_bpm
            .and_then(|b| u8::try_from(b).ok())
            .filter(|&b| b != u8::MAX),
        cadence_rpm: sample
            .cadence_rpm
            .filter(|c| c.is_finite() && *c >= 0.0 && *c < 254.5)
            .map(|c| c.round() as u8),
        speed_kph: sample.speed_kph,
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use takeapull_core::session::PauseCause;

    use super::*;

    fn start() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_796_146_200)
    }

    fn row(t_s: u32, step: Option<u32>, paused: bool) -> Sample {
        Sample {
            t_s,
            step_index: step,
            target_power_w: Some(200),
            power_w: Some(200 + t_s as i32),
            hr_bpm: Some(140),
            cadence_rpm: Some(88.6),
            speed_kph: Some(30.0),
            paused,
            erg_on: true,
            power_readings: None,
        }
    }

    fn laps(ride: &Ride) -> Vec<(u32, u32)> {
        ride.laps
            .iter()
            .map(|l| (l.start_s, l.duration_s))
            .collect()
    }

    fn pauses(ride: &Ride) -> Vec<(u32, u32)> {
        ride.pauses
            .iter()
            .map(|p| (p.start_s, p.duration_s))
            .collect()
    }

    #[test]
    fn laps_follow_the_steps() {
        // Step 1 skipped after two seconds; step 2 never played.
        let steps = [0, 0, 0, 1, 1, 3, 3, 3];
        let rows: Vec<Sample> = steps
            .iter()
            .enumerate()
            .map(|(t, &s)| row(t as u32, Some(s), false))
            .collect();
        let ride = Ride::from_recording(&Source::Native, start(), &rows, &[]).unwrap();
        assert_eq!(laps(&ride), [(0, 3), (3, 2), (5, 3)]);
        assert_eq!(ride.records.len(), 8);
        assert_eq!(ride.records[2].power_w, Some(202));
        assert_eq!(ride.records[2].cadence_rpm, Some(89));
        assert!(ride.pauses.is_empty());
        assert!(crate::fit::encode(&ride).is_ok());
    }

    #[test]
    fn only_a_ride_on_the_simulator_is_simulated() {
        let rows = [row(0, Some(0), false)];
        let simulated = |source| {
            let ride = Ride::from_recording(&source, start(), &rows, &[]).unwrap();
            ride.simulated
        };
        assert!(simulated(Source::Simulator));
        assert!(!simulated(Source::Native));
        assert!(!simulated(Source::ImportFit));
    }

    #[test]
    fn pauses_cover_the_paused_rows() {
        let paused = [false, false, true, true, false, false, true, true];
        let rows: Vec<Sample> = paused
            .iter()
            .enumerate()
            .map(|(t, &p)| row(t as u32, Some(0), p))
            .collect();
        let events = [
            // In the middle of second 1: paused from row 2.
            Event::pause(1, PauseCause::Manual),
            Event::resume(3, PauseCause::Manual, 2),
            // At the start of second 6, and still paused at the end.
            Event::pause(6, PauseCause::NoPedaling),
        ];
        let ride = Ride::from_recording(&Source::Native, start(), &rows, &events).unwrap();
        assert_eq!(pauses(&ride), [(2, 2), (6, 2)]);
        assert_eq!(laps(&ride), [(0, 8)]);
        assert!(crate::fit::encode(&ride).is_ok());
    }

    #[test]
    fn odd_rows_are_tolerated() {
        let mut rows = vec![
            row(0, None, false),
            row(1, Some(0), false),
            row(2, None, false),
            row(2, Some(5), false),
            row(1, Some(5), false),
            row(3, Some(1), false),
        ];
        rows[1].power_w = Some(-3);
        rows[1].hr_bpm = Some(300);
        rows[1].cadence_rpm = Some(f64::NAN);
        let ride = Ride::from_recording(&Source::Native, start(), &rows, &[]).unwrap();
        // The rows out of order are left out.
        assert_eq!(ride.records.len(), 4);
        assert_eq!(ride.records[1].power_w, None);
        assert_eq!(ride.records[1].hr_bpm, None);
        assert_eq!(ride.records[1].cadence_rpm, None);
        assert_eq!(laps(&ride), [(0, 3), (3, 1)]);
        assert!(Ride::from_recording(&Source::Native, start(), &[], &[]).is_none());
    }
}
