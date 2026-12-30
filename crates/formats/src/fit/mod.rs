//! FIT activity export.
//!
//! [`encode`] turns a recorded indoor ride, given as a [`Ride`], into the
//! bytes of a FIT activity file. [`Ride::from_recording`] makes the ride
//! from a session's `stream` rows and events. The encoder is written here from the
//! public FIT protocol description and writes only the messages below.
//!
//! In file order:
//!
//! 1. `file_id`: type activity, manufacturer "development", product
//!    [`PRODUCT_ID`] and name [`PRODUCT_NAME`], created at the start of the
//!    ride. No serial number. A ride on the simulated trainer has
//!    [`SIMULATOR_PRODUCT_ID`] and [`SIMULATOR_PRODUCT_NAME`] in their place.
//! 2. A timer `start` event at the start of the ride.
//! 3. One `record` per second while riding, with a timer `stop_all` event
//!    where a pause begins and a timer `start` event where it ends. After
//!    the record of a second in which beat-to-beat intervals came, an `hrv`
//!    message with them.
//! 4. A timer `stop_all` event at the end, unless the ride ends paused.
//! 5. One `lap` per [`Lap`], then one `session` (sport cycling, sub-sport
//!    indoor cycling) and one `activity`.
//! 6. The file CRC.
//!
//! # Time
//!
//! Every time in a [`Ride`] is a whole number of seconds from
//! [`Ride::start`] on the elapsed clock, which keeps running during a
//! pause. A lap or a pause covers the seconds from its start up to, not
//! including, its end. Elapsed time in the file is wall-clock time; timer
//! time is elapsed time without the paused seconds.
//!
//! # Records and summaries
//!
//! Records that fall inside a pause are left out, so a caller can pass
//! every row it recorded. A column (power, heart rate, cadence, speed)
//! appears in the records and summaries only if at least one second of
//! riding has a value for it; a second without a value is written as FIT's
//! "no value". Summaries follow the session metric rules of the project:
//! paused seconds are left out, and seconds with a missing reading are
//! skipped, not counted as zero. Averages are rounded to the nearest
//! whole unit.
//!
//! Work is the sum of the power values, one second each. Distance is the
//! sum of the speed values, one second each; a record carries the distance
//! up to the end of its second. The session's totals are the sums of the
//! laps', and its maxima the largest of the laps'.

mod profile;
mod recording;
mod writer;

use std::time::{SystemTime, UNIX_EPOCH};

use profile::{activity, event, file_id, hrv, lap, mesg, record, session};
use takeapull_core::device::rr_ms;
use takeapull_core::metrics::RunningStat;
use takeapull_core::session::RrRow;
use writer::{Field, Value, Writer};

/// The product ID written with manufacturer "development": `0x5450`, "TP"
/// in ASCII.
pub const PRODUCT_ID: u16 = 0x5450;

/// The product name written in `file_id`.
pub const PRODUCT_NAME: &str = "Take a Pull";

/// The product ID of a ride that nobody rode: `0x5453`, "TS" in ASCII. An
/// importer leaves out a file that has it or [`SIMULATOR_PRODUCT_NAME`].
pub const SIMULATOR_PRODUCT_ID: u16 = 0x5453;

/// The product name of a ride that nobody rode.
pub const SIMULATOR_PRODUCT_NAME: &str = "Take a Pull simulator";

/// A recorded indoor ride, as the FIT encoder takes it.
#[derive(Debug, Clone, PartialEq)]
pub struct Ride {
    /// Ridden against the simulated trainer. The file says so, because it
    /// goes to other apps and may come back from them.
    pub simulated: bool,
    /// When the ride started, in UTC. A fraction of a second is dropped.
    pub start: SystemTime,
    /// One row per second, in increasing [`Record::t_s`]. Rows inside a
    /// pause are allowed and left out of the file.
    pub records: Vec<Record>,
    /// One lap per workout step, one after the other from second 0. The
    /// ride ends where the last lap ends. A lap of 0 s is left out.
    pub laps: Vec<Lap>,
    /// Pauses in time order, not overlapping. A pause of 0 s is left out,
    /// and pauses that touch are joined.
    pub pauses: Vec<Pause>,
    /// Beat-to-beat intervals in the order in which they came. Those of a
    /// second without a record in the file are left out.
    pub rr: Vec<RrRow>,
}

/// One second of a ride. Every reading is optional.
///
/// A value at the top of its type's range (255 bpm or rpm, 65535 W) is
/// FIT's "no value" marker and is treated as missing, as is a speed that
/// is negative, not a number, or above 235.9 km/h, the most FIT can hold.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Record {
    /// Seconds from the start of the ride.
    pub t_s: u32,
    pub power_w: Option<u16>,
    pub hr_bpm: Option<u8>,
    pub cadence_rpm: Option<u8>,
    pub speed_kph: Option<f64>,
}

/// A lap: in a workout, one step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lap {
    /// Seconds from the start of the ride.
    pub start_s: u32,
    /// Elapsed seconds, pauses included.
    pub duration_s: u32,
}

/// A pause: the timer stops at its start and runs again at its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pause {
    /// Seconds from the start of the ride.
    pub start_s: u32,
    pub duration_s: u32,
}

/// A ride that cannot be written as a FIT file.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EncodeError {
    #[error("a ride needs at least one lap longer than 0 s")]
    NoLaps,
    #[error(
        "lap {index} starts at {start_s} s, but laps follow each other from 0 s, \
         so it should start at {expected_s} s"
    )]
    LapGap {
        index: usize,
        start_s: u32,
        expected_s: u32,
    },
    #[error("pause {index} at {start_s} s starts before the pause before it ends")]
    PauseOrder { index: usize, start_s: u32 },
    #[error("pause {index} ends at {end_s} s, after the ride ends at {ride_end_s} s")]
    PauseAfterEnd {
        index: usize,
        end_s: u32,
        ride_end_s: u32,
    },
    #[error("record {index} at {t_s} s does not come after the record before it")]
    RecordOrder { index: usize, t_s: u32 },
    #[error("record {index} at {t_s} s is not before the end of the ride at {ride_end_s} s")]
    RecordAfterEnd {
        index: usize,
        t_s: u32,
        ride_end_s: u32,
    },
    #[error("the ride is outside the time range of FIT, from 1998 to 2125")]
    TimeOutOfRange,
    #[error("the ride is too long for a FIT file")]
    TooLarge,
}

/// Encodes a ride as a FIT activity file.
pub fn encode(ride: &Ride) -> Result<Vec<u8>, EncodeError> {
    let plan = Plan::new(ride)?;
    let summaries = plan.lap_summaries();
    let mut total = Summary::default();
    for s in &summaries {
        total.merge(s);
    }
    let start = plan.start;
    let end = start + plan.end_s;
    let at = |t_s: u32| Value::U32(Some(start + t_s));

    let (product, product_name) = if ride.simulated {
        (SIMULATOR_PRODUCT_ID, SIMULATOR_PRODUCT_NAME)
    } else {
        (PRODUCT_ID, PRODUCT_NAME)
    };

    let mut w = Writer::new();
    w.message(
        mesg::FILE_ID,
        &[
            (file_id::TYPE, Value::Enum(profile::FILE_ACTIVITY)),
            (
                file_id::MANUFACTURER,
                Value::U16(Some(profile::MANUFACTURER_DEVELOPMENT)),
            ),
            (file_id::PRODUCT, Value::U16(Some(product))),
            (file_id::TIME_CREATED, at(0)),
            (file_id::PRODUCT_NAME, Value::Str(product_name)),
        ],
    )?;

    timer_event(&mut w, start, profile::EVENT_TYPE_START)?;
    let mut pauses = plan.pauses.iter().peekable();
    let mut rr = ride.rr.iter().peekable();
    let mut distance_mm = 0u64;
    for sample in &plan.samples {
        // A sample is never inside a pause, so a pause that starts before
        // it has also ended.
        while let Some(p) = pauses.next_if(|p| p.start_s <= sample.t_s) {
            timer_event(&mut w, start + p.start_s, profile::EVENT_TYPE_STOP_ALL)?;
            timer_event(&mut w, start + p.end_s, profile::EVENT_TYPE_START)?;
        }
        distance_mm += u64::from(sample.speed_mm_s.unwrap_or(0));
        w.message(mesg::RECORD, &plan.record_fields(sample, distance_mm)?)?;
        while let Some(row) = rr.next_if(|own| own.t_s <= sample.t_s) {
            let of_this_second = row.rr_1024.chunks(5).filter(|_| row.t_s == sample.t_s);
            for beats in of_this_second {
                let ms = |i: usize| beats.get(i).map(|own| rr_ms(*own).round() as u16);
                let times = Value::U16s(std::array::from_fn(ms));
                w.message(mesg::HRV, &[(hrv::TIME, times)])?;
            }
        }
    }
    let mut running = true;
    for p in pauses {
        timer_event(&mut w, start + p.start_s, profile::EVENT_TYPE_STOP_ALL)?;
        if p.end_s < plan.end_s {
            timer_event(&mut w, start + p.end_s, profile::EVENT_TYPE_START)?;
        } else {
            running = false;
        }
    }
    if running {
        timer_event(&mut w, end, profile::EVENT_TYPE_STOP_ALL)?;
    }

    for (index, (span, s)) in plan.laps.iter().zip(&summaries).enumerate() {
        let mut fields = vec![
            (
                profile::MESSAGE_INDEX,
                Value::U16(Some(
                    u16::try_from(index).map_err(|_| EncodeError::TooLarge)?,
                )),
            ),
            (profile::TIMESTAMP, at(span.end_s)),
            (lap::EVENT, Value::Enum(profile::EVENT_LAP)),
            (lap::EVENT_TYPE, Value::Enum(profile::EVENT_TYPE_STOP)),
            (lap::START_TIME, at(span.start_s)),
            (lap::SPORT, Value::Enum(profile::SPORT_CYCLING)),
            (
                lap::SUB_SPORT,
                Value::Enum(profile::SUB_SPORT_INDOOR_CYCLING),
            ),
        ];
        summary_fields(s, plan.columns, &LAP_FIELDS, &mut fields)?;
        w.message(mesg::LAP, &fields)?;
    }

    let num_laps = u16::try_from(plan.laps.len()).map_err(|_| EncodeError::TooLarge)?;
    let mut fields = vec![
        (profile::MESSAGE_INDEX, Value::U16(Some(0))),
        (profile::TIMESTAMP, Value::U32(Some(end))),
        (session::EVENT, Value::Enum(profile::EVENT_SESSION)),
        (session::EVENT_TYPE, Value::Enum(profile::EVENT_TYPE_STOP)),
        (session::START_TIME, at(0)),
        (session::SPORT, Value::Enum(profile::SPORT_CYCLING)),
        (
            session::SUB_SPORT,
            Value::Enum(profile::SUB_SPORT_INDOOR_CYCLING),
        ),
        (session::FIRST_LAP_INDEX, Value::U16(Some(0))),
        (session::NUM_LAPS, Value::U16(Some(num_laps))),
        (
            session::TRIGGER,
            Value::Enum(profile::SESSION_TRIGGER_ACTIVITY_END),
        ),
    ];
    summary_fields(&total, plan.columns, &SESSION_FIELDS, &mut fields)?;
    w.message(mesg::SESSION, &fields)?;

    w.message(
        mesg::ACTIVITY,
        &[
            (profile::TIMESTAMP, Value::U32(Some(end))),
            (
                activity::TOTAL_TIMER_TIME,
                Value::U32(Some(total.timer_s * 1000)),
            ),
            (activity::NUM_SESSIONS, Value::U16(Some(1))),
            (activity::TYPE, Value::Enum(profile::ACTIVITY_MANUAL)),
            (activity::EVENT, Value::Enum(profile::EVENT_ACTIVITY)),
            (activity::EVENT_TYPE, Value::Enum(profile::EVENT_TYPE_STOP)),
        ],
    )?;

    w.finish()
}

fn timer_event(w: &mut Writer, time: u32, event_type: u8) -> Result<(), EncodeError> {
    w.message(
        mesg::EVENT,
        &[
            (profile::TIMESTAMP, Value::U32(Some(time))),
            (event::EVENT, Value::Enum(profile::EVENT_TIMER)),
            (event::EVENT_TYPE, Value::Enum(event_type)),
        ],
    )
}

/// Seconds `[start_s, end_s)` from the start of the ride.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Span {
    start_s: u32,
    end_s: u32,
}

impl Span {
    fn overlap(self, other: Span) -> u32 {
        self.end_s
            .min(other.end_s)
            .saturating_sub(self.start_s.max(other.start_s))
    }
}

/// A second of riding, with values FIT can hold.
#[derive(Debug, Clone, Copy)]
struct Sample {
    t_s: u32,
    power_w: Option<u16>,
    hr_bpm: Option<u8>,
    cadence_rpm: Option<u8>,
    /// Millimetres per second: FIT's speed unit.
    speed_mm_s: Option<u16>,
}

impl Sample {
    fn new(r: &Record) -> Self {
        Self {
            t_s: r.t_s,
            power_w: r.power_w.filter(|&v| v != u16::MAX),
            hr_bpm: r.hr_bpm.filter(|&v| v != u8::MAX),
            cadence_rpm: r.cadence_rpm.filter(|&v| v != u8::MAX),
            speed_mm_s: r.speed_kph.and_then(speed_mm_s),
        }
    }
}

fn speed_mm_s(kph: f64) -> Option<u16> {
    let mm_s = (kph / 3.6 * 1000.0).round();
    // Also false for NaN.
    let in_range = (0.0..f64::from(u16::MAX)).contains(&mm_s);
    in_range.then_some(mm_s as u16)
}

/// Which readings appear in the file.
#[derive(Debug, Clone, Copy, Default)]
struct Columns {
    power: bool,
    hr: bool,
    cadence: bool,
    speed: bool,
}

/// A ride checked and put in the shape the file needs.
struct Plan {
    /// FIT time of the start.
    start: u32,
    end_s: u32,
    laps: Vec<Span>,
    pauses: Vec<Span>,
    /// Riding seconds only.
    samples: Vec<Sample>,
    columns: Columns,
}

impl Plan {
    fn new(ride: &Ride) -> Result<Self, EncodeError> {
        let mut laps = Vec::with_capacity(ride.laps.len());
        let mut end_s = 0u32;
        for (index, l) in ride.laps.iter().enumerate() {
            if l.start_s != end_s {
                return Err(EncodeError::LapGap {
                    index,
                    start_s: l.start_s,
                    expected_s: end_s,
                });
            }
            end_s = l
                .start_s
                .checked_add(l.duration_s)
                .ok_or(EncodeError::TooLarge)?;
            if l.duration_s > 0 {
                laps.push(Span {
                    start_s: l.start_s,
                    end_s,
                });
            }
        }
        if laps.is_empty() {
            return Err(EncodeError::NoLaps);
        }
        // Times in the file are in milliseconds in a u32.
        if end_s > u32::MAX / 1000 {
            return Err(EncodeError::TooLarge);
        }

        let start = fit_time(ride.start, end_s)?;

        let mut pauses: Vec<Span> = Vec::with_capacity(ride.pauses.len());
        for (index, p) in ride.pauses.iter().enumerate() {
            if p.duration_s == 0 {
                continue;
            }
            let span = Span {
                start_s: p.start_s,
                end_s: p
                    .start_s
                    .checked_add(p.duration_s)
                    .ok_or(EncodeError::TooLarge)?,
            };
            if span.end_s > end_s {
                return Err(EncodeError::PauseAfterEnd {
                    index,
                    end_s: span.end_s,
                    ride_end_s: end_s,
                });
            }
            match pauses.last_mut() {
                Some(last) if span.start_s < last.end_s => {
                    return Err(EncodeError::PauseOrder {
                        index,
                        start_s: p.start_s,
                    });
                }
                Some(last) if span.start_s == last.end_s => last.end_s = span.end_s,
                _ => pauses.push(span),
            }
        }

        let mut samples = Vec::with_capacity(ride.records.len());
        let mut columns = Columns::default();
        let mut next_pause = 0;
        for (index, r) in ride.records.iter().enumerate() {
            if index > 0 && r.t_s <= ride.records[index - 1].t_s {
                return Err(EncodeError::RecordOrder { index, t_s: r.t_s });
            }
            if r.t_s >= end_s {
                return Err(EncodeError::RecordAfterEnd {
                    index,
                    t_s: r.t_s,
                    ride_end_s: end_s,
                });
            }
            while next_pause < pauses.len() && pauses[next_pause].end_s <= r.t_s {
                next_pause += 1;
            }
            if pauses.get(next_pause).is_some_and(|p| p.start_s <= r.t_s) {
                continue;
            }
            let s = Sample::new(r);
            columns.power |= s.power_w.is_some();
            columns.hr |= s.hr_bpm.is_some();
            columns.cadence |= s.cadence_rpm.is_some();
            columns.speed |= s.speed_mm_s.is_some();
            samples.push(s);
        }

        Ok(Self {
            start,
            end_s,
            laps,
            pauses,
            samples,
            columns,
        })
    }

    /// One summary per lap, from the samples inside it.
    fn lap_summaries(&self) -> Vec<Summary> {
        let mut samples = self.samples.iter().peekable();
        let mut distance_mm = 0u64;
        self.laps
            .iter()
            .map(|&span| {
                let paused: u32 = self.pauses.iter().map(|&p| span.overlap(p)).sum();
                let mut s = Summary {
                    elapsed_s: span.end_s - span.start_s,
                    timer_s: span.end_s - span.start_s - paused,
                    ..Summary::default()
                };
                let start_mm = distance_mm;
                while let Some(sample) = samples.next_if(|x| x.t_s < span.end_s) {
                    s.add(sample);
                    distance_mm += u64::from(sample.speed_mm_s.unwrap_or(0));
                }
                // The difference of the rounded running totals, so that the
                // laps add up to the session and to the last record.
                s.distance_cm = distance_mm / 10 - start_mm / 10;
                s
            })
            .collect()
    }

    /// The fields of a record. `distance_mm` is the distance up to the end
    /// of this sample's second.
    fn record_fields(
        &self,
        s: &Sample,
        distance_mm: u64,
    ) -> Result<Vec<Field<'static>>, EncodeError> {
        let mut fields = vec![(profile::TIMESTAMP, Value::U32(Some(self.start + s.t_s)))];
        if self.columns.power {
            fields.push((record::POWER, Value::U16(s.power_w)));
        }
        if self.columns.hr {
            fields.push((record::HEART_RATE, Value::U8(s.hr_bpm)));
        }
        if self.columns.cadence {
            fields.push((record::CADENCE, Value::U8(s.cadence_rpm)));
        }
        if self.columns.speed {
            fields.push((record::SPEED, Value::U16(s.speed_mm_s)));
            fields.push((
                record::DISTANCE,
                Value::U32(Some(centimetres(distance_mm)?)),
            ));
        }
        Ok(fields)
    }
}

/// A ride's start as FIT time, checked so that its end fits too.
fn fit_time(start: SystemTime, duration_s: u32) -> Result<u32, EncodeError> {
    let unix_s = start
        .duration_since(UNIX_EPOCH)
        .map_err(|_| EncodeError::TimeOutOfRange)?
        .as_secs();
    let fit_s = unix_s
        .checked_sub(profile::FIT_EPOCH_UNIX_S)
        .ok_or(EncodeError::TimeOutOfRange)?;
    // u32::MAX is FIT's "no value", so the end has to stay below it.
    match u32::try_from(fit_s + u64::from(duration_s)) {
        Ok(end) if end < u32::MAX && fit_s >= u64::from(profile::MIN_ABSOLUTE_TIME) => {
            Ok(end - duration_s)
        }
        _ => Err(EncodeError::TimeOutOfRange),
    }
}

/// A running total in millimetres as FIT distance, in centimetres, rounded
/// down.
fn centimetres(mm: u64) -> Result<u32, EncodeError> {
    u32::try_from(mm / 10)
        .ok()
        .filter(|&cm| cm < u32::MAX)
        .ok_or(EncodeError::TooLarge)
}

/// The mean of whole values, rounded half up.
fn avg(stat: &RunningStat) -> Option<u32> {
    let (sum, count) = (stat.sum() as u64, stat.count());
    (count > 0)
        .then(|| (sum + count / 2) / count)
        .and_then(|v| u32::try_from(v).ok())
}

/// The largest of whole values.
fn max(stat: &RunningStat) -> Option<u32> {
    stat.max().map(|v| v as u32)
}

/// The figures of a lap or a session, over the values as the file holds
/// them: whole numbers in FIT's units and ranges, so that a lap says what
/// its records say. Each reading is summed as in the per-step results of
/// a session's summary, with the same [`RunningStat`].
#[derive(Debug, Clone, Copy, Default)]
struct Summary {
    elapsed_s: u32,
    timer_s: u32,
    power: RunningStat,
    hr: RunningStat,
    cadence: RunningStat,
    /// Millimetres per second.
    speed: RunningStat,
    distance_cm: u64,
}

impl Summary {
    fn add(&mut self, s: &Sample) {
        self.power.push(s.power_w.map(f64::from));
        self.hr.push(s.hr_bpm.map(f64::from));
        self.cadence.push(s.cadence_rpm.map(f64::from));
        self.speed.push(s.speed_mm_s.map(f64::from));
    }

    fn merge(&mut self, other: &Summary) {
        self.elapsed_s += other.elapsed_s;
        self.timer_s += other.timer_s;
        self.power.merge(&other.power);
        self.hr.merge(&other.hr);
        self.cadence.merge(&other.cadence);
        self.speed.merge(&other.speed);
        self.distance_cm += other.distance_cm;
    }
}

/// Field numbers of the summary fields, which differ between lap and
/// session.
struct SummaryFields {
    total_elapsed_time: u8,
    total_timer_time: u8,
    total_distance: u8,
    avg_speed: u8,
    max_speed: u8,
    avg_heart_rate: u8,
    max_heart_rate: u8,
    avg_cadence: u8,
    max_cadence: u8,
    avg_power: u8,
    max_power: u8,
    total_work: u8,
}

const LAP_FIELDS: SummaryFields = SummaryFields {
    total_elapsed_time: lap::TOTAL_ELAPSED_TIME,
    total_timer_time: lap::TOTAL_TIMER_TIME,
    total_distance: lap::TOTAL_DISTANCE,
    avg_speed: lap::AVG_SPEED,
    max_speed: lap::MAX_SPEED,
    avg_heart_rate: lap::AVG_HEART_RATE,
    max_heart_rate: lap::MAX_HEART_RATE,
    avg_cadence: lap::AVG_CADENCE,
    max_cadence: lap::MAX_CADENCE,
    avg_power: lap::AVG_POWER,
    max_power: lap::MAX_POWER,
    total_work: lap::TOTAL_WORK,
};

const SESSION_FIELDS: SummaryFields = SummaryFields {
    total_elapsed_time: session::TOTAL_ELAPSED_TIME,
    total_timer_time: session::TOTAL_TIMER_TIME,
    total_distance: session::TOTAL_DISTANCE,
    avg_speed: session::AVG_SPEED,
    max_speed: session::MAX_SPEED,
    avg_heart_rate: session::AVG_HEART_RATE,
    max_heart_rate: session::MAX_HEART_RATE,
    avg_cadence: session::AVG_CADENCE,
    max_cadence: session::MAX_CADENCE,
    avg_power: session::AVG_POWER,
    max_power: session::MAX_POWER,
    total_work: session::TOTAL_WORK,
};

/// Appends the summary fields of the columns in the file. A column with
/// no value in this lap is written as "no value".
fn summary_fields(
    s: &Summary,
    columns: Columns,
    nums: &SummaryFields,
    out: &mut Vec<Field<'static>>,
) -> Result<(), EncodeError> {
    let u8_of = |v: Option<u32>| Value::U8(v.and_then(|v| u8::try_from(v).ok()));
    let u16_of = |v: Option<u32>| Value::U16(v.and_then(|v| u16::try_from(v).ok()));
    out.push((
        nums.total_elapsed_time,
        Value::U32(Some(s.elapsed_s * 1000)),
    ));
    out.push((nums.total_timer_time, Value::U32(Some(s.timer_s * 1000))));
    if columns.speed {
        let distance_cm = u32::try_from(s.distance_cm)
            .ok()
            .filter(|&cm| cm < u32::MAX)
            .ok_or(EncodeError::TooLarge)?;
        out.push((nums.total_distance, Value::U32(Some(distance_cm))));
        out.push((nums.avg_speed, u16_of(avg(&s.speed))));
        out.push((nums.max_speed, u16_of(max(&s.speed))));
    }
    if columns.hr {
        out.push((nums.avg_heart_rate, u8_of(avg(&s.hr))));
        out.push((nums.max_heart_rate, u8_of(max(&s.hr))));
    }
    if columns.cadence {
        out.push((nums.avg_cadence, u8_of(avg(&s.cadence))));
        out.push((nums.max_cadence, u8_of(max(&s.cadence))));
    }
    if columns.power {
        out.push((nums.avg_power, u16_of(avg(&s.power))));
        out.push((nums.max_power, u16_of(max(&s.power))));
        let work_j = u32::try_from(s.power.sum() as u64).map_err(|_| EncodeError::TooLarge)?;
        out.push((nums.total_work, Value::U32(Some(work_j))));
    }
    Ok(())
}
